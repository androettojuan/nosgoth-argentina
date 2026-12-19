//! Administración (solo desde la PC del servidor): estado completo y avisos manuales por WebSocket.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::estado::Estado;
use crate::http::{Ctx, Respuesta};

/// Jugadores con el juego abierto y conectado ahora.
pub(super) fn conectados(estado: &Arc<Estado>) -> usize {
    let interno = estado.bloquear();
    interno.usuarios.todos().filter(|u| interno.conexiones.de_jugador(u.sem_id) > 0).count()
}

pub(super) fn estado(estado: &Arc<Estado>, _: &Ctx) -> Respuesta {
    let interno = estado.bloquear();
    let usuarios: Vec<Value> = interno
        .usuarios
        .todos()
        .map(|u| {
            let mut v = serde_json::to_value(u).unwrap_or(Value::Null);
            v["partyId"] = json!(u.party_id);
            v["gameData"] = json!(u.game_data);
            v["conexionesWs"] = json!(interno.conexiones.de_jugador(u.sem_id));
            v
        })
        .collect();
    let parties: Vec<Value> = interno.parties.values().map(|p| interno.party_json(p, false)).collect();
    let servidores: Vec<Value> = interno
        .servidores
        .values()
        .map(|s| {
            let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
            v["conexionesWs"] = json!(interno.conexiones.de_servidor(&s.server_id));
            v
        })
        .collect();
    Respuesta::ok(json!({
        "usuarios": usuarios,
        "parties": parties,
        "matchmaking": {
            "servidores": interno.mm.servidores.values().collect::<Vec<_>>(),
            "tickets": interno.mm.tickets.values().collect::<Vec<_>>(),
        },
        "servidores": servidores,
        "log": estado.registro.ruta().map(|r| r.display().to_string()),
    }))
}

/// Cuerpo: `{ "a": "todos" | "jugador:<semId>" | "servidor:<serverId>", "mensaje": {...} }`.
pub(super) fn notificar(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let (Some(a), Some(mensaje)) = (ctx.cuerpo.get("a").and_then(Value::as_str), ctx.cuerpo.get("mensaje")) else {
        return Respuesta::error(400, "Faltan \"a\" y \"mensaje\"");
    };
    let interno = estado.bloquear();
    let reg = &estado.registro;
    let enviados = if a == "todos" {
        let ids: Vec<u64> = interno.conexiones.jugadores.keys().copied().collect();
        ids.into_iter().map(|id| interno.notificar_jugador(reg, Some(id), mensaje)).sum()
    } else if let Some(id) = a.strip_prefix("jugador:") {
        interno.notificar_jugador(reg, id.parse().ok(), mensaje)
    } else if let Some(id) = a.strip_prefix("servidor:") {
        interno.notificar_servidor(reg, id, mensaje)
    } else {
        0
    };
    Respuesta::ok(json!({ "enviados": enviados }))
}
