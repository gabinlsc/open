//! Canvas du banc d'essai : le vrai moteur de rendu, sans fenêtre. Chaque demande de dessin donne une image à lire.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use openpics_gpu::Renderer;

use crate::dto::CanvasRect;
use crate::shell::render::{self, Frame};
use crate::shell::{AppHandle, Shared};

pub struct Canvas {
    shared: Shared,
    renderer: Mutex<Renderer>,
    size: Mutex<(u32, u32)>,
    /// Nombre de dessins demandés : change quand l'image affichée n'est plus à jour.
    pub drawn: AtomicU64,
}

impl Canvas {
    pub fn attach(_app: &AppHandle, shared: &Shared) -> Result<Canvas, String> {
        let renderer = Renderer::new_headless().map_err(|e| e.to_string())?;
        Ok(Canvas {
            shared: shared.clone(),
            renderer: Mutex::new(renderer),
            size: Mutex::new((1, 1)),
            drawn: AtomicU64::new(0),
        })
    }

    pub fn set_bounds(&self, rect: CanvasRect) {
        *self.size.lock().unwrap_or_else(|p| p.into_inner()) = (rect.width.max(1), rect.height.max(1));
        self.redraw();
    }

    pub fn set_visible(&self, _visible: bool) {}

    pub fn redraw(&self) {
        self.drawn.fetch_add(1, Ordering::Relaxed);
    }

    pub fn request_snapshot(&self) -> Result<std::sync::mpsc::Receiver<Result<Frame, String>>, String> {
        let state = self.shared.lock().map_err(|e| e.message)?.render_state();
        let (w, h) = *self.size.lock().map_err(|e| e.to_string())?;
        let mut renderer = self.renderer.lock().map_err(|e| e.to_string())?;
        let pixels = renderer.render_to_rgba8(&render::params(&state), (w, h)).map_err(|e| e.to_string());
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(pixels.map(|px| (w, h, px))).map_err(|e| e.to_string())?;
        Ok(rx)
    }

    pub fn shutdown(self) {}
}
