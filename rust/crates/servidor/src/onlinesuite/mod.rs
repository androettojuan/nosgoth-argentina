//! Emulación del "Online Suite" de Eidos (middleware beacon v5.1, OData v2 con JSON "verbose") en `/os/game/`.
//! El juego lo usa para el perfil, los personajes y cargas, el inventario, la billetera y la tienda.

mod catalogo;
mod inventario;

use std::sync::Arc;

use anyhow::Result;
use base64::Engine;
use serde_json::{Map, Value, json};

use crate::estado::Estado;
use crate::http::{Ctx, Respuesta};
use inventario::Moneda;

pub use catalogo::{CAMPOS_ITEM, tipo_por_prefijo};
pub use inventario::{aplicar_estadisticas, billetera_inicial};

const PREFIJO: &str = "/os/game";

/// Atiende un pedido del Online Suite. `None` si la ruta no es del Online Suite.
/// Devuelve la respuesta, el nombre de la operación y si es una operación desconocida.
pub fn manejar(estado: &Arc<Estado>, ctx: &Ctx) -> Option<(Respuesta, String, bool)> {
    let resto = ctx.ruta.strip_prefix(PREFIJO)?;
    let op = resto.trim_start_matches('/').split('(').next().unwrap_or("");
    let op = if op.is_empty() { "(raiz)" } else { op }.to_string();

    // Respuestas fijas editables sin tocar código: os-respuestas/<operación>.json (el contenido va dentro de "d").
    let fija = estado.config.dir_respuestas_fijas().join(format!("{}.json", crate::almacen::nombre_seguro(&op)));
    if let Ok(texto) = std::fs::read_to_string(&fija)
        && let Ok(d) = serde_json::from_str::<Value>(texto.trim_start_matches('\u{feff}'))
    {
        return Some((Respuesta::odata(200, Some(d)), op, false));
    }

    let resultado = {
        // Las operaciones leen, cambian y guardan archivos: de a una.
        let _turno = estado.almacen.turno();
        operacion(estado, ctx, &op)
    };
    Some(match resultado {
        Ok(Some(r)) => (r, op, false),
        // Operación sin implementar: 200 con un objeto vacío, queda registrada para estudiarla.
        Ok(None) => (Respuesta::odata(200, Some(json!({}))), op, true),
        Err(e) => {
            estado.registro.aviso("error", format!("Online Suite {op}: {e:#}"));
            (Respuesta::error(500, &format!("Error interno: {e}")), op, false)
        }
    })
}

/// `{ "<op>": valor }`: así devuelve OData v2 un valor simple de una operación.
fn envuelto(op: &str, valor: Value) -> Option<Value> {
    let mut m = Map::new();
    m.insert(op.to_string(), valor);
    Some(Value::Object(m))
}

fn ok(d: Option<Value>) -> Result<Option<Respuesta>> {
    Ok(Some(Respuesta::odata(200, d)))
}

/// Mezcla `__metadata` y otros campos delante de un objeto.
fn con_delante(mut delante: Map<String, Value>, objeto: Value) -> Value {
    if let Value::Object(m) = objeto {
        delante.extend(m);
    }
    Value::Object(delante)
}

fn metadata(tipo: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("__metadata".into(), json!({ "type": tipo }));
    m
}

