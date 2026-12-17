//! Puente para jugar contra un servidor en otra PC. El juego parcheado siempre habla con `localhost:3000`
//! (Online Suite, Phosphorous) y `localhost:80` (avatares): esto escucha ahí y reenvía todo a la PC del servidor.
//!
//! Corre en un proceso aparte (`NosgothArgentina.exe --puente <servidor>`, sin ventana) que se cierra solo cuando
//! el juego termina: así se puede cerrar el lanzador mientras se juega.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

/// Puertos que se reenvían: (local, remoto).
pub fn pares() -> [(u16, u16); 2] {
    [(comun::PUERTO_EMULADOR, comun::PUERTO_EMULADOR), (comun::PUERTO_AVATARES, comun::PUERTO_AVATARES)]
}

/// Copia de `de` a `a` hasta que se corte; después avisa al otro lado que no hay más datos.
fn copiar(mut de: TcpStream, mut a: TcpStream) {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match de.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if a.write_all(&buffer[..n]).is_err() {
                    break;
                }
            }
        }
    }
    let _ = a.shutdown(Shutdown::Write);
}

fn atender(cliente: TcpStream, destino: SocketAddr) {
    let Ok(servidor) = TcpStream::connect_timeout(&destino, Duration::from_secs(10)) else { return };
    let _ = cliente.set_nodelay(true);
    let _ = servidor.set_nodelay(true);
    let (Ok(c2), Ok(s2)) = (cliente.try_clone(), servidor.try_clone()) else { return };
    thread::spawn(move || copiar(c2, s2));
    copiar(servidor, cliente);
}

/// Un puente en marcha. Al soltarlo deja de aceptar conexiones nuevas.
pub struct Puente {
    parar: Arc<AtomicBool>,
}

impl Drop for Puente {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
    }
}

fn resolver(servidor: &str, puerto: u16) -> Result<SocketAddr> {
    let host = servidor.trim_matches(['[', ']']);
    match (host, puerto).to_socket_addrs()?.next() {
        Some(d) => Ok(d),
        None => bail!("No encuentro la dirección {servidor}"),
    }
}

/// ¿Hay algo escuchando en `localhost:<puerto>`? (otro puente u otro servidor abierto)
pub fn puerto_ocupado(puerto: u16) -> bool {
    TcpListener::bind(("127.0.0.1", puerto)).is_err()
}

/// Abre el puente hacia `servidor`. Falla si no pudo escuchar en ningún puerto.
pub fn abrir(servidor: &str) -> Result<Puente> {
    let parar = Arc::new(AtomicBool::new(false));
    let mut escuchando: Vec<SocketAddr> = Vec::new();
    for (local, remoto) in pares() {
        let destino = resolver(servidor, remoto)?;
        for ip in ["127.0.0.1", "::1"] {
            let Ok(l) = TcpListener::bind((ip, local)) else { continue };
            if l.set_nonblocking(true).is_err() {
                continue;
            }
            if let Ok(a) = l.local_addr() {
                escuchando.push(a);
            }
            let parar = parar.clone();
            thread::spawn(move || {
                while !parar.load(Ordering::SeqCst) {
                    match l.accept() {
                        Ok((c, _)) => {
                            let _ = c.set_nonblocking(false);
                            thread::spawn(move || atender(c, destino));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(20)),
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                }
            });
        }
    }
    if !escuchando.iter().any(|a| a.port() == comun::PUERTO_EMULADOR) {
        bail!("No pude abrir el puente. ¿Hay otro programa usando el puerto {}?", comun::PUERTO_EMULADOR);
    }
    Ok(Puente { parar })
}

/// Modo `--puente`: abre el puente y lo mantiene mientras el juego esté abierto (le da 60 segundos para arrancar).
pub fn mientras_corra_el_juego(servidor: &str) -> Result<()> {
    let _puente = abrir(servidor)?;
    let inicio = Instant::now();
    loop {
        thread::sleep(Duration::from_secs(5));
        let abierto = comun::procesos::existe("Nosgoth.exe");
        if !abierto && inicio.elapsed() > Duration::from_secs(60) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn copia_en_los_dos_sentidos() {
        // Un "servidor" de eco en un puerto libre, y un puente manual hacia él.
        let eco = TcpListener::bind("127.0.0.1:0").unwrap();
        let destino = eco.local_addr().unwrap();
        thread::spawn(move || {
            let (mut s, _) = eco.accept().unwrap();
            let mut b = [0u8; 5];
            s.read_exact(&mut b).unwrap();
            s.write_all(&b).unwrap();
        });
        let entrada = TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = entrada.local_addr().unwrap();
        thread::spawn(move || {
            let (c, _) = entrada.accept().unwrap();
            atender(c, destino);
        });
        let mut c = TcpStream::connect(direccion).unwrap();
        c.write_all(b"hola!").unwrap();
        let mut r = [0u8; 5];
        c.read_exact(&mut r).unwrap();
        assert_eq!(&r, b"hola!");
    }
}
