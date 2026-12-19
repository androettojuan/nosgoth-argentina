//! Ícono en la bandeja del sistema (al lado del reloj) y una sola copia del lanzador abierta.
//!
//! Cerrar la ventana solo la esconde: el lanzador sigue en la bandeja (y el servidor, si se aloja, sigue andando).
//! Desde el ícono se vuelve a abrir o se sale del todo. Si se abre el lanzador otra vez (por ejemplo con el acceso
//! directo), no arranca una segunda copia: le avisa a la que ya está para que se muestre.

use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{
    ExtractIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    HICON, HWND_MESSAGE, IDI_APPLICATION, IsIconic, LoadIconW, MF_STRING, MSG, PostMessageW, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

/// Lo que se pidió desde la bandeja o desde otra copia del lanzador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accion {
    Abrir,
    Jugar,
    Perfil,
    Servidor,
    Salir,
}

impl Accion {
    fn codigo(self) -> usize {
        self as usize
    }

    fn desde(codigo: usize) -> Accion {
        [Accion::Abrir, Accion::Jugar, Accion::Perfil, Accion::Servidor, Accion::Salir].get(codigo).copied().unwrap_or(Accion::Abrir)
    }
}

const CLASE: PCWSTR = w!("NosgothArgentina.Bandeja");
const MUTEX: PCWSTR = w!("Local\\NosgothArgentina.UnaSola");
/// Mensaje del ícono (clics).
const WM_ICONO: u32 = WM_APP + 1;
/// Mensaje de otra copia del lanzador (el pedido va en `wparam`).
const WM_OTRA_COPIA: u32 = WM_APP + 2;
const MENU_ABRIR: usize = 1;
const MENU_SALIR: usize = 2;

static CANAL: OnceLock<Mutex<Sender<Accion>>> = OnceLock::new();
/// Ventana (oculta) que recibe los mensajes del ícono.
static VENTANA_ICONO: AtomicIsize = AtomicIsize::new(0);
/// Ventana principal del lanzador.
static VENTANA_PRINCIPAL: AtomicIsize = AtomicIsize::new(0);

fn avisar(a: Accion) {
    if let Some(c) = CANAL.get()
        && let Ok(c) = c.lock()
    {
        let _ = c.send(a);
    }
}

/// Si ya hay un lanzador abierto, le pasa el pedido y devuelve `true` (esta copia tiene que terminar).
pub fn avisar_a_la_otra_copia(pedido: Accion) -> bool {
    // El mutex queda tomado mientras viva esta copia.
    let ya_habia = unsafe { CreateMutexW(None, true, MUTEX).is_ok() && GetLastError() == ERROR_ALREADY_EXISTS };
    if !ya_habia {
        return false;
    }
    if let Ok(otra) = unsafe { FindWindowW(CLASE, PCWSTR::null()) } {
        let _ = unsafe { PostMessageW(Some(otra), WM_OTRA_COPIA, WPARAM(pedido.codigo()), LPARAM(0)) };
    }
    true
}

fn datos_icono(ventana: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: ventana, uID: 1, ..Default::default() }
}

/// Pone el ícono en la bandeja (con el ícono del juego si se encuentra) y devuelve por dónde llegan los pedidos.
pub fn iniciar(icono_de: Option<&Path>) -> Receiver<Accion> {
    let (tx, rx) = channel();
    let _ = CANAL.set(Mutex::new(tx));
    let icono_de = icono_de.map(|p| p.to_path_buf());
    std::thread::spawn(move || unsafe {
        let Ok(modulo) = GetModuleHandleW(None) else { return };
        let clase = WNDCLASSW { lpfnWndProc: Some(procesar), hInstance: modulo.into(), lpszClassName: CLASE, ..Default::default() };
        RegisterClassW(&clase);
        let Ok(ventana) =
            CreateWindowExW(WINDOW_EX_STYLE(0), CLASE, w!("Nosgoth Argentina"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(modulo.into()), None)
        else {
            return;
        };
        VENTANA_ICONO.store(ventana.0 as isize, Ordering::SeqCst);

        let mut icono = HICON::default();
        if let Some(p) = &icono_de {
            let ancho: Vec<u16> = p.as_os_str().encode_wide_con_cero();
            icono = ExtractIconW(Some(modulo.into()), PCWSTR(ancho.as_ptr()), 0);
        }
        if icono.is_invalid() || icono.0 as isize == 1 {
            icono = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        }
        let mut datos = datos_icono(ventana);
        datos.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        datos.uCallbackMessage = WM_ICONO;
        datos.hIcon = icono;
        let tip: Vec<u16> = "Nosgoth Argentina".encode_utf16().collect();
        datos.szTip[..tip.len()].copy_from_slice(&tip);
        let _ = Shell_NotifyIconW(NIM_ADD, &datos);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    rx
}

/// Saca el ícono de la bandeja (al salir).
pub fn quitar() {
    let v = VENTANA_ICONO.load(Ordering::SeqCst);
    if v != 0 {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &datos_icono(HWND(v as *mut _))) };
    }
}

unsafe extern "system" fn procesar(ventana: HWND, mensaje: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match mensaje {
        WM_ICONO => {
            match lparam.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => avisar(Accion::Abrir),
                WM_RBUTTONUP => unsafe { menu(ventana) },
                _ => {}
            }
            LRESULT(0)
        }
        WM_OTRA_COPIA => {
            avisar(Accion::desde(wparam.0));
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(ventana, mensaje, wparam, lparam) },
    }
}

unsafe fn menu(ventana: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, MENU_ABRIR, w!("Abrir"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SALIR, w!("Salir"));
        let mut punto = POINT::default();
        let _ = GetCursorPos(&mut punto);
        // Sin esto el menú no se cierra al hacer clic afuera.
        let _ = SetForegroundWindow(ventana);
        let elegido = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, punto.x, punto.y, None, ventana, None);
        let _ = DestroyMenu(menu);
        match elegido.0 as usize {
            MENU_ABRIR => avisar(Accion::Abrir),
            MENU_SALIR => avisar(Accion::Salir),
            _ => {}
        }
    }
}

/// Recuerda cuál es la ventana principal (para esconderla y mostrarla).
pub fn registrar_ventana(hwnd: isize) {
    VENTANA_PRINCIPAL.store(hwnd, Ordering::SeqCst);
}

pub fn esconder_ventana() {
    let v = VENTANA_PRINCIPAL.load(Ordering::SeqCst);
    if v != 0 {
        let _ = unsafe { ShowWindow(HWND(v as *mut _), SW_HIDE) };
    }
}

pub fn mostrar_ventana() {
    let v = VENTANA_PRINCIPAL.load(Ordering::SeqCst);
    if v != 0 {
        let h = HWND(v as *mut _);
        unsafe {
            let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(h);
        }
    }
}

/// `OsStr` a UTF-16 terminado en cero.
trait AnchoConCero {
    fn encode_wide_con_cero(&self) -> Vec<u16>;
}

impl AnchoConCero for std::ffi::OsStr {
    fn encode_wide_con_cero(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}
