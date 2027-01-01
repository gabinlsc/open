//! Changements de plan : là où deux images qui se suivent n'ont plus rien en commun.

use std::path::Path;
use std::sync::Arc;

use openvids_core::Time;

use crate::motion::each_frame;
use crate::{Frame, Result, small_frame};

/// Ce qui sépare une image de la précédente et de celle d'avant, de 0 à 255.
#[derive(Debug, Clone, Copy)]
struct Gap {
    t: Time,
    one: f32,
    two: f32,
}

/// Écart entre deux petites images : la moitié pour la place des choses, la moitié pour les couleurs, où qu'elles
/// soient. Un panoramique rapide déplace tout mais garde ses couleurs ; un nouveau plan change les deux.
fn gap(a: &[u8], b: &[u8]) -> f32 {
    let place = a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / a.len().max(1) as f32;
    let count = |v: &[u8]| {
        let mut h = [0i32; 64];
        for p in v.chunks_exact(3) {
            if let Some(n) = h.get_mut(usize::from((p[0] >> 6) << 4 | (p[1] >> 6) << 2 | p[2] >> 6)) {
                *n += 1;
            }
        }
        h
    };
    let far: i32 = count(a).iter().zip(count(b)).map(|(a, b)| (a - b).abs()).sum();
    place * 0.5 + far as f32 / (2.0 * a.len().max(3) as f32 / 3.0) * 127.0
}

/// Mesures d'un passage : le seuil se choisit après, sans tout relire.
#[derive(Debug, Clone, Default)]
pub struct Cuts(Vec<Gap>);

impl Cuts {
    /// Première image de chaque nouveau plan. `keen` de 0 (seulement les plus nets) à 1 (tous).
    pub fn at(&self, keen: f64) -> Vec<Time> {
        let v = &self.0;
        let floor = 48.0 - 34.0 * keen.clamp(0.0, 1.0) as f32;
        let mut out: Vec<Time> = vec![];
        for (i, g) in v.iter().enumerate() {
            if g.one < floor {
                continue;
            }
            // Dans un passage agité, chaque image est loin de la précédente : ce n'est pas un nouveau plan.
            let mut near: Vec<f32> = v
                .get(i.saturating_sub(6)..(i + 7).min(v.len()))
                .unwrap_or(&[])
                .iter()
                .filter(|x| x.t != g.t)
                .map(|x| x.one)
                .collect();
            near.sort_by(f32::total_cmp);
            let calm = near.get(near.len() / 2).copied().unwrap_or(0.0);
            // Un flash : une image à part, et l'on revient au même plan.
            let flash = |g: Option<&Gap>| g.is_some_and(|x| x.one > floor && x.two < x.one * 0.4);
            if g.one > calm * 3.0 && !flash(v.get(i + 1)) && !flash(Some(g)) {
                out.push(g.t);
            }
        }
        out
    }
}

/// Mesure les écarts d'image en image. `None` : arrêté par `go`.
pub fn cuts(path: &Path, range: (Time, Time), hardware: bool, go: &mut dyn FnMut(f64) -> bool) -> Result<Option<Cuts>> {
    let mut out = vec![];
    let (mut one, mut two): (Option<Vec<u8>>, Option<Vec<u8>>) = (None, None);
    let mut take = |f: &Arc<Frame>| {
        let now = small_frame(f, (64, 36), 0, None, 36).rgb;
        if let Some(a) = &one {
            let two = two.as_ref().map_or(255.0, |b| gap(b, &now));
            out.push(Gap { t: f.t, one: gap(a, &now), two });
        }
        two = one.replace(now);
    };
    let whole = each_frame(path, range, hardware, go, &mut take)?;
    Ok(whole.then_some(Cuts(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cuts_of(gaps: &[(f32, f32)]) -> Vec<i64> {
        let v = gaps.iter().enumerate().map(|(i, (one, two))| Gap { t: Time(i as i64), one: *one, two: *two });
        Cuts(v.collect()).at(0.5).iter().map(|t| t.0).collect()
    }

    #[test]
    fn a_new_shot_is_found_but_not_a_flash_nor_a_shaky_passage() {
        let calm = [(2.0, 3.0); 8];
        assert_eq!(cuts_of(&[&calm[..], &[(90.0, 90.0)], &calm[..]].concat()), [8]);
        assert!(cuts_of(&[&calm[..], &[(90.0, 90.0), (90.0, 3.0)], &calm[..]].concat()).is_empty());
        assert!(cuts_of(&[(60.0, 70.0); 20]).is_empty());
    }
}
