//! Lanzador de Nosgoth para el servidor argentino.
//!
//! - Sin argumentos: abre la ventana (Jugar, Servidor, Mi perfil, Configuración).
//! - `--jugar`: abre la ventana y prepara y abre el juego enseguida (acceso directo del escritorio).
//! - `--perfil`: abre la ventana en "Mi perfil".
//! - `--servidor`: abre la ventana en "Servidor".
//! - `--salir`: cierra el lanzador que esté abierto (queda en la bandeja al cerrar la ventana).
//! - `--firewall <puerto>`: sin ventana; crea las reglas del firewall (lo usa la ventana, ya como administrador).
//! - `--puente <servidor>`: sin ventana; reenvía localhost:3000 y :80 al servidor mientras el juego esté abierto.

// Sin consola en la versión final (es un programa de ventana).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accesos;
mod ajustes;
mod alojar;
mod cliente;
mod foto;
#[cfg(windows)]
mod bandeja;
mod preparacion;
mod puente;
#[cfg(windows)]
mod ui;

/// Muestra un error aunque no haya consola.
fn mostrar_error(texto: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        // SAFETY: MessageBoxW con cadenas que viven durante la llamada y sin ventana dueña.
        unsafe {
            MessageBoxW(None, &HSTRING::from(texto), &HSTRING::from("Nosgoth Argentina"), MB_OK | MB_ICONERROR);
        }
    }
    eprintln!("{texto}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tiene = |a: &str| args.iter().any(|x| x.eq_ignore_ascii_case(a));

    if let Some(i) = args.iter().position(|a| a.eq_ignore_ascii_case("--firewall")) {
        let puerto = args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(comun::PUERTO_EMULADOR);
        alojar::firewall_como_administrador(puerto);
        return;
    }

    if let Some(i) = args.iter().position(|a| a.eq_ignore_ascii_case("--puente")) {
        let Some(servidor) = args.get(i + 1) else {
            mostrar_error("Falta el servidor: --puente <IP>");
            std::process::exit(2);
        };
        if let Err(e) = puente::mientras_corra_el_juego(servidor) {
            mostrar_error(&format!("{e:#}"));
            std::process::exit(1);
        }
        return;
    }

    #[cfg(windows)]
    {
        let (pestana, pedido) = if tiene("--perfil") {
            (ui::Pestana::Perfil, bandeja::Accion::Perfil)
        } else if tiene("--servidor") {
            (ui::Pestana::Servidor, bandeja::Accion::Servidor)
        } else if tiene("--jugar") {
            (ui::Pestana::Jugar, bandeja::Accion::Jugar)
        } else {
            (ui::Pestana::Jugar, bandeja::Accion::Abrir)
        };
        if tiene("--salir") {
            // Cierra el lanzador que esté abierto (con su servidor, si aloja).
            bandeja::avisar_a_la_otra_copia(bandeja::Accion::Salir);
            return;
        }
        // Ya hay un lanzador abierto (quizás escondido en la bandeja): que se muestre ese.
        if bandeja::avisar_a_la_otra_copia(pedido) {
            return;
        }
        if let Err(e) = ui::abrir(pestana, tiene("--jugar")) {
            mostrar_error(&format!("{e:#}"));
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = tiene;
        mostrar_error("El lanzador solo funciona en Windows.");
    }
}
