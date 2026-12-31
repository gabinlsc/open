//! Stabilisation : le mouvement de la caméra, analysé une fois, puis lissé à chaque image selon la force choisie.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use openvids_core::{Clip, Content, Effect, Id, MediaKind, Project, Time};
use openvids_gpu::Motion;
use openvids_media::{MediaError, Step, motion};

/// Marge analysée autour du clip : rogner un peu ne relance pas tout.
const MARGIN: Time = Time::secs(2);

/// Trajet de la caméra : où en est l'image à chaque instant, depuis le début du passage analysé.
#[derive(Debug)]
pub struct Path3 {
    from: Time,
    to: Time,
    steps: Vec<Step>,
}

impl Path3 {
    fn new(from: Time, to: Time, mut steps: Vec<Step>) -> Path3 {
        let mut sum = [0.0; 3];
        for s in &mut steps {
            sum = if s.cut { [0.0; 3] } else { [sum[0] + s.x, sum[1] + s.y, sum[2] + s.angle] };
            [s.x, s.y, s.angle] = sum;
        }
        Path3 { from, to, steps }
    }

    /// Correction à l'instant `t`. `strength` de 0 à 100, `margin` : ce qu'on agrandit, en pour cent. `ratio` : largeur
    /// sur hauteur.
    fn correct(&self, t: Time, strength: f64, margin: f64, ratio: f64) -> Motion {
        let zoom = 1.0 + margin.max(0.0) / 100.0;
        let still = Motion { x: 0.0, y: 0.0, angle: 0.0, zoom };
        let i = self.steps.partition_point(|s| s.t <= t).saturating_sub(1);
        let Some(now) = self.steps.get(i) else { return still };
        let k = (strength / 100.0).clamp(0.0, 1.0);
        let sigma = 0.04 + 1.6 * k * k;
        let (mut sum, mut weight) = ([0.0; 3], 0.0);
        let mut add = |s: &Step| -> bool {
            let d = (s.t - now.t).as_secs();
            if d.abs() > sigma * 3.0 {
                return false;
            }
            let w = (-d * d / (2.0 * sigma * sigma)).exp();
            weight += w;
            sum.iter_mut().zip([s.x, s.y, s.angle]).for_each(|(a, b)| *a += b * w);
            true
        };
        // Le lissage ne traverse pas un changement de plan.
        for s in self.steps[..=i].iter().rev() {
            if !add(s) || s.cut {
                break;
            }
        }
        for s in &self.steps[i + 1..] {
            if s.cut || !add(s) {
                break;
            }
        }
        let [x, y, angle] = [sum[0] / weight - now.x, sum[1] / weight - now.y, sum[2] / weight - now.angle];
        // Jamais au-delà de la marge : on verrait le bord. L'arrivée à la limite est douce, sinon elle se verrait aussi.
        let soft = |v: f64, max: f64| if max <= 1e-9 { 0.0 } else { max * (v / max).tanh() };
        let room = (zoom - 1.0) / 2.0;
        let angle = soft(angle, room / ratio.max(1.0 / ratio));
        let (a, b) = (angle.abs() / ratio / 2.0, angle.abs() * ratio / 2.0);
        Motion { x: soft(x, (room - a).max(0.0)), y: soft(y, (room - b).max(0.0)), angle, zoom }
    }
}

/// Passage à analyser d'un fichier.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    pub path: PathBuf,
    pub from: Time,
    pub to: Time,
    pub turns: u8,
}

/// Les trajets déjà connus. Se partage entre l'aperçu, l'export et les coulisses.
#[derive(Debug, Default)]
pub struct Steady {
    known: Mutex<HashMap<PathBuf, Arc<Path3>>>,
}

fn wanted(c: &Clip) -> bool {
    c.effects.iter().any(|e| e.kind == "stabilize" && !e.disabled)
}

