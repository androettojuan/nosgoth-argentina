//! Interfaz gráfica del lanzador (GPUI).

mod entrada;
mod tema;
mod ventana;

use std::rc::Rc;

use anyhow::{Context as _, Result};
use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

pub use ventana::Pestana;

/// Abre la ventana y corre hasta que se cierre. `jugar_al_abrir`: aprieta "Jugar" solo (acceso directo).
pub fn abrir(pestana: Pestana, jugar_al_abrir: bool) -> Result<()> {
    let plataforma = gpui_platform_windows::WindowsPlatform::new(false).context("No pude iniciar la ventana")?;
    gpui::Application::with_platform(Rc::new(plataforma)).run(move |cx: &mut App| {
        entrada::atajos(cx);
        let limites = Bounds::centered(None, size(px(820.), px(660.)), cx);
        let opciones = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(limites)),
            titlebar: Some(TitlebarOptions { title: Some("Nosgoth Argentina".into()), ..Default::default() }),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let ventana = cx.open_window(opciones, move |_, cx| {
            cx.new(|cx| {
                let mut v = ventana::Lanzador::nuevo(pestana, cx);
                if jugar_al_abrir {
                    v.empezar_a_jugar(cx);
                }
                v
            })
        });
        cx.spawn(async move |cx| {
            if ventana.await.is_err() {
                cx.update(|cx: &mut App| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}
