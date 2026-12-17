//! Abre (o cierra) puertos en el router por UPnP hablándole directo, sin el servicio de Windows (que no ve el router
//! cuando la red está marcada como "pública").

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

const TIPOS: [&str; 3] = [
    "urn:schemas-upnp-org:service:WANIPConnection:1",
    "urn:schemas-upnp-org:service:WANPPPConnection:1",
    "urn:schemas-upnp-org:service:WANIPConnection:2",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocolo {
    Tcp,
    Udp,
}

impl Protocolo {
    pub fn nombre(self) -> &'static str {
        match self {
            Protocolo::Tcp => "TCP",
            Protocolo::Udp => "UDP",
        }
    }
}

/// Puertos de Nosgoth: emulador (80 y 3000), beacon (10455), juego (7777) y Steam (27015).
pub fn puertos_nosgoth(puerto_emulador: u16) -> Vec<(Protocolo, u16)> {
    let mut v = vec![
        (Protocolo::Tcp, comun::PUERTO_AVATARES),
        (Protocolo::Tcp, puerto_emulador),
        (Protocolo::Tcp, comun::PUERTO_BEACON),
        (Protocolo::Udp, comun::PUERTO_JUEGO),
        (Protocolo::Udp, comun::PUERTO_STEAM),
    ];
    v.dedup();
    v
}

/// Servicio de conexión a internet del router.
#[derive(Debug, Clone)]
pub struct Router {
    tipo: String,
    control: String,
    agente: ureq::Agent,
}

/// Resultado de abrir o cerrar un puerto.
#[derive(Debug, Clone)]
pub struct ResultadoPuerto {
    pub protocolo: Protocolo,
    pub puerto: u16,
    pub error: Option<String>,
}

fn agente() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// Busca routers con SSDP (M-SEARCH) desde `ip_local`. Devuelve las direcciones de sus descripciones.
fn descubrir(ip_local: Ipv4Addr) -> Result<Vec<String>> {
    let socket = UdpSocket::bind((ip_local, 0)).context("No pude abrir un socket UDP para buscar el router")?;
    socket.set_read_timeout(Some(Duration::from_millis(300)))?;
    let destino = SocketAddr::from(([239, 255, 255, 250], 1900));
    let buscados = std::iter::once("urn:schemas-upnp-org:device:InternetGatewayDevice:1").chain(TIPOS);
    for st in buscados {
        let m = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n");
        let _ = socket.send_to(m.as_bytes(), destino);
    }
    let mut urls = BTreeSet::new();
    let fin = Instant::now() + Duration::from_secs(3);
    let mut buffer = [0u8; 2048];
    while Instant::now() < fin {
        if let Ok((n, _)) = socket.recv_from(&mut buffer) {
            let texto = String::from_utf8_lossy(&buffer[..n]);
            for linea in texto.lines() {
                if let Some((k, v)) = linea.split_once(':')
                    && k.trim().eq_ignore_ascii_case("location")
                {
                    urls.insert(v.trim().to_string());
                }
            }
        }
    }
    Ok(urls.into_iter().collect())
}

/// Resuelve `relativa` contra `base` (las URL de control suelen venir como `/ctl/IPConn`).
fn unir_url(base: &str, relativa: &str) -> String {
    if relativa.starts_with("http://") || relativa.starts_with("https://") {
        return relativa.to_string();
    }
    let (esquema, resto) = base.split_once("://").unwrap_or(("http", base));
    let (host, ruta) = resto.split_once('/').map(|(h, r)| (h, format!("/{r}"))).unwrap_or((resto, "/".into()));
    if relativa.starts_with('/') {
        format!("{esquema}://{host}{relativa}")
    } else {
        let dir = ruta.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        format!("{esquema}://{host}{dir}/{relativa}")
    }
}

/// Texto de `<nombre>...</nombre>` en una respuesta XML.
fn campo(xml: &str, nombre: &str) -> Option<String> {
    let abre = format!("<{nombre}>");
    let i = xml.find(&abre)? + abre.len();
    let f = xml[i..].find(&format!("</{nombre}>"))? + i;
    Some(xml[i..f].trim().to_string())
}

impl Router {
    /// Busca el router de la red de `ip_local`. `None` si no hay ninguno con UPnP.
    pub fn buscar(ip_local: Ipv4Addr) -> Result<Option<Router>> {
        let agente = agente();
        for url in descubrir(ip_local)? {
            let Ok(mut r) = agente.get(&url).call() else { continue };
            let Ok(texto) = r.body_mut().read_to_string() else { continue };
            for tipo in TIPOS {
                let Some(i) = texto.find(&format!("<serviceType>{tipo}</serviceType>")) else { continue };
                if let Some(control) = campo(&texto[i..], "controlURL") {
                    return Ok(Some(Router { tipo: tipo.to_string(), control: unir_url(&url, &control), agente }));
                }
            }
        }
        Ok(None)
    }

