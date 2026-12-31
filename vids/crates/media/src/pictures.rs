//! Ce qui s'écrit image par image, sans FFmpeg : le GIF animé, la suite d'images PNG et l'image confiée à OpenPics.

use std::fs::File;
use std::io::{BufWriter, ErrorKind};
use std::path::{Path, PathBuf};

use color_quant::NeuQuant;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use openvids_core::{FrameRate, Time};
use rayon::prelude::*;

use crate::{MediaError, Result};

fn io(e: &std::io::Error) -> MediaError {
    match e.kind() {
        ErrorKind::StorageFull => MediaError::DiskFull,
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => MediaError::Denied,
        _ => MediaError::Write,
    }
}

// ─── GIF ────────────────────────────────────────────────────────────────────

/// Un GIF n'a que 256 couleurs : 255 choisies pour tout le film, et une pour dire « comme avant ».
const SAME: u8 = 255;
/// Finesse de la table des couleurs, en bits par canal.
const BITS: u32 = 6;

/// Trame régulière : le même pixel reçoit toujours le même décalage, donc un fond fixe reste fixe.
const BAYER: [[i32; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

struct Waiting {
    frame: gif::Frame<'static>,
    from: i64,
}

pub struct Gif {
    path: PathBuf,
    part: PathBuf,
    out: Option<gif::Encoder<BufWriter<File>>>,
    size: (u32, u32),
    rate: FrameRate,
    palette: Vec<[u8; 3]>,
    /// Couleur la plus proche, et si elle l'est assez pour se passer de trame.
    table: Vec<(u8, bool)>,
    shown: Vec<u8>,
    waiting: Option<Waiting>,
    n: i64,
}

fn centis(t: Time) -> i64 {
    (t.as_secs() * 100.0).round() as i64
}

impl Gif {
    /// `samples` : quelques images du film, en RVBA, d'où viennent les couleurs.
    pub fn open(path: &Path, (width, height): (u32, u32), rate: FrameRate, samples: &[Vec<u8>]) -> Result<Gif> {
        let (Ok(w), Ok(h)) = (u16::try_from(width), u16::try_from(height)) else { return Err(MediaError::NoEncoder) };
        // Un demi-million de pixels suffit à choisir les couleurs.
        let whole: usize = samples.iter().map(|s| s.len() / 4).sum();
        let step = (whole / 500_000).max(1);
        let picked: Vec<u8> = samples.iter().flat_map(|s| s.chunks_exact(4).step_by(step)).flatten().copied().collect();
        if picked.is_empty() {
            return Err(MediaError::Damaged);
        }
        let palette: Vec<[u8; 3]> = NeuQuant::new(3, usize::from(SAME), &picked)
            .color_map_rgb()
            .chunks_exact(3)
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let side = 1usize << BITS;
        let level = |v: usize| (v * 255 / (side - 1)) as i32;
        let table = (0..side * side * side)
            .into_par_iter()
            .map(|i| {
                let c = [level(i >> (2 * BITS)), level((i >> BITS) % side), level(i % side)];
                let far = |p: &[u8; 3]| -> i32 {
                    c.iter().zip(p).zip([3, 6, 1]).map(|((a, b), k)| (a - i32::from(*b)).pow(2) * k).sum()
                };
                let best = palette.iter().enumerate().map(|(i, p)| (far(p), i)).min().unwrap_or((0, 0));
                (best.1 as u8, best.0 < 120)
            })
            .collect();
        let part = path.with_extension("gif.openvids-tmp");
        let file = File::create(&part).map_err(|e| io(&e))?;
        let mut bytes: Vec<u8> = palette.iter().flatten().copied().collect();
        bytes.resize(256 * 3, 0);
        let mut g = Gif {
            path: path.into(),
            part,
            out: None,
            size: (width, height),
            rate,
            palette,
            table,
            shown: vec![],
            waiting: None,
            n: 0,
        };
        let mut out = gif::Encoder::new(BufWriter::new(file), w, h, &bytes).map_err(gif_error)?;
        out.set_repeat(gif::Repeat::Infinite).map_err(gif_error)?;
        g.out = Some(out);
        Ok(g)
    }

    fn index(&self, x: usize, y: usize, px: &[u8]) -> u8 {
        let at = |c: [i32; 3]| {
            let q = c.map(|v| (v.clamp(0, 255) as usize * ((1 << BITS) - 1) + 127) / 255);
            self.table.get((q[0] << (2 * BITS)) | (q[1] << BITS) | q[2]).copied().unwrap_or((0, true))
        };
        let c = [i32::from(px[0]), i32::from(px[1]), i32::from(px[2])];
        let (best, close) = at(c);
        if close {
            return best;
        }
        // Un écart de plus ou moins douze niveaux : assez pour fondre deux couleurs voisines.
        let d = BAYER[y % 8][x % 8] * 24 / 63 - 12;
        at(c.map(|v| v + d)).0
    }

    /// L'image suivante, en RVBA.
    pub fn frame(&mut self, rgba: &[u8]) -> Result<()> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if rgba.len() != w * h * 4 {
            return Err(MediaError::Damaged);
        }
        let mut now = vec![0u8; w * h];
        now.par_chunks_mut(w).zip(rgba.par_chunks(w * 4)).enumerate().for_each(|(y, (row, src))| {
            for (x, (out, px)) in row.iter_mut().zip(src.chunks_exact(4)).enumerate() {
                *out = self.index(x, y, px);
            }
        });
        let at = centis(self.rate.time_of(self.n));
        self.n += 1;
        let first = self.shown.is_empty();
        // Seul le rectangle qui a changé est écrit.
        let differs = |y: usize| -> Option<(usize, usize)> {
            let (a, b) = (now.get(y * w..(y + 1) * w)?, self.shown.get(y * w..(y + 1) * w)?);
            let from = a.iter().zip(b).position(|(a, b)| a != b)?;
            Some((from, a.iter().zip(b).rposition(|(a, b)| a != b)?))
        };
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        if first {
            (left, right, top, bottom) = (0, w - 1, 0, h - 1);
        } else {
            for y in 0..h {
                if let Some((a, b)) = differs(y) {
                    (left, right, top, bottom) = (left.min(a), right.max(b), top.min(y), y);
                }
            }
        }
        if left > right {
            // Rien n'a bougé : l'image d'avant reste un peu plus longtemps.
            return Ok(());
        }
        self.flush(at)?;
        let mut data = Vec::with_capacity((right - left + 1) * (bottom - top + 1));
        for y in top..=bottom {
            for i in y * w + left..=y * w + right {
                let v = now.get(i).copied().unwrap_or(0);
                data.push(if !first && self.shown.get(i) == Some(&v) { SAME } else { v });
            }
        }
        let frame = gif::Frame {
            left: left as u16,
            top: top as u16,
            width: (right - left + 1) as u16,
            height: (bottom - top + 1) as u16,
            transparent: Some(SAME),
            dispose: gif::DisposalMethod::Keep,
            buffer: data.into(),
            ..gif::Frame::default()
        };
        self.waiting = Some(Waiting { frame, from: at });
        self.shown = now;
        Ok(())
    }

    fn flush(&mut self, until: i64) -> Result<()> {
        let (Some(mut w), Some(out)) = (self.waiting.take(), self.out.as_mut()) else { return Ok(()) };
        // Sous deux centièmes, les navigateurs ralentissent tout.
        w.frame.delay = (until - w.from).clamp(2, i64::from(u16::MAX)) as u16;
        out.write_frame(&w.frame).map_err(gif_error)
    }

    pub fn finish(mut self) -> Result<PathBuf> {
        self.flush(centis(self.rate.time_of(self.n)))?;
        let out = self.out.take().ok_or(MediaError::Write)?;
        let file = out.into_inner().map_err(gif_error)?;
        let file = file.into_inner().map_err(|e| io(e.error()))?;
        file.sync_all().map_err(|e| io(&e))?;
        std::fs::rename(&self.part, &self.path).map_err(|e| io(&e))?;
        Ok(self.path.clone())
    }

    pub fn colors(&self) -> usize {
        self.palette.len()
    }
}

impl Drop for Gif {
    fn drop(&mut self) {
        drop(self.out.take());
        let _ = std::fs::remove_file(&self.part);
    }
}

fn gif_error(e: gif::EncodingError) -> MediaError {
    match e {
        gif::EncodingError::Io(e) => io(&e),
        _ => MediaError::Write,
    }
}

// ─── Suite d'images ─────────────────────────────────────────────────────────

/// Un dossier au nom du film, et dedans une image PNG par image du montage.
pub struct Stills {
    dir: PathBuf,
    stem: String,
    size: (u32, u32),
    n: u32,
    done: bool,
}

fn png(path: &Path, rgba: &[u8], (width, height): (u32, u32)) -> Result<()> {
    let file = File::create(path).map_err(|e| io(&e))?;
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    rgba.chunks_exact(4).for_each(|p| rgb.extend_from_slice(&p[..3]));
    let mut out = BufWriter::new(file);
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|e| if let image::ImageError::IoError(e) = e { io(&e) } else { MediaError::Write })?;
    std::io::Write::flush(&mut out).map_err(|e| io(&e))
}

