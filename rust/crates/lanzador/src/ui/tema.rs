//! Estética del lanzador, tomada del menú del propio juego: placas oscuras y macizas, esquinas casi rectas, dorado
//! para lo importante y una sola placa roja para jugar.
//!
//! Para que no parezca hecho en serie: colores lisos (sin degradés, vidrio ni brillos), una sola familia de
//! letra para títulos y botones, nada que se mueva salvo la barra de progreso, sin íconos de relleno y un solo
//! estilo de botón por rol. Lo que le da carácter es el arte real del juego.

use gpui::{Div, ElementId, FontWeight, Hsla, SharedString, Stateful, div, hsla, prelude::*, px, rgb, rgba};

// ---------------------------------------------------------------------------------------------------- fuentes

/// Títulos, botones y menú.
pub const FUENTE_ROTULO: &str = "Bahnschrift";
/// Texto común.
pub const FUENTE_TEXTO: &str = "Segoe UI";

/// Esquinas de paneles, botones y campos (el juego usa placas casi rectas).
pub const RADIO: f32 = 3.;

// ---------------------------------------------------------------------------------------------------- colores

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Fondo de la ventana.
pub fn noche() -> Hsla {
    c(0x120d0e)
}
/// Dorado: títulos, foco y lo que está activo.
pub fn oro() -> Hsla {
    c(0xd6a35c)
}
/// Rojo de la placa de jugar.
pub fn carmesi() -> Hsla {
    c(0xb3202f)
}
pub fn texto() -> Hsla {
    c(0xece3d8)
}
pub fn texto_suave() -> Hsla {
    c(0xbfb1a3)
}
pub fn texto_tenue() -> Hsla {
    c(0x8c7f76)
}
pub fn bien() -> Hsla {
    c(0x8fcf8f)
}
pub fn mal() -> Hsla {
    c(0xf08a80)
}
pub fn atencion() -> Hsla {
    c(0xe8c070)
}
/// Panel macizo (apenas deja ver el fondo).
pub fn panel_fondo() -> Hsla {
    rgba(0x120c0deb).into()
}
pub fn panel_borde() -> Hsla {
    rgba(0xd6a35c30).into()
}
/// Fondo de los campos de texto.
pub fn campo() -> Hsla {
    c(0x0a0708)
}
pub fn borde() -> Hsla {
    rgba(0xd6a35c45).into()
}
/// Borde y cursor del campo con foco.
pub fn acento() -> Hsla {
    oro()
}
pub fn seleccion() -> Hsla {
    rgba(0xd6a35c55).into()
}

/// El mismo color con otra opacidad.
pub fn con_alfa(color: Hsla, a: f32) -> Hsla {
    hsla(color.h, color.s, color.l, a)
}

// ---------------------------------------------------------------------------------------------------- piezas

/// Panel macizo.
pub fn panel() -> Div {
    div().rounded(px(RADIO)).border_1().border_color(panel_borde()).bg(panel_fondo())
}

/// Título de una pantalla y su bajada.
pub fn encabezado(titulo: &'static str, bajada: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().font_family(FUENTE_ROTULO).font_weight(FontWeight::SEMIBOLD).text_size(px(30.)).line_height(px(38.)).text_color(oro()).child(titulo))
        .child(div().text_size(px(14.)).text_color(texto_suave()).child(bajada))
}

/// Título de un bloque dentro de una pantalla.
pub fn subtitulo(texto: &'static str) -> Div {
    div().font_family(FUENTE_ROTULO).font_weight(FontWeight::SEMIBOLD).text_size(px(17.)).text_color(oro()).child(texto)
}

/// Etiqueta de un campo.
pub fn etiqueta(texto: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).text_color(texto_suave()).font_weight(FontWeight::SEMIBOLD).child(texto.into())
}

/// Texto de ayuda debajo de un campo.
pub fn ayuda(texto: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(texto_tenue()).child(texto.into())
}

fn base_boton(id: impl Into<ElementId>, rotulo: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .px_4()
        .py(px(7.))
        .rounded(px(RADIO))
        .border_1()
        .font_family(FUENTE_ROTULO)
        .text_size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .child(rotulo.into())
}

/// Botón secundario: placa oscura.
pub fn boton(id: impl Into<ElementId>, rotulo: impl Into<SharedString>, activo: bool) -> Stateful<Div> {
    let b = base_boton(id, rotulo).border_color(borde()).bg(c(0x1d1416)).text_color(texto());
    if activo { b.cursor_pointer().hover(|s| s.bg(c(0x2a1d1f)).border_color(con_alfa(oro(), 0.7))) } else { b.opacity(0.4) }
}

/// Botón para confirmar (guardar): placa roja lisa.
pub fn boton_principal(id: impl Into<ElementId>, rotulo: impl Into<SharedString>, activo: bool) -> Stateful<Div> {
    let b = base_boton(id, rotulo).border_color(con_alfa(oro(), 0.5)).bg(c(0x8a1824)).text_color(c(0xfbeedd));
    if activo { b.cursor_pointer().hover(|s| s.bg(c(0xa11d2b)).border_color(oro())) } else { b.opacity(0.45) }
}

/// Casilla de verificación con su texto.
pub fn casilla(id: impl Into<ElementId>, rotulo: impl Into<SharedString>, marcada: bool) -> Stateful<Div> {
    let cuadro = div()
        .size(px(18.))
        .flex_none()
        .rounded(px(2.))
        .border_1()
        .border_color(if marcada { oro() } else { borde() })
        .bg(if marcada { oro() } else { campo() })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(c(0x1a0d09))
        .when(marcada, |d| d.child("✓"));
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .child(cuadro)
        .child(div().text_color(texto()).text_size(px(14.)).child(rotulo.into()))
}
