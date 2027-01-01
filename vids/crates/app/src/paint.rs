//! Compose l'image d'un moniteur à la taille où elle est vue. Le même travail sert à la fenêtre native et au banc.

use std::sync::Arc;

use openvids_core::plan::{Picture, angles, compare, needs, picture};
use openvids_core::{Id, Project, Time};
use openvids_gpu::{Compositor, GpuError, Stroke, Tex, View};

use crate::dto::{ResolvedTheme, Which};
use crate::engine::bank::Ready;
use crate::handles::{HandleTool, Scene};
use crate::studio::{Monitors, Screens, Studio};

/// Images préparées d'avance pendant la lecture, en secondes de montage.
const AHEAD: f64 = 0.5;

#[derive(Default)]
struct Shown {
    key: Option<(u64, Id, i64, u32, u32, bool, bool)>,
    complete: bool,
    tex: Option<Arc<Tex>>,
}

pub struct Painter {
    pub gpu: Compositor,
    shown: [Shown; 2],
}

/// Ce qu'il faut afficher.
pub struct Painted {
    pub tex: Option<Arc<Tex>>,
    pub view: View,
    pub strokes: Vec<Stroke>,
    /// L'image exacte est là ; sinon, on attend un décodage.
    pub complete: bool,
}

/// Gris neutre autour de l'image, le même que l'interface.
fn around(theme: ResolvedTheme) -> [f32; 3] {
    let v = match theme {
        ResolvedTheme::Light => [237.0, 237.0, 239.0],
        ResolvedTheme::Dark => [20.0, 20.0, 22.0],
    };
    v.map(|c| c / 255.0)
}

/// Place de l'image dans la fenêtre d'un moniteur.
pub fn view(m: &Monitors, screens: &Screens, which: Which) -> View {
    let around = around(screens.theme);
    let size = screens.size.get(which.index()).copied().unwrap_or((1, 1));
    let Some((x, s)) = m.list.get(which.index()).and_then(|x| Some((x, x.sequence()?))) else {
        return View::fit(size, (16, 9), 0.0, around);
    };
    let margin = (12.0 * screens.dpr).min(f64::from(size.0.min(size.1)) / 8.0);
    let mut v = View::fit(size, (s.width, s.height), margin, around);
    if let Some(k) = x.zoom.scale {
        let (w, h) = (f64::from(s.width) * k, f64::from(s.height) * k);
        v.x = ((f64::from(size.0) - w) / 2.0 + x.zoom.pan.0).round();
        v.y = ((f64::from(size.1) - h) / 2.0 + x.zoom.pan.1).round();
        (v.width, v.height) = (w, h);
    }
    v
}

impl Painter {
    pub fn new(gpu: Compositor) -> Painter {
        Painter { gpu, shown: Default::default() }
    }

    /// Image de rang `n` à montrer à cet instant. Au bout du montage, la dernière image reste.
    fn frame(studio: &Studio, which: Which) -> Option<(Arc<Project>, Id, i64, Time)> {
        let m = studio.monitors();
        let t = studio.time_in(&m, which);
        let x = m.list.get(which.index())?;
        let s = x.sequence()?;
        let end = s.duration();
        let n = s.rate.frame_at(t);
        let n = if t == end && n > 0 { n - 1 } else { n };
        Some((x.project.clone(), x.sequence, n, s.rate.time_of(n)))
    }

    /// Ce qu'on compose : l'image du montage, sa version toute prête pendant la lecture, ou les caméras côte à côte.
    fn plan(studio: &Studio, which: Which, p: &Arc<Project>, id: Id, t: Time) -> Option<Picture> {
        if which == Which::Program {
            if studio.handles().overlay.compare {
                return picture(p, id, t).map(compare);
            }
            if studio.handles().overlay.tool == HandleTool::Angles {
                if let Some(a) = angles(p, id, t) {
                    return Some(a.picture);
                }
            }
            if studio.player.playing().is_some() {
                if let Some(pic) = studio.worker.picture(p, id, t) {
                    return Some(pic);
                }
            }
        }
        picture(p, id, t)
    }

