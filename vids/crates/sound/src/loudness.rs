//! Niveau perçu, selon la recommandation ITU-R BS.1770 : ce que mesurent les plateformes.

use std::collections::VecDeque;

use crate::dsp::Biquad;

/// Mesure continue, par tranches de 100 ms.
pub struct Loudness {
    rate: u32,
    shelf: Biquad,
    pass: Biquad,
    sum: f64,
    count: usize,
    /// Puissance des dernières tranches, et de toutes les fenêtres de 400 ms.
    recent: VecDeque<f64>,
    blocks: Vec<f64>,
    peak: f64,
    tail: VecDeque<[f32; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meter {
    /// Sur 400 ms.
    pub momentary: f64,
    /// Sur 3 s.
    pub short: f64,
    /// Depuis le début, silences écartés.
    pub integrated: f64,
    /// Crête réelle, entre les échantillons comprise, en dBTP.
    pub peak: f64,
}

pub const SILENCE: f64 = -70.0;

fn lufs(power: f64) -> f64 {
    if power <= 1e-12 { -120.0 } else { -0.691 + 10.0 * power.log10() }
}

impl Loudness {
    pub fn new(rate: u32) -> Loudness {
        let r = f64::from(rate);
        // Filtres de la norme, recalculés pour chaque fréquence d'échantillonnage.
        let (f, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (std::f64::consts::PI * f / r).tan();
        let (vh, a0) = (10f64.powf(g / 20.0), 1.0 + k / q + k * k);
        let vb = vh.powf(0.4996667741545416);
        let shelf = Biquad::raw(
            [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
            [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        );
        let (f, q) = (38.13547087602444, 0.5003270373238773);
        let k = (std::f64::consts::PI * f / r).tan();
        let a0 = 1.0 + k / q + k * k;
        let pass = Biquad::raw([1.0, -2.0, 1.0], [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0]);
        Loudness {
            rate,
            shelf,
            pass,
            sum: 0.0,
            count: 0,
            recent: VecDeque::new(),
            blocks: Vec::new(),
            peak: 0.0,
            tail: VecDeque::from(vec![[0.0; 2]; 12]),
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        for s in samples.chunks_exact(2) {
            for (ch, &x) in s.iter().enumerate() {
                let y = self.pass.run(self.shelf.run(f64::from(x), ch), ch);
                self.sum += y * y;
            }
            self.true_peak([s.first().copied().unwrap_or(0.0), s.get(1).copied().unwrap_or(0.0)]);
            self.count += 1;
            if self.count >= self.rate as usize / 10 {
                self.recent.push_back(self.sum / self.count as f64);
                (self.sum, self.count) = (0.0, 0);
                if self.recent.len() > 30 {
                    self.recent.pop_front();
                }
                if self.recent.len() >= 4 {
                    self.blocks.push(self.mean(4));
                }
            }
        }
    }

    /// Crête entre les échantillons : quatre fois plus de points, par un court sinus cardinal.
    fn true_peak(&mut self, s: [f32; 2]) {
        self.tail.push_back(s);
        self.tail.pop_front();
        self.peak = self.peak.max(f64::from(s[0].abs())).max(f64::from(s[1].abs()));
        // Loin de la crête connue, inutile de regarder de plus près.
        let near = self.tail.iter().fold(0f32, |m, s| m.max(s[0].abs()).max(s[1].abs()));
        if f64::from(near) * 1.5 < self.peak {
            return;
        }
        for q in 1..4 {
            let x = 5.0 + f64::from(q) / 4.0;
            let (mut l, mut r) = (0.0, 0.0);
            for (i, s) in self.tail.iter().enumerate() {
                let d = i as f64 - x;
                let w = (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d)
                    * (0.5 + 0.5 * (std::f64::consts::PI * d / 6.5).cos());
                l += f64::from(s[0]) * w;
                r += f64::from(s[1]) * w;
            }
            self.peak = self.peak.max(l.abs()).max(r.abs());
        }
    }

    fn mean(&self, n: usize) -> f64 {
        let n = n.min(self.recent.len());
        self.recent.iter().rev().take(n).sum::<f64>() / n.max(1) as f64
    }

    pub fn meter(&self) -> Meter {
        Meter {
            momentary: lufs(self.mean(4)),
            short: lufs(self.mean(30)),
            integrated: self.integrated(),
            peak: crate::to_db(self.peak),
        }
    }

    fn integrated(&self) -> f64 {
        let gate = |min: f64| {
            let kept: Vec<f64> = self.blocks.iter().copied().filter(|&p| lufs(p) > min).collect();
            if kept.is_empty() { 0.0 } else { kept.iter().sum::<f64>() / kept.len() as f64 }
        };
        let first = gate(SILENCE);
        if first == 0.0 { -120.0 } else { lufs(gate((lufs(first) - 10.0).max(SILENCE))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, amp: f64, secs: usize, rate: u32) -> Vec<f32> {
        (0..secs * rate as usize)
            .flat_map(|i| [(i as f64 * f * std::f64::consts::TAU / f64::from(rate)).sin() as f32 * amp as f32; 2])
            .collect()
    }

    #[test]
    fn reference_tones_read_as_the_standard_says() {
        // EBU Tech 3341 : 1 kHz stéréo à -23 dBFS donne -23 LUFS.
        for rate in [44100, 48000] {
            for level in [-23.0, -33.0] {
                let mut l = Loudness::new(rate);
                l.push(&sine(1000.0, crate::db(level), 5, rate));
                let m = l.meter();
                assert!((m.integrated - level).abs() < 0.1, "{rate} {level} {}", m.integrated);
                assert!((m.short - level).abs() < 0.1 && (m.peak - level).abs() < 0.2);
            }
        }
    }

    #[test]
    fn silence_does_not_count() {
        let mut l = Loudness::new(48000);
        l.push(&sine(1000.0, crate::db(-20.0), 4, 48000));
        l.push(&vec![0.0; 48000 * 2 * 20]);
        assert!((l.meter().integrated + 20.0).abs() < 0.3);
        assert_eq!(Loudness::new(48000).meter().integrated, -120.0);
    }

    #[test]
    fn peaks_between_samples_are_seen() {
        // Un quart de la fréquence, décalé d'un huitième de tour : les échantillons ratent la crête de 3 dB.
        let s: Vec<f32> = (0..48000)
            .flat_map(|i| [((f64::from(i) / 4.0 + 0.125) * std::f64::consts::TAU).sin() as f32; 2])
            .collect();
        let mut l = Loudness::new(48000);
        l.push(&s);
        assert!(l.meter().peak.abs() < 0.4, "{}", l.meter().peak);
    }
}
