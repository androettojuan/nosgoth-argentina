//! Lanzador de Nosgoth para el servidor argentino.
//!
//! - Sin argumentos: abre la ventana (Jugar, Mi perfil, Configuración).
//! - `--jugar`: abre la ventana y prepara y abre el juego enseguida (acceso directo del escritorio).
//! - `--perfil`: abre la ventana en "Mi perfil".
//! - `--puente <servidor>`: sin ventana; reenvía localhost:3000 y :80 al servidor mientras el juego esté abierto.

// Sin consola en la versión final (es un programa de ventana).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accesos;
mod ajustes;
mod cliente;
mod foto;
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
        let pestana = if tiene("--perfil") { ui::Pestana::Perfil } else { ui::Pestana::Jugar };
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
