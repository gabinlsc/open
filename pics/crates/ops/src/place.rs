//! Pose d'une image dans un document : translation, échelle, rotation, avec des bords nets et sans crénelage en
//! réduction. La source peut avoir n'importe quelle taille ; seules les tuiles touchées sont calculées.

use std::sync::Arc;

use openpics_core::placed::{Affine, IDENTITY};
use openpics_core::text::TextModel;
use openpics_core::vector::{Anchor, Path, VectorModel};
use openpics_core::{CoreError, TILE_SIZE, Tile, TileGrid, TileKey};
use rayon::prelude::*;

const TS: usize = TILE_SIZE as usize;

pub fn mul(a: &Affine, b: &Affine) -> Affine {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

pub fn translation(dx: f64, dy: f64) -> Affine {
    [[1.0, 0.0, dx], [0.0, 1.0, dy], [0.0, 0.0, 1.0]]
}

pub fn scaling(sx: f64, sy: f64) -> Affine {
    [[sx, 0.0, 0.0], [0.0, sy, 0.0], [0.0, 0.0, 1.0]]
}

/// Rotation horaire à l'écran. Les quarts de tour sont exacts : aucun flou d'arrondi.
pub fn rotation(deg: f64) -> Affine {
    let q = (deg / 90.0).round();
    let (s, c) = if (deg - q * 90.0).abs() < 1e-9 {
        match (q as i64).rem_euclid(4) {
            0 => (0.0, 1.0),
            1 => (1.0, 0.0),
            2 => (0.0, -1.0),
            _ => (-1.0, 0.0),
        }
    } else {
        deg.to_radians().sin_cos()
    };
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// `m` appliquée autour du point `(x, y)`.
pub fn about(m: &Affine, x: f64, y: f64) -> Affine {
    mul(&translation(x, y), &mul(m, &translation(-x, -y)))
}

pub fn apply(m: &Affine, p: (f64, f64)) -> (f64, f64) {
    (m[0][0] * p.0 + m[0][1] * p.1 + m[0][2], m[1][0] * p.0 + m[1][1] * p.1 + m[1][2])
}

pub fn invert(m: &Affine) -> Option<Affine> {
    let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let (a, b, c, d) = (m[1][1] / det, -m[0][1] / det, -m[1][0] / det, m[0][0] / det);
    let (x, y) = (m[0][2], m[1][2]);
    Some([[a, b, -(a * x + b * y)], [c, d, -(c * x + d * y)], [0.0, 0.0, 1.0]])
}

fn det(m: &Affine) -> f64 {
    m[0][0] * m[1][1] - m[0][1] * m[1][0]
}

/// Accès direct aux tuiles : une recherche dans la table par pixel lu coûterait l'essentiel du temps.
struct Flat<'a> {
    tiles: Vec<Option<&'a Tile>>,
    cols: usize,
    w: i64,
    h: i64,
}

impl<'a> Flat<'a> {
    fn new(g: &'a TileGrid) -> Self {
        let (cols, rows) = (g.tiles_x(), g.tiles_y());
        let tiles = (0..rows)
            .flat_map(|ty| (0..cols).map(move |tx| TileKey { tx, ty }))
            .map(|k| g.tile(k).map(|t| t.as_ref()))
            .collect();
        Flat { tiles, cols: cols as usize, w: i64::from(g.width()), h: i64::from(g.height()) }
    }

    /// Pixel le plus proche dans l'image : hors du cadre, celui du bord.
    fn clamped(&self, x: i64, y: i64) -> [u8; 4] {
        let (x, y) = (x.clamp(0, self.w - 1) as usize, y.clamp(0, self.h - 1) as usize);
        match self.tiles[(y / TS) * self.cols + x / TS] {
            None => [0; 4],
            Some(Tile::Uniform(c)) => *c,
            Some(Tile::Pixels(d)) => {
                let i = ((y % TS) * TS + x % TS) * 4;
                [d[i], d[i + 1], d[i + 2], d[i + 3]]
            }
        }
    }
}

fn collect(
    w: u32,
    h: u32,
    keys: &[TileKey],
    f: impl Fn(TileKey) -> Option<Tile> + Sync,
) -> Result<TileGrid, CoreError> {
    let built: Vec<(TileKey, Option<Tile>)> = keys.par_iter().map(|&k| (k, f(k))).collect();
    let mut out = TileGrid::new(w, h)?;
    for (k, t) in built {
        out.set_tile(k, t.filter(|t| *t != Tile::Uniform([0; 4])).map(Arc::new));
    }
    Ok(out)
}

/// Moitié de la taille, moyenne pondérée par l'alpha (un bord transparent ne ternit pas la couleur).
fn halve(src: &TileGrid) -> Result<TileGrid, CoreError> {
    let (w, h) = (src.width().div_ceil(2), src.height().div_ceil(2));
    let flat = Flat::new(src);
    let grid = TileGrid::new(w, h)?;
    let keys: Vec<TileKey> =
        (0..grid.tiles_y()).flat_map(|ty| (0..grid.tiles_x()).map(move |tx| TileKey { tx, ty })).collect();
    collect(w, h, &keys, |key| {
        let mut buf = vec![0u8; TS * TS * 4];
        let (x0, y0) = (key.tx * TILE_SIZE, key.ty * TILE_SIZE);
        for ly in 0..TILE_SIZE.min(h - y0) {
            for lx in 0..TILE_SIZE.min(w - x0) {
                let (sx, sy) = (i64::from(x0 + lx) * 2, i64::from(y0 + ly) * 2);
                let (mut rgb, mut a) = ([0u32; 3], 0u32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = flat.clamped(sx + dx, sy + dy);
                    a += u32::from(p[3]);
                    for (c, v) in rgb.iter_mut().zip(p) {
                        *c += u32::from(v) * u32::from(p[3]);
                    }
                }
                if a > 0 {
                    let i = ((ly * TILE_SIZE + lx) * 4) as usize;
                    for (o, c) in buf[i..].iter_mut().zip(rgb) {
                        *o = ((c + a / 2) / a) as u8;
                    }
                    buf[i + 3] = ((a + 2) / 4) as u8;
                }
            }
        }
        Tile::from_pixels(buf).ok()
    })
}

/// Source et ses réductions successives, calculées à la demande : pendant un glissé, elles ne le sont qu'une fois.
#[derive(Debug, Clone)]
pub struct Pyramid {
    levels: Vec<TileGrid>,
}

impl Pyramid {
    pub fn new(src: TileGrid) -> Self {
        Pyramid { levels: vec![src] }
    }

    pub fn source(&self) -> &TileGrid {
        &self.levels[0]
    }

    /// Calcule les réductions jusqu'au niveau `k` (chacune fait la moitié de la précédente).
    fn reduce(&mut self, k: usize) -> Result<(), CoreError> {
        while self.levels.len() <= k {
            let last = &self.levels[self.levels.len() - 1];
            if last.width() <= 1 && last.height() <= 1 {
                break;
            }
            let next = halve(last)?;
            self.levels.push(next);
        }
        Ok(())
    }

    /// Rend la source posée par `m` dans un calque de `w × h`.
    pub fn place(&mut self, m: &Affine, w: u32, h: u32) -> Result<TileGrid, CoreError> {
        let scale = det(m).abs().sqrt();
        let k = if scale > 0.0 && scale < 0.5 { (0.5 / scale).log2().ceil() as usize } else { 0 }.min(12);
        self.reduce(k)?;
        let k = k.min(self.levels.len() - 1);
        let f = (1u64 << k) as f64;
        render(&self.levels[k], &mul(m, &scaling(f, f)), w, h, false)
    }
}

/// Tuiles de destination touchées par le rectangle source transformé.
fn touched(m: &Affine, sw: f64, sh: f64, w: u32, h: u32) -> Vec<TileKey> {
    let c = [(0.0, 0.0), (sw, 0.0), (sw, sh), (0.0, sh)].map(|p| apply(m, p));
    let min = |f: fn(&(f64, f64)) -> f64| c.iter().map(f).fold(f64::MAX, f64::min);
    let max = |f: fn(&(f64, f64)) -> f64| c.iter().map(f).fold(f64::MIN, f64::max);
    let (x0, y0) = ((min(|p| p.0) - 1.0).max(0.0), (min(|p| p.1) - 1.0).max(0.0));
    let (x1, y1) = ((max(|p| p.0) + 1.0).min(f64::from(w)), (max(|p| p.1) + 1.0).min(f64::from(h)));
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let t = f64::from(TILE_SIZE);
    let (tx0, ty0) = ((x0 / t) as u32, (y0 / t) as u32);
    let (tx1, ty1) = (((x1 - 1e-6) / t) as u32, ((y1 - 1e-6) / t) as u32);
    (ty0..=ty1).flat_map(|ty| (tx0..=tx1).map(move |tx| TileKey { tx, ty })).collect()
}

fn is_int(v: f64) -> bool {
    (v - v.round()).abs() < 1e-6
}

/// Translation d'un nombre entier de pixels : copie de lignes, sans calcul.
fn shift(src: &TileGrid, dx: i64, dy: i64, w: u32, h: u32) -> Result<TileGrid, CoreError> {
    if dx == 0 && dy == 0 && (w, h) == (src.width(), src.height()) {
        return Ok(src.clone());
    }
    let (sw, sh) = (i64::from(src.width()), i64::from(src.height()));
    let flat = Flat::new(src);
    let keys = touched(&translation(dx as f64, dy as f64), sw as f64, sh as f64, w, h);
    collect(w, h, &keys, |key| {
        let mut buf = vec![0u8; TS * TS * 4];
        let (x0, y0) = (i64::from(key.tx * TILE_SIZE), i64::from(key.ty * TILE_SIZE));
        let (lx0, lx1) = ((dx - x0).clamp(0, TS as i64), (sw + dx - x0).min(i64::from(w) - x0).clamp(0, TS as i64));
        for ly in 0..(TS as i64).min(i64::from(h) - y0) {
            let sy = y0 + ly - dy;
            if sy < 0 || sy >= sh {
                continue;
            }
            let mut lx = lx0;
            while lx < lx1 {
                let sx = x0 + lx - dx;
                let run = (TS as i64 - sx % TS as i64).min(lx1 - lx);
                let o = (ly as usize * TS + lx as usize) * 4;
                let len = run as usize * 4;
                match flat.tiles[(sy as usize / TS) * flat.cols + sx as usize / TS] {
                    None => {}
                    Some(Tile::Uniform(c)) => buf[o..o + len].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(c)),
                    Some(Tile::Pixels(d)) => {
                        let i = ((sy as usize % TS) * TS + sx as usize % TS) * 4;
                        buf[o..o + len].copy_from_slice(&d[i..i + len]);
                    }
                }
                lx += run;
            }
        }
        Tile::from_pixels(buf).ok()
    })
}

