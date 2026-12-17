//! Grupos de jugadores (party): crear, unirse, invitar, salir, chat y datos de juego.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::estado::{Estado, Interno};
use crate::http::{Ctx, Respuesta};
use crate::usuarios::{PartyId, SemId};

/// Gaia (el launcher) manda la cabecera EIMS y lee los ids como texto.
fn es_gaia(ctx: &Ctx) -> bool {
    ctx.cabecera("eims").is_some()
}

fn respuesta_party(interno: &Interno, party_id: PartyId, ctx: &Ctx) -> Respuesta {
    match interno.parties.get(&party_id) {
        Some(p) => Respuesta::ok(interno.party_json(p, es_gaia(ctx))),
        None => Respuesta::error(404, "Party not found"),
    }
}

/// Usuario referido por un id del juego: semId o, con `useSteam=true`, id de Steam.
fn objetivo(interno: &Interno, ctx: &Ctx, crudo: &str) -> Option<SemId> {
    if ctx.q("useSteam") == Some("true") {
        interno.usuarios.por_clave(&format!("steam:{crudo}"))
    } else {
        crudo.trim().parse().ok().filter(|id| interno.usuarios.get(*id).is_some())
    }
}

macro_rules! usuario_o_401 {
    ($interno:ident, $estado:ident, $ctx:ident) => {
        match $interno.usuario_actual(&$estado.registro, &$ctx.cookies, $ctx.cabecera("eims")) {
            Some(id) => id,
            None => return Respuesta::error(401, "No autenticado"),
        }
    };
}

pub(super) fn crear(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = usuario_o_401!(interno, estado, ctx);
    let p = interno.crear_party(&estado.registro, yo);
    respuesta_party(&interno, p, ctx)
}

pub(super) fn obtener(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = usuario_o_401!(interno, estado, ctx);
    let p = interno.party_de(&estado.registro, yo);
    respuesta_party(&interno, p, ctx)
}

fn unirse_a(estado: &Arc<Estado>, ctx: &Ctx, interno: &mut Interno, party: Option<PartyId>) -> Respuesta {
    let yo = usuario_o_401!(interno, estado, ctx);
    let Some(p) = party.filter(|p| interno.parties.contains_key(p)) else {
        return Respuesta::error(404, "Party not found");
    };
    interno.unirse_a_party(&estado.registro, yo, p);
    respuesta_party(interno, p, ctx)
}

pub(super) fn unirse(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let party = ctx.q("partyId").and_then(|p| p.parse().ok());
    unirse_a(estado, ctx, &mut interno, party)
}

pub(super) fn unirse_por_steam(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let lider = interno.usuarios.por_clave(&format!("steam:{}", ctx.q("leaderSteamId").unwrap_or("")));
    let party = lider.and_then(|l| interno.usuarios.get(l)).and_then(|u| u.party_id);
    unirse_a(estado, ctx, &mut interno, party)
}

pub(super) fn salir(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = usuario_o_401!(interno, estado, ctx);
    // Con semId, el líder echa a otro jugador del grupo.
    if let Some(otro) = ctx.q("semId").filter(|s| !s.is_empty()).and_then(|s| objetivo(&interno, ctx, s))
        && otro != yo
    {
        interno.salir_de_party(&estado.registro, otro, true);
        return Respuesta::vacia();
    }
    interno.salir_de_party(&estado.registro, yo, false);
    Respuesta::vacia()
}

pub(super) fn invitar(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims"));
    let Some((yo, p)) = yo.and_then(|y| Some((y, interno.usuarios.get(y)?.party_id?))).filter(|(_, p)| interno.parties.contains_key(p))
    else {
        return Respuesta::error(404, "Party not found");
    };
    let ids: Vec<String> = ctx
        .cuerpo
        .get("semIds")
        .and_then(Value::as_array)
        .map(|l| l.iter().map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).collect())
        .unwrap_or_default();
    let (nombre, steam) = interno.usuarios.get(yo).map(|u| (u.nickname.clone(), u.steam_id.clone())).unwrap_or_default();
    for crudo in ids {
        let Some(invitado) = objetivo(&interno, ctx, &crudo) else { continue };
        if let Some(party) = interno.parties.get_mut(&p)
            && !party.invitados.contains(&invitado)
        {
            party.invitados.push(invitado);
        }
        let aviso = json!({ "id": "PartyInvite", "partyId": p, "leaderName": nombre, "leaderSteamId": steam });
        interno.notificar_jugador(&estado.registro, Some(invitado), &aviso);
    }
    Respuesta::vacia()
}

pub(super) fn rechazar(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims"));
    let party = ctx.q("partyId").and_then(|p| p.parse::<PartyId>().ok());
    if let (Some(yo), Some(p)) = (yo, party.and_then(|p| interno.parties.get_mut(&p))) {
        p.invitados.retain(|&i| i != yo);
    }
    Respuesta::vacia()
}

pub(super) fn mensaje(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    if let Some(yo) = interno.usuario_actual(&estado.registro, &ctx.cookies, ctx.cabecera("eims"))
        && let Some(u) = interno.usuarios.get(yo)
        && let Some(p) = u.party_id
    {
        let aviso = json!({
            "id": "PartyChat", "senderSemId": u.sem_id, "senderSteamId": u.steam_id, "senderName": u.nickname,
            "message": ctx.cuerpo_texto("message").unwrap_or_default(),
        });
        interno.notificar_party(&estado.registro, p, &aviso, Some(yo));
    }
    Respuesta::vacia()
}

pub(super) fn datos_de_juego(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let mut interno = estado.bloquear();
    let yo = usuario_o_401!(interno, estado, ctx);
    let datos = ctx.cuerpo_texto("gameData").unwrap_or_default();
    let Some(u) = interno.usuarios.get_mut(yo) else { return Respuesta::vacia() };
    u.game_data = datos.clone();
    let aviso = json!({ "id": "GameData", "semId": u.sem_id, "steamId": u.steam_id, "name": u.nickname, "gameData": datos });
    if let Some(p) = u.party_id {
        interno.notificar_party(&estado.registro, p, &aviso, Some(yo));
    }
    Respuesta::vacia()
}
