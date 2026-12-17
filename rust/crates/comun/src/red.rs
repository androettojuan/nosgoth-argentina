//! Direcciones IP de esta PC y clasificación de IPs (local, privada, Tailscale).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

/// IP de esta PC con la que saldría hacia `destino`. No manda ningún paquete: un socket UDP "conectado" solo le
/// pregunta a Windows qué interfaz usaría.
pub fn ip_de_salida(destino: SocketAddr) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(destino).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// IP de esta PC en la red de la casa (la de la interfaz que sale a internet).
pub fn ip_local() -> Option<Ipv4Addr> {
    ip_de_salida(SocketAddr::from(([8, 8, 8, 8], 53))).filter(|ip| !es_tailscale(*ip))
}

/// IP de Tailscale de esta PC, si Tailscale está instalado y conectado (100.100.100.100 es su DNS interno y solo
/// se llega por la interfaz de Tailscale).
pub fn ip_tailscale() -> Option<Ipv4Addr> {
    ip_de_salida(SocketAddr::from(([100, 100, 100, 100], 53))).filter(|ip| es_tailscale(*ip))
}

/// 100.64.0.0/10: direcciones de Tailscale (y del CGNAT de los proveedores).
pub fn es_tailscale(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

/// ¿La IP no se puede alcanzar desde internet? (red local, CGNAT del proveedor, Tailscale, enlace local)
pub fn es_privada(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || es_tailscale(ip)
}

/// Pasa `::ffff:a.b.c.d` a `a.b.c.d` (los sockets de doble pila muestran así a los clientes IPv4).
pub fn canonica(ip: IpAddr) -> IpAddr {
    ip.to_canonical()
}

/// ¿La conexión viene de esta misma PC?
pub fn es_esta_pc(ip: IpAddr) -> bool {
    canonica(ip).is_loopback()
}

/// ¿`ip` está en la misma red /24 que `local`, sin ser la puerta de enlace? Hay routers que presentan las conexiones
/// que entran de internet con su propia IP interna: a ese jugador le corresponde la IP pública, no la de la casa.
pub fn misma_red_de_la_casa(ip: IpAddr, local: Ipv4Addr, puerta: Option<Ipv4Addr>) -> bool {
    let IpAddr::V4(ip) = canonica(ip) else { return false };
    let (a, b) = (ip.octets(), local.octets());
    if a[..3] != b[..3] {
        return false;
    }
    let puerta = puerta.unwrap_or(Ipv4Addr::new(b[0], b[1], b[2], 1));
    ip != puerta
}

/// ¿El texto es una IPv4 válida?
pub fn es_ipv4(texto: &str) -> bool {
    texto.parse::<Ipv4Addr>().is_ok()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn clasifica_ips() {
        assert!(es_tailscale(Ipv4Addr::new(100, 101, 2, 3)));
        assert!(!es_tailscale(Ipv4Addr::new(100, 128, 0, 1)));
        assert!(es_privada(Ipv4Addr::new(192, 168, 1, 100)));
        assert!(es_privada(Ipv4Addr::new(10, 26, 253, 133)));
        assert!(es_privada(Ipv4Addr::new(172, 20, 0, 1)));
        assert!(!es_privada(Ipv4Addr::new(190, 123, 88, 208)));
    }

    #[test]
    fn red_de_la_casa() {
        let local = Ipv4Addr::new(192, 168, 1, 100);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(misma_red_de_la_casa(ip("192.168.1.50"), local, None));
        assert!(misma_red_de_la_casa(ip("::ffff:192.168.1.50"), local, None));
        // La puerta de enlace queda afuera (ahí aparecen los jugadores que entran de internet en algunos routers).
        assert!(!misma_red_de_la_casa(ip("192.168.1.1"), local, None));
        assert!(!misma_red_de_la_casa(ip("192.168.1.254"), local, Some(Ipv4Addr::new(192, 168, 1, 254))));
        // Otra red privada (por ejemplo, la del proveedor) no es la casa.
        assert!(!misma_red_de_la_casa(ip("10.26.253.133"), local, None));
    }

    #[test]
    fn esta_pc() {
        assert!(es_esta_pc("127.0.0.1".parse().unwrap()));
        assert!(es_esta_pc("::1".parse().unwrap()));
        assert!(es_esta_pc("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!es_esta_pc("192.168.1.100".parse().unwrap()));
    }
}