/// Cœur du rendu. `mask` : une seule valeur par pixel, prolongée au-delà des bords au lieu de devenir transparente.
fn render(src: &TileGrid, m: &Affine, w: u32, h: u32, mask: bool) -> Result<TileGrid, CoreError> {
    let inv = invert(m).ok_or_else(|| CoreError::InvalidTransform("la transformation n'est pas inversible".into()))?;
    let (sw, sh) = (f64::from(src.width()), f64::from(src.height()));
    let unit = (m[0][0], m[0][1], m[1][0], m[1][1]) == (1.0, 0.0, 0.0, 1.0);
    let inside = m[0][2] <= 0.0 && m[1][2] <= 0.0 && m[0][2] + sw >= f64::from(w) && m[1][2] + sh >= f64::from(h);
    if unit && is_int(m[0][2]) && is_int(m[1][2]) && (!mask || inside) {
        return shift(src, m[0][2].round() as i64, m[1][2].round() as i64, w, h);
    }
    let flat = Flat::new(src);
    let keys = if mask { touched(&IDENTITY, f64::from(w), f64::from(h), w, h) } else { touched(m, sw, sh, w, h) };
    // Pixels de destination par pixel source, perpendiculairement à chaque bord : sert à lisser le contour sur
    // exactement un pixel, quelle que soit l'échelle.
    let gx = 1.0 / inv[0][0].hypot(inv[0][1]);
    let gy = 1.0 / inv[1][0].hypot(inv[1][1]);
    collect(w, h, &keys, |key| {
        let mut buf = vec![0u8; TS * TS * 4];
        let (x0, y0) = (key.tx * TILE_SIZE, key.ty * TILE_SIZE);
        for ly in 0..TILE_SIZE.min(h - y0) {
            for lx in 0..TILE_SIZE.min(w - x0) {
                let (sx, sy) = apply(&inv, (f64::from(x0 + lx) + 0.5, f64::from(y0 + ly) + 0.5));
                let edge =
                    |v: f64, max: f64, g: f64| (v * g + 0.5).clamp(0.0, 1.0) * ((max - v) * g + 0.5).clamp(0.0, 1.0);
                let cover = if mask { 1.0 } else { edge(sx, sw, gx) * edge(sy, sh, gy) } as f32;
                if cover <= 0.0 {
                    continue;
                }
                let (fx, fy) = (sx - 0.5, sy - 0.5);
                let (ix, iy) = (fx.floor(), fy.floor());
                let (tx, ty) = ((fx - ix) as f32, (fy - iy) as f32);
                let (ix, iy) = (ix as i64, iy as i64);
                let i = ((ly * TILE_SIZE + lx) * 4) as usize;
                let o = &mut buf[i..i + 4];
                // Pile sur un pixel (quart de tour, miroir, translation entière) : copie exacte.
                let near = |t: f32| !(1e-4..=1.0 - 1e-4).contains(&t);
                if near(tx) && near(ty) && cover >= 1.0 {
                    let p = flat.clamped(ix + i64::from(tx > 0.5), iy + i64::from(ty > 0.5));
                    o.copy_from_slice(&if mask { [p[0]; 4] } else { p });
                    continue;
                }
                let mut acc = [0.0f32; 4];
                for (dy, wy) in [(0, 1.0 - ty), (1, ty)] {
                    for (dx, wx) in [(0, 1.0 - tx), (1, tx)] {
                        let p = flat.clamped(ix + dx, iy + dy);
                        let k = wx * wy;
                        if mask {
                            acc[0] += f32::from(p[0]) * k;
                        } else {
                            let a = f32::from(p[3]) * k;
                            for c in 0..3 {
                                acc[c] += f32::from(p[c]) * a;
                            }
                            acc[3] += a;
                        }
                    }
                }
                if mask {
                    o.fill((acc[0] + 0.5) as u8);
                } else if acc[3] > 0.0 {
                    for c in 0..3 {
                        o[c] = (acc[c] / acc[3] + 0.5) as u8;
                    }
                    o[3] = (acc[3] * cover + 0.5) as u8;
                }
            }
        }
        Tile::from_pixels(buf).ok()
    })
}

