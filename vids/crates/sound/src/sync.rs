//! Caler deux prises par leur son. D'abord en gros, sur les attaques de chaque son (quelqu'un parle, une porte
//! claque) ; puis finement, sur les ondes elles-mêmes.

use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

/// Attaques par seconde : la finesse du premier calage.
pub const ONSETS: u32 = 100;

/// Suit un son bloc par bloc et note ses attaques.
pub struct Onsets {
    rate: u32,
    at: u64,
    sum: f64,
    count: u32,
    last: f64,
    held: [f64; 2],
    pub list: Vec<f32>,
}

impl Onsets {
    pub fn new(rate: u32) -> Onsets {
        Onsets { rate, at: 0, sum: 0.0, count: 0, last: -9.0, held: [0.0; 2], list: vec![] }
    }

    /// Stéréo entrelacée.
    pub fn push(&mut self, samples: &[f32]) {
        for s in samples.chunks_exact(2) {
            let v = f64::from(s.iter().sum::<f32>()) / 2.0;
            // Les graves d'un micro qu'on touche et le souffle continu ne disent rien : on garde les variations.
            let high = v - self.held[0];
            self.held[0] += high * 0.03;
            self.sum += high * high;
            self.count += 1;
            self.at += 1;
            if self.at * u64::from(ONSETS) / u64::from(self.rate) > self.list.len() as u64 {
                let level = (self.sum / f64::from(self.count.max(1)) + 1e-9).log10();
                self.list.push((level - self.last).max(0.0) as f32);
                self.last = level;
                (self.sum, self.count) = (0.0, 0);
            }
        }
    }
}

/// Au-delà, le calage ne fait pas de doute.
pub const SURE: f64 = 1.4;

/// De combien `b` commence après `a`, en pas de `a` et `b`, et à quel point c'est net : combien de fois mieux que
/// le meilleur des autres calages. Deux prises de la même scène dépassent largement `SURE`.
pub fn offset(a: &[f32], b: &[f32]) -> Option<(i64, f64)> {
    if a.len() < 50 || b.len() < 50 {
        return None;
    }
    let n = (a.len() + b.len()).next_power_of_two();
    let ready = |x: &[f32]| {
        // Un seul gros choc ne doit pas décider pour toute la prise.
        let mean = x.iter().map(|v| f64::from(v.min(1.0))).sum::<f64>() / x.len() as f64;
        let mut v: Vec<Complex<f64>> = x.iter().map(|v| Complex::new(f64::from(v.min(1.0)) - mean, 0.0)).collect();
        v.resize(n, Complex::default());
        v
    };
    let (mut x, mut y) = (ready(a), ready(b));
    let mut plan = FftPlanner::new();
    let go = plan.plan_fft_forward(n);
    go.process(&mut x);
    go.process(&mut y);
    x.iter_mut().zip(&y).for_each(|(p, q)| *p *= q.conj());
    plan.plan_fft_inverse(n).process(&mut x);
    // Un recouvrement d'une seconde ne prouve rien.
    let least = (a.len().min(b.len()) / 10).clamp(100, 1000) as i64;
    let scores: Vec<(i64, f64)> = x
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let lag = if i < a.len() { i as i64 } else { i as i64 - n as i64 };
            let common = (a.len() as i64).min(lag + b.len() as i64) - lag.max(0);
            (common >= least.min(a.len().min(b.len()) as i64)).then(|| (lag, v.re / (common as f64).sqrt()))
        })
        .collect();
    let top = |away: Option<i64>| {
        scores
            .iter()
            .filter(|s| away.is_none_or(|x| (s.0 - x).abs() > 25))
            .copied()
            .max_by(|p, q| p.1.total_cmp(&q.1))
    };
    let best = top(None)?;
    let other = top(Some(best.0)).map_or(0.0, |s| s.1);
    Some((best.0, if best.1 <= 0.0 { 0.0 } else { best.1 / other.max(best.1 * 1e-3) }))
}

/// Calage fin : décalage, en échantillons, qui superpose le mieux `b` à `a`. `b` a `reach` échantillons de moins de
/// chaque côté. Rend un nombre entre `-reach` et `reach`.
pub fn refine(a: &[f32], b: &[f32], reach: usize) -> i64 {
    let mut best = (0i64, f64::MIN);
    for shift in 0..=reach * 2 {
        let Some(w) = a.get(shift..shift + b.len()) else { break };
        let (mut dot, mut aa) = (0f64, 1e-12);
        for (x, y) in w.iter().zip(b) {
            dot += f64::from(*x) * f64::from(*y);
            aa += f64::from(*x) * f64::from(*x);
        }
        // Deux micros peuvent être câblés à l'envers : la ressemblance compte, pas le signe.
        let r = dot.abs() / aa.sqrt();
        if r > best.1 {
            best = (shift as i64 - reach as i64, r);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un bruit de vie : des éclats à intervalles irréguliers.
    fn scene(mut seed: u32, secs: usize, rate: u32) -> Vec<f32> {
        let mut rnd = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        let mut out = vec![0f32; secs * rate as usize];
        let mut at = 0;
        while at < out.len() {
            let (len, gain) = ((rate as f32 * (0.05 + rnd() * 0.3)) as usize, 0.1 + rnd() * 0.6);
            for i in 0..len.min(out.len() - at) {
                out[at + i] = (rnd() - 0.5) * gain * (1.0 - i as f32 / len as f32);
            }
            at += len + (rate as f32 * rnd() * 0.8) as usize;
        }
        out
    }
    fn onsets(mono: &[f32], rate: u32) -> Vec<f32> {
        let mut o = Onsets::new(rate);
        o.push(&mono.iter().flat_map(|v| [*v, *v]).collect::<Vec<f32>>());
        o.list
    }

    #[test]
    fn two_takes_of_the_same_scene_line_up() {
        let rate = 8000;
        let world = scene(7, 60, rate);
        let a = &world[..40 * 8000];
        // Plus tard, plus faible, avec du souffle.
        let from = 13 * 8000 + 1234;
        let b: Vec<f32> =
            world[from..].iter().enumerate().map(|(i, v)| v * 0.3 + ((i * 7919) % 101) as f32 * 1e-5).collect();
        let (lag, sure) = offset(&onsets(a, rate), &onsets(&b, rate)).unwrap();
        assert!((lag - (from as i64 * 100 / 8000)).abs() <= 1, "{lag}");
        assert!(sure > SURE * 1.5, "{sure}");
        let (back, _) = offset(&onsets(&b, rate), &onsets(a, rate)).unwrap();
        assert_eq!(back, -lag);
        // Finement : à l'échantillon.
        let reach = 160;
        let guess = lag as usize * 80;
        let at = 80_000;
        assert_eq!(guess as i64 + refine(&a[guess + at - reach..guess + at + 8000 + reach], &b[at..at + 8000], reach), from as i64);
    }

    #[test]
    fn strangers_do_not_pretend_to_match() {
        let a = scene(7, 40, 8000);
        let b: Vec<f32> = (0..30 * 8000).map(|i| (i as f32 * 0.3).sin() * 0.2).collect();
        for other in [b, scene(99, 35, 8000), scene(3, 50, 8000), vec![0.0; 240_000]] {
            let r = offset(&onsets(&a, 8000), &onsets(&other, 8000));
            assert!(r.is_none_or(|(_, sure)| sure < SURE), "{r:?}");
        }
    }
}
