//! Des images décodées à la carte graphique, dans notre espace de couleur.

use std::sync::Arc;

use half::f16;
use openvids_core::{ColorSpace, Effect, Id, Time};
use openvids_media::{Frame, Matrix, Still};

use crate::device::{Gpu, Mix, Pass, Tex, WORK};

#[derive(Clone)]
pub enum Pixels {
    Frame(Arc<Frame>),
    Still(Arc<Still>),
}

/// Une image d'un média, prête à être posée.
#[derive(Clone)]
pub struct Source {
    pub pixels: Pixels,
    /// Taille affichée : rotation et pixels non carrés compris.
    pub width: u32,
    pub height: u32,
    /// Quarts de tour, dans le sens des aiguilles d'une montre.
    pub turns: u8,
    /// Réglage imposé à la place de ce que dit le fichier.
    pub color: Option<ColorSpace>,
}

/// Correction d'un tremblement : décalage en part de l'image, angle en radians, agrandissement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub zoom: f64,
}

/// D'où viennent les images. `None` : pas encore prête, ou introuvable ; le reste se dessine sans elle.
pub trait Images {
    fn image(&self, media: Id, t: Time) -> Option<Source>;
    /// Correction du tremblement de `media` à l'instant `t` ; `u` est le temps du clip, pour les réglages.
    fn motion(&self, _media: Id, _effect: &Effect, _t: Time, _u: Time) -> Option<Motion> {
        None
    }
}

/// Textures d'une image décodée.
pub struct Uploaded {
    key: usize,
    /// Garde l'image en vie : son adresse ne peut pas resservir pour une autre.
    _keep: Pixels,
    planes: Vec<Arc<Tex>>,
    used: u64,
    bytes: usize,
}

#[derive(Default)]
pub struct Uploads {
    list: Vec<Uploaded>,
    clock: u64,
}

/// Images gardées sur la carte : de quoi régler un effet à l'arrêt sans rien renvoyer.
const KEEP: usize = 200 << 20;

fn address(p: &Pixels) -> usize {
    match p {
        Pixels::Frame(f) => Arc::as_ptr(f) as usize,
        Pixels::Still(s) => Arc::as_ptr(s) as usize,
    }
}

