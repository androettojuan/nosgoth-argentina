//! Presencia, matchmaking y registro del servidor dedicado.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::config::Config;
use crate::estado::{Conexiones, Estado, Interno, ServidorRegistrado};
use crate::http::{Ctx, Respuesta};
use crate::matchmaking::{self, Pedido, Salida, ServidorMM};
use crate::registro::{Registro, recortar};
use crate::usuarios::{SemId, Usuarios};

pub(super) fn poner_presencia(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    if let Some(yo) = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims")) {
        let q = |k: &str| ctx.q(k).unwrap_or("").to_string();
        let p = json!({ "semId": yo, "type": q("type"), "appName": q("appName"), "valueId": q("valueId"), "value": q("value") });
        interno.presencia.insert(yo, vec![p]);
    }
    Respuesta::vacia()
}

pub(super) fn ver_presencia(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let id = ctx
        .q("targetSemId")
        .and_then(|s| s.parse::<SemId>().ok())
        .filter(|&n| n != 0)
        .or_else(|| interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims")));
    let lista = id.and_then(|i| interno.presencia.get(&i)).cloned().unwrap_or_default();
    Respuesta::ok(Value::Array(lista))
}

pub(super) fn permisos(_: &Arc<Estado>, _: &Ctx) -> Respuesta {
    Respuesta::ok(json!([{ "branchName": "Production" }]))
}

pub(super) fn registrar_dedicado(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let id = ctx.q("serverId").unwrap_or("").to_string();
    let token = ctx.cookies.get("ds_info").cloned();
    estado.registro.evento(
        "servidor",
        format!("servidor dedicado registrado: {id}"),
        json!({ "serverId": id, "token": token }),
    );
    let registrado = ServidorRegistrado {
        server_id: id.clone(),
        token,
        registrado_en: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
    };
    estado.bloquear().servidores.insert(id, registrado);
    Respuesta::vacia()
}

pub(super) fn baja_dedicado(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let id = ctx.q("serverId").unwrap_or("");
    estado.bloquear().servidores.shift_remove(id);
    estado.registro.aviso("servidor", format!("servidor dedicado dado de baja: {id}"));
    Respuesta::vacia()
}

/// `POST /matchmaking`: se contesta `{}` enseguida y la respuesta real viaja por el WebSocket un instante después.
pub(super) fn matchmaking(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let servidor = ctx.q("serverId").filter(|s| !s.is_empty()).map(str::to_string).or_else(|| ctx.cookies.get("ds_serverId").cloned());
    let jugador = match servidor {
        Some(_) => None,
        None => estado.bloquear().usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims")),
    };
    let quien = match (&servidor, jugador) {
        (Some(s), _) => format!("servidor {s}"),
        (None, Some(j)) => format!("jugador {j}"),
        (None, None) => "desconocido".to_string(),
    };
    // "data" es un texto con JSON adentro; si no se puede leer queda como texto.
    let data = match ctx.cuerpo.get("data") {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.clone())),
        Some(otro) => otro.clone(),
        None => Value::Null,
    };
    estado.registro.evento(
        "matchmak",
        format!("pedido de {quien}: {}", recortar(&data.to_string(), 300)),
        json!({ "quien": quien, "data": data }),
    );
    let estado = estado.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let programados = {
            let mut interno = estado.bloquear();
            con_salida(&estado, &mut interno, |mm, salida| mm.manejar(Pedido { data, servidor, jugador }, salida))
        };
        programar(estado, programados);
    });
    Respuesta::vacia()
}

/// Revisa los tickets cuando vence su plazo de validación.
fn programar(estado: Arc<Estado>, tickets: Vec<u64>) {
    for ticket in tickets {
        let estado = estado.clone();
        tokio::spawn(async move {
            tokio::time::sleep(estado.config.espera_validacion).await;
            let mut interno = estado.bloquear();
            // Una reserva tardía no programa nada nuevo.
            con_salida(&estado, &mut interno, |mm, salida| mm.vencio_validacion(ticket, salida));
        });
    }
}

/// Corre una operación del matchmaker con acceso a las conexiones. Devuelve los tickets a revisar más tarde.
fn con_salida(estado: &Estado, interno: &mut Interno, f: impl FnOnce(&mut matchmaking::Matchmaker, &mut SalidaReal)) -> Vec<u64> {
    let Interno { mm, conexiones, usuarios, origen, .. } = interno;
    let mut salida = SalidaReal {
        conexiones,
        usuarios,
        origen,
        config: &estado.config,
        registro: &estado.registro,
        forzada: estado.almacen.ajuste("forzar-ip.txt"),
        programados: Vec::new(),
    };
    f(mm, &mut salida);
    salida.programados
}