/// Valor "verdadero" al estilo de JavaScript.
fn verdadero(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// Límite de ofertas para pruebas: `datos/max-ofertas.txt`.
fn maximo(estado: &Estado) -> Option<usize> {
    estado.almacen.ajuste("max-ofertas.txt").and_then(|t| t.parse().ok())
}

/// Estado de acceso del usuario: con acceso, sin baneo ni mantenimiento. El juego lee cada dato como una propiedad
/// directa de la respuesta, con la ruta completa por nombre (`c_access.c_Game.b_access`) y el booleano como entero.
fn estado_de_acceso(op: &str) -> Value {
    let acceso = || {
        json!({
            "b_access": 1, "s_cause": "",
            "c_maintenance": { "d_start": "", "d_end": "", "s_msg": "" },
            "c_next_access": { "d_start": "", "d_end": "" },
            "c_ban": { "i32_seconds": 0 },
        })
    };
    let estado = json!({ "c_access": { "c_Game": acceso(), "c_Nosgoth": acceso(), "c_regional": acceso() } });
    let mut plano = Map::new();
    plano.insert(op.to_string(), json!(estado.to_string()));
    fn aplanar(v: &Value, prefijo: &str, plano: &mut Map<String, Value>) {
        if let Value::Object(m) = v {
            for (k, x) in m {
                if x.is_object() {
                    aplanar(x, &format!("{prefijo}{k}."), plano);
                } else {
                    plano.insert(format!("{prefijo}{k}"), x.clone());
                }
            }
        }
    }
    aplanar(&estado, "", &mut plano);
    // Con el parche de script del servidor dedicado, el juego busca "b_access.c_<Nombre>.b_access".
    for n in ["c_Game", "c_Nosgoth", "c_regional"] {
        plano.insert(format!("b_access.{n}.b_access"), json!(1));
    }
    Value::Object(plano)
}

/// Guarda un personaje (una fila por clase y tipo: `AssHumanLoadouts`...). El cuerpo trae las cargas.
fn guardar_personaje(estado: &Estado, ctx: &Ctx, op: &str) -> Result<Option<Respuesta>> {
    let uid = ctx.arg_o("s_uid", "0");
    let nombre = ctx.arg("s_name").unwrap_or_default();
    let mut personajes = estado.almacen.leer_o("personajes", &uid, json!({}))?;
    if !personajes.is_object() {
        personajes = json!({});
    }
    let mut fila = personajes.get(&nombre).and_then(Value::as_object).cloned().unwrap_or_default();
    if let Some(cuerpo) = ctx.cuerpo.as_object() {
        for (k, v) in cuerpo.iter().filter(|(k, _)| !k.starts_with("__")) {
            fila.insert(k.clone(), v.clone());
        }
    }
    fila.insert("s_name".into(), json!(nombre));
    let fila = Value::Object(fila);
    personajes[&nombre] = fila.clone();
    estado.almacen.guardar("personajes", &uid, &personajes)?;
    estado.registro.aviso(
        "personajes",
        format!("{op} {uid}/{nombre}: {}", crate::registro::recortar(&ctx.cuerpo.to_string(), 1500)),
    );
    ok(envuelto(op, json!(fila.to_string())))
}

fn ofertas_como(formato: &str, lista: Vec<Value>) -> Value {
    let con_meta = |uri: String, tipo: &str, o: &Value| {
        let mut m = Map::new();
        m.insert("__metadata".into(), json!({ "uri": uri, "type": tipo }));
        con_delante(m, o.clone())
    };
    match formato {
        "array" => Value::Array(lista),
        "results_meta" => json!({ "results": lista.iter().map(|o| con_meta(format!("itemoffers({})", o["i32_offerid"]), "game.itemoffer", o)).collect::<Vec<_>>() }),
        "array_meta" => Value::Array(lista.iter().enumerate().map(|(i, o)| con_meta(format!("GetItemOffers({i})"), "Offer", o)).collect()),
        "a_templates" => json!({ "GetItemOffers": "", "a_templates": lista }),
        "a_offers" => json!({ "GetItemOffers": "", "a_offers": lista }),
        "texto" => json!({ "GetItemOffers": Value::Array(lista).to_string() }),
        "texto_a" => json!({ "GetItemOffers": json!({ "a_templates": lista }).to_string() }),
        _ => json!({ "results": lista }),
    }
}

fn operacion(estado: &Arc<Estado>, ctx: &Ctx, op: &str) -> Result<Option<Respuesta>> {
    let almacen = &estado.almacen;
    let tienda = &estado.tienda;
    let uid = || ctx.arg_o("s_uid", "0");
    match op {
        "os_Ping" => ok(envuelto(op, json!(chrono::Utc::now().timestamp_millis() % 100_000))),
        "os_GetServiceInfo" => ok(Some(catalogo::info_del_servicio(ctx, almacen))),
        "os_GetStatus" => ok(Some(json!({
            "__metadata": { "type": "game.ClientInfo" }, "Host": ctx.cabecera("host"), "ClientIP": "127.0.0.1",
            "UserAgent": ctx.cabecera("user-agent").unwrap_or(""), "ServletVersion": "5.1",
        }))),
        "CreateUserProfile" => ok(envuelto(op, json!(true))),
        // Devuelve el ticket en OS-AuthResponse (como el servidor real) para que el cliente lo dé por válido.
        "os_Authenticate" => {
            let ticket = ctx
                .cabecera("os-authticketdata")
                .map(str::to_string)
                .unwrap_or_else(|| base64::engine::general_purpose::STANDARD.encode(format!("revival-{}", uid())));
            Ok(Some(Respuesta::odata(200, envuelto(op, json!(true))).con_cabecera("OS-AuthResponse", ticket)))
        }
        "SEM_Login" => {
            let id = ctx.arg_o("s_value", "0");
            // Un tipo complejo devuelto por una operación va envuelto con el nombre de la operación.
            ok(envuelto(
                op,
                json!({ "__metadata": { "type": "game.SEMSubmit" }, "b_confirmed": "true", "s_SEMID": id,
                        "s_email": format!("{id}@revival.local"), "s_facebookID": "", "s_longTermToken": format!("ltt-{id}") }),
            ))
        }
        // Una fila por "<Clase>Loadouts" con s_loadout_0..N (texto con la carga).
        "GetCharacters" => {
            let uid = uid();
            let personajes = almacen.leer_o("personajes", &uid, json!({}))?;
            let filas: Vec<Value> = personajes
                .as_object()
                .map(|m| {
                    m.values()
                        .filter(|c| c.get("s_name").and_then(Value::as_str).is_some_and(|n| n.ends_with("Loadouts")))
                        .map(|c| {
                            let mut delante = metadata("game.character");
                            let nombre = c["s_name"].as_str().unwrap_or("");
                            delante.insert("_id".into(), json!(format!("{uid}:{nombre}")));
                            delante.insert("s_uid".into(), json!(uid));
                            con_delante(delante, c.clone())
                        })
                        .collect()
                })
                .unwrap_or_default();
            ok(Some(json!({ "results": filas })))
        }
        // El juego crea un personaje por clase la primera vez; el cuerpo trae las cargas.
        "CreateCharacter" | "Character_Update" => guardar_personaje(estado, ctx, op),
        "GetItemOffer" => {
            let id = ctx.arg("i32_offerid").and_then(|s| s.trim().parse::<i64>().ok());
            match id.and_then(|i| tienda.por_id(i, maximo(estado))) {
                Some(o) => ok(Some(con_delante(metadata("game.itemoffer"), serde_json::to_value(o)?))),
                None => ok(envuelto(op, json!(""))),
            }
        }
        "GetUserStatus" | "UserStatus_DS_Get" => ok(Some(estado_de_acceso(op))),
        // Billetera: los valores van como propiedades directas de "d" (dentro de un texto JSON el juego no los ve).
        "GetWallet" => {
            let billetera = almacen.leer_o("billeteras", &uid(), billetera_inicial())?;
            ok(Some(con_delante(envuelto(op, json!("")).and_then(|v| v.as_object().cloned()).unwrap_or_default(), billetera)))
        }
        "PurchaseItemWithGold" | "PurchaseItemWithGems" => {
            let moneda = if op == "PurchaseItemWithGold" { Moneda::Oro } else { Moneda::Runas };
            let oferta = ctx.arg("i32_offerid").and_then(|s| s.trim().parse().ok());
            ok(Some(inventario::comprar(almacen, tienda, &estado.registro, &uid(), oferta, moneda, maximo(estado))?))
        }
        // Después de comprar, el juego pide los ítems de la transacción para sumarlos al inventario sin recargar.
        "GetItemsFromTransaction" => {
            let id = ctx.arg_o("i64_txnid", "0");
            let id = id.strip_suffix(['L', 'l']).unwrap_or(&id);
            ok(Some(json!({ "results": almacen.leer_o("transacciones", id, json!([]))? })))
        }
        "GetItemOffers" => {
            let lista: Vec<Value> = tienda.ofertas(maximo(estado)).into_iter().map(serde_json::to_value).collect::<Result<_, _>>()?;
            let formato = almacen.ajuste("formato-ofertas.txt").unwrap_or_else(|| "results".into());
            ok(Some(ofertas_como(&formato, lista)))
        }
        "GetServerTimeInSeconds" => ok(envuelto(op, json!(chrono::Utc::now().timestamp().to_string()))),
        "LeagueRanking_Settings_GetAll" => {
            ok(envuelto(op, json!(json!({ "i32_errorCode": 0, "s_errorText": "", "c_settings": {} }).to_string())))
        }
        "ItemTemplates_Cache_GetUpdated" => ok(envuelto(op, json!(json!({ "a_templates": [] }).to_string()))),
        // Fuera del catálogo: si el cliente igual la pide, se contesta una lista vacía con demora.
        "GetMatchmakingPlaylistsAndSeries" => {
            Ok(Some(Respuesta::odata(200, envuelto(op, json!("[]"))).demorada(estado.config.demora_playlists)))
        }
        "GetItems" => {
            let uid = uid();
            let tipo = ctx.arg("s_type").unwrap_or_default();
            let clase = ctx.arg("s_class").unwrap_or_default();
            inventario::asegurar_talentos(almacen, tienda, &estado.registro, &uid, maximo(estado))?;
            let campo = |i: &Value, k: &str| i.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let items: Vec<Value> = inventario::leer_inventario(almacen, &uid)?
                .into_iter()
                .filter(|i| verdadero(i.get("i64_itemid")))
                .filter(|i| tipo.is_empty() || campo(i, "s_type") == tipo)
                .filter(|i| clase.is_empty() || campo(i, "s_class") == clase)
                .collect();
            ok(Some(json!({ "results": items })))
        }
        "OnMainMenu" => ok(envuelto(op, json!(json!({ "i32_reward_tier_progress": 0 }).to_string()))),
        "GetImagesModifiedSince" => ok(envuelto(op, json!("[]"))),
        "GetPerkOfTheDay" => ok(envuelto(op, json!("{}"))),
        "GetUserProfileGameSpecific" => {
            let uid = uid();
            let perfil = almacen.leer_o("perfiles", &uid, json!({}))?;
            let mut delante = metadata("game.userprofile");
            delante.insert("_id".into(), json!(uid));
            ok(Some(con_delante(delante, perfil)))
        }
        "UserProfile_Update" => {
            let uid = uid();
            let mut perfil = almacen.leer_o("perfiles", &uid, json!({}))?;
            aplicar_estadisticas(&mut perfil, &ctx.cuerpo);
            almacen.guardar("perfiles", &uid, &perfil)?;
            ok(envuelto(op, json!(true)))
        }
        "AddMetric" | "AddMetrics" => Ok(Some(Respuesta::odata(204, None))),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn acceso_plano_con_las_rutas_que_lee_el_juego() {
        let v = estado_de_acceso("GetUserStatus");
        assert_eq!(v["c_access.c_Game.b_access"], 1);
        assert_eq!(v["c_access.c_Nosgoth.c_ban.i32_seconds"], 0);
        assert_eq!(v["b_access.c_regional.b_access"], 1);
        let interno: Value = serde_json::from_str(v["GetUserStatus"].as_str().unwrap()).unwrap();
        assert_eq!(interno["c_access"]["c_Game"]["b_access"], 1);
    }
}
