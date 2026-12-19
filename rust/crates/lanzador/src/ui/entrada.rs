//! Campo de texto de una línea. Adaptado del ejemplo `input.rs` de GPUI (Apache-2.0): edición, selección con mouse
//! y teclado, portapapeles y entrada de idiomas (IME).

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable,
    GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use super::tema;

actions!(entrada, [Borrar, Suprimir, Izquierda, Derecha, SeleccionarIzquierda, SeleccionarDerecha, SeleccionarTodo, Inicio, Fin, Pegar, Cortar, Copiar]);

const CONTEXTO: &str = "Entrada";

/// Atajos de teclado de los campos de texto.
pub fn atajos(cx: &mut App) {
    let c = Some(CONTEXTO);
    cx.bind_keys([
        KeyBinding::new("backspace", Borrar, c),
        KeyBinding::new("delete", Suprimir, c),
        KeyBinding::new("left", Izquierda, c),
        KeyBinding::new("right", Derecha, c),
        KeyBinding::new("shift-left", SeleccionarIzquierda, c),
        KeyBinding::new("shift-right", SeleccionarDerecha, c),
        KeyBinding::new("ctrl-a", SeleccionarTodo, c),
        KeyBinding::new("ctrl-v", Pegar, c),
        KeyBinding::new("ctrl-c", Copiar, c),
        KeyBinding::new("ctrl-x", Cortar, c),
        KeyBinding::new("home", Inicio, c),
        KeyBinding::new("end", Fin, c),
    ]);
}

pub struct Entrada {
    foco: FocusHandle,
    texto: SharedString,
    ayuda: SharedString,
    seleccion: Range<usize>,
    seleccion_invertida: bool,
    marcado: Option<Range<usize>>,
    ultima_linea: Option<ShapedLine>,
    ultimos_limites: Option<Bounds<Pixels>>,
    seleccionando: bool,
    /// Máximo de caracteres.
    maximo: usize,
}

impl Entrada {
    pub fn nueva(cx: &mut Context<Self>, texto: impl Into<SharedString>, ayuda: impl Into<SharedString>) -> Entrada {
        let texto: SharedString = texto.into();
        let fin = texto.len();
        Entrada {
            foco: cx.focus_handle(),
            texto,
            ayuda: ayuda.into(),
            seleccion: fin..fin,
            seleccion_invertida: false,
            marcado: None,
            ultima_linea: None,
            ultimos_limites: None,
            seleccionando: false,
            maximo: 260,
        }
    }

    pub fn con_maximo(mut self, maximo: usize) -> Entrada {
        self.maximo = maximo;
        self
    }

    pub fn texto(&self) -> String {
        self.texto.to_string()
    }

    pub fn poner_texto(&mut self, texto: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.texto = texto.into();
        self.seleccion = self.texto.len()..self.texto.len();
        self.seleccion_invertida = false;
        self.marcado = None;
        cx.notify();
    }

