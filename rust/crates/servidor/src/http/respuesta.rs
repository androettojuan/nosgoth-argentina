//! Respuestas HTTP con los formatos que espera el juego.

use std::time::Duration;

use bytes::Bytes;
use serde_json::{Value, json};

use crate::registro::recortar;

#[derive(Debug, Clone)]
pub struct Respuesta {
    pub estado: u16,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: Bytes,
    /// Esperar antes de mandarla (el login de Steam y la lista de modos de juego se demoran a propósito).
    pub demora: Duration,
    /// Qué se registra como cuerpo de la respuesta (los HTML e imágenes no se copian al registro).
    pub resumen: String,
}

impl Respuesta {
    fn con(estado: u16, tipo: &str, cuerpo: impl Into<Bytes>) -> Respuesta {
        let cuerpo = cuerpo.into();
        Respuesta {
            estado,
            cabeceras: vec![("Content-Type".into(), tipo.into())],
            resumen: String::from_utf8_lossy(&cuerpo).into_owned(),
            cuerpo,
            demora: Duration::ZERO,
        }
    }

    /// JSON. Los textos se mandan tal cual.
    pub fn json(estado: u16, valor: &Value) -> Respuesta {
        let texto = match valor {
            Value::String(s) => s.clone(),
            otro => otro.to_string(),
        };
        Respuesta::con(estado, "application/json; charset=utf-8", texto)
    }

    pub fn ok(valor: Value) -> Respuesta {
        Respuesta::json(200, &valor)
    }

    /// `{}`: la respuesta de casi todo lo que no necesita datos.
    pub fn vacia() -> Respuesta {
        Respuesta::ok(json!({}))
    }

    /// Error. El componente del juego revienta si el cuerpo de error no es JSON: siempre `{code, message}`.
    pub fn error(estado: u16, mensaje: &str) -> Respuesta {
        Respuesta::json(estado, &json!({ "code": estado, "message": mensaje }))
    }

    /// Respuesta OData v2 "verbose": `{"d": ...}`. Sin datos, el cuerpo va vacío (204).
    pub fn odata(estado: u16, d: Option<Value>) -> Respuesta {
        let cuerpo = d.map(|d| json!({ "d": d }).to_string()).unwrap_or_default();
        let mut r = Respuesta::con(estado, "application/json;charset=utf-8", cuerpo);
        r.cabeceras.push(("DataServiceVersion".into(), "1.0;".into()));
        r.cabeceras.push(("Cache-Control".into(), "no-cache".into()));
        r.resumen = recortar(&r.resumen, 300).to_string();
        r
    }

    pub fn html(texto: &'static str) -> Respuesta {
        let mut r = Respuesta::con(200, "text/html; charset=utf-8", texto);
        r.resumen = "(html)".into();
        r
    }

    pub fn png(bytes: Bytes) -> Respuesta {
        let mut r = Respuesta::con(200, "image/png", bytes);
        r.cabeceras.push(("Cache-Control".into(), "no-cache".into()));
        r.resumen = "(avatar)".into();
        r
    }

    pub fn con_cabecera(mut self, nombre: &str, valor: impl Into<String>) -> Respuesta {
        self.cabeceras.push((nombre.into(), valor.into()));
        self
    }

    pub fn demorada(mut self, demora: Duration) -> Respuesta {
        self.demora = demora;
        self
    }

    /// Resumen para el registro: estado y comienzo del cuerpo.
    pub fn para_registro(&self) -> Value {
        json!({ "status": self.estado, "body": self.resumen })
    }
}
