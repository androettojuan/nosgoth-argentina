//! Colores y piezas visuales comunes (los mismos tonos rojo oscuro de la página del servidor).

use gpui::{Div, ElementId, FontWeight, Hsla, SharedString, Stateful, div, prelude::*, px, rgb, rgba};

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn fondo() -> Hsla {
    c(0x140b0c)
}
pub fn panel() -> Hsla {
    c(0x2b1416)
}
pub fn campo() -> Hsla {
    c(0x1d0f10)
}
pub fn borde() -> Hsla {
    c(0x5a3134)
}
pub fn texto() -> Hsla {
    c(0xe9e2dc)
}
pub fn texto_suave() -> Hsla {
    c(0xc7b8ae)
}
pub fn texto_tenue() -> Hsla {
    c(0x8f8078)
}
pub fn acento() -> Hsla {
    c(0xb3363d)
}
pub fn acento_fuerte() -> Hsla {
    c(0x9b2c32)
}
pub fn titulo() -> Hsla {
    c(0xf0d2b4)
}
pub fn bien() -> Hsla {
    c(0x8fd18f)
}
pub fn mal() -> Hsla {
    c(0xff8a80)
}
pub fn atencion() -> Hsla {
    c(0xe6c07b)
}
pub fn seleccion() -> Hsla {
    rgba(0xb3363d66).into()
}

/// Botón. `principal`: el rojo grande; si no, uno discreto. `activo = false` lo muestra apagado.
pub fn boton(id: impl Into<ElementId>, rotulo: impl Into<SharedString>, principal: bool, activo: bool) -> Stateful<Div> {
    let base = div()
        .id(id.into())
        .px_4()
        .py_2()
        .rounded_md()
        .border_1()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(rotulo.into());
    let base = if principal {
        base.bg(acento()).border_color(acento_fuerte()).text_color(c(0xffffff))
    } else {
        base.bg(panel()).border_color(borde()).text_color(texto())
    };
    if activo {
        base.cursor_pointer().hover(move |s| if principal { s.bg(acento_fuerte()) } else { s.bg(borde()) })
    } else {
        base.opacity(0.45)
    }
}

/// Casilla de verificación con su texto.
pub fn casilla(id: impl Into<ElementId>, rotulo: impl Into<SharedString>, marcada: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .child(
            div()
                .size(px(18.))
                .rounded_sm()
                .border_1()
                .border_color(if marcada { acento() } else { borde() })
                .bg(if marcada { acento() } else { campo() })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(c(0xffffff))
                .child(if marcada { "✓" } else { "" }),
        )
        .child(div().text_color(texto()).text_size(px(14.)).child(rotulo.into()))
}

/// Etiqueta de un campo.
pub fn etiqueta(texto: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).text_color(texto_suave()).font_weight(FontWeight::SEMIBOLD).child(texto.into())
}

/// Texto de ayuda debajo de un campo.
pub fn ayuda(texto: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(texto_tenue()).child(texto.into())
}
