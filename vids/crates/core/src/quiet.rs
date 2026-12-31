//! Où sont les silences, d'après le niveau du son relevé à intervalles réguliers.

use crate::Time;

/// Niveaux en décibels, un tous les `step`. Rien : personne ne peut parler là, on n'y touche pas.
#[derive(Debug, Clone, Default)]
pub struct Levels {
    pub step: Time,
    pub db: Vec<Option<f32>>,
}

impl Levels {
    /// Seuil conseillé : entre le bruit de fond et la voix, plus près du bruit.
    pub fn threshold(&self) -> f32 {
        let mut v: Vec<f32> = self.db.iter().flatten().map(|d| d.max(-80.0)).collect();
        v.sort_by(f32::total_cmp);
        let at = |k: f64| v.get((v.len() as f64 * k) as usize).copied().unwrap_or(-80.0);
        let (floor, voice) = (at(0.1), at(0.9));
        (floor + (voice - floor) * 0.35).clamp(-60.0, -25.0).round()
    }

    /// Silences d'au moins `least`, rétrécis de `margin` de chaque côté pour ne pas mordre sur les mots.
    pub fn silences(&self, threshold: f32, least: Time, margin: Time) -> Vec<(Time, Time)> {
        let quiet: Vec<bool> = self.db.iter().map(|d| d.is_some_and(|d| d < threshold)).collect();
        let time = |i: usize| Time(self.step.0 * i as i64);
        let mut out = vec![];
        let mut i = 0;
        while i < quiet.len() {
            let n = quiet.get(i..).unwrap_or(&[]).iter().take_while(|q| **q).count();
            if n > 0 {
                let (a, b) = (time(i), time(i + n));
                // Au début et à la fin du film, il n'y a pas de mot à protéger.
                let from = if i == 0 { a } else { a + margin };
                let to = if i + n == quiet.len() { b } else { b - margin };
                if b - a >= least && to > from {
                    out.push((from, to));
                }
            }
            i += n.max(1);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_long_silences_go_and_words_keep_some_air() {
        let mut db = vec![Some(-70.0); 50];
        db.extend(vec![Some(-18.0); 100]);
        db.extend(vec![Some(-70.0); 10]);
        db.extend(vec![Some(-20.0); 100]);
        db.extend(vec![Some(-70.0); 60]);
        db.extend(vec![Some(-20.0); 10]);
        db.extend(vec![None; 200]);
        let l = Levels { step: Time::millis(20), db };
        assert!((-60.0..-25.0).contains(&l.threshold()));
        let r = l.silences(l.threshold(), Time::millis(500), Time::millis(100));
        assert_eq!(r, [(Time::ZERO, Time::millis(900)), (Time::millis(5300), Time::millis(6300))]);
    }
}
