//! Instalación de Nosgoth: dónde está, sus carpetas y los archivos que necesita para arrancar sin el launcher.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// AppID de Nosgoth en Steam. Sin el launcher de Steam, el juego lo lee de `steam_appid.txt`.
pub const APP_ID: &str = "200110";

/// Una instalación de Nosgoth (la carpeta `...\steamapps\common\nosgoth`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Juego {
    carpeta: PathBuf,
}

impl Juego {
    /// Usa `carpeta` si tiene el juego adentro.
    pub fn en(carpeta: impl Into<PathBuf>) -> Option<Juego> {
        let carpeta = carpeta.into();
        Self::es_valida(&carpeta).then_some(Juego { carpeta })
    }

    /// Busca el juego en todas las bibliotecas de Steam de esta PC.
    pub fn buscar() -> Option<Juego> {
        let steam = carpeta_steam()?;
        let mut candidatas = vec![steam.join("steamapps").join("common").join("nosgoth")];
        candidatas.extend(
            bibliotecas_steam(&steam)
                .into_iter()
                .map(|b| b.join("steamapps").join("common").join("nosgoth")),
        );
        candidatas.into_iter().find_map(Juego::en)
    }

    /// ¿La carpeta tiene `Binaries\Win32\Nosgoth.exe`?
    pub fn es_valida(carpeta: &Path) -> bool {
        carpeta.join("Binaries").join("Win32").join("Nosgoth.exe").is_file()
    }

    pub fn carpeta(&self) -> &Path {
        &self.carpeta
    }

    /// `Binaries\Win32`: ejecutables y DLL del juego.
    pub fn bin(&self) -> PathBuf {
        self.carpeta.join("Binaries").join("Win32")
    }

    pub fn exe(&self) -> PathBuf {
        self.bin().join("Nosgoth.exe")
    }

    /// Servidor dedicado (lo genera `herramientas\parchear-exe.js` en la PC que aloja).
    pub fn exe_servidor(&self) -> PathBuf {
        self.bin().join("NosgothServidor.exe")
    }

    /// `BCMPGame\Cache`: caché de plantillas de ítems.
    pub fn cache(&self) -> PathBuf {
        self.carpeta.join("BCMPGame").join("Cache")
    }

    /// La tienda y el inventario usan `TemplateCache_prodnet.sav`; si falta, el juego no usa la de fábrica
    /// (y el servidor dedicado carga 0 plantillas y rechaza el equipamiento). Se copia la de fábrica.
    /// Devuelve `true` si tuvo que copiarla.
    pub fn asegurar_cache_plantillas(&self) -> Result<bool> {
        let destino = self.cache().join("TemplateCache_prodnet.sav");
        if destino.exists() {
            return Ok(false);
        }
        let origen = self.cache().join("DefaultTemplateCache_prodnet.sav");
        std::fs::copy(&origen, &destino)
            .with_context(|| format!("No pude copiar {} a {}", origen.display(), destino.display()))?;
        Ok(true)
    }

    /// Sin el launcher de Steam, el juego necesita `steam_appid.txt` al lado del ejecutable.
    /// Devuelve `true` si lo tuvo que crear.
    pub fn asegurar_appid(&self) -> Result<bool> {
        let archivo = self.bin().join("steam_appid.txt");
        if archivo.exists() {
            return Ok(false);
        }
        std::fs::write(&archivo, APP_ID).with_context(|| format!("No pude crear {}", archivo.display()))?;
        Ok(true)
    }
}

/// Carpeta de Steam, según el registro de Windows (`HKCU\Software\Valve\Steam\SteamPath`).
pub fn carpeta_steam() -> Option<PathBuf> {
    let valor = registro::leer_texto_hkcu(r"Software\Valve\Steam", "SteamPath")?;
    let ruta = PathBuf::from(valor.replace('/', "\\"));
    ruta.is_dir().then_some(ruta)
}

