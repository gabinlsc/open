//! Habillage dessiné par-dessus l'image : cadre de transformation, recadrage, poignées, cercle du pinceau.
//! Tout est fait de triangles à bords adoucis : net sur un écran à 150 %, lisse quand le cadre est tourné.

use openpics_core::{EditOverlay, Vec2, Viewport};

use crate::renderer::LineVertex;

type P = [f32; 2];
type Rgba = [f32; 4];

const PRUNE: Rgba = [0.369, 0.137, 0.439, 1.0];
const LILAS: Rgba = [0.827, 0.651, 0.890, 1.0];
const ROSE: Rgba = [1.0, 0.561, 0.639, 1.0];
const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
const VEIL: Rgba = [0.05, 0.02, 0.07, 0.62];
/// Au-delà, un tracé n'est plus lisible et ne ferait que ralentir l'image.
const MAX_SEGMENTS: usize = 60_000;

struct Pen {
    out: Vec<LineVertex>,
    /// Pixels d'écran par pixel d'interface.
    k: f32,
}

fn clear(c: Rgba) -> Rgba {
    [c[0], c[1], c[2], 0.0]
}

impl Pen {
    fn tri(&mut self, p: [P; 3], c: [Rgba; 3]) {
        self.out.extend(p.into_iter().zip(c).map(|(pos, color)| LineVertex { pos, color }));
    }

    fn quad(&mut self, p: [P; 4], c: [Rgba; 4]) {
        self.tri([p[0], p[1], p[2]], [c[0], c[1], c[2]]);
        self.tri([p[0], p[2], p[3]], [c[0], c[2], c[3]]);
    }

    /// Trait d'épaisseur `w` (pixels d'interface), bords adoucis sur un pixel.
    fn line(&mut self, a: P, b: P, w: f32, color: Rgba) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-3 {
            return;
        }
        let (nx, ny) = (-dy / len, dx / len);
        let r = (w * self.k - 1.0).max(0.0) / 2.0;
        let at = |p: P, d: f32| [p[0] + nx * d, p[1] + ny * d];
        let soft = clear(color);
        self.quad([at(a, -r - 1.0), at(b, -r - 1.0), at(b, -r), at(a, -r)], [soft, soft, color, color]);
        self.quad([at(a, -r), at(b, -r), at(b, r), at(a, r)], [color; 4]);
        self.quad([at(a, r), at(b, r), at(b, r + 1.0), at(a, r + 1.0)], [color, color, soft, soft]);
    }

    fn lines(&mut self, pts: &[P], closed: bool, w: f32, color: Rgba) {
        for s in pts.windows(2) {
            self.line(s[0], s[1], w, color);
        }
        if let (true, Some(a), Some(b)) = (closed, pts.last(), pts.first()) {
            self.line(*a, *b, w, color);
        }
    }

    fn disc(&mut self, c: P, r: f32, color: Rgba) {
        let pts = circle(c, r, 28);
        let outer = circle(c, r + 1.0, 28);
        for i in 0..pts.len() {
            let j = (i + 1) % pts.len();
            self.tri([c, pts[i], pts[j]], [color; 3]);
            self.quad([pts[i], pts[j], outer[j], outer[i]], [color, color, clear(color), clear(color)]);
        }
    }

    fn square(&mut self, c: P, r: f32, color: Rgba) {
        // Aligné sur les pixels : un carré droit n'a pas besoin d'adoucissement.
        let (x0, y0) = ((c[0] - r).round(), (c[1] - r).round());
        let (x1, y1) = (x0 + (2.0 * r).round(), y0 + (2.0 * r).round());
        self.quad([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], [color; 4]);
    }
}

fn circle(c: P, r: f32, n: usize) -> Vec<P> {
    (0..n)
        .map(|i| {
            let (s, k) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
            [c[0] + k * r, c[1] + s * r]
        })
        .collect()
}

