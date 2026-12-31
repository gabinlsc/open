//! Trouver le sujet d'une photo avec un petit réseau livré dans le logiciel : U²-Net « p » (Qin et al., 2020,
//! Apache-2.0, voir `models/LISEZMOI.md`), 1,1 million de poids en demi-précision, 2,3 Mo.
//!
//! Le calcul tient en cinq opérations (convolution, redressement, réduction, agrandissement, concaténation) : elles
//! sont écrites ici plutôt que confiées à un moteur d'inférence complet. Rien à télécharger, rien à installer.
//!
//! Le réseau voit l'image en 320 × 320. Un filtre guidé recale ensuite son contour sur celui de la vraie image.

use openpics_core::TileGrid;
use openpics_ops::resize::resample;
use rayon::prelude::*;

use crate::catalog::AiError;

static WEIGHTS: &[u8] = include_bytes!("../models/u2netp.f16");
/// Côté de l'image vue par le réseau.
const SIDE: usize = 320;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// Une carte par canal, à la suite.
#[derive(Clone)]
struct Maps {
    ch: usize,
    w: usize,
    h: usize,
    v: Vec<f32>,
}

/// Les poids, consommés dans l'ordre du réseau.
struct Weights<'a>(&'a [u8]);

fn half(b: [u8; 2]) -> f32 {
    let h = u32::from(u16::from_le_bytes(b));
    let (sign, exp, man) = ((h & 0x8000) << 16, (h >> 10) & 31, h & 0x3FF);
    if exp == 0 {
        let v = man as f32 * 2f32.powi(-24);
        return if sign == 0 { v } else { -v };
    }
    f32::from_bits(sign | ((exp + 112) << 23) | (man << 13))
}

impl Weights<'_> {
    fn take(&mut self, n: usize) -> Vec<f32> {
        let (a, rest) = self.0.split_at((n * 2).min(self.0.len()));
        self.0 = rest;
        a.chunks_exact(2).map(|b| half([b[0], b[1]])).collect()
    }

    /// Convolution `k`×`k` (1 ou 3), espacée de `gap`, de même taille en sortie.
    fn conv(&mut self, x: &Maps, out: usize, k: usize, gap: usize) -> Maps {
        let (kernel, bias) = (self.take(out * x.ch * k * k), self.take(out));
        let (w, h) = (x.w, x.h);
        let mut v = vec![0f32; out * w * h];
        // Bordure de zéros à gauche et à droite : les neuf lectures d'une ligne ne sortent jamais du tableau.
        let pad = if k == 3 { gap } else { 0 };
        let stride = w + 2 * pad;
        let mut padded = vec![0f32; x.ch * h * stride];
        padded.par_chunks_mut(stride).zip(x.v.par_chunks(w)).for_each(|(d, s)| d[pad..pad + w].copy_from_slice(s));
        let zeros = vec![0f32; stride];
        v.par_chunks_mut(w * h).enumerate().for_each(|(o, plane)| {
            let ks = &kernel[o * x.ch * k * k..(o + 1) * x.ch * k * k];
            for (y, line) in plane.chunks_exact_mut(w).enumerate() {
                line.fill(bias[o]);
                for (c, kc) in ks.chunks_exact(k * k).enumerate() {
                    let row = |y: Option<usize>| match y {
                        Some(y) if y < h => &padded[(c * h + y) * stride..][..stride],
                        _ => &zeros[..],
                    };
                    if k == 1 {
                        for (d, s) in line.iter_mut().zip(row(Some(y))) {
                            *d += s * kc[0];
                        }
                        continue;
                    }
                    for (r, kr) in [y.checked_sub(gap), Some(y), Some(y + gap)].into_iter().zip(kc.chunks_exact(3)) {
                        let r = row(r);
                        let (a, b, e) = (&r[..w], &r[gap..gap + w], &r[2 * gap..2 * gap + w]);
                        for (((d, a), b), e) in line.iter_mut().zip(a).zip(b).zip(e) {
                            *d += a * kr[0] + b * kr[1] + e * kr[2];
                        }
                    }
                }
            }
        });
        Maps { ch: out, w, h, v }
    }

    /// Convolution 3×3 suivie d'un redressement (le négatif devient zéro).
    fn layer(&mut self, x: &Maps, out: usize, gap: usize) -> Maps {
        let mut m = self.conv(x, out, 3, gap);
        m.v.par_iter_mut().for_each(|v| *v = v.max(0.0));
        m
    }

    /// Bloc en U : `depth` étages, réduits de moitié à chaque fois sauf les deux derniers.
    fn block(&mut self, x: &Maps, depth: usize, mid: usize, out: usize) -> Maps {
        let input = self.layer(x, out, 1);
        let mut stages = vec![self.layer(&input, mid, 1)];
        for _ in 2..depth {
            let half = pool(&stages[stages.len() - 1]);
            stages.push(self.layer(&half, mid, 1));
        }
        let mut up = self.layer(&stages[stages.len() - 1], mid, 2);
        for i in (0..stages.len()).rev() {
            let both = join(&[&grow(&up, stages[i].w, stages[i].h), &stages[i]]);
            up = self.layer(&both, if i == 0 { out } else { mid }, 1);
        }
        add(up, &input)
    }

    /// Bloc sans réduction, pour les étages déjà tout petits : on espace les lectures à la place.
    fn flat_block(&mut self, x: &Maps, mid: usize, out: usize) -> Maps {
        let input = self.layer(x, out, 1);
        let a = self.layer(&input, mid, 1);
        let b = self.layer(&a, mid, 2);
        let c = self.layer(&b, mid, 4);
        let d = self.layer(&c, mid, 8);
        let c = self.layer(&join(&[&d, &c]), mid, 4);
        let b = self.layer(&join(&[&c, &b]), mid, 2);
        let a = self.layer(&join(&[&b, &a]), out, 1);
        add(a, &input)
    }
}

