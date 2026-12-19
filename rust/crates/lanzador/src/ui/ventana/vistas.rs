//! Dibujo de la ventana: barra de título propia, barra lateral con el logo, el menú y el estado del servidor, y
//! las tres pantallas (Jugar, Mi perfil y Configuración) sobre el fondo.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, ClickEvent, Context, Div, FontWeight, ObjectFit, SharedString, Window, WindowControlArea, div,
    ease_in_out, img, prelude::*, px, relative, rgb,
};

use servidor::anfitrion::Nivel;

use super::{Alojamiento, Entrada, EstadoServidor, Fuente, Lanzador, Nota, Pestana, imagen_png};
use crate::ajustes;
use crate::preparacion::Aviso;
use crate::ui::tema;

const ALTO_BARRA: f32 = 36.;
const ANCHO_LATERAL: f32 = 230.;

impl Nota {
    fn dibujar(&self) -> Div {
        let (color, texto) = match self {
            Nota::Bien(t) => (tema::bien(), t),
            Nota::Mal(t) => (tema::mal(), t),
            Nota::Info(t) => (tema::texto_suave(), t),
        };
        div().min_w(px(0.)).text_size(px(13.)).text_color(color).child(SharedString::from(texto.clone()))
    }
}

impl Lanzador {
    // ------------------------------------------------------------------ marco

    fn barra_titulo(&self) -> impl IntoElement {
        let control = |id: &'static str, simbolo: &'static str, area: WindowControlArea, cierra: bool| {
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(tema::texto_suave())
                .window_control_area(area)
                .hover(move |s| if cierra { s.bg(tema::carmesi()).text_color(rgb(0xffffff)) } else { s.bg(rgb(0x2a1d1f)) })
                .child(simbolo)
        };
        div()
            .h(px(ALTO_BARRA))
            .flex_none()
            .flex()
            .items_center()
            .bg(rgb(0x0a0708))
            .border_b_1()
            .border_color(tema::panel_borde())
            .child(
                div()
                    .id("arrastre")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl_4()
                    .window_control_area(WindowControlArea::Drag)
                    .text_size(px(12.))
                    .text_color(tema::texto_tenue())
                    .child("Nosgoth Argentina"),
            )
            .child(control("minimizar", "—", WindowControlArea::Min, false))
            .child(control("cerrar", "✕", WindowControlArea::Close, true))
    }

