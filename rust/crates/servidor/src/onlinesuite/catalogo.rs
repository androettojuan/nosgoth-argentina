//! Catálogo de operaciones del Online Suite (`os_GetServiceInfo`). El cliente descarta las operaciones que no están
//! acá ("Unable to validate service operation"), así que cada una que use el script tiene que figurar.

use serde_json::{Map, Value, json};

use crate::almacen::Almacen;
use crate::http::Ctx;
use crate::tienda::CAMPOS_OFERTA;

/// Todo público: así el cliente no exige autenticación propia.
const POLITICA: &str = "Policy.PUBLIC";

struct Op {
    nombre: &'static str,
    metodo: &'static str,
    retorno: Option<&'static str>,
    parametros: &'static [(&'static str, &'static str)],
    conjunto: Option<&'static str>,
}

const fn op(nombre: &'static str, metodo: &'static str) -> Op {
    Op { nombre, metodo, retorno: None, parametros: &[], conjunto: None }
}

const fn opr(nombre: &'static str, metodo: &'static str, retorno: &'static str, parametros: &'static [(&'static str, &'static str)]) -> Op {
    Op { nombre, metodo, retorno: Some(retorno), parametros, conjunto: None }
}

const fn opc(
    nombre: &'static str,
    metodo: &'static str,
    retorno: &'static str,
    parametros: &'static [(&'static str, &'static str)],
    conjunto: &'static str,
) -> Op {
    Op { nombre, metodo, retorno: Some(retorno), parametros, conjunto: Some(conjunto) }
}

const S: &str = "Edm.String";
const I32: &str = "Edm.Int32";
const I64: &str = "Edm.Int64";

/// Nombres sacados de Nosgoth.exe. Método y parámetros: deducidos del tráfico.
const OPS: &[Op] = &[
    opr("os_Ping", "GET", I64, &[]),
    op("os_GetServiceInfo", "GET"),
    opr("os_GetStatus", "GET", "game.ClientInfo", &[]),
    opr("os_Authenticate", "GET", "Edm.Boolean", &[("s_uid", S)]),
    op("os_SubmitCrashDetail", "POST"),
    op("os_SubmitCrashDump", "POST"),
    op("AddMetric", "GET"),
    op("AddMetrics", "POST"),
    opr("SEM_Login", "GET", "game.SEMSubmit", &[("s_type", S), ("s_value", S)]),
    op("SEM_SubmitEmail", "GET"),
    opr("CreateUserProfile", "GET", "Edm.Boolean", &[("s_uid", S)]),
    opr("DeleteUserProfile", "GET", "Edm.Boolean", &[("s_uid", S)]),
    opc("GetUserProfileGameSpecific", "GET", "game.userprofile", &[("s_uid", S)], "userprofiles"),
    op("UserProfile_Update", "POST"),
    opc("GetCharacters", "GET", "Collection(game.character)", &[("s_names", S), ("s_uid", S)], "characters"),
    opc("GetCharacter", "GET", "game.character", &[("s_name", S), ("s_uid", S)], "characters"),
    opr("CreateCharacter", "POST", S, &[("s_uid", S), ("s_name", S)]),
    opr("Character_Update", "POST", S, &[("s_uid", S), ("s_name", S)]),
    opc("GetItemOffer", "GET", "game.itemoffer", &[("i32_offerid", I32), ("s_uid", S), ("s_language", S)], "itemoffers"),
    op("UpdateCharacter", "POST"),
    op("ReplaceCharacter", "POST"),
    op("WriteCharacterStats", "POST"),
    op("ReplaceCharacterStats", "POST"),
    op("UpdateItem", "POST"),
    op("GetTitleStorage", "GET"),
    op("GetSteamOffers", "GET"),
    opr("GetImagesModifiedSince", "GET", S, &[("i64_datetime", I64)]),
    op("DownloadImage", "GET"),
    op("PurchaseGemsFromSteam", "POST"),
    op("FinalizeSteamTransaction", "POST"),
    opr("GetPerkOfTheDay", "GET", S, &[("s_language", S), ("s_timezone", S)]),
    op("UseItem", "POST"),
    op("GetArchetypeModificationDate", "GET"),
    op("DeleteItem", "POST"),
    op("GenerateItem", "POST"),
    op("GetAllItemTemplatesRaw", "GET"),
    op("GetAllArchetypes", "GET"),
    op("GrantReward", "POST"),
    op("OpenChest", "POST"),
    op("GetItem", "GET"),
    op("GetItemTemplate", "GET"),
    op("osNewTransaction", "POST"),
    op("osGetConsumablesInfo", "GET"),
    op("osCancelTransaction", "POST"),
    op("osFinalizeTransaction", "POST"),
    op("osGetIncompleteTransaction", "GET"),
    // Operaciones que lanza el script (ServiceOperation_K). Sin ellas el script muestra errores como "Access Denied".
    opr("GetUserStatus", "GET", S, &[("s_uid", S), ("s_language", S)]),
    // Versión del servidor dedicado: la pide al autenticar a cada jugador que entra (si falla, lo expulsa).
    opr("UserStatus_DS_Get", "GET", S, &[("s_uid", S)]),
    opr("GetWallet", "GET", S, &[("s_uid", S)]),
    // Tienda: ofertas de ítems (una entrada por ítem; el juego lee cada campo como propiedad directa).
    opc("GetItemOffers", "GET", "Collection(game.itemoffer)", &[("s_uid", S), ("s_language", S)], "itemoffers"),
    // Compra de una oferta; el resultado es una transacción (i32_errorcode 0 = éxito).
    opr("PurchaseItemWithGold", "GET", S, &[("s_uid", S), ("i32_offerid", I32)]),
    opr("PurchaseItemWithGems", "GET", S, &[("s_uid", S), ("i32_offerid", I32)]),
    opc("GetItemsFromTransaction", "GET", "Collection(game.inventoryitem)", &[("i64_txnid", I64), ("s_language", S)], "inventoryitems"),
    opc(
        "GetTopSellersLast30Days",
        "GET",
        "Collection(game.itemoffer)",
        &[("s_uid", S), ("i32_count", I32), ("s_class", S), ("s_type", S)],
        "itemoffers",
    ),
    opc(
        "GetTopSellersLast7Days",
        "GET",
        "Collection(game.itemoffer)",
        &[("s_uid", S), ("i32_count", I32), ("s_class", S), ("s_type", S)],
        "itemoffers",
    ),
    opr("GetServerTimeInSeconds", "GET", S, &[]),
    opr("LeagueRanking_Settings_GetAll", "GET", S, &[]),
    opr("ItemTemplates_Cache_GetUpdated", "GET", S, &[("s_datetime", S)]),
    opr("OnMainMenu", "GET", S, &[("s_uid", S)]),
    // GetMatchmakingPlaylistsAndSeries queda fuera a propósito: así el pedido falla en el cliente y el juego usa sus
    // modos de configuración (con una lista vacía exitosa las tarjetas de modos quedan vacías).
    // Armería (inventario). Al procesarla, el script inicia sesión en el matchmaking.
    opc(
        "GetItems",
        "GET",
        "Collection(game.inventoryitem)",
        &[("s_uid", S), ("s_type", S), ("s_class", S), ("s_language", S), ("s_fields", S)],
        "inventoryitems",
    ),
];