/// Pose `src` avec `m` dans un calque de `w × h`.
pub fn place(src: &TileGrid, m: &Affine, w: u32, h: u32) -> Result<TileGrid, CoreError> {
    Pyramid::new(src.clone()).place(m, w, h)
}

/// Idem pour un masque : au-delà de ses bords, sa valeur se prolonge.
pub fn place_mask(src: &TileGrid, m: &Affine, w: u32, h: u32) -> Result<TileGrid, CoreError> {
    render(src, m, w, h, true)
}

/// Quart de tour, miroir ou translation d'un nombre entier de pixels : le résultat est une copie exacte.
pub fn is_exact(m: &Affine) -> bool {
    let unit = |v: f64| v == 0.0 || v.abs() == 1.0;
    m[..2].iter().all(|r| unit(r[0]) && unit(r[1]) && is_int(r[2])) && det(m).abs() == 1.0
}

/// Rectangle `(x0, y0, x1, y1)` (fin exclue) qui contient tout ce qui se voit ; `None` si tout est transparent.
pub fn visible_bounds(g: &TileGrid) -> Option<(u32, u32, u32, u32)> {
    bounds_of(g, 3)
}

/// Idem pour un masque, dont la valeur est le canal rouge.
pub fn mask_bounds(g: &TileGrid) -> Option<(u32, u32, u32, u32)> {
    bounds_of(g, 0)
}

