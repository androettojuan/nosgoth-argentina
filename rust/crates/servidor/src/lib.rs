//! Emulador de los servicios en línea de Nosgoth, que se apagaron en 2016.
//!
//! El juego habla con tres servicios, todos atendidos por el mismo servidor HTTP (puerto 3000, y 80 para avatares):
//!
//! - **Phosphorous** ([`rutas`]): cuentas, amigos, grupo (party), presencia y matchmaking. Las respuestas de
//!   matchmaking y los avisos viajan por un WebSocket ([`ws`]).
//! - **Online Suite** ([`onlinesuite`]): perfil, personajes, inventario, billetera y tienda (OData v2 "verbose").
//! - **Matchmaking** ([`matchmaking`]): reparte a los jugadores en el servidor dedicado registrado.
//!
//! [`anfitrion`] tiene lo que hace la PC que aloja antes de levantar el emulador: abrir puertos, publicar la IP,
//! armar el paquete para los amigos y arrancar el servidor dedicado del juego.

pub mod almacen;
pub mod anfitrion;
pub mod avatar;
pub mod config;
pub mod estado;
pub mod http;
pub mod matchmaking;
pub mod onlinesuite;
pub mod registro;
pub mod rutas;
pub mod tienda;
pub mod usuarios;
pub mod ws;

pub use config::Config;
pub use estado::Estado;
pub use http::{Servidor, iniciar};