    fn soap(&self, accion: &str, argumentos: &[(&str, String)]) -> Result<(u16, String)> {
        let args: String = argumentos.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
        let xml = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{accion} xmlns:u=\"{}\">{args}</u:{accion}>\
             </s:Body></s:Envelope>",
            self.tipo
        );
        let mut r = self
            .agente
            .post(&self.control)
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", format!("\"{}#{accion}\"", self.tipo))
            .send(xml)
            .with_context(|| format!("El router no contestó {accion}"))?;
        let estado = r.status().as_u16();
        let texto = r.body_mut().read_to_string().unwrap_or_default();
        Ok((estado, texto))
    }

    /// IP que el router recibe del proveedor.
    pub fn ip_externa(&self) -> Option<Ipv4Addr> {
        let (_, texto) = self.soap("GetExternalIPAddress", &[]).ok()?;
        campo(&texto, "NewExternalIPAddress")?.parse().ok()
    }

    fn una(&self, abrir: bool, protocolo: Protocolo, puerto: u16, ip_local: Ipv4Addr) -> ResultadoPuerto {
        let mut args = vec![
            ("NewRemoteHost", String::new()),
            ("NewExternalPort", puerto.to_string()),
            ("NewProtocol", protocolo.nombre().to_string()),
        ];
        let accion = if abrir {
            args.extend([
                ("NewInternalPort", puerto.to_string()),
                ("NewInternalClient", ip_local.to_string()),
                ("NewEnabled", "1".to_string()),
                ("NewPortMappingDescription", "Nosgoth".to_string()),
                ("NewLeaseDuration", "0".to_string()),
            ]);
            "AddPortMapping"
        } else {
            "DeletePortMapping"
        };
        let error = match self.soap(accion, &args) {
            Ok((200, _)) => None,
            Ok((estado, texto)) => Some(campo(&texto, "errorDescription").unwrap_or_else(|| format!("HTTP {estado}"))),
            Err(e) => Some(format!("{e:#}")),
        };
        ResultadoPuerto { protocolo, puerto, error }
    }

    /// Abre (o cierra) los puertos hacia `ip_local`.
    pub fn puertos(&self, abrir: bool, puertos: &[(Protocolo, u16)], ip_local: Ipv4Addr) -> Vec<ResultadoPuerto> {
        puertos.iter().map(|&(p, n)| self.una(abrir, p, n, ip_local)).collect()
    }

    /// Redirecciones de puertos que tiene el router: `(protocolo, puerto externo, cliente interno, puerto interno, descripción)`.
    pub fn listar(&self) -> Vec<String> {
        let mut lista = Vec::new();
        for i in 0..64 {
            let Ok((200, t)) = self.soap("GetGenericPortMappingEntry", &[("NewPortMappingIndex", i.to_string())]) else { break };
            let c = |n: &str| campo(&t, n).unwrap_or_default();
            lista.push(format!(
                "{} {} -> {}:{} {}",
                c("NewProtocol"),
                c("NewExternalPort"),
                c("NewInternalClient"),
                c("NewInternalPort"),
                c("NewPortMappingDescription")
            ));
        }
        lista
    }
}

/// Abre o cierra los puertos de Nosgoth. Devuelve el router (si hay) y el resultado de cada puerto.
pub fn configurar(abrir: bool, ip_local: Ipv4Addr, puerto_emulador: u16) -> Result<(Router, Vec<ResultadoPuerto>)> {
    let Some(router) = Router::buscar(ip_local)? else { bail!("No encontré un router con UPnP") };
    let resultados = router.puertos(abrir, &puertos_nosgoth(puerto_emulador), ip_local);
    Ok((router, resultados))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn une_urls() {
        assert_eq!(unir_url("http://192.168.1.1:5000/rootDesc.xml", "/ctl/IPConn"), "http://192.168.1.1:5000/ctl/IPConn");
        assert_eq!(unir_url("http://192.168.1.1:5000/a/desc.xml", "ctl"), "http://192.168.1.1:5000/a/ctl");
        assert_eq!(unir_url("http://192.168.1.1/desc.xml", "http://x/y"), "http://x/y");
    }

    #[test]
    fn lee_campos_xml() {
        let xml = "<a><NewExternalIPAddress> 190.1.2.3 </NewExternalIPAddress></a>";
        assert_eq!(campo(xml, "NewExternalIPAddress").as_deref(), Some("190.1.2.3"));
        assert_eq!(campo(xml, "otro"), None);
    }

    #[test]
    fn cinco_puertos() {
        assert_eq!(puertos_nosgoth(3000).len(), 5);
    }
}
