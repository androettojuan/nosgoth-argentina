//! Parche en memoria del bytecode de UnrealScript del servidor dedicado.
//!
//! `ServiceOperationResultUserStatus_K.GetAccessInfo` arma el nombre de cada dato con el prefijo `c_access.c_`. El
//! juego decide el tipo de cada dato por el prefijo del nombre completo, así que `c_access.c_Game.b_access` quedaba
//! como texto y el acceso siempre daba falso: el servidor dedicado expulsaba a todos al autenticarlos. Se cambia el
//! prefijo por `b_access.c_` y el emulador manda `b_access.c_Game.b_access`.
//!
//! Cómo se encuentra la función (estructuras de Unreal Engine 3 de 32 bits):
//! 1. La tabla de nombres (`GNames`): un arreglo de punteros a entradas; el texto de cada entrada está en `+0x10`.
//!    La entrada 0 es `None` y la 1 `ByteProperty`, 0x15 bytes después.
//! 2. Los índices de los nombres de la clase y la función.
//! 3. El objeto función: su nombre (índice, 0) está en `+0x2c`, su `Outer` (la clase) en `+0x28`, su clase (`Function`)
//!    en `+0x34`, y el bytecode (puntero y largo) en `+0x54`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use comun::procesos::Memoria;

pub struct Parche {
    pub clase: &'static str,
    pub funcion: &'static str,
    pub offset: u64,
    pub original: &'static [u8],
    pub nuevo: &'static [u8],
}

pub const PARCHES: [Parche; 1] = [Parche {
    clase: "ServiceOperationResultUserStatus_K",
    funcion: "GetAccessInfo",
    offset: 0x0d,
    original: b"c_access.c_",
    nuevo: b"b_access.c_",
}];

/// Qué pasó con un parche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    Aplicado,
    YaEstaba,
    /// La función tenía otros bytes: no se tocó nada.
    Inesperado(Vec<u8>),
    NoEncontrado,
}

fn buscar(haystack: &[u8], aguja: &[u8], desde: usize) -> Option<usize> {
    if aguja.is_empty() || haystack.len() < aguja.len() || desde > haystack.len() - aguja.len() {
        return None;
    }
    haystack[desde..].windows(aguja.len()).position(|w| w == aguja).map(|p| p + desde)
}

struct Nombres<'a> {
    mem: &'a Memoria,
    tabla: u64,
    cache: HashMap<u32, String>,
}

impl Nombres<'_> {
    /// Busca la tabla de nombres. `None` si el juego todavía no la cargó.
    fn encontrar(mem: &Memoria) -> Option<Nombres<'_>> {
        let mut entrada0 = None;
        'regiones: for (base, d) in mem.regiones() {
            let mut i = buscar(&d, b"None\0", 0);
            while let Some(p) = i {
                if p >= 0x10 && d.get(p + 0x15..p + 0x15 + 13) == Some(b"ByteProperty\0".as_slice()) {
                    entrada0 = Some(base + p as u64 - 0x10);
                    break 'regiones;
                }
                i = buscar(&d, b"None\0", p + 1);
            }
        }
        let e0 = entrada0?;
        let mut patron = Vec::with_capacity(8);
        patron.extend_from_slice(&(e0 as u32).to_le_bytes());
        patron.extend_from_slice(&((e0 + 0x15) as u32).to_le_bytes());
        for (base, d) in mem.regiones() {
            if let Some(i) = buscar(&d, &patron, 0)
                && i % 4 == 0
            {
                return Some(Nombres { mem, tabla: base + i as u64, cache: HashMap::new() });
            }
        }
        None
    }

    fn texto_en(&self, puntero: u64, maximo: usize) -> Option<String> {
        let b = self.mem.leer(puntero + 0x10, maximo)?;
        let fin = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        let t = &b[..fin];
        (!t.is_empty() && t.iter().all(|c| (32..127).contains(c))).then(|| String::from_utf8_lossy(t).into_owned())
    }

    fn nombre(&mut self, i: u32) -> String {
        if let Some(n) = self.cache.get(&i) {
            return n.clone();
        }
        let n = if i > 400_000 {
            None
        } else {
            let p = u64::from(self.mem.u32(self.tabla + 4 * u64::from(i)));
            if p == 0 { None } else { self.texto_en(p, 128) }
        };
        let n = n.unwrap_or_else(|| format!("#{i}"));
        self.cache.insert(i, n.clone());
        n
    }

    /// Índices de los nombres buscados.
    fn indices(&self, buscados: &[&str]) -> HashMap<String, u32> {
        let mut indices = HashMap::new();
        let mut bloque = Vec::new();
        for pagina in (0..4 * 400_000u64).step_by(0x1000) {
            match self.mem.leer(self.tabla + pagina, 0x1000) {
                Some(b) => bloque.extend_from_slice(&b),
                None => break,
            }
        }
        for (k, c) in bloque.chunks_exact(4).enumerate() {
            let p = u64::from(u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            if p == 0 {
                continue;
            }
            let Some(b) = self.mem.leer(p + 0x10, 80) else { continue };
            let fin = b.iter().position(|&x| x == 0).unwrap_or(b.len());
            if let Ok(s) = std::str::from_utf8(&b[..fin])
                && buscados.contains(&s)
            {
                indices.insert(s.to_string(), k as u32);
            }
        }
        indices
    }
}

