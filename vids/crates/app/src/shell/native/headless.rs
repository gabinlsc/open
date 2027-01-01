//! Moniteurs du banc d'essai : le vrai moteur d'image, sans fenêtre. On vient lire ce qu'elle montrerait.

use std::sync::Mutex;
use std::sync::mpsc::Sender;

use crate::dto::{CanvasRect, Which};
use crate::shell::render::{RenderMsg, RenderThread};
use crate::shell::{AppHandle, Shared};

pub struct Canvas {
    pub tx: Sender<RenderMsg>,
    render: Mutex<Option<RenderThread>>,
}

impl Canvas {
    pub fn attach(_app: &AppHandle, shared: &Shared) -> Result<Canvas, String> {
        let s = shared.clone();
        let render = RenderThread::headless(shared.studio.clone(), std::sync::Arc::new(move |m| s.set_gpu_error(m)));
        Ok(Canvas { tx: render.tx.clone(), render: Mutex::new(Some(render)) })
    }

    pub fn set_bounds(&self, _which: Which, _rect: CanvasRect) {}

    pub fn set_visible(&self, _shown: [bool; 2]) {}

    pub fn shutdown(self) {
        if let Some(r) = self.render.lock().ok().and_then(|mut r| r.take()) {
            r.stop();
        }
    }
}
