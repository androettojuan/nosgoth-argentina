//! Incrusta el manifiesto de Windows en el ejecutable sin compilador de recursos (rc/windres): arma el `.res` a mano
//! y se lo pasa al enlazador (lld lo acepta como entrada). GPUI necesita los controles comunes v6
//! (`TaskDialogIndirect`) y el DPI por monitor que pide el manifiesto.

use std::path::PathBuf;

const RT_MANIFEST: u16 = 24;
const ID_MANIFIESTO_DEL_EXE: u16 = 1;
const IDIOMA_NEUTRO: u16 = 0;

/// Una entrada de un archivo `.res` (formato de 32 bits) con tipo y nombre numéricos.
fn entrada(tipo: u16, nombre: u16, idioma: u16, datos: &[u8]) -> Vec<u8> {
    let mut r = Vec::new();
    r.extend((datos.len() as u32).to_le_bytes()); // DataSize
    r.extend(32u32.to_le_bytes()); // HeaderSize
    r.extend([0xFF, 0xFF]);
    r.extend(tipo.to_le_bytes());
    r.extend([0xFF, 0xFF]);
    r.extend(nombre.to_le_bytes());
    r.extend(0u32.to_le_bytes()); // DataVersion
    r.extend(0x1030u16.to_le_bytes()); // MemoryFlags: MOVEABLE | PURE | DISCARDABLE
    r.extend(idioma.to_le_bytes());
    r.extend(0u32.to_le_bytes()); // Version
    r.extend(0u32.to_le_bytes()); // Characteristics
    r.extend(datos);
    while r.len() % 4 != 0 {
        r.push(0);
    }
    r
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=recursos/lanzador.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifiesto = std::fs::read("recursos/lanzador.manifest").expect("falta recursos/lanzador.manifest");
    // El .res empieza con una entrada vacía (tipo 0, nombre 0) que lo identifica como de 32 bits.
    let mut res = entrada(0, 0, 0, &[]);
    res.extend(entrada(RT_MANIFEST, ID_MANIFIESTO_DEL_EXE, IDIOMA_NEUTRO, &manifiesto));
    let salida = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("lanzador.res");
    std::fs::write(&salida, res).expect("no pude escribir lanzador.res");
    println!("cargo:rustc-link-arg={}", salida.display());
}