/// Busca la función y aplica el parche. `None` si todavía no la encuentra.
fn intentar(mem: &Memoria, nombres: &mut Nombres, indices: &HashMap<String, u32>, p: &Parche) -> Option<Estado> {
    let (fi, ci) = (*indices.get(p.funcion)?, *indices.get(p.clase)?);
    let mut patron = Vec::with_capacity(8);
    patron.extend_from_slice(&fi.to_le_bytes());
    patron.extend_from_slice(&0u32.to_le_bytes());
    for (base, d) in mem.regiones() {
        let mut i = buscar(&d, &patron, 0);
        while let Some(pos) = i {
            if pos >= 0x2c {
                let o = base + pos as u64 - 0x2c;
                let outer = u64::from(mem.u32(o + 0x28));
                let clase_obj = u64::from(mem.u32(o + 0x34));
                let es_funcion = outer != 0
                    && clase_obj != 0
                    && mem.u32(outer + 0x2c) == ci
                    && nombres.nombre(mem.u32(clase_obj + 0x2c)) == "Function";
                if es_funcion && let Some(b) = mem.leer(o + 0x54, 8).filter(|b| b.len() == 8) {
                    let codigo = u64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                    let actual = mem.leer(codigo + p.offset, p.nuevo.len()).unwrap_or_default();
                    return Some(if actual == p.nuevo {
                        Estado::YaEstaba
                    } else if actual == p.original {
                        match mem.escribir(codigo + p.offset, p.nuevo) {
                            Ok(n) if n == p.nuevo.len() => Estado::Aplicado,
                            _ => Estado::Inesperado(actual),
                        }
                    } else {
                        Estado::Inesperado(actual)
                    });
                }
            }
            i = buscar(&d, &patron, pos + 4);
        }
    }
    None
}

/// Aplica los parches al proceso `pid`, reintentando hasta `espera` (el juego carga los scripts después de arrancar).
/// `aviso` recibe un texto por cada parche resuelto.
pub fn aplicar(pid: u32, espera: Duration, mut aviso: impl FnMut(String)) -> Result<Vec<(&'static str, Estado)>> {
    let mem = Memoria::abrir(pid)?;
    let inicio = Instant::now();
    let mut pendientes: Vec<&Parche> = PARCHES.iter().collect();
    let mut resultados = Vec::new();
    let buscados: Vec<&str> = PARCHES.iter().flat_map(|p| [p.clase, p.funcion]).collect();
    while !pendientes.is_empty() && inicio.elapsed() < espera {
        if !comun::procesos::esta_vivo(pid) {
            break;
        }
        let Some(mut nombres) = Nombres::encontrar(&mem) else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let indices = nombres.indices(&buscados);
        pendientes.retain(|p| match intentar(&mem, &mut nombres, &indices, p) {
            Some(estado) => {
                let texto = match &estado {
                    Estado::Aplicado => "parcheada".to_string(),
                    Estado::YaEstaba => "ya estaba parcheada".to_string(),
                    Estado::Inesperado(b) => format!("bytes inesperados {}, no toco nada", comun::aleatorio::hex_de(b)),
                    Estado::NoEncontrado => "no la encontré".to_string(),
                };
                aviso(format!("{}.{}: {texto}", p.clase, p.funcion));
                resultados.push((p.funcion, estado));
                false
            }
            None => true,
        });
        if !pendientes.is_empty() {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    for p in pendientes {
        aviso(format!("{}.{}: no la encontré a tiempo", p.clase, p.funcion));
        resultados.push((p.funcion, Estado::NoEncontrado));
    }
    Ok(resultados)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn busca_patrones() {
        assert_eq!(buscar(b"abcabc", b"bc", 0), Some(1));
        assert_eq!(buscar(b"abcabc", b"bc", 2), Some(4));
        assert_eq!(buscar(b"abc", b"abcd", 0), None);
        assert_eq!(buscar(b"abc", b"c", 3), None);
    }

    #[test]
    fn el_parche_no_cambia_el_largo() {
        for p in &PARCHES {
            assert_eq!(p.original.len(), p.nuevo.len());
        }
    }
}
