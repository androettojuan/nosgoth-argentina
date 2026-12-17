//! Pruebas con el emulador de verdad escuchando en un puerto: pedidos HTTP y WebSocket como los del juego.

use std::path::PathBuf;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use servidor::config::Config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

struct Prueba {
    servidor: servidor::Servidor,
    dir: PathBuf,
    agente: ureq::Agent,
}

impl Prueba {
    async fn nueva() -> Prueba {
        let dir = std::env::temp_dir().join(format!("nosgoth-e2e-{}", comun::aleatorio::hex(6)));
        std::fs::create_dir_all(dir.join("datos")).unwrap();
        let estado = servidor::Estado::nuevo(Config::para_pruebas(dir.clone())).unwrap();
        let servidor = servidor::iniciar(estado).await.unwrap();
        let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(10))).build();
        Prueba { servidor, dir, agente: ureq::Agent::new_with_config(config) }
    }

    fn url(&self, ruta: &str) -> String {
        format!("http://127.0.0.1:{}{ruta}", self.servidor.direccion.port())
    }

    /// Pedido HTTP bloqueante (en otro hilo para no frenar al servidor).
    async fn pedir(&self, metodo: &'static str, ruta: &str, cabeceras: Vec<(&'static str, String)>, cuerpo: Option<Value>) -> (u16, Value, Vec<(String, String)>) {
        let agente = self.agente.clone();
        let url = self.url(ruta);
        tokio::task::spawn_blocking(move || {
            let mut r = match (metodo, cuerpo) {
                ("GET", _) => {
                    let mut p = agente.get(&url);
                    for (k, v) in &cabeceras {
                        p = p.header(*k, v);
                    }
                    p.call().unwrap()
                }
                (m, c) => {
                    let mut p = match m {
                        "POST" => agente.post(&url),
                        "PUT" => agente.put(&url),
                        _ => panic!("método"),
                    };
                    for (k, v) in &cabeceras {
                        p = p.header(*k, v);
                    }
                    p.send(c.map(|c| c.to_string()).unwrap_or_default()).unwrap()
                }
            };
            let estado = r.status().as_u16();
            let cab = r.headers().iter().map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string())).collect();
            let texto = r.body_mut().read_to_string().unwrap_or_default();
            (estado, serde_json::from_str(&texto).unwrap_or(Value::String(texto)), cab)
        })
        .await
        .unwrap()
    }

    async fn get(&self, ruta: &str, cabeceras: Vec<(&'static str, String)>) -> (u16, Value) {
        let (e, v, _) = self.pedir("GET", ruta, cabeceras, None).await;
        (e, v)
    }
}

