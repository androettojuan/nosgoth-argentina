//! Parche de bytes del cliente: hace que el juego hable con este servidor en lugar del oficial.
//!
//! Formato de `parche-cliente.txt` (una línea por cambio, `#` para comentarios):
//! `<archivo> <offset hex> <bytes originales hex> <bytes nuevos hex>`.
//! Antes de tocar un archivo se guarda una copia `<archivo>.original`.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// El parche del repositorio, incluido en el programa (así el lanzador es un solo archivo).
pub const PARCHE_INCLUIDO: &str = include_str!("../../../../parche-cliente.txt");

/// Un cambio de bytes en un archivo del juego.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cambio {
    pub archivo: String,
    pub offset: usize,
    pub original: Vec<u8>,
    pub nuevo: Vec<u8>,
}

/// Qué pasó con cada archivo al aplicar el parche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resultado {
    pub archivo: String,
    /// Cambios escritos ahora.
    pub aplicados: usize,
    /// Cambios que ya estaban hechos.
    pub ya_estaban: usize,
}

fn hex_a_bytes(texto: &str) -> Result<Vec<u8>> {
    if texto.len() % 2 != 0 {
        bail!("cantidad impar de dígitos hexadecimales: {texto}");
    }
    (0..texto.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&texto[i..i + 2], 16).with_context(|| format!("byte inválido en {texto}")))
        .collect()
}

/// Lee el texto del parche.
pub fn leer(texto: &str) -> Result<Vec<Cambio>> {
    let mut cambios = Vec::new();
    for (n, linea) in texto.lines().enumerate() {
        let linea = linea.trim();
        if linea.is_empty() || linea.starts_with('#') {
            continue;
        }
        let partes: Vec<&str> = linea.split_whitespace().collect();
        let [archivo, offset, original, nuevo] = partes[..] else {
            bail!("parche, línea {}: se esperaban 4 columnas", n + 1);
        };
        let cambio = Cambio {
            archivo: archivo.to_string(),
            offset: usize::from_str_radix(offset, 16).with_context(|| format!("parche, línea {}: offset", n + 1))?,
            original: hex_a_bytes(original).with_context(|| format!("parche, línea {}", n + 1))?,
            nuevo: hex_a_bytes(nuevo).with_context(|| format!("parche, línea {}", n + 1))?,
        };
        if cambio.original.len() != cambio.nuevo.len() {
            bail!("parche, línea {}: los bytes originales y nuevos tienen distinto largo", n + 1);
        }
        cambios.push(cambio);
    }
    Ok(cambios)
}

/// Aplica los cambios sobre los archivos de `bin` (`Binaries\Win32`).
///
/// Si un archivo no coincide ni con los bytes originales ni con los nuevos, no se toca nada de ese archivo y se
/// devuelve un error (Steam lo actualizó o lo verificó, o es otra versión del juego).
pub fn aplicar(bin: &Path, cambios: &[Cambio]) -> Result<Vec<Resultado>> {
    let mut por_archivo: BTreeMap<&str, Vec<&Cambio>> = BTreeMap::new();
    for c in cambios {
        por_archivo.entry(&c.archivo).or_default().push(c);
    }
    let mut resultados = Vec::new();
    for (archivo, cambios) in por_archivo {
        let ruta = bin.join(archivo);
        let mut bytes = std::fs::read(&ruta).with_context(|| format!("No pude leer {}", ruta.display()))?;
        let mut pendientes = Vec::new();
        let mut ya_estaban = 0;
        for c in &cambios {
            let actual = bytes.get(c.offset..c.offset + c.original.len());
            match actual {
                Some(a) if a == c.nuevo.as_slice() => ya_estaban += 1,
                Some(a) if a == c.original.as_slice() => pendientes.push(*c),
                _ => bail!(
                    "No reconozco esta versión de {archivo} (offset {:x}). ¿Steam lo actualizó o lo verificó?",
                    c.offset
                ),
            }
        }
        if !pendientes.is_empty() {
            let copia = bin.join(format!("{archivo}.original"));
            if !copia.exists() {
                std::fs::copy(&ruta, &copia).with_context(|| format!("No pude guardar la copia {}", copia.display()))?;
            }
            for c in &pendientes {
                bytes[c.offset..c.offset + c.nuevo.len()].copy_from_slice(&c.nuevo);
            }
            crate::json::escribir_atomico(&ruta, &bytes)
                .with_context(|| format!("No pude escribir {} (¿el juego está abierto?)", ruta.display()))?;
        }
        resultados.push(Resultado { archivo: archivo.to_string(), aplicados: pendientes.len(), ya_estaban });
    }
    Ok(resultados)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_parche_incluido_se_lee() {
        let cambios = leer(PARCHE_INCLUIDO).unwrap();
        assert!(cambios.len() >= 10);
        assert!(cambios.iter().any(|c| c.archivo == "Nosgoth.exe"));
        assert!(cambios.iter().any(|c| c.archivo == "PhosphorousLauncherComponent.dll"));
    }

    #[test]
    fn rechaza_lineas_mal_formadas() {
        assert!(leer("Nosgoth.exe 10 aa").is_err());
        assert!(leer("Nosgoth.exe 10 aabb cc").is_err());
        assert!(leer("Nosgoth.exe zz aa bb").is_err());
        assert!(leer("# comentario\n\n").unwrap().is_empty());
    }

    #[test]
    fn aplica_una_vez_y_guarda_copia() {
        let dir = std::env::temp_dir().join(format!("nosgoth-parche-{}", crate::aleatorio::hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.bin"), [0u8, 1, 2, 3, 4, 5]).unwrap();
        let cambios = leer("a.bin 2 0203 aabb\na.bin 5 05 ff").unwrap();

        let r = aplicar(&dir, &cambios).unwrap();
        assert_eq!(r, vec![Resultado { archivo: "a.bin".into(), aplicados: 2, ya_estaban: 0 }]);
        assert_eq!(std::fs::read(dir.join("a.bin")).unwrap(), vec![0, 1, 0xaa, 0xbb, 4, 0xff]);
        assert_eq!(std::fs::read(dir.join("a.bin.original")).unwrap(), vec![0, 1, 2, 3, 4, 5]);

        let r = aplicar(&dir, &cambios).unwrap();
        assert_eq!(r[0].aplicados, 0);
        assert_eq!(r[0].ya_estaban, 2);

        std::fs::write(dir.join("a.bin"), [9u8; 6]).unwrap();
        assert!(aplicar(&dir, &cambios).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