fn add(mut a: Maps, b: &Maps) -> Maps {
    a.v.iter_mut().zip(&b.v).for_each(|(a, b)| *a += b);
    a
}

fn join(all: &[&Maps]) -> Maps {
    let mut v = Vec::with_capacity(all.iter().map(|m| m.v.len()).sum());
    all.iter().for_each(|m| v.extend_from_slice(&m.v));
    Maps { ch: all.iter().map(|m| m.ch).sum(), w: all[0].w, h: all[0].h, v }
}

/// Moitié de la taille, en gardant le maximum de chaque carré de quatre.
fn pool(x: &Maps) -> Maps {
    let (w, h) = (x.w / 2, x.h / 2);
    let mut v = vec![0f32; x.ch * w * h];
    v.par_chunks_mut(w * h).zip(x.v.par_chunks(x.w * x.h)).for_each(|(d, s)| {
        for (i, d) in d.iter_mut().enumerate() {
            let p = (i / w * 2) * x.w + i % w * 2;
            *d = s[p].max(s[p + 1]).max(s[p + x.w]).max(s[p + x.w + 1]);
        }
    });
    Maps { ch: x.ch, w, h, v }
}

/// Positions lues et poids pour agrandir `from` valeurs à `to`, centres des pixels alignés.
fn steps(from: usize, to: usize) -> Vec<(usize, usize, f32)> {
    (0..to)
        .map(|i| {
            let p = ((i as f32 + 0.5) * from as f32 / to as f32 - 0.5).clamp(0.0, (from - 1) as f32);
            (p as usize, (p as usize + 1).min(from - 1), p.fract())
        })
        .collect()
}