impl Drop for Prueba {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

fn eims(token: &str) -> Vec<(&'static str, String)> {
    vec![("eims", token.to_string())]
}

#[tokio::test(flavor = "multi_thread")]
async fn cuenta_por_token_y_perfil() {
    let p = Prueba::nueva().await;
    let (estado, cuenta) = p.get("/user", eims("tok-a")).await;
    assert_eq!(estado, 200);
    assert_eq!(cuenta["semId"], 1001);
    assert_eq!(cuenta["nickname"], "Jugador1001");
    assert_eq!(cuenta["avatarUrl"], "http://localhost/avatar/1001-0.png");
    // La misma cuenta la segunda vez.
    assert_eq!(p.get("/user", eims("tok-a")).await.1["semId"], 1001);
    // Sin token: 401 con cuerpo JSON.
    let (e, v) = p.get("/user", vec![]).await;
    assert_eq!(e, 401);
    assert_eq!(v["code"], 401);

    // Mi perfil: cambiar el nombre.
    let token = vec![("x-token", "tok-a".to_string()), ("content-type", "application/json".to_string())];
    let (e, v, _) = p.pedir("POST", "/perfil/datos", token.clone(), Some(json!({ "nickname": "Raziel" }))).await;
    assert_eq!(e, 200, "{v}");
    assert_eq!(v["nickname"], "Raziel");
    let (e, _, _) = p.pedir("POST", "/perfil/datos", token.clone(), Some(json!({ "nickname": "con espacio" }))).await;
    assert_eq!(e, 400);
    let (e, _, _) = p.pedir("POST", "/perfil/datos", token, Some(json!({ "imagen": "data:image/png;base64,AAAA" }))).await;
    assert_eq!(e, 400);
    // Quedó guardado en el formato de siempre.
    let guardado: Value = serde_json::from_str(&std::fs::read_to_string(p.dir.join("datos").join("usuarios.json")).unwrap()).unwrap();
    assert_eq!(guardado[0]["nickname"], "Raziel");
    assert_eq!(guardado[0]["claves"][0], "eims:tok-a");

    // Avatar por defecto: un PNG.
    let agente = p.agente.clone();
    let url = p.url("/avatar/1001-0.png");
    let png = tokio::task::spawn_blocking(move || agente.get(&url).call().unwrap().body_mut().read_to_vec().unwrap()).await.unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
}

#[tokio::test(flavor = "multi_thread")]
async fn login_de_steam_da_sesion() {
    let p = Prueba::nueva().await;
    let (e, v, cab) = p.pedir("POST", "/user/login/steam?steamId=76561198000000001", vec![], None).await;
    assert_eq!(e, 200);
    assert_eq!(v["steamId"], "76561198000000001");
    let cookie = cab.iter().find(|(k, _)| k.eq_ignore_ascii_case("set-cookie")).map(|(_, v)| v.clone()).unwrap();
    let sid = cookie.split(';').next().unwrap().to_string();
    let (e, v) = p.get("/user/session_validate", vec![("cookie", sid)]).await;
    assert_eq!(e, 200);
    assert_eq!(v["semId"], 1001);
    // Ruta desconocida: 200 {}.
    assert_eq!(p.get("/algo/nuevo", vec![]).await, (200, json!({})));
}

#[tokio::test(flavor = "multi_thread")]
async fn online_suite() {
    let p = Prueba::nueva().await;
    let (e, v) = p.get("/os/game/os_GetServiceInfo", vec![]).await;
    assert_eq!(e, 200);
    let ops = v["d"]["Metadata"]["Schemas"][0]["EntityContainers"][0]["FunctionImports"].as_array().unwrap();
    assert!(ops.iter().any(|o| o["Name"] == "GetItems"));

    let (_, v) = p.get("/os/game/GetUserStatus?s_uid='1001'", vec![]).await;
    assert_eq!(v["d"]["b_access.c_Game.b_access"], 1);

    let (_, v) = p.get("/os/game/GetWallet?s_uid='1001'", vec![]).await;
    assert_eq!(v["d"]["i64_gold"], 99_999_999);

    // La Armería regala todo la primera vez.
    let (_, v) = p.get("/os/game/GetItems?s_uid='1001'&s_type=''&s_class=''", vec![]).await;
    let items = v["d"]["results"].as_array().unwrap();
    assert!(items.len() > 600, "{}", items.len());

    let (_, v) = p.get("/os/game/GetItemOffers?s_uid='1001'", vec![]).await;
    assert_eq!(v["d"]["results"].as_array().unwrap().len(), 644);

    // Estadísticas: se suman las _inc_.
    let cab = vec![("content-type", "application/json".to_string())];
    p.pedir("POST", "/os/game/UserProfile_Update?s_uid='1001'", cab.clone(), Some(json!({ "i32_inc_Kills_1001": 2 }))).await;
    p.pedir("POST", "/os/game/UserProfile_Update?s_uid='1001'", cab, Some(json!({ "i32_inc_Kills_1001": 3 }))).await;
    let (_, v) = p.get("/os/game/GetUserProfileGameSpecific?s_uid='1001'", vec![]).await;
    assert_eq!(v["d"]["i32_Kills_1001"], 5);
    assert_eq!(v["d"]["_id"], "1001");

    // Métricas: 204 sin cuerpo.
    let (e, _) = p.get("/os/game/AddMetric", vec![]).await;
    assert_eq!(e, 204);
    // Operación desconocida: {} dentro de "d".
    assert_eq!(p.get("/os/game/Inventada", vec![]).await.1, json!({ "d": {} }));
}

#[tokio::test(flavor = "multi_thread")]
async fn grupo_y_avisos_por_websocket() {
    let p = Prueba::nueva().await;
    // Dos jugadores con WebSocket abierto.
    let conectar = |token: &str| {
        let mut req = format!("ws://127.0.0.1:{}/ws", p.servidor.direccion.port()).into_client_request().unwrap();
        req.headers_mut().insert("eims", token.parse().unwrap());
        tokio_tungstenite::connect_async(req)
    };
    let (mut ws_a, _) = conectar("tok-a").await.unwrap();
    let (mut ws_b, _) = conectar("tok-b").await.unwrap();

    // A crea un grupo (como Gaia: ids como texto) y B se une.
    let (_, grupo, _) = p.pedir("POST", "/party", eims("tok-a"), None).await;
    let party_id = grupo["partyId"].as_str().unwrap().to_string();
    let (e, grupo, _) = p.pedir("PUT", &format!("/party/member?partyId={party_id}"), eims("tok-b"), None).await;
    assert_eq!(e, 200);
    assert_eq!(grupo["members"].as_array().unwrap().len(), 2);

    // A recibe el aviso de que B entró.
    let aviso = tokio::time::timeout(Duration::from_secs(5), ws_a.next()).await.unwrap().unwrap().unwrap();
    let Message::Text(t) = aviso else { panic!("se esperaba texto") };
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["id"], "JoinParty");
    assert_eq!(v["semId"], 1002);

    // Volver a unirse estando adentro no lo saca del grupo.
    let (_, grupo, _) = p.pedir("PUT", &format!("/party/member?partyId={party_id}"), eims("tok-b"), None).await;
    assert_eq!(grupo["members"].as_array().unwrap().len(), 2);

    // Matchmaking sin servidores: TicketStatus NoServers por el WebSocket de B.
    let cuerpo = json!({ "data": json!({ "Type": "PlayerMatchmakingStart", "PlaylistId": 1 }).to_string() });
    let mut cab = eims("tok-b");
    cab.push(("content-type", "application/json".to_string()));
    p.pedir("POST", "/matchmaking", cab, Some(cuerpo)).await;
    let mensaje = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws_b.next()).await.unwrap().unwrap().unwrap();
        if let Message::Text(t) = m {
            let v: Value = serde_json::from_str(&t).unwrap();
            if v["id"] == "Matchmaking" {
                break v;
            }
        }
    };
    let interno: Value = serde_json::from_str(mensaje["responseJson"].as_str().unwrap()).unwrap();
    assert_eq!(interno["Type"], "TicketStatus");
    assert_eq!(interno["Status"], "NoServers");

    // El estado de administración ve las dos conexiones.
    let (_, estado) = p.get("/__admin/estado", vec![]).await;
    let conexiones: i64 = estado["usuarios"].as_array().unwrap().iter().map(|u| u["conexionesWs"].as_i64().unwrap()).sum();
    assert_eq!(conexiones, 2);
}
