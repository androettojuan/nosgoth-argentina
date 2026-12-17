//! Ventana del lanzador: pestañas Jugar, Mi perfil y Configuración.
//!
//! El trabajo lento (preparar el juego, hablar con el servidor, achicar la foto) corre en hilos aparte y manda sus
//! novedades por un canal; la ventana las lee cada 100 ms y se redibuja.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use gpui::{
    App, AsyncApp, ClickEvent, Context, Entity, FontWeight, Image, ImageFormat, ObjectFit, PathPromptOptions, SharedString, WeakEntity, Window,
    div, img, prelude::*, px,
};

use super::entrada::Entrada;
use super::tema;
use crate::ajustes::{self, Ajustes};
use crate::preparacion::{self, Aviso};
use crate::{cliente, foto};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pestana {
    Jugar,
    Perfil,
    Configuracion,
}

/// Mensaje de estado con su tono.
#[derive(Debug, Clone)]
enum Nota {
    Bien(String),
    Mal(String),
    Info(String),
}

impl Nota {
    fn dibujar(&self) -> gpui::Div {
        let (color, texto) = match self {
            Nota::Bien(t) => (tema::bien(), t),
            Nota::Mal(t) => (tema::mal(), t),
            Nota::Info(t) => (tema::texto_suave(), t),
        };
        div().text_size(px(13.)).text_color(color).child(SharedString::from(texto.clone()))
    }
}

/// Novedades de los trabajos en segundo plano.
enum Novedad {
    Aviso(Aviso),
    JuegoAbierto,
    Fallo(String),
    PerfilCargado { servidor: String, nombre: String, foto: Option<Vec<u8>> },
    PerfilGuardado { nombre: String },
    FotoLista(Vec<u8>),
}

pub struct Lanzador {
    pestana: Pestana,
    ajustes: Ajustes,
    // Jugar
    pasos: Vec<Aviso>,
    error: Option<String>,
    ocupado: bool,
    // Mi perfil
    servidor_perfil: Option<String>,
    nombre: Entity<Entrada>,
    foto_actual: Option<Arc<Image>>,
    foto_nueva: Option<Vec<u8>>,
    nota_perfil: Option<Nota>,
    perfil_pedido: bool,
    // Configuración
    servidor: Entity<Entrada>,
    carpeta: Entity<Entrada>,
    idioma: Entity<Entrada>,
    argumentos: Entity<Entrada>,
    cerrar_al_jugar: bool,
    accesos_directos: bool,
    nota_config: Option<Nota>,
}

fn imagen_png(bytes: Vec<u8>) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes))
}

impl Lanzador {
    pub fn nuevo(pestana: Pestana, cx: &mut Context<Self>) -> Lanzador {
        let a = Ajustes::cargar();
        let entrada = |cx: &mut Context<Self>, texto: &str, ayuda: &str| {
            let (texto, ayuda) = (texto.to_string(), ayuda.to_string());
            cx.new(|cx| Entrada::nueva(cx, texto, ayuda))
        };
        let nombre = cx.new(|cx| Entrada::nueva(cx, "", "Tu nombre en el juego").con_maximo(20));
        let servidor = entrada(cx, &a.servidor, "Automático (recomendado)");
        let carpeta = entrada(cx, &a.carpeta_juego, "Automática (se busca en Steam)");
        let idioma = entrada(cx, &a.idioma, "ENG");
        let argumentos = entrada(cx, &a.argumentos_extra, "Ninguno");
        let mut v = Lanzador {
            pestana,
            cerrar_al_jugar: a.cerrar_al_jugar,
            accesos_directos: a.accesos_directos,
            ajustes: a,
            pasos: Vec::new(),
            error: None,
            ocupado: false,
            servidor_perfil: None,
            nombre,
            foto_actual: None,
            foto_nueva: None,
            nota_perfil: None,
            perfil_pedido: false,
            servidor,
            carpeta,
            idioma,
            argumentos,
            nota_config: None,
        };
        if pestana == Pestana::Perfil {
            v.cargar_perfil(cx);
        }
        v
    }

    // ------------------------------------------------------------------ trabajos en segundo plano

