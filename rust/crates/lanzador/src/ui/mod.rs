//! Interfaz gráfica del lanzador (GPUI).

mod entrada;
mod tema;
mod ventana;

use std::rc::Rc;

use anyhow::{Context as _, Result};
use std::time::Duration;

use gpui::{App, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::ajustes::Ajustes;
use crate::bandeja::{self, Accion};
use crate::preparacion;

pub use ventana::Pestana;

/// Abre la ventana y corre hasta que se elija "Salir" en la bandeja. Cerrar la ventana solo la esconde.
/// `jugar_al_abrir`: aprieta "Jugar" solo (acceso directo).
pub fn abrir(pestana: Pestana, jugar_al_abrir: bool) -> Result<()> {
    let icono = preparacion::encontrar_juego(&Ajustes::cargar()).ok().map(|j| j.exe());
    let pedidos = bandeja::iniciar(icono.as_deref());
    let plataforma = gpui_platform_windows::WindowsPlatform::new(false).context("No pude iniciar la ventana")?;
    gpui::Application::with_platform(Rc::new(plataforma)).run(move |cx: &mut App| {
        entrada::atajos(cx);
        let limites = Bounds::centered(None, size(px(1000.), px(660.)), cx);
        let opciones = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(limites)),
            // Sin la barra de Windows: la ventana dibuja la suya (y Windows sigue manejando mover, minimizar y cerrar).
            titlebar: Some(TitlebarOptions { title: Some("Nosgoth Argentina".into()), appears_transparent: true, ..Default::default() }),
            is_resizable: false,
            ..Default::default()
        };
        let ventana = cx.open_window(opciones, move |window, cx| {
            if let Ok(h) = HasWindowHandle::window_handle(window)
                && let RawWindowHandle::Win32(w) = h.as_raw()
            {
                bandeja::registrar_ventana(w.hwnd.get());
            }
            // La X esconde la ventana; el lanzador (y el servidor, si se aloja) sigue en la bandeja.
            window.on_window_should_close(cx, |_, _| {
                bandeja::esconder_ventana();
                false
            });
            cx.new(|cx| {
                let mut v = ventana::Lanzador::nuevo(pestana, cx);
                if jugar_al_abrir {
                    v.empezar_a_jugar(cx);
                }
                v
            })
        });
        cx.spawn(async move |cx: &mut AsyncApp| {
            let Ok(ventana) = ventana.await else {
                cx.update(|cx: &mut App| cx.quit());
                return;
            };
            // Pedidos de la bandeja y de otras copias del lanzador.
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                while let Ok(pedido) = pedidos.try_recv() {
                    if pedido == Accion::Salir {
                        bandeja::quitar();
                        cx.update(|cx: &mut App| cx.quit());
                        return;
                    }
                    bandeja::mostrar_ventana();
                    let _ = ventana.update(cx, |v, _, cx| v.atender(pedido, cx));
                }
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}