impl Stills {
    pub fn open(path: &Path, size: (u32, u32)) -> Result<Stills> {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // Un dossier qui existe déjà n'est jamais rempli par-dessus.
        let dir = (1..1000)
            .map(|n| path.with_file_name(if n == 1 { stem.clone() } else { format!("{stem} {n}") }))
            .find(|d| !d.exists())
            .ok_or(MediaError::Write)?;
        std::fs::create_dir_all(&dir).map_err(|e| io(&e))?;
        Ok(Stills { dir, stem, size, n: 0, done: false })
    }

    /// Plusieurs images de suite, écrites en parallèle.
    pub fn frames(&mut self, list: &[Vec<u8>]) -> Result<()> {
        let from = self.n;
        self.n += list.len() as u32;
        list.par_iter().enumerate().try_for_each(|(i, rgba)| {
            png(&self.dir.join(format!("{}_{:06}.png", self.stem, from + i as u32 + 1)), rgba, self.size)
        })
    }

    /// Rend le dossier.
    pub fn finish(mut self) -> PathBuf {
        self.done = true;
        self.dir.clone()
    }
}

impl Drop for Stills {
    fn drop(&mut self) {
        if !self.done {
            // Le dossier est à nous : `open` ne prend jamais un dossier qui existait.
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

// ─── OpenPics ───────────────────────────────────────────────────────────────

fn ocv(doc: &mut openpics_core::Document, path: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io(&e))?;
    }
    openpics_io::save(doc, path).map_err(|_| MediaError::Write)
}

/// Une image du film devient un document OpenPics.
pub fn write_ocv(path: &Path, rgba: &[u8], width: u32, height: u32) -> Result<()> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let size = openpics_core::Size::new(width, height);
    let mut doc = openpics_core::Document::new(openpics_core::DocId(1), name, size).map_err(|_| MediaError::Memory)?;
    let pixels = openpics_core::TileGrid::from_rgba8(width, height, rgba).map_err(|_| MediaError::Memory)?;
    if let Some(l) = doc.layers.first_mut() {
        l.pixels = pixels;
    }
    ocv(&mut doc, path)
}

