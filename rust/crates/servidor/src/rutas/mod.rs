//! Rutas HTTP de Phosphorous y de las páginas propias. Cada ruta es una función `(estado, ctx) -> Respuesta`.

mod admin;
mod cuenta;
mod juego;
mod party;
mod perfil;

use std::sync::Arc;

use crate::estado::Estado;
use crate::http::{Ctx, Respuesta};

/// De dónde salió la respuesta (para el registro).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origen {
    /// Ruta conocida.
    Ruta,
    /// Ruta que no conocemos: se contesta `{}` y queda registrada para estudiarla.
    Desconocida,
    OnlineSuite { op: String, desconocida: bool },
    Avatar,
    Admin,
}

pub struct Atendido {
    pub respuesta: Respuesta,
    pub origen: Origen,
}

type Manejador = fn(&Arc<Estado>, &Ctx) -> Respuesta;

/// Tabla de rutas: método y ruta exactos.
fn buscar(clave: &str) -> Option<Manejador> {
    Some(match clave {
        // --- login y sesión (componente del juego y launcher)
        "POST /user/login/steam" | "POST /user/login/test" => cuenta::login_steam,
        "POST /user/login/ltt" => cuenta::login_ltt,
        "POST /user/login" => cuenta::login_email,
        "GET /user/session_validate" => cuenta::validar_sesion,
        "POST /user/logout" => vacia,
        "GET /user" => cuenta::usuario,
        "GET /users" => cuenta::usuarios,
        "GET /user/recentplayers" => lista_vacia,
        // --- amigos: todos los jugadores son "amigos" para simplificar
        "GET /friends" => cuenta::amigos,
        "GET /friends/search" => lista_vacia,
        "PUT /friends" | "PATCH /friends" | "DELETE /friends" => vacia,
        "POST /friends/chat" => cuenta::chat_amigo,
        // --- grupo (party)
        "POST /party" => party::crear,
        "GET /party" => party::obtener,
        "PUT /party/member" => party::unirse,
        "PUT /party/member/steam" => party::unirse_por_steam,
        "DELETE /party/member" => party::salir,
        "POST /party/member/invite" => party::invitar,
        "POST /party/member/reject" => party::rechazar,
        "POST /party/message" => party::mensaje,
        "PUT /party/member/gamedata" => party::datos_de_juego,
        // --- presencia
        "PUT /presence" => juego::poner_presencia,
        "GET /presence" => juego::ver_presencia,
        "POST /presence" => vacia,
        // --- matchmaking y servidor dedicado
        "POST /matchmaking" => juego::matchmaking,
        "POST /dedicated_server" => juego::registrar_dedicado,
        "DELETE /dedicated_server" => juego::baja_dedicado,
        // --- otros
        "GET /entitlement" => juego::permisos,
        "GET /packages" | "GET /relationships" | "GET /conversations/user" => lista_vacia,
        // --- páginas
        "GET /nosgoth" => perfil::pagina_launcher,
        "GET /perfil" => perfil::pagina,
        "GET /perfil/datos" => perfil::datos,
        "POST /perfil/datos" => perfil::guardar,
        // --- administración
        "GET /__admin/estado" => admin::estado,
        "POST /__admin/notificar" => admin::notificar,
        _ => return None,
    })
}

fn vacia(_: &Arc<Estado>, _: &Ctx) -> Respuesta {
    Respuesta::vacia()
}

fn lista_vacia(_: &Arc<Estado>, _: &Ctx) -> Respuesta {
    Respuesta::ok(serde_json::json!([]))
}

/// Atiende un pedido HTTP (que no sea WebSocket).
pub fn atender(estado: &Arc<Estado>, ctx: &Ctx) -> Atendido {
    let atendido = |respuesta, origen| Atendido { respuesta, origen };
    // Administración solo desde esta PC (el emulador puede quedar expuesto a internet); afuera solo se ve si está
    // vivo y cuántos jugadores hay conectados (sin nombres ni datos de nadie).
    if ctx.ruta.starts_with("/__admin") && !comun::red::es_esta_pc(ctx.remoto.ip()) {
        let r = if ctx.clave() == "GET /__admin/estado" {
            Respuesta::ok(serde_json::json!({ "ok": true, "conectados": admin::conectados(estado) }))
        } else {
            Respuesta::error(403, "Sólo desde la PC del servidor")
        };
        return atendido(r, Origen::Admin);
    }
    if let Some(resto) = ctx.ruta.strip_prefix("/avatar/") {
        return atendido(perfil::avatar(estado, resto), Origen::Avatar);
    }
    if let Some((respuesta, op, desconocida)) = crate::onlinesuite::manejar(estado, ctx) {
        return atendido(respuesta, Origen::OnlineSuite { op, desconocida });
    }
    let clave = ctx.clave();
    match buscar(&clave) {
        Some(manejador) => {
            let origen = if ctx.ruta.starts_with("/__admin") { Origen::Admin } else { Origen::Ruta };
            atendido(manejador(estado, ctx), origen)
        }
        None => atendido(Respuesta::vacia(), Origen::Desconocida),
    }
}