/// Triangles de l'habillage, dans l'ordre où les dessiner.
pub(crate) fn build(ov: &EditOverlay, vp: &Viewport, size: (u32, u32), scale: f64) -> Vec<LineVertex> {
    let k = scale.clamp(0.5, 4.0) as f32;
    let mut pen = Pen { out: Vec::new(), k };
    let scr = |p: (f64, f64)| {
        let v = vp.doc_to_screen(Vec2::new(p.0, p.1));
        [v.x as f32, v.y as f32]
    };
    // Une ligne droite tombe pile au milieu d'une rangée de pixels.
    let crisp = |p: P| [p[0].floor() + 0.5, p[1].floor() + 0.5];

    if let Some(keep) = ov.keep {
        let q = keep.map(scr);
        // Voile : quatre trapèzes entre la zone gardée et un rectangle qui déborde de l'écran et de la zone.
        let far = |i: usize| q.iter().map(|p| p[i]).fold((0.0f32, f32::MAX), |(hi, lo), v| (hi.max(v), lo.min(v)));
        let ((x1, x0), (y1, y0)) = (far(0), far(1));
        let (x0, y0) = (x0.min(0.0) - 9.0, y0.min(0.0) - 9.0);
        let (x1, y1) = (x1.max(size.0 as f32) + 9.0, y1.max(size.1 as f32) + 9.0);
        let o = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        for i in 0..4 {
            let j = (i + 1) % 4;
            pen.quad([o[i], o[j], q[j], q[i]], [VEIL; 4]);
        }
        for t in &ov.thirds {
            pen.line(scr(t[0]), scr(t[1]), 1.0, [1.0, 1.0, 1.0, 0.35]);
        }
        pen.lines(&q, true, 1.5, WHITE);
        // Équerres aux coins et barres au milieu des côtés : ce qu'on attrape.
        let toward = |a: P, b: P, d: f32| {
            let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.0);
            let d = d.min(len / 2.0);
            [a[0] + (b[0] - a[0]) / len * d, a[1] + (b[1] - a[1]) / len * d]
        };
        for i in 0..4 {
            let (a, next, prev) = (q[i], q[(i + 1) % 4], q[(i + 3) % 4]);
            pen.line(a, toward(a, next, 20.0 * k), 5.0, WHITE);
            pen.line(a, toward(a, prev, 20.0 * k), 5.0, WHITE);
            pen.disc(a, 2.5 * k, WHITE);
            let mid = [(a[0] + next[0]) / 2.0, (a[1] + next[1]) / 2.0];
            if (next[0] - a[0]).hypot(next[1] - a[1]) > 90.0 * k {
                pen.line(toward(mid, a, 11.0 * k), toward(mid, next, 11.0 * k), 5.0, WHITE);
            }
        }
    }
    for s in &ov.smart {
        pen.line(crisp(scr(s[0])), crisp(scr(s[1])), 1.0, ROSE);
    }
    for s in ov.segments.iter().take(MAX_SEGMENTS) {
        // Liseré blanc sous le trait : le cadre se voit sur une image sombre comme sur une claire.
        pen.line(crisp(scr(s[0])), crisp(scr(s[1])), 3.0, [1.0, 1.0, 1.0, 0.55]);
        pen.line(crisp(scr(s[0])), crisp(scr(s[1])), 1.0, PRUNE);
    }
    for h in &ov.handles {
        pen.disc(scr(*h), 3.0 * k, PRUNE);
    }
    for a in &ov.anchors {
        pen.square(scr(*a), 5.0 * k, PRUNE);
        pen.square(scr(*a), 3.5 * k, WHITE);
    }
    for n in &ov.knobs {
        pen.disc(scr(*n), 6.5 * k, PRUNE);
        pen.disc(scr(*n), 5.0 * k, WHITE);
        pen.disc(scr(*n), 2.0 * k, PRUNE);
    }
    if let Some(s) = ov.selected {
        pen.square(scr(s), 5.0 * k, PRUNE);
        pen.square(scr(s), 2.0 * k, LILAS);
    }
    for (c, r) in &ov.rings {
        let r = (r * vp.zoom) as f32;
        let n = ((r * 0.6) as usize).clamp(24, 160);
        let c = scr(*c);
        pen.lines(&circle(c, r + 1.0, n), true, 1.0, [0.0, 0.0, 0.0, 0.55]);
        pen.lines(&circle(c, r, n), true, 1.0, [1.0, 1.0, 1.0, 0.95]);
    }
    pen.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_overlay_makes_whole_triangles() {
        let ov = EditOverlay {
            segments: vec![[(0.0, 0.0), (10.0, 0.0)]],
            anchors: vec![(1.0, 1.0)],
            handles: vec![(2.0, 2.0)],
            selected: Some((3.0, 3.0)),
            keep: Some([(0.0, 0.0), (300.0, 0.0), (300.0, 300.0), (0.0, 300.0)]),
            thirds: vec![[(100.0, 0.0), (100.0, 300.0)]],
            smart: vec![[(5.0, 0.0), (5.0, 9.0)]],
            rings: vec![((50.0, 50.0), 20.0)],
            knobs: vec![(9.0, 9.0)],
        };
        let v = build(&ov, &Viewport::default(), (400, 400), 1.5);
        assert!(!v.is_empty() && v.len() % 3 == 0);
        assert!(v.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
        assert!(build(&EditOverlay::default(), &Viewport::default(), (400, 400), 1.0).is_empty());
    }
}