    /// Corre `trabajo` en otro hilo y aplica sus novedades a la ventana a medida que llegan.
    fn en_segundo_plano(&mut self, cx: &mut Context<Self>, trabajo: impl FnOnce(&dyn Fn(Novedad)) + Send + 'static) {
        let (tx, rx) = channel::<Novedad>();
        std::thread::spawn(move || {
            let enviar = move |n: Novedad| {
                let _ = tx.send(n);
            };
            trabajo(&enviar);
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| escuchar(this, cx, rx).await).detach();
    }

    fn aplicar(&mut self, n: Novedad, cx: &mut Context<Self>) {
        match n {
            Novedad::Aviso(a) => self.pasos.push(a),
            Novedad::JuegoAbierto => {
                self.ocupado = false;
                if self.ajustes.cerrar_al_jugar {
                    cx.spawn(async move |_, cx: &mut AsyncApp| {
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                        cx.update(|cx: &mut App| cx.quit());
                    })
                    .detach();
                }
            }
            Novedad::Fallo(e) => {
                self.ocupado = false;
                match self.pestana {
                    Pestana::Perfil => self.nota_perfil = Some(Nota::Mal(e)),
                    _ => self.error = Some(e),
                }
            }
            Novedad::PerfilCargado { servidor, nombre, foto } => {
                self.ocupado = false;
                self.servidor_perfil = Some(servidor.clone());
                self.nombre.update(cx, |e, cx| e.poner_texto(nombre, cx));
                self.foto_actual = foto.map(imagen_png);
                self.nota_perfil = Some(Nota::Info(format!("Conectado a {servidor}.")));
            }
            Novedad::PerfilGuardado { nombre } => {
                self.ocupado = false;
                if let Some(png) = self.foto_nueva.take() {
                    self.foto_actual = Some(imagen_png(png));
                }
                self.nombre.update(cx, |e, cx| e.poner_texto(nombre, cx));
                self.nota_perfil = Some(Nota::Bien("¡Listo! Lo vas a ver la próxima vez que entres al juego.".into()));
            }
            Novedad::FotoLista(png) => {
                self.ocupado = false;
                self.foto_nueva = Some(png);
                self.nota_perfil = Some(Nota::Info("Foto nueva lista: tocá Guardar.".into()));
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ acciones

    /// Aprieta "Jugar" (lo usa el acceso directo del escritorio).
    pub fn empezar_a_jugar(&mut self, cx: &mut Context<Self>) {
        self.jugar(cx);
    }

    fn jugar(&mut self, cx: &mut Context<Self>) {
        if self.ocupado {
            return;
        }
        self.ocupado = true;
        self.pasos.clear();
        self.error = None;
        let a = self.ajustes.clone();
        self.en_segundo_plano(cx, move |enviar| match preparacion::jugar(&a, &mut |aviso| enviar(Novedad::Aviso(aviso))) {
            Ok(_) => enviar(Novedad::JuegoAbierto),
            Err(e) => enviar(Novedad::Fallo(format!("{e:#}"))),
        });
        cx.notify();
    }

    fn cargar_perfil(&mut self, cx: &mut Context<Self>) {
        if self.ocupado {
            return;
        }
        self.perfil_pedido = true;
        self.ocupado = true;
        self.nota_perfil = Some(Nota::Info("Buscando el servidor...".into()));
        let a = self.ajustes.clone();
        self.en_segundo_plano(cx, move |enviar| {
            let resultado = (|| -> anyhow::Result<Novedad> {
                let servidor = preparacion::buscar_servidor(&a, &mut |_| {})?;
                let token = ajustes::token()?;
                let p = cliente::perfil(&servidor, &token)?;
                let foto = cliente::bajar_avatar(&servidor, &p.avatar);
                Ok(Novedad::PerfilCargado { servidor, nombre: p.nickname, foto })
            })();
            enviar(resultado.unwrap_or_else(|e| Novedad::Fallo(format!("{e:#}"))));
        });
        cx.notify();
    }

    fn elegir_foto(&mut self, cx: &mut Context<Self>) {
        if self.ocupado {
            return;
        }
        let pedido = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Elegir foto".into()),
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let Ok(Ok(Some(rutas))) = pedido.await else { return };
            let Some(ruta) = rutas.into_iter().next() else { return };
            let _ = this.update(cx, |v, cx| {
                v.ocupado = true;
                v.nota_perfil = Some(Nota::Info("Preparando la foto...".into()));
                v.en_segundo_plano(cx, move |enviar| match foto::preparar(&ruta) {
                    Ok(png) => enviar(Novedad::FotoLista(png)),
                    Err(e) => enviar(Novedad::Fallo(format!("{e:#}"))),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn guardar_perfil(&mut self, cx: &mut Context<Self>) {
        if self.ocupado {
            return;
        }
        let Some(servidor) = self.servidor_perfil.clone() else {
            self.cargar_perfil(cx);
            return;
        };
        let nombre = self.nombre.read(cx).texto().trim().to_string();
        let foto = self.foto_nueva.as_deref().map(foto::como_data_url);
        self.ocupado = true;
        self.nota_perfil = Some(Nota::Info("Guardando...".into()));
        self.en_segundo_plano(cx, move |enviar| {
            let r = ajustes::token().and_then(|t| cliente::guardar_perfil(&servidor, &t, Some(&nombre), foto.as_deref()));
            enviar(match r {
                Ok(p) => Novedad::PerfilGuardado { nombre: p.nickname },
                Err(e) => Novedad::Fallo(format!("{e:#}")),
            });
        });
        cx.notify();
    }

    fn elegir_carpeta(&mut self, cx: &mut Context<Self>) {
        let pedido = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Elegir la carpeta de Nosgoth".into()),
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let Ok(Ok(Some(rutas))) = pedido.await else { return };
            let Some(ruta) = rutas.into_iter().next() else { return };
            let _ = this.update(cx, |v, cx| v.poner_carpeta(ruta, cx));
        })
        .detach();
    }

    fn poner_carpeta(&mut self, ruta: PathBuf, cx: &mut Context<Self>) {
        let texto = ruta.display().to_string();
        self.carpeta.update(cx, |e, cx| e.poner_texto(texto, cx));
        self.nota_config = Some(if comun::juego::Juego::es_valida(&ruta) {
            Nota::Bien("Nosgoth encontrado en esa carpeta.".into())
        } else {
            Nota::Mal("En esa carpeta no está Nosgoth (falta Binaries\\Win32\\Nosgoth.exe).".into())
        });
        cx.notify();
    }

    fn detectar_carpeta(&mut self, cx: &mut Context<Self>) {
        match preparacion::carpeta_detectada() {
            Some(c) => self.poner_carpeta(c, cx),
            None => {
                self.nota_config = Some(Nota::Mal("No encontré Nosgoth en las bibliotecas de Steam.".into()));
                cx.notify();
            }
        }
    }

    fn guardar_config(&mut self, cx: &mut Context<Self>) {
        let a = Ajustes {
            servidor: self.servidor.read(cx).texto().trim().to_string(),
            carpeta_juego: self.carpeta.read(cx).texto().trim().to_string(),
            idioma: self.idioma.read(cx).texto().trim().to_uppercase(),
            argumentos_extra: self.argumentos.read(cx).texto().trim().to_string(),
            cerrar_al_jugar: self.cerrar_al_jugar,
            accesos_directos: self.accesos_directos,
        };
        if let Some(c) = a.carpeta_manual()
            && !comun::juego::Juego::es_valida(&c)
        {
            self.nota_config = Some(Nota::Mal("La carpeta del juego no es válida.".into()));
            cx.notify();
            return;
        }
        self.nota_config = Some(match a.guardar() {
            Ok(()) => Nota::Bien("Configuración guardada.".into()),
            Err(e) => Nota::Mal(format!("{e:#}")),
        });
        if a.servidor != self.ajustes.servidor {
            // Otro servidor: el perfil se vuelve a pedir.
            self.servidor_perfil = None;
            self.perfil_pedido = false;
        }
        self.ajustes = a;
        cx.notify();
    }

    fn cambiar_pestana(&mut self, p: Pestana, cx: &mut Context<Self>) {
        self.pestana = p;
        if p == Pestana::Perfil && !self.perfil_pedido {
            self.cargar_perfil(cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ dibujo

    fn encabezado(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pestana = |id: &'static str, texto: &'static str, p: Pestana, actual: Pestana, cx: &mut Context<Self>| {
            let activa = p == actual;
            div()
                .id(id)
                .px_4()
                .py_2()
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .border_b_2()
                .border_color(if activa { tema::acento() } else { gpui::transparent_black() })
                .text_color(if activa { tema::titulo() } else { tema::texto_tenue() })
                .hover(|s| s.text_color(tema::texto()))
                .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| v.cambiar_pestana(p, cx)))
                .child(texto)
        };
        div()
            .flex()
            .items_end()
            .justify_between()
            .px_6()
            .pt_4()
            .border_b_1()
            .border_color(tema::borde())
            .child(
                div()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(tema::titulo()).child("NOSGOTH"))
                    .child(div().text_size(px(12.)).text_color(tema::texto_tenue()).child("Servidor argentino")),
            )
            .child(
                div()
                    .flex()
                    .child(pestana("p-jugar", "Jugar", Pestana::Jugar, self.pestana, cx))
                    .child(pestana("p-perfil", "Mi perfil", Pestana::Perfil, self.pestana, cx))
                    .child(pestana("p-config", "Configuración", Pestana::Configuracion, self.pestana, cx)),
            )
    }

    fn vista_jugar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let servidor = match self.ajustes.servidor_manual() {
            Some(s) => format!("Servidor: {s} (elegido a mano)"),
            None => "Servidor: automático".to_string(),
        };
        let pasos = self.pasos.iter().map(|p| {
            let (marca, color, texto) = match p {
                Aviso::Paso(t) => ("›", tema::texto_suave(), t),
                Aviso::Listo(t) => ("✓", tema::bien(), t),
                Aviso::Atencion(t) => ("!", tema::atencion(), t),
            };
            div()
                .flex()
                .gap_2()
                .text_size(px(13.))
                .child(div().w(px(14.)).text_color(color).child(marca))
                .child(div().text_color(tema::texto()).child(SharedString::from(texto.clone())))
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_size(px(14.)).text_color(tema::texto_suave()).child(servidor))
            .child(
                tema::boton("jugar", if self.ocupado { "Preparando..." } else { "JUGAR" }, true, !self.ocupado)
                    .h(px(56.))
                    .w(px(240.))
                    .text_size(px(20.))
                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.jugar(cx))),
            )
            .child(
                div()
                    .id("pasos")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .h(px(190.))
                    .overflow_y_scroll()
                    .rounded_md()
                    .bg(tema::campo())
                    .border_1()
                    .border_color(tema::borde())
                    .children(pasos)
                    .when(self.pasos.is_empty(), |d| {
                        d.child(tema::ayuda("Tené Steam abierto y tocá JUGAR. La primera vez se prepara el juego (se guarda una copia de lo original)."))
                    }),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(tema::acento_fuerte())
                        .bg(tema::panel())
                        .text_size(px(13.))
                        .text_color(tema::mal())
                        .child(e),
                )
            })
    }

    fn vista_perfil(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let foto = match (&self.foto_nueva, &self.foto_actual) {
            (Some(png), _) => Some(imagen_png(png.clone())),
            (None, Some(f)) => Some(f.clone()),
            _ => None,
        };
        let cuadro = div()
            .size(px(160.))
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(tema::borde())
            .bg(tema::campo())
            .flex()
            .items_center()
            .justify_center();
        let cuadro = match foto {
            Some(f) => cuadro.child(img(f).size(px(160.)).object_fit(ObjectFit::Cover)),
            None => cuadro.child(tema::ayuda("Sin foto")),
        };
        div()
            .flex()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .items_center()
                    .child(cuadro)
                    .child(tema::boton("foto", "Elegir foto...", false, !self.ocupado).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.elegir_foto(cx)))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .flex_1().min_w(px(0.))
                    .child(tema::etiqueta("Nombre"))
                    .child(self.nombre.clone())
                    .child(tema::ayuda("De 3 a 20 letras o números, sin espacios (podés usar _ - .)."))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .mt_4()
                            .child(tema::boton("guardar-perfil", "Guardar", true, !self.ocupado).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.guardar_perfil(cx))))
                            .child(tema::boton("recargar-perfil", "Volver a cargar", false, !self.ocupado).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.cargar_perfil(cx)))),
                    )
                    .when_some(self.nota_perfil.clone(), |d, n| d.child(n.dibujar())),
            )
    }

    fn vista_config(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let campo = |titulo: &'static str, entrada: &Entity<Entrada>, ayuda: &'static str| {
            div().flex().flex_col().gap_1().child(tema::etiqueta(titulo)).child(entrada.clone()).child(tema::ayuda(ayuda))
        };
        let token = ajustes::token().unwrap_or_default();
        div()
            .id("config")
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .child(campo("Servidor", &self.servidor, "Dejalo vacío para que se busque solo (la IP publicada en la página). Si no, la IP que te pasó quien aloja."))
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
                            .child(tema::boton("buscar-carpeta", "Elegir...", false, true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.elegir_carpeta(cx))))
                            .child(tema::boton("detectar-carpeta", "Detectar", false, true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.detectar_carpeta(cx)))),
                    )
                    .child(tema::ayuda("Vacía: se busca en las bibliotecas de Steam.")),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().w(px(120.)).child(campo("Idioma", &self.idioma, "ENG, FRA, DEU...")))
                    .child(div().flex_1().min_w(px(0.)).child(campo("Argumentos extra", &self.argumentos, "Para Nosgoth.exe (por ejemplo -log)."))),
            )
            .child(
                tema::casilla("cerrar", "Cerrar el lanzador al abrir el juego", self.cerrar_al_jugar).on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                    v.cerrar_al_jugar = !v.cerrar_al_jugar;
                    cx.notify();
                })),
            )
            .child(
                tema::casilla("accesos", "Accesos directos en el escritorio", self.accesos_directos).on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                    v.accesos_directos = !v.accesos_directos;
                    cx.notify();
                })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(tema::boton("guardar-config", "Guardar", true, true).on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.guardar_config(cx))))
                    .child(tema::boton("abrir-datos", "Abrir carpeta de datos", false, true).on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.open_url(&format!("file:///{}", ajustes::carpeta().display().to_string().replace('\\', "/")));
                    })))
                    .when_some(self.nota_config.clone(), |d, n| d.child(n.dibujar())),
            )
            .child(tema::ayuda(format!("Tu identificador de jugador: {token}  (guardalo si cambiás de PC: está en token.txt)")))
    }
}

