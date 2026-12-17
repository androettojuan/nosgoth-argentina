//! Datos de un pedido HTTP ya interpretados, al estilo de la versión en Node: la query se decodifica a mano
//! (el juego no la codifica bien), el cuerpo se toma como JSON o como formulario y las cookies se leen sin fallar.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};

use bytes::Bytes;
use hyper::HeaderMap;
use serde_json::{Map, Value};

pub struct Ctx {
    pub metodo: String,
    /// Ruta sin la barra final (`/` si queda vacía).
    pub ruta: String,
    /// Ruta y query tal como llegaron.
    pub url: String,
    pub query: HashMap<String, String>,
    /// Cuerpo como JSON o formulario; `Null` si vino vacío.
    pub cuerpo: Value,
    pub crudo: Bytes,
    pub cabeceras: HeaderMap,
    pub cookies: HashMap<String, String>,
    pub remoto: SocketAddr,
}

/// Decodifica `%XX` como `decodeURIComponent`: falla si una secuencia es inválida o no queda UTF-8.
pub fn decodificar_porcentaje(texto: &str) -> Option<String> {
    let b = texto.as_bytes();
    let mut salida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = texto.get(i + 1..i + 3)?;
            salida.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            salida.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(salida).ok()
}

/// Query `a=1&b=x+y`. Una clave repetida se queda con el último valor.
pub fn leer_query(url: &str) -> HashMap<String, String> {
    let mut query = HashMap::new();
    let Some((_, q)) = url.split_once('?') else { return query };
    for par in q.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = par.split_once('=').unwrap_or((par, ""));
        match (decodificar_porcentaje(k), decodificar_porcentaje(&v.replace('+', " "))) {
            (Some(k), Some(v)) => query.insert(k, v),
            _ => query.insert(k.to_string(), v.to_string()),
        };
    }
    query
}

/// Formulario `a=1&b=2` (como `URLSearchParams`).
fn leer_formulario(texto: &str) -> Value {
    let mut m = Map::new();
    for par in texto.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = par.split_once('=').unwrap_or((par, ""));
        let dec = |s: &str| {
            let s = s.replace('+', " ");
            decodificar_porcentaje(&s).unwrap_or(s)
        };
        m.insert(dec(k), Value::String(dec(v)));
    }
    Value::Object(m)
}

pub fn leer_cuerpo(crudo: &[u8]) -> Value {
    if crudo.is_empty() {
        return Value::Null;
    }
    let texto = String::from_utf8_lossy(crudo);
    serde_json::from_str(&texto).unwrap_or_else(|_| leer_formulario(&texto))
}

/// Cookies `a=1; b=2`. Un valor mal codificado queda tal cual (no rompe el pedido).
pub fn leer_cookies(cabeceras: &HeaderMap) -> HashMap<String, String> {
    let mut cookies = HashMap::new();
    for valor in cabeceras.get_all(hyper::header::COOKIE) {
        let texto = String::from_utf8_lossy(valor.as_bytes());
        for parte in texto.split(';') {
            if let Some((k, v)) = parte.split_once('=') {
                let k = k.trim();
                if !k.is_empty() {
                    let v = v.trim();
                    cookies.insert(k.to_string(), decodificar_porcentaje(v).unwrap_or_else(|| v.to_string()));
                }
            }
        }
    }
    cookies
}

/// Ruta sin barras al final.
pub fn normalizar_ruta(ruta: &str) -> String {
    let r = ruta.trim_end_matches('/');
    if r.is_empty() { "/".to_string() } else { r.to_string() }
}

impl Ctx {
    pub fn nuevo(metodo: &str, url: &str, cabeceras: HeaderMap, crudo: Bytes, remoto: SocketAddr) -> Ctx {
        let ruta = url.split('?').next().unwrap_or("/");
        Ctx {
            metodo: metodo.to_string(),
            ruta: normalizar_ruta(ruta),
            url: url.to_string(),
            query: leer_query(url),
            cuerpo: leer_cuerpo(&crudo),
            cookies: leer_cookies(&cabeceras),
            crudo,
            cabeceras,
            remoto,
        }
    }

    /// `"GET /user"`: la clave de la ruta.
    pub fn clave(&self) -> String {
        format!("{} {}", self.metodo, self.ruta)
    }

