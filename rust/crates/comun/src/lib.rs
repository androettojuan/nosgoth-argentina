//! Piezas compartidas por el servidor (`nosgoth-servidor`) y el lanzador (`NosgothArgentina`).
//!
//! - [`juego`]: dónde está instalado Nosgoth, Steam y las carpetas del juego.
//! - [`parche`]: el parche de bytes del cliente (`parche-cliente.txt`).
//! - [`procesos`]: procesos de Windows (buscar, cerrar) y lectura/escritura de memoria de otro proceso.
//! - [`red`]: direcciones IP de esta PC y clasificación de IPs.
//! - [`aleatorio`]: identificadores aleatorios sin dependencias externas.
//! - [`json`]: JSON con la misma sangría que usaba el servidor en Node (archivos fáciles de comparar).

pub mod aleatorio;
pub mod json;
pub mod juego;
pub mod parche;
pub mod procesos;
pub mod red;

/// Puerto del emulador (Phosphorous y Online Suite).
pub const PUERTO_EMULADOR: u16 = 3000;
/// Puerto al que el juego pide los avatares (ignora el puerto de la URL).
pub const PUERTO_AVATARES: u16 = 80;
/// Puerto de juego del servidor dedicado (UDP).
pub const PUERTO_JUEGO: u16 = 7777;
/// Puerto del "beacon" del servidor dedicado (TCP): por ahí entran los jugadores a la sala.
pub const PUERTO_BEACON: u16 = 10455;
/// Puerto de Steam del servidor dedicado (UDP).
pub const PUERTO_STEAM: u16 = 27015;

/// Dirección de la página donde se publica la IP vigente del servidor.
pub const URL_SERVIDOR_WEB: &str = "https://androettojuan.github.io/nosgoth-argentina/servidor.txt";