/// Image réduite pour une vignette : `side` pixels au plus. Quelques points lus par pixel suffisent à cette taille, et
/// le coût ne dépend pas de celle de l'image.
pub fn thumbnail(g: &TileGrid, rect: (u32, u32, u32, u32), side: u32, mask: bool) -> Result<TileGrid, CoreError> {
    let (rw, rh) = (rect.2.saturating_sub(rect.0).max(1), rect.3.saturating_sub(rect.1).max(1));
    let k = (f64::from(side) / f64::from(rw.max(rh))).min(1.0);
    let size = |v: u32| ((f64::from(v) * k).round() as u32).max(1);
    let (w, h) = (size(rw), size(rh));
    let flat = Flat::new(g);
    let (fx, fy) = (f64::from(rw) / f64::from(w), f64::from(rh) / f64::from(h));
    let n = (fx.max(fy).ceil() as u32).clamp(1, 4);
    let rows: Vec<Vec<u8>> = (0..h)
        .into_par_iter()
        .map(|y| {
            let mut row = Vec::with_capacity(w as usize * 4);
            for x in 0..w {
                let (mut acc, mut sum) = ([0u32; 4], 0u32);
                for j in 0..n {
                    for i in 0..n {
                        let at =
                            |v: u32, s: u32, f: f64| ((f64::from(v) + (f64::from(s) + 0.5) / f64::from(n)) * f) as i64;
                        let p = flat.clamped(i64::from(rect.0) + at(x, i, fx), i64::from(rect.1) + at(y, j, fy));
                        let a = if mask { 255 } else { u32::from(p[3]) };
                        for c in 0..3 {
                            acc[c] += u32::from(p[c]) * a;
                        }
                        acc[3] += a;
                        sum += 1;
                    }
                }
                let a = acc[3].max(1);
                let c = [acc[0], acc[1], acc[2]].map(|c| ((c + a / 2) / a) as u8);
                row.extend(if mask { [c[0]; 4] } else { [c[0], c[1], c[2], ((acc[3] + sum / 2) / sum) as u8] });
            }
            row
        })
        .collect();
    TileGrid::from_rgba8(w, h, &rows.concat())
}