fn grow(x: &Maps, w: usize, h: usize) -> Maps {
    if (x.w, x.h) == (w, h) {
        return x.clone();
    }
    let (xs, ys) = (steps(x.w, w), steps(x.h, h));
    let mut v = vec![0f32; x.ch * w * h];
    v.par_chunks_mut(w * h).zip(x.v.par_chunks(x.w * x.h)).for_each(|(d, s)| {
        for (line, &(y0, y1, fy)) in d.chunks_exact_mut(w).zip(&ys) {
            let (a, b) = (&s[y0 * x.w..][..x.w], &s[y1 * x.w..][..x.w]);
            for (d, &(x0, x1, fx)) in line.iter_mut().zip(&xs) {
                let top = a[x0] + (a[x1] - a[x0]) * fx;
                let low = b[x0] + (b[x1] - b[x0]) * fx;
                *d = top + (low - top) * fy;
            }
        }
    });
    Maps { ch: x.ch, w, h, v }
}

/// Le réseau entier : trois cartes de couleur en entrée, une probabilité « sujet » par pixel en sortie.
fn network(x: &Maps) -> Vec<f32> {
    let mut n = Weights(WEIGHTS);
    let a = n.block(x, 7, 16, 64);
    let b = n.block(&pool(&a), 6, 16, 64);
    let c = n.block(&pool(&b), 5, 16, 64);
    let d = n.block(&pool(&c), 4, 16, 64);
    let e = n.flat_block(&pool(&d), 16, 64);
    let f = n.flat_block(&pool(&e), 16, 64);
    let e = n.flat_block(&join(&[&grow(&f, e.w, e.h), &e]), 16, 64);
    let d = n.block(&join(&[&grow(&e, d.w, d.h), &d]), 4, 16, 64);
    let c = n.block(&join(&[&grow(&d, c.w, c.h), &c]), 5, 16, 64);
    let b = n.block(&join(&[&grow(&c, b.w, b.h), &b]), 6, 16, 64);
    let a = n.block(&join(&[&grow(&b, a.w, a.h), &a]), 7, 16, 64);
    let sides: Vec<Maps> = [&a, &b, &c, &d, &e, &f].map(|m| grow(&n.conv(m, 1, 3, 1), x.w, x.h)).into();
    let all = n.conv(&join(&sides.iter().collect::<Vec<_>>()), 1, 1, 1);
    debug_assert!(n.0.is_empty(), "tous les poids ont servi");
    all.v.into_iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()
}

/// Couleurs 0..1 d'une image, la transparence vue comme du blanc.
fn planes(g: &TileGrid) -> [Vec<f32>; 3] {
    let px = g.to_rgba8();
    [0, 1, 2].map(|c| {
        px.par_chunks_exact(4)
            .map(|p| {
                let a = f32::from(p[3]) / 255.0;
                f32::from(p[c]) / 255.0 * a + 1.0 - a
            })
            .collect()
    })
}

/// Moyenne sur un carré de rayon `r`, en temps constant par pixel.
fn mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let line = |s: &[f32], d: &mut [f32]| {
        let n = s.len();
        let mut sum: f64 = s[..r.min(n)].iter().map(|v| f64::from(*v)).sum();
        for i in 0..n {
            if i + r < n {
                sum += f64::from(s[i + r]);
            }
            if i > r {
                sum -= f64::from(s[i - r - 1]);
            }
            let count = (i + r).min(n - 1) - i.saturating_sub(r) + 1;
            d[i] = (sum / count as f64) as f32;
        }
    };
    let turn = |v: &[f32], w: usize, h: usize| {
        let mut t = vec![0f32; w * h];
        t.par_chunks_mut(h).enumerate().for_each(|(x, col)| {
            for (y, d) in col.iter_mut().enumerate() {
                *d = v[y * w + x];
            }
        });
        t
    };
    let pass = |v: &[f32], w: usize| {
        let mut d = vec![0f32; v.len()];
        d.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(d, s)| line(s, d));
        d
    };
    let rows = turn(&pass(v, w), w, h);
    turn(&pass(&rows, h), h, w)
}

