//! Accesos directos del escritorio: "Nosgoth privado" (abre el lanzador y el juego) y "Mi perfil Nosgoth".

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub const ACCESO_JUGAR: &str = "Nosgoth privado.lnk";
pub const ACCESO_PERFIL: &str = "Mi perfil Nosgoth.lnk";
/// El acceso viejo de `jugar.ps1` (una página web): se reemplaza por el del lanzador.
const PERFIL_VIEJO: &str = "Mi perfil Nosgoth.url";

pub struct Acceso<'a> {
    pub destino: &'a Path,
    pub argumentos: &'a str,
    pub carpeta: &'a Path,
    pub icono: &'a Path,
    pub descripcion: &'a str,
}

#[cfg(windows)]
pub fn crear(archivo: &Path, a: &Acceso) -> Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    // SAFETY: llamadas COM documentadas; las cadenas viven durante cada llamada. CoInitializeEx puede devolver que
    // COM ya estaba iniciado en este hilo (S_FALSE o RPC_E_CHANGED_MODE): en los dos casos se puede seguir.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).context("No pude crear el acceso directo")?;
        link.SetPath(&HSTRING::from(a.destino.as_os_str()))?;
        link.SetArguments(&HSTRING::from(a.argumentos))?;
        link.SetWorkingDirectory(&HSTRING::from(a.carpeta.as_os_str()))?;
        link.SetIconLocation(&HSTRING::from(a.icono.as_os_str()), 0)?;
        link.SetDescription(&HSTRING::from(a.descripcion))?;
        let archivo_lnk: IPersistFile = link.cast()?;
        archivo_lnk.Save(&HSTRING::from(archivo.as_os_str()), true).with_context(|| format!("No pude guardar {}", archivo.display()))?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn crear(_archivo: &Path, _a: &Acceso) -> Result<()> {
    anyhow::bail!("Solo en Windows")
}

pub fn escritorio() -> Option<PathBuf> {
    dirs::desktop_dir()
}

/// Crea (o actualiza, por si se movió el lanzador) los dos accesos. Devuelve los que creó por primera vez.
pub fn asegurar(juego_exe: &Path) -> Result<Vec<&'static str>> {
    let escritorio = escritorio().context("No encontré el escritorio")?;
    let exe = std::env::current_exe().context("No sé dónde está el lanzador")?;
    let carpeta = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut nuevos = Vec::new();
    let accesos = [
        (ACCESO_JUGAR, "--jugar", juego_exe, "Abrir Nosgoth en el servidor privado"),
        (ACCESO_PERFIL, "--perfil", exe.as_path(), "Cambiar tu nombre y tu foto en Nosgoth"),
    ];
    for (nombre, argumentos, icono, descripcion) in accesos {
        let archivo = escritorio.join(nombre);
        let existia = archivo.exists();
        crear(&archivo, &Acceso { destino: &exe, argumentos, carpeta: &carpeta, icono, descripcion })?;
        if !existia {
            nuevos.push(nombre);
        }
    }
    let _ = std::fs::remove_file(escritorio.join(PERFIL_VIEJO));
    Ok(nuevos)
}
