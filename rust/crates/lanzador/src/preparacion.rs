//! Todo lo que pasa al tocar "Jugar": encontrar el juego, prepararlo, encontrar el servidor y abrir Nosgoth.
//! Corre en un hilo aparte y va contando lo que hace con [`Aviso`].

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use comun::juego::Juego;
use comun::procesos;

use crate::ajustes::{self, Ajustes};
use crate::cliente::{self, Sonda};
use crate::puente;

/// Lo que se le cuenta a la ventana mientras se prepara todo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aviso {
    /// Empieza un paso.
    Paso(String),
    /// Algo salió bien.
    Listo(String),
    /// Algo para tener en cuenta (no frena).
    Atencion(String),
}

/// El juego, según los ajustes (carpeta elegida o búsqueda en Steam).
pub fn encontrar_juego(a: &Ajustes) -> Result<Juego> {
    match a.carpeta_manual() {
        Some(c) => Juego::en(&c).with_context(|| format!("En {} no está Nosgoth (falta Binaries\\Win32\\Nosgoth.exe).", c.display())),
        None => Juego::buscar().context("No encontré Nosgoth instalado. Instalalo desde Steam o elegí la carpeta en Configuración."),
    }
}

/// Lista de servidores incluida en el paquete (`servidor.txt` al lado del lanzador, una dirección por línea).
fn servidores_del_paquete() -> Vec<String> {
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return Vec::new() };
    std::fs::read_to_string(dir.join("servidor.txt"))
        .map(|t| t.lines().map(|l| l.trim().trim_start_matches('\u{feff}').to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

/// Direcciones a probar, en orden: la elegida a mano; si no, esta PC (si aloja), la de la página, las del paquete y
/// la última que anduvo.
pub fn candidatos(a: &Ajustes) -> Vec<String> {
    if let Some(s) = a.servidor_manual() {
        return vec![s];
    }
    let mut lista = Vec::new();
    if cliente::sondear("127.0.0.1", Duration::from_millis(800)) == Sonda::Propio {
        lista.push("127.0.0.1".to_string());
    }
    lista.extend(cliente::servidor_de_la_pagina());
    lista.extend(servidores_del_paquete());
    lista.extend(ajustes::ultimo_servidor());
    let mut unicos: Vec<String> = Vec::new();
    for c in lista {
        if !unicos.contains(&c) {
            unicos.push(c);
        }
    }
    unicos
}

/// Primer servidor que responde.
pub fn buscar_servidor(a: &Ajustes, aviso: &mut dyn FnMut(Aviso)) -> Result<String> {
    let lista = candidatos(a);
    if lista.is_empty() {
        bail!("No sé a qué servidor conectarme. Escribí su IP en Configuración.");
    }
    for c in &lista {
        aviso(Aviso::Paso(format!("Buscando el servidor en {c}...")));
        if cliente::sondear(c, Duration::from_secs(4)) != Sonda::Nada {
            ajustes::guardar_ultimo_servidor(c);
            return Ok(c.clone());
        }
    }
    bail!(
        "El servidor no responde ({}). Avisale a quien aloja que lo abra; si ya está abierto, puede que su IP haya \
         cambiado: pedile la nueva o el zip de nuevo.",
        lista.join(", ")
    )
}

/// Primer servidor que responde, sin avisos ni guardar nada (para mostrar el estado en la ventana).
pub fn servidor_disponible(a: &Ajustes) -> Option<String> {
    candidatos(a).into_iter().find(|c| cliente::sondear(c, Duration::from_secs(3)) != Sonda::Nada)
}

/// Steam tiene que estar abierto: el juego inicia sesión con tu cuenta de Steam.
/// Si no hay sesión, el juego se queda colgado en "Connecting to Online Suite", así que se espera a que la haya.
fn asegurar_steam(aviso: &mut dyn FnMut(Aviso)) -> Result<()> {
    if procesos::existe("steam.exe") && !comun::juego::steam_sin_sesion() {
        return Ok(());
    }
    if !procesos::existe("steam.exe") {
        aviso(Aviso::Paso("Abriendo Steam...".into()));
        let _ = Command::new("explorer.exe").arg("steam://open/main").spawn();
    }
    aviso(Aviso::Paso("Esperando que Steam inicie sesión...".into()));
    let fin = Instant::now() + Duration::from_secs(120);
    while Instant::now() < fin {
        if procesos::existe("steam.exe") && !comun::juego::steam_sin_sesion() {
            // Recién conectado: le da unos segundos para que termine de cargar.
            std::thread::sleep(Duration::from_secs(5));
            aviso(Aviso::Listo("Steam listo.".into()));
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    bail!("Steam no tiene ninguna cuenta conectada. Abrí Steam, entrá con tu cuenta y tocá Jugar de nuevo.")
}

#[cfg(windows)]
fn sin_ventana(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn sin_ventana(_c: &mut Command) {}

/// El juego parcheado siempre habla con localhost: si el servidor está en otra PC, se abre el puente (otro proceso
/// de este mismo programa, sin ventana, que se cierra cuando se cierra el juego).
fn abrir_puente(servidor: &str, aviso: &mut dyn FnMut(Aviso)) -> Result<()> {
    if puente::puerto_ocupado(comun::PUERTO_EMULADOR) {
        if cliente::sondear("127.0.0.1", Duration::from_secs(2)) == Sonda::Vivo {
            // Quedó un puente abierto de antes: sirve si va al mismo servidor; si no, hay que cerrarlo.
            aviso(Aviso::Atencion("Ya había un puente abierto; lo uso.".into()));
            return Ok(());
        }
        bail!("Algo ya usa el puerto {} en esta PC (¿otro servidor abierto?). Cerralo primero.", comun::PUERTO_EMULADOR);
    }
    aviso(Aviso::Paso(format!("Abriendo el puente hacia {servidor}...")));
    let exe = std::env::current_exe().context("No sé dónde está el lanzador")?;
    let mut c = Command::new(exe);
    c.args(["--puente", servidor]);
    sin_ventana(&mut c);
    c.spawn().context("No pude abrir el puente")?;
    let fin = Instant::now() + Duration::from_secs(8);
    while Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(500));
        if cliente::sondear("127.0.0.1", Duration::from_secs(2)) != Sonda::Nada {
            return Ok(());
        }
    }
    bail!("El puente no responde. ¿El firewall de Windows lo bloqueó?")
}

/// Prepara todo y abre el juego. Devuelve el servidor usado.
pub fn jugar(a: &Ajustes, aviso: &mut dyn FnMut(Aviso)) -> Result<String> {
    aviso(Aviso::Paso("Buscando Nosgoth...".into()));
    let juego = encontrar_juego(a)?;
    aviso(Aviso::Listo(format!("Nosgoth en {}", juego.carpeta().display())));

    if procesos::existe("Nosgoth.exe") {
        bail!("Nosgoth ya está abierto. Cerralo y tocá Jugar de nuevo.");
    }
    asegurar_steam(aviso)?;

    aviso(Aviso::Paso("Preparando el juego...".into()));
    if juego.asegurar_cache_plantillas()? {
        aviso(Aviso::Listo("Catálogo de ítems preparado.".into()));
    }
    juego.asegurar_appid()?;
    let cambios = comun::parche::leer(comun::parche::PARCHE_INCLUIDO)?;
    for r in comun::parche::aplicar(&juego.bin(), &cambios)? {
        if r.aplicados > 0 {
            aviso(Aviso::Listo(format!("Parcheado {} ({} cambios; copia en {}.original).", r.archivo, r.aplicados, r.archivo)));
        }
    }

    let servidor = buscar_servidor(a, aviso)?;
    aviso(Aviso::Listo(format!("Servidor encontrado: {servidor}")));
    let token = ajustes::token()?;

    if a.accesos_directos {
        match crate::accesos::asegurar(&juego.exe()) {
            Ok(nuevos) => {
                for n in nuevos {
                    aviso(Aviso::Listo(format!("Acceso directo \"{}\" creado en el escritorio.", n.trim_end_matches(".lnk"))));
                }
            }
            Err(e) => aviso(Aviso::Atencion(format!("No pude crear los accesos directos: {e:#}"))),
        }
    }

    let base = if cliente::es_esta_pc(&servidor) {
        cliente::base("127.0.0.1")
    } else {
        abrir_puente(&servidor, aviso)?;
        format!("http://localhost:{}", comun::PUERTO_EMULADOR)
    };

    aviso(Aviso::Paso("Abriendo Nosgoth...".into()));
    let mut args = vec![format!("-language={}", a.idioma()), format!("-eims={token}"), format!("-phAddress={base}")];
    args.extend(a.argumentos_extra.split_whitespace().map(str::to_string));
    Command::new(juego.exe())
        .current_dir(juego.bin())
        .args(&args)
        .spawn()
        .with_context(|| format!("No pude abrir {}", juego.exe().display()))?;
    aviso(Aviso::Listo("¡Nosgoth abierto! Que lo disfrutes.".into()));
    Ok(servidor)
}

/// Carpeta del juego detectada (para mostrar en Configuración).
pub fn carpeta_detectada() -> Option<PathBuf> {
    Juego::buscar().map(|j| j.carpeta().to_path_buf())
}
