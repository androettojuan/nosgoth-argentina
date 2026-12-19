//! Ventana del lanzador: pestañas Jugar, Servidor, Mi perfil y Configuración. Acá está el estado y lo que hace cada botón;
//! el dibujo está en [`vistas`].
//!
//! El trabajo lento (preparar el juego, hablar con el servidor, achicar la foto) corre en hilos aparte y manda sus
//! novedades por un canal; la ventana las lee cada 100 ms y se redibuja.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use gpui::{
    App, AsyncApp, ClipboardItem, Context, Entity, Image, ImageFormat, PathPromptOptions, ScrollHandle, Subscription, WeakEntity, prelude::*,
};
use servidor::anfitrion::Nivel;

use super::entrada::Entrada;
use crate::ajustes::{self, Ajustes, Alojar};
use crate::alojar::{self, Evento, Fuente};
use crate::preparacion::{self, Aviso};
use crate::{cliente, foto};

mod vistas;

/// Renglones que se guardan de cada registro.
const RENGLONES_REGISTRO: usize = 1500;

/// Cada cuánto se vuelve a mirar si el servidor responde.
const REVISAR_SERVIDOR_CADA: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pestana {
    Jugar,
    Servidor,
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

/// ¿Responde el servidor? (se muestra en la barra lateral)
#[derive(Debug, Clone, PartialEq, Eq)]
enum EstadoServidor {
    Buscando,
    /// Dirección y jugadores conectados (si el servidor lo informa; los viejos no).
    EnLinea(String, Option<usize>),
    Apagado,
}

/// Novedades de los trabajos en segundo plano.
enum Novedad {
    Aviso(Aviso),
    JuegoAbierto,
    Fallo(String),
    PerfilCargado { servidor: String, nombre: String, foto: Option<Vec<u8>> },
    PerfilGuardado { nombre: String },
    FotoLista(Vec<u8>),
    Servidor(EstadoServidor),
    Alojar(Evento),
    Firewall(bool),
}

/// El servidor alojado en esta PC.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Alojamiento {
    Apagado,
    Prendiendo,
    Prendido { ip: String, es_la_de_la_casa: bool, paquete: Option<PathBuf>, falta_firewall: bool },
    Apagando,
}