    fn izquierda(&mut self, _: &Izquierda, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            self.mover_a(self.borde_anterior(self.cursor()), window, cx);
        } else {
            self.mover_a(self.seleccion.start, window, cx)
        }
    }

    fn derecha(&mut self, _: &Derecha, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            self.mover_a(self.borde_siguiente(self.seleccion.end), window, cx);
        } else {
            self.mover_a(self.seleccion.end, window, cx)
        }
    }

    fn seleccionar_izquierda(&mut self, _: &SeleccionarIzquierda, window: &mut Window, cx: &mut Context<Self>) {
        self.seleccionar_hasta(self.borde_anterior(self.cursor()), window, cx);
    }

    fn seleccionar_derecha(&mut self, _: &SeleccionarDerecha, window: &mut Window, cx: &mut Context<Self>) {
        self.seleccionar_hasta(self.borde_siguiente(self.cursor()), window, cx);
    }

    fn seleccionar_todo(&mut self, _: &SeleccionarTodo, window: &mut Window, cx: &mut Context<Self>) {
        self.mover_a(0, window, cx);
        self.seleccionar_hasta(self.texto.len(), window, cx)
    }

    fn inicio(&mut self, _: &Inicio, window: &mut Window, cx: &mut Context<Self>) {
        self.mover_a(0, window, cx);
    }

    fn fin(&mut self, _: &Fin, window: &mut Window, cx: &mut Context<Self>) {
        self.mover_a(self.texto.len(), window, cx);
    }

    fn borrar(&mut self, _: &Borrar, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            let anterior = self.borde_anterior(self.cursor());
            if self.cursor() == anterior {
                return;
            }
            self.seleccionar_hasta(anterior, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn suprimir(&mut self, _: &Suprimir, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            let siguiente = self.borde_siguiente(self.cursor());
            if self.cursor() == siguiente {
                return;
            }
            self.seleccionar_hasta(siguiente, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn al_apretar(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.seleccionando = true;
        if ev.modifiers.shift {
            self.seleccionar_hasta(self.indice_en(ev.position), window, cx);
        } else {
            self.mover_a(self.indice_en(ev.position), window, cx)
        }
    }

    fn al_soltar(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.seleccionando = false;
    }

    fn al_mover(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccionando {
            self.seleccionar_hasta(self.indice_en(ev.position), window, cx);
        }
    }

    fn pegar(&mut self, _: &Pegar, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(texto) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &texto.replace(['\r', '\n'], " "), window, cx);
        }
    }

    fn copiar(&mut self, _: &Copiar, _: &mut Window, cx: &mut Context<Self>) {
        if !self.seleccion.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.texto[self.seleccion.clone()].to_string()));
        }
    }

    fn cortar(&mut self, _: &Cortar, window: &mut Window, cx: &mut Context<Self>) {
        if !self.seleccion.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.texto[self.seleccion.clone()].to_string()));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn mover_a(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.seleccion = offset..offset;
        self.seleccion_invertida = false;
        window.notify_text_selection_changed(&self.foco);
        cx.notify()
    }

    fn cursor(&self) -> usize {
        if self.seleccion_invertida { self.seleccion.start } else { self.seleccion.end }
    }

    fn indice_en(&self, posicion: Point<Pixels>) -> usize {
        if self.texto.is_empty() {
            return 0;
        }
        let (Some(limites), Some(linea)) = (self.ultimos_limites.as_ref(), self.ultima_linea.as_ref()) else { return 0 };
        if posicion.y < limites.top() {
            return 0;
        }
        if posicion.y > limites.bottom() {
            return self.texto.len();
        }
        linea.closest_index_for_x(posicion.x - limites.left())
    }

    fn seleccionar_hasta(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.seleccion_invertida {
            self.seleccion.start = offset
        } else {
            self.seleccion.end = offset
        };
        if self.seleccion.end < self.seleccion.start {
            self.seleccion_invertida = !self.seleccion_invertida;
            self.seleccion = self.seleccion.end..self.seleccion.start;
        }
        window.notify_text_selection_changed(&self.foco);
        cx.notify()
    }

    fn desde_utf16(&self, offset: usize) -> usize {
        let (mut utf8, mut utf16) = (0, 0);
        for c in self.texto.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += c.len_utf16();
            utf8 += c.len_utf8();
        }
        utf8
    }

    fn a_utf16(&self, offset: usize) -> usize {
        let (mut utf16, mut utf8) = (0, 0);
        for c in self.texto.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += c.len_utf8();
            utf16 += c.len_utf16();
        }
        utf16
    }

    fn rango_a_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.a_utf16(r.start)..self.a_utf16(r.end)
    }

    fn rango_desde_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.desde_utf16(r.start)..self.desde_utf16(r.end)
    }

    fn borde_anterior(&self, offset: usize) -> usize {
        self.texto.grapheme_indices(true).rev().find_map(|(i, _)| (i < offset).then_some(i)).unwrap_or(0)
    }

    fn borde_siguiente(&self, offset: usize) -> usize {
        self.texto.grapheme_indices(true).find_map(|(i, _)| (i > offset).then_some(i)).unwrap_or(self.texto.len())
    }

    /// Reemplaza `rango` por `nuevo`, respetando el máximo de caracteres.
    fn reemplazar(&mut self, rango: Range<usize>, nuevo: &str) -> usize {
        let disponible = self.maximo.saturating_sub(self.texto.chars().count() - self.texto[rango.clone()].chars().count());
        let nuevo: String = nuevo.chars().take(disponible).collect();
        self.texto = (self.texto[0..rango.start].to_owned() + &nuevo + &self.texto[rango.end..]).into();
        nuevo.len()
    }
}