/// ¿Steam está abierto pero sin ninguna cuenta conectada? Mientras corre, Steam anota su proceso y la cuenta en
/// `HKCU\Software\Valve\Steam\ActiveProcess` (`pid` y `ActiveUser`; `ActiveUser` queda en 0 sin sesión). Sin
/// sesión el juego no puede pedirle el ticket y se queda en "Connecting to Online Suite".
///
/// Solo da `true` si el registro lo dice claramente: si no figura el proceso (registro de otra vista o de una
/// versión distinta de Steam), no se puede saber y se sigue de largo.
pub fn steam_sin_sesion() -> bool {
    let clave = r"Software\Valve\Steam\ActiveProcess";
    let pid = registro::leer_numero_hkcu(clave, "pid").unwrap_or(0);
    pid != 0 && crate::procesos::esta_vivo(pid) && registro::leer_numero_hkcu(clave, "ActiveUser") == Some(0)
}

/// Bibliotecas de Steam listadas en `steamapps\libraryfolders.vdf`.
pub fn bibliotecas_steam(steam: &Path) -> Vec<PathBuf> {
    let vdf = steam.join("steamapps").join("libraryfolders.vdf");
    std::fs::read_to_string(vdf).map(|t| rutas_de_vdf(&t)).unwrap_or_default()
}

/// Extrae los valores `"path"  "D:\\Juegos\\SteamLibrary"` de un `libraryfolders.vdf`.
pub fn rutas_de_vdf(texto: &str) -> Vec<PathBuf> {
    texto
        .lines()
        .filter_map(|linea| {
            let partes: Vec<&str> = linea.split('"').collect();
            // Una línea `"path"  "valor"` queda partida en ["\t", "path", "\t\t", "valor", ""].
            (partes.len() >= 4 && partes[1].eq_ignore_ascii_case("path")).then(|| partes[3].replace("\\\\", "\\"))
        })
        .map(PathBuf::from)
        .collect()
}

/// `Documentos\My Games\Nosgoth\BCMPGame\Logs`: ahí escriben el juego y el servidor dedicado.
pub fn carpeta_logs() -> Option<PathBuf> {
    Some(dirs::document_dir()?.join("My Games").join("Nosgoth").join("BCMPGame").join("Logs"))
}

/// Carpeta de datos del lanzador: `%APPDATA%\nosgoth-revival` (la misma que usaba `jugar.ps1`).
pub fn carpeta_datos_jugador() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("nosgoth-revival"))
}

#[cfg(windows)]
mod registro {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};

    fn ancho(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Lee un valor de texto de `HKEY_CURRENT_USER`.
    pub fn leer_texto_hkcu(clave: &str, valor: &str) -> Option<String> {
        let clave = ancho(clave);
        let valor = ancho(valor);
        let mut buffer = vec![0u16; 1024];
        let mut bytes = (buffer.len() * 2) as u32;
        // SAFETY: los punteros apuntan a buffers vivos durante la llamada y `bytes` dice el tamaño real del buffer.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                clave.as_ptr(),
                valor.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        let largo = (bytes as usize / 2).min(buffer.len());
        let texto = String::from_utf16_lossy(&buffer[..largo]);
        let texto = texto.trim_end_matches('\0').to_string();
        (!texto.is_empty()).then_some(texto)
    }

    /// Lee un valor numérico (DWORD) de `HKEY_CURRENT_USER`.
    pub fn leer_numero_hkcu(clave: &str, valor: &str) -> Option<u32> {
        let clave = ancho(clave);
        let valor = ancho(valor);
        let mut numero = 0u32;
        let mut bytes = 4u32;
        // SAFETY: `numero` vive durante la llamada y `bytes` dice su tamaño.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                clave.as_ptr(),
                valor.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut numero as *mut u32).cast(),
                &mut bytes,
            )
        };
        (r == ERROR_SUCCESS).then_some(numero)
    }
}

#[cfg(not(windows))]
mod registro {
    pub fn leer_texto_hkcu(_clave: &str, _valor: &str) -> Option<String> {
        None
    }

    pub fn leer_numero_hkcu(_clave: &str, _valor: &str) -> Option<u32> {
        None
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_bibliotecas_del_vdf() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Juegos\\\\SteamLibrary\"\n\t\t\"label\"\t\t\"\"\n\t}\n}\n";
        let rutas = rutas_de_vdf(vdf);
        assert_eq!(
            rutas,
            vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\Juegos\SteamLibrary")]
        );
    }

    #[test]
    fn carpeta_sin_juego_no_es_valida() {
        assert!(Juego::en(std::env::temp_dir()).is_none());
    }
}