pub struct Lanzador {
    /// Imagen de presentación del propio juego (se lee de la instalación, no viene con el lanzador).
    arte: Option<Arc<Image>>,
    pestana: Pestana,
    estado_servidor: EstadoServidor,
    ajustes: Ajustes,
    // Jugar
    pasos: Vec<Aviso>,
    error: Option<String>,
    ocupado: bool,
    // Servidor
    alojamiento: Alojamiento,
    pasos_servidor: Vec<(Nivel, String)>,
    error_servidor: Option<String>,
    conectados: Vec<String>,
    registro_emulador: VecDeque<String>,
    registro_partidas: VecDeque<String>,
    registro_visible: Fuente,
    desplazamiento_registro: ScrollHandle,
    /// Para pedirle al hilo del servidor que se apague.
    parar_servidor: Option<Sender<()>>,
    /// Llega algo cuando el hilo del servidor terminó (para no cerrar el programa con el servidor de partidas abierto).
    fin_servidor: Option<Receiver<()>>,
    ip_alojar: Entity<Entrada>,
    puerto_alojar: Entity<Entrada>,
    abrir_router: bool,
    publicar_ip: bool,
    servidor_partidas: bool,
    creando_firewall: bool,
    _al_cerrar: Subscription,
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

impl Drop for Lanzador {
    fn drop(&mut self) {
        self.apagar_y_esperar();
    }
}

/// El splash que trae Nosgoth (`BCMPGame\Splash\PC\Splash.bmp`), si el juego está instalado.
fn arte_del_juego(a: &Ajustes) -> Option<Arc<Image>> {
    let juego = preparacion::encontrar_juego(a).ok()?;
    let bytes = std::fs::read(juego.carpeta().join(r"BCMPGame\Splash\PC\Splash.bmp")).ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Bmp, bytes)))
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
        let servidor = entrada(cx, &a.servidor, "Automático");
        let carpeta = entrada(cx, &a.carpeta_juego, "Automática (se busca en Steam)");
        let idioma = entrada(cx, &a.idioma, "ENG");
        let argumentos = entrada(cx, &a.argumentos_extra, "Ninguno");
        let ip_alojar = entrada(cx, &a.alojar.ip, "Automática");
        let puerto = if a.alojar.puerto == 0 { String::new() } else { a.alojar.puerto.to_string() };
        let puerto_alojar = entrada(cx, &puerto, &comun::PUERTO_EMULADOR.to_string());
        // Al salir del programa se apaga el servidor (y con él el servidor de partidas del juego). Cerrar la
        // ventana libera la ventana antes que esto: para ese caso está el `Drop` de abajo.
        let al_cerrar = cx.on_app_quit(|v: &mut Lanzador, _| {
            v.apagar_y_esperar();
            async {}
        });
        let mut v = Lanzador {
            alojamiento: Alojamiento::Apagado,
            pasos_servidor: Vec::new(),
            error_servidor: None,
            conectados: Vec::new(),
            registro_emulador: VecDeque::new(),
            registro_partidas: VecDeque::new(),
            registro_visible: Fuente::Partidas,
            desplazamiento_registro: ScrollHandle::new(),
            parar_servidor: None,
            fin_servidor: None,
            ip_alojar,
            puerto_alojar,
            abrir_router: a.alojar.abrir_router,
            publicar_ip: a.alojar.publicar_ip,
            servidor_partidas: a.alojar.servidor_partidas,
            creando_firewall: false,
            _al_cerrar: al_cerrar,
            arte: arte_del_juego(&a),
            pestana,
            estado_servidor: EstadoServidor::Buscando,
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
        v.vigilar_servidor(cx);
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

    /// Como [`Self::en_segundo_plano`], pero el trabajo recibe el canal mismo (para pasárselo a otros hilos).
    fn en_segundo_plano_con_canal(&mut self, cx: &mut Context<Self>, trabajo: impl FnOnce(Sender<Novedad>) + Send + 'static) {
        let (tx, rx) = channel::<Novedad>();
        std::thread::spawn(move || trabajo(tx));
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| escuchar(this, cx, rx).await).detach();
    }

    fn aplicar(&mut self, n: Novedad, cx: &mut Context<Self>) {
        match n {
            Novedad::Aviso(a) => self.pasos.push(a),
            Novedad::JuegoAbierto => {
                self.ocupado = false;
                // Se esconde en la bandeja (el servidor, si se aloja, sigue andando).
                if self.ajustes.cerrar_al_jugar {
                    cx.spawn(async move |_, cx: &mut AsyncApp| {
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                        crate::bandeja::esconder_ventana();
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
            Novedad::Servidor(estado) => self.estado_servidor = estado,
            Novedad::Alojar(e) => self.aplicar_servidor(e),
            Novedad::Firewall(creadas) => {
                self.creando_firewall = false;
                if let Alojamiento::Prendido { falta_firewall, .. } = &mut self.alojamiento {
                    *falta_firewall = !creadas;
                }
            }
            Novedad::FotoLista(png) => {
                self.ocupado = false;
                self.foto_nueva = Some(png);
                self.nota_perfil = Some(Nota::Info("Foto nueva lista: tocá Guardar.".into()));
            }
        }
        cx.notify();
    }

    /// Mira cada tanto si el servidor responde, mientras la ventana esté abierta.
    fn vigilar_servidor(&mut self, cx: &mut Context<Self>) {
        self.en_segundo_plano(cx, move |enviar| {
            loop {
                // Se leen de nuevo cada vez por si se cambió el servidor en Configuración.
                let estado = match preparacion::servidor_disponible(&Ajustes::cargar()) {
                    Some(s) => {
                        let n = cliente::conectados(&s);
                        EstadoServidor::EnLinea(s, n)
                    }
                    None => EstadoServidor::Apagado,
                };
                enviar(Novedad::Servidor(estado));
                std::thread::sleep(REVISAR_SERVIDOR_CADA);
            }
        });
    }

    fn aplicar_servidor(&mut self, e: Evento) {
        match e {
            Evento::Paso(nivel, texto) => self.pasos_servidor.push((nivel, texto)),
            Evento::Prendido { ip, es_la_de_la_casa, paquete, falta_firewall } => {
                self.alojamiento = Alojamiento::Prendido { ip, es_la_de_la_casa, paquete, falta_firewall };
                self.estado_servidor = EstadoServidor::EnLinea("127.0.0.1".into(), Some(0));
            }
            Evento::Conectados(n) => self.conectados = n,
            Evento::Registro(fuente, renglones) => {
                let lista = match fuente {
                    Fuente::Emulador => &mut self.registro_emulador,
                    Fuente::Partidas => &mut self.registro_partidas,
                };
                lista.extend(renglones);
                while lista.len() > RENGLONES_REGISTRO {
                    lista.pop_front();
                }
                if fuente == self.registro_visible {
                    self.desplazamiento_registro.scroll_to_bottom();
                }
            }
            Evento::Fallo(e) => {
                self.error_servidor = Some(e);
                self.alojamiento = Alojamiento::Apagado;
                self.parar_servidor = None;
            }
            Evento::Apagado => {
                self.alojamiento = Alojamiento::Apagado;
                self.estado_servidor = EstadoServidor::Buscando;
                self.pasos_servidor.clear();
                self.conectados.clear();
                self.parar_servidor = None;
                self.fin_servidor = None;
            }
        }
    }

    // ------------------------------------------------------------------ acciones del servidor

    fn opciones_alojar(&self, cx: &App) -> Alojar {
        Alojar {
            ip: self.ip_alojar.read(cx).texto().trim().to_string(),
            puerto: self.puerto_alojar.read(cx).texto().trim().parse().unwrap_or(0),
            abrir_router: self.abrir_router,
            publicar_ip: self.publicar_ip,
            servidor_partidas: self.servidor_partidas,
        }
    }

    /// Apaga el servidor alojado (si hay) y espera a que cierre el servidor de partidas.
    fn apagar_y_esperar(&mut self) {
        if let Some(parar) = self.parar_servidor.take() {
            let _ = parar.send(());
        }
        if let Some(fin) = self.fin_servidor.take() {
            let _ = fin.recv_timeout(Duration::from_secs(10));
        }
    }

    fn prender_servidor(&mut self, cx: &mut Context<Self>) {
        if self.alojamiento != Alojamiento::Apagado {
            return;
        }
        let texto_puerto = self.puerto_alojar.read(cx).texto().trim().to_string();
        if !texto_puerto.is_empty() && texto_puerto.parse::<u16>().is_err() {
            self.error_servidor = Some("El puerto tiene que ser un número entre 1 y 65535.".into());
            cx.notify();
            return;
        }
        self.ajustes.alojar = self.opciones_alojar(cx);
        let _ = self.ajustes.guardar();
        self.alojamiento = Alojamiento::Prendiendo;
        self.pasos_servidor.clear();
        self.registro_emulador.clear();
        self.registro_partidas.clear();
        self.error_servidor = None;
        let (parar, al_parar) = channel();
        let (avisar_fin, fin) = channel();
        self.parar_servidor = Some(parar);
        self.fin_servidor = Some(fin);
        let a = self.ajustes.clone();
        self.en_segundo_plano_con_canal(cx, move |tx| {
            let enviar: Arc<dyn Fn(Evento) + Send + Sync> = Arc::new(move |e| {
                let _ = tx.send(Novedad::Alojar(e));
            });
            alojar::correr(&a, al_parar, enviar);
            let _ = avisar_fin.send(());
        });
        cx.notify();
    }

    fn apagar_servidor(&mut self, cx: &mut Context<Self>) {
        if let Some(parar) = self.parar_servidor.take() {
            let _ = parar.send(());
            self.alojamiento = Alojamiento::Apagando;
            cx.notify();
        }
    }

    fn crear_firewall(&mut self, cx: &mut Context<Self>) {
        if self.creando_firewall {
            return;
        }
        self.creando_firewall = true;
        let puerto = if self.ajustes.alojar.puerto == 0 { comun::PUERTO_EMULADOR } else { self.ajustes.alojar.puerto };
        self.en_segundo_plano(cx, move |enviar| enviar(Novedad::Firewall(alojar::crear_firewall(puerto))));
        cx.notify();
    }

    fn ver_registro(&mut self, fuente: Fuente, cx: &mut Context<Self>) {
        self.registro_visible = fuente;
        self.desplazamiento_registro.scroll_to_bottom();
        cx.notify();
    }

    fn copiar_ip(&mut self, cx: &mut Context<Self>) {
        if let Alojamiento::Prendido { ip, .. } = &self.alojamiento {
            cx.write_to_clipboard(ClipboardItem::new_string(ip.clone()));
        }
    }

    fn mostrar_paquete(&mut self, cx: &mut Context<Self>) {
        if let Alojamiento::Prendido { paquete: Some(p), .. } = &self.alojamiento {
            cx.reveal_path(p);
        }
    }

    // ------------------------------------------------------------------ acciones

    /// Pedido de la bandeja o de otra copia del lanzador (la ventana ya se mostró).
    pub fn atender(&mut self, pedido: crate::bandeja::Accion, cx: &mut Context<Self>) {
        use crate::bandeja::Accion;
        match pedido {
            Accion::Jugar => {
                self.cambiar_pestana(Pestana::Jugar, cx);
                self.jugar(cx);
            }
            Accion::Perfil => self.cambiar_pestana(Pestana::Perfil, cx),
            Accion::Servidor => self.cambiar_pestana(Pestana::Servidor, cx),
            Accion::Abrir | Accion::Salir => {}
        }
    }

    /// Aprieta "Jugar" (lo usa el acceso directo del escritorio).
    pub fn empezar_a_jugar(&mut self, cx: &mut Context<Self>) {
        self.jugar(cx);
    }

    fn jugar(&mut self, cx: &mut Context<Self>) {
        if self.ocupado {
            return;
        }
        let servidor = self.servidor.read(cx).texto().trim().to_string();
        if servidor != self.ajustes.servidor {
            self.ajustes.servidor = servidor;
            let _ = self.ajustes.guardar();
            self.servidor_perfil = None;
            self.perfil_pedido = false;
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
            alojar: self.opciones_alojar(cx),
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