impl EntityInputHandler for Entrada {
    fn text_for_range(&mut self, rango: Range<usize>, real: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let r = self.rango_desde_utf16(&rango);
        real.replace(self.rango_a_utf16(&r));
        Some(self.texto[r].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.rango_a_utf16(&self.seleccion), reversed: self.seleccion_invertida })
    }

    fn set_selected_text_range(&mut self, rango: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.seleccion = self.rango_desde_utf16(&rango);
        self.seleccion_invertida = false;
        window.notify_text_selection_changed(&self.foco);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.texto.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marcado.as_ref().map(|r| self.rango_a_utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marcado = None;
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    fn replace_text_in_range(&mut self, rango: Option<Range<usize>>, nuevo: &str, window: &mut Window, cx: &mut Context<Self>) {
        let r = rango.as_ref().map(|r| self.rango_desde_utf16(r)).or(self.marcado.clone()).unwrap_or(self.seleccion.clone());
        let largo = self.reemplazar(r.clone(), nuevo);
        self.seleccion = r.start + largo..r.start + largo;
        self.seleccion_invertida = false;
        self.marcado.take();
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        rango: Option<Range<usize>>,
        nuevo: &str,
        nueva_seleccion: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = rango.as_ref().map(|r| self.rango_desde_utf16(r)).or(self.marcado.clone()).unwrap_or(self.seleccion.clone());
        let largo = self.reemplazar(r.clone(), nuevo);
        self.marcado = (largo > 0).then(|| r.start..r.start + largo);
        let inicio_utf16 = self.a_utf16(r.start);
        let largo_utf16 = self.texto[r.start..r.start + largo].encode_utf16().count();
        self.seleccion = nueva_seleccion
            .map(|s| self.rango_desde_utf16(&(inicio_utf16 + s.start.min(largo_utf16)..inicio_utf16 + s.end.min(largo_utf16))))
            .unwrap_or_else(|| r.start + largo..r.start + largo);
        self.seleccion_invertida = false;
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    fn bounds_for_range(&mut self, rango: Range<usize>, limites: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let linea = self.ultima_linea.as_ref()?;
        if linea.text != self.texto {
            return None;
        }
        let r = self.rango_desde_utf16(&rango);
        Some(Bounds::from_corners(
            point(limites.left() + linea.x_for_index(r.start), limites.top()),
            point(limites.left() + linea.x_for_index(r.end), limites.bottom()),
        ))
    }

    fn selection_bounds_for_range(&mut self, rango: Range<usize>, limites: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(rango, limites, window, cx).into_iter().collect()
    }

    fn character_index_for_point(&mut self, punto: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let local = self.ultimos_limites?.localize(&punto)?;
        let linea = self.ultima_linea.as_ref()?;
        if linea.text != self.texto {
            return None;
        }
        Some(self.a_utf16(linea.closest_index_for_x(local.x)))
    }
}

/// Elemento que dibuja el texto, la selección y el cursor.
struct Texto {
    entrada: Entity<Entrada>,
}

struct Preparado {
    linea: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    seleccion: Option<PaintQuad>,
}

impl Element for Texto {
    type RequestLayoutState = ();
    type PrepaintState = Preparado;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut estilo = Style::default();
        estilo.size.width = relative(1.).into();
        estilo.size.height = window.line_height().into();
        (window.request_layout(estilo, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        limites: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Preparado {
        let entrada = self.entrada.read(cx);
        let texto = entrada.texto.clone();
        let seleccion = entrada.seleccion.clone();
        let cursor = entrada.cursor();
        let estilo = window.text_style();
        let (mostrar, color) = if texto.is_empty() { (entrada.ayuda.clone(), tema::texto_tenue().into()) } else { (texto, estilo.color) };
        let base = TextRun { len: mostrar.len(), font: estilo.font(), color, background_color: None, underline: None, strikethrough: None };
        let tramos = match entrada.marcado.as_ref() {
            Some(m) => vec![
                TextRun { len: m.start, ..base.clone() },
                TextRun {
                    len: m.end - m.start,
                    underline: Some(UnderlineStyle { color: Some(base.color), thickness: px(1.0), wavy: false }),
                    ..base.clone()
                },
                TextRun { len: mostrar.len() - m.end, ..base },
            ]
            .into_iter()
            .filter(|t| t.len > 0)
            .collect(),
            None => vec![base],
        };
        let tamano = estilo.font_size.to_pixels(window.rem_size());
        let linea = window.text_system().shape_line(mostrar, tamano, &tramos, None);
        let x_cursor = linea.x_for_index(cursor);
        let (seleccion, cursor) = if seleccion.is_empty() {
            (None, Some(fill(Bounds::new(point(limites.left() + x_cursor, limites.top()), size(px(2.), limites.bottom() - limites.top())), tema::acento())))
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(limites.left() + linea.x_for_index(seleccion.start), limites.top()),
                        point(limites.left() + linea.x_for_index(seleccion.end), limites.bottom()),
                    ),
                    tema::seleccion(),
                )),
                None,
            )
        };
        Preparado { linea: Some(linea), cursor, seleccion }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        limites: Bounds<Pixels>,
        _: &mut (),
        preparado: &mut Preparado,
        window: &mut Window,
        cx: &mut App,
    ) {
        let foco = self.entrada.read(cx).foco.clone();
        window.handle_input(&foco, ElementInputHandler::new(limites, self.entrada.clone()), cx);
        if let Some(s) = preparado.seleccion.take() {
            window.paint_quad(s)
        }
        let Some(linea) = preparado.linea.take() else { return };
        let _ = linea.paint(limites.origin, window.line_height(), gpui::TextAlign::Left, None, window, cx);
        if foco.is_focused(window)
            && let Some(c) = preparado.cursor.take()
        {
            window.paint_quad(c);
        }
        self.entrada.update(cx, |e, _| {
            e.ultima_linea = Some(linea);
            e.ultimos_limites = Some(limites);
        });
    }
}

