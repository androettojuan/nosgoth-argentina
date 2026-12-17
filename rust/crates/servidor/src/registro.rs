//! Registro de todo lo que pasa: una línea por evento en la consola y en `logs/trafico-<fecha>.jsonl`.
//! El archivo sirve para estudiar pedidos nuevos del juego (las rutas que no se conocen quedan marcadas).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value};

pub struct Registro {
    archivo: Option<(PathBuf, Mutex<File>)>,
    consola: bool,
}

impl Registro {
    /// Crea `dir/trafico-AAAA-MM-DD-HH-MM-SS.jsonl` (hora UTC, como la versión en Node).
    pub fn en(dir: &Path, consola: bool) -> std::io::Result<Registro> {
        std::fs::create_dir_all(dir)?;
        let nombre = format!("trafico-{}.jsonl", chrono::Utc::now().format("%Y-%m-%d-%H-%M-%S"));
        let ruta = dir.join(nombre);
        let f = OpenOptions::new().create(true).append(true).open(&ruta)?;
        Ok(Registro { archivo: Some((ruta, Mutex::new(f))), consola })
    }

    /// Sin archivo (pruebas, o si no se pudo crear).
    pub fn sin_archivo(consola: bool) -> Registro {
        Registro { archivo: None, consola }
    }

    pub fn ruta(&self) -> Option<&Path> {
        self.archivo.as_ref().map(|(r, _)| r.as_path())
    }

    /// Registra un evento: `tipo` corto (http, os, ws-abre...), un resumen legible y datos extra para el archivo.
    pub fn evento(&self, tipo: &str, resumen: impl AsRef<str>, datos: Value) {
        let resumen = resumen.as_ref();
        if self.consola {
            println!("[{}] {:<10} {}", chrono::Local::now().format("%H:%M:%S%.3f"), tipo, resumen);
        }
        let Some((_, archivo)) = &self.archivo else { return };
        let mut linea = Map::new();
        linea.insert("t".into(), Value::String(chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()));
        linea.insert("tipo".into(), Value::String(tipo.into()));
        linea.insert("resumen".into(), Value::String(resumen.into()));
        if let Value::Object(extra) = datos {
            linea.extend(extra);
        }
        let mut texto = Value::Object(linea).to_string();
        texto.push('\n');
        let mut f = archivo.lock().unwrap_or_else(|e| e.into_inner());
        // Un fallo al escribir el registro no puede tirar el servidor.
        let _ = f.write_all(texto.as_bytes());
    }

    /// Solo un resumen, sin datos extra.
    pub fn aviso(&self, tipo: &str, resumen: impl AsRef<str>) {
        self.evento(tipo, resumen, Value::Null);
    }
}

/// Recorta un texto a `n` caracteres (sin cortar un carácter por la mitad).
pub fn recortar(texto: &str, n: usize) -> &str {
    match texto.char_indices().nth(n) {
        Some((i, _)) => &texto[..i],
        None => texto,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn recorta_sin_romper_caracteres() {
        assert_eq!(recortar("ñandú", 3), "ñan");
        assert_eq!(recortar("ab", 10), "ab");
    }

    #[test]
    fn escribe_una_linea_json_por_evento() {
        let dir = std::env::temp_dir().join(format!("nosgoth-reg-{}", comun::aleatorio::hex(6)));
        let r = Registro::en(&dir, false).unwrap();
        r.evento("http", "GET /x -> 200", serde_json::json!({ "metodo": "GET" }));
        r.aviso("aviso", "hola");
        let texto = std::fs::read_to_string(r.ruta().unwrap()).unwrap();
        let lineas: Vec<Value> = texto.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lineas.len(), 2);
        assert_eq!(lineas[0]["tipo"], "http");
        assert_eq!(lineas[0]["metodo"], "GET");
        assert_eq!(lineas[1]["resumen"], "hola");
        drop(r);
        std::fs::remove_dir_all(dir).ok();
    }
}
