//! Banc d'essai : la vraie application (studio, commandes, gestes, rendu), sans fenêtre ni WebView. `tools/parcours` la
//! sert à un navigateur, qui affiche la vraie interface.

use std::sync::{Arc, Mutex};

use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response};
use tauri::webview::InvokeRequest;
use tauri::{Listener, Manager};

use super::{Shared, commands};
use crate::dto::Which;
use crate::gestures::{Gestures, Pointer};

type Events = Arc<Mutex<Vec<(String, String)>>>;

pub struct Bench {
    window: tauri::WebviewWindow<MockRuntime>,
    shared: Shared,
    gestures: Mutex<[Gestures; 2]>,
    events: Events,
}

/// Réponse d'une commande : du JSON ou des octets, comme dans l'application.
pub enum Reply {
    Json(String),
    Bytes(Vec<u8>),
}

impl Bench {
    /// Fait tourner l'application ; `serve` reçoit le banc dès qu'elle est prête, sur un autre fil.
    pub fn run(serve: impl FnOnce(Bench) + Send + 'static) -> Result<(), String> {
        let app = commands(tauri::test::mock_builder()).build(tauri::generate_context!()).map_err(|e| e.to_string())?;
        let events = Events::default();
        for name in [
            "state:changed",
            "backstage:changed",
            "play:tick",
            "import:progress",
            "export:changed",
            "gpu:error",
            "open:failed",
            "files:dropped",
            "tool:error",
            "canvas:event",
            "canvas:pick",
            "app:quit",
            "task:changed",
            "media:touched",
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
                let gestures = Mutex::new(Which::ALL.map(|w| Gestures::new(shared.studio.clone(), w)));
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

    /// Événements émis depuis le dernier appel.
    pub fn poll(&self) -> Vec<(String, String)> {
        self.events.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default()
    }

    /// La carte graphique redémarre, comme après une mise à jour du pilote.
    pub fn lose_card(&self) {
        if let Some(c) = self.shared.canvas.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = c.tx.send(super::render::RenderMsg::Lose);
        }
    }

    /// Nombre d'images dessinées, et si la dernière est complète (rien en cours de décodage).
    pub fn drawn(&self) -> (u64, bool) {
        use std::sync::atomic::Ordering::Relaxed;
        (super::render::DRAWN.load(Relaxed), super::render::COMPLETE.load(Relaxed))
    }

    /// Un geste de souris sur un moniteur. Rend le nom CSS du curseur à montrer.
    pub fn mouse(&self, which: Which, kind: &str, p: &Pointer, notches: f64) -> &'static str {
        // La croix de la fenêtre.
        if kind == "close" {
            if self.shared.may_quit() {
                self.shared.quit();
            }
            return "default";
        }
        let Ok(mut all) = self.gestures.lock() else { return "default" };
        let Some(g) = all.get_mut(which.index()) else { return "default" };
        match kind {
            "down" => g.down(p),
            "up" => g.up(p),
            "move" => g.moved(p),
            "double" => g.double(p),
            "menu" => g.menu(p),
            "hand_down" => g.hand_down(p),
            "hand_up" => g.hand_up(),
            "wheel" => g.wheel(notches, p),
            _ => {}
        }
        g.cursor(p.x, p.y)
    }
}