impl Render for Entrada {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enfocado = self.foco.is_focused(window);
        div()
            .flex()
            .key_context(CONTEXTO)
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::borrar))
            .on_action(cx.listener(Self::suprimir))
            .on_action(cx.listener(Self::izquierda))
            .on_action(cx.listener(Self::derecha))
            .on_action(cx.listener(Self::seleccionar_izquierda))
            .on_action(cx.listener(Self::seleccionar_derecha))
            .on_action(cx.listener(Self::seleccionar_todo))
            .on_action(cx.listener(Self::inicio))
            .on_action(cx.listener(Self::fin))
            .on_action(cx.listener(Self::pegar))
            .on_action(cx.listener(Self::cortar))
            .on_action(cx.listener(Self::copiar))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::al_apretar))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::al_soltar))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::al_soltar))
            .on_mouse_move(cx.listener(Self::al_mover))
            .w_full()
            .px_3()
            .py_2()
            .rounded(px(tema::RADIO))
            .border_1()
            .border_color(if enfocado { tema::acento() } else { tema::borde() })
            .bg(tema::campo())
            .text_color(tema::texto())
            .text_size(px(15.))
            .line_height(px(22.))
            .overflow_hidden()
            .child(Texto { entrada: cx.entity() })
    }
}

impl Focusable for Entrada {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}
