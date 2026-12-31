//! Banc d'essai : la vraie application (session, commandes, gestes, rendu), sans fenêtre ni WebView. `tools/parcours` la sert
//! à un navigateur, qui affiche la vraie interface.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use openpics_core::Vec2;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response};
use tauri::webview::InvokeRequest;
use tauri::{Listener, Manager};

use super::gestures::Gestures;
use super::{Shared, commands};
use crate::session::{CursorHint, Pointer};

type Events = Arc<Mutex<Vec<(String, String)>>>;

pub struct Bench {
    window: tauri::WebviewWindow<MockRuntime>,
    shared: Shared,
    gestures: Mutex<Gestures>,
    events: Events,
}

/// Réponse d'une commande : du JSON ou des octets, comme dans l'application.
pub enum Reply {
    Json(String),
    Bytes(Vec<u8>),
}

impl Bench {
    /// Fait tourner l'application ; `serve` reçoit le banc dès qu'elle est prête, sur un autre thread.
    pub fn run(serve: impl FnOnce(Bench) + Send + 'static) -> Result<(), String> {
        let app = commands(tauri::test::mock_builder()).build(tauri::generate_context!()).map_err(|e| e.to_string())?;
        let events = Events::default();
        for name in [
            "state:changed",
            "cursor:moved",
            "gpu:error",
            "open:failed",
            "files:dropped",
            "tool:error",
            "canvas:event",
            "app:quit",
        ] {
            let events = events.clone();
            app.listen_any(name, move |e| {
                if let Ok(mut list) = events.lock() {
                    list.push((name.to_owned(), e.payload().to_owned()));
                }
            });
        }
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let Some(shared) = handle.try_state::<Shared>().map(|s| s.inner().clone()) else { continue };
                let Some(window) = handle.get_webview_window("main") else { continue };
                let gestures = Mutex::new(Gestures::new(shared.clone()));
                return serve(Bench { window, shared, gestures, events });
            }
        });
        app.run(|_, _| {});
        Ok(())
    }

    pub fn invoke(&self, cmd: &str, args: serde_json::Value) -> Result<Reply, serde_json::Value> {
        let request = InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().map_err(|_| serde_json::Value::Null)?,
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&self.window, request).map(|r| match r {
            InvokeResponseBody::Json(s) => Reply::Json(s),
            InvokeResponseBody::Raw(b) => Reply::Bytes(b),
        })
    }

    /// Événements émis depuis le dernier appel, et numéro de l'image à afficher.
    pub fn poll(&self) -> (Vec<(String, String)>, u64) {
        let events = self.events.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default();
        let drawn = self.shared.canvas.lock().ok();
        (events, drawn.and_then(|c| c.as_ref().map(|c| c.drawn.load(Ordering::Relaxed))).unwrap_or(0))
    }

    /// Un geste de souris, dans les coordonnées du canvas. Rend le nom CSS du curseur à montrer.
    pub fn mouse(&self, kind: &str, p: &Pointer, ctrl: bool, notches: f64) -> &'static str {
        let at = Vec2::new(p.x, p.y);
        let Ok(mut g) = self.gestures.lock() else { return "default" };
        match kind {
            "down" => g.down(p),
            "up" => g.up(p),
            "move" => g.moved(p),
            "double" => g.double(p),
            "menu" => g.menu(p),
            "hand_down" => g.hand_down(at),
            "hand_up" => g.hand_up(),
            "wheel" => g.wheel(notches, ctrl, p.shift, at),
            "leave" => g.leave(),
            // La croix de la fenêtre.
            "close" if self.shared.may_quit() => self.shared.quit(),
            _ => {}
        }
        match g.cursor(at) {
            Some(CursorHint::Hand) => "pointer",
            Some(CursorHint::Cross) => "crosshair",
            Some(CursorHint::Move) => "move",
            Some(CursorHint::Text) => "text",
            Some(CursorHint::Resize(0)) => "ew-resize",
            Some(CursorHint::Resize(1)) => "nwse-resize",
            Some(CursorHint::Resize(2)) => "ns-resize",
            Some(CursorHint::Resize(_)) => "nesw-resize",
            Some(CursorHint::Arrow) | None => "default",
        }
    }
}