    fn lateral(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let logo = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .font_family(tema::FUENTE_ROTULO)
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(22.))
                    .text_color(tema::texto())
                    .child("Nosgoth"),
            )
            .child(div().text_size(px(13.)).text_color(tema::texto_tenue()).child("Servidor argentino"));

        let menu = div()
            .flex()
            .flex_col()
            .child(self.item_menu("m-jugar", "Jugar", Pestana::Jugar, cx))
            .child(self.item_menu("m-servidor", "Servidor", Pestana::Servidor, cx))
            .child(self.item_menu("m-perfil", "Mi perfil", Pestana::Perfil, cx))
            .child(self.item_menu("m-config", "Configuración", Pestana::Configuracion, cx));

        let (color, titulo, detalle) = match (&self.alojamiento, &self.estado_servidor) {
            (Alojamiento::Prendido { ip, .. }, _) => (tema::bien(), "Alojando", ip.clone()),
            (Alojamiento::Prendiendo, _) => (tema::atencion(), "Prendiendo…", String::new()),
            (_, estado) => match estado {
                EstadoServidor::Buscando => (tema::texto_tenue(), "Buscando…", String::new()),
                EstadoServidor::EnLinea(s, _) => (tema::bien(), "En línea", s.clone()),
            EstadoServidor::Apagado => (tema::mal(), "Sin servidor", String::new()),
            },
        };
        let estado = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(13.))
                    .text_color(color)
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(color))
                    .child(titulo),
            )
            .when(!detalle.is_empty(), |d| d.child(div().pl(px(15.)).text_size(px(12.)).text_color(tema::texto_tenue()).child(detalle)));

        div()
            .w(px(ANCHO_LATERAL))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .pt_8()
            .pb_5()
            .bg(tema::con_alfa(rgb(0x070506).into(), 0.82))
            .border_r_1()
            .border_color(tema::panel_borde())
            .child(div().flex().flex_col().gap_10().child(div().px_6().child(logo)).child(menu))
            .child(div().px_6().child(estado))
    }

    fn item_menu(&self, id: &'static str, texto: &'static str, p: Pestana, cx: &mut Context<Self>) -> impl IntoElement {
        let activa = self.pestana == p;
        let item = div()
            .id(id)
            .px_6()
            .py(px(10.))
            .border_l_2()
            .font_family(tema::FUENTE_ROTULO)
            .text_size(px(15.))
            .cursor_pointer()
            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| v.cambiar_pestana(p, cx)))
            .child(texto);
        if activa {
            item.border_color(tema::oro()).bg(rgb(0x1d1416)).text_color(tema::oro())
        } else {
            item.border_color(tema::con_alfa(tema::oro(), 0.)).text_color(tema::texto_suave()).hover(|s| s.text_color(tema::texto()).bg(rgb(0x140e10)))
        }
    }

    // ------------------------------------------------------------------ Jugar

    fn vista_jugar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let gente = match (&self.alojamiento, &self.estado_servidor) {
            (Alojamiento::Prendido { .. }, _) => match self.conectados.len() {
                0 => "Lo alojás vos. Nadie conectado todavía.".to_string(),
                1 => "Lo alojás vos. 1 jugador conectado.".to_string(),
                n => format!("Lo alojás vos. {n} jugadores conectados."),
            },
            (_, EstadoServidor::EnLinea(_, Some(0))) => "En línea. Nadie jugando ahora.".to_string(),
            (_, EstadoServidor::EnLinea(_, Some(1))) => "En línea. 1 jugador conectado.".to_string(),
            (_, EstadoServidor::EnLinea(_, Some(n))) => format!("En línea. {n} jugadores conectados."),
            (_, EstadoServidor::EnLinea(_, None)) => "En línea.".to_string(),
            (_, EstadoServidor::Buscando) => "Buscando el servidor…".to_string(),
            (_, EstadoServidor::Apagado) => "No hay ningún servidor prendido.".to_string(),
        };

        let jugar = div()
            .flex()
            .items_end()
            .gap_6()
            .child(self.boton_jugar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(tema::etiqueta("Servidor"))
                    .child(self.servidor.clone())
                    .child(tema::ayuda(gente)),
            );

        // Mientras se prepara, el arte se achica para dejarle lugar a los pasos.
        let preparando = !self.pasos.is_empty() || self.error.is_some();

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(match self.arte.clone() {
                Some(arte) => div()
                    .w_full()
                    .when(preparando, |d| d.h(px(150.)).flex_none())
                    .when(!preparando, |d| d.flex_1().min_h(px(140.)))
                    .rounded(px(tema::RADIO))
                    .border_1()
                    .border_color(tema::panel_borde())
                    .overflow_hidden()
                    // Entera, sin recortar el logo; lo que sobra queda del mismo negro que los bordes del arte.
                    .bg(rgb(0x0b0a0a))
                    .child(img(arte).size_full().object_fit(ObjectFit::Contain))
                    .into_any_element(),
                None => tema::encabezado("Nosgoth", "Humanos contra vampiros, con todo desbloqueado. Solo entre amigos.").into_any_element(),
            })
            .child(jugar)
            .when(self.ocupado && self.pestana == Pestana::Jugar, |d| d.child(barra_de_progreso()))
            .when(preparando, |d| d.child(self.registro_de_pasos()))
    }

    /// El botón grande: placa roja lisa con filo dorado.
    fn boton_jugar(&self, cx: &mut Context<Self>) -> AnyElement {
        let ocupado = self.ocupado;
        let boton = div()
            .id("jugar")
            .flex_none()
            .w(px(250.))
            .h(px(64.))
            .rounded(px(tema::RADIO))
            .border_1()
            .border_color(tema::con_alfa(tema::oro(), 0.8))
            .bg(rgb(0x9a1a26))
            .flex()
            .items_center()
            .justify_center()
            .font_family(tema::FUENTE_ROTULO)
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0xfbefdd))
            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.jugar(cx)));
        if ocupado {
            boton.opacity(0.6).child(div().text_size(px(17.)).child("Preparando…")).into_any_element()
        } else {
            boton
                .cursor_pointer()
                .hover(|s| s.border_color(rgb(0xf0c47e)).bg(rgb(0xb3202f)))
                .child(div().text_size(px(24.)).child("JUGAR"))
                .into_any_element()
        }
    }

    fn registro_de_pasos(&self) -> impl IntoElement {
        let filas = self.pasos.iter().map(|p| {
            let (color, simbolo, texto) = match p {
                Aviso::Paso(t) => (tema::texto_tenue(), "·", t),
                Aviso::Listo(t) => (tema::bien(), "✓", t),
                Aviso::Atencion(t) => (tema::atencion(), "!", t),
            };
            fila_paso(color, simbolo, texto)
        });
        tema::panel()
            .id("pasos")
            .flex_1()
            .min_h(px(90.))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll()
            .children(filas)
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .mt_2()
                        .pt_3()
                        .border_t_1()
                        .border_color(tema::con_alfa(tema::mal(), 0.4))
                        .text_size(px(13.))
                        .text_color(tema::mal())
                        .child(e),
                )
            })
    }

    // ------------------------------------------------------------------ Servidor

    fn vista_servidor(&self, cx: &mut Context<Self>) -> AnyElement {
        let (color, titulo) = match &self.alojamiento {
            Alojamiento::Apagado => (tema::texto_suave(), "Apagado"),
            Alojamiento::Prendiendo => (tema::atencion(), "Prendiendo…"),
            Alojamiento::Prendido { .. } => (tema::bien(), "Prendido"),
            Alojamiento::Apagando => (tema::atencion(), "Apagando…"),
        };

        let mut datos = div().flex().flex_col().gap_1().min_w(px(0.)).child(
            div().font_family(tema::FUENTE_ROTULO).font_weight(FontWeight::SEMIBOLD).text_size(px(20.)).text_color(color).child(titulo),
        );
        if let Alojamiento::Prendido { ip, es_la_de_la_casa, falta_firewall, .. } = &self.alojamiento {
            datos = datos
                .child(div().text_size(px(14.)).text_color(tema::texto()).child(format!("IP para tus amigos: {ip}")))
                .when(*es_la_de_la_casa, |d| d.child(tema::ayuda("Es la IP de tu red: solo sirve para los que están en tu casa.")))
                .child(tema::ayuda(if self.conectados.is_empty() {
                    "Nadie conectado.".to_string()
                } else {
                    format!("Conectados: {}", self.conectados.join(", "))
                }))
                .when(*falta_firewall, |d| {
                    d.child(
                        div()
                            .mt_2()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().text_size(px(13.)).text_color(tema::atencion()).child("Falta permitir el servidor en el firewall de Windows."))
                            .child(
                                tema::boton("firewall", if self.creando_firewall { "Esperando permiso…" } else { "Permitir" }, !self.creando_firewall)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.crear_firewall(cx))),
                            ),
                    )
                });
        }

        let botones = match &self.alojamiento {
            Alojamiento::Apagado => div().flex().gap_2().child(
                tema::boton_principal("prender", "Prender", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.prender_servidor(cx))),
            ),
            Alojamiento::Prendido { paquete, .. } => div()
                .flex()
                .gap_2()
                .child(tema::boton("copiar-ip", "Copiar IP", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.copiar_ip(cx))))
                .when(paquete.is_some(), |d| {
                    d.child(
                        tema::boton("paquete", "Paquete para amigos", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.mostrar_paquete(cx))),
                    )
                })
                .child(tema::boton("apagar", "Apagar", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.apagar_servidor(cx)))),
            Alojamiento::Prendiendo => div().flex().gap_2().child(
                tema::boton("apagar", "Cancelar", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.apagar_servidor(cx))),
            ),
            Alojamiento::Apagando => div(),
        };

        let estado = tema::panel()
            .flex_none()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().flex().items_center().justify_between().gap_4().child(datos).child(botones))
            .when(matches!(self.alojamiento, Alojamiento::Prendiendo | Alojamiento::Apagando), |d| d.child(barra_de_progreso()));

        let prendido = matches!(self.alojamiento, Alojamiento::Prendido { .. });
        // Prendido: solo quedan los avisos (lo demás ya pasó). Prendiendo o apagado con error: todos los pasos.
        let pasos: Vec<Div> = self
            .pasos_servidor
            .iter()
            .filter(|(nivel, _)| !prendido || *nivel == Nivel::Atencion)
            .map(|(nivel, texto)| {
                let (color, simbolo) = match nivel {
                    Nivel::Paso => (tema::texto_tenue(), "·"),
                    Nivel::Listo => (tema::bien(), "✓"),
                    Nivel::Atencion => (tema::atencion(), "!"),
                };
                fila_paso(color, simbolo, texto)
            })
            .chain(self.error_servidor.iter().map(|e| fila_paso(tema::mal(), "✕", e)))
            .collect();
        let hay_pasos = !pasos.is_empty();
        let lista_pasos = |crece: bool| {
            tema::panel()
                .id("pasos-servidor")
                .when(crece, |d| d.flex_1().min_h(px(60.)))
                .when(!crece, |d| d.flex_none().max_h(px(110.)))
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .overflow_y_scroll()
                .children(pasos)
        };

        let casilla = |id: &'static str, rotulo: &'static str, marcada: bool, cambiar: fn(&mut Lanzador)| {
            tema::casilla(id, rotulo, marcada).on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                if v.alojamiento == Alojamiento::Apagado {
                    cambiar(v);
                    cx.notify();
                }
            }))
        };
        let opciones = tema::panel()
            .flex_none()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap_1().child(tema::etiqueta("IP para tus amigos")).child(self.ip_alojar.clone()))
                    .child(div().w(px(120.)).flex_none().flex().flex_col().gap_1().child(tema::etiqueta("Puerto")).child(self.puerto_alojar.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(casilla("router", "Abrir los puertos del router", self.abrir_router, |v| v.abrir_router = !v.abrir_router))
                    .child(casilla("publicar", "Publicar la IP en la página", self.publicar_ip, |v| v.publicar_ip = !v.publicar_ip))
                    .child(casilla("partidas", "Servidor de partidas", self.servidor_partidas, |v| v.servidor_partidas = !v.servidor_partidas)),
            );

        let base = div().size_full().flex().flex_col().gap_4().child(tema::encabezado("Servidor", "Alojá la partida en esta PC.")).child(estado);
        match &self.alojamiento {
            Alojamiento::Apagado => base
                .when(hay_pasos, |d| d.child(lista_pasos(true)))
                .when(!hay_pasos, |d| d.child(div().flex_1()))
                .child(opciones)
                .into_any_element(),
            Alojamiento::Prendiendo | Alojamiento::Apagando => base.child(lista_pasos(true)).into_any_element(),
            Alojamiento::Prendido { .. } => base.when(hay_pasos, |d| d.child(lista_pasos(false))).child(self.registro(cx)).into_any_element(),
        }
    }

    /// Lo que van anotando el emulador y el servidor de partidas.
    fn registro(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pestana = |id: &'static str, rotulo: &'static str, fuente: Fuente| {
            let activa = self.registro_visible == fuente;
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded(px(tema::RADIO))
                .font_family(tema::FUENTE_ROTULO)
                .text_size(px(13.))
                .cursor_pointer()
                .when(activa, |d| d.bg(rgb(0x2a1d1f)).text_color(tema::oro()))
                .when(!activa, |d| d.text_color(tema::texto_tenue()).hover(|s| s.text_color(tema::texto())))
                .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| v.ver_registro(fuente, cx)))
                .child(rotulo)
        };
        let renglones = match self.registro_visible {
            Fuente::Emulador => &self.registro_emulador,
            Fuente::Partidas => &self.registro_partidas,
        };
        let lineas = renglones.iter().map(|l| div().child(SharedString::from(l.clone())));
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(pestana("reg-partidas", "Partidas", Fuente::Partidas))
                    .child(pestana("reg-emulador", "Emulador", Fuente::Emulador)),
            )
            .child(
                tema::panel()
                    .id("registro")
                    .flex_1()
                    .min_h(px(0.))
                    .p_3()
                    .bg(rgb(0x0a0708))
                    .overflow_y_scroll()
                    .track_scroll(&self.desplazamiento_registro)
                    .font_family("Consolas")
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(tema::texto_suave())
                    .children(lineas)
                    .when(renglones.is_empty(), |d| d.child(div().text_color(tema::texto_tenue()).child("Todavía nada."))),
            )
    }

    // ------------------------------------------------------------------ Mi perfil

    fn vista_perfil(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let foto = match (&self.foto_nueva, &self.foto_actual) {
            (Some(png), _) => Some(imagen_png(png.clone())),
            (None, Some(f)) => Some(f.clone()),
            _ => None,
        };
        let avatar = div()
            .size(px(150.))
            .flex_none()
            .rounded(px(tema::RADIO))
            .border_1()
            .border_color(tema::borde())
            .bg(tema::campo())
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center();
        let avatar = match foto {
            Some(f) => avatar.child(img(f).size_full().object_fit(ObjectFit::Cover)),
            None => avatar.child(div().text_size(px(13.)).text_color(tema::texto_tenue()).child("Sin foto")),
        };

        let datos = div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .min_w(px(0.))
            .child(tema::etiqueta("Nombre"))
            .child(self.nombre.clone())
            .child(tema::ayuda("De 3 a 20 letras o números, sin espacios (podés usar _ - .)."))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .mt_4()
                    .child(tema::boton_principal("guardar-perfil", "Guardar", !self.ocupado).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.guardar_perfil(cx))))
                    .child(tema::boton("recargar-perfil", "Volver a cargar", !self.ocupado).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.cargar_perfil(cx)))),
            )
            .when_some(self.nota_perfil.clone(), |d, n| d.child(div().mt_2().child(n.dibujar())));

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(tema::encabezado("Mi perfil", "El nombre y la foto que ven los demás en el juego."))
            .child(
                tema::panel()
                    .p_6()
                    .flex()
                    .gap_8()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(avatar)
                            .child(tema::boton("foto", "Elegir foto…", !self.ocupado).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.elegir_foto(cx))))
                            .child(div().w(px(150.)).child(tema::ayuda("Cualquier imagen: se recorta al centro."))),
                    )
                    .child(datos),
            )
    }

    // ------------------------------------------------------------------ Configuración

    fn vista_config(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let campo = |titulo: &'static str, entrada: &gpui::Entity<Entrada>, ayuda: &'static str| {
            div().flex().flex_col().gap_1().child(tema::etiqueta(titulo)).child(entrada.clone()).child(tema::ayuda(ayuda))
        };
        let conexion = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(tema::subtitulo("Juego"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(tema::etiqueta("Carpeta de Nosgoth"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().min_w(px(0.)).child(self.carpeta.clone()))
                            .child(tema::boton("buscar-carpeta", "Elegir…", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.elegir_carpeta(cx))))
                            .child(tema::boton("detectar-carpeta", "Detectar", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.detectar_carpeta(cx)))),
                    )
                    .child(tema::ayuda("Vacía: se busca en las bibliotecas de Steam.")),
            );
        let juego = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().w(px(130.)).flex_none().child(campo("Idioma", &self.idioma, "ENG, FRA, DEU…")))
                    .child(div().flex_1().min_w(px(0.)).child(campo("Argumentos extra", &self.argumentos, "Para Nosgoth.exe (por ejemplo -log)."))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(tema::casilla("cerrar", "Esconder el lanzador al abrir el juego", self.cerrar_al_jugar).on_click(cx.listener(
                        |v, _: &ClickEvent, _, cx| {
                            v.cerrar_al_jugar = !v.cerrar_al_jugar;
                            cx.notify();
                        },
                    )))
                    .child(tema::casilla("accesos", "Crear accesos directos en el escritorio", self.accesos_directos).on_click(cx.listener(
                        |v, _: &ClickEvent, _, cx| {
                            v.accesos_directos = !v.accesos_directos;
                            cx.notify();
                        },
                    ))),
            );
        let acciones = div()
            .flex()
            .items_center()
            .gap_3()
            .child(tema::boton_principal("guardar-config", "Guardar", true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.guardar_config(cx))))
            .child(tema::boton("abrir-datos", "Abrir carpeta de datos", true).on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.open_url(&format!("file:///{}", ajustes::carpeta().display().to_string().replace('\\', "/")));
            })))
            .when_some(self.nota_config.clone(), |d, n| d.child(n.dibujar()));
        let token = ajustes::token().unwrap_or_default();

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_5()
            .child(tema::encabezado("Configuración", "Normalmente no hace falta tocar nada."))
            .child(
                tema::panel()
                    .id("config")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(conexion)
                    .child(div().h(px(1.)).bg(tema::panel_borde()))
                    .child(juego)
                    .child(acciones)
                    .child(tema::ayuda(format!("Tu identificador es {token}. Está en token.txt: guardalo si cambiás de PC."))),
            )
    }
}

