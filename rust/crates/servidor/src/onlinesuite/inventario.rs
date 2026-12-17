//! Inventario, billetera y compras de cada jugador.

use std::collections::HashSet;

use anyhow::Result;
use serde_json::{Value, json};

use crate::almacen::Almacen;
use crate::registro::Registro;
use crate::tienda::{Oferta, Tienda, clave};

/// Billetera de una cuenta nueva: todo de sobra.
pub fn billetera_inicial() -> Value {
    json!({
        "i64_gold": 99_999_999, "i64_gems": 9_999_999,
        "i64_mats_common": 99_999, "i64_mats_uncommon": 99_999, "i64_mats_rare": 99_999,
        "i64_mats_exotic": 99_999, "i64_mats_mysterious": 99_999,
    })
}

/// Ítem de inventario a partir de una oferta de la tienda.
pub fn item_de_oferta(o: &Oferta, id: &str) -> Value {
    json!({
        "i64_itemid": id, "i32_templateid": o.i32_templateid, "i32_archetypeid": o.i32_archetypeid, "i32_quantity": 1,
        "i32_duration": 0, "i32_activation": 0, "i32_expiration": 0, "i32_charge": 0, "i32_max_charge": 0, "i32_keytid": 0,
        "i32_enchant_templateid": 0, "i32_image_templateid": o.i32_image_templateid, "b_deletable": false,
        "b_stackable": false, "b_tradable": false, "b_permanent": true, "b_base": false, "b_named": false,
        "b_starter": false, "b_new": false, "s_name": o.s_name, "s_class": o.s_class, "s_type": o.s_type,
        "s_subtype": o.s_subtype, "s_description": o.s_description, "s_warband": "", "s_unlock_description": "",
        "s_rarity": o.s_rarity, "s_source_type": "Store", "s_source_subtype": "", "f_discount": 0, "s_reforged": "",
        "a_contents": "[]",
    })
}

fn clave_de_item(i: &Value) -> String {
    let c = |k: &str| i.get(k).and_then(Value::as_str).unwrap_or("");
    clave(c("s_name"), c("s_class"), c("s_type"))
}

fn lista(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        _ => Vec::new(),
    }
}

pub fn leer_inventario(almacen: &Almacen, uid: &str) -> Result<Vec<Value>> {
    Ok(lista(almacen.leer_o("inventarios", uid, json!([]))?))
}

/// Talentos y clases: en el juego original se desbloqueaban subiendo de nivel o se compraban. Como no hay progresión
/// ni pagos, se regala todo lo que falte (sin los Boosters y sin repetir variantes). Devuelve cuántos regaló.
pub fn asegurar_talentos(almacen: &Almacen, tienda: &Tienda, registro: &Registro, uid: &str, maximo: Option<usize>) -> Result<usize> {
    let mut items = leer_inventario(almacen, uid)?;
    let tiene: HashSet<String> = items.iter().map(clave_de_item).collect();
    let faltan: Vec<&Oferta> = tienda
        .ofertas(maximo)
        .into_iter()
        .filter(|o| o.s_type != "Booster")
        .chain(tienda.claves_de_clase())
        .filter(|o| !tiene.contains(&o.clave()))
        .collect();
    if faltan.is_empty() {
        return Ok(0);
    }
    for o in &faltan {
        let mut item = item_de_oferta(o, &format!("9{:015}", o.i32_templateid));
        item["s_source_type"] = json!("Unlock");
        items.push(item);
    }
    almacen.guardar("inventarios", uid, &Value::Array(items))?;
    registro.aviso("inventario", format!("{uid}: regalados {} ítems (todo desbloqueado)", faltan.len()));
    Ok(faltan.len())
}

/// Moneda de una compra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moneda {
    Oro,
    Runas,
}

/// Compra: descuenta oro o runas y agrega el ítem al inventario. Devuelve el resultado de la transacción tal como
/// lo lee el juego (`i32_errorcode` 0 = éxito).
pub fn comprar(almacen: &Almacen, tienda: &Tienda, registro: &Registro, uid: &str, oferta: Option<i64>, moneda: Moneda, maximo: Option<usize>) -> Result<Value> {
    let fallo = |codigo: i32, texto: &str| json!({ "i32_errorcode": codigo, "s_errortext": texto, "i64_txnid": 0 });
    let Some(oferta) = oferta.and_then(|id| tienda.por_id(id, maximo)) else { return Ok(fallo(1, "Oferta inexistente")) };
    let mut billetera = almacen.leer_o("billeteras", uid, billetera_inicial())?;
    let (campo, precio) = match moneda {
        Moneda::Oro => ("i64_gold", oferta.i32_gold),
        Moneda::Runas => ("i64_gems", oferta.i32_gems),
    };
    let saldo = billetera.get(campo).and_then(Value::as_i64).unwrap_or(0);
    if saldo < precio {
        return Ok(fallo(2, "Saldo insuficiente"));
    }
    billetera[campo] = json!(saldo - precio);
    almacen.guardar("billeteras", uid, &billetera)?;

    let mut items = leer_inventario(almacen, uid)?;
    let id = format!("{}{:03}", chrono::Utc::now().timestamp_millis(), items.len() % 1000);
    let existente = items.iter().find(|i| i.get("i32_templateid").and_then(Value::as_i64) == Some(oferta.i32_templateid)).cloned();
    let item = match existente {
        Some(i) => i,
        None => {
            let nuevo = item_de_oferta(oferta, &id);
            items.push(nuevo.clone());
            almacen.guardar("inventarios", uid, &Value::Array(items))?;
            nuevo
        }
    };
    almacen.guardar("transacciones", &id, &json!([item]))?;
    let nombre_moneda = if moneda == Moneda::Oro { "gold" } else { "gems" };
    registro.aviso(
        "tienda",
        format!("{uid} compró {} (plantilla {}) por {precio} {nombre_moneda}", oferta.s_name, oferta.i32_templateid),
    );
    Ok(json!({ "i32_errorcode": 0, "s_errortext": "", "i64_txnid": id.parse::<u64>().unwrap_or(0) }))
}

