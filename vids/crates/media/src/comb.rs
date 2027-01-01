//! Films entrelacés (caméscopes, télévision) : chaque image mêle deux instants, une ligne sur deux. Ce qui bouge se
//! borde alors de peignes. On refait les lignes impaires, mais seulement là où elles peignent : le reste garde tous
//! ses détails.

use std::ffi::c_int;

use ffmpeg_sys_next as sys;

use crate::ff::{Pixels, RawFrame, layout};

/// Écart, sur 255, à partir duquel une ligne jure avec ses deux voisines.
const JAR: i32 = 9;

pub(crate) unsafe fn interlaced(raw: &RawFrame) -> bool {
    unsafe { (*raw.0).flags & (sys::AV_FRAME_FLAG_INTERLACED as c_int) != 0 }
}

/// L'image doit être à nous seuls : le décodeur ne doit plus s'en servir de référence.
pub(crate) unsafe fn smooth(raw: &RawFrame) {
    let f = unsafe { &*raw.0 };
    let Some(pixels) = layout(f.format) else { return };
    let (w, h) = (f.width.max(0) as usize, f.height.max(0) as usize);
    let (planes, deep, scale) = match pixels {
        Pixels::Planar8 { cx, cy } => (three(w, h, cx, cy), false, 1),
        Pixels::Planar16 { cx, cy, bits } => (three(w, h, cx, cy), true, 1 << bits.saturating_sub(8)),
        Pixels::Nv12 => (vec![(w, h), (w.div_ceil(2) * 2, h.div_ceil(2))], false, 1),
        Pixels::P010 => (vec![(w, h), (w.div_ceil(2) * 2, h.div_ceil(2))], true, 256),
        Pixels::Rgba8 | Pixels::Rgba16 => return,
    };
    for (&(w, h), (&data, &line)) in planes.iter().zip(f.data.iter().zip(&f.linesize)) {
        let Ok(line) = usize::try_from(line) else { continue };
        let row = if deep { w * 2 } else { w };
        if data.is_null()
            || h < 4
            || w == 0
            || line < row
            || (deep && (line % 2 != 0 || !data.cast::<u16>().is_aligned()))
        {
            continue;
        }
        // SAFETY: le plan fait `h` lignes de `line` octets, dont la dernière va au moins jusqu'à `row`.
        unsafe {
            if deep {
                plane(
                    std::slice::from_raw_parts_mut(data.cast::<u16>(), line / 2 * (h - 1) + w),
                    line / 2,
                    w,
                    JAR * scale,
                );
            } else {
                plane(std::slice::from_raw_parts_mut(data, line * (h - 1) + w), line, w, JAR * scale);
            }
        }
    }
}

fn three(w: usize, h: usize, cx: u8, cy: u8) -> Vec<(usize, usize)> {
    let c = (w.div_ceil(1 << cx), h.div_ceil(1 << cy));
    vec![(w, h), c, c]
}

trait Sample: Copy + Into<i32> {
    fn of(v: i32) -> Self;
}
impl Sample for u8 {
    fn of(v: i32) -> u8 {
        v as u8
    }
}
impl Sample for u16 {
    fn of(v: i32) -> u16 {
        v as u16
    }
}

/// Une ligne de marques (1 : jure), élargie de deux points de chaque côté. Les boucles d'ici restent sans saut, pour que le
/// processeur traite beaucoup de points à la fois : il y en a trois millions par image.
struct Marks {
    raw: Vec<u8>,
    wide: Vec<u8>,
    any: bool,
}

impl Marks {
    fn new(w: usize) -> Marks {
        // Deux points de marge de chaque côté : les bords n'ont pas besoin d'un cas à part.
        Marks { raw: vec![0; w + 4], wide: vec![0; w], any: false }
    }

    fn set<T: Sample>(&mut self, data: &[T], stride: usize, y: usize, jar: i32) {
        let w = self.wide.len();
        let row = |y: usize| &data[y * stride..][..w];
        let mut any = 0;
        for (m, ((&a, &b), &c)) in self.raw[2..].iter_mut().zip(row(y - 1).iter().zip(row(y)).zip(row(y + 1))) {
            let (up, down) = (b.into() - a.into(), b.into() - c.into());
            *m = u8::from((up > jar) & (down > jar) | (up < -jar) & (down < -jar));
            any |= *m;
        }
        self.any = any != 0;
        if self.any {
            for (o, n) in self.wide.iter_mut().zip(self.raw.windows(5)) {
                *o = n[0] | n[1] | n[2] | n[3] | n[4];
            }
        }
    }
}

fn plane<T: Sample>(data: &mut [T], stride: usize, w: usize, jar: i32) {
    let rows = (data.len() + stride - w) / stride;
    // Où chaque ligne impaire jure : celle d'avant, celle-ci, celle d'après.
    let (mut before, mut here, mut after) = (Marks::new(w), Marks::new(w), Marks::new(w));
    here.set(data, stride, 1, jar);
    for y in (1..rows - 1).step_by(2) {
        after.any = false;
        if y + 3 < rows {
            after.set(data, stride, y + 2, jar);
        }
        // Un trait fin et net n'est pas un peigne : il en faut deux dents à la suite.
        for near in [&before, &after] {
            if !here.any || !near.any {
                continue;
            }
            let (top, rest) = data.split_at_mut(y * stride);
            let (top, (line, under)) = (&top[(y - 1) * stride..][..w], rest.split_at_mut(stride));
            let marks = here.wide.iter().zip(&near.wide);
            for ((l, (&a, &c)), (&m, &n)) in line[..w].iter_mut().zip(top.iter().zip(&under[..w])).zip(marks) {
                let new = T::of((a.into() + c.into() + 1) / 2);
                *l = if m & n != 0 { new } else { *l };
            }
        }
        std::mem::swap(&mut before, &mut here);
        std::mem::swap(&mut here, &mut after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 64;
    const H: usize = 32;

    #[test]
    fn a_moving_edge_loses_its_comb_and_a_thin_line_stays() {
        // Un bord qui a avancé de huit points entre les deux instants, et plus loin un trait d'une ligne.
        let mut p = vec![20u8; W * H];
        for y in 0..H {
            p[y * W..][..if y % 2 == 0 { 20 } else { 28 }].fill(200);
        }
        p[9 * W + 44..][..12].fill(200);
        plane(&mut p, W, W, JAR);
        for y in 1..H - 1 {
            assert!(p[y * W + 23..][..3].iter().all(|&v| v == 20), "ligne {y} : {:?}", &p[y * W..][..32]);
            assert!(p[y * W..][..18].iter().all(|&v| v == 200));
        }
        assert!(p[9 * W + 44..][..12].iter().all(|&v| v == 200));
    }

    #[test]
    fn a_still_picture_is_left_alone() {
        let was: Vec<u16> = (0..W * H).map(|i| ((i % W) * 9 + (i / W) * 11) as u16).collect();
        let mut p = was.clone();
        plane(&mut p, W, W, JAR * 4);
        assert_eq!(p, was);
    }
}
