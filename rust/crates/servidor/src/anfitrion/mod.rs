//! Todo lo que hace la PC que aloja para levantar el servidor privado:
//! elegir la IP con la que la ven los amigos (Tailscale, pública abierta por UPnP o la de la casa), publicarla en la
//! página, abrir el firewall, armar el paquete para los amigos, prender el emulador y el servidor dedicado del juego.

pub mod dedicado;
pub mod paquete;
pub mod parche_script;
pub mod sistema;
pub mod upnp;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::Child;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use comun::juego::Juego;
use comun::red;

use crate::config::Config;

/// Opciones de `iniciar`.
#[derive(Debug, Clone, Default)]
pub struct Opciones {
    /// IP con la que te ven tus amigos. Si falta, se elige sola.
    pub ip: Option<String>,
    pub puerto: Option<u16>,
    pub juego: Option<PathBuf>,
    /// No tocar el router.
    pub sin_router: bool,
    /// No subir la IP a la página.
    pub sin_publicar: bool,
    /// Solo el emulador, sin el servidor dedicado del juego.
    pub sin_dedicado: bool,
}

/// Tipo de cada mensaje que va dando el arranque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nivel {
    /// Algo que está por hacer o un dato.
    Paso,
    /// Algo que salió bien.
    Listo,
    /// Algo que salió mal pero no impide seguir.
    Atencion,
}

/// A quién se le cuentan los pasos: la consola (`nosgoth-servidor`) o la ventana del lanzador.
pub type Informe = Arc<dyn Fn(Nivel, String) + Send + Sync>;

/// Informe que escribe en la consola.
pub fn informe_consola() -> Informe {
    Arc::new(|nivel, t| match nivel {
        Nivel::Paso => println!("  · {t}"),
        Nivel::Listo => println!("  ✔ {t}"),
        Nivel::Atencion => println!("  ! {t}"),
    })
}

/// La IP elegida y por qué.
#[derive(Debug, Clone)]
pub struct Direcciones {
    pub ip: String,
    pub ip_local: Option<Ipv4Addr>,
    pub es_la_de_la_casa: bool,
}

/// Elige la IP para los amigos: la pedida, o Tailscale > pública (UPnP o abierta a mano) > la de la casa.
fn elegir_ip(op: &Opciones, puerto: u16, r: &Informe) -> Result<Direcciones> {
    let ok = |t: &str| r(Nivel::Listo, t.to_string());
    let aviso = |t: &str| r(Nivel::Atencion, t.to_string());
    let info = |t: &str| r(Nivel::Paso, t.to_string());
    let ip_local = red::ip_local();
    let ip_tailscale = red::ip_tailscale();
    let mut publica = None;
    let automatica = op.ip.is_none() && ip_tailscale.is_none();
    if automatica && !op.sin_router && let Some(local) = ip_local {
        info("Abriendo los puertos en el router (UPnP)...");
        match upnp::configurar(true, local, puerto) {
            Ok((router, resultados)) => {
                let bien = resultados.iter().filter(|r| r.error.is_none()).count();
                if bien == resultados.len() {
                    ok(&format!("Puertos abiertos en el router ({bien}/{}).", resultados.len()));
                } else {
                    aviso(&format!("El router aceptó {bien} de {} puertos.", resultados.len()));
                    for r in resultados.iter().filter(|r| r.error.is_some()) {
                        info(&format!("{} {}: {}", r.protocolo.nombre(), r.puerto, r.error.as_deref().unwrap_or("")));
                    }
                }
                match router.ip_externa() {
                    Some(ext) if red::es_privada(ext) => {
                        aviso(&format!(
                            "Pero el router recibe la IP {ext}, que no es pública: tu proveedor de internet (o un segundo router) \
                             está en el medio y desde afuera no se llega. Usen Tailscale (ver LEEME.md)."
                        ));
                    }
                    Some(ext) => publica = Some(ext),
                    None => {}
                }
            }
            Err(_) => {
                aviso("El router no tiene UPnP activado. Activalo en su configuración, abrí los puertos a mano");
                aviso(&format!("(TCP 80, {puerto}, 10455 y UDP 7777, 27015 hacia esta PC) o usen Tailscale."));
            }
        }
    }
    // Sin UPnP (puertos abiertos a mano en el router): preguntarle a internet.
    if automatica && !op.sin_router && publica.is_none() {
        match sistema::ip_publica() {
            Some(ip) => {
                info(&format!(
                    "IP pública: {ip} (los puertos tienen que estar abiertos en el router hacia {}).",
                    ip_local.map(|i| i.to_string()).unwrap_or_default()
                ));
                publica = Some(ip);
            }
            None => aviso("No pude averiguar la IP pública; queda la de la casa."),
        }
    }
    let ip = op
        .ip
        .clone()
        .or_else(|| ip_tailscale.map(|i| i.to_string()))
        .or_else(|| publica.map(|i| i.to_string()))
        .or_else(|| ip_local.map(|i| i.to_string()));
    let Some(ip) = ip else { bail!("No encontré ninguna IP de esta PC. ¿Está conectada a una red?") };
    let es_la_de_la_casa = ip_local.is_some_and(|l| l.to_string() == ip);
    Ok(Direcciones { ip, ip_local, es_la_de_la_casa })
}

