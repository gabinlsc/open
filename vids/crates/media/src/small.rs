//! Vignettes, calculées par le processeur : la carte graphique garde son temps pour l'aperçu.

use image::codecs::jpeg::JpegEncoder;
use openvids_core::ColorSpace;

use crate::{Frame, Matrix, MediaError, Pixels, Result, Still};

/// Petite image opaque, en RVB.
pub struct Small {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Small {
    pub fn jpeg(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 82)
            .encode(&self.rgb, self.width, self.height, image::ExtendedColorType::Rgb8)
            .map_err(|_| MediaError::Memory)?;
        Ok(out)
    }
}

/// Taille d'une vignette de cette hauteur, pour une image affichée en `w × h`.
fn size(w: u32, h: u32, height: u32) -> (u32, u32) {
    let height = height.clamp(8, 1080).min(h.max(8));
    let width = (f64::from(w.max(1)) / f64::from(h.max(1)) * f64::from(height)).round().clamp(1.0, 4096.0);
    (width as u32, height)
}

/// `shown` : taille affichée, `turns` : quarts de tour vers la droite.
pub fn small_frame(f: &Frame, shown: (u32, u32), turns: u8, color: Option<ColorSpace>, height: u32) -> Small {
    let (width, height) = size(shown.0, shown.1, height);
    let planes = f.planes();
    let color = color.unwrap_or(f.color);
    let read = |plane: usize, x: u32, y: u32, at: usize, wide: bool| -> f64 {
        let Some(p) = planes.get(plane) else { return 0.0 };
        let i = y.min(p.height.saturating_sub(1)) as usize * p.stride as usize + at;
        let x = x.min(p.width.saturating_sub(1)) as usize;
        if wide {
            let i = i + x * 2;
            f64::from(p.data.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])))
        } else {
            f64::from(p.data.get(i + x).copied().unwrap_or(0))
        }
    };
    let (kr, kb) = match f.matrix {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt2020 => (0.2627, 0.0593),
        _ => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    // Valeurs de lumière et de couleur, ramenées sur 8 bits.
    let pixel = |x: u32, y: u32| -> [f64; 3] {
        let yuv = |l: f64, u: f64, v: f64| {
            let (l, c) = if f.full { (l / 255.0, 1.0 / 255.0) } else { ((l - 16.0) / 219.0, 1.0 / 224.0) };
            let (u, v) = ((u - 128.0) * c, (v - 128.0) * c);
            let (r, b) = (l + 2.0 * (1.0 - kr) * v, l + 2.0 * (1.0 - kb) * u);
            [r, (l - kr * r - kb * b) / kg, b]
        };
        match f.pixels {
            Pixels::Planar8 { cx, cy } => {
                yuv(read(0, x, y, 0, false), read(1, x >> cx, y >> cy, 0, false), read(2, x >> cx, y >> cy, 0, false))
            }
            Pixels::Planar16 { cx, cy, bits } => {
                let k = f64::from(1u32 << (bits - 8));
                yuv(
                    read(0, x, y, 0, true) / k,
                    read(1, x >> cx, y >> cy, 0, true) / k,
                    read(2, x >> cx, y >> cy, 0, true) / k,
                )
            }
            Pixels::Nv12 | Pixels::P010 => {
                let deep = f.pixels == Pixels::P010;
                let Some(p) = planes.get(1) else { return [0.0; 3] };
                let (cx, cy) = ((x / 2).min(p.width.saturating_sub(1)), (y / 2).min(p.height.saturating_sub(1)));
                let at = cy as usize * p.stride as usize + cx as usize * if deep { 4 } else { 2 };
                let c = |o: usize| {
                    if deep {
                        f64::from(
                            p.data.get(at + o * 2..at + o * 2 + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])),
                        ) / 256.0
                    } else {
                        f64::from(p.data.get(at + o).copied().unwrap_or(0))
                    }
                };
                yuv(read(0, x, y, 0, deep) / if deep { 256.0 } else { 1.0 }, c(0), c(1))
            }
            Pixels::Rgba8 | Pixels::Rgba16 => {
                let Some(p) = planes.first() else { return [0.0; 3] };
                let deep = f.pixels == Pixels::Rgba16;
                let k = if deep { 2 } else { 1 };
                let at = y as usize * p.stride as usize + x as usize * 4 * k;
                // Le petit octet d'une valeur sur 16 bits ne se verrait pas.
                let v = |o: usize| f64::from(p.data.get(at + o * k + k - 1).copied().unwrap_or(0)) / 255.0;
                let a = v(3);
                [v(0) * a, v(1) * a, v(2) * a]
            }
        }
    };
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    let (w, h) = (f64::from(f.width), f64::from(f.height));
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0; 3];
            // Quatre prises par pixel : assez pour une vignette.
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (u, v) = ((f64::from(x) + dx) / f64::from(width), (f64::from(y) + dy) / f64::from(height));
                let (u, v) = match turns % 4 {
                    1 => (v, 1.0 - u),
                    2 => (1.0 - u, 1.0 - v),
                    3 => (1.0 - v, u),
                    _ => (u, v),
                };
                let c = pixel((u * w) as u32, (v * h) as u32);
                sum.iter_mut().zip(c).for_each(|(s, c)| *s += c / 4.0);
            }
            rgb.extend(to_709(sum, color).map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
        }
    }
    Small { width, height, rgb }
}

