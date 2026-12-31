//! Fenêtre enfant Win32 dédiée au canvas.
//!
//! Elle reçoit directement souris et molette (donc pas de passage par le webview, qui coûterait
//! de la latence) mais ne prend jamais le focus clavier : les raccourcis restent gérés par
//! l'interface web. Le rendu se fait dans un thread séparé (`render.rs`).

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use openpics_core::Vec2;
use raw_window_handle::{HasWindowHandle, RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
use tauri::Manager;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_MENU,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
    HWND_TOP, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, LoadCursorW, MA_NOACTIVATE, RegisterClassExW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor, SetWindowLongPtrW, SetWindowPos, WM_CAPTURECHANGED, WM_DROPFILES,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_ACCEPTFILES, WS_VISIBLE,
};

use crate::dto::CanvasRect;
use crate::session::{CursorHint, Pointer};
use crate::shell::gestures::Gestures;
use crate::shell::render::{RenderMsg, RenderThread};
use crate::shell::{AppHandle, Shared};

const CLASS_NAME: &str = "OpenPicsCanvas";
const MK_CONTROL: usize = 0x0008;
const MK_SHIFT: usize = 0x0004;
/// Défini dans `Win32_UI_Controls`, un module entier pour une seule constante.
const WM_MOUSELEAVE: u32 = 0x02A3;

