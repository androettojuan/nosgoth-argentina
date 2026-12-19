//! Procesos de Windows: buscarlos por nombre, cerrarlos y leer o escribir su memoria.

/// Un proceso en ejecución.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proceso {
    pub pid: u32,
    /// Nombre del ejecutable, por ejemplo `Nosgoth.exe`.
    pub nombre: String,
}

/// Compara un nombre de ejecutable con `buscado`, que puede venir con o sin `.exe` (sin distinguir mayúsculas).
pub fn mismo_nombre(ejecutable: &str, buscado: &str) -> bool {
    let sin_exe = |s: &str| {
        let s = s.trim();
        if s.len() > 4 && s[s.len() - 4..].eq_ignore_ascii_case(".exe") { s[..s.len() - 4].to_string() } else { s.to_string() }
    };
    sin_exe(ejecutable).eq_ignore_ascii_case(&sin_exe(buscado))
}

/// PIDs de los procesos con ese nombre (`"steam"`, `"Nosgoth.exe"`...).
pub fn buscar(nombre: &str) -> Vec<u32> {
    listar().into_iter().filter(|p| mismo_nombre(&p.nombre, nombre)).map(|p| p.pid).collect()
}

/// ¿Hay algún proceso con ese nombre?
pub fn existe(nombre: &str) -> bool {
    !buscar(nombre).is_empty()
}

/// ¿Sigue vivo el proceso con ese PID?
pub fn esta_vivo(pid: u32) -> bool {
    listar().iter().any(|p| p.pid == pid)
}

/// Cierra (a la fuerza) todos los procesos con ese nombre. Devuelve cuántos cerró.
pub fn terminar_todos(nombre: &str) -> usize {
    buscar(nombre).into_iter().filter(|&pid| terminar(pid).is_ok()).count()
}

#[cfg(windows)]
pub use windows::{Memoria, listar, terminar};

#[cfg(windows)]
mod windows {
    use super::Proceso;
    use anyhow::{Result, bail};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQueryEx};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_OPERATION, PROCESS_VM_READ,
        PROCESS_VM_WRITE, TerminateProcess,
    };

    /// Un `HANDLE` que se cierra solo.
    struct Manija(HANDLE);

    impl Drop for Manija {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: la manija es nuestra y se cierra una sola vez.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    // SAFETY: una manija de proceso de Windows se puede usar desde cualquier hilo.
    unsafe impl Send for Manija {}
    unsafe impl Sync for Manija {}

    /// Todos los procesos en ejecución.
    pub fn listar() -> Vec<Proceso> {
        let mut lista = Vec::new();
        // SAFETY: llamadas documentadas de ToolHelp; la estructura se inicializa con su tamaño.
        unsafe {
            let foto = Manija(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
            if foto.0 == INVALID_HANDLE_VALUE {
                return lista;
            }
            let mut entrada: PROCESSENTRY32W = std::mem::zeroed();
            entrada.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut hay = Process32FirstW(foto.0, &mut entrada) != 0;
            while hay {
                let largo = entrada.szExeFile.iter().position(|&c| c == 0).unwrap_or(entrada.szExeFile.len());
                lista.push(Proceso {
                    pid: entrada.th32ProcessID,
                    nombre: String::from_utf16_lossy(&entrada.szExeFile[..largo]),
                });
                hay = Process32NextW(foto.0, &mut entrada) != 0;
            }
        }
        lista
    }

    /// Cierra un proceso a la fuerza.
    pub fn terminar(pid: u32) -> Result<()> {
        // SAFETY: se abre el proceso solo con permiso de cierre y la manija se libera al salir.
        unsafe {
            let p = Manija(OpenProcess(PROCESS_TERMINATE, 0, pid));
            if p.0.is_null() {
                bail!("No pude abrir el proceso {pid}");
            }
            if TerminateProcess(p.0, 1) == 0 {
                bail!("No pude cerrar el proceso {pid}");
            }
        }
        Ok(())
    }

    /// Acceso a la memoria de otro proceso (para el parche en memoria del servidor dedicado).
    pub struct Memoria {
        manija: Manija,
    }

    impl Memoria {
        /// Abre el proceso para leer y escribir su memoria.
        pub fn abrir(pid: u32) -> Result<Memoria> {
            let acceso = PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION;
            // SAFETY: llamada documentada; la manija se cierra con `Drop`.
            let h = unsafe { OpenProcess(acceso, 0, pid) };
            if h.is_null() {
                bail!("No pude abrir el proceso {pid} para leer su memoria");
            }
            Ok(Memoria { manija: Manija(h) })
        }

        /// Lee `n` bytes desde `direccion`. Devuelve lo que se pudo leer (puede ser menos) o `None`.
        pub fn leer(&self, direccion: u64, n: usize) -> Option<Vec<u8>> {
            if direccion == 0 || n == 0 {
                return None;
            }
            let mut buffer = vec![0u8; n];
            let mut leidos = 0usize;
            // SAFETY: el buffer tiene `n` bytes; ReadProcessMemory no escribe más que eso.
            let ok = unsafe {
                ReadProcessMemory(
                    self.manija.0,
                    direccion as usize as *const _,
                    buffer.as_mut_ptr().cast(),
                    n,
                    &mut leidos,
                )
            };
            if ok == 0 || leidos == 0 {
                return None;
            }
            buffer.truncate(leidos);
            Some(buffer)
        }

        /// Lee un entero de 32 bits (little endian). 0 si no se puede leer.
        pub fn u32(&self, direccion: u64) -> u32 {
            match self.leer(direccion, 4) {
                Some(b) if b.len() == 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                _ => 0,
            }
        }

        /// Escribe `datos` en `direccion`. Devuelve cuántos bytes escribió.
        pub fn escribir(&self, direccion: u64, datos: &[u8]) -> Result<usize> {
            let mut escritos = 0usize;
            // SAFETY: se pasa el puntero y el largo exactos del slice.
            let ok = unsafe {
                WriteProcessMemory(
                    self.manija.0,
                    direccion as usize as *const _,
                    datos.as_ptr().cast(),
                    datos.len(),
                    &mut escritos,
                )
            };
            if ok == 0 {
                bail!("No pude escribir en la memoria del proceso (dirección {direccion:#x})");
            }
            Ok(escritos)
        }

        /// Regiones de memoria legibles del proceso (por debajo de 4 GB: el juego es de 32 bits),
        /// con su dirección base. Se leen de a una para no ocupar memoria de más.
        pub fn regiones(&self) -> impl Iterator<Item = (u64, Vec<u8>)> + '_ {
            let mut direccion: u64 = 0;
            std::iter::from_fn(move || {
                while direccion < 0x1_0000_0000 {
                    // SAFETY: MEMORY_BASIC_INFORMATION es una estructura plana que VirtualQueryEx completa.
                    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
                    let r = unsafe {
                        VirtualQueryEx(
                            self.manija.0,
                            direccion as usize as *const _,
                            &mut info,
                            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                        )
                    };
                    if r == 0 {
                        direccion = u64::MAX;
                        return None;
                    }
                    let base = info.BaseAddress as usize as u64;
                    let tam = info.RegionSize as u64;
                    direccion = base.saturating_add(tam.max(0x1000));
                    let legible = info.State == MEM_COMMIT && info.Protect & PAGE_GUARD == 0 && info.Protect != PAGE_NOACCESS;
                    if legible && let Some(datos) = self.leer(base, tam as usize) {
                        return Some((base, datos));
                    }
                }
                None
            })
        }
    }
}

