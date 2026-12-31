//! Mouvement de la caméra d'une image à la suivante, pour la stabilisation.
//!
//! Chaque image est réduite à une petite carte de lumière. On cherche le déplacement, l'angle et l'échelle qui la font
//! coïncider avec la précédente (Lucas-Kanade, du plus gros au plus fin). Ce qui bouge à part, une personne qui passe,
//! se voit à son écart et ne compte pas.

use std::path::Path;
use std::sync::Arc;

use openvids_core::Time;

use crate::Result;
use crate::ff::{Frame, Pixels};
use crate::video::VideoReader;

/// Mouvement de l'image depuis la précédente, dans le sens où elle s'affiche.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub t: Time,
    /// En part de la largeur et de la hauteur.
    pub x: f64,
    pub y: f64,
    /// En radians, dans le sens des aiguilles d'une montre.
    pub angle: f64,
    /// Changement de plan : rien à voir avec l'image d'avant.
    pub cut: bool,
}

/// Largeur de la carte la plus fine.
const WIDE: usize = 320;

#[derive(Debug, Clone)]
struct Map {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Map {
    fn new(f: &Frame) -> Option<Map> {
        let planes = f.planes();
        let p = planes.first()?;
        // Où se trouve la lumière : octet lu, et pas d'un point au suivant.
        let (at, step, unit) = match f.pixels {
            Pixels::Planar8 { .. } | Pixels::Nv12 => (0, 1, 1.0),
            Pixels::Planar16 { bits, .. } => (0, 2, 1.0 / f32::from(1u16 << (bits.clamp(8, 16) - 8).min(8))),
            Pixels::P010 => (1, 2, 1.0),
            Pixels::Rgba8 => (1, 4, 1.0),
            Pixels::Rgba16 => (3, 8, 1.0),
        };
        let wide = matches!(f.pixels, Pixels::Planar16 { .. });
        let (fw, fh) = (f.width as usize, f.height as usize);
        let k = (fw.max(fh) / WIDE).max(1);
        let (w, h) = (fw / k, fh / k);
        if w < 16 || h < 16 {
            return None;
        }
        let mut v = vec![0f32; w * h];
        // Au plus quatre prises par côté : assez pour ne pas prendre du détail pour du mouvement.
        let hop = k.div_ceil(4);
        for (y, line) in v.chunks_exact_mut(w).enumerate() {
            let mut n = 0f32;
            for sy in (0..k).step_by(hop) {
                let from = (y * k + sy) * p.stride as usize;
                let row = p.data.get(from..)?;
                n += 1.0;
                for (x, out) in line.iter_mut().enumerate() {
                    let mut sum = 0f32;
                    let mut m = 0f32;
                    for sx in (0..k).step_by(hop) {
                        let i = (x * k + sx) * step + at;
                        let low = f32::from(row.get(i).copied().unwrap_or(0));
                        let high = if wide { f32::from(row.get(i + 1).copied().unwrap_or(0)) * 256.0 } else { 0.0 };
                        sum += low + high;
                        m += 1.0;
                    }
                    *out += sum / m;
                }
            }
            line.iter_mut().for_each(|x| *x *= unit / n.max(1.0));
        }
        Some(Map { w, h, v })
    }

    fn half(&self) -> Map {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let i = y * 2 * self.w + x * 2;
                v.push((self.v[i] + self.v[i + 1] + self.v[i + self.w] + self.v[i + self.w + 1]) / 4.0);
            }
        }
        Map { w, h, v }
    }

    fn at(&self, x: f32, y: f32) -> Option<f32> {
        if !(x >= 0.0 && y >= 0.0) {
            return None;
        }
        let (i, j) = (x as usize, y as usize);
        if i + 1 >= self.w || j + 1 >= self.h {
            return None;
        }
        let (a, b) = (x - i as f32, y - j as f32);
        let k = j * self.w + i;
        let top = self.v[k] * (1.0 - a) + self.v[k + 1] * a;
        let low = self.v[k + self.w] * (1.0 - a) + self.v[k + self.w + 1] * a;
        Some(top * (1.0 - b) + low * b)
    }
}

/// Une image, de la plus grossière à la plus fine.
fn pyramid(f: &Frame) -> Option<Vec<Map>> {
    let mut all = vec![Map::new(f)?];
    while all.len() < 5 && all.last().is_some_and(|m| m.w.min(m.h) >= 32) {
        let next = all.last()?.half();
        all.push(next);
    }
    all.reverse();
    Some(all)
}

