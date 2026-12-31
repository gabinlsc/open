//! Lire une source à n'importe quelle position, à n'importe quelle vitesse, à l'endroit ou à l'envers.

use std::sync::{Arc, OnceLock};

use openvids_core::Id;

use crate::CHUNK;

/// D'où viennent les échantillons. Un bloc fait `2 × CHUNK` valeurs entrelacées.
pub trait Sounds {
    fn rate(&self, media: Id) -> Option<u32>;
    fn chunk(&self, media: Id, k: i64) -> Option<Arc<Vec<f32>>>;
}

/// Lobes de part et d'autre du centre.
const LOBES: usize = 16;
const FINE: usize = 256;

/// Moitié d'un sinus cardinal fenêtré, de 0 à `LOBES`, avec `FINE` points par lobe.
fn kernel() -> &'static [f32] {
    static K: OnceLock<Vec<f32>> = OnceLock::new();
    K.get_or_init(|| {
        let bessel = |x: f64| {
            let (mut sum, mut term) = (1.0, 1.0);
            for k in 1..40 {
                term *= (x / 2.0 / f64::from(k)).powi(2);
                sum += term;
            }
            sum
        };
        let beta = 9.0;
        (0..=LOBES * FINE + 1)
            .map(|i| {
                let x = i as f64 / FINE as f64;
                let sinc = if i == 0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                let r = (x / LOBES as f64).min(1.0);
                (sinc * bessel(beta * (1.0 - r * r).sqrt()) / bessel(beta)) as f32
            })
            .collect()
    })
}

/// Fenêtre sur les échantillons d'une source.
#[derive(Default)]
pub struct Window {
    start: i64,
    data: Vec<f32>,
}

impl Window {
    /// Rend disponibles les échantillons de `a` à `b`.
    pub fn load(&mut self, src: &dyn Sounds, media: Id, a: i64, b: i64) {
        let len = (b - a).clamp(0, 1 << 24) as usize;
        self.start = a;
        self.data.clear();
        self.data.resize(len * 2, 0.0);
        let size = CHUNK as i64;
        let mut at = a.max(0);
        while at < b {
            let k = at.div_euclid(size);
            let end = ((k + 1) * size).min(b);
            if let Some(c) = src.chunk(media, k) {
                let from = (at - k * size) as usize * 2..(end - k * size) as usize * 2;
                let to = (at - a) as usize * 2..(end - a) as usize * 2;
                if let (Some(s), Some(d)) = (c.get(from), self.data.get_mut(to)) {
                    d.copy_from_slice(s);
                }
            }
            at = end;
        }
    }

    pub fn at(&self, i: i64) -> [f32; 2] {
        let k = i.wrapping_sub(self.start);
        if k < 0 {
            return [0.0; 2];
        }
        match self.data.get(k as usize * 2..k as usize * 2 + 2) {
            Some(&[l, r]) => [l, r],
            _ => [0.0; 2],
        }
    }

    /// Valeur entre deux échantillons. `cutoff` ≤ 1 : filtre ce que la vitesse replierait dans l'audible.
    fn interpolate(&self, pos: f64, cutoff: f64) -> [f32; 2] {
        let k = kernel();
        let half = LOBES as f64 / cutoff;
        let (first, last) = ((pos - half).ceil() as i64, (pos + half).floor() as i64);
        let (mut l, mut r, mut sum) = (0f32, 0f32, 0f32);
        for i in first..=last {
            let x = (pos - i as f64).abs() * cutoff * FINE as f64;
            let j = x as usize;
            let f = (x - j as f64) as f32;
            let (Some(&a), Some(&b)) = (k.get(j), k.get(j + 1)) else { continue };
            let w = a + (b - a) * f;
            let [sl, sr] = self.at(i);
            l += sl * w;
            r += sr * w;
            sum += w;
        }
        // La somme des poids vaut presque 1/cutoff : on normalise pour ne pas faire onduler le niveau.
        if sum.abs() > 1e-6 { [l / sum, r / sum] } else { [0.0; 2] }
    }

    /// `n` échantillons de `from` à `to` (exclu), régulièrement espacés.
    pub fn sweep(&mut self, src: &dyn Sounds, media: Id, from: f64, to: f64, out: &mut [f32]) {
        let n = out.len() / 2;
        if n == 0 {
            return;
        }
        let step = (to - from) / n as f64;
        if (step - 1.0).abs() < 1e-9 && (from - from.round()).abs() < 1e-6 {
            // Même fréquence, vitesse normale : les échantillons d'origine, sans y toucher.
            let a = from.round() as i64;
            self.load(src, media, a, a + n as i64);
            out.copy_from_slice(&self.data);
            return;
        }
        let cutoff = (1.0 / step.abs().max(1e-9)).min(1.0);
        let margin = (LOBES as f64 / cutoff.max(0.01)) as i64 + 2;
        self.load(src, media, from.min(to).floor() as i64 - margin, from.max(to).ceil() as i64 + margin);
        if step.abs() < 1e-9 {
            // Image figée : pas de son.
            out.fill(0.0);
            return;
        }
        for (i, s) in out.chunks_exact_mut(2).enumerate() {
            s.copy_from_slice(&self.interpolate(from + step * i as f64, cutoff.max(0.01)));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Une sinusoïde à 1 kHz, à la fréquence voulue.
    pub struct Sine(pub u32, pub f64);
    impl Sounds for Sine {
        fn rate(&self, _: Id) -> Option<u32> {
            Some(self.0)
        }
        fn chunk(&self, _: Id, k: i64) -> Option<Arc<Vec<f32>>> {
            let at = |i: usize| (k * CHUNK as i64 + i as i64) as f64 / f64::from(self.0);
            Some(Arc::new(
                (0..CHUNK).flat_map(|i| [(at(i) * self.1 * std::f64::consts::TAU).sin() as f32 * 0.5; 2]).collect(),
            ))
        }
    }

    #[test]
    fn resampling_keeps_the_wave() {
        let src = Sine(44100, 1000.0);
        let mut w = Window::default();
        let mut out = vec![0.0; 4800 * 2];
        // De 0,5 s à 0,6 s, de 44,1 à 48 kHz.
        w.sweep(&src, 1, 22050.0, 26460.0, &mut out);
        for (i, s) in out.chunks_exact(2).enumerate() {
            let t = 0.5 + i as f64 / 48000.0;
            let want = (t * 1000.0 * std::f64::consts::TAU).sin() as f32 * 0.5;
            assert!((s[0] - want).abs() < 2e-4, "{i} {} {want}", s[0]);
        }
    }

    #[test]
    fn fast_playback_does_not_alias() {
        // 15 kHz joué trois fois plus vite donnerait 45 kHz : inaudible, donc presque silencieux.
        let src = Sine(48000, 15000.0);
        let mut out = vec![0.0; 4800 * 2];
        Window::default().sweep(&src, 1, 48000.0, 48000.0 + 14400.0, &mut out);
        assert!(out.iter().all(|v| v.abs() < 0.01));
    }
}
