//! Cuentas, sesiones y amigos.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::estado::Estado;
use crate::http::{Ctx, Respuesta};
use crate::usuarios::DatosNuevos;

pub(super) fn login_steam(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let Some(steam_id) = ctx.q("steamId").filter(|s| !s.is_empty()) else {
        return Respuesta::error(400, "steamId requerido");
    };
    let mut interno = estado.bloquear();
    // El juego manda como "steamId" el número de jugador (semId) que obtuvo antes con su token: es el mismo usuario.
    let id = steam_id.parse::<u64>().ok().filter(|n| interno.usuarios.get(*n).is_some()).or_else(|| {
        let datos = DatosNuevos { steam_id: Some(steam_id.to_string()), ..Default::default() };
        interno.obtener_o_crear(&estado.registro, &format!("steam:{steam_id}"), datos)
    });
    let Some(id) = id else { return Respuesta::error(500, "No pude crear la cuenta") };
    let cookie = interno.nueva_sesion(id);
    // El script consulta el estado de la cuenta SEM (Online Suite) poco después de este login y se rinde si todavía
    // no llegó: la respuesta se demora para que el login SEM termine antes.
    Respuesta::ok(interno.cuenta_json(id)).con_cabecera("Set-Cookie", cookie).demorada(estado.config.demora_login)
}

fn login_con_clave(estado: &Arc<Estado>, clave: String, datos: DatosNuevos) -> Respuesta {
    let mut interno = estado.bloquear();
    let Some(id) = interno.obtener_o_crear(&estado.registro, &clave, datos) else {
        return Respuesta::error(500, "No pude crear la cuenta");
    };
    let cookie = interno.nueva_sesion(id);
    Respuesta::ok(interno.cuenta_json(id)).con_cabecera("Set-Cookie", cookie)
}

pub(super) fn login_ltt(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let token = ctx.q("longTermToken").filter(|s| !s.is_empty()).unwrap_or("anonimo").to_string();
    login_con_clave(estado, format!("eims:{token}"), DatosNuevos { eims: Some(token), ..Default::default() })
}

pub(super) fn login_email(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let email = ctx.q("email").filter(|s| !s.is_empty()).unwrap_or("anonimo@revival.local").to_string();
    login_con_clave(estado, format!("email:{email}"), DatosNuevos { email: Some(email), ..Default::default() })
}

/// Cuenta del pedido (sesión o token), o el error que corresponde.
fn con_usuario(estado: &Arc<Estado>, ctx: &Ctx, error: &str) -> Respuesta {
    let mut interno = estado.bloquear();
    match interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims")) {
        Some(id) => Respuesta::ok(interno.cuenta_json(id)),
        None => Respuesta::error(401, error),
    }
}

pub(super) fn validar_sesion(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    con_usuario(estado, ctx, "Sesión inválida")
}

/// Formato del launcher / Gaia: `GET /user` con cabecera EIMS.
pub(super) fn usuario(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    con_usuario(estado, ctx, "Sin token EIMS")
}

pub(super) fn usuarios(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let interno = estado.bloquear();
    let lista: Vec<Value> = ctx
        .q("ids")
        .unwrap_or("")
        .split(',')
        .filter_map(|s| s.trim().parse::<u64>().ok())
        .filter(|id| interno.usuarios.get(*id).is_some())
        .map(|id| interno.cuenta_json(id))
        .collect();
    Respuesta::ok(Value::Array(lista))
}

pub(super) fn amigos(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims"));
    let amigos: Vec<Value> = interno
        .usuarios
        .todos()
        .filter(|u| Some(u.sem_id) != yo)
        .map(|u| {
            json!({
                "semId": u.sem_id, "name": u.nickname, "avatarUrl": "", "steamId": u.steam_id,
                "isOnline": if interno.conexiones.de_jugador(u.sem_id) > 0 { 1 } else { 0 },
            })
        })
        .collect();
    Respuesta::ok(json!({ "friends": amigos, "requests": [] }))
}

pub(super) fn chat_amigo(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    if let Some(yo) = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims"))
        && let Some(u) = interno.usuarios.get(yo)
    {
        let aviso = json!({
            "id": "FriendChat", "name": u.nickname, "semId": u.sem_id, "steamId": u.steam_id,
            "message": ctx.q("message").unwrap_or(""),
        });
        let destino = ctx.q("targetUserId").and_then(|t| t.parse().ok());
        interno.notificar_jugador(&estado.registro, destino, &aviso);
    }
    Respuesta::vacia()
}