/// Déplacement (en points de la carte la plus fine), angle, échelle, et écart qui reste.
fn between(a: &[Map], b: &[Map]) -> Option<([f64; 4], f32)> {
    let mut m = [0f64; 4];
    let mut left = f32::MAX;
    for (i, (p, q)) in a.iter().zip(b).enumerate() {
        if i > 0 {
            (m[0], m[1]) = (m[0] * 2.0, m[1] * 2.0);
        }
        // Un point sur deux suffit au niveau le plus fin.
        let hop = if p.w > 200 { 2 } else { 1 };
        for _ in 0..12 {
            let (step, rest) = refine(p, q, &m, hop)?;
            left = rest;
            m.iter_mut().zip(step).for_each(|(m, s)| *m += s);
            let edge = p.w as f64 / 2.0;
            if step[0].abs().max(step[1].abs()) < 0.005 && step[2].abs().max(step[3].abs()) * edge < 0.005 {
                break;
            }
        }
    }
    Some((m, left))
}

/// Un pas de Gauss-Newton : ce qu'il faut ajouter à `m`, et l'écart médian avant ce pas.
fn refine(p: &Map, q: &Map, m: &[f64; 4], hop: usize) -> Option<([f64; 4], f32)> {
    let (cx, cy) = ((p.w as f32 - 1.0) / 2.0, (p.h as f32 - 1.0) / 2.0);
    let [dx, dy, angle, scale] = m.map(|v| v as f32);
    let mut points = Vec::with_capacity(p.w * p.h / (hop * hop));
    for y in (1..p.h - 1).step_by(hop) {
        for x in (1..p.w - 1).step_by(hop) {
            let (u, v) = (x as f32 - cx, y as f32 - cy);
            let Some(now) = q.at(x as f32 + dx + scale * u - angle * v, y as f32 + dy + scale * v + angle * u) else {
                continue;
            };
            let k = y * p.w + x;
            let gx = (p.v[k + 1] - p.v[k - 1]) / 2.0;
            let gy = (p.v[k + p.w] - p.v[k - p.w]) / 2.0;
            points.push((u, v, gx, gy, now - p.v[k]));
        }
    }
    if points.len() < 64 {
        return None;
    }
    let mid = points.len() / 2;
    let mut r: Vec<f32> = points.iter().map(|x| x.4).collect();
    // La lumière d'ensemble peut changer d'une image à l'autre.
    let shift = *r.select_nth_unstable_by(mid, f32::total_cmp).1;
    r.iter_mut().for_each(|v| *v = (*v - shift).abs());
    let rest = *r.select_nth_unstable_by(mid, f32::total_cmp).1;
    let limit = (rest * 7.0).max(4.0);
    let (mut h, mut g) = ([[0f64; 4]; 4], [0f64; 4]);
    for (u, v, gx, gy, r) in points {
        let r = r - shift;
        let s = r / limit;
        if s.abs() >= 1.0 {
            continue;
        }
        let w = f64::from((1.0 - s * s) * (1.0 - s * s));
        let j = [gx, gy, gy * u - gx * v, gx * u + gy * v].map(f64::from);
        for a in 0..4 {
            g[a] -= w * j[a] * f64::from(r);
            for b in 0..4 {
                h[a][b] += w * j[a] * j[b];
            }
        }
    }
    // Un ciel uni ne dit rien du mouvement : on reste où l'on est plutôt que de partir au hasard.
    let n = [1.0, 1.0, 1.0, 1.0].map(|v: f64| v * 1e-3);
    for a in 0..4 {
        h[a][a] += n[a] + h[a][a] * 1e-6;
    }
    solve(h, g).map(|s| (s, rest))
}