fn bounds_of(g: &TileGrid, channel: usize) -> Option<(u32, u32, u32, u32)> {
    let tiles: Vec<(&TileKey, &Arc<Tile>)> = g.iter().collect();
    tiles
        .par_iter()
        .filter_map(|(k, t)| {
            let (ox, oy) = (k.tx * TILE_SIZE, k.ty * TILE_SIZE);
            let (cols, rows) = (TILE_SIZE.min(g.width() - ox), TILE_SIZE.min(g.height() - oy));
            match t.as_ref() {
                Tile::Uniform(c) => (c[channel] > 0).then_some((ox, oy, ox + cols, oy + rows)),
                Tile::Pixels(d) => {
                    let mut b: Option<(u32, u32, u32, u32)> = None;
                    for y in 0..rows {
                        let row = &d[y as usize * TS * 4..(y as usize * TS + cols as usize) * 4];
                        let mut xs =
                            row.chunks_exact(4).enumerate().filter(|(_, p)| p[channel] > 0).map(|(x, _)| x as u32);
                        let Some(first) = xs.next() else { continue };
                        let last = xs.next_back().unwrap_or(first);
                        let r = (ox + first, oy + y, ox + last + 1, oy + y + 1);
                        b = Some(b.map_or(r, |b| union(b, r)));
                    }
                    b
                }
            }
        })
        .reduce_with(union)
}