/// Une photo du montage devient un document OpenPics ; l'original n'est pas touché.
pub fn to_ocv(from: &Path, path: &Path) -> Result<()> {
    let mut doc = openpics_io::open(from, openpics_core::DocId(1)).map_err(|_| MediaError::Unsupported)?;
    ocv(&mut doc, path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn frame(n: usize) -> Vec<u8> {
        let mut v = vec![];
        for y in 0..60usize {
            for x in 0..80usize {
                let on = (n * 5..n * 5 + 20).contains(&x) && (20..40).contains(&y);
                v.extend(if on { [220, 40, 30, 255] } else { [(x * 3) as u8, (y * 4) as u8, 90, 255] });
            }
        }
        v
    }

    #[test]
    fn a_gif_keeps_its_length_its_colours_and_its_still_parts() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("a.gif");
        let list: Vec<Vec<u8>> = [0, 0, 1, 2, 3, 3, 3, 4, 5, 6].iter().map(|n| frame(*n)).collect();
        let mut g = Gif::open(&path, (80, 60), FrameRate::new(30000, 1001), &list).unwrap();
        list.iter().for_each(|f| g.frame(f).unwrap());
        assert_eq!(g.finish().unwrap(), path);
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::RGBA);
        let mut r = o.read_info(File::open(&path).unwrap()).unwrap();
        let (mut length, mut count, mut last) = (0, 0, vec![0u8; 80 * 60 * 4]);
        while let Some(f) = r.read_next_frame().unwrap() {
            (length, count) = (length + f.delay, count + 1);
            for (i, p) in f.buffer.chunks_exact(4).enumerate().filter(|(_, p)| p[3] > 0) {
                let (x, y) = (f.left as usize + i % f.width as usize, f.top as usize + i / f.width as usize);
                last[(y * 80 + x) * 4..][..4].copy_from_slice(p);
            }
        }
        assert_eq!((length, count), (33, 7));
        let off: f64 = last.iter().zip(&list[9]).map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs()).sum::<f64>()
            / (80.0 * 60.0 * 3.0);
        assert!(off < 8.0, "{off}");
        assert!(!d.path().join("a.gif.openvids-tmp").exists());
    }

    #[test]
    fn stopped_stills_leave_nothing_and_never_mix_with_others() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("film.png");
        let mut s = Stills::open(&path, (80, 60)).unwrap();
        s.frames(&[frame(0), frame(1)]).unwrap();
        assert_eq!(s.finish(), d.path().join("film"));
        assert!(d.path().join("film/film_000002.png").exists());
        let mut s = Stills::open(&path, (80, 60)).unwrap();
        s.frames(&[frame(0)]).unwrap();
        drop(s);
        assert!(!d.path().join("film 2").exists() && d.path().join("film").exists());
    }

    #[test]
    fn a_frame_goes_to_openpics_and_back() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("images/Image 1.ocv");
        write_ocv(&path, &frame(2), 80, 60).unwrap();
        let s = crate::read_still(&path).unwrap();
        assert_eq!((s.width, s.height, s.rgba), (80, 60, frame(2)));
    }
}
