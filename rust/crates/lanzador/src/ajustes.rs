//! Ajustes del lanzador, guardados en `%APPDATA%\nosgoth-revival\` (la misma carpeta que usaba `jugar.ps1`):
//! `config.json` (opciones), `token.txt` (identidad del jugador) y `servidor.txt` (último servidor que respondió).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    /// Servidor elegido a mano. Vacío: automático (esta PC, la página, el del paquete o el último usado).
    pub servidor: String,
    /// Carpeta de Nosgoth. Vacía: se busca en las bibliotecas de Steam.
    pub carpeta_juego: String,
    /// Idioma del juego (`ENG`, `FRA`, `DEU`...).
    pub idioma: String,
    /// Argumentos extra para Nosgoth.exe (por ejemplo `-log`).
    pub argumentos_extra: String,
    /// Cerrar el lanzador cuando abre el juego.
    pub cerrar_al_jugar: bool,
    /// Crear los accesos directos del escritorio.
    pub accesos_directos: bool,
    /// Opciones para alojar el servidor en esta PC.
    pub alojar: Alojar,
}

/// Opciones del servidor que se aloja desde el lanzador.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alojar {
    /// IP que se les da a los amigos. Vacía: se elige sola (Tailscale, la pública o la de la casa).
    pub ip: String,
    /// Puerto del emulador. 0: el de siempre (3000).
    pub puerto: u16,
    /// Abrir los puertos en el router por UPnP.
    pub abrir_router: bool,
    /// Subir la IP a la página para que los amigos la encuentren solos.
    pub publicar_ip: bool,
    /// Prender también el servidor de partidas del juego.
    pub servidor_partidas: bool,
}

impl Default for Alojar {
    fn default() -> Self {
        Alojar { ip: String::new(), puerto: 0, abrir_router: false, publicar_ip: false, servidor_partidas: true }
    }
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes {
            servidor: String::new(),
            carpeta_juego: String::new(),
            idioma: "ENG".into(),
            argumentos_extra: String::new(),
            cerrar_al_jugar: true,
            accesos_directos: true,
            alojar: Alojar::default(),
        }
    }
}

/// Carpeta de datos del lanzador.
pub fn carpeta() -> PathBuf {
    comun::juego::carpeta_datos_jugador().unwrap_or_else(|| std::env::temp_dir().join("nosgoth-revival"))
}

impl Ajustes {
    fn archivo(dir: &Path) -> PathBuf {
        dir.join("config.json")
    }

    /// Lee los ajustes (si no hay o están dañados, quedan los de fábrica).
    pub fn cargar_de(dir: &Path) -> Ajustes {
        std::fs::read_to_string(Self::archivo(dir))
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn cargar() -> Ajustes {
        Self::cargar_de(&carpeta())
    }

    pub fn guardar_en(&self, dir: &Path) -> Result<()> {
        let texto = serde_json::to_string_pretty(self)?;
        comun::json::escribir_atomico(&Self::archivo(dir), texto.as_bytes()).context("No pude guardar los ajustes")
    }

    pub fn guardar(&self) -> Result<()> {
        self.guardar_en(&carpeta())
    }

    /// Servidor manual sin espacios (vacío = automático).
    pub fn servidor_manual(&self) -> Option<String> {
        let s = self.servidor.trim();
        (!s.is_empty()).then(|| s.to_string())
    }

    pub fn carpeta_manual(&self) -> Option<PathBuf> {
        let c = self.carpeta_juego.trim();
        (!c.is_empty()).then(|| PathBuf::from(c))
    }

    pub fn idioma(&self) -> String {
        let i = self.idioma.trim().to_ascii_uppercase();
        if i.len() == 3 && i.chars().all(|c| c.is_ascii_alphabetic()) { i } else { "ENG".into() }
    }
}

/// Token propio de este jugador: se genera una vez y se reutiliza (identifica su cuenta en el servidor).
pub fn token_en(dir: &Path) -> Result<String> {
    let archivo = dir.join("token.txt");
    if let Ok(t) = std::fs::read_to_string(&archivo) {
        let t = t.trim().trim_start_matches('\u{feff}').to_string();
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let nuevo = comun::aleatorio::hex(16);
    comun::json::escribir_atomico(&archivo, nuevo.as_bytes()).context("No pude guardar el token del jugador")?;
    Ok(nuevo)
}

pub fn token() -> Result<String> {
    token_en(&carpeta())
}

/// Último servidor que respondió.
pub fn ultimo_servidor() -> Option<String> {
    let t = std::fs::read_to_string(carpeta().join("servidor.txt")).ok()?;
    let t = t.trim().trim_start_matches('\u{feff}').to_string();
    (!t.is_empty()).then_some(t)
}

pub fn guardar_ultimo_servidor(servidor: &str) {
    let _ = comun::json::escribir_atomico(&carpeta().join("servidor.txt"), servidor.as_bytes());
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn temporal() -> PathBuf {
        std::env::temp_dir().join(format!("nosgoth-ajustes-{}", comun::aleatorio::hex(6)))
    }

    #[test]
    fn guarda_y_lee() {
        let dir = temporal();
        assert_eq!(Ajustes::cargar_de(&dir), Ajustes::default());
        let a = Ajustes { servidor: " 190.1.2.3 ".into(), idioma: "fra".into(), ..Default::default() };
        a.guardar_en(&dir).unwrap();
        let b = Ajustes::cargar_de(&dir);
        assert_eq!(b, a);
        assert_eq!(b.servidor_manual().as_deref(), Some("190.1.2.3"));
        assert_eq!(b.idioma(), "FRA");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ajustes_viejos_o_incompletos() {
        let dir = temporal();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), r#"{"servidor":"x"}"#).unwrap();
        let a = Ajustes::cargar_de(&dir);
        assert_eq!(a.servidor, "x");
        assert!(a.cerrar_al_jugar);
        assert!(!a.alojar.publicar_ip, "la IP no se publica sin que se elija");
        assert!(!a.alojar.abrir_router, "los puertos del router no se abren sin que se elija");
        std::fs::write(dir.join("config.json"), "{roto").unwrap();
        assert_eq!(Ajustes::cargar_de(&dir), Ajustes::default());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn el_token_se_conserva() {
        let dir = temporal();
        let t = token_en(&dir).unwrap();
        assert_eq!(t.len(), 32);
        assert_eq!(token_en(&dir).unwrap(), t);
        std::fs::remove_dir_all(dir).ok();
    }
}
