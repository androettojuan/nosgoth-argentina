//! Conversación con el servidor: si está vivo, la IP publicada en la página y el perfil del jugador.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use ureq::tls::{TlsConfig, TlsProvider};

pub const PUERTO: u16 = comun::PUERTO_EMULADOR;

fn agente(espera: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).build())
        .timeout_global(Some(espera))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// `http://<servidor>:3000` (con corchetes si es IPv6).
pub fn base(servidor: &str) -> String {
    let host = if servidor.contains(':') && !servidor.starts_with('[') { format!("[{servidor}]") } else { servidor.to_string() };
    format!("http://{host}:{PUERTO}")
}

/// ¿Es esta misma PC?
pub fn es_esta_pc(servidor: &str) -> bool {
    let s = servidor.trim_matches(['[', ']']);
    s.eq_ignore_ascii_case("localhost") || s.parse::<std::net::IpAddr>().is_ok_and(comun::red::es_esta_pc)
}

/// Qué contestó un servidor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sonda {
    /// No contesta.
    Nada,
    /// Contesta (desde afuera solo se ve que está vivo).
    Vivo,
    /// Contesta con el estado completo: es el emulador de esta misma PC (no un puente a otra).
    Propio,
}

/// Pregunta `/__admin/estado`.
pub fn sondear(servidor: &str, espera: Duration) -> Sonda {
    let Ok(mut r) = agente(espera).get(format!("{}/__admin/estado", base(servidor))).call() else { return Sonda::Nada };
    if r.status().as_u16() != 200 {
        return Sonda::Nada;
    }
    let texto = r.body_mut().read_to_string().unwrap_or_default();
    match serde_json::from_str::<serde_json::Value>(&texto) {
        Ok(v) if v.get("usuarios").is_some() => Sonda::Propio,
        Ok(_) => Sonda::Vivo,
        Err(_) => Sonda::Nada,
    }
}

/// Cuántos jugadores hay conectados ahora. Desde afuera el servidor da solo el número; desde la PC del
/// servidor da el detalle de cada uno y se cuentan los que tienen el juego conectado.
pub fn conectados(servidor: &str) -> Option<usize> {
    let mut r = agente(Duration::from_secs(3)).get(format!("{}/__admin/estado", base(servidor))).call().ok()?;
    let v: serde_json::Value = serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok()?;
    if let Some(n) = v.get("conectados").and_then(|n| n.as_u64()) {
        return Some(n as usize);
    }
    let usuarios = v.get("usuarios")?.as_array()?;
    Some(usuarios.iter().filter(|u| u.get("conexionesWs").and_then(|c| c.as_u64()).unwrap_or(0) > 0).count())
}

/// IP vigente publicada en la página del servidor (así, si cambia, nadie tiene que bajar nada de nuevo).
pub fn servidor_de_la_pagina() -> Option<String> {
    let mut r = agente(Duration::from_secs(6)).get(comun::URL_SERVIDOR_WEB).call().ok()?;
    if r.status().as_u16() != 200 {
        return None;
    }
    let t = r.body_mut().read_to_string().ok()?;
    let t = t.lines().map(str::trim).find(|l| !l.is_empty())?.to_string();
    t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_')).then_some(t)
}

/// Nombre y foto del jugador.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Perfil {
    pub nickname: String,
    /// Ruta del avatar en el servidor (`/avatar/1001-3.png`).
    pub avatar: String,
}

#[derive(Deserialize)]
struct ErrorServidor {
    message: String,
}

fn leer_perfil(mut r: ureq::http::Response<ureq::Body>) -> Result<Perfil> {
    let estado = r.status().as_u16();
    let texto = r.body_mut().read_to_string().unwrap_or_default();
    if estado != 200 {
        let mensaje = serde_json::from_str::<ErrorServidor>(&texto).map(|e| e.message).unwrap_or_else(|_| format!("El servidor contestó {estado}"));
        bail!(mensaje);
    }
    serde_json::from_str(&texto).context("El servidor contestó algo que no entiendo")
}

pub fn perfil(servidor: &str, token: &str) -> Result<Perfil> {
    let r = agente(Duration::from_secs(8))
        .get(format!("{}/perfil/datos", base(servidor)))
        .header("x-token", token)
        .call()
        .context("El servidor no responde")?;
    leer_perfil(r)
}

/// Cambia el nombre y/o la foto (PNG en `data:` base64).
pub fn guardar_perfil(servidor: &str, token: &str, nombre: Option<&str>, foto_png: Option<&str>) -> Result<Perfil> {
    let mut cuerpo = serde_json::Map::new();
    if let Some(n) = nombre {
        cuerpo.insert("nickname".into(), n.into());
    }
    if let Some(f) = foto_png {
        cuerpo.insert("imagen".into(), f.into());
    }
    let r = agente(Duration::from_secs(15))
        .post(format!("{}/perfil/datos", base(servidor)))
        .header("x-token", token)
        .header("Content-Type", "application/json")
        .send(serde_json::Value::Object(cuerpo).to_string())
        .context("El servidor no responde")?;
    leer_perfil(r)
}

/// Bytes de la foto actual del jugador.
pub fn bajar_avatar(servidor: &str, ruta: &str) -> Option<Vec<u8>> {
    let mut r = agente(Duration::from_secs(8)).get(format!("{}{ruta}", base(servidor))).call().ok()?;
    (r.status().as_u16() == 200).then(|| r.body_mut().read_to_vec().ok()).flatten()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn direcciones() {
        assert_eq!(base("190.1.2.3"), "http://190.1.2.3:3000");
        assert_eq!(base("::1"), "http://[::1]:3000");
        assert!(es_esta_pc("127.0.0.1"));
        assert!(es_esta_pc("localhost"));
        assert!(es_esta_pc("::1"));
        assert!(!es_esta_pc("192.168.1.100"));
    }
}
