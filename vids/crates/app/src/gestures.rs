//! La souris sur l'image d'un moniteur : poignées, main, loupe, molette. Le même code sert à la fenêtre et au banc.

use std::sync::Arc;

use openvids_core::Content;

use crate::dto::{CanvasEvent, Which};
use crate::handles::{Act, HandleTool, Hint, Scene};
use crate::paint::view;
use crate::studio::{Studio, Zoom, json};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pointer {
    pub x: f64,
    pub y: f64,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

pub struct Gestures {
    studio: Arc<Studio>,
    which: Which,
    /// Image tirée à la main : dernier point.
    hand: Option<(f64, f64)>,
}

const ZOOMS: (f64, f64) = (0.05, 16.0);

impl Gestures {
    pub fn new(studio: Arc<Studio>, which: Which) -> Gestures {
        Gestures { studio, which, hand: None }
    }

    /// Un bouton est tenu : la fenêtre garde la souris.
    pub fn busy(&self) -> bool {
        self.hand.is_some() || self.studio.handles().busy()
    }

    fn emit(&self, e: CanvasEvent) {
        self.studio.emit("canvas:event", json(&e));
    }

    fn scene<R>(&self, f: impl FnOnce(&Scene) -> R) -> Option<R> {
        let screens = self.studio.screens();
        let m = self.studio.monitors();
        let t = self.studio.time_in(&m, self.which);
        let x = m.list.get(self.which.index())?;
        let (project, sequence) = (x.project.clone(), x.sequence()?.clone());
        let view = view(&m, &screens, self.which);
        drop(m);
        // Comme l'image montrée : au bout, la dernière.
        let t = if t >= sequence.duration() { t - sequence.rate.frame() } else { t };
        let t = sequence.rate.floor(t.max(openvids_core::Time::ZERO));
        Some(f(&Scene { project: &project, sequence: &sequence, t, view, dpr: screens.dpr }))
    }

    fn act(&self, act: Option<Act>) {
        match act {
            None | Some(Act::None) => {}
            Some(Act::Select(id)) => {
                self.emit(CanvasEvent::Select { id });
                self.studio.redraw();
            }
            Some(Act::Preview(op)) => {
                // Refusé (piste verrouillée) : l'image ne bouge pas, et le relâchement dira pourquoi.
                let _ = self.studio.preview(op);
            }
            Some(Act::Commit(op)) => {
                if let Err(e) = self.studio.apply(op) {
                    self.studio.emit("tool:error", json(&crate::error::ApiError::from(e)));
                }
            }
            Some(Act::Cancel) => self.studio.cancel(),
        }
    }

    pub fn down(&mut self, p: &Pointer) {
        self.emit(CanvasEvent::Press { monitor: self.which });
        if self.which == Which::Source {
            return;
        }
        // On change de caméra sans arrêter la lecture : c'est ainsi qu'on monte un direct.
        if self.studio.handles().overlay.tool == HandleTool::Angles {
            let at = self.scene(|s| {
                let (u, v) = ((p.x - s.view.x) / s.view.width, (p.y - s.view.y) / s.view.height);
                let a = openvids_core::plan::angles(s.project, s.sequence.id, s.t)?;
                a.cells.iter().position(|c| u >= c[0] && u < c[0] + c[2] && v >= c[1] && v < c[1] + c[3])
            });
            if let Some(angle) = at.flatten() {
                self.emit(CanvasEvent::Angle { angle: angle as u32 });
                return;
            }
        }
        // On règle une image arrêtée : pendant la lecture, elle filerait sous la main.
        if self.studio.player.playing().is_some() {
            self.studio.pause();
        }
        let tool = self.studio.handles().overlay.tool;
        match tool {
            HandleTool::Pick => {
                let at = self.scene(|s| ((p.x - s.view.x) / s.view.width, (p.y - s.view.y) / s.view.height));
                if let Some((u, v)) = at.filter(|(u, v)| (0.0..1.0).contains(u) && (0.0..1.0).contains(v)) {
                    self.studio.emit("canvas:pick", serde_json::json!({ "u": u, "v": v }));
                }
            }
            HandleTool::Angles => {}
            _ => {
                let act = self.scene(|s| self.studio.handles().down(s, (p.x, p.y)));
                self.act(act);
            }
        }
    }

    pub fn moved(&mut self, p: &Pointer) {
        if let Some((x, y)) = self.hand {
            self.hand = Some((p.x, p.y));
            self.zoom(|z, _| {
                z.pan.0 += p.x - x;
                z.pan.1 += p.y - y;
            });
            return;
        }
        if self.which == Which::Program && self.studio.handles().busy() {
            let act = self.scene(|s| self.studio.handles().moved(s, (p.x, p.y), p.shift, p.alt));
            self.act(act);
        }
    }

    pub fn up(&mut self, p: &Pointer) {
        if self.which == Which::Program && self.studio.handles().busy() {
            let act = self.scene(|s| self.studio.handles().up(s, (p.x, p.y), p.shift, p.alt));
            self.act(act);
        }
    }

    /// Le geste est interrompu : la fenêtre a perdu la souris.
    pub fn lost(&mut self) {
        self.hand = None;
        let mut h = self.studio.handles();
        if h.busy() {
            h.lost();
            drop(h);
            self.studio.cancel();
        }
    }

    pub fn double(&mut self, p: &Pointer) {
        if self.which == Which::Program {
            let id = self.scene(|s| {
                let id = self.studio.handles().under(s, (p.x, p.y))?;
                let title = s.sequence.clip(id).is_some_and(|c| matches!(c.content, Content::Title { .. }));
                title.then_some(id)
            });
            if let Some(Some(id)) = id {
                self.emit(CanvasEvent::Select { id: Some(id) });
                self.emit(CanvasEvent::EditText { id });
                return;
            }
        }
        self.down(p);
    }

    pub fn menu(&mut self, p: &Pointer) {
        if self.which == Which::Program {
            let id = self.scene(|s| self.studio.handles().under(s, (p.x, p.y))).flatten();
            if id.is_some() {
                self.emit(CanvasEvent::Select { id });
            }
        }
        self.emit(CanvasEvent::Menu { monitor: self.which, x: p.x, y: p.y });
    }

    pub fn hand_down(&mut self, p: &Pointer) {
        self.hand = Some((p.x, p.y));
    }

    pub fn hand_up(&mut self) {
        self.hand = None;
    }

    /// Molette : une image en avant ou en arrière. Avec Ctrl : grossir là où est la souris.
    pub fn wheel(&mut self, notches: f64, p: &Pointer) {
        if !p.ctrl {
            let rate = {
                let m = self.studio.monitors();
                m.list.get(self.which.index()).and_then(|x| x.sequence().map(|s| s.rate))
            };
            if let Some(r) = rate {
                self.studio.focus(self.which);
                self.studio.pause();
                let n = r.frame_at(self.studio.time(self.which)) - notches.round() as i64;
                self.studio.seek(self.which, r.time_of(n.max(0)));
            }
            return;
        }
        self.zoom(|z, v| {
            let now = v.width / v.full.0;
            let k = (now * 1.25f64.powf(notches)).clamp(ZOOMS.0, ZOOMS.1);
            let (cx, cy) = (p.x - v.size.0 / 2.0, p.y - v.size.1 / 2.0);
            let (px, py) = (v.x + v.width / 2.0 - v.size.0 / 2.0, v.y + v.height / 2.0 - v.size.1 / 2.0);
            // Le point sous la souris ne bouge pas.
            z.pan = (cx - (cx - px) * k / now, cy - (cy - py) * k / now);
            z.scale = Some(k);
        });
    }

    fn zoom(&self, f: impl FnOnce(&mut Zoom, &Seen)) {
        let screens = self.studio.screens();
        let zoom = {
            let mut m = self.studio.monitors();
            let v = view(&m, &screens, self.which);
            let size = screens.size.get(self.which.index()).copied().unwrap_or((1, 1));
            let Some(x) = m.list.get_mut(self.which.index()) else { return };
            let Some(full) = x.sequence().map(|s| (f64::from(s.width), f64::from(s.height))) else { return };
            let seen =
                Seen { x: v.x, y: v.y, width: v.width, height: v.height, full, size: (size.0.into(), size.1.into()) };
            let was = x.zoom;
            f(&mut x.zoom, &seen);
            if x.zoom.scale.is_none() {
                // L'image entière reste centrée.
                x.zoom.pan = (0.0, 0.0);
            }
            if was == x.zoom {
                return;
            }
            x.zoom.scale
        };
        self.emit(CanvasEvent::Zoom { monitor: self.which, zoom });
        self.studio.redraw();
    }

    /// Nom CSS du curseur à montrer ; la fenêtre native le traduit.
    pub fn cursor(&self, x: f64, y: f64) -> &'static str {
        if self.hand.is_some() {
            return "grabbing";
        }
        if self.which == Which::Source || self.studio.player.playing().is_some() {
            return "default";
        }
        match self.scene(|s| self.studio.handles().hint(s, (x, y))) {
            None | Some(Hint::Arrow) => "default",
            Some(Hint::Hand) => "pointer",
            Some(Hint::Move) => "move",
            Some(Hint::Cross) => "crosshair",
            Some(Hint::Spin) => "grab",
            Some(Hint::Resize(0)) => "ew-resize",
            Some(Hint::Resize(1)) => "nwse-resize",
            Some(Hint::Resize(2)) => "ns-resize",
            Some(Hint::Resize(_)) => "nesw-resize",
        }
    }
}

struct Seen {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    full: (f64, f64),
    size: (f64, f64),
}
