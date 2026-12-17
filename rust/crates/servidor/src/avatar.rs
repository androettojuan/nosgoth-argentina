//! Avatares de los jugadores. El juego (Gaia) descarga el avatar de cada cuenta: con una URL vacía falla, así que
//! los que no subieron foto reciben un cuadrado de 64x64 del color del servidor.

use std::sync::OnceLock;

/// Tamaño máximo de una foto subida.
pub const MAXIMO_BYTES: usize = 400_000;

/// PNG por defecto (generado una sola vez).
pub fn por_defecto() -> &'static [u8] {
    static PNG: OnceLock<Vec<u8>> = OnceLock::new();
    PNG.get_or_init(|| {
        let imagen = image::RgbImage::from_pixel(64, 64, image::Rgb([120, 20, 20]));
        let mut salida = std::io::Cursor::new(Vec::new());
        match imagen.write_to(&mut salida, image::ImageFormat::Png) {
            Ok(()) => salida.into_inner(),
            Err(_) => Vec::new(),
        }
    })
}

/// ¿Son bytes de un PNG aceptable para guardar?
pub fn es_png_valido(bytes: &[u8]) -> bool {
    bytes.len() <= MAXIMO_BYTES && bytes.starts_with(&[0x89, b'P', b'N', b'G'])
}

/// Número de jugador de una ruta `/avatar/1001-3.png` (como `parseInt`: los dígitos del principio).
pub fn sem_id_de_ruta(resto: &str) -> Option<u64> {
    let digitos: String = resto.chars().take_while(char::is_ascii_digit).collect();
    digitos.parse().ok()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn png_por_defecto_valido() {
        let png = por_defecto();
        assert!(es_png_valido(png));
        let img = image::load_from_memory(png).unwrap();
        assert_eq!((img.width(), img.height()), (64, 64));
    }

    #[test]
    fn rutas() {
        assert_eq!(sem_id_de_ruta("1001-3.png"), Some(1001));
        assert_eq!(sem_id_de_ruta("x.png"), None);
        assert!(!es_png_valido(b"GIF89a"));
    }
}
