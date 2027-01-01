//! Effets de son. Chacun garde son état d'un bloc à l'autre et travaille échantillon par échantillon : la taille des
//! blocs ne change rien au résultat.

use std::collections::VecDeque;
use std::sync::Arc;

use openvids_core::{Effect, Time};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::{db, to_db};

/// Filtre du second ordre, une paire d'états par voie.
#[derive(Debug, Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Biquad {
    pub fn raw(b: [f64; 3], a: [f64; 2]) -> Biquad {
        Biquad { b, a, z: [[0.0; 2]; 2] }
    }

    fn set(&mut self, b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) {
        self.b = [b0 / a0, b1 / a0, b2 / a0];
        self.a = [a1 / a0, a2 / a0];
    }

    fn peak(&mut self, rate: f64, f: f64, q: f64, gain: f64) {
        let (s, c) = (std::f64::consts::TAU * (f / rate).min(0.49)).sin_cos();
        let (alpha, a) = (s / (2.0 * q.max(0.05)), 10f64.powf(gain / 40.0));
        self.set(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a);
    }

    fn shelf(&mut self, rate: f64, f: f64, gain: f64, high: bool) {
        let (s, c) = (std::f64::consts::TAU * (f / rate).min(0.49)).sin_cos();
        let a = 10f64.powf(gain / 40.0);
        let k = 2.0 * a.sqrt() * s / 2.0 * std::f64::consts::SQRT_2;
        let c = if high { -c } else { c };
        let (b0, b1, b2) = (
            a * ((a + 1.0) - (a - 1.0) * c + k),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - k),
        );
        let (a0, a1, a2) =
            ((a + 1.0) + (a - 1.0) * c + k, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - k);
        let m = if high { -1.0 } else { 1.0 };
        self.set(b0, b1 * m, b2, a0, a1 * m, a2);
    }

    fn high_pass(&mut self, rate: f64, f: f64) {
        let (s, c) = (std::f64::consts::TAU * (f / rate).min(0.49)).sin_cos();
        let alpha = s / std::f64::consts::SQRT_2;
        self.set((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha);
    }

    pub fn run(&mut self, x: f64, ch: usize) -> f64 {
        let Some(z) = self.z.get_mut(ch) else { return x };
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// État d'un effet posé quelque part.
pub enum Fx {
    Eq(Box<[Biquad; 5]>),
    Compressor { level: f64 },
    Limiter { line: VecDeque<[f32; 2]>, peaks: VecDeque<(i64, f64)>, n: i64, gain: f64 },
    Denoise(Box<Denoise>),
}

/// Avance du limiteur, en secondes : il voit venir les crêtes.
const AHEAD: f64 = 0.004;

pub fn latency(e: &Effect, rate: u32) -> i64 {
    match e.kind.as_str() {
        _ if e.disabled => 0,
        "limiter" => (AHEAD * f64::from(rate)) as i64,
        "denoise" => Denoise::SIZE as i64 - 1,
        _ => 0,
    }
}

impl Fx {
    pub fn new(kind: &str) -> Option<Fx> {
        Some(match kind {
            "eq" => Fx::Eq(Box::default()),
            "compressor" => Fx::Compressor { level: 0.0 },
            "limiter" => Fx::Limiter { line: VecDeque::new(), peaks: VecDeque::new(), n: 0, gain: 1.0 },
            "denoise" => Fx::Denoise(Box::new(Denoise::new())),
            _ => return None,
        })
    }

    /// Traite un court bloc ; les réglages sont lus une fois, à l'instant `u`.
    pub fn run(&mut self, e: &Effect, u: Time, rate: u32, buf: &mut [f32]) {
        let r = f64::from(rate);
        let v = |name: &str| e.value(name, u);
        match self {
            Fx::Eq(b) => {
                let [cut, low, m1, m2, high] = &mut **b;
                let (cut_f, gains) = (v("cut"), [v("low_g"), v("mid1_g"), v("mid2_g"), v("high_g")]);
                if cut_f >= 1.0 {
                    cut.high_pass(r, cut_f);
                }
                low.shelf(r, v("low_f"), gains[0], false);
                m1.peak(r, v("mid1_f"), v("mid1_q"), gains[1]);
                m2.peak(r, v("mid2_f"), v("mid2_q"), gains[2]);
                high.shelf(r, v("high_f"), gains[3], true);
                for s in buf.chunks_exact_mut(2) {
                    for (ch, x) in s.iter_mut().enumerate() {
                        let mut y = f64::from(*x);
                        if cut_f >= 1.0 {
                            y = cut.run(y, ch);
                        }
                        for (f, g) in [&mut *low, &mut *m1, &mut *m2, &mut *high].into_iter().zip(gains) {
                            // Un étage neutre se passe de calcul, donc d'arrondi.
                            if g != 0.0 {
                                y = f.run(y, ch);
                            }
                        }
                        *x = y as f32;
                    }
                }
            }
            Fx::Compressor { level } => {
                let (threshold, ratio, makeup) = (v("threshold"), v("ratio").max(1.0), db(v("makeup")));
                let up = (-1.0 / (v("attack").max(0.05) / 1000.0 * r)).exp();
                let down = (-1.0 / (v("release").max(1.0) / 1000.0 * r)).exp();
                for s in buf.chunks_exact_mut(2) {
                    let peak = s.iter().fold(0f64, |m, x| m.max(f64::from(x.abs())));
                    let over = (to_db(peak) - threshold).max(-6.0);
                    // Genou doux de 6 dB : l'effet s'installe sans marche.
                    let want = match over {
                        o if o <= -3.0 => 0.0,
                        o if o < 3.0 => (o + 3.0).powi(2) / 12.0 * (1.0 - 1.0 / ratio),
                        o => o * (1.0 - 1.0 / ratio),
                    };
                    let k = if want > *level { up } else { down };
                    *level = want + (*level - want) * k;
                    let g = (db(-*level) * makeup) as f32;
                    s.iter_mut().for_each(|x| *x *= g);
                }
            }
            Fx::Limiter { line, peaks, n, gain } => {
                let (ceiling, push) = (db(v("ceiling")), db(v("gain")) as f32);
                let ahead = (AHEAD * r) as i64;
                let down = (-1.0 / (v("release").max(1.0) / 1000.0 * r)).exp();
                let up = (-1.0 / (AHEAD * r / 5.0)).exp();
                for s in buf.chunks_exact_mut(2) {
                    if push != 1.0 {
                        s.iter_mut().for_each(|x| *x *= push);
                    }
                    let peak = s.iter().fold(0f64, |m, x| m.max(f64::from(x.abs())));
                    let want = if peak > ceiling { ceiling / peak } else { 1.0 };
                    // Le plus petit gain demandé dans la fenêtre à venir.
                    while peaks.back().is_some_and(|p| p.1 >= want) {
                        peaks.pop_back();
                    }
                    peaks.push_back((*n, want));
                    while peaks.front().is_some_and(|p| p.0 < *n - ahead) {
                        peaks.pop_front();
                    }
                    let target = peaks.front().map_or(1.0, |p| p.1);
                    let k = if target < *gain { up } else { down };
                    *gain = target + (*gain - target) * k;
                    *n += 1;
                    line.push_back([s.first().copied().unwrap_or(0.0), s.get(1).copied().unwrap_or(0.0)]);
                    let old = if line.len() as i64 > ahead { line.pop_front().unwrap_or([0.0; 2]) } else { [0.0; 2] };
                    // Dernier garde-fou : jamais au-dessus du plafond.
                    let top = ceiling as f32;
                    for (x, o) in s.iter_mut().zip(old) {
                        *x = (o * *gain as f32).clamp(-top, top);
                    }
                }
            }
            Fx::Denoise(d) => {
                let amount = v("amount") / 100.0;
                for s in buf.chunks_exact_mut(2) {
                    let (l, r) = (s.first().copied().unwrap_or(0.0), s.get(1).copied().unwrap_or(0.0));
                    let [a, b] = d.push([l, r], amount);
                    s.copy_from_slice(&[a, b]);
                }
            }
        }
    }
}

/// Réduction de bruit : chaque bande de fréquence suit son propre plancher et s'efface quand il ne reste que lui.
pub struct Denoise {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    input: VecDeque<[f32; 2]>,
    output: VecDeque<[f32; 2]>,
    sum: Vec<[f32; 2]>,
    /// Puissance lissée, plancher de bruit et gain courant de chaque bande.
    power: Vec<f32>,
    floor: Vec<f32>,
    gain: Vec<f32>,
    frames: u32,
}

impl Denoise {
    pub const SIZE: usize = 2048;
    const HOP: usize = Self::SIZE / 4;

    fn new() -> Denoise {
        let mut p = FftPlanner::new();
        let n = Self::SIZE;
        let bins = n / 2 + 1;
        Denoise {
            forward: p.plan_fft_forward(n),
            inverse: p.plan_fft_inverse(n),
            window: (0..n).map(|i| (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).sqrt()).collect(),
            input: vec![[0.0; 2]; n].into(),
            output: vec![[0.0; 2]; 0].into(),
            sum: vec![[0.0; 2]; n],
            power: vec![0.0; bins],
            floor: vec![0.0; bins],
            gain: vec![1.0; bins],
            frames: 0,
        }
    }

    fn push(&mut self, s: [f32; 2], amount: f64) -> [f32; 2] {
        self.input.push_back(s);
        self.input.pop_front();
        if self.output.is_empty() {
            self.frame(amount as f32);
        }
        self.output.pop_front().unwrap_or([0.0; 2])
    }

    fn frame(&mut self, amount: f32) {
        // Les deux voies d'un coup : l'une dans la partie réelle, l'autre dans l'imaginaire.
        let mut z: Vec<Complex<f32>> =
            self.input.iter().zip(&self.window).map(|(s, w)| Complex::new(s[0] * w, s[1] * w)).collect();
        self.forward.process(&mut z);
        let n = Self::SIZE;
        self.frames += 1;
        for k in 0..=n / 2 {
            let m = (n - k) % n;
            let (Some(a), Some(b)) = (z.get(k).copied(), z.get(m).copied()) else { continue };
            let p = (a.norm_sqr() + b.norm_sqr()) * 0.5;
            let (Some(power), Some(floor), Some(gain)) =
                (self.power.get_mut(k), self.floor.get_mut(k), self.gain.get_mut(k))
            else {
                continue;
            };
            *power = if self.frames < 4 { p } else { *power * 0.7 + p * 0.3 };
            // Le plancher descend vite et remonte lentement : une voix ne le tire pas vers le haut.
            *floor = if self.frames < 8 {
                if self.frames == 1 { p } else { *floor * 0.6 + p * 0.4 }
            } else if *power < *floor {
                *floor * 0.8 + *power * 0.2
            } else {
                (*floor * 1.0015 + 1e-12).min(*power)
            };
            let snr = power.max(p * 0.4) / (*floor * 5.0 + 1e-12);
            let clean = (1.0 - 1.0 / snr.max(1.0)).clamp(0.0, 1.0);
            let want = 1.0 - amount * (1.0 - clean) * 0.96;
            let speed = if want > *gain { 0.7 } else { 0.25 };
            *gain += (want - *gain) * speed;
        }
        // Voisines lissées : sans cela, des bandes isolées « chantent ».
        let g: Vec<f32> = (0..=n / 2)
            .map(|k| {
                let a = k.saturating_sub(2);
                let w = self.gain.get(a..(k + 3).min(n / 2 + 1)).unwrap_or(&[]);
                w.iter().sum::<f32>() / w.len().max(1) as f32
            })
            .collect();
        for (k, v) in z.iter_mut().enumerate() {
            *v *= g.get(k.min(n - k)).copied().unwrap_or(1.0);
        }
        self.inverse.process(&mut z);
        // Racine de Hann au carré, pas d'un quart : la somme vaut 2.
        let scale = 1.0 / (n as f32 * 2.0);
        for ((s, v), w) in self.sum.iter_mut().zip(&z).zip(&self.window) {
            s[0] += v.re * w * scale;
            s[1] += v.im * w * scale;
        }
        self.output.extend(self.sum.iter().take(Self::HOP));
        self.sum.rotate_left(Self::HOP);
        self.sum.iter_mut().skip(n - Self::HOP).for_each(|s| *s = [0.0; 2]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openvids_core::Param;

    const RATE: u32 = 48000;

    fn effect(kind: &str, values: &[(&str, f64)]) -> Effect {
        let params = values.iter().map(|(k, v)| (k.to_string(), Param::from(*v))).collect();
        Effect { id: 1, kind: kind.into(), params, ..Effect::default() }
    }
    fn sine(f: f64, amp: f64, n: usize) -> Vec<f32> {
        (0..n).flat_map(|i| [(i as f64 * f * std::f64::consts::TAU / 48000.0).sin() as f32 * amp as f32; 2]).collect()
    }
    fn run(e: &Effect, mut buf: Vec<f32>) -> Vec<f32> {
        let mut fx = Fx::new(&e.kind).unwrap();
        for b in buf.chunks_mut(128) {
            fx.run(e, Time::ZERO, RATE, b);
        }
        buf
    }
    /// Niveau efficace de la seconde moitié, en dB.
    fn level(b: &[f32]) -> f64 {
        let tail = &b[b.len() / 2..];
        to_db((tail.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / tail.len() as f64).sqrt())
    }

    #[test]
    fn the_equaliser_does_what_it_says() {
        let change = |values: &[(&str, f64)], f| {
            let s = sine(f, 0.1, 48000);
            level(&run(&effect("eq", values), s.clone())) - level(&s)
        };
        assert!((change(&[("low_g", 12.0)], 40.0) - 12.0).abs() < 0.6);
        assert!(change(&[("low_g", 12.0)], 5000.0).abs() < 0.2);
        assert!((change(&[("high_g", -10.0)], 18000.0) + 10.0).abs() < 0.8);
        assert!(change(&[("high_g", -10.0)], 200.0).abs() < 0.1);
        assert!((change(&[("mid2_g", 6.0), ("mid2_f", 3000.0)], 3000.0) - 6.0).abs() < 0.1);
        assert!(change(&[("cut", 200.0)], 50.0) < -20.0);
        assert_eq!(change(&[], 1000.0), 0.0);
    }

    #[test]
    fn the_compressor_follows_its_ratio() {
        let s = sine(1000.0, 1.0, 48000);
        let out =
            level(&run(&effect("compressor", &[("threshold", -20.0), ("ratio", 4.0), ("attack", 1.0)]), s.clone()));
        // 20 dB au-dessus du seuil n'en font plus que 5.
        assert!((out - level(&s) + 15.0).abs() < 1.0, "{out}");
        let quiet = sine(1000.0, 0.01, 48000);
        assert!((level(&run(&effect("compressor", &[]), quiet.clone())) - level(&quiet)).abs() < 0.01);
    }

    #[test]
    fn nothing_passes_the_limiter() {
        let mut s = sine(300.0, 0.3, 24000);
        s.extend(sine(300.0, 3.0, 24000));
        let e = effect("limiter", &[("ceiling", -1.0)]);
        let out = run(&e, s.clone());
        assert!(out.iter().all(|v| f64::from(v.abs()) <= db(-1.0) + 1e-6));
        let d = latency(&e, RATE) as usize * 2;
        assert!(out[d..20000].iter().zip(&s).all(|(a, b)| (a - b).abs() < 1e-6), "un son calme passe intact");
    }

    #[test]
    fn noise_goes_and_voice_stays() {
        let mut seed = 1u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
        };
        let n = 48000 * 3;
        let hiss: Vec<f32> = (0..n).flat_map(|_| [noise() * 0.02; 2]).collect();
        let e = effect("denoise", &[("amount", 100.0)]);
        let out = run(&e, hiss.clone());
        assert!(level(&out) < level(&hiss) - 12.0, "{} {}", level(&out), level(&hiss));
        // Une note qui arrive après le souffle passe presque entière.
        let voice: Vec<f32> =
            sine(440.0, 0.3, n).iter().enumerate().map(|(i, v)| if i > n { *v } else { 0.0 }).collect();
        let mix: Vec<f32> = hiss.iter().zip(&voice).map(|(a, b)| a + b).collect();
        assert!((level(&run(&e, mix)) - level(&voice)).abs() < 1.5);
        // Sans dosage : seulement retardé.
        let dry = run(&effect("denoise", &[("amount", 0.0)]), voice.clone());
        let d = latency(&effect("denoise", &[]), RATE) as usize * 2;
        assert!(dry[d * 2..].iter().zip(&voice[d..]).all(|(a, b)| (a - b).abs() < 1e-3));
    }
}