/// Carpetas de trabajo: el repositorio (si se está corriendo desde él) y la carpeta de datos del emulador.
#[derive(Debug, Clone)]
pub struct Rutas {
    pub repo: Option<PathBuf>,
    pub servidor: PathBuf,
}

impl Rutas {
    pub fn desde(servidor: PathBuf) -> Rutas {
        let repo = servidor
            .canonicalize()
            .ok()
            .and_then(|s| s.parent().map(|p| p.to_path_buf()))
            .filter(|r| r.join("parche-cliente.txt").is_file());
        Rutas { repo, servidor }
    }

    /// Dónde dejar el paquete para los amigos.
    fn carpeta_paquete(&self) -> PathBuf {
        self.repo.clone().unwrap_or_else(|| self.servidor.clone())
    }
}

/// Lo que hace el servidor dedicado en marcha.
pub struct Dedicado {
    pub proceso: Child,
}

impl Dedicado {
    /// Cierra el servidor dedicado que abrimos.
    pub fn cerrar(mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
    }
}

/// Abre el servidor dedicado, le aplica el parche en memoria y revisa que haya conectado con Steam.
pub async fn arrancar_dedicado(juego: Juego, emulador: String, rutas: &Rutas, r: &Informe) -> Result<Dedicado> {
    let ok = |t: &str| r(Nivel::Listo, t.to_string());
    let aviso = |t: &str| r(Nivel::Atencion, t.to_string());
    r(Nivel::Paso, "Abriendo el servidor de partidas...".into());
    let r2 = r.clone();
    let proceso = tokio::task::spawn_blocking(move || {
        dedicado::asegurar_steam(&mut |t| r2(Nivel::Atencion, t.to_string()));
        let inicio = SystemTime::now();
        dedicado::iniciar(&juego, &emulador, comun::PUERTO_JUEGO).map(|p| (p, inicio))
    })
    .await
    .context("Falló el arranque del servidor dedicado")??;
    let (proceso, inicio) = proceso;
    let pid = proceso.id();
    // El juego abre su propia ventana de consola aunque se lo lance sin ventana: se esconde apenas aparece
    // (su registro se lee del archivo).
    std::thread::spawn(move || {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(500));
            if !comun::procesos::esta_vivo(pid) {
                return;
            }
            comun::procesos::esconder_ventanas(pid);
        }
    });
    if let Some(repo) = &rutas.repo
        && repo.join("volcados").is_dir()
    {
        let _ = std::fs::write(repo.join("volcados").join("pid-servidor.txt"), pid.to_string());
    }
    ok(&format!("Servidor de partidas abierto (proceso {pid})."));

    // Sin el parche del script de acceso, el dedicado expulsa a todos los jugadores al autenticarlos.
    let r3 = r.clone();
    let parche = tokio::task::spawn_blocking(move || parche_script::aplicar(pid, Duration::from_secs(90), |t| r3(Nivel::Paso, t)));
    let steam = tokio::task::spawn_blocking(move || dedicado::conecto_con_steam(inicio, Duration::from_secs(40)));
    match parche.await {
        Ok(Ok(r)) if r.iter().all(|(_, e)| matches!(e, parche_script::Estado::Aplicado | parche_script::Estado::YaEstaba)) => {
            ok("Script de acceso parcheado.")
        }
        Ok(Ok(_)) => aviso("No pude parchear el script de acceso: los jugadores pueden ser expulsados al entrar."),
        Ok(Err(e)) => aviso(&format!("No pude parchear el script de acceso: {e:#}")),
        Err(e) => aviso(&format!("No pude parchear el script de acceso: {e}")),
    }
    if let Ok(Some(false)) = steam.await {
        aviso("El servidor de partidas no pudo conectarse con Steam: las partidas van a decir \"NoServers\". Abrí Steam, esperá a que inicie sesión y volvé a prender el servidor.");
    }
    Ok(Dedicado { proceso })
}

