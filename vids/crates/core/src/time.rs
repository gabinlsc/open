//! Le temps, en entiers. Une seconde vaut 705 600 000 unités : un nombre divisible par toutes les cadences vidéo
//! courantes (y compris les cadences en 1000/1001) et par toutes les fréquences d'échantillonnage. Rien ne s'arrondit.

use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const TICKS_PER_SECOND: i64 = 705_600_000;

/// Un instant ou une durée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, TS)]
#[ts(export, type = "number")]
pub struct Time(pub i64);

fn clamp_i64(v: i128) -> i64 {
    v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

fn div_round(n: i128, d: i128) -> i128 {
    if d == 0 {
        return 0;
    }
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    (2 * n + d).div_euclid(2 * d)
}

impl Time {
    pub const ZERO: Time = Time(0);
    pub const MAX: Time = Time(i64::MAX / 4);

    pub const fn secs(s: i64) -> Time {
        Time(s * TICKS_PER_SECOND)
    }

    pub const fn millis(ms: i64) -> Time {
        Time(ms * (TICKS_PER_SECOND / 1000))
    }

    /// `n / d` seconde, arrondi à l'unité (exact pour toutes les bases de temps courantes).
    pub fn ratio(n: i64, d: i64) -> Time {
        Time(clamp_i64(div_round(i128::from(n) * i128::from(TICKS_PER_SECOND), i128::from(d))))
    }

    /// Pour l'affichage et les courbes seulement : aucun calcul de position ne repasse par ici.
    pub fn as_secs(self) -> f64 {
        self.0 as f64 / TICKS_PER_SECOND as f64
    }

    pub fn from_secs_lossy(s: f64) -> Time {
        Time((s * TICKS_PER_SECOND as f64).round().clamp(-9e18, 9e18) as i64)
    }

    /// Multiplie par une fraction, sans perte intermédiaire.
    pub fn scale(self, num: i64, den: i64) -> Time {
        Time(clamp_i64(div_round(i128::from(self.0) * i128::from(num), i128::from(den))))
    }

    /// Nombre d'échantillons à cette fréquence (arrondi vers le bas).
    pub fn samples(self, rate: u32) -> i64 {
        clamp_i64((i128::from(self.0) * i128::from(rate)).div_euclid(i128::from(TICKS_PER_SECOND)))
    }

    pub fn from_samples(n: i64, rate: u32) -> Time {
        Time::ratio(n, i64::from(rate.max(1)))
    }

    pub fn abs(self) -> Time {
        Time(self.0.abs())
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }
}

impl Add for Time {
    type Output = Time;
    fn add(self, o: Time) -> Time {
        Time(self.0.saturating_add(o.0))
    }
}
impl Sub for Time {
    type Output = Time;
    fn sub(self, o: Time) -> Time {
        Time(self.0.saturating_sub(o.0))
    }
}
impl Neg for Time {
    type Output = Time;
    fn neg(self) -> Time {
        Time(self.0.saturating_neg())
    }
}
impl AddAssign for Time {
    fn add_assign(&mut self, o: Time) {
        *self = *self + o;
    }
}
impl SubAssign for Time {
    fn sub_assign(&mut self, o: Time) {
        *self = *self - o;
    }
}

/// Images par seconde, en fraction : 23,976 s'écrit 24000/1001.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FrameRate {
    pub num: u32,
    pub den: u32,
}

impl Default for FrameRate {
    fn default() -> Self {
        FrameRate::new(30, 1)
    }
}

impl FrameRate {
    pub const fn new(num: u32, den: u32) -> FrameRate {
        FrameRate { num, den }
    }