impl Uploads {
    fn get(&mut self, gpu: &mut Gpu, p: &Pixels) -> Vec<Arc<Tex>> {
        self.clock += 1;
        let key = address(p);
        if let Some(u) = self.list.iter_mut().find(|u| u.key == key) {
            u.used = self.clock;
            return u.planes.clone();
        }
        let (planes, bytes) = upload(gpu, p);
        self.list.push(Uploaded { key, _keep: p.clone(), planes: planes.clone(), used: self.clock, bytes });
        while self.list.len() > 1 && self.list.iter().map(|u| u.bytes).sum::<usize>() > KEEP {
            let Some(i) = self.list.iter().enumerate().min_by_key(|(_, u)| u.used).map(|(i, _)| i) else { break };
            self.list.swap_remove(i);
        }
        planes
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

fn upload(gpu: &mut Gpu, p: &Pixels) -> (Vec<Arc<Tex>>, usize) {
    use openvids_media::Pixels as P;
    use wgpu::TextureFormat as F;
    match p {
        Pixels::Still(s) => {
            let mut own;
            let data = if s.alpha {
                own = s.rgba.clone();
                for px in own.chunks_exact_mut(4) {
                    if let [r, g, b, a] = px {
                        let k = u16::from(*a);
                        [r, g, b].into_iter().for_each(|c| *c = ((u16::from(*c) * k + 127) / 255) as u8);
                    }
                }
                &own
            } else {
                &s.rgba
            };
            (vec![gpu.upload(s.width, s.height, F::Rgba8Unorm, data, s.width * 4)], data.len())
        }
        Pixels::Frame(f) => {
            let formats: &[F] = match f.pixels {
                P::Planar8 { .. } => &[F::R8Unorm; 3],
                P::Planar16 { .. } => &[F::Rg8Unorm; 3],
                P::Nv12 => &[F::R8Unorm, F::Rg8Unorm],
                P::P010 => &[F::Rg8Unorm, F::Rgba8Unorm],
                P::Rgba8 | P::Rgba16 => &[],
            };
            let planes = f.planes();
            if formats.is_empty() {
                let Some(p) = planes.first() else { return (vec![], 0) };
                let wide = f.pixels == P::Rgba16;
                let mut out: Vec<f16> = Vec::with_capacity(p.width as usize * p.height as usize * 4);
                let mut push =
                    |c: [f32; 4]| out.extend([c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]].map(f16::from_f32));
                for line in p.data.chunks(p.stride as usize) {
                    if wide {
                        for px in line.chunks_exact(8).take(p.width as usize) {
                            let v = |i: usize| {
                                let b = px.get(i * 2..i * 2 + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
                                f32::from(b) / 65535.0
                            };
                            push([v(0), v(1), v(2), v(3)]);
                        }
                    } else {
                        for px in line.chunks_exact(4).take(p.width as usize) {
                            let v = |i: usize| f32::from(px.get(i).copied().unwrap_or(0)) / 255.0;
                            push([v(0), v(1), v(2), v(3)]);
                        }
                    }
                }
                let bytes = out.len() * 2;
                return (vec![gpu.upload(p.width, p.height, WORK, bytemuck::cast_slice(&out), p.width * 8)], bytes);
            }
            let list = planes.iter().zip(formats).map(|(p, &f)| gpu.upload(p.width, p.height, f, p.data, p.stride));
            (list.collect(), f.bytes())
        }
    }
}

/// Coefficients du rouge et du bleu dans la lumière.
fn weights(m: Matrix) -> (f64, f64) {
    match m {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt2020 => (0.2627, 0.0593),
        _ => (0.2126, 0.0722),
    }
}

/// Image d'un média dans notre espace, pas plus fine que nécessaire : `need` est la largeur affichée.
pub fn convert(gpu: &mut Gpu, uploads: &mut Uploads, s: &Source, need: f64) -> Option<Arc<Tex>> {
    let planes = uploads.get(gpu, &s.pixels);
    let first = planes.first()?.clone();
    // Réduire de moitié en moitié, tant qu'il reste au moins un pixel par pixel affiché.
    let mut k = 1u32;
    while k < 16 && f64::from(s.width / (k * 2)) >= need.max(1.0) && s.width / (k * 2) >= 16 && s.height / (k * 2) >= 16
    {
        k *= 2;
    }
    let max = gpu.max_side();
    while s.width / k > max || s.height / k > max {
        k *= 2;
    }
    let (w, h) = (s.width.div_ceil(k), s.height.div_ceil(k));
    let to = gpu.work(w, h);
    let taps = (k / 2).max(1) as f32;
    let spread = if k > 1 { [1.0 / w as f32, 1.0 / h as f32] } else { [0.0; 2] };
    let mut v = [0f32; 28];
    let mut set = |row: usize, vals: [f32; 4]| {
        if let Some(d) = v.get_mut(row * 4..row * 4 + 4) {
            d.copy_from_slice(&vals);
        }
    };
    set(0, [spread[0], spread[1], taps, f32::from(s.turns % 4)]);
    let color = match &s.pixels {
        Pixels::Frame(f) => s.color.unwrap_or(f.color),
        Pixels::Still(_) => ColorSpace::Rec709,
    };
    let space = match color {
        ColorSpace::Rec709 | ColorSpace::Rec601 => 0.0,
        ColorSpace::Rec2020 => 1.0,
        ColorSpace::Hlg => 2.0,
        ColorSpace::Pq => 3.0,
    };
    let mut shader = "fs_rgb";
    let (mut woven, mut deep) = (0.0, 0.0);
    if let Pixels::Frame(f) = &s.pixels {
        use openvids_media::Pixels as P;
        // (bits, décalage des bits, sous-échantillonnage, entrelacé)
        let shape = match f.pixels {
            P::Planar8 { cx, cy } => Some((8u32, 0u32, cx, cy, false)),
            P::Planar16 { cx, cy, bits } => Some((u32::from(bits), 0, cx, cy, false)),
            P::Nv12 => Some((8, 0, 1, 1, true)),
            P::P010 => Some((10, 6, 1, 1, true)),
            P::Rgba8 | P::Rgba16 => None,
        };
        if let Some((bits, shift, cx, cy, interleaved)) = shape {
            shader = "fs_yuv";
            woven = f32::from(u8::from(interleaved));
            deep = f32::from(u8::from(bits > 8));
            let c = planes.get(1)?;
            // La couleur est calée à gauche horizontalement, au milieu verticalement : c'est la règle du H.264.
            let (sx, sy) = (f64::from(1u32 << cx), f64::from(1u32 << cy));
            let ax = f64::from(first.width) / sx / f64::from(c.width);
            let bx = if cx > 0 { (0.5 - 0.5 / sx) / f64::from(c.width) } else { 0.0 };
            let ay = f64::from(first.height) / sy / f64::from(c.height);
            set(1, [ax as f32, bx as f32, ay as f32, 0.0]);
            // De l'octet au niveau, puis du niveau au signal.
            let unit = 255.0 / f64::from(1u32 << shift);
            let step = f64::from(1u32 << (bits - 8));
            let (ys, y0, cs) = if f.full {
                let top = f64::from((1u32 << bits) - 1);
                (1.0 / top, 0.0, 1.0 / top)
            } else {
                (1.0 / (219.0 * step), 16.0 / 219.0, 1.0 / (224.0 * step))
            };
            let high = if bits > 8 { 256.0 } else { 0.0 };
            set(2, [unit * ys, unit * high * ys, unit * cs, unit * high * cs].map(|v| v as f32));
            let mid = 128.0 * step * cs;
            let m = match s.color {
                None => f.matrix,
                Some(ColorSpace::Rec709) => Matrix::Bt709,
                Some(ColorSpace::Rec601) => Matrix::Bt601,
                Some(_) => Matrix::Bt2020,
            };
            let (kr, kb) = weights(m);
            let kg = 1.0 - kr - kb;
            let (rv, bu) = (2.0 * (1.0 - kr), 2.0 * (1.0 - kb));
            let (gu, gv) = (-bu * kb / kg, -rv * kr / kg);
            set(4, [1.0, 0.0, rv, -y0 - rv * mid].map(|v| v as f32));
            set(5, [1.0, gu, gv, -y0 - (gu + gv) * mid].map(|v| v as f32));
            set(6, [1.0, bu, 0.0, -y0 - bu * mid].map(|v| v as f32));
        }
    }
    set(3, [woven, deep, space, 0.0]);
    let input = |i: usize| planes.get(i).map(|t| &t.view);
    gpu.pass(&Pass {
        shader,
        to: &to.view,
        format: WORK,
        clear: true,
        mix: Mix::Replace,
        inputs: [input(0), input(1), input(2)],
        cube: None,
        params: &v,
    });
    Some(to)
}
