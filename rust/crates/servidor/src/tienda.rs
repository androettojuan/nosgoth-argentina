//! Catálogo de la tienda: una oferta por cada plantilla de ítem comprable del juego.
//!
//! `volcados\plantillas.tsv` sale de la caché de plantillas original del juego
//! (`BCMPGame\Cache\DefaultTemplateCache_prodnet.sav`, volcada con `herramientas\volcar-plantillas.py`);
//! `volcados\arquetipos.tsv` da los nombres internos. Los dos van incluidos en el programa.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

const PLANTILLAS: &str = include_str!("../../../../volcados/plantillas.tsv");
const ARQUETIPOS: &str = include_str!("../../../../volcados/arquetipos.tsv");
/// Plantillas para las que el juego no trae icono (casi todas son variantes Uncommon/Rare de otro ítem).
const SIN_ICONO: &str = include_str!("../../../../servidor/sin-icono.txt");

/// Tipos que no se venden sueltos (cofres, llaves, cupones, ítems internos).
const EXCLUIDOS: [&str; 9] = [
    "RandomProperty",
    "OnlineItem",
    "WarbandReservation",
    "Chest",
    "Key",
    "ClassAccessKey",
    "ClassUnlockToken",
    "RunestoneDiscountCoupon",
    "NameTag",
];

/// Precio en oro y runas según la rareza.
fn precio(rareza: &str) -> (i64, i64) {
    match rareza {
        "Uncommon" => (1000, 100),
        "Rare" => (2000, 200),
        "Epic" => (4000, 400),
        "Exotic" => (8000, 800),
        "Mysterious" => (6000, 600),
        _ => (500, 50),
    }
}

fn orden_rareza(rareza: &str) -> i64 {
    match rareza {
        "Uncommon" => 1,
        "Rare" => 2,
        "Epic" => 3,
        "Exotic" => 4,
        "Mysterious" => 5,
        _ => 0,
    }
}

/// Una oferta, con los campos que lee el juego. El orden de los campos es el de la respuesta.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Oferta {
    pub i32_templateid: i64,
    pub i32_archetypeid: i64,
    pub b_permanent: bool,
    pub b_active: bool,
    pub i32_quantity: i64,
    pub i32_duration: i64,
    pub i32_expiry: i64,
    pub s_name: String,
    pub s_description: String,
    pub s_unlock_description: String,
    pub s_class: String,
    pub s_type: String,
    pub s_subtype: String,
    pub i32_offerid: i64,
    pub i32_gold: i64,
    pub i32_gems: i64,
    pub b_already_rented_gold: bool,
    pub b_already_rented_gems: bool,
    pub s_rarity: String,
    pub i32_starttime: i64,
    pub i32_endtime: i64,
    pub i32_purchase_limit: i64,
    pub i32_purchase_count: i64,
    pub i32_image_templateid: i64,
    pub s_img: String,
    /// Sub-ítems: texto JSON que el script parsea con GetJsonObject (lee i32_templateid, b_permanent, i32_duration).
    pub a_templates: String,
}

/// Nombres de los campos de una oferta, en orden (para describir el tipo en el catálogo del Online Suite).
pub const CAMPOS_OFERTA: [&str; 26] = [
    "i32_templateid",
    "i32_archetypeid",
    "b_permanent",
    "b_active",
    "i32_quantity",
    "i32_duration",
    "i32_expiry",
    "s_name",
    "s_description",
    "s_unlock_description",
    "s_class",
    "s_type",
    "s_subtype",
    "i32_offerid",
    "i32_gold",
    "i32_gems",
    "b_already_rented_gold",
    "b_already_rented_gems",
    "s_rarity",
    "i32_starttime",
    "i32_endtime",
    "i32_purchase_limit",
    "i32_purchase_count",
    "i32_image_templateid",
    "s_img",
    "a_templates",
];

/// Identidad de un ítem para el jugador: dos plantillas con el mismo nombre, clase y tipo se ven y funcionan igual.
pub fn clave(nombre: &str, clase: &str, tipo: &str) -> String {
    format!("{nombre}|{clase}|{tipo}")
}

impl Oferta {
    pub fn clave(&self) -> String {
        clave(&self.s_name, &self.s_class, &self.s_type)
    }

    fn vendible(&self) -> bool {
        !EXCLUIDOS.contains(&self.s_type.as_str())
    }
}

pub struct Tienda {
    /// Catálogo interno, sin repetidos (incluye las llaves de clase, que no se venden pero se regalan).
    catalogo: Vec<Oferta>,
}

impl Tienda {
    /// Catálogo armado con los volcados incluidos en el programa.
    pub fn incluida() -> Tienda {
        Tienda::desde_textos(PLANTILLAS, ARQUETIPOS, SIN_ICONO)
    }

    pub fn desde_textos(plantillas: &str, arquetipos: &str, sin_icono: &str) -> Tienda {
        let columnas = |l: &str| l.split('\t').map(str::to_string).collect::<Vec<_>>();
        let nombres: HashMap<i64, String> = arquetipos
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| {
                let c = columnas(l);
                let id = c.first()?.trim().parse().ok()?;
                let nombre = c.get(2).map(|r| r.rsplit('.').next().unwrap_or("").to_string()).unwrap_or_default();
                Some((id, nombre))
            })
            .collect();
        let sin_icono: HashSet<i64> = sin_icono.split_whitespace().filter_map(|s| s.parse().ok()).collect();