/// Campos que lee `ServiceOperationResultItems_K.GetItem` (los `d_*` se omiten: no hacen falta).
pub const CAMPOS_ITEM: [&str; 33] = [
    "i64_itemid",
    "i32_templateid",
    "i32_archetypeid",
    "i32_quantity",
    "i32_duration",
    "i32_activation",
    "i32_expiration",
    "i32_charge",
    "i32_max_charge",
    "i32_keytid",
    "i32_enchant_templateid",
    "i32_image_templateid",
    "b_deletable",
    "b_stackable",
    "b_tradable",
    "b_permanent",
    "b_base",
    "b_named",
    "b_starter",
    "b_new",
    "s_name",
    "s_class",
    "s_type",
    "s_subtype",
    "s_description",
    "s_warband",
    "s_unlock_description",
    "s_rarity",
    "s_source_type",
    "s_source_subtype",
    "f_discount",
    "s_reforged",
    "a_contents",
];

/// Tipo OData según el prefijo del nombre (convención del Online Suite: `i32_`, `f_`, `s_`, `b_`...).
pub fn tipo_por_prefijo(nombre: &str) -> &'static str {
    match nombre.split('_').next().unwrap_or("") {
        "i16" => "Edm.Int16",
        "i32" => "Edm.Int32",
        "i64" => "Edm.Int64",
        "f" => "Edm.Double",
        "b" => "Edm.Boolean",
        "d" => "Edm.DateTime",
        "dto" => "Edm.DateTimeOffset",
        _ => "Edm.String",
    }
}

fn nullable(nombre: &str, tipo: &str) -> Value {
    json!({ "Name": nombre, "Type": tipo, "Nullable": true })
}

fn id_no_nulo() -> Value {
    json!({ "Name": "_id", "Type": "Edm.String", "Nullable": false })
}

/// Propiedades del perfil: todas las que el juego mandó alguna vez (el cliente descarta las no declaradas).
fn propiedades_perfil(almacen: &Almacen) -> Vec<Value> {
    let mut nombres: Vec<String> = almacen
        .todos("perfiles")
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|m| m.keys().cloned())
        .filter(|k| k != "_id")
        .collect();
    nombres.sort();
    nombres.dedup();
    std::iter::once(id_no_nulo()).chain(nombres.iter().map(|n| nullable(n, tipo_por_prefijo(n)))).collect()
}

fn operaciones() -> Vec<Value> {
    OPS.iter()
        .map(|o| {
            let mut f = Map::new();
            f.insert("Name".into(), json!(o.nombre));
            if let Some(c) = o.conjunto {
                f.insert("EntitySet".into(), json!(c));
            }
            if let Some(r) = o.retorno {
                f.insert("ReturnType".into(), json!(r));
            }
            f.insert("HttpMethod".into(), json!(o.metodo));
            f.insert("AuthPolicy".into(), json!(POLITICA));
            if !o.parametros.is_empty() {
                let p: Vec<Value> = o.parametros.iter().map(|(n, t)| json!({ "Name": n, "Type": t, "Mode": "In" })).collect();
                f.insert("Parameters".into(), Value::Array(p));
            }
            Value::Object(f)
        })
        .collect()
}