pub struct Canvas {
    hwnd: isize,
    app: AppHandle,
    tx: Sender<RenderMsg>,
    render: Mutex<Option<RenderThread>>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Canvas {
    /// À appeler depuis le thread principal (`setup` de Tauri) : une fenêtre Win32 ne reçoit ses
    /// messages que sur le thread qui l'a créée.
    pub fn attach(app: &AppHandle, shared: &Shared) -> Result<Canvas, String> {
        let main = app.get_webview_window("main").ok_or("fenêtre principale introuvable")?;
        let parent = match main.window_handle().map_err(|e| e.to_string())?.as_raw() {
            RawWindowHandle::Win32(h) => h.hwnd.get() as HWND,
            _ => return Err("poignée de fenêtre inattendue".into()),
        };

        // SAFETY: appels Win32 avec des arguments valides ; `input` est libérée par WM_NCDESTROY.
        let hwnd = unsafe {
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
            // Un second appel (relance de la fenêtre) échoue avec « classe déjà enregistrée » : sans gravité.
            RegisterClassExW(&wc);
            let input = Box::into_raw(Box::new(Input::new(shared.clone())));
            let hwnd = CreateWindowExW(
                WS_EX_ACCEPTFILES,
                class.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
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
            hwnd
        };

        let mut handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(hwnd as isize).ok_or("poignée nulle")?);
        // SAFETY: GetModuleHandleW(null) renvoie le module courant, toujours valide.
        handle.hinstance = std::num::NonZeroIsize::new(unsafe { GetModuleHandleW(null()) } as isize);
        let target = openpics_gpu::WindowTarget {
            window: RawWindowHandle::Win32(handle),
            display: RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
        };
        // SAFETY: la fenêtre enfant vit tant que la fenêtre principale ; le thread est arrêté
        // dans `shutdown`, avant la destruction (RunEvent::Exit).
        let render = unsafe { RenderThread::spawn(target, (1, 1), shared.clone()) };
        let tx = render.tx.clone();
        Ok(Canvas { hwnd: hwnd as isize, app: app.clone(), tx, render: Mutex::new(Some(render)) })
    }

    /// Place la fenêtre sur la zone de canvas mesurée par le frontend (pixels physiques).
    pub fn set_bounds(&self, rect: CanvasRect) {
        let hwnd = self.hwnd;
        let hidden = rect.width == 0 || rect.height == 0;
        let (w, h) = (rect.width.max(1), rect.height.max(1));
        let tx = self.tx.clone();
        // Sur le thread principal, propriétaire de la fenêtre. HWND_TOP à chaque fois : le webview
        // peut se remettre au-dessus de nous quand il se redimensionne.
        let _ = self.app.run_on_main_thread(move || {
            // SAFETY: `hwnd` est une fenêtre enfant valide tant que l'application tourne.
            unsafe {
                if hidden {
                    // Aucun document : le frontend affiche son accueil, que la fenêtre native cacherait.
                    SetWindowPos(
                        hwnd as HWND,
                        null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    return;
                }
                SetWindowPos(
                    hwnd as HWND,
                    HWND_TOP,
                    rect.x,
                    rect.y,
                    w as i32,
                    h as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            let _ = tx.send(RenderMsg::Resize(w, h));
        });
    }

    /// Masque ou réaffiche la fenêtre native. Elle est toujours au-dessus du webview : tant qu'un menu
    /// ou une boîte de dialogue (HTML) est ouvert, il faut la cacher pour qu'ils restent visibles.
    pub fn set_visible(&self, visible: bool) {
        let hwnd = self.hwnd;
        let tx = self.tx.clone();
        let _ = self.app.run_on_main_thread(move || {
            let flags = SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOACTIVATE
                | if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW | SWP_NOZORDER };
            // SAFETY: `hwnd` est une fenêtre enfant valide tant que l'application tourne.
            unsafe {
                SetWindowPos(hwnd as HWND, HWND_TOP, 0, 0, 0, 0, flags);
            }
            if visible {
                let _ = tx.send(RenderMsg::Redraw);
            }
        });
    }

    pub fn redraw(&self) {
        let _ = self.tx.send(RenderMsg::Redraw);
    }

    /// Demande l'image actuellement affichée au thread de rendu (seul maître du GPU). La réponse arrive sur le
    /// canal renvoyé : l'appelant l'attend **sans** tenir le verrou du canvas.
    pub fn request_snapshot(
        &self,
    ) -> Result<std::sync::mpsc::Receiver<Result<crate::shell::render::Frame, String>>, String> {
        let (reply, rx) = std::sync::mpsc::channel();
        self.tx.send(RenderMsg::Snapshot(reply)).map_err(|e| e.to_string())?;
        Ok(rx)
    }

    pub fn shutdown(self) {
        if let Ok(mut slot) = self.render.lock() {
            if let Some(render) = slot.take() {
                render.stop();
            }
        }
    }
}

/// État de la fenêtre, rattaché à son HWND (GWLP_USERDATA) ; accédé uniquement par le thread de la fenêtre.
struct Input {
    shared: Shared,
    gestures: Gestures,
    /// Windows nous préviendra quand la souris sortira (à redemander à chaque entrée).
    tracking: bool,
}

fn cursor_name(hint: CursorHint) -> *const u16 {
    match hint {
        CursorHint::Arrow => IDC_ARROW,
        CursorHint::Hand => IDC_HAND,
        CursorHint::Cross => IDC_CROSS,
        CursorHint::Move => IDC_SIZEALL,
        CursorHint::Text => IDC_IBEAM,
        CursorHint::Resize(0) => IDC_SIZEWE,
        CursorHint::Resize(1) => IDC_SIZENWSE,
        CursorHint::Resize(2) => IDC_SIZENS,
        CursorHint::Resize(_) => IDC_SIZENESW,
    }
}

impl Input {
    fn new(shared: Shared) -> Self {
        Self { gestures: Gestures::new(shared.clone()), shared, tracking: false }
    }

    /// Garde ou rend la souris selon qu'un bouton est tenu.
    fn capture(&self, hwnd: HWND) {
        // SAFETY: capture de la souris pour la fenêtre courante, ou relâche de celle que ce thread détient.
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
        let notches = || f64::from(((wp >> 16) & 0xFFFF) as u16 as i16) / 120.0;
        match msg {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => {
                // SAFETY: valider la zone évite que Windows renvoie WM_PAINT en boucle.
                unsafe { ValidateRect(hwnd, null()) };
                self.shared.redraw();
            }
            WM_SETCURSOR => {
                let mut pt = POINT { x: 0, y: 0 };
                // SAFETY: `pt` est un POINT valide, hwnd la fenêtre courante ; curseurs système standard.
                unsafe {
                    GetCursorPos(&mut pt);
                    ScreenToClient(hwnd, &mut pt);
                    if let Some(c) = self.gestures.cursor(Vec2::new(f64::from(pt.x), f64::from(pt.y))) {
                        SetCursor(LoadCursorW(null_mut(), cursor_name(c)));
                    }
                }
                return Some(1);
            }
            WM_MOUSEWHEEL => {
                let mut pt = POINT { x, y };
                // Pour WM_MOUSEWHEEL les coordonnées sont celles de l'écran, pas de la fenêtre.
                // SAFETY: `pt` est un POINT valide, hwnd la fenêtre courante.
                unsafe { ScreenToClient(hwnd, &mut pt) };
                let at = Vec2::new(f64::from(pt.x), f64::from(pt.y));
                self.gestures.wheel(notches(), wp & MK_CONTROL != 0, wp & MK_SHIFT != 0, at);
            }
            WM_MOUSEHWHEEL => self.gestures.side_wheel(notches()),
            WM_RBUTTONUP => self.gestures.menu(&pointer(x, y, wp)),
            WM_LBUTTONDBLCLK => {
                self.gestures.double(&pointer(x, y, wp));
                self.capture(hwnd);
            }
            WM_LBUTTONDOWN => {
                self.gestures.down(&pointer(x, y, wp));
                self.capture(hwnd);
            }
            WM_MBUTTONDOWN => {
                self.gestures.hand_down(Vec2::new(f64::from(x), f64::from(y)));
                self.capture(hwnd);
            }
            WM_LBUTTONUP => {
                self.gestures.up(&pointer(x, y, wp));
                self.capture(hwnd);
            }
            WM_MBUTTONUP => {
                self.gestures.hand_up();
                self.capture(hwnd);
            }
            WM_CAPTURECHANGED => self.gestures.lost(),
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.gestures.leave();
            }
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
                self.gestures.moved(&pointer(x, y, wp));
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

/// Événement de pointeur pour le cœur : `wp` porte l'état des boutons et de Maj (MK_SHIFT).
fn pointer(x: i32, y: i32, wp: WPARAM) -> Pointer {
    // SAFETY: lecture d'un état de touche.
    let alt = unsafe { GetKeyState(i32::from(VK_MENU)) } < 0;
    Pointer { x: f64::from(x), y: f64::from(y), pressure: 1.0, shift: wp & MK_SHIFT != 0, alt }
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