/// Même conversion que l'aperçu (`common.wgsl`), en plus court.
fn to_709(c: [f64; 3], space: ColorSpace) -> [f64; 3] {
    let peak = 1000.0 / 203.0;
    let light = match space {
        ColorSpace::Rec709 | ColorSpace::Rec601 => return c,
        ColorSpace::Rec2020 => c.map(|v| v.max(0.0).powf(2.4)),
        ColorSpace::Hlg => {
            let s = c.map(|e| {
                let e = e.clamp(0.0, 1.0);
                if e <= 0.5 { e * e / 3.0 } else { (((e - 0.55991073) / 0.17883277).exp() + 0.28466892) / 12.0 }
            });
            let y = 0.2627 * s[0] + 0.678 * s[1] + 0.0593 * s[2];
            s.map(|v| v * y.max(1e-6).powf(0.2) * peak)
        }
        ColorSpace::Pq => c.map(|e| {
            let x = e.clamp(0.0, 1.0).powf(1.0 / 78.84375);
            ((x - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * x)).powf(1.0 / 0.1593017578125) * 10000.0 / 203.0
        }),
    };
    let top = light.iter().fold(1e-6f64, |m, v| m.max(*v));
    let k = if top <= 0.5 || space == ColorSpace::Rec2020 {
        1.0
    } else {
        let (t, m) = ((top - 0.5) * 2.0, (peak - 0.5) * 2.0);
        (0.5 + 0.5 * t * (1.0 + t / (m * m)) / (1.0 + t)).min(1.0) / top
    };
    let [r, g, b] = light.map(|v| v * k);
    [
        1.660491 * r - 0.587641 * g - 0.07285 * b,
        -0.12455 * r + 1.1329 * g - 0.008349 * b,
        -0.018151 * r - 0.100579 * g + 1.11873 * b,
    ]
    .map(|v| v.max(0.0).powf(1.0 / 2.4))
}

pub fn small_still(s: &Still, height: u32) -> Small {
    let (width, height) = size(s.width, s.height, height);
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    let (kx, ky) = (f64::from(s.width) / f64::from(width), f64::from(s.height) / f64::from(height));
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 3];
            for i in 0..16 {
                let (dx, dy) = (f64::from(i % 4) / 4.0 + 0.125, f64::from(i / 4) / 4.0 + 0.125);
                let (u, v) = (((f64::from(x) + dx) * kx) as u32, ((f64::from(y) + dy) * ky) as u32);
                let at = (v.min(s.height - 1) * s.width + u.min(s.width - 1)) as usize * 4;
                if let Some(&[r, g, b, a]) = s.rgba.get(at..at + 4) {
                    sum.iter_mut().zip([r, g, b]).for_each(|(s, c)| *s += u32::from(c) * u32::from(a) / 255);
                }
            }
            rgb.extend(sum.map(|v| (v / 16) as u8));
        }
    }
    Small { width, height, rgb }
}
