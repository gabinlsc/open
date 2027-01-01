//! Images fixes et projets OpenPics.

use std::path::Path;

use rayon::prelude::*;

use crate::{MediaError, Result};

/// Une image prête pour la carte graphique, en RVBA sRGB, transparence non prémultipliée.
pub struct Still {
    pub width: u32,
    pub height: u32,
    /// Taille d'origine, avant réduction.
    pub full_width: u32,
    pub full_height: u32,
    pub rgba: Vec<u8>,
    pub alpha: bool,
}

/// De quoi zoomer dans une photo sur un montage 4K, sans garder 200 Mo par image.
const LONGEST: u32 = 5000;

pub fn read_still(path: &Path) -> Result<Still> {
    if !path.exists() {
        return Err(MediaError::Missing(path.into()));
    }
    let doc = openpics_io::open(path, openpics_core::DocId(1)).map_err(|_| MediaError::Unsupported)?;
    let (w, h) = (doc.size().width, doc.size().height);
    let rgba = openpics_core::composite::flatten_rgba8(&doc);
    drop(doc);
    if rgba.len() != w as usize * h as usize * 4 || w == 0 || h == 0 {
        return Err(MediaError::Damaged);
    }
    let alpha = rgba.par_chunks_exact(4).any(|p| p.get(3).is_some_and(|&a| a < 255));
    let k = f64::from(w.max(h)) / f64::from(LONGEST);
    let (width, height, rgba) = if k > 1.0 {
        let (nw, nh) = ((f64::from(w) / k).round().max(1.0) as u32, (f64::from(h) / k).round().max(1.0) as u32);
        (nw, nh, shrink(&rgba, w, h, nw, nh))
    } else {
        (w, h, rgba)
    };
    Ok(Still { width, height, full_width: w, full_height: h, rgba, alpha })
}

/// Réduction par moyenne de surface, transparence prise en compte.
pub(crate) fn shrink(src: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    let (kx, ky) = (f64::from(w) / f64::from(nw), f64::from(h) / f64::from(nh));
    out.par_chunks_exact_mut(nw as usize * 4).enumerate().for_each(|(y, row)| {
        let (y0, y1) = (y as f64 * ky, (y + 1) as f64 * ky);
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let (x0, x1) = (x as f64 * kx, (x + 1) as f64 * kx);
            let (mut sum, mut a_sum, mut area) = ([0.0; 3], 0.0, 0.0);
            for sy in y0 as u32..(y1.ceil() as u32).min(h) {
                let wy = (y1.min(f64::from(sy) + 1.0) - y0.max(f64::from(sy))).max(0.0);
                for sx in x0 as u32..(x1.ceil() as u32).min(w) {
                    let k = wy * (x1.min(f64::from(sx) + 1.0) - x0.max(f64::from(sx))).max(0.0);
                    let i = (sy as usize * w as usize + sx as usize) * 4;
                    if let Some(&[r, g, b, a]) = src.get(i..i + 4) {
                        let ka = k * f64::from(a);
                        sum[0] += f64::from(r) * ka;
                        sum[1] += f64::from(g) * ka;
                        sum[2] += f64::from(b) * ka;
                        a_sum += ka;
                        area += k;
                    }
                }
            }
            if a_sum > 0.0 && area > 0.0 {
                let [r, g, b] = sum.map(|v| (v / a_sum).round() as u8);
                px.copy_from_slice(&[r, g, b, (a_sum / area).round() as u8]);
            }
        }
    });
    out
}
