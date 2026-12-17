//! Identificadores aleatorios (sesiones, tokens de jugador) usando solo la biblioteca estándar.
//!
//! `RandomState` se inicializa con claves aleatorias del sistema operativo, así que el resultado de su hash
//! no se puede predecir desde afuera. Alcanza para sesiones y tokens de un servidor entre amigos.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static CONTADOR: AtomicU64 = AtomicU64::new(0);

/// 64 bits impredecibles.
pub fn u64_aleatorio() -> u64 {
    let mut h = RandomState::new().build_hasher();
    h.write_u64(CONTADOR.fetch_add(1, Ordering::Relaxed));
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    h.write_u128(nanos);
    h.finish()
}

/// Texto hexadecimal de `bytes` bytes aleatorios (el doble de caracteres).
pub fn hex(bytes: usize) -> String {
    let mut s = String::with_capacity(bytes * 2);
    while s.len() < bytes * 2 {
        s.push_str(&format!("{:016x}", u64_aleatorio()));
    }
    s.truncate(bytes * 2);
    s
}

/// Texto hexadecimal de unos bytes (`[0xab, 0x01]` → `"ab01"`).
pub fn hex_de(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn largo_y_distintos() {
        let a = hex(12);
        let b = hex(12);
        assert_eq!(a.len(), 24);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert_eq!(hex(16).len(), 32);
        assert_eq!(hex_de(&[0xab, 0x01]), "ab01");
    }
}