        let mut lista = Vec::new();
        for linea in plantillas.lines().filter(|l| !l.trim().is_empty()) {
            let c = columnas(linea);
            let col = |i: usize| c.get(i).map(|s| s.trim_end_matches('\r').to_string()).unwrap_or_default();
            let t: i64 = col(0).trim().parse().unwrap_or(0);
            let a: i64 = col(1).trim().parse().unwrap_or(0);
            let tipo = col(3);
            // Las llaves de clase no se venden, pero se regalan (ver `claves_de_clase`): quedan en el catálogo interno.
            if t == 0 || a == 0 || tipo.is_empty() || (EXCLUIDOS.contains(&tipo.as_str()) && tipo != "ClassAccessKey") {
                continue;
            }
            let rareza = if col(6).is_empty() { "Common".to_string() } else { col(6) };
            let (oro, gemas) = precio(&rareza);
            let nombre = [col(10), nombres.get(&a).cloned().unwrap_or_default()]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{tipo} {t}"));
            let descripcion = [col(11), col(9)].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
            lista.push(Oferta {
                i32_templateid: t,
                i32_archetypeid: a,
                b_permanent: true,
                b_active: true,
                i32_quantity: 1,
                i32_duration: 0,
                i32_expiry: 0,
                s_name: nombre,
                s_description: descripcion,
                s_unlock_description: String::new(),
                s_class: col(5),
                s_type: tipo,
                s_subtype: col(4),
                i32_offerid: t,
                i32_gold: oro,
                i32_gems: gemas,
                b_already_rented_gold: false,
                b_already_rented_gems: false,
                s_rarity: rareza,
                i32_starttime: 0,
                i32_endtime: 0,
                i32_purchase_limit: 0,
                i32_purchase_count: 0,
                i32_image_templateid: t,
                s_img: String::new(),
                a_templates: serde_json::json!([{ "i32_templateid": t, "b_permanent": true, "i32_duration": 0 }]).to_string(),
            });
        }

        // El catálogo original trae el mismo ítem varias veces (una plantilla por rareza, reediciones de eventos...).
        // Acá no hay bonificaciones por rareza, así que son idénticos: queda uno solo por nombre, clase y tipo.
        // Se elige el que tiene icono, después el que tiene descripción y, entre esos, el de menor rareza (el ítem base).
        let puntaje = |o: &Oferta| {
            (if sin_icono.contains(&o.i32_templateid) { 0 } else { 1000 }) + (if o.s_description.is_empty() { 0 } else { 100 })
                - orden_rareza(&o.s_rarity)
        };
        let mut mejor: HashMap<String, usize> = HashMap::new();
        for (i, o) in lista.iter().enumerate() {
            match mejor.get(&o.clave()) {
                Some(&j) if puntaje(&lista[j]) >= puntaje(o) => {}
                _ => {
                    mejor.insert(o.clave(), i);
                }
            }
        }
        let catalogo = lista.iter().enumerate().filter(|(i, o)| mejor.get(&o.clave()) == Some(i)).map(|(_, o)| o.clone()).collect();
        Tienda { catalogo }
    }

    /// Ofertas a la venta, en orden. `maximo` limita la cantidad (pruebas: `datos/max-ofertas.txt`).
    pub fn ofertas(&self, maximo: Option<usize>) -> Vec<&Oferta> {
        let vendibles = self.catalogo.iter().filter(|o| o.vendible());
        match maximo {
            Some(n) if n > 0 => vendibles.take(n).collect(),
            _ => vendibles.collect(),
        }
    }

    pub fn por_id(&self, id: i64, maximo: Option<usize>) -> Option<&Oferta> {
        self.ofertas(maximo).into_iter().find(|o| o.i32_offerid == id)
    }

    /// Llaves de acceso de cada clase ("allows you to play as the X class while in your inventory"): Prophet,
    /// Vanguard, Scout, Beastmaster, Sentinel, Summoner y Deceiver. Sin el artefacto genérico "Class Unlock Artifact".
    pub fn claves_de_clase(&self) -> Vec<&Oferta> {
        self.catalogo.iter().filter(|o| o.s_type == "ClassAccessKey" && o.s_class != "ClassAccessKey").collect()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn catalogo_incluido_sin_repetidos() {
        let t = Tienda::incluida();
        let ofertas = t.ofertas(None);
        // Mismos números que la versión en Node después de sacar los repetidos.
        assert_eq!(ofertas.len(), 644);
        assert_eq!(t.claves_de_clase().len(), 7);
        let claves: HashSet<String> = ofertas.iter().map(|o| o.clave()).collect();
        assert_eq!(claves.len(), ofertas.len());
        assert!(ofertas.iter().all(|o| !EXCLUIDOS.contains(&o.s_type.as_str())));
    }

    #[test]
    fn elige_la_variante_con_icono() {
        let t = Tienda::incluida();
        let buscar = |n: &str| t.ofertas(None).into_iter().find(|o| o.s_name == n).map(|o| (o.i32_templateid, o.s_rarity.clone()));
        assert_eq!(buscar("Explosive Shot"), Some((124, "Common".to_string())));
        assert_eq!(buscar("Swiftbow"), Some((193, "Common".to_string())));
        assert_eq!(buscar("Repeater"), Some((117, "Common".to_string())));
    }

    #[test]
    fn limite_y_busqueda() {
        let t = Tienda::incluida();
        assert_eq!(t.ofertas(Some(5)).len(), 5);
        let primera = t.ofertas(None)[0].i32_offerid;
        assert!(t.por_id(primera, None).is_some());
        assert!(t.por_id(-1, None).is_none());
    }

    #[test]
    fn la_oferta_se_serializa_con_los_campos_en_orden() {
        let t = Tienda::incluida();
        let v = serde_json::to_value(t.ofertas(None)[0]).unwrap();
        let campos: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(campos, CAMPOS_OFERTA);
    }
}