/// Filtre guidé en couleurs (He et al.) : autour de chaque pixel, le masque s'écrit `a · couleur + b`. Rend `a` et `b`,
/// qui varient doucement et peuvent donc être calculés en petit puis appliqués à l'image entière.
fn guide(rgb: &[Vec<f32>; 3], mask: &[f32], w: usize, h: usize, r: usize, eps: f32) -> [Vec<f32>; 4] {
    let times = |a: &[f32], b: &[f32]| a.par_iter().zip(b).map(|(a, b)| a * b).collect::<Vec<f32>>();
    let m = |v: &[f32]| mean(v, w, h, r);
    let mi = [m(&rgb[0]), m(&rgb[1]), m(&rgb[2])];
    let mp = m(mask);
    let cov = [0, 1, 2].map(|c| m(&times(&rgb[c], mask)));
    let pairs = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)].map(|(a, b)| m(&times(&rgb[a], &rgb[b])));
    let solved: Vec<[f32; 4]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let u = [mi[0][i], mi[1][i], mi[2][i]];
            let c = [0, 1, 2].map(|k| cov[k][i] - u[k] * mp[i]);
            let (rr, rg, rb) = (pairs[0][i] - u[0] * u[0] + eps, pairs[1][i] - u[0] * u[1], pairs[2][i] - u[0] * u[2]);
            let (gg, gb, bb) =
                (pairs[3][i] - u[1] * u[1] + eps, pairs[4][i] - u[1] * u[2], pairs[5][i] - u[2] * u[2] + eps);
            let (i0, i1, i2) = (gg * bb - gb * gb, gb * rb - rg * bb, rg * gb - gg * rb);
            let (i3, i4, i5) = (rr * bb - rb * rb, rb * rg - rr * gb, rr * gg - rg * rg);
            let det = (rr * i0 + rg * i1 + rb * i2).max(1e-12);
            let a = [
                (i0 * c[0] + i1 * c[1] + i2 * c[2]) / det,
                (i1 * c[0] + i3 * c[1] + i4 * c[2]) / det,
                (i2 * c[0] + i4 * c[1] + i5 * c[2]) / det,
            ];
            [a[0], a[1], a[2], mp[i] - a[0] * u[0] - a[1] * u[1] - a[2] * u[2]]
        })
        .collect();
    [0, 1, 2, 3].map(|k| m(&solved.iter().map(|s| s[k]).collect::<Vec<f32>>()))
}