/// Un renglón del registro de pasos.
fn fila_paso(color: gpui::Hsla, simbolo: &'static str, texto: &str) -> Div {
    div()
        .flex()
        .gap_3()
        .text_size(px(13.))
        .child(div().w(px(12.)).flex_none().text_color(color).child(simbolo))
        .child(div().min_w(px(0.)).text_color(tema::texto()).child(SharedString::from(texto.to_string())))
}

/// Barra fina que se recorre mientras se prepara el juego (lo único animado que indica algo).
fn barra_de_progreso() -> impl IntoElement {
    div().flex_none().w_full().h(px(2.)).bg(tema::panel_borde()).overflow_hidden().relative().child(
        div()
            .absolute()
            .top_0()
            .h_full()
            .w(relative(0.3))
            .bg(tema::oro())
            .with_animation("progreso", Animation::new(Duration::from_millis(1400)).repeat().with_easing(ease_in_out), |b, t| {
                b.left(relative(-0.3 + 1.3 * t))
            }),
    )
}

impl Render for Lanzador {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cuerpo = match self.pestana {
            Pestana::Jugar => self.vista_jugar(cx).into_any_element(),
            Pestana::Servidor => self.vista_servidor(cx).into_any_element(),
            Pestana::Perfil => self.vista_perfil(cx).into_any_element(),
            Pestana::Configuracion => self.vista_config(cx).into_any_element(),
        };
        div()
            .size_full()
            .relative()
            .font_family(tema::FUENTE_TEXTO)
            .text_color(tema::texto())
            .bg(tema::noche())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.barra_titulo())
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .flex()
                            .child(self.lateral(cx))
                            .child(div().flex_1().min_w(px(0.)).h_full().px_10().pt_6().pb_6().flex().flex_col().child(cuerpo)),
                    ),
            )
    }
}
