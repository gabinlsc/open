//! Fenêtres enfants Win32 qui montrent l'image, une par moniteur.
//!
//! Elles reçoivent directement souris et molette, mais ne prennent jamais le clavier : les raccourcis restent à
//! l'interface web. Le rendu se fait dans un fil séparé (`render.rs`).

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use raw_window_handle::{HasWindowHandle, RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
use tauri::Manager;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
    HWND_TOP, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    LoadCursorW, MA_NOACTIVATE, RegisterClassExW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetCursor, SetWindowLongPtrW, SetWindowPos, WM_CAPTURECHANGED, WM_DROPFILES, WM_ERASEBKGND,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_CHILD,
    WS_CLIPSIBLINGS, WS_EX_ACCEPTFILES,
};

use crate::dto::{CanvasRect, Which};
use crate::gestures::{Gestures, Pointer};
use crate::shell::render::{RenderMsg, RenderThread};
use crate::shell::{AppHandle, Shared};

const CLASS_NAME: &str = "OpenVidsMoniteur";

pub struct Canvas {
    hwnds: [isize; 2],
    app: AppHandle,
    pub tx: Sender<RenderMsg>,
    render: Mutex<Option<RenderThread>>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Canvas {
    /// À appeler depuis le fil principal (`setup` de Tauri) : une fenêtre Win32 ne reçoit ses messages que sur le fil
    /// qui l'a créée.
    pub fn attach(app: &AppHandle, shared: &Shared) -> Result<Canvas, String> {
        let main = app.get_webview_window("main").ok_or("fenêtre principale introuvable")?;
        let parent = match main.window_handle().map_err(|e| e.to_string())?.as_raw() {
            RawWindowHandle::Win32(h) => h.hwnd.get() as HWND,
            _ => return Err("poignée de fenêtre inattendue".into()),
        };
        let hwnds = [create(parent, shared, Which::Program)?, create(parent, shared, Which::Source)?];
        let target = |hwnd: isize| -> Result<openvids_gpu::WindowTarget, String> {
            let mut handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(hwnd).ok_or("poignée nulle")?);
            // SAFETY: GetModuleHandleW(null) renvoie le module courant, toujours valide.
            handle.hinstance = std::num::NonZeroIsize::new(unsafe { GetModuleHandleW(null()) } as isize);
            Ok(openvids_gpu::WindowTarget {
                window: RawWindowHandle::Win32(handle),
                display: RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            })
        };
        let s = shared.clone();
        let failed = std::sync::Arc::new(move |m| s.set_gpu_error(m));
        // SAFETY: les fenêtres enfants vivent autant que la fenêtre principale ; le fil est arrêté dans `shutdown`,
        // avant leur destruction (RunEvent::Exit).
        let render =
            unsafe { RenderThread::spawn([target(hwnds[0])?, target(hwnds[1])?], shared.studio.clone(), failed) };
        Ok(Canvas { hwnds, app: app.clone(), tx: render.tx.clone(), render: Mutex::new(Some(render)) })
    }

    /// Place la fenêtre d'un moniteur là où l'interface l'a mesurée, en pixels physiques. Vide : cachée.
    pub fn set_bounds(&self, which: Which, rect: CanvasRect) {
        let hwnd = if which == Which::Program { self.hwnds[0] } else { self.hwnds[1] };
        let tx = self.tx.clone();
        // Sur le fil principal, propriétaire de la fenêtre. HWND_TOP à chaque fois : le webview peut se remettre
        // au-dessus quand il se redimensionne.
        let _ = self.app.run_on_main_thread(move || {
            // SAFETY: `hwnd` est une fenêtre enfant valide tant que l'application tourne.
            unsafe {
                if rect.width == 0 || rect.height == 0 {
                    let flags = SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                    SetWindowPos(hwnd as HWND, null_mut(), 0, 0, 0, 0, flags);
                } else {
                    let (w, h) = (rect.width as i32, rect.height as i32);
                    SetWindowPos(hwnd as HWND, HWND_TOP, rect.x, rect.y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            }
            let _ = tx.send(RenderMsg::Redraw);
        });
    }

    /// Cache ou remontre les moniteurs utilisés. Ils sont toujours au-dessus de l'interface web : tant qu'un menu ou une
    /// boîte de dialogue est ouvert, il faut les cacher pour qu'il reste visible.
    pub fn set_visible(&self, shown: [bool; 2]) {
        let hwnds = self.hwnds;
        let tx = self.tx.clone();
        let _ = self.app.run_on_main_thread(move || {
            for (hwnd, on) in hwnds.into_iter().zip(shown) {
                let flags = SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW | SWP_NOZORDER };
                // SAFETY: `hwnd` est une fenêtre enfant valide tant que l'application tourne.
                unsafe { SetWindowPos(hwnd as HWND, HWND_TOP, 0, 0, 0, 0, flags) };
            }
            let _ = tx.send(RenderMsg::Redraw);
        });
    }

    pub fn shutdown(self) {
        if let Some(r) = self.render.lock().ok().and_then(|mut r| r.take()) {
            r.stop();
        }
    }
}

fn create(parent: HWND, shared: &Shared, which: Which) -> Result<isize, String> {
    // SAFETY: appels Win32 avec des arguments valides ; `input` est libérée par WM_NCDESTROY.
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class = wide(CLASS_NAME);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
            hIconSm: null_mut(),
        };
        // Le second appel échoue avec « classe déjà enregistrée » : sans gravité.
        RegisterClassExW(&wc);
        let input = Box::into_raw(Box::new(Input {
            shared: shared.clone(),
            gestures: Gestures::new(shared.studio.clone(), which),
            tracking: false,
        }));
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.as_ptr(),
            null(),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            parent,
            null_mut(),
            hinstance,
            input as *const c_void,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(input));
            return Err("CreateWindowExW a échoué".into());
        }
        DragAcceptFiles(hwnd, 1);
        Ok(hwnd as isize)
    }
}