/// Lee las novedades del trabajo en segundo plano hasta que termina (o se cierra la ventana).
async fn escuchar(this: WeakEntity<Lanzador>, cx: &mut AsyncApp, rx: Receiver<Novedad>) {
    loop {
        cx.background_executor().timer(Duration::from_millis(100)).await;
        let mut nuevas = Vec::new();
        let terminado = loop {
            match rx.try_recv() {
                Ok(n) => nuevas.push(n),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        if !nuevas.is_empty()
            && this
                .update(cx, |v, cx| {
                    for n in nuevas {
                        v.aplicar(n, cx);
                    }
                })
                .is_err()
        {
            return;
        }
        if terminado {
            return;
        }
    }
}

impl Render for Lanzador {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cuerpo = match self.pestana {
            Pestana::Jugar => self.vista_jugar(cx).into_any_element(),
            Pestana::Perfil => self.vista_perfil(cx).into_any_element(),
            Pestana::Configuracion => self.vista_config(cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(tema::fondo())
            .text_color(tema::texto())
            .font_family("Segoe UI")
            .child(self.encabezado(cx))
            .child(div().flex_1().min_h(px(0.)).p_6().overflow_hidden().child(cuerpo))
            .child(
                div()
                    .px_6()
                    .py_2()
                    .border_t_1()
                    .border_color(tema::borde())
                    .text_size(px(11.))
                    .text_color(tema::texto_tenue())
                    .child(format!("Nosgoth Argentina {} · servidor privado entre amigos", env!("CARGO_PKG_VERSION"))),
            )
    }
}