fn solve(mut h: [[f64; 4]; 4], mut g: [f64; 4]) -> Option<[f64; 4]> {
    for i in 0..4 {
        let best = (i..4).max_by(|&a, &b| h[a][i].abs().total_cmp(&h[b][i].abs()))?;
        h.swap(i, best);
        g.swap(i, best);
        if h[i][i].abs() < 1e-12 {
            return None;
        }
        for k in i + 1..4 {
            let f = h[k][i] / h[i][i];
            let row = h[i];
            h[k].iter_mut().zip(row).for_each(|(a, b)| *a -= f * b);
            g[k] -= f * g[i];
        }
    }
    let mut out = [0f64; 4];
    for i in (0..4).rev() {
        let sum: f64 = (i + 1..4).map(|k| h[i][k] * out[k]).sum();
        out[i] = (g[i] - sum) / h[i][i];
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

/// Passe toutes les images entre `from` et `to`, dans l'ordre et une seule fois. Rend faux si `go` a arrêté.
pub(crate) fn each_frame(
    path: &Path,
    (from, to): (Time, Time),
    hardware: bool,
    go: &mut dyn FnMut(f64) -> bool,
    take: &mut dyn FnMut(&Arc<Frame>),
) -> Result<bool> {
    let mut reader = VideoReader::open(path, hardware)?;
    let first = reader.frame_at(from, &mut |_, _| {})?;
    take(&first);
    let mut last = first.t;
    let span = (to - from).as_secs().max(0.001);
    let mut t = from;
    while t < to {
        if !go(((t - from).as_secs() / span).clamp(0.0, 1.0)) {
            return Ok(false);
        }
        t = (t + Time::millis(200)).min(to);
        let mut list: Vec<Arc<Frame>> = vec![];
        let shown = reader.frame_at(t, &mut |f, _| list.push(f.clone()))?;
        list.push(shown);
        for f in &list {
            if f.t > last {
                last = f.t;
                take(f);
            }
        }
    }
    Ok(true)
}

/// Mouvement image par image entre `from` et `to`. `turns` : quarts de tour à l'affichage. `go` reçoit l'avancement et
/// répond faux pour arrêter ; on rend alors `None`.
pub fn motion(
    path: &Path,
    range: (Time, Time),
    turns: u8,
    hardware: bool,
    go: &mut dyn FnMut(f64) -> bool,
) -> Result<Option<Vec<Step>>> {
    let mut out: Vec<Step> = vec![];
    let mut before: Option<Vec<Map>> = None;
    let mut take = |f: &Arc<Frame>| {
        let Some(now) = pyramid(f) else { return };
        let mut step = Step { t: f.t, x: 0.0, y: 0.0, angle: 0.0, cut: out.is_empty() };
        if let Some(old) = &before {
            match between(old, &now) {
                // Au-delà, les deux images n'ont rien en commun.
                Some((m, rest)) if rest < 18.0 && m[0].abs() < WIDE as f64 / 4.0 && m[1].abs() < WIDE as f64 / 4.0 => {
                    let (w, h) = now.last().map_or((1.0, 1.0), |n| (n.w as f64, n.h as f64));
                    let (x, y) = (m[0] / w, m[1] / h);
                    (step.x, step.y) = match turns % 4 {
                        1 => (-y, x),
                        2 => (-x, -y),
                        3 => (y, -x),
                        _ => (x, y),
                    };
                    step.angle = m[2];
                }
                Some(_) => step.cut = true,
                // Rien à quoi se raccrocher : immobile.
                None => {}
            }
        }
        out.push(step);
        before = Some(now);
    };
    let whole = each_frame(path, range, hardware, go, &mut take)?;
    Ok(whole.then_some(out))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Un décor lisse et sans répétition, déplacé, tourné et agrandi.
    fn scene(dx: f32, dy: f32, angle: f32, scale: f32, subject: f32) -> Vec<Map> {
        let (w, h) = (320usize, 180usize);
        let mut v = vec![];
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (x as f32 - 159.5 - dx, y as f32 - 89.5 - dy);
                let (u, t) = ((a + angle * b) / (1.0 + scale), (b - angle * a) / (1.0 + scale));
                let mut p = 110.0
                    + 40.0 * (u * 0.071 + (t * 0.05).sin() * 2.0).sin()
                    + 30.0 * (t * 0.113 + (u * 0.023).cos() * 3.0).cos()
                    + 25.0 * ((u + t) * 0.31).sin();
                // Quelqu'un passe devant.
                if (x as f32 - subject).abs() < 25.0 && y > 60 {
                    p = 20.0 + (y as f32 * 0.5).sin() * 10.0;
                }
                v.push(p);
            }
        }
        let mut all = vec![Map { w, h, v }];
        while all.len() < 4 {
            all.push(all.last().unwrap().half());
        }
        all.reverse();
        all
    }

    #[test]
    fn the_camera_is_followed_and_not_the_passer_by() {
        let a = scene(0.0, 0.0, 0.0, 0.0, 60.0);
        for (dx, dy, angle, scale) in
            [(0.0, 0.0, 0.0, 0.0), (3.4, -2.2, 0.0, 0.0), (-9.0, 5.5, 0.02, 0.0), (1.0, 0.5, -0.03, 0.02)]
        {
            let (m, _) = between(&a, &scene(dx, dy, angle, scale, 75.0)).unwrap();
            let far = [m[0] - f64::from(dx), m[1] - f64::from(dy), (m[2] - f64::from(angle)) * 160.0];
            assert!(far.iter().all(|v| v.abs() < 0.12), "{dx} {dy} {angle} {scale} : {m:?}");
        }
    }

    #[test]
    fn a_plain_wall_does_not_move() {
        let flat = |v| vec![Map { w: 64, h: 40, v: vec![v; 64 * 40] }];
        let (m, _) = between(&flat(100.0), &flat(104.0)).unwrap();
        assert!(m.iter().all(|v| v.abs() < 1e-3), "{m:?}");
    }
}
