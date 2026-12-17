//! Datos guardados de cada jugador, en archivos JSON dentro de `datos/<tipo>/<id>.json`
//! (inventarios, personajes, perfiles, billeteras, transacciones). Mismo formato que la versión en Node.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result};
use serde_json::Value;

pub struct Almacen {
    dir: PathBuf,
    /// Las operaciones del Online Suite leen, cambian y guardan archivos: se hacen de a una (como en Node, que
    /// atendía un pedido por vez), así dos pedidos simultáneos no se pisan.
    turno: Mutex<()>,
}

/// Deja solo letras, números, `_`, `.` y `-` (el id viene del juego y no puede salir de la carpeta).
pub fn nombre_seguro(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') { c } else { '_' }).collect()
}

impl Almacen {
    pub fn en(dir: PathBuf) -> Almacen {
        Almacen { dir, turno: Mutex::new(()) }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Toma el turno para una operación que lee y guarda.
    pub fn turno(&self) -> MutexGuard<'_, ()> {
        self.turno.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ruta(&self, tipo: &str, id: &str) -> PathBuf {
        self.dir.join(tipo).join(format!("{}.json", nombre_seguro(id)))
    }

    /// Lee `datos/<tipo>/<id>.json`. `None` si no existe; error si está roto (no se pisa un archivo dañado).
    pub fn leer(&self, tipo: &str, id: &str) -> Result<Option<Value>> {
        let ruta = self.ruta(tipo, id);
        match std::fs::read_to_string(&ruta) {
            Ok(texto) => {
                let texto = texto.trim_start_matches('\u{feff}');
                serde_json::from_str(texto).map(Some).with_context(|| format!("{} está dañado", ruta.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("No pude leer {}", ruta.display())),
        }
    }

    /// Como [`leer`](Self::leer), con un valor por defecto si no existe.
    pub fn leer_o(&self, tipo: &str, id: &str, por_defecto: Value) -> Result<Value> {
        Ok(self.leer(tipo, id)?.unwrap_or(por_defecto))
    }

    /// Guarda `datos/<tipo>/<id>.json` de forma segura (archivo temporal y reemplazo).
    pub fn guardar(&self, tipo: &str, id: &str, valor: &Value) -> Result<()> {
        let ruta = self.ruta(tipo, id);
        comun::json::escribir_atomico(&ruta, comun::json::bonito(valor).as_bytes())
            .with_context(|| format!("No pude guardar {}", ruta.display()))
    }

    /// Todos los objetos guardados de un tipo (los archivos dañados se saltean).
    pub fn todos(&self, tipo: &str) -> Vec<Value> {
        let Ok(entradas) = std::fs::read_dir(self.dir.join(tipo)) else { return Vec::new() };
        let mut nombres: Vec<PathBuf> = entradas.filter_map(|e| e.ok().map(|e| e.path())).collect();
        nombres.sort();
        nombres
            .into_iter()
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .filter_map(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .collect()
    }

    /// Texto de un archivo de ajustes de `datos/` (por ejemplo `formato-ofertas.txt`), sin espacios alrededor.
    pub fn ajuste(&self, nombre: &str) -> Option<String> {
        let t = std::fs::read_to_string(self.dir.join(nombre)).ok()?;
        let t = t.trim().to_string();
        (!t.is_empty()).then_some(t)
    }

    pub fn archivo_usuarios(&self) -> PathBuf {
        self.dir.join("usuarios.json")
    }

    pub fn archivo_avatar(&self, sem_id: u64) -> PathBuf {
        self.dir.join("avatares").join(format!("{sem_id}.png"))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn temporal() -> Almacen {
        Almacen::en(std::env::temp_dir().join(format!("nosgoth-almacen-{}", comun::aleatorio::hex(6))))
    }

    #[test]
    fn guarda_y_lee() {
        let a = temporal();
        assert_eq!(a.leer("perfiles", "1001").unwrap(), None);
        a.guardar("perfiles", "1001", &json!({ "x": 1 })).unwrap();
        assert_eq!(a.leer("perfiles", "1001").unwrap(), Some(json!({ "x": 1 })));
        assert_eq!(a.todos("perfiles"), vec![json!({ "x": 1 })]);
        std::fs::remove_dir_all(a.dir()).ok();
    }

    #[test]
    fn los_ids_no_salen_de_la_carpeta() {
        assert_eq!(nombre_seguro("../../x"), ".._.._x");
        assert_eq!(nombre_seguro("1796896125982001"), "1796896125982001");
        assert_eq!(nombre_seguro("a b'c"), "a_b_c");
    }

    #[test]
    fn un_archivo_danado_da_error() {
        let a = temporal();
        std::fs::create_dir_all(a.dir().join("inventarios")).unwrap();
        std::fs::write(a.dir().join("inventarios").join("1.json"), "{roto").unwrap();
        assert!(a.leer("inventarios", "1").is_err());
        std::fs::remove_dir_all(a.dir()).ok();
    }
}
