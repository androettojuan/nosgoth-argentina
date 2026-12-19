//! Servidor dedicado del juego (`NosgothServidor.exe`): Steam abierto, arranque contra el emulador, parche en memoria
//! y control de que pudo hablar con Steam.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use comun::juego::Juego;
use comun::procesos;

/// Steam tiene que estar abierto antes que el servidor: si no, "Steam Client API initialized 0", el servidor no se
/// registra en el emulador y el juego dice "NoServers". (El juego abre Steam solo; el servidor dedicado no.)
/// `aviso` recibe los mensajes para mostrar.
pub fn asegurar_steam(aviso: &mut dyn FnMut(&str)) {
    if procesos::existe("steam.exe") && !comun::juego::steam_sin_sesion() {
        return;
    }
    if !procesos::existe("steam.exe") {
        aviso("Abriendo Steam (hace falta para el servidor de partidas)...");
        let _ = Command::new("explorer.exe").arg("steam://open/main").spawn();
    }
    aviso("Esperando que Steam inicie sesión...");
    let fin = Instant::now() + Duration::from_secs(120);
    while Instant::now() < fin {
        if procesos::existe("steam.exe") && !comun::juego::steam_sin_sesion() {
            // Recién conectado: le da unos segundos para que termine de cargar.
            std::thread::sleep(Duration::from_secs(5));
            return;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    aviso("Steam sigue sin sesión iniciada: el servidor de partidas no va a poder conectarse a Steam.");
}

/// Cierra el servidor dedicado que hubiera y lo abre de nuevo contra `emulador`.
pub fn iniciar(juego: &Juego, emulador: &str, puerto: u16) -> Result<Child> {
    let exe = juego.exe_servidor();
    if !exe.is_file() {
        bail!("Falta {} (se genera con herramientas\\parchear-exe.js)", exe.display());
    }
    // Sin la caché de plantillas, el servidor carga 0 plantillas y rechaza todo el equipamiento.
    juego.asegurar_cache_plantillas()?;
    if procesos::terminar_todos("NosgothServidor.exe") > 0 {
        std::thread::sleep(Duration::from_secs(2));
    }
    let mut orden = Command::new(&exe);
    orden.current_dir(juego.bin()).args([
        "server",
        "MPFrontEnd?game=BCMPGame.GameInfo_Lobby_K",
        &format!("-port={puerto}"),
        "-unattended",
        // `LOG=` solo elige el archivo; `-log` además abriría una consola.
        "LOG=Servidor.log",
        "-forcelogflush",
        &format!("-phAddress={emulador}"),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const SIN_VENTANA: u32 = 0x0800_0000;
        orden.creation_flags(SIN_VENTANA);
    }
    orden
        .spawn()
        .with_context(|| format!("No pude abrir {}", exe.display()))
}

/// Registro del servidor de partidas (`Mis documentos\My Games\Nosgoth\BCMPGame\Logs\Servidor.log`).
pub fn archivo_log() -> Option<PathBuf> {
    Some(comun::juego::carpeta_logs()?.join("Servidor.log"))
}

/// Espera la línea "Steam Client API initialized N" del registro del servidor (escrita después de `desde`).
/// `Some(true)` si conectó con Steam, `Some(false)` si no, `None` si no apareció a tiempo.
pub fn conecto_con_steam(desde: SystemTime, espera: Duration) -> Option<bool> {
    let log = archivo_log()?;
    let fin = Instant::now() + espera;
    while Instant::now() < fin {
        std::thread::sleep(Duration::from_secs(2));
        let nuevo = std::fs::metadata(&log).and_then(|m| m.modified()).is_ok_and(|m| m >= desde);
        if !nuevo {
            continue;
        }
        let Ok(bytes) = std::fs::read(&log) else { continue };
        let texto = String::from_utf8_lossy(&bytes);
        if let Some(i) = texto.find("Steam Client API initialized ") {
            let resto = &texto[i + "Steam Client API initialized ".len()..];
            return resto.chars().next().map(|c| c != '0');
        }
    }
    None
}