pub fn info_del_servicio(ctx: &Ctx, almacen: &Almacen) -> Value {
    let conjunto = |nombre: &str, tipo: &str| json!({ "Name": nombre, "EntityType": tipo, "AuthPolicy": POLITICA });
    let mut personaje = vec![id_no_nulo(), nullable("s_uid", S), nullable("s_name", S), nullable("s_json", S), nullable("i32_id", I32)];
    personaje.extend((0..10).map(|i| nullable(&format!("s_loadout_{i}"), S)));
    let ofertas: Vec<Value> = CAMPOS_OFERTA
        .iter()
        .map(|n| json!({ "Name": n, "Type": tipo_por_prefijo(n), "Nullable": *n != "i32_offerid" }))
        .collect();
    let items: Vec<Value> = CAMPOS_ITEM
        .iter()
        .map(|n| json!({ "Name": n, "Type": tipo_por_prefijo(n), "Nullable": *n != "i64_itemid" }))
        .collect();
    json!({
        "Host": ctx.cabecera("host").unwrap_or("localhost"),
        "Environment": "PROD",
        "ClientIP": "127.0.0.1",
        "ClientCountryCode": "AR", "ClientCityName": "", "ClientRegionCode": "", "ClientZipCode": "",
        "ClientLatitude": 0, "ClientLongitude": 0, "ClientMetroCode": 0, "ClientAreaCode": 0,
        "UserAgent": ctx.cabecera("user-agent").unwrap_or(""),
        "ServerTime": chrono::Utc::now().timestamp(),
        "ConnectionKeepAliveMS": 20000,
        "Metadata": {
            "DataServiceVersion": "1.0",
            "ClientConfiguration": {
                "MetricsThreshold": "65536", "MetricsPriorityThreshold": "4096",
                "UsageTrackingEnabled": "false", "UsageTrackingMetricsEnabled": "false",
                "UsageTrackingSamplingInterval": "30000", "UsageTrackingMetricsInterval": "300000",
            },
            "Schemas": [{
                "Namespace": "game",
                "EntityTypes": [
                    { "Name": "os_player", "Key": ["_id"], "Properties": [id_no_nulo()] },
                    { "Name": "userprofile", "Key": ["_id"], "Properties": propiedades_perfil(almacen) },
                    { "Name": "character", "Key": ["_id"], "Properties": personaje },
                    { "Name": "image", "Key": ["_id"], "Properties": [id_no_nulo(), nullable("s_path", S), nullable("d_last_update", "Edm.DateTime")] },
                    { "Name": "perk", "Key": ["_id"], "Properties": [id_no_nulo()] },
                    { "Name": "itemoffer", "Key": ["i32_offerid"], "Properties": ofertas },
                    { "Name": "inventoryitem", "Key": ["i64_itemid"], "Properties": items },
                ],
                "ComplexTypes": [
                    { "Name": "ClientInfo", "Properties": [nullable("Host", S), nullable("ClientIP", S), nullable("UserAgent", S), nullable("ServletVersion", S)] },
                    { "Name": "SEMSubmit", "Properties": [nullable("b_confirmed", S), nullable("s_SEMID", S), nullable("s_email", S), nullable("s_facebookID", S), nullable("s_longTermToken", S)] },
                ],
                "EntityContainers": [{
                    "Name": "gameEntities", "IsDefaultEntityContainer": true,
                    "EntitySets": [
                        conjunto("os_players", "game.os_player"),
                        conjunto("userprofiles", "game.userprofile"),
                        conjunto("characters", "game.character"),
                        conjunto("images", "game.image"),
                        conjunto("perks", "game.perk"),
                        conjunto("itemoffers", "game.itemoffer"),
                        conjunto("inventoryitems", "game.inventoryitem"),
                    ],
                    "FunctionImports": operaciones(),
                }],
            }],
        },
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn tipos_por_prefijo() {
        assert_eq!(tipo_por_prefijo("i32_Kills_1001"), "Edm.Int32");
        assert_eq!(tipo_por_prefijo("f_Score"), "Edm.Double");
        assert_eq!(tipo_por_prefijo("b_new"), "Edm.Boolean");
        assert_eq!(tipo_por_prefijo("a_contents"), "Edm.String");
    }

    #[test]
    fn las_operaciones_del_script_estan_en_el_catalogo() {
        let nombres: Vec<&str> = OPS.iter().map(|o| o.nombre).collect();
        for n in ["GetUserStatus", "UserStatus_DS_Get", "GetWallet", "GetItems", "GetItemOffers", "PurchaseItemWithGold"] {
            assert!(nombres.contains(&n), "{n}");
        }
        assert!(!nombres.contains(&"GetMatchmakingPlaylistsAndSeries"));
    }
}
