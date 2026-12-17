//! Foto de perfil: cualquier imagen se recorta al centro en un cuadrado, se achica a 184x184 y se manda como PNG.

use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine;
use image::imageops::FilterType;

/// Lado de la foto (el juego la muestra chica; así pesa poco).
pub const LADO: u32 = 184;
/// El servidor no acepta fotos más grandes que esto.
const MAXIMO: usize = 400_000;

/// PNG cuadrado listo para subir.
pub fn preparar_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes).context("No reconozco esa imagen (probá con PNG o JPG)")?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        bail!("La imagen está vacía");
    }
    let lado = w.min(h);
    let cuadrada = img.crop_imm((w - lado) / 2, (h - lado) / 2, lado, lado);
    let chica = cuadrada.resize_exact(LADO, LADO, FilterType::Lanczos3).to_rgba8();
    let mut png = std::io::Cursor::new(Vec::new());
    chica.write_to(&mut png, image::ImageFormat::Png).context("No pude convertir la foto")?;
    let png = png.into_inner();
    if png.len() > MAXIMO {
        bail!("La foto quedó demasiado pesada");
    }
    Ok(png)
}

pub fn preparar(archivo: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(archivo).with_context(|| format!("No pude leer {}", archivo.display()))?;
    preparar_bytes(&bytes)
}

/// `data:image/png;base64,...` como lo espera el servidor.
pub fn como_data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn recorta_y_achica() {
        let img = image::RgbImage::from_pixel(300, 200, image::Rgb([10, 200, 30]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let png = preparar_bytes(&bytes.into_inner()).unwrap();
        let r = image::load_from_memory(&png).unwrap();
        assert_eq!((r.width(), r.height()), (LADO, LADO));
        assert!(como_data_url(&png).starts_with("data:image/png;base64,iVBOR"));
    }

    #[test]
    fn rechaza_lo_que_no_es_imagen() {
        assert!(preparar_bytes(b"hola").is_err());
    }
}