    pub fn cabecera(&self, nombre: &str) -> Option<&str> {
        self.cabeceras.get(nombre).and_then(|v| v.to_str().ok())
    }

    pub fn q(&self, nombre: &str) -> Option<&str> {
        self.query.get(nombre).map(String::as_str)
    }

    /// Parámetro OData: vienen como `s_uid='valor'` (comillas simples, `''` para una comilla).
    pub fn arg(&self, nombre: &str) -> Option<String> {
        let v = self.query.get(nombre)?;
        let sin = v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).filter(|_| v.len() >= 2).unwrap_or(v);
        Some(sin.replace("''", "'"))
    }

    /// Parámetro OData con un valor por defecto si falta o está vacío.
    pub fn arg_o(&self, nombre: &str, por_defecto: &str) -> String {
        self.arg(nombre).filter(|s| !s.is_empty()).unwrap_or_else(|| por_defecto.to_string())
    }

    pub fn ip(&self) -> IpAddr {
        comun::red::canonica(self.remoto.ip())
    }

    /// Query para el registro: `?a=1` o vacío.
    pub fn query_cruda(&self) -> String {
        self.url.split_once('?').map(|(_, q)| format!("?{q}")).unwrap_or_default()
    }

    /// Cabeceras como objeto JSON (para el registro).
    pub fn cabeceras_json(&self) -> Value {
        cabeceras_json(&self.cabeceras)
    }

    /// Campo de texto del cuerpo.
    pub fn cuerpo_texto(&self, campo: &str) -> Option<String> {
        match self.cuerpo.get(campo)? {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            otro => Some(otro.to_string()),
        }
    }
}

pub fn cabeceras_json(cabeceras: &HeaderMap) -> Value {
    let mut m = Map::new();
    for (k, v) in cabeceras {
        m.insert(k.as_str().to_string(), Value::String(String::from_utf8_lossy(v.as_bytes()).into_owned()));
    }
    Value::Object(m)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn query_como_node() {
        let q = leer_query("/os/game/GetItems?s_uid='1001'&s_fields='%7B%7D'&x=a+b&roto=%E0%A4%A&vacio");
        assert_eq!(q["s_uid"], "'1001'");
        assert_eq!(q["s_fields"], "'{}'");
        assert_eq!(q["x"], "a b");
        assert_eq!(q["roto"], "%E0%A4%A");
        assert_eq!(q["vacio"], "");
    }

    #[test]
    fn argumentos_odata() {
        let ctx = Ctx::nuevo(
            "GET",
            "/os/game/X?s_uid='1001'&s_name='O''Neil'&n=5&c='",
            HeaderMap::new(),
            Bytes::new(),
            "127.0.0.1:1".parse().unwrap(),
        );
        assert_eq!(ctx.arg("s_uid").as_deref(), Some("1001"));
        assert_eq!(ctx.arg("s_name").as_deref(), Some("O'Neil"));
        assert_eq!(ctx.arg("n").as_deref(), Some("5"));
        assert_eq!(ctx.arg("c").as_deref(), Some("'"));
        assert_eq!(ctx.arg("falta"), None);
        assert_eq!(ctx.arg_o("falta", "0"), "0");
    }

    #[test]
    fn cuerpo_json_o_formulario() {
        assert_eq!(leer_cuerpo(br#"{"a":1}"#), serde_json::json!({ "a": 1 }));
        assert_eq!(leer_cuerpo(b"data=%7B%22Type%22%3A1%7D&x=a+b"), serde_json::json!({ "data": "{\"Type\":1}", "x": "a b" }));
        assert_eq!(leer_cuerpo(b""), Value::Null);
    }

    #[test]
    fn cookies_sin_fallar() {
        let mut h = HeaderMap::new();
        h.insert(hyper::header::COOKIE, "sid=abc; EIMS=t%20k; roto=%zz; =x; solo".parse().unwrap());
        let c = leer_cookies(&h);
        assert_eq!(c["sid"], "abc");
        assert_eq!(c["EIMS"], "t k");
        assert_eq!(c["roto"], "%zz");
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn rutas() {
        assert_eq!(normalizar_ruta("/party/"), "/party");
        assert_eq!(normalizar_ruta("/"), "/");
        assert_eq!(normalizar_ruta("///"), "/");
    }
}
