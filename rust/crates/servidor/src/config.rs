//! Configuración del emulador. Se toma de variables de entorno (las mismas que usaba la versión en Node) y de los
//! argumentos de la línea de comandos.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    /// Dirección donde escuchar. `::` escucha en IPv6 e IPv4 a la vez (el juego usa "localhost", que puede ser ::1).
    pub host: IpAddr,
    /// Puerto principal (Phosphorous y Online Suite). 0 = cualquiera libre (pruebas).
    pub puerto: u16,
    /// Puerto extra para los avatares: el juego los pide ignorando el puerto de la URL (va al 80).
    pub puerto_avatares: Option<u16>,
    /// Demora antes de contestar el login de Steam (el script consulta el estado SEM poco después y se rinde si no llegó).
    pub demora_login: Duration,
    /// Demora de la lista de modos de juego (si existiera en el catálogo).
    pub demora_playlists: Duration,
    /// Si el servidor dedicado no contesta la validación de un ticket en este tiempo, se reserva igual.
    pub espera_validacion: Duration,
    /// IP de esta PC en la red de la casa: se la da a los jugadores que se conectan desde la misma red.
    pub ip_local: Option<Ipv4Addr>,
    /// Puerta de enlace de la casa (por defecto, la .1 de la red de `ip_local`).
    pub ip_puerta: Option<Ipv4Addr>,
    /// IP del servidor de partidas para los jugadores de afuera (la pública o la de Tailscale).
    pub ip_servidor_juego: Option<String>,
    /// Carpeta con `datos/` (usuarios, inventarios...) y `logs/`.
    pub raiz: PathBuf,
    /// Escribir el registro en la consola (las pruebas lo apagan).
    pub consola: bool,
}

fn entorno<T: std::str::FromStr>(nombre: &str) -> Option<T> {
    std::env::var(nombre).ok().and_then(|v| v.trim().parse().ok())
}

fn milisegundos(nombre: &str, por_defecto: u64) -> Duration {
    Duration::from_millis(entorno(nombre).unwrap_or(por_defecto))
}

impl Config {
    /// Valores por defecto, con los cambios que pidan las variables de entorno:
    /// `PUERTO`, `PUERTO_AVATARES` (0 = no escuchar), `HOST`, `DEMORA_LOGIN_MS`, `DEMORA_PLAYLISTS_MS`,
    /// `ESPERA_VALIDACION_MS`, `IP_LOCAL`, `IP_PUERTA`, `IP_SERVIDOR_JUEGO`.
    pub fn desde_entorno(raiz: PathBuf) -> Config {
        let puerto = entorno("PUERTO").unwrap_or(comun::PUERTO_EMULADOR);
        let avatares: u16 = entorno("PUERTO_AVATARES").unwrap_or(comun::PUERTO_AVATARES);
        Config {
            host: entorno("HOST").unwrap_or(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            puerto,
            puerto_avatares: (avatares != 0 && avatares != puerto).then_some(avatares),
            demora_login: milisegundos("DEMORA_LOGIN_MS", 0),
            demora_playlists: milisegundos("DEMORA_PLAYLISTS_MS", 8000),
            espera_validacion: milisegundos("ESPERA_VALIDACION_MS", 3000),
            ip_local: entorno("IP_LOCAL"),
            ip_puerta: entorno("IP_PUERTA"),
            ip_servidor_juego: std::env::var("IP_SERVIDOR_JUEGO").ok().filter(|s| !s.trim().is_empty()),
            raiz,
            consola: true,
        }
    }

    /// Configuración para pruebas: solo esta PC, puerto libre, sin avatares ni demoras, sin consola.
    pub fn para_pruebas(raiz: PathBuf) -> Config {
        Config {
            host: IpAddr::V4(Ipv4Addr::LOCALHOST),
            puerto: 0,
            puerto_avatares: None,
            demora_login: Duration::ZERO,
            demora_playlists: Duration::ZERO,
            espera_validacion: Duration::from_millis(200),
            ip_local: None,
            ip_puerta: None,
            ip_servidor_juego: None,
            raiz,
            consola: false,
        }
    }

    pub fn dir_datos(&self) -> PathBuf {
        self.raiz.join("datos")
    }

    pub fn dir_logs(&self) -> PathBuf {
        self.raiz.join("logs")
    }

    /// Respuestas fijas del Online Suite que se pueden editar sin tocar código: `os-respuestas/<operación>.json`.
    pub fn dir_respuestas_fijas(&self) -> PathBuf {
        self.raiz.join("os-respuestas")
    }
}

/// Carpeta de trabajo por defecto: la primera que ya tenga `datos/` entre la actual, `./servidor` y las de al lado
/// del programa. Si no hay ninguna, `servidor/` al lado de la carpeta del programa.
pub fn raiz_por_defecto() -> PathBuf {
    let actual = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let exe = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let mut candidatas = vec![actual.clone(), actual.join("servidor")];
    if let Some(exe) = &exe {
        candidatas.push(exe.join("..").join("servidor"));
        candidatas.push(exe.join("servidor"));
        candidatas.push(exe.clone());
    }
    candidatas
        .into_iter()
        .find(|c| c.join("datos").is_dir())
        .or_else(|| exe.map(|e| e.join("..").join("servidor")))
        .unwrap_or(actual)
}
