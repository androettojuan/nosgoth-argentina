//! Servidor HTTP (hyper) que atiende al juego: Phosphorous, Online Suite, avatares, perfil y WebSocket.

mod contexto;
mod escucha;
mod respuesta;

pub use contexto::Ctx;
pub use escucha::{Servidor, iniciar};
pub use respuesta::Respuesta;