fn union(a: (u32, u32, u32, u32), b: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Forme transformée : elle reste vectorielle, donc nette à toute échelle.
pub fn place_shape(v: &VectorModel, m: &Affine) -> VectorModel {
    let lin = |h: (f64, f64)| (m[0][0] * h.0 + m[0][1] * h.1, m[1][0] * h.0 + m[1][1] * h.1);
    let paths = v.paths.iter().map(|p| place_path(p, m, &lin)).collect();
    let stroke = v.stroke.map(|s| openpics_core::vector::Stroke { width: s.width * det(m).abs().sqrt() as f32, ..s });
    VectorModel { paths, stroke, ..v.clone() }.sanitized()
}

fn place_path(p: &Path, m: &Affine, lin: &impl Fn((f64, f64)) -> (f64, f64)) -> Path {
    Path {
        anchors: p
            .anchors
            .iter()
            .map(|a| Anchor { pos: apply(m, a.pos), h_in: lin(a.h_in), h_out: lin(a.h_out) })
            .collect(),
        closed: p.closed,
    }
}

/// Texte transformé, encore modifiable. `None` si la transformation l'écrase ou le retourne (il faut alors des pixels).
pub fn place_text(t: &TextModel, m: &Affine) -> Option<TextModel> {
    let (a, b, c, d) = (m[0][0], m[0][1], m[1][0], m[1][1]);
    let s = a.hypot(c);
    if (a - d).abs() > 1e-6 * s.max(1.0) || (b + c).abs() > 1e-6 * s.max(1.0) || s < 1e-6 {
        return None;
    }
    let mut out = t.clone();
    out.size = (f64::from(t.size) * s) as f32;
    out.box_width = t.box_width.map(|w| (f64::from(w) * s) as f32);
    if let Some(p) = &t.path {
        let lin = |h: (f64, f64)| (a * h.0 + b * h.1, c * h.0 + d * h.1);
        out.path = Some(place_path(p, m, &lin));
        return Some(out.sanitized());
    }
    let turn = c.atan2(a).to_degrees() as f32;
    if turn.abs() > 1e-4 {
        out.rotation = (t.rotation + turn) % 360.0;
    }
    let (w, h) = crate::text::block(t);
    let mid = apply(m, (f64::from(t.origin.0 + w / 2.0), f64::from(t.origin.1 + h / 2.0)));
    let (w2, h2) = if s == 1.0 { (w, h) } else { crate::text::block(&out) };
    out.origin = (mid.0 as f32 - w2 / 2.0, mid.1 as f32 - h2 / 2.0);
    Some(out.sanitized())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> TileGrid {
        let rgba: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
        TileGrid::from_rgba8(w, h, &rgba).unwrap()
    }

    fn photo(w: u32, h: u32) -> TileGrid {
        grid(w, h, |x, y| [(x % 251) as u8, (y % 241) as u8, ((x * 7 + y * 3) % 256) as u8, 255])
    }

    #[test]
    fn whole_pixel_moves_and_quarter_turns_are_exact() {
        let src = photo(600, 300);
        assert_eq!(place(&src, &IDENTITY, 600, 300).unwrap(), src);
        let moved = place(&src, &translation(-37.0, 300.0), 700, 900).unwrap();
        for (x, y) in [(0, 0), (100, 10), (550, 299)] {
            assert_eq!(moved.get_pixel(x, y + 300), src.get_pixel(x + 37, y));
        }
        assert_eq!(moved.get_pixel(563, 300), [0; 4], "rien au-delà du bord droit");
        assert_eq!(moved.get_pixel(5, 299), [0; 4]);
        // Quart de tour horaire : (x, y) → (h − 1 − y, x).
        let m = mul(&translation(300.0, 0.0), &rotation(90.0));
        let turned = place(&src, &m, 300, 600).unwrap();
        for (x, y) in [(0, 0), (599, 0), (0, 299), (333, 257), (599, 299)] {
            assert_eq!(turned.get_pixel(299 - y, x), src.get_pixel(x, y), "({x},{y})");
        }
        // Quatre quarts de tour redonnent l'image.
        let mut g = src.clone();
        for _ in 0..4 {
            let (w, h) = (g.width(), g.height());
            g = place(&g, &mul(&translation(f64::from(h), 0.0), &rotation(90.0)), h, w).unwrap();
        }
        assert_eq!(g.to_rgba8(), src.to_rgba8());
    }

    #[test]
    fn enlarging_keeps_opaque_edges_opaque() {
        let g = place(&grid(10, 10, |_, _| [200, 10, 20, 255]), &scaling(40.0, 40.0), 400, 400).unwrap();
        for (x, y) in [(0, 0), (399, 0), (0, 399), (200, 200)] {
            assert_eq!(g.get_pixel(x, y), [200, 10, 20, 255], "un agrandissement ne doit pas rendre le bord flou");
        }
        let half = place(&grid(10, 10, |_, _| [9, 9, 9, 255]), &translation(0.5, 0.0), 12, 10).unwrap();
        assert!((i32::from(half.get_pixel(0, 5)[3]) - 128).abs() <= 1, "bord à mi-pixel : à moitié couvert");
    }

    #[test]
    fn shrinking_averages_instead_of_skipping_pixels() {
        let fine = grid(512, 512, |x, y| if (x + y) % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] });
        let g = place(&fine, &scaling(0.11, 0.11), 60, 60).unwrap();
        for (x, y) in [(10, 10), (30, 21), (50, 50)] {
            let v = i32::from(g.get_pixel(x, y)[0]);
            assert!((v - 127).abs() < 12, "un damier fin réduit donne du gris : {v}");
        }
    }

    #[test]
    fn rotation_smooths_the_outline_and_there_and_back_is_faithful() {
        let src = photo(200, 200);
        let m = about(&rotation(30.0), 100.0, 100.0);
        let g = place(&src, &m, 200, 200).unwrap();
        assert_eq!(g.get_pixel(100, 100)[3], 255);
        let partial = (0..200).flat_map(|y| (0..200).map(move |x| (x, y))).filter(|&(x, y)| {
            let a = g.get_pixel(x, y)[3];
            a > 0 && a < 255
        });
        assert!(partial.count() > 60, "le contour est lissé");
        assert!(place(&src, &scaling(0.0, 1.0), 10, 10).is_err());
    }

    #[test]
    fn masks_extend_past_their_edges() {
        let m = grid(20, 20, |x, _| if x < 10 { [0; 4] } else { [255; 4] });
        let g = place_mask(&m, &translation(5.0, 0.0), 40, 20).unwrap();
        assert_eq!((g.get_pixel(2, 5)[0], g.get_pixel(14, 5)[0]), (0, 0));
        assert_eq!((g.get_pixel(15, 5)[0], g.get_pixel(39, 19)[0]), (255, 255), "prolongé à droite");
    }

    #[test]
    fn bounds_cover_exactly_what_is_visible() {
        let g = grid(
            700,
            600,
            |x, y| if (300..=520).contains(&x) && (12..80).contains(&y) { [1, 2, 3, 9] } else { [0; 4] },
        );
        assert_eq!(visible_bounds(&g), Some((300, 12, 521, 80)));
        assert_eq!(visible_bounds(&TileGrid::new(9, 9).unwrap()), None);
        assert_eq!(visible_bounds(&grid(300, 10, |_, _| [255; 4])), Some((0, 0, 300, 10)));
    }

    #[test]
    fn thumbnails_keep_proportions_and_colours() {
        let g = photo(1200, 600);
        let t = thumbnail(&g, (0, 0, 1200, 600), 100, false).unwrap();
        assert_eq!((t.width(), t.height()), (100, 50));
        assert_eq!(t.get_pixel(50, 25)[3], 255);
        let dot = grid(10, 10, |x, y| if (x, y) == (5, 5) { [9, 8, 7, 255] } else { [0; 4] });
        assert_eq!(thumbnail(&dot, (5, 5, 6, 6), 100, false).unwrap().get_pixel(0, 0), [9, 8, 7, 255]);
        let half = grid(8, 8, |x, _| if x < 4 { [255; 4] } else { [0; 4] });
        let m = thumbnail(&half, (0, 0, 8, 8), 1, true).unwrap().get_pixel(0, 0)[0];
        assert!(m.abs_diff(127) <= 1, "un masque se moyenne : {m}");
    }

    #[test]
    fn exact_matrices_are_recognised() {
        assert!(is_exact(&mul(&translation(4.0, -3.0), &rotation(270.0))) && is_exact(&scaling(-1.0, 1.0)));
        assert!(!is_exact(&translation(0.5, 0.0)) && !is_exact(&rotation(10.0)) && !is_exact(&scaling(2.0, 2.0)));
    }

    #[test]
    fn shapes_and_text_stay_editable() {
        let v = VectorModel {
            paths: vec![Path::rect(0.0, 0.0, 10.0, 20.0)],
            stroke: Some(openpics_core::vector::Stroke { color: [0; 4], width: 2.0, round_caps: false }),
            ..Default::default()
        };
        let out = place_shape(&v, &mul(&translation(5.0, 0.0), &scaling(3.0, 3.0)));
        assert_eq!(out.bounds(), Some((5.0, 0.0, 35.0, 60.0)));
        assert_eq!(out.stroke.unwrap().width, 6.0);
        let t = TextModel { origin: (10.0, 10.0), size: 20.0, box_width: Some(100.0), ..Default::default() };
        let big = place_text(&t, &scaling(2.0, 2.0)).unwrap();
        assert_eq!((big.size, big.box_width), (40.0, Some(200.0)));
        let turned = place_text(&t, &about(&rotation(90.0), 60.0, 20.0)).unwrap();
        assert!((turned.rotation - 90.0).abs() < 1e-3 && turned.size == 20.0);
        assert!(place_text(&t, &scaling(2.0, 1.0)).is_none(), "étiré : plus un texte");
        assert!(place_text(&t, &scaling(-1.0, 1.0)).is_none(), "retourné : plus un texte");
    }
}
