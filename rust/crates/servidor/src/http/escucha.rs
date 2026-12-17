//! Escucha en los puertos, lee cada pedido, lo atiende y lo deja registrado.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use anyhow::{Context, Result};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::contexto::Ctx;
use super::respuesta::Respuesta;
use crate::estado::Estado;
use crate::rutas::{self, Origen};

/// Tamaño máximo de un pedido (las fotos de perfil llegan en base64).
const MAXIMO_CUERPO: usize = 4 * 1024 * 1024;

/// El emulador en marcha. Al soltarlo (o con [`Servidor::detener`]) deja de escuchar.
pub struct Servidor {
    pub estado: Arc<Estado>,
    /// Dirección real del puerto principal (útil cuando se pidió el puerto 0).
    pub direccion: SocketAddr,
    pub direccion_avatares: Option<SocketAddr>,
    apagar: watch::Sender<bool>,
    tareas: Vec<JoinHandle<()>>,
}

impl Servidor {
    pub fn url(&self) -> String {
        let ip = match self.direccion.ip() {
            IpAddr::V6(v6) if v6.is_unspecified() => "localhost".to_string(),
            IpAddr::V4(v4) if v4.is_unspecified() => "localhost".to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
            IpAddr::V4(v4) => v4.to_string(),
        };
        format!("http://{ip}:{}", self.direccion.port())
    }

    /// Deja de aceptar conexiones y espera que terminen los bucles de escucha.
    pub async fn detener(mut self) {
        let _ = self.apagar.send(true);
        for t in self.tareas.drain(..) {
            let _ = t.await;
        }
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.apagar.send(true);
    }
}

/// Socket de escucha. En `::` escucha IPv6 e IPv4 a la vez.
fn escuchar(direccion: SocketAddr) -> Result<TcpListener> {
    let dominio = if direccion.is_ipv6() { Domain::IPV6 } else { Domain::IPV4 };
    let socket = Socket::new(dominio, Type::STREAM, Some(Protocol::TCP))?;
    if direccion.is_ipv6() {
        socket.set_only_v6(false)?;
    }
    socket.bind(&direccion.into())?;
    socket.listen(1024)?;
    socket.set_nonblocking(true)?;
    Ok(TcpListener::from_std(socket.into())?)
}

/// Arranca el emulador en el puerto principal (y en el de avatares, si se puede).
pub async fn iniciar(estado: Arc<Estado>) -> Result<Servidor> {
    let config = &estado.config;
    let principal = escuchar(SocketAddr::new(config.host, config.puerto))
        .with_context(|| format!("No pude escuchar en el puerto {} (¿hay otro servidor abierto?)", config.puerto))?;
    let direccion = principal.local_addr()?;
    let (apagar, apagado) = watch::channel(false);
    let mut tareas = vec![tokio::spawn(bucle(principal, estado.clone(), apagado.clone()))];

    let mut direccion_avatares = None;
    if let Some(p) = config.puerto_avatares {
        match escuchar(SocketAddr::new(config.host, p)) {
            Ok(l) => {
                direccion_avatares = l.local_addr().ok();
                if config.consola {
                    println!("También escuchando en el puerto {p} (avatares)");
                }
                tareas.push(tokio::spawn(bucle(l, estado.clone(), apagado)));
            }
            Err(e) => estado.registro.aviso("aviso", format!("No pude escuchar en el puerto {p} ({e}); los avatares pueden fallar.")),
        }
    }
    Ok(Servidor { estado, direccion, direccion_avatares, apagar, tareas })
}

async fn bucle(escucha: TcpListener, estado: Arc<Estado>, mut apagado: watch::Receiver<bool>) {
    loop {
        let (conexion, remoto) = tokio::select! {
            r = escucha.accept() => match r {
                Ok(c) => c,
                Err(e) => {
                    // Errores de una conexión puntual (por ejemplo, el cliente la cortó antes de aceptarla).
                    estado.registro.aviso("http-ERROR", format!("no pude aceptar una conexión: {e}"));
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    continue;
                }
            },
            _ = apagado.changed() => return,
        };
        let _ = conexion.set_nodelay(true);
        let estado = estado.clone();
        tokio::spawn(async move {
            let servicio = service_fn(move |req| {
                let estado = estado.clone();
                async move { Ok::<_, Infallible>(atender(estado, req, remoto).await) }
            });
            let resultado = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(conexion), servicio)
                .with_upgrades()
                .await;
            if let Err(e) = resultado
                && (e.is_parse() || e.is_parse_too_large())
            {
                // Conexiones que no son HTTP válido (por ejemplo, alguien hablando HTTPS a este puerto).
                eprintln!("conexión inválida desde {remoto}: {e}");
            }
        });
    }
}