fn smooth(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Masque du sujet (255 = sujet), à la taille de l'image. `None` si rien ne se détache vraiment.
pub fn find(src: &TileGrid) -> Result<Option<TileGrid>, AiError> {
    /// Côté de l'image où le contour est recalé.
    const FINE: u32 = 1024;
    let (w, h) = (src.width(), src.height());
    let mut seen = planes(&resample(src, SIDE as u32, SIDE as u32)?);
    let max = seen.iter().flatten().fold(1e-3f32, |a, b| a.max(*b));
    for ((c, m), s) in seen.iter_mut().zip(MEAN).zip(STD) {
        c.iter_mut().for_each(|v| *v = (*v / max - m) / s);
    }
    let raw = network(&Maps { ch: 3, w: SIDE, h: SIDE, v: seen.concat() });
    let top = raw.iter().fold(0f32, |a, b| a.max(*b));
    let area = raw.iter().filter(|v| **v > 0.5).count() as f32 / raw.len() as f32;
    if top < 0.6 || area < 0.002 {
        return Ok(None);
    }
    let scale = (f64::from(FINE) / f64::from(w.max(h))).min(1.0);
    let small = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    let (sw, sh) = (small(w) as usize, small(h) as usize);
    let guide_px = if scale < 1.0 { planes(&resample(src, sw as u32, sh as u32)?) } else { planes(src) };
    let coarse = grow(&Maps { ch: 1, w: SIDE, h: SIDE, v: raw }, sw, sh);
    // Rayon : à peu près l'imprécision du réseau, soit deux de ses pixels.
    let r = (sw.max(sh) * 5 / (2 * SIDE)).max(2);
    let coef = guide(&guide_px, &coarse.v, sw, sh, r, 1e-4);
    let all = grow(&Maps { ch: 5, w: sw, h: sh, v: [coef.concat(), coarse.v].concat() }, w as usize, h as usize);
    let full = planes(src);
    let n = (w * h) as usize;
    let mut rgba = vec![0u8; n * 4];
    rgba.par_chunks_exact_mut(4).enumerate().for_each(|(i, d)| {
        let [r, g, b, k, near] = [0, 1, 2, 3, 4].map(|c| all.v[c * n + i]);
        let v = r * full[0][i] + g * full[1][i] + b * full[2][i] + k;
        // Loin du contour, le réseau a raison ; près de lui, c'est la photo.
        let v = smooth(0.12, 0.88, v) * smooth(0.01, 0.12, near);
        let v = v.max(smooth(0.93, 0.99, near));
        d.fill((v * 255.0 + 0.5) as u8);
    });
    Ok(Some(TileGrid::from_rgba8(w, h, &rgba)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Disque orangé sur un ciel bleu, en 320 × 320.
    fn picture() -> TileGrid {
        let mut px = Vec::with_capacity(SIDE * SIDE * 4);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let (dx, dy) = (x as f32 - 170.0, y as f32 - 150.0);
                let c = if dx * dx + dy * dy < 4900.0 {
                    [235, 140, 40, 255]
                } else {
                    [(60.0 + x as f32 * 0.1) as u8, (90.0 + y as f32 * 0.2) as u8, 170, 255]
                };
                px.extend_from_slice(&c);
            }
        }
        TileGrid::from_rgba8(SIDE as u32, SIDE as u32, &px).unwrap()
    }

    #[test]
    fn half_precision_is_read_exactly() {
        for (bits, v) in
            [(0x3C00u16, 1.0), (0xC000, -2.0), (0x3555, 0.333_251_95), (0x0001, 5.960_464_5e-8), (0x8000, 0.0)]
        {
            assert_eq!(half(bits.to_le_bytes()), v, "{bits:#x}");
        }
    }

    /// Valeurs de référence : le fichier d'origine exécuté par ONNX Runtime 1.x sur la même image.
    #[test]
    fn the_network_agrees_with_onnx_runtime() {
        let mut seen = planes(&picture());
        for ((c, m), s) in seen.iter_mut().zip(MEAN).zip(STD) {
            c.iter_mut().for_each(|v| *v = (*v * 255.0 / 235.0 - m) / s);
        }
        let out = network(&Maps { ch: 3, w: SIDE, h: SIDE, v: seen.concat() });
        for (x, y, want) in [
            (170, 150, 1.0),
            (170, 85, 0.9998),
            (105, 150, 0.9997),
            (170, 215, 0.9999),
            (95, 150, 0.0003),
            (20, 20, 0.0),
            (300, 300, 0.0),
            (235, 150, 0.9999),
            (245, 150, 0.0001),
            (120, 110, 0.9999),
        ] {
            let got = out[y * SIDE + x];
            assert!((got - want).abs() < 0.002, "({x}, {y}) : {got} au lieu de {want}");
        }
    }

    #[test]
    fn the_subject_is_cut_on_its_real_edge_at_any_size() {
        for (w, h) in [(320, 320), (900, 600), (1500, 1300)] {
            let big = resample(&picture(), w, h).unwrap();
            let mask = find(&big).unwrap().unwrap();
            assert_eq!((mask.width(), mask.height()), (w, h));
            let at = |x: f32, y: f32| mask.get_pixel((x * w as f32) as u32, (y * h as f32) as u32)[0];
            assert!(at(170.0 / 320.0, 150.0 / 320.0) > 250, "le centre est gardé");
            assert_eq!(at(0.05, 0.05), 0, "le ciel est effacé");
            // Bord droit du disque : x = 240 / 320.
            assert!(at(236.0 / 320.0, 150.0 / 320.0) > 200 && at(244.0 / 320.0, 150.0 / 320.0) < 40, "contour net");
        }
    }

    #[test]
    fn an_empty_picture_has_no_subject() {
        let flat = TileGrid::from_rgba8(64, 64, &[200u8; 64 * 64 * 4]).unwrap();
        assert!(find(&flat).unwrap().is_none());
    }
}
