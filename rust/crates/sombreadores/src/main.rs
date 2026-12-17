//! Compila `shaders.hlsl` de `gpui_renderer_d3d11` igual que su build.rs con `fxc.exe` (perfil 4_1, `/O3`), pero
//! usando `d3dcompiler_47.dll`, que ya viene con Windows. El resultado se le pasa a cargo con `GPUI_SHADERS_DIR`.
//!
//! Uso: `sombreadores <shaders.hlsl> <carpeta de salida>`

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Los mismos módulos y etapas que `gpui_renderer_d3d11/build.rs`.
const MODULOS: [&str; 8] =
    ["quad", "opaque_quad", "shadow", "path_tile", "underline", "monochrome_sprite", "subpixel_sprite", "polychrome_sprite"];
const ETAPAS: [(&str, &str); 2] = [("vertex", "vs"), ("fragment", "ps")];

#[cfg(windows)]
fn compilar(fuente: &[u8], nombre: &str, entrada: &str, perfil: &str) -> Result<Vec<u8>, String> {
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::core::PCSTR;

    let nombre = format!("{nombre}\0");
    let entrada0 = format!("{entrada}\0");
    let perfil0 = format!("{perfil}\0");
    let mut codigo: Option<ID3DBlob> = None;
    let mut errores: Option<ID3DBlob> = None;
    // SAFETY: todos los punteros apuntan a datos vivos durante la llamada; las cadenas terminan en \0.
    let r = unsafe {
        D3DCompile(
            fuente.as_ptr().cast(),
            fuente.len(),
            PCSTR(nombre.as_ptr()),
            None,
            None,
            PCSTR(entrada0.as_ptr()),
            PCSTR(perfil0.as_ptr()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut codigo,
            Some(&mut errores),
        )
    };
    // SAFETY: un ID3DBlob válido expone un buffer de GetBufferSize() bytes.
    let bytes = |b: &ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() };
    match (r, codigo) {
        (Ok(()), Some(c)) => Ok(bytes(&c)),
        (r, _) => {
            let detalle = errores.map(|e| String::from_utf8_lossy(&bytes(&e)).into_owned()).unwrap_or_default();
            Err(format!("{entrada}: {r:?} {detalle}"))
        }
    }
}

#[cfg(not(windows))]
fn compilar(_: &[u8], _: &str, _: &str, _: &str) -> Result<Vec<u8>, String> {
    Err("Solo en Windows".into())
}

fn correr(fuente: &Path, salida: &Path) -> Result<(), String> {
    let texto = std::fs::read(fuente).map_err(|e| format!("No pude leer {}: {e}", fuente.display()))?;
    std::fs::create_dir_all(salida).map_err(|e| e.to_string())?;
    for m in MODULOS {
        for (etapa, sufijo) in ETAPAS {
            let codigo = compilar(&texto, "shaders.hlsl", &format!("{m}_{etapa}"), &format!("{sufijo}_4_1"))?;
            let destino = salida.join(format!("{m}_{sufijo}.cso"));
            std::fs::write(&destino, codigo).map_err(|e| format!("No pude escribir {}: {e}", destino.display()))?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [fuente, salida] = args.as_slice() else {
        eprintln!("Uso: sombreadores <shaders.hlsl> <carpeta de salida>");
        return ExitCode::from(2);
    };
    match correr(fuente, salida) {
        Ok(()) => {
            println!("Sombreadores compilados en {}", salida.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
