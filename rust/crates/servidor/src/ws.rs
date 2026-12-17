//! WebSocket de Phosphorous: por acá viajan los avisos al juego (grupo, chat, matchmaking).
//! Los jugadores se identifican con su sesión o token; el servidor dedicado con la cookie `ds_serverId`.

use std::net::SocketAddr;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::estado::{Destino, Estado};
use crate::http::Ctx;
use crate::registro::recortar;

pub fn es_pedido_websocket<B>(req: &Request<B>) -> bool {
    req.headers()
        .get(hyper::header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

fn vacia(estado: StatusCode) -> Response<Full<Bytes>> {
    let mut r = Response::new(Full::new(Bytes::new()));
    *r.status_mut() = estado;
    r
}

/// Completa el saludo del WebSocket y deja la conexión atendida en otra tarea.
pub fn aceptar(estado: Arc<Estado>, req: &mut Request<Incoming>, remoto: SocketAddr) -> Response<Full<Bytes>> {
    let Some(clave) = req.headers().get("sec-websocket-key").map(|k| derive_accept_key(k.as_bytes())) else {
        return vacia(StatusCode::BAD_REQUEST);
    };
    let protocolo = req
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|v| v.to_str().ok())
        .and_then(|p| p.split(',').next())
        .map(|p| p.trim().to_string());
    let url = req.uri().to_string();
    let ctx = Ctx::nuevo("GET", &url, req.headers().clone(), Bytes::new(), remoto);

    // ¿Quién es? El servidor dedicado manda sus cookies ds_*; un jugador, su sesión o token.
    let destino = if ctx.cookies.contains_key("ds_serverId") || ctx.cookies.contains_key("ds_info") {
        Destino::Servidor(ctx.cookies.get("ds_serverId").cloned().unwrap_or_else(|| "sin-id".into()))
    } else {
        let mut interno = estado.bloquear();
        let id = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims")).unwrap_or(0);
        interno.origen.insert(id, ctx.ip());
        Destino::Jugador(id)
    };
    estado.registro.evento(
        "ws-abre",
        format!("{destino} abrió WebSocket en {url} desde {}", remoto.ip()),
        json!({ "url": url, "cabeceras": ctx.cabeceras_json() }),
    );

    let actualizacion = hyper::upgrade::on(req);
    tokio::spawn(async move {
        match actualizacion.await {
            Ok(conexion) => atender(estado, destino, TokioIo::new(conexion)).await,
            Err(e) => estado.registro.aviso("ws-cierra", format!("{destino}: no se completó el WebSocket ({e})")),
        }
    });

    let mut r = vacia(StatusCode::SWITCHING_PROTOCOLS);
    let h = r.headers_mut();
    h.insert(hyper::header::UPGRADE, "websocket".parse().expect("cabecera fija"));
    h.insert(hyper::header::CONNECTION, "Upgrade".parse().expect("cabecera fija"));
    if let Ok(v) = clave.parse() {
        h.insert("sec-websocket-accept", v);
    }
    if let Some(p) = protocolo.and_then(|p| p.parse().ok()) {
        h.insert("sec-websocket-protocol", p);
    }
    r
}

async fn atender<S>(estado: Arc<Estado>, destino: Destino, conexion: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    // El juego es viejo: se aceptan también tramas sin máscara (la versión en Node las aceptaba).
    let mut config = WebSocketConfig::default();
    config.accept_unmasked_frames = true;
    let ws = WebSocketStream::from_raw_socket(conexion, Role::Server, Some(config)).await;
    let (mut escribir, mut leer) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let numero = estado.bloquear().registrar_conexion(&destino, tx);

    let motivo = loop {
        tokio::select! {
            saliente = rx.recv() => {
                let Some(texto) = saliente else { break "canal cerrado".to_string() };
                if let Err(e) = escribir.send(Message::text(texto)).await {
                    break format!("error: {e}");
                }
            }
            entrante = leer.next() => match entrante {
                None => break "socket cerrado".to_string(),
                Some(Err(e)) => break format!("error: {e}"),
                Some(Ok(Message::Close(_))) => break "el cliente cerró".to_string(),
                Some(Ok(m @ (Message::Text(_) | Message::Binary(_)))) => {
                    let texto = String::from_utf8_lossy(&m.into_data()).into_owned();
                    estado.registro.evento(
                        "ws-recibe",
                        format!("<- {destino}: {}", recortar(&texto, 200)),
                        json!({ "destino": destino.to_string(), "mensaje": texto }),
                    );
                }
                // Los ping los contesta tungstenite solo.
                Some(Ok(_)) => {}
            }
        }
    };
    estado.bloquear().quitar_conexion(&destino, numero);
    let _ = escribir.close().await;
    estado.registro.aviso("ws-cierra", format!("{destino} cerró WebSocket ({motivo})"));
}
