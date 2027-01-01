//! Une valeur réglable : fixe, ou animée par des images clés.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::time::Time;

/// Façon d'aller d'une image clé à la suivante.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Ease {
    Linear,
    /// Reste sur sa valeur, puis saute.
    Hold,
    /// Départ et arrivée en douceur.
    #[default]
    Smooth,
    In,
    Out,
    /// Courbe libre : deux poignées, comme `cubic-bezier` en CSS.
    Bezier(f64, f64, f64, f64),
}

fn bezier(p: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
    let at = |t: f64, a: f64, b: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    // Dichotomie : toujours stable, même quand la courbe est presque verticale.
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if at(mid, x1, x2) < p { lo = mid } else { hi = mid }
    }
    at((lo + hi) / 2.0, y1, y2)
}

impl Ease {
    pub fn apply(self, p: f64) -> f64 {
        let p = p.clamp(0.0, 1.0);
        match self {
            Ease::Linear => p,
            Ease::Hold => {
                if p >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::Smooth => p * p * (3.0 - 2.0 * p),
            Ease::In => p * p,
            Ease::Out => 1.0 - (1.0 - p) * (1.0 - p),
            Ease::Bezier(x1, y1, x2, y2) => bezier(p, x1, y1, x2, y2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Key {
    pub t: Time,
    pub v: f64,
    #[serde(default)]
    pub ease: Ease,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Param {
    pub v: f64,
    /// Triées par date. Vide : la valeur est fixe.
    #[serde(default)]
    pub keys: Vec<Key>,
}

impl From<f64> for Param {
    fn from(v: f64) -> Self {
        Param { v, keys: Vec::new() }
    }
}

impl Param {
    pub fn at(&self, t: Time) -> f64 {
        let (Some(first), Some(last)) = (self.keys.first(), self.keys.last()) else { return self.v };
        if t <= first.t {
            return first.v;
        }
        if t >= last.t {
            return last.v;
        }
        let i = self.keys.partition_point(|k| k.t <= t);
        let (Some(a), Some(b)) = (self.keys.get(i.wrapping_sub(1)), self.keys.get(i)) else { return last.v };
        let p = (t - a.t).0 as f64 / (b.t - a.t).0.max(1) as f64;
        a.v + (b.v - a.v) * a.ease.apply(p)
    }

    pub fn animated(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Change la valeur à cet instant : partout si elle est fixe, sinon en posant ou modifiant une image clé.
    pub fn set(&mut self, t: Time, v: f64) {
        if self.keys.is_empty() {
            self.v = v;
        } else {
            self.set_key(t, v, None);
        }
    }

    pub fn set_key(&mut self, t: Time, v: f64, ease: Option<Ease>) {
        match self.keys.binary_search_by_key(&t, |k| k.t) {
            Ok(i) => {
                if let Some(k) = self.keys.get_mut(i) {
                    k.v = v;
                    k.ease = ease.unwrap_or(k.ease);
                }
            }
            Err(i) => {
                let before = i.checked_sub(1).and_then(|j| self.keys.get(j)).map(|k| k.ease);
                self.keys.insert(i, Key { t, v, ease: ease.or(before).unwrap_or_default() });
            }
        }
    }

    pub fn remove_key(&mut self, t: Time) {
        if let Ok(i) = self.keys.binary_search_by_key(&t, |k| k.t) {
            let k = self.keys.remove(i);
            if self.keys.is_empty() {
                self.v = k.v;
            }
        }
    }

    /// Retire l'animation en gardant la valeur du moment.
    pub fn flatten(&mut self, t: Time) {
        self.v = self.at(t);
        self.keys.clear();
    }

    /// Un fichier abîmé peut contenir n'importe quoi : on remet les clés en ordre et on retire l'impossible.
    pub fn repair(&mut self) {
        if !self.v.is_finite() {
            self.v = 0.0;
        }
        self.keys.retain(|k| k.v.is_finite());
        self.keys.sort_by_key(|k| k.t);
        self.keys.dedup_by_key(|k| k.t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_value_never_moves_and_keys_interpolate() {
        let mut p = Param::from(2.0);
        assert_eq!(p.at(Time::secs(9)), 2.0);
        p.set(Time::secs(1), 3.0);
        assert_eq!((p.v, p.keys.len()), (3.0, 0));
        p.set_key(Time::ZERO, 0.0, Some(Ease::Linear));
        p.set_key(Time::secs(2), 10.0, Some(Ease::Hold));
        p.set_key(Time::secs(3), 20.0, None);
        assert_eq!(p.at(-Time::secs(1)), 0.0);
        assert!((p.at(Time::secs(1)) - 5.0).abs() < 1e-9);
        assert_eq!(p.at(Time::millis(2900)), 10.0);
        assert_eq!(p.at(Time::secs(3)), 20.0);
        p.set(Time::secs(1), 7.0);
        assert_eq!(p.keys.len(), 4);
        p.flatten(Time::secs(1));
        assert_eq!((p.v, p.keys.len()), (7.0, 0));
    }

    #[test]
    fn eases_start_and_end_on_their_values() {
        for e in [Ease::Linear, Ease::Smooth, Ease::In, Ease::Out, Ease::Bezier(0.3, 1.4, 0.6, 1.0)] {
            assert!(e.apply(0.0).abs() < 1e-6 && (e.apply(1.0) - 1.0).abs() < 1e-6, "{e:?}");
        }
        assert!((Ease::Bezier(0.0, 0.0, 1.0, 1.0).apply(0.3) - 0.3).abs() < 1e-3);
    }

    #[test]
    fn damaged_keys_are_put_back_in_order() {
        let k = |t, v| Key { t: Time(t), v, ease: Ease::Linear };
        let mut p = Param { v: f64::NAN, keys: vec![k(5, 1.0), k(2, f64::INFINITY), k(1, 0.0), k(5, 3.0)] };
        p.repair();
        assert_eq!(p.keys, vec![k(1, 0.0), k(5, 1.0)]);
        assert_eq!(p.v, 0.0);
    }
}