struct SalidaReal<'a> {
    conexiones: &'a Conexiones,
    usuarios: &'a Usuarios,
    origen: &'a HashMap<SemId, IpAddr>,
    config: &'a Config,
    registro: &'a Registro,
    /// `datos/forzar-ip.txt`: obliga a dar esa IP a todos (para reproducir en la PC del servidor lo que ve un
    /// jugador de afuera).
    forzada: Option<String>,
    programados: Vec<u64>,
}

/// IP del servidor de partidas para un jugador, según desde dónde se conecta: esta misma PC → 127.0.0.1; la red de
/// la casa → `IP_LOCAL`; el resto (internet, Tailscale) → `IP_SERVIDOR_JUEGO` (la pública o la de Tailscale). Sin
/// configuración se usa la que informó el servidor dedicado.
pub fn ip_para_jugador(config: &Config, servidor: &ServidorMM, origen: Option<IpAddr>, forzada: Option<&str>) -> String {
    if let Some(f) = forzada {
        return f.to_string();
    }
    if origen.is_some_and(comun::red::es_esta_pc) {
        return "127.0.0.1".into();
    }
    if let (Some(local), Some(o)) = (config.ip_local, origen)
        && comun::red::misma_red_de_la_casa(o, local, config.ip_puerta)
    {
        return local.to_string();
    }
    config.ip_servidor_juego.clone().or_else(|| servidor.ip_informada()).unwrap_or_else(|| "127.0.0.1".into())
}

impl Salida for SalidaReal<'_> {
    fn a_jugador(&mut self, sem_id: Option<SemId>, mensaje: Value) {
        self.conexiones.a_jugador(self.registro, sem_id, &matchmaking::envolver(&mensaje));
    }

    fn a_servidor(&mut self, servidor: &str, mensaje: Value) {
        self.conexiones.a_servidor(self.registro, servidor, &matchmaking::envolver(&mensaje));
    }

    fn ip_para(&self, servidor: &ServidorMM, sem_id: Option<SemId>) -> String {
        let origen = sem_id.and_then(|s| self.origen.get(&s).copied());
        ip_para_jugador(self.config, servidor, origen, self.forzada.as_deref())
    }

    fn sem_id_de(&self, id_juego: &str) -> Option<SemId> {
        self.usuarios.por_clave(&format!("steam:{id_juego}"))
    }

    fn registrar(&self, resumen: String, datos: Value) {
        self.registro.evento("matchmak", resumen, datos);
    }

    fn programar_reserva(&mut self, ticket: u64) {
        self.programados.push(ticket);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::net::Ipv4Addr;

    fn config() -> Config {
        let mut c = Config::para_pruebas(std::env::temp_dir());
        c.ip_local = Some(Ipv4Addr::new(192, 168, 1, 100));
        c.ip_servidor_juego = Some("190.1.2.3".into());
        c
    }

    #[test]
    fn ip_segun_el_origen() {
        let c = config();
        let sv = ServidorMM { id: "x".into(), ip: Some(json!("10.0.0.5")), ..Default::default() };
        let ip = |s: &str| Some(s.parse::<IpAddr>().unwrap());
        assert_eq!(ip_para_jugador(&c, &sv, ip("::1"), None), "127.0.0.1");
        assert_eq!(ip_para_jugador(&c, &sv, ip("::ffff:192.168.1.40"), None), "192.168.1.100");
        // La puerta de enlace es "de afuera" (así presentan algunos routers a los jugadores de internet).
        assert_eq!(ip_para_jugador(&c, &sv, ip("192.168.1.1"), None), "190.1.2.3");
        assert_eq!(ip_para_jugador(&c, &sv, ip("181.2.3.4"), None), "190.1.2.3");
        assert_eq!(ip_para_jugador(&c, &sv, None, None), "190.1.2.3");
        assert_eq!(ip_para_jugador(&c, &sv, ip("::1"), Some("5.6.7.8")), "5.6.7.8");
        let sin = Config::para_pruebas(std::env::temp_dir());
        assert_eq!(ip_para_jugador(&sin, &sv, ip("181.2.3.4"), None), "10.0.0.5");
        let sv0 = ServidorMM { id: "x".into(), ip: Some(json!("0.0.0.0")), ..Default::default() };
        assert_eq!(ip_para_jugador(&sin, &sv0, ip("181.2.3.4"), None), "127.0.0.1");
    }
}