/// Servidor en marcha: el emulador y, si se pidió, el servidor de partidas del juego.
pub struct Alojamiento {
    /// IP que hay que pasarles a los amigos.
    pub ip: String,
    /// La IP es la de la red de la casa (solo sirve para los que están conectados a la misma red).
    pub es_la_de_la_casa: bool,
    /// Paquete armado para los amigos, si se pudo.
    pub paquete: Option<PathBuf>,
    /// Faltan las reglas del firewall de Windows (crearlas necesita permiso de administrador).
    pub falta_firewall: bool,
    servidor: crate::Servidor,
    dedicado: Option<Dedicado>,
}

impl Alojamiento {
    /// Nombres de los jugadores con el juego conectado ahora.
    pub fn conectados(&self) -> Vec<String> {
        let interno = self.servidor.estado.bloquear();
        interno.usuarios.todos().filter(|u| interno.conexiones.de_jugador(u.sem_id) > 0).map(|u| u.nickname.clone()).collect()
    }

    /// Archivo donde el emulador anota todo lo que pasa (una línea JSON por evento).
    pub fn registro(&self) -> Option<PathBuf> {
        self.servidor.estado.registro.ruta().map(|r| r.to_path_buf())
    }

    /// ¿Se prendió el servidor de partidas?
    pub fn con_servidor_de_partidas(&self) -> bool {
        self.dedicado.is_some()
    }

    /// Apaga el servidor de partidas y el emulador.
    pub async fn apagar(self) {
        if let Some(d) = self.dedicado {
            d.cerrar();
        }
        self.servidor.detener().await;
    }
}

