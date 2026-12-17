//! "Mi perfil": nombre y foto de cada jugador, la página que los edita y los avatares que descarga el juego.

use std::sync::Arc;

use base64::Engine;
use bytes::Bytes;
use serde_json::json;

use crate::avatar;
use crate::estado::Estado;
use crate::http::{Ctx, Respuesta};
use crate::usuarios::{SemId, nombre_valido};

const PAGINA_PERFIL: &str = include_str!("../../../../../servidor/perfil.html");
const PAGINA_LAUNCHER: &str = include_str!("../../../../../servidor/launcher.html");

const SIN_CUENTA: &str = "No encontré tu cuenta: entrá al juego al menos una vez con el lanzador.";

pub(super) fn pagina(_: &Arc<Estado>, _: &Ctx) -> Respuesta {
    Respuesta::html(PAGINA_PERFIL)
}

/// Página que carga el launcher original (CEF) si se lo apunta acá.
pub(super) fn pagina_launcher(_: &Arc<Estado>, _: &Ctx) -> Respuesta {
    Respuesta::html(PAGINA_LAUNCHER)
}

/// Avatar de `/avatar/<semId>-<versión>.png`: la foto que subió el jugador o el cuadrado por defecto.
pub(super) fn avatar(estado: &Arc<Estado>, resto: &str) -> Respuesta {
    let propia = avatar::sem_id_de_ruta(resto)
        .and_then(|id| std::fs::read(estado.almacen.archivo_avatar(id)).ok())
        .filter(|b| !b.is_empty());
    Respuesta::png(propia.map(Bytes::from).unwrap_or_else(|| Bytes::from_static(avatar::por_defecto())))
}

/// Cuenta del token de la cabecera `x-token` (el token del lanzador).
fn cuenta(estado: &Arc<Estado>, ctx: &Ctx) -> Option<SemId> {
    let token = ctx.cabecera("x-token").unwrap_or("");
    estado.bloquear().usuarios.por_clave(&format!("eims:{token}"))
}

fn datos_de(estado: &Arc<Estado>, id: SemId) -> Respuesta {
    let interno = estado.bloquear();
    match interno.usuarios.get(id) {
        Some(u) => Respuesta::ok(json!({ "nickname": u.nickname, "avatar": u.ruta_avatar() })),
        None => Respuesta::error(404, SIN_CUENTA),
    }
}

pub(super) fn datos(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    match cuenta(estado, ctx) {
        Some(id) => datos_de(estado, id),
        None => Respuesta::error(404, SIN_CUENTA),
    }
}

pub(super) fn guardar(estado: &Arc<Estado>, ctx: &Ctx) -> Respuesta {
    let Some(id) = cuenta(estado, ctx) else { return Respuesta::error(404, SIN_CUENTA) };
    let nombre = match ctx.cuerpo.get("nickname") {
        None | Some(serde_json::Value::Null) => None,
        Some(_) => {
            let n = ctx.cuerpo_texto("nickname").unwrap_or_default().trim().to_string();
            if !nombre_valido(&n) {
                return Respuesta::error(400, "El nombre tiene que tener de 3 a 20 letras o números, sin espacios (podés usar _ - .).");
            }
            Some(n)
        }
    };
    let foto = match ctx.cuerpo_texto("imagen").filter(|s| !s.is_empty()) {
        None => None,
        Some(imagen) => {
            let png = imagen
                .strip_prefix("data:image/png;base64,")
                .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b.trim()).ok())
                .filter(|png| avatar::es_png_valido(png));
            match png {
                Some(png) => Some(png),
                None => return Respuesta::error(400, "La foto no es válida."),
            }
        }
    };
    if let Some(png) = &foto {
        let archivo = estado.almacen.archivo_avatar(id);
        if let Err(e) = comun::json::escribir_atomico(&archivo, png) {
            estado.registro.aviso("error", format!("no pude guardar la foto de {id}: {e}"));
            return Respuesta::error(500, "No pude guardar la foto.");
        }
    }
    {
        let mut interno = estado.bloquear();
        let Some(u) = interno.usuarios.get_mut(id) else { return Respuesta::error(404, SIN_CUENTA) };
        if let Some(n) = nombre {
            u.nickname = n;
        }
        if foto.is_some() {
            u.avatar_ver += 1;
        }
        let resumen = format!("perfil de {id} actualizado: {}{}", u.nickname, if foto.is_some() { " (foto nueva)" } else { "" });
        if let Err(e) = interno.usuarios.guardar() {
            estado.registro.aviso("error", format!("{e:#}"));
            return Respuesta::error(500, "No pude guardar los cambios.");
        }
        estado.registro.aviso("usuario", resumen);
    }
    datos_de(estado, id)
}
