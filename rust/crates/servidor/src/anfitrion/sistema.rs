//! Lo que la PC que aloja necesita del sistema: IP pública, firewall de Windows y publicar la IP en la página.

use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use super::upnp::Protocolo;

/// IP pública de esta conexión, preguntándole a internet (sirve cuando los puertos se abrieron a mano).
pub fn ip_publica() -> Option<Ipv4Addr> {
    use ureq::tls::{TlsConfig, TlsProvider};
    let config = ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).build())
        .timeout_global(Some(Duration::from_secs(5)))
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let texto = agente.get("https://api.ipify.org").call().ok()?.body_mut().read_to_string().ok()?;
    texto.trim().parse().ok().filter(|ip| !comun::red::es_privada(*ip))
}

/// Comando sin ventana propia y sin mostrar su salida.
fn comando(programa: &str) -> Command {
    let mut c = Command::new(programa);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub const REGLA_TCP: &str = "Nosgoth privado (TCP)";
pub const REGLA_UDP: &str = "Nosgoth privado (UDP)";

#[cfg(windows)]
fn netsh(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    let mut c = comando("netsh");
    // netsh tiene su propia forma de leer comillas: se le pasa la línea tal cual (name="...").
    c.raw_arg(args.join(" "));
    c.status().is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn netsh(_args: &[&str]) -> bool {
    false
}

/// Resultado de revisar el firewall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firewall {
    YaEstaba,
    Creado,
    /// Faltan las reglas y no se pudieron crear (hace falta abrir el servidor como administrador una vez).
    FaltaAdministrador,
}

/// ¿Ya están las reglas del firewall?
pub fn reglas_firewall_creadas() -> bool {
    netsh(&["advfirewall", "firewall", "show", "rule", &format!("name=\"{REGLA_TCP}\"")])
}

/// Permite la entrada de los puertos de Nosgoth en el firewall de Windows (solo se puede como administrador).
pub fn asegurar_firewall(puertos: &[(Protocolo, u16)]) -> Firewall {
    if reglas_firewall_creadas() {
        return Firewall::YaEstaba;
    }
    let lista = |p: Protocolo| puertos.iter().filter(|(x, _)| *x == p).map(|(_, n)| n.to_string()).collect::<Vec<_>>().join(",");
    let crear = |nombre: &str, p: Protocolo| {
        netsh(&[
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name=\"{nombre}\""),
            "dir=in",
            "action=allow",
            &format!("protocol={}", p.nombre()),
            &format!("localport={}", lista(p)),
        ])
    };
    if crear(REGLA_TCP, Protocolo::Tcp) && crear(REGLA_UDP, Protocolo::Udp) { Firewall::Creado } else { Firewall::FaltaAdministrador }
}

/// ¿Hay `git` en esta PC?
fn hay_git() -> bool {
    comando("git").arg("--version").status().is_ok_and(|s| s.success())
}

/// Resultado de publicar la IP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publicacion {
    /// No cambió: no hizo falta subir nada.
    SinCambios,
    Publicada,
}

/// Publica la IP en la página (`servidor.txt` del repositorio, que sirve GitHub Pages): el lanzador la lee de ahí.
/// Solo si cambió.
pub fn publicar_ip(repo: &Path, ip: &str) -> Result<Publicacion> {
    if !repo.join(".git").exists() {
        bail!("{} no es un repositorio git", repo.display());
    }
    if !hay_git() {
        bail!("Falta git");
    }
    let archivo = repo.join("servidor.txt");
    let anterior = std::fs::read_to_string(&archivo).unwrap_or_default();
    if anterior.trim() == ip {
        return Ok(Publicacion::SinCambios);
    }
    std::fs::write(&archivo, format!("{ip}\r\n")).with_context(|| format!("No pude escribir {}", archivo.display()))?;
    let git = |args: &[&str]| comando("git").current_dir(repo).args(args).status().is_ok_and(|s| s.success());
    git(&["add", "servidor.txt"]);
    git(&["commit", "-m", "Servidor: IP actualizada", "servidor.txt"]);
    if !git(&["push"]) {
        bail!("No pude subir la IP nueva a GitHub (¿sin internet o sin sesión de gh?)");
    }
    Ok(Publicacion::Publicada)
}