/// Levanta todo: IP, router, página, firewall, paquete, emulador y servidor dedicado. Va contando cada paso.
pub async fn levantar(op: Opciones, rutas: Rutas, consola: bool, r: Informe) -> Result<Alojamiento> {
    let ok = |t: &str| r(Nivel::Listo, t.to_string());
    let aviso = |t: &str| r(Nivel::Atencion, t.to_string());
    let mut config = Config::desde_entorno(rutas.servidor.clone());
    config.consola = consola;
    if let Some(p) = op.puerto {
        config.puerto = p;
    }
    let puerto = config.puerto;
    let juego = match &op.juego {
        Some(c) => Juego::en(c).with_context(|| format!("No encontré Nosgoth en {}", c.display()))?,
        None => Juego::buscar().context("No encontré Nosgoth instalado en Steam.")?,
    };

    let dir = tokio::task::spawn_blocking({
        let op = op.clone();
        let r = r.clone();
        move || elegir_ip(&op, puerto, &r)
    })
    .await??;
    // Publicar la IP en la página (solo IPs públicas).
    let es_publica = dir.ip.parse::<Ipv4Addr>().is_ok_and(|i| !red::es_privada(i));
    if !op.sin_publicar && es_publica && let Some(repo) = &rutas.repo {
        match sistema::publicar_ip(repo, &dir.ip) {
            Ok(sistema::Publicacion::Publicada) => ok(&format!("IP publicada en la página ({}). Tarda 1-2 minutos en verse.", dir.ip)),
            Ok(sistema::Publicacion::SinCambios) => {}
            Err(e) => aviso(&format!("{e:#}")),
        }
    }

    let falta_firewall = match sistema::asegurar_firewall(&upnp::puertos_nosgoth(puerto)) {
        sistema::Firewall::Creado => {
            ok("Reglas del firewall creadas.");
            false
        }
        sistema::Firewall::YaEstaba => false,
        sistema::Firewall::FaltaAdministrador => true,
    };

    let zip = rutas.carpeta_paquete().join("Nosgoth-para-amigos.zip");
    let mut ips = vec![dir.ip.clone()];
    ips.extend(dir.ip_local.map(|i| i.to_string()));
    let paquete = match paquete::buscar_lanzador(rutas.repo.as_deref()) {
        Some(lanzador) => match paquete::armar(&zip, &lanzador, &ips) {
            Ok(()) => Some(zip),
            Err(e) => {
                aviso(&format!("No pude armar el paquete para los amigos: {e:#}"));
                None
            }
        },
        None => {
            aviso(&format!("No encontré {} al lado de este programa: no armé el paquete para los amigos.", paquete::LANZADOR));
            None
        }
    };

    // Emulador (en este mismo programa).
    config.ip_servidor_juego = Some(dir.ip.clone());
    config.ip_local = dir.ip_local;
    let estado = crate::Estado::nuevo(config)?;
    let servidor = crate::iniciar(estado).await?;
    ok("Emulador listo.");

    let dedicado = if op.sin_dedicado {
        None
    } else {
        match arrancar_dedicado(juego, format!("http://127.0.0.1:{puerto}"), &rutas, &r).await {
            Ok(d) => Some(d),
            Err(e) => {
                aviso(&format!("{e:#}"));
                None
            }
        }
    };
    Ok(Alojamiento { ip: dir.ip, es_la_de_la_casa: dir.es_la_de_la_casa, paquete, falta_firewall, servidor, dedicado })
}

/// Levanta todo y corre hasta Ctrl+C (el programa de consola).
pub async fn iniciar(op: Opciones, rutas: Rutas) -> Result<()> {
    let a = levantar(op, rutas, true, informe_consola()).await?;
    println!();
    println!("=================================================================");
    println!(" Servidor listo. IP para tus amigos: {}", a.ip);
    if a.es_la_de_la_casa {
        println!("   (es la IP de tu casa: sirve solo para amigos conectados a tu misma red)");
    }
    if a.falta_firewall {
        println!(" ! Faltan las reglas del firewall: abrí el servidor UNA vez como administrador para crearlas.");
    }
    if let Some(zip) = &a.paquete {
        println!(" Mandales este archivo:  {}", zip.display());
        println!("   Ellos lo descomprimen y abren {}. Nada más.", paquete::LANZADOR);
    }
    println!(" Vos jugás desde esta PC con el lanzador.");
    println!(" Para apagar: cerrá esta ventana o apretá Ctrl+C.");
    println!("=================================================================");

    esperar_cierre().await;
    println!("Apagando...");
    a.apagar().await;
    Ok(())
}

/// Espera Ctrl+C o que se cierre la ventana de la consola.
pub async fn esperar_cierre() {
    #[cfg(windows)]
    {
        if let Ok(mut cierre) = tokio::signal::windows::ctrl_close() {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = cierre.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