/// Esconde las ventanas visibles de un proceso. Devuelve cuántas escondió.
#[cfg(windows)]
pub fn esconder_ventanas(pid: u32) -> usize {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SW_HIDE, ShowWindow};

    struct Busqueda {
        pid: u32,
        escondidas: usize,
    }
    unsafe extern "system" fn revisar(ventana: HWND, datos: LPARAM) -> i32 {
        let b = unsafe { &mut *(datos as *mut Busqueda) };
        let mut duenio = 0u32;
        unsafe { GetWindowThreadProcessId(ventana, &mut duenio) };
        if duenio == b.pid && unsafe { IsWindowVisible(ventana) } != 0 {
            unsafe { ShowWindow(ventana, SW_HIDE) };
            b.escondidas += 1;
        }
        1
    }
    let mut b = Busqueda { pid, escondidas: 0 };
    unsafe { EnumWindows(Some(revisar), &mut b as *mut Busqueda as LPARAM) };
    b.escondidas
}

#[cfg(not(windows))]
pub fn esconder_ventanas(_pid: u32) -> usize {
    0
}

#[cfg(not(windows))]
pub fn listar() -> Vec<Proceso> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn terminar(_pid: u32) -> anyhow::Result<()> {
    anyhow::bail!("Solo disponible en Windows")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn compara_nombres_con_y_sin_exe() {
        assert!(mismo_nombre("Nosgoth.exe", "nosgoth"));
        assert!(mismo_nombre("steam.exe", "Steam.EXE"));
        assert!(!mismo_nombre("NosgothServidor.exe", "Nosgoth"));
        assert!(!mismo_nombre("steamwebhelper.exe", "steam"));
    }

    #[cfg(windows)]
    #[test]
    fn se_encuentra_a_si_mismo() {
        let yo = std::process::id();
        assert!(esta_vivo(yo));
        assert!(listar().iter().any(|p| p.pid == yo && !p.nombre.is_empty()));
    }
}