    /// Une cadence utilisable : jamais nulle, au plus 1000 images par seconde.
    pub fn sane(self) -> FrameRate {
        if self.num == 0 || self.den == 0 || self.num / self.den > 1000 { FrameRate::default() } else { self }
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den.max(1))
    }

    /// Ramène une cadence mesurée (29,97002997…) à la cadence normalisée la plus proche, si elle l'est vraiment.
    pub fn normalized(self) -> FrameRate {
        const KNOWN: [(u32, u32); 13] = [
            (24000, 1001),
            (24, 1),
            (25, 1),
            (30000, 1001),
            (30, 1),
            (48, 1),
            (50, 1),
            (60000, 1001),
            (60, 1),
            (100, 1),
            (120000, 1001),
            (120, 1),
            (15, 1),
        ];
        let f = self.sane().as_f64();
        KNOWN
            .iter()
            .map(|&(n, d)| FrameRate::new(n, d))
            .filter(|k| (k.as_f64() - f).abs() / f < 0.0004)
            .min_by(|a, b| (a.as_f64() - f).abs().total_cmp(&(b.as_f64() - f).abs()))
            .unwrap_or(self.sane())
    }

    /// Début de l'image `n`.
    pub fn time_of(self, n: i64) -> Time {
        let r = self.sane();
        let num = i128::from(n) * i128::from(TICKS_PER_SECOND) * i128::from(r.den);
        // Arrondi vers le haut : l'image `n` commence toujours dans l'image `n`, même pour une cadence biscornue.
        Time(clamp_i64(-(-num).div_euclid(i128::from(r.num))))
    }

    /// Image affichée à cet instant.
    pub fn frame_at(self, t: Time) -> i64 {
        let r = self.sane();
        clamp_i64((i128::from(t.0) * i128::from(r.num)).div_euclid(i128::from(TICKS_PER_SECOND) * i128::from(r.den)))
    }

    pub fn frame(self) -> Time {
        self.time_of(1)
    }

    /// Début de l'image qui contient `t`.
    pub fn floor(self, t: Time) -> Time {
        self.time_of(self.frame_at(t))
    }

    /// Limite d'image la plus proche.
    pub fn snap(self, t: Time) -> Time {
        let a = self.frame_at(t);
        let (lo, hi) = (self.time_of(a), self.time_of(a + 1));
        if t - lo < hi - t { lo } else { hi }
    }

    /// Nombre d'images nécessaires pour couvrir une durée.
    pub fn frames_in(self, d: Time) -> i64 {
        let n = self.frame_at(d);
        if self.time_of(n) == d { n } else { n + 1 }
    }

    /// Code temporel `hh:mm:ss:ii`. En 29,97 et 59,94, notation « drop » (`;`) : elle suit l'heure réelle.
    pub fn timecode(self, t: Time) -> String {
        let r = self.sane();
        let base = i64::from(r.num.div_ceil(r.den));
        let mut n = self.frame_at(t).abs();
        let drop = r.den == 1001 && base % 30 == 0;
        if drop {
            let skip = base / 15;
            let per_min = base * 60 - skip;
            let per_ten = per_min * 10 + skip;
            let (tens, rest) = (n / per_ten, n % per_ten);
            n += skip * 9 * tens;
            if rest > skip {
                n += skip * ((rest - skip) / per_min);
            }
        }
        let (h, m, s, f) = (n / (base * 3600), n / (base * 60) % 60, n / base % 60, n % base);
        let sign = if t.0 < 0 { "-" } else { "" };
        format!("{sign}{h:02}:{m:02}:{s:02}{}{f:02}", if drop { ';' } else { ':' })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_usual_rate_divides_the_second_exactly() {
        for (n, d) in
            [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1), (120000, 1001)]
        {
            assert_eq!(i128::from(TICKS_PER_SECOND) * i128::from(d) % i128::from(n), 0, "{n}/{d}");
        }
        for rate in [8000, 22050, 32000, 44100, 48000, 88200, 96000, 192000] {
            assert_eq!(TICKS_PER_SECOND % rate, 0);
        }
    }

    #[test]
    fn an_hour_of_film_stays_in_step() {
        for (n, d) in [(24000u32, 1001u32), (30000, 1001), (60000, 1001)] {
            let r = FrameRate::new(n, d);
            // 3600 s × 1001/1000 contiennent un nombre entier d'images.
            let frames = i64::from(n) * 3600 / 1000;
            assert_eq!(r.time_of(frames), Time::ratio(3600 * 1001, 1000));
            assert_eq!(r.time_of(frames).samples(48000), 3600 * 1001 * 48);
            for k in [0, 1, 7, frames - 1, frames] {
                assert_eq!(r.frame_at(r.time_of(k)), k);
                assert_eq!(r.frame_at(r.time_of(k) - Time(1)), k - 1);
            }
        }
    }

    #[test]
    fn odd_rates_never_lose_a_frame() {
        let r = FrameRate::new(14_999, 997);
        for k in 0..5000 {
            assert_eq!(r.frame_at(r.time_of(k)), k);
        }
    }

    #[test]
    fn measured_rates_are_recognised() {
        assert_eq!(FrameRate::new(2997, 100).normalized(), FrameRate::new(30000, 1001));
        assert_eq!(FrameRate::new(23976, 1000).normalized(), FrameRate::new(24000, 1001));
        assert_eq!(FrameRate::new(30, 1).normalized(), FrameRate::new(30, 1));
        assert_eq!(FrameRate::new(1750, 100).normalized(), FrameRate::new(1750, 100));
        assert_eq!(FrameRate::new(0, 0).normalized(), FrameRate::default());
    }

    #[test]
    fn timecodes_follow_the_clock() {
        assert_eq!(FrameRate::new(25, 1).timecode(Time::secs(3661)), "01:01:01:00");
        let ntsc = FrameRate::new(30000, 1001);
        assert_eq!(ntsc.timecode(ntsc.time_of(1799)), "00:00:59;29");
        assert_eq!(ntsc.timecode(ntsc.time_of(1800)), "00:01:00;02");
        assert_eq!(ntsc.timecode(ntsc.time_of(17982)), "00:10:00;00");
        assert_eq!(FrameRate::new(24000, 1001).timecode(FrameRate::new(24000, 1001).time_of(24)), "00:00:01:00");
    }

    #[test]
    fn snapping_goes_to_the_nearest_edge() {
        let r = FrameRate::new(25, 1);
        assert_eq!(r.snap(r.time_of(3) + Time(10)), r.time_of(3));
        assert_eq!(r.snap(r.time_of(4) - Time(10)), r.time_of(4));
        assert_eq!(r.frames_in(r.time_of(4)), 4);
        assert_eq!(r.frames_in(r.time_of(4) + Time(1)), 5);
    }
}
