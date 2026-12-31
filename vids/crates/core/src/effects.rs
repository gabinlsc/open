//! Le registre : effets d'image et de son, transitions, mouvements de titre. L'interface se construit à partir de lui,
//! le moteur y lit les valeurs de départ. Ajouter un effet, c'est une entrée ici et un cas dans `gpu` ou `sound`.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ParamSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub unit: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Family {
    /// Étalonnage.
    Color,
    /// Le reste de l'image.
    Image,
    Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct EffectSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub family: Family,
    pub params: &'static [ParamSpec],
}

const fn p(
    id: &'static str,
    label: &'static str,
    min: f64,
    max: f64,
    default: f64,
    step: f64,
    unit: &'static str,
) -> ParamSpec {
    ParamSpec { id, label, min, max, default, step, unit }
}

pub const EFFECTS: &[EffectSpec] = &[
    EffectSpec {
        id: "grade",
        label: "Lumière et couleur",
        family: Family::Color,
        params: &[
            p("exposure", "Exposition", -4.0, 4.0, 0.0, 0.05, " IL"),
            p("contrast", "Contraste", -100.0, 100.0, 0.0, 1.0, ""),
            p("highlights", "Hautes lumières", -100.0, 100.0, 0.0, 1.0, ""),
            p("shadows", "Ombres", -100.0, 100.0, 0.0, 1.0, ""),
            p("whites", "Blancs", -100.0, 100.0, 0.0, 1.0, ""),
            p("blacks", "Noirs", -100.0, 100.0, 0.0, 1.0, ""),
            p("temperature", "Température", -100.0, 100.0, 0.0, 1.0, ""),
            p("tint", "Teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("vibrance", "Vibrance", -100.0, 100.0, 0.0, 1.0, ""),
            p("saturation", "Saturation", -100.0, 100.0, 0.0, 1.0, ""),
        ],
    },
    EffectSpec {
        id: "wheels",
        label: "Roues de couleur",
        family: Family::Color,
        params: &[
            p("lift_x", "Ombres, bleu ou jaune", -1.0, 1.0, 0.0, 0.01, ""),
            p("lift_y", "Ombres, vert ou magenta", -1.0, 1.0, 0.0, 0.01, ""),
            p("lift_l", "Ombres, lumière", -1.0, 1.0, 0.0, 0.01, ""),
            p("gamma_x", "Tons moyens, bleu ou jaune", -1.0, 1.0, 0.0, 0.01, ""),
            p("gamma_y", "Tons moyens, vert ou magenta", -1.0, 1.0, 0.0, 0.01, ""),
            p("gamma_l", "Tons moyens, lumière", -1.0, 1.0, 0.0, 0.01, ""),
            p("gain_x", "Hautes lumières, bleu ou jaune", -1.0, 1.0, 0.0, 0.01, ""),
            p("gain_y", "Hautes lumières, vert ou magenta", -1.0, 1.0, 0.0, 0.01, ""),
            p("gain_l", "Hautes lumières, lumière", -1.0, 1.0, 0.0, 0.01, ""),
        ],
    },
    // Données : `rgb`, `r`, `g`, `b`, listes de points `[[x, y], …]` de 0 à 1.
    EffectSpec {
        id: "curves",
        label: "Courbes",
        family: Family::Color,
        params: &[p("amount", "Dosage", 0.0, 100.0, 100.0, 1.0, " %")],
    },
    EffectSpec {
        id: "hues",
        label: "Teinte par teinte",
        family: Family::Color,
        params: &[
            p("red_h", "Rouges, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("red_s", "Rouges, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("red_l", "Rouges, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("orange_h", "Oranges, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("orange_s", "Oranges, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("orange_l", "Oranges, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("yellow_h", "Jaunes, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("yellow_s", "Jaunes, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("yellow_l", "Jaunes, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("green_h", "Verts, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("green_s", "Verts, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("green_l", "Verts, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("aqua_h", "Cyans, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("aqua_s", "Cyans, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("aqua_l", "Cyans, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("blue_h", "Bleus, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("blue_s", "Bleus, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("blue_l", "Bleus, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("purple_h", "Violets, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("purple_s", "Violets, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("purple_l", "Violets, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
            p("magenta_h", "Magentas, teinte", -100.0, 100.0, 0.0, 1.0, ""),
            p("magenta_s", "Magentas, saturation", -100.0, 100.0, 0.0, 1.0, ""),
            p("magenta_l", "Magentas, luminosité", -100.0, 100.0, 0.0, 1.0, ""),
        ],
    },
    // Donnée : `path`, chemin du fichier `.cube`.
    EffectSpec {
        id: "lut",
        label: "LUT",
        family: Family::Color,
        params: &[p("amount", "Dosage", 0.0, 100.0, 100.0, 1.0, " %")],
    },
    // Donnée : `color`, la couleur à retirer.
    EffectSpec {
        id: "key",
        label: "Fond vert",
        family: Family::Image,
        params: &[
            p("tolerance", "Tolérance", 0.0, 100.0, 35.0, 1.0, ""),
            p("softness", "Douceur du bord", 0.0, 100.0, 20.0, 1.0, ""),
            p("spill", "Reflets de couleur", 0.0, 100.0, 60.0, 1.0, ""),
        ],
    },
    // Données : `path`, analyse du mouvement (fichier de cache) ; `state`.
    EffectSpec {
        id: "stabilize",
        label: "Stabilisation",
        family: Family::Image,
        params: &[p("strength", "Force", 0.0, 100.0, 60.0, 1.0, " %"), p("zoom", "Marge", 0.0, 30.0, 6.0, 0.5, " %")],
    },
    EffectSpec {
        id: "blur",
        label: "Flou",
        family: Family::Image,
        params: &[p("radius", "Rayon", 0.0, 100.0, 12.0, 0.5, "")],
    },
    EffectSpec {
        id: "mosaic",
        label: "Pixels",
        family: Family::Image,
        params: &[p("size", "Taille des pavés", 0.5, 20.0, 3.0, 0.1, " %")],
    },
    EffectSpec {
        id: "sharpen",
        label: "Netteté",
        family: Family::Image,
        params: &[p("amount", "Force", 0.0, 200.0, 50.0, 1.0, " %"), p("radius", "Finesse", 0.5, 5.0, 1.0, 0.1, "")],
    },
    EffectSpec {
        id: "glow",
        label: "Lueur",
        family: Family::Image,
        params: &[
            p("amount", "Force", 0.0, 100.0, 40.0, 1.0, " %"),
            p("threshold", "Seuil", 0.0, 100.0, 60.0, 1.0, " %"),
            p("radius", "Étendue", 1.0, 100.0, 30.0, 1.0, ""),
        ],
    },
    EffectSpec {
        id: "grain",
        label: "Grain",
        family: Family::Image,
        params: &[p("amount", "Force", 0.0, 100.0, 20.0, 1.0, " %"), p("size", "Taille", 0.5, 4.0, 1.5, 0.1, "")],
    },
    EffectSpec {
        id: "vignette",
        label: "Vignette",
        family: Family::Image,
        params: &[
            p("amount", "Force", -100.0, 100.0, 40.0, 1.0, " %"),
            p("size", "Taille", 0.0, 100.0, 60.0, 1.0, " %"),
            p("softness", "Douceur", 1.0, 100.0, 60.0, 1.0, " %"),
        ],
    },
    EffectSpec {
        id: "eq",
        label: "Égaliseur",
        family: Family::Sound,
        params: &[
            p("cut", "Coupe-bas", 0.0, 400.0, 0.0, 1.0, " Hz"),
            p("low_f", "Graves, fréquence", 40.0, 500.0, 120.0, 1.0, " Hz"),
            p("low_g", "Graves", -18.0, 18.0, 0.0, 0.1, " dB"),
            p("mid1_f", "Bas-médiums, fréquence", 100.0, 2000.0, 400.0, 1.0, " Hz"),
            p("mid1_g", "Bas-médiums", -18.0, 18.0, 0.0, 0.1, " dB"),
            p("mid1_q", "Bas-médiums, finesse", 0.2, 8.0, 1.0, 0.1, ""),
            p("mid2_f", "Hauts-médiums, fréquence", 800.0, 10000.0, 3000.0, 10.0, " Hz"),
            p("mid2_g", "Hauts-médiums", -18.0, 18.0, 0.0, 0.1, " dB"),
            p("mid2_q", "Hauts-médiums, finesse", 0.2, 8.0, 1.0, 0.1, ""),
            p("high_f", "Aigus, fréquence", 2000.0, 16000.0, 8000.0, 10.0, " Hz"),
            p("high_g", "Aigus", -18.0, 18.0, 0.0, 0.1, " dB"),
        ],
    },
    EffectSpec {
        id: "denoise",
        label: "Réduction de bruit",
        family: Family::Sound,
        params: &[p("amount", "Force", 0.0, 100.0, 50.0, 1.0, " %")],
    },
    EffectSpec {
        id: "compressor",
        label: "Compresseur",
        family: Family::Sound,
        params: &[
            p("threshold", "Seuil", -60.0, 0.0, -20.0, 0.5, " dB"),
            p("ratio", "Taux", 1.0, 20.0, 3.0, 0.1, ":1"),
            p("attack", "Attaque", 0.1, 200.0, 10.0, 0.1, " ms"),
            p("release", "Relâchement", 10.0, 2000.0, 150.0, 1.0, " ms"),
            p("makeup", "Gain de sortie", 0.0, 24.0, 0.0, 0.1, " dB"),
        ],
    },
    EffectSpec {
        id: "limiter",
        label: "Limiteur",
        family: Family::Sound,
        params: &[
            p("gain", "Volume d'entrée", -24.0, 24.0, 0.0, 0.1, " dB"),
            p("ceiling", "Plafond", -12.0, 0.0, -1.0, 0.1, " dB"),
            p("release", "Relâchement", 10.0, 1000.0, 80.0, 1.0, " ms"),
        ],
    },
];

pub fn find(kind: &str) -> Option<&'static EffectSpec> {
    EFFECTS.iter().find(|e| e.id == kind)
}

pub fn default_of(kind: &str, param: &str) -> f64 {
    find(kind).and_then(|e| e.params.iter().find(|p| p.id == param)).map_or(0.0, |p| p.default)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Named {
    pub id: &'static str,
    pub label: &'static str,
}

const fn n(id: &'static str, label: &'static str) -> Named {
    Named { id, label }
}

/// Transitions d'image. L'ordre est celui du shader (`transition.wgsl`).
pub const TRANSITIONS: &[Named] = &[
    n("dissolve", "Fondu"),
    n("black", "Fondu au noir"),
    n("white", "Fondu au blanc"),
    n("slide_left", "Glisser vers la gauche"),
    n("slide_right", "Glisser vers la droite"),
    n("slide_up", "Glisser vers le haut"),
    n("slide_down", "Glisser vers le bas"),
    n("push_left", "Pousser vers la gauche"),
    n("push_right", "Pousser vers la droite"),
    n("wipe_left", "Balayer vers la gauche"),
    n("wipe_right", "Balayer vers la droite"),
    n("circle", "Cercle"),
    n("zoom", "Zoom"),
    n("blur", "Flou"),
    n("spin", "Tourbillon"),
];

/// Fondus entre deux sons.
pub const CROSSFADES: &[Named] = &[n("constant", "Fondu enchaîné"), n("linear", "Fondu linéaire")];

/// Arrivées et départs de titre.
pub const TITLE_MOVES: &[Named] = &[
    n("fade", "Fondu"),
    n("rise", "Monter"),
    n("fall", "Descendre"),
    n("left", "Depuis la gauche"),
    n("right", "Depuis la droite"),
    n("pop", "Rebond"),
    n("zoom", "Zoom"),
    n("blur", "Flou"),
    n("type", "Lettre à lettre"),
    n("words", "Mot à mot"),
];

/// Fait-il partie de l'étalonnage ?
pub fn is_color(kind: &str) -> bool {
    find(kind).is_some_and(|e| e.family == Family::Color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_is_consistent() {
        for (i, e) in EFFECTS.iter().enumerate() {
            assert!(EFFECTS.iter().skip(i + 1).all(|o| o.id != e.id), "{}", e.id);
            for p in e.params {
                assert!(p.min <= p.default && p.default <= p.max && p.min < p.max && p.step > 0.0, "{}.{}", e.id, p.id);
                assert_eq!(e.params.iter().filter(|o| o.id == p.id).count(), 1);
            }
        }
        assert_eq!(default_of("blur", "radius"), 12.0);
        assert_eq!(default_of("blur", "rien"), 0.0);
    }
}