/// État d'une fenêtre, rattaché à son HWND (GWLP_USERDATA) ; accédé uniquement par le fil de la fenêtre.
struct Input {
    shared: Shared,
    gestures: Gestures,
    /// Windows nous préviendra quand la souris sortira (à redemander à chaque entrée).
    tracking: bool,
}

/// Les gestes parlent en noms CSS, comme le banc.
fn cursor_name(css: &str) -> *const u16 {
    match css {
        "pointer" => IDC_HAND,
        "move" | "grab" | "grabbing" => IDC_SIZEALL,
        "crosshair" => IDC_CROSS,
        "ew-resize" => IDC_SIZEWE,
        "nwse-resize" => IDC_SIZENWSE,
        "ns-resize" => IDC_SIZENS,
        "nesw-resize" => IDC_SIZENESW,
        _ => IDC_ARROW,
    }
}

fn pointer(x: i32, y: i32) -> Pointer {
    // SAFETY: lecture de l'état de trois touches.
    let held = |k: u16| unsafe { GetKeyState(i32::from(k)) } < 0;
    Pointer { x: x.into(), y: y.into(), shift: held(VK_SHIFT), alt: held(VK_MENU), ctrl: held(VK_CONTROL) }
}

impl Input {
    /// Garde ou rend la souris selon qu'un bouton est tenu.
    fn capture(&self, hwnd: HWND) {
        // SAFETY: capture de la souris pour la fenêtre courante, ou relâche de celle que ce fil détient.
        unsafe {
            if self.gestures.busy() {
                SetCapture(hwnd);
            } else {
                ReleaseCapture();
            }
        }
    }

    fn handle(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let here = || {
            let mut pt = POINT { x: 0, y: 0 };
            // SAFETY: `pt` est un POINT valide, hwnd la fenêtre courante.
            unsafe {
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
            }
            pt
        };
        match msg {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => {
                // SAFETY: valider la zone évite que Windows renvoie WM_PAINT en boucle.
                unsafe { ValidateRect(hwnd, null()) };
                self.shared.redraw();
            }
            WM_SETCURSOR => {
                let pt = here();
                // SAFETY: curseurs système standard.
                unsafe {
                    SetCursor(LoadCursorW(null_mut(), cursor_name(self.gestures.cursor(pt.x.into(), pt.y.into()))))
                };
                return Some(1);
            }
            WM_MOUSEWHEEL => {
                let notches = f64::from(((wp >> 16) & 0xFFFF) as u16 as i16) / 120.0;
                let pt = here();
                self.gestures.wheel(notches, &pointer(pt.x, pt.y));
            }
            WM_RBUTTONUP => self.gestures.menu(&pointer(x, y)),
            WM_LBUTTONDBLCLK => {
                self.gestures.double(&pointer(x, y));
                self.capture(hwnd);
            }
            WM_LBUTTONDOWN => {
                self.gestures.down(&pointer(x, y));
                self.capture(hwnd);
            }
            WM_LBUTTONUP => {
                self.gestures.up(&pointer(x, y));
                self.capture(hwnd);
            }
            WM_MBUTTONDOWN => {
                self.gestures.hand_down(&pointer(x, y));
                self.capture(hwnd);
            }
            WM_MBUTTONUP => {
                self.gestures.hand_up();
                self.capture(hwnd);
            }
            WM_CAPTURECHANGED => self.gestures.lost(),
            WM_MOUSELEAVE => self.tracking = false,
            WM_MOUSEMOVE => {
                if !self.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: structure remplie ci-dessus, fenêtre courante.
                    self.tracking = unsafe { TrackMouseEvent(&mut t) } != 0;
                }
                self.gestures.moved(&pointer(x, y));
            }
            WM_DROPFILES => {
                let hdrop = wp as HDROP;
                let mut paths = Vec::new();
                // SAFETY: `hdrop` est fourni par Windows pour ce message et libéré par DragFinish.
                unsafe {
                    let count = DragQueryFileW(hdrop, u32::MAX, null_mut(), 0);
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, null_mut(), 0);
                        let mut buf = vec![0u16; len as usize + 1];
                        let copied = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len + 1);
                        paths.push(PathBuf::from(std::ffi::OsString::from_wide(&buf[..copied as usize])));
                    }
                    DragFinish(hdrop);
                }
                self.shared.emit_dropped(paths);
            }
            _ => return None,
        }
        Some(0)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA contient soit 0, soit le pointeur `Input` posé à WM_NCCREATE.
    unsafe {
        match msg {
            WM_NCCREATE => {
                let create = lp as *const CREATESTRUCTW;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_NCDESTROY => {
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut Input;
                if !ptr.is_null() {
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Input;
                match ptr.as_mut().and_then(|input| input.handle(hwnd, msg, wp, lp)) {
                    Some(result) => result,
                    None => DefWindowProcW(hwnd, msg, wp, lp),
                }
            }
        }
    }
}