impl Steady {
    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Arc<Path3>>> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ce qu'il reste à analyser pour ce projet.
    pub fn missing(&self, p: &Project) -> Vec<Want> {
        let mut out: Vec<Want> = vec![];
        for c in p.sequences.iter().flat_map(|s| s.clips()).filter(|c| wanted(c)) {
            let Content::Media { media } = &c.content else { continue };
            let Some(m) = p.media(*media).filter(|m| m.kind == MediaKind::Video) else { continue };
            let Some(v) = &m.video else { continue };
            let (a, b) = (c.source_in, c.source_in + c.source_len());
            let path = PathBuf::from(&m.path);
            let known = self.lock().get(&path).cloned();
            if known.as_ref().is_some_and(|k| k.from <= a && b <= k.to) {
                continue;
            }
            let (mut a, mut b) = ((a - MARGIN).max(Time::ZERO), (b + MARGIN).min(m.duration));
            if let Some(k) = known {
                (a, b) = (a.min(k.from), b.max(k.to));
            }
            match out.iter_mut().find(|w| w.path == path) {
                Some(w) => (w.from, w.to) = (w.from.min(a), w.to.max(b)),
                None => out.push(Want { path, from: a, to: b, turns: v.turns }),
            }
        }
        out
    }

    /// Analyse un passage. Rend faux si `go` a demandé d'arrêter.
    pub fn learn(&self, w: &Want, hardware: bool, go: &mut dyn FnMut(f64) -> bool) -> Result<bool, MediaError> {
        let Some(steps) = motion(&w.path, (w.from, w.to), w.turns, hardware, go)? else { return Ok(false) };
        self.lock().insert(w.path.clone(), Arc::new(Path3::new(w.from, w.to, steps)));
        Ok(true)
    }

    /// Ce fichier n'a pas pu s'analyser : il restera tel quel, sans qu'on réessaie en boucle.
    pub fn give_up(&self, w: &Want) {
        self.lock().insert(w.path.clone(), Arc::new(Path3 { from: Time::ZERO, to: Time(i64::MAX), steps: vec![] }));
    }

    pub fn motion(&self, p: &Project, media: Id, e: &Effect, t: Time, u: Time) -> Option<Motion> {
        let m = p.media(media)?;
        let v = m.video.as_ref()?;
        let path = self.lock().get(Path::new(&m.path))?.clone();
        let ratio = f64::from(v.width.max(1)) / f64::from(v.height.max(1));
        Some(path.correct(t, e.value("strength", u), e.value("zoom", u), ratio))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn path(f: impl Fn(f64) -> f64, cut: i64) -> Path3 {
        let mut last = 0.0;
        let steps = (0..300)
            .map(|i| {
                let v = f(i as f64 / 30.0);
                let s = Step { t: Time::ratio(i, 30), x: v - last, y: 0.0, angle: 0.0, cut: i == 0 || i == cut };
                last = v;
                s
            })
            .collect();
        Path3::new(Time::ZERO, Time::secs(10), steps)
    }

    #[test]
    fn shaking_goes_and_the_pan_stays() {
        // Un panoramique lent, avec un tremblement de 0,8 % de l'image.
        let f = |t: f64| t * 0.02 + 0.008 * (t * 40.0).sin();
        let p = path(f, -1);
        let shown = |i: i64| f(i as f64 / 30.0) + p.correct(Time::ratio(i, 30), 60.0, 6.0, 16.0 / 9.0).x;
        for i in 60..240 {
            let step = shown(i + 1) - shown(i);
            assert!((step - 0.02 / 30.0).abs() < 0.0006, "{i} {step}");
        }
    }

    #[test]
    fn the_edge_never_shows_and_a_cut_is_not_smoothed() {
        let p = path(|t| (t * 9.0).sin() * 0.5, -1);
        for i in 0..300 {
            let m = p.correct(Time::ratio(i, 30), 100.0, 6.0, 16.0 / 9.0);
            assert!(m.x.abs() <= 0.03 && m.zoom == 1.06);
        }
        // Un saut au changement de plan : ni avant ni après on n'en voit la trace.
        let p = path(|t| if t < 5.0 { 0.0 } else { 0.4 }, 150);
        for i in 140..160 {
            assert!(p.correct(Time::ratio(i, 30), 60.0, 6.0, 1.0).x.abs() < 1e-9);
        }
    }
}