fn convertir(r: Respuesta) -> Response<Full<Bytes>> {
    let mut b = Response::builder().status(StatusCode::from_u16(r.estado).unwrap_or(StatusCode::OK));
    for (k, v) in &r.cabeceras {
        b = b.header(k.as_str(), v.as_str());
    }
    b.body(Full::new(r.cuerpo)).unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

async fn atender(estado: Arc<Estado>, mut req: Request<Incoming>, remoto: SocketAddr) -> Response<Full<Bytes>> {
    if crate::ws::es_pedido_websocket(&req) {
        return crate::ws::aceptar(estado, &mut req, remoto);
    }
    let metodo = req.method().to_string();
    let url = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_else(|| "/".into());
    let (partes, cuerpo) = req.into_parts();
    let crudo = match Limited::new(cuerpo, MAXIMO_CUERPO).collect().await {
        Ok(c) => c.to_bytes(),
        Err(_) => return convertir(Respuesta::error(413, "Pedido demasiado grande")),
    };
    let ctx = Ctx::nuevo(&metodo, &url, partes.headers, crudo, remoto);

    let atendido = match std::panic::catch_unwind(AssertUnwindSafe(|| rutas::atender(&estado, &ctx))) {
        Ok(a) => a,
        Err(panico) => {
            let texto = panico
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panico.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            estado.registro.aviso("error", format!("{}: {texto}", ctx.clave()));
            rutas::Atendido { respuesta: Respuesta::error(500, &format!("Error interno: {texto}")), origen: Origen::Ruta }
        }
    };
    registrar(&estado, &ctx, &atendido);
    let respuesta = atendido.respuesta;
    if !respuesta.demora.is_zero() {
        tokio::time::sleep(respuesta.demora).await;
    }
    convertir(respuesta)
}

fn registrar(estado: &Estado, ctx: &Ctx, atendido: &rutas::Atendido) {
    let r = &atendido.respuesta;
    let reg = &estado.registro;
    let base = format!("{}{} -> {}", ctx.clave(), ctx.query_cruda(), r.estado);
    let crudo = String::from_utf8_lossy(&ctx.crudo);
    match &atendido.origen {
        Origen::Admin => {}
        Origen::Avatar => reg.aviso("http", format!("{} -> 200 (avatar)", ctx.clave())),
        Origen::OnlineSuite { op, desconocida } => {
            // Las imágenes de ítems llegan de a cientos (una por producto): no se registran.
            if op == "DownloadImage" {
                return;
            }
            let mut respuesta = r.para_registro();
            respuesta["op"] = json!(op);
            if *desconocida {
                respuesta["desconocida"] = json!(true);
            }
            reg.evento(
                if *desconocida { "os-NUEVA" } else { "os" },
                format!("{base}{}", if *desconocida { "  (operación no implementada)" } else { "" }),
                json!({ "metodo": ctx.metodo, "url": ctx.url, "cabeceras": ctx.cabeceras_json(), "cuerpo": crudo, "respuesta": respuesta }),
            );
        }
        Origen::Ruta | Origen::Desconocida => {
            let nueva = matches!(atendido.origen, Origen::Desconocida);
            let cuerpo = if crudo.len() > 4000 { Value::String(format!("({} bytes)", crudo.len())) } else { Value::String(crudo.into_owned()) };
            reg.evento(
                if nueva { "http-NUEVA" } else { "http" },
                format!("{base}{}", if nueva { "  (ruta no implementada)" } else { "" }),
                json!({ "metodo": ctx.metodo, "url": ctx.url, "cabeceras": ctx.cabeceras_json(), "cuerpo": cuerpo, "respuesta": r.para_registro() }),
            );
        }
    }
}