    /// Annonce les images dont on aura besoin.
    pub fn prepare(studio: &Studio, visible: &[Which]) {
        let mut list: Vec<(Id, Time)> = vec![];
        let speed = studio.player.playing();
        let active = studio.monitors().active;
        for &w in visible {
            let Some((p, id, n, _)) = Painter::frame(studio, w) else { continue };
            let Some(rate) = p.sequence(id).map(|s| s.rate) else { continue };
            let steps: Vec<i64> = match speed.filter(|_| w == active) {
                Some(v) => {
                    let step = (v.abs().round() as i64).max(1);
                    let count = (AHEAD * rate.as_f64() / v.abs().clamp(0.25, 1.0)).clamp(6.0, 30.0) as i64;
                    (0..count).map(|k| k * step * v.signum() as i64).collect()
                }
                // En pause : de quoi avancer et reculer d'une image sans attendre.
                None => vec![0, 1, -1, 2, 3],
            };
            for k in steps {
                if n + k >= 0 {
                    if let Some(pic) = Painter::plan(studio, w, &p, id, rate.time_of(n + k)) {
                        needs(&pic, &mut list);
                    }
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        list.retain(|x| seen.insert(*x));
        studio.bank.want(&list);
    }

    /// Compose si besoin, et dit quoi montrer.
    pub fn paint(&mut self, studio: &Studio, which: Which) -> Result<Painted, GpuError> {
        // Lue avant le projet : un changement survenu entre les deux redonnera une image.
        let generation = studio.generation();
        let screens = studio.screens();
        let view = view(&studio.monitors(), &screens, which);
        let Some(shown) = self.shown.get_mut(which.index()) else {
            return Ok(Painted { tex: None, view, strokes: vec![], complete: true });
        };
        let Some((project, id, n, t)) = Painter::frame(studio, which) else {
            *shown = Shown::default();
            return Ok(Painted { tex: None, view, strokes: vec![], complete: true });
        };
        let Some(seq) = project.sequence(id) else {
            return Ok(Painted { tex: None, view, strokes: vec![], complete: true });
        };
        // Ni plus grand que vu, ni plus grand que la séquence.
        let q = f64::from(studio.quality.load(std::sync::atomic::Ordering::Relaxed).max(1));
        let k = (view.width / f64::from(seq.width) / q).clamp(0.01, 1.0);
        let dim = |v: u32| ((f64::from(v) * k).round() as u32).max(1);
        let (w, h) = (dim(seq.width), dim(seq.height));
        let side = which == Which::Program && studio.handles().overlay.tool == HandleTool::Angles;
        let split = which == Which::Program && studio.handles().overlay.compare;
        let key = (generation, id, n, w, h, side, split);
        if shown.key != Some(key) || !shown.complete {
            if let Some(pic) = Painter::plan(studio, which, &project, id, t) {
                let ready = Ready::new(&studio.bank, &project, &studio.worker.steady);
                let tex = self.gpu.picture(&pic, w, h, &ready)?;
                let complete = ready.complete.get();
                // Rien du tout à montrer d'un plan : on garde l'image d'avant plutôt qu'un éclair noir.
                if !ready.empty.get() || shown.tex.is_none() {
                    shown.tex = Some(tex);
                }
                (shown.key, shown.complete) = (Some(key), complete);
            }
        }
        let (tex, complete) = (shown.tex.clone(), shown.complete);
        let mut strokes = if which == Which::Program && (side || studio.player.playing().is_none()) {
            let scene = Scene { project: &project, sequence: seq, t, view, dpr: screens.dpr };
            studio.handles().strokes(&scene)
        } else {
            vec![]
        };
        if split {
            let x = view.x + (view.width / 2.0).round();
            let bar = |width, color| Stroke { a: (x, view.y), b: (x, view.y + view.height), width, color };
            strokes.push(bar(3.0, [0.0, 0.0, 0.0, 0.5]));
            strokes.push(bar(1.0, [1.0; 4]));
        }
        Ok(Painted { tex, view, strokes, complete })
    }

    /// Image composée du moment, en RGBA : instantanés, pipette, oscilloscopes.
    pub fn shot(&mut self, which: Which, width: u32) -> Option<(u32, u32, Vec<u8>)> {
        let tex = self.shown.get(which.index())?.tex.clone()?;
        let w = width.clamp(1, tex.width.max(1));
        let h = (u64::from(tex.height) * u64::from(w) / u64::from(tex.width.max(1))).max(1) as u32;
        let r = self.gpu.read_rgba(&tex, w, h);
        self.gpu.finish_rgba(r).ok().map(|px| (w, h, px))
    }

    pub fn forget(&mut self) {
        self.gpu.forget();
        self.shown = Default::default();
    }
}