/// Estadísticas del perfil: las claves con `_inc_` se suman (`i32_inc_Kills_1001` suma a `i32_Kills_1001`), el resto
/// se reemplaza. Las claves `__...` (metadatos de OData) se ignoran.
pub fn aplicar_estadisticas(actual: &mut Value, cambios: &Value) {
    if !actual.is_object() {
        *actual = json!({});
    }
    let Some(cambios) = cambios.as_object() else { return };
    let Some(actual) = actual.as_object_mut() else { return };
    for (k, v) in cambios {
        if k.starts_with("__") {
            continue;
        }
        if k.contains("_inc_") {
            let real = k.replacen("_inc_", "_", 1);
            let numero = |v: Option<&Value>| match v {
                Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
                Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
                Some(Value::Bool(b)) => f64::from(u8::from(*b)),
                _ => 0.0,
            };
            let suma = numero(actual.get(&real)) + numero(Some(v));
            // Enteros como enteros (así el archivo queda igual que con la versión en Node).
            let valor = if suma.fract() == 0.0 && suma.abs() < 9.0e15 { json!(suma as i64) } else { json!(suma) };
            actual.insert(real, valor);
        } else {
            actual.insert(k.clone(), v.clone());
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn almacen() -> Almacen {
        Almacen::en(std::env::temp_dir().join(format!("nosgoth-inv-{}", comun::aleatorio::hex(6))))
    }

    #[test]
    fn regala_todo_una_sola_vez() {
        let a = almacen();
        let t = Tienda::incluida();
        let r = Registro::sin_archivo(false);
        let n = asegurar_talentos(&a, &t, &r, "1001", None).unwrap();
        let sin_boosters = t.ofertas(None).iter().filter(|o| o.s_type != "Booster").count();
        assert_eq!(n, sin_boosters + 7);
        assert_eq!(asegurar_talentos(&a, &t, &r, "1001", None).unwrap(), 0);
        let inv = leer_inventario(&a, "1001").unwrap();
        assert!(inv.iter().all(|i| i["s_source_type"] == "Unlock"));
        assert!(inv.iter().all(|i| i["i64_itemid"].as_str().unwrap().len() == 16));
        std::fs::remove_dir_all(a.dir()).ok();
    }

    #[test]
    fn compra_descuenta_y_guarda() {
        let a = almacen();
        let t = Tienda::incluida();
        let r = Registro::sin_archivo(false);
        let oferta = t.ofertas(None)[0].clone();
        let res = comprar(&a, &t, &r, "7", Some(oferta.i32_offerid), Moneda::Oro, None).unwrap();
        assert_eq!(res["i32_errorcode"], 0);
        let txn = res["i64_txnid"].as_u64().unwrap();
        assert!(txn > 0);
        let billetera = a.leer("billeteras", "7").unwrap().unwrap();
        assert_eq!(billetera["i64_gold"].as_i64().unwrap(), 99_999_999 - oferta.i32_gold);
        assert_eq!(a.leer("transacciones", &txn.to_string()).unwrap().unwrap()[0]["i32_templateid"], oferta.i32_templateid);
        // Comprar de nuevo no duplica el ítem.
        comprar(&a, &t, &r, "7", Some(oferta.i32_offerid), Moneda::Runas, None).unwrap();
        assert_eq!(leer_inventario(&a, "7").unwrap().len(), 1);
        assert_eq!(comprar(&a, &t, &r, "7", Some(-5), Moneda::Oro, None).unwrap()["i32_errorcode"], 1);
        a.guardar("billeteras", "7", &json!({ "i64_gold": 0 })).unwrap();
        assert_eq!(comprar(&a, &t, &r, "7", Some(oferta.i32_offerid), Moneda::Oro, None).unwrap()["i32_errorcode"], 2);
        std::fs::remove_dir_all(a.dir()).ok();
    }

    #[test]
    fn estadisticas_suman_y_reemplazan() {
        let mut p = json!({ "i32_Kills_1001": 3, "s_x": "a" });
        aplicar_estadisticas(&mut p, &json!({ "i32_inc_Kills_1001": 2, "f_inc_Score_1003": 1.5, "s_x": "b", "__metadata": {} }));
        assert_eq!(p, json!({ "i32_Kills_1001": 5, "s_x": "b", "f_Score_1003": 1.5 }));
    }
}
