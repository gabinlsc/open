//! Ambiances : un rendu de couleurs complet en un clic. Chacune est une suite de réglages ordinaires, fondue dans une
//! table de couleurs ; une fois posée, elle se dose et se retire comme n'importe quel réglage.

use openpics_core::adjust::{AdjKind, Adjustment, Extra, Lut3D, Prepared};
use rayon::prelude::*;

pub struct Look {
    pub id: &'static str,
    pub label: &'static str,
    steps: &'static [(AdjKind, &'static [(&'static str, f32)])],
    /// Dégradé posé sur les gris (ombres, tons moyens, lumières) et sa force.
    tones: Option<([[u8; 3]; 3], f32)>,
}

use AdjKind::{Basic, BlackWhite, Vibrance};

pub const LOOKS: &[Look] = &[
    Look {
        id: "eclat",
        label: "Éclat",
        steps: &[(Basic, &[("light", 0.12), ("contrast", 0.35), ("color", 0.45), ("shadows", 0.15)])],
        tones: None,
    },
    Look {
        id: "doux",
        label: "Doux",
        steps: &[(Basic, &[("light", 0.18), ("contrast", -0.35), ("color", -0.12), ("warmth", 0.12)])],
        tones: Some(([[92, 78, 96], [150, 138, 140], [250, 244, 236]], 0.12)),
    },
    Look {
        id: "dore",
        label: "Doré",
        steps: &[(Basic, &[("light", 0.08), ("contrast", 0.15), ("warmth", 0.55), ("color", 0.2)])],
        tones: Some(([[60, 34, 40], [176, 126, 84], [255, 236, 196]], 0.14)),
    },
    Look {
        id: "ocean",
        label: "Océan",
        steps: &[(Basic, &[("contrast", 0.22), ("warmth", -0.45), ("color", 0.1)])],
        tones: Some(([[10, 40, 66], [90, 134, 148], [236, 248, 250]], 0.16)),
    },
    Look {
        id: "cinema",
        label: "Cinéma",
        steps: &[(Basic, &[("contrast", 0.35), ("highlights", -0.2), ("color", -0.08)])],
        tones: Some(([[8, 50, 62], [128, 120, 112], [255, 214, 166]], 0.24)),
    },
    Look {
        id: "retro",
        label: "Rétro",
        steps: &[(Basic, &[("light", 0.06), ("contrast", -0.3), ("color", -0.3), ("warmth", 0.3)])],
        tones: Some(([[74, 48, 72], [168, 132, 110], [250, 232, 196]], 0.26)),
    },
    Look {
        id: "pellicule",
        label: "Pellicule",
        steps: &[(Basic, &[("contrast", 0.1), ("shadows", 0.3), ("color", -0.15), ("tint", -0.12)])],
        tones: Some(([[46, 56, 60], [130, 132, 118], [246, 242, 224]], 0.18)),
    },
    Look {
        id: "aurore",
        label: "Aurore",
        steps: &[(Basic, &[("light", 0.12), ("contrast", -0.05), ("tint", 0.28), ("color", 0.15)])],
        tones: Some(([[62, 36, 96], [202, 130, 156], [255, 232, 214]], 0.2)),
    },
    Look {
        id: "pop",
        label: "Pop",
        steps: &[(Vibrance, &[("vibrance", 0.6), ("saturation", 0.2)]), (Basic, &[("contrast", 0.5), ("light", 0.08)])],
        tones: None,
    },
    Look {
        id: "brume",
        label: "Brume",
        steps: &[(Basic, &[("light", 0.2), ("contrast", -0.6), ("color", -0.45)])],
        tones: Some(([[118, 124, 138], [178, 182, 190], [244, 246, 250]], 0.22)),
    },
    Look {
        id: "noir",
        label: "Noir et blanc",
        steps: &[(BlackWhite, &[]), (Basic, &[("contrast", 0.2)])],
        tones: None,
    },
    Look {
        id: "encre",
        label: "Encre",
        steps: &[(BlackWhite, &[]), (Basic, &[("contrast", 0.85), ("shadows", -0.3)])],
        tones: None,
    },
    Look {
        id: "sepia",
        label: "Sépia",
        steps: &[(BlackWhite, &[]), (Basic, &[("contrast", 0.05)])],
        tones: Some(([[48, 30, 22], [156, 118, 86], [252, 238, 212]], 0.85)),
    },
];

pub fn find(id: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.id == id)
}

impl Look {
    /// Table de couleurs de l'ambiance (33 points par canal : aucune marche visible).
    pub fn lut(&self) -> Lut3D {
        let steps: Vec<Prepared> = self
            .steps
            .iter()
            .map(|(kind, values)| {
                let mut a = Adjustment::new(*kind);
                for (id, v) in *values {
                    a.set(id, *v);
                }
                a.prepare()
            })
            .collect();
        let tones = self.tones.map(|(colors, force)| {
            let mut a = Adjustment::new(AdjKind::GradientMap);
            a.extra = Extra::Stops(vec![(0.0, colors[0]), (0.5, colors[1]), (1.0, colors[2])]);
            (a.prepare(), force)
        });
        let mut lut = Lut3D::identity(33);
        lut.data.par_iter_mut().for_each(|c| {
            let mut v = steps.iter().fold(*c, |c, s| s.apply(c));
            if let Some((map, force)) = &tones {
                let t = map.apply(v);
                for i in 0..3 {
                    v[i] += (t[i] - v[i]) * force;
                }
            }
            *c = v;
        });
        lut
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_is_distinct_smooth_and_keeps_light_above_dark() {
        let mut seen: Vec<Vec<[f32; 3]>> = Vec::new();
        for l in LOOKS {
            let lut = l.lut();
            let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            let ramp: Vec<f32> = (0..=32).map(|i| luma(lut.sample([i as f32 / 32.0; 3]))).collect();
            assert!(ramp.windows(2).all(|w| w[1] >= w[0] - 1e-3), "{} inverse des gris : {ramp:?}", l.id);
            assert!(ramp[32] - ramp[0] > 0.35, "{} écrase l'image", l.id);
            assert!(lut.data.iter().flatten().all(|v| (0.0..=1.0).contains(v)), "{}", l.id);
            assert!(seen.iter().all(|s| *s != lut.data), "{} est un doublon", l.id);
            seen.push(lut.data);
            assert_eq!(LOOKS.iter().filter(|o| o.id == l.id).count(), 1);
        }
        assert!(find("noir").is_some() && find("inconnu").is_none());
    }
}
