//! `nosgoth-servidor`: el servidor privado de Nosgoth.
//!
//! - Sin argumentos: levanta todo (router, IP, firewall, paquete para amigos, emulador y servidor dedicado).
//! - `emulador`: solo el emulador de los servicios en línea.
//! - `upnp abrir|cerrar|listar`: puertos del router.
//! - `dedicado`: reinicia solo el servidor dedicado del juego contra un emulador que ya esté andando.
//! - `parchear-script <pid>`: aplica el parche en memoria a un servidor dedicado abierto.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use servidor::anfitrion::{self, Opciones, Rutas, upnp};
use servidor::config::{self, Config};

#[derive(Parser)]
#[command(name = "nosgoth-servidor", version, about = "Servidor privado de Nosgoth")]
struct Cli {
    /// Carpeta con `datos/` y `logs/` del emulador (por defecto, `servidor/` del repositorio).
    #[arg(long, global = true)]
    raiz: Option<PathBuf>,
    #[command(subcommand)]
    comando: Option<Comando>,
    #[command(flatten)]
    iniciar: ArgsIniciar,
}

#[derive(clap::Args, Clone, Default)]
struct ArgsIniciar {
    /// IP con la que te ven tus amigos (si falta, se elige sola: Tailscale > pública > la de la casa).
    #[arg(long)]
    ip: Option<String>,
    /// Puerto del emulador.
    #[arg(long)]
    puerto: Option<u16>,
    /// Carpeta de Nosgoth (si falta, se busca en las bibliotecas de Steam).
    #[arg(long)]
    juego: Option<PathBuf>,
    /// No tocar el router.
    #[arg(long)]
    sin_router: bool,
    /// No subir la IP a la página.
    #[arg(long)]
    sin_publicar: bool,
    /// Solo el emulador, sin el servidor dedicado.
    #[arg(long)]
    sin_dedicado: bool,
}

#[derive(Subcommand)]
enum Comando {
    /// Solo el emulador de los servicios en línea (usa las variables PUERTO, IP_LOCAL, IP_SERVIDOR_JUEGO...).
    Emulador,
    /// Puertos del router por UPnP.
    Upnp {
        accion: AccionUpnp,
        /// Puerto del emulador.
        #[arg(long, default_value_t = comun::PUERTO_EMULADOR)]
        puerto: u16,
    },
    /// Reinicia el servidor dedicado del juego contra un emulador que ya esté andando.
    Dedicado {
        #[arg(long)]
        juego: Option<PathBuf>,
        #[arg(long, default_value = "http://127.0.0.1:3000")]
        emulador: String,
    },
    /// Aplica el parche en memoria del script de acceso a un servidor dedicado abierto.
    ParchearScript {
        pid: u32,
        /// Segundos de espera máxima.
        #[arg(default_value_t = 90)]
        espera: u64,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum AccionUpnp {
    Abrir,
    Cerrar,
    Listar,
}

fn juego(carpeta: Option<PathBuf>) -> Result<comun::juego::Juego> {
    match carpeta {
        Some(c) => comun::juego::Juego::en(&c).with_context(|| format!("No encontré Nosgoth en {}", c.display())),
        None => comun::juego::Juego::buscar().context("No encontré Nosgoth instalado en Steam. Indicá la carpeta con --juego."),
    }
}

async fn ejecutar(cli: Cli) -> Result<()> {
    let raiz = cli.raiz.unwrap_or_else(config::raiz_por_defecto);
    match cli.comando {
        None => {
            let a = cli.iniciar;
            let op = Opciones {
                ip: a.ip,
                puerto: a.puerto,
                juego: a.juego,
                sin_router: a.sin_router,
                sin_publicar: a.sin_publicar,
                sin_dedicado: a.sin_dedicado,
            };
            anfitrion::iniciar(op, Rutas::desde(raiz)).await
        }
        Some(Comando::Emulador) => {
            let config = Config::desde_entorno(raiz);
            let puerto = config.puerto;
            let estado = servidor::Estado::nuevo(config)?;
            let s = servidor::iniciar(estado).await?;
            println!("Emulador escuchando en {} (puerto {puerto})", s.url());
            if let Some(r) = s.estado.registro.ruta() {
                println!("Registro de tráfico: {}", r.display());
            }
            println!("Estado:    GET  /__admin/estado");
            println!("Notificar: POST /__admin/notificar  {{\"a\":\"todos\",\"mensaje\":{{...}}}}");
            anfitrion::esperar_cierre().await;
            s.detener().await;
            Ok(())
        }
        Some(Comando::Upnp { accion, puerto }) => {
            let ip = comun::red::ip_local().context("No encontré la IP de esta PC en la red de la casa")?;
            tokio::task::spawn_blocking(move || -> Result<()> {
                let Some(router) = upnp::Router::buscar(ip)? else {
                    println!("No encontré un router con UPnP.");
                    return Ok(());
                };
                if let Some(ext) = router.ip_externa() {
                    println!("IP externa del router: {ext}");
                }
                match accion {
                    AccionUpnp::Listar => router.listar().iter().for_each(|l| println!("{l}")),
                    AccionUpnp::Abrir | AccionUpnp::Cerrar => {
                        let abrir = matches!(accion, AccionUpnp::Abrir);
                        for r in router.puertos(abrir, &upnp::puertos_nosgoth(puerto), ip) {
                            match r.error {
                                None => println!("OK {} {}", r.protocolo.nombre(), r.puerto),
                                Some(e) => println!("ERROR {} {} ({e})", r.protocolo.nombre(), r.puerto),
                            }
                        }
                    }
                }
                Ok(())
            })
            .await?
        }
        Some(Comando::Dedicado { juego: carpeta, emulador }) => {
            let juego = juego(carpeta)?;
            anfitrion::arrancar_dedicado(juego, emulador, &Rutas::desde(raiz), &anfitrion::informe_consola()).await?;
            Ok(())
        }
        Some(Comando::ParchearScript { pid, espera }) => {
            tokio::task::spawn_blocking(move || anfitrion::parche_script::aplicar(pid, Duration::from_secs(espera), |t| println!("{t}")))
                .await??;
            Ok(())
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("No pude iniciar: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = runtime.block_on(ejecutar(cli)) {
        eprintln!();
        eprintln!("ERROR: {e:#}");
        // Si se abrió con doble clic, que la ventana no se cierre sin dejar leer el error.
        eprintln!("Apretá Enter para cerrar.");
        let _ = std::io::stdin().read_line(&mut String::new());
        std::process::exit(1);
    }
}
