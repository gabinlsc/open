//! Thread de rendu : seul propriétaire du `Renderer`.
//!
//! Il tourne à part pour que la présentation (vsync) ne bloque ni l'interface ni les entrées de
//! la fenêtre native. Les demandes arrivent par un canal et sont fusionnées : dix déplacements
//! de souris entre deux images ne donnent qu'un seul dessin, à l'état le plus récent.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use openpics_gpu::{FrameParams, Renderer, Theme, WindowTarget};

use super::Shared;
use crate::dto::ResolvedTheme;
use crate::session::RenderState;

/// Image lue : largeur, hauteur, pixels RGBA.
pub type Frame = (u32, u32, Vec<u8>);

pub enum RenderMsg {
    Redraw,
    Resize(u32, u32),
    /// Rendu de l'image courante lu en RGBA (largeur, hauteur, pixels), pour l'image figée sous les menus.
    Snapshot(Sender<Result<Frame, String>>),
    Stop,
}

/// Ce que le moteur de rendu doit dessiner pour cet état.
pub fn params(state: &RenderState) -> FrameParams<'_> {
    FrameParams {
        document: state.document.as_ref(),
        viewport: state.viewport,
        settings: state.settings,
        theme: match state.theme {
            ResolvedTheme::Light => Theme::Light,
            ResolvedTheme::Dark => Theme::Dark,
        },
        preview_guide: state.preview_guide,
        selection: state.selection.as_ref(),
        overlay: state.overlay.as_ref(),
        scale: state.scale,
    }
}

/// Les poignées natives ne sont pas `Send` par construction (certaines plateformes y mettent des
/// pointeurs). Sous Windows ce sont des entiers ; la fenêtre vit plus longtemps que le thread.
struct SendTarget(WindowTarget);
// SAFETY: voir ci-dessus ; la poignée n'est utilisée que pour créer la surface, une fois.
unsafe impl Send for SendTarget {}

pub struct RenderThread {
    pub tx: Sender<RenderMsg>,
    handle: Option<JoinHandle<()>>,
}

impl RenderThread {
    /// # Safety
    /// `target` doit désigner une fenêtre valide qui survit à ce thread (arrêté via `stop`).
    pub unsafe fn spawn(target: WindowTarget, size: (u32, u32), shared: Shared) -> RenderThread {
        let (tx, rx) = mpsc::channel();
        let target = SendTarget(target);
        let handle = std::thread::Builder::new()
            .name("openpics-render".into())
            .spawn(move || {
                let target = target;
                // SAFETY: garanti par l'appelant de `spawn`.
                match unsafe { Renderer::new_for_window(target.0, size) } {
                    Ok(renderer) => run(renderer, rx, &shared),
                    Err(e) => shared.set_gpu_error(e.to_string()),
                }
            })
            .ok();
        RenderThread { tx, handle }
    }

    pub fn stop(mut self) {
        let _ = self.tx.send(RenderMsg::Stop);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Boucle de rendu protégée : une panique (bug, pilote) n'arrête plus le canvas en silence, elle s'affiche dans le
/// bandeau d'erreur de l'interface.
fn run(renderer: Renderer, rx: Receiver<RenderMsg>, shared: &Shared) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_loop(renderer, rx, shared)));
    if let Err(panic) = outcome {
        let msg = panic
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "erreur inconnue".into());
        shared.set_gpu_error(format!("le moteur de rendu s'est arrêté : {msg}"));
    }
}

fn run_loop(mut renderer: Renderer, rx: Receiver<RenderMsg>, shared: &Shared) {
    let mut last_error: Option<String> = None;
    while let Ok(first) = rx.recv() {
        let mut redraw = false;
        let mut stop = false;
        let mut resize = None;
        let mut snapshots = Vec::new();
        for msg in std::iter::once(first).chain(rx.try_iter()) {
            match msg {
                RenderMsg::Redraw => redraw = true,
                RenderMsg::Snapshot(reply) => snapshots.push(reply),
                RenderMsg::Resize(w, h) => {
                    resize = Some((w, h));
                    redraw = true;
                }
                RenderMsg::Stop => stop = true,
            }
        }
        if stop {
            return;
        }
        if let Some((w, h)) = resize {
            renderer.resize(w, h);
        }
        if !redraw && snapshots.is_empty() {
            continue;
        }
        // Copie sous verrou, dessin sans : le verrou n'est jamais tenu pendant le vsync.
        let state = match shared.lock() {
            Ok(session) => session.render_state(),
            Err(_) => continue,
        };
        let frame = params(&state);
        if redraw {
            match renderer.render(&frame) {
                // Une même erreur à chaque image ne doit pas inonder l'interface : on ne signale que les nouvelles.
                Err(e) => {
                    let msg = e.to_string();
                    if last_error.as_deref() != Some(msg.as_str()) {
                        shared.set_gpu_error(msg.clone());
                        last_error = Some(msg);
                    }
                }
                Ok(()) => last_error = None,
            }
        }
        if !snapshots.is_empty() {
            let size = renderer.size();
            let result =
                renderer.render_to_rgba8(&frame, size).map(|px| (size.0, size.1, px)).map_err(|e| e.to_string());
            for reply in snapshots {
                let _ = reply.send(result.clone());
            }
        }
    }
}
