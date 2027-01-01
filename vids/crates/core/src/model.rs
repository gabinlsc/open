//! Le projet : médias, séquences, pistes, clips. Chaque niveau est derrière un `Arc` : garder une version précédente
//! ne coûte que ce qui a changé depuis.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::param::{Key, Param};
use crate::time::{FrameRate, Time};

/// Identifiant unique dans le projet, jamais réutilisé.
pub type Id = u32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Project {
    pub name: String,
    pub media: Vec<Arc<Media>>,
    pub sequences: Vec<Arc<Sequence>>,
    /// Dossiers du panneau Projet.
    pub bins: Vec<Bin>,
    pub active: Id,
    pub next_id: Id,
}

impl Default for Project {
    fn default() -> Self {
        let mut p =
            Project { name: String::new(), media: vec![], sequences: vec![], bins: vec![], active: 1, next_id: 1 };
        let id = p.new_id();
        let sequence = Sequence::new(id, "Séquence 1", &mut p.next_id);
        p.sequences.push(Arc::new(sequence));
        p
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Bin {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MediaKind {
    #[default]
    Video,
    Audio,
    Image,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Media {
    pub id: Id,
    pub name: String,
    pub path: String,
    /// Chemin depuis le dossier du projet : un dossier déplacé d'un bloc se retrouve seul.
    pub relative: Option<String>,
    /// Poids du fichier : sert à reconnaître un média déplacé.
    #[ts(type = "number")]
    pub bytes: u64,
    pub kind: MediaKind,
    pub duration: Time,
    pub video: Option<VideoInfo>,
    pub audio: Option<AudioInfo>,
    /// Points d'entrée et de sortie posés dans le moniteur source.
    pub mark_in: Option<Time>,
    pub mark_out: Option<Time>,
    pub bin: Option<Id>,
    /// Réglage imposé à la place de ce que dit le fichier.
    pub color: Option<ColorSpace>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct VideoInfo {
    /// Taille affichée : rotation et pixels non carrés compris.
    pub width: u32,
    pub height: u32,
    /// Quarts de tour à appliquer, dans le sens des aiguilles d'une montre.
    pub turns: u8,
    pub rate: FrameRate,
    /// Cadence variable : les images gardent leurs propres dates.
    pub variable: bool,
    pub codec: String,
    pub color: ColorSpace,
    pub alpha: bool,
}

/// Comment lire les couleurs d'une vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ColorSpace {
    #[default]
    Rec709,
    /// Anciennes caméras et DVD.
    Rec601,
    /// Rec.2020 sans HDR.
    Rec2020,
    /// HDR de téléphone et de télévision.
    Hlg,
    /// HDR de cinéma.
    Pq,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AudioInfo {
    pub rate: u32,
    pub channels: u32,
    pub codec: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Sequence {
    pub id: Id,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub background: String,
    /// De bas en haut : la dernière piste est au-dessus des autres.
    pub video: Vec<Arc<Track>>,
    pub audio: Vec<Arc<Track>>,
    pub markers: Vec<Marker>,
    pub mark_in: Option<Time>,
    pub mark_out: Option<Time>,
    pub master: Bus,
    pub captions: Captions,
    /// Personne n'a encore choisi son format : le premier média posé le donne.
    pub auto: bool,
    /// Séquence faite pour choisir un angle parmi plusieurs caméras.
    pub multicam: bool,
}

impl Default for Sequence {
    fn default() -> Self {
        Sequence {
            id: 0,
            name: String::new(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(30, 1),
            background: "#000000".into(),
            video: vec![],
            audio: vec![],
            markers: vec![],
            mark_in: None,
            mark_out: None,
            master: Bus::default(),
            captions: Captions::default(),
            auto: false,
            multicam: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Marker {
    pub id: Id,
    pub t: Time,
    pub name: String,
    pub color: String,
}

/// Réglages de son communs à une piste et à la sortie générale.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Bus {
    /// En décibels ; les images clés suivent le temps de la séquence.
    pub gain: Param,
    /// De -1 (gauche) à 1 (droite).
    pub pan: Param,
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Role {
    /// Voix : c'est elle qui fait baisser la musique.
    Voice,
    Music,
    #[default]
    Other,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Track {
    pub id: Id,
    pub name: String,
    pub locked: bool,
    /// Piste vidéo cachée, ou piste audio muette.
    pub muted: bool,
    pub solo: bool,
    pub role: Role,
    /// Musique : de combien de décibels elle baisse quand on parle (0 : jamais).
    pub duck: f64,
    pub bus: Bus,
    /// Triés, sans chevauchement.
    pub clips: Vec<Arc<Clip>>,
}

/// Ce que montre ou joue un clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Content {
    Media {
        media: Id,
    },
    Sequence {
        sequence: Id,
    },
    /// Un angle d'une séquence multicaméra.
    Angle {
        sequence: Id,
        angle: u32,
    },
    Title {
        title: Arc<Title>,
    },
    Shape {
        shape: Shape,
    },
    Solid {
        color: String,
    },
    /// Calque de réglage : ses effets s'appliquent à tout ce qui est dessous.
    Adjustment,
}

impl Default for Content {
    fn default() -> Self {
        Content::Solid { color: "#000000".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Clip {
    pub id: Id,
    pub name: String,
    pub start: Time,
    pub duration: Time,
    pub content: Content,
    /// Début dans le média, en temps du média.
    pub source_in: Time,
    /// Temps déjà rogné au début : les images clés comptent depuis `start - lead`, elles ne bougent donc jamais.
    pub lead: Time,
    pub speed: Speed,
    /// Désactivé : reste en place, mais ni vu ni entendu.
    pub disabled: bool,
    /// Image et son d'une même prise.
    pub link: Option<Id>,
    pub group: Option<Id>,
    /// Étiquette de couleur, de 0 à 7.
    pub label: Option<u8>,
    pub transition_in: Option<Transition>,
    pub transition_out: Option<Transition>,
    pub look: Look,
    pub masks: Vec<Mask>,
    pub effects: Vec<Effect>,
    pub sound: ClipSound,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Speed {
    /// Vitesse en fraction : 2/1 va deux fois plus vite.
    #[ts(type = "number")]
    pub num: i64,
    #[ts(type = "number")]
    pub den: i64,
    pub reversed: bool,
    /// Image figée sur `source_in`.
    pub frozen: bool,
    /// Vitesse variable : images clés d'un multiplicateur, en temps du clip. Remplace `num / den`.
    pub ramp: Vec<Key>,
}

impl Default for Speed {
    fn default() -> Self {
        Speed { num: 1, den: 1, reversed: false, frozen: false, ramp: vec![] }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Transition {
    pub kind: String,
    /// À cheval sur la coupe quand un autre clip la touche, sinon tout entière dans le clip.
    pub duration: Time,
}

impl Default for Transition {
    fn default() -> Self {
        Transition { kind: "dissolve".into(), duration: Time::millis(500) }
    }
}

/// Façon de remplir le cadre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Fit {
    /// Tout voir, avec des bandes si besoin.
    #[default]
    Contain,
    /// Remplir, quitte à couper les bords.
    Cover,
    /// Tout voir, sur un fond flou de la même image.
    Blur,
    /// Taille réelle.
    Actual,
}

macro_rules! blend_modes {
    ($($name:ident => $id:literal, $label:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
        #[serde(rename_all = "snake_case")]
        #[ts(export)]
        pub enum Blend { #[default] $($name),* }
        impl Blend {
            pub const ALL: &'static [(Blend, &'static str, &'static str)] = &[$((Blend::$name, $id, $label)),*];
        }
    };
}
// L'ordre est celui du shader (`compose.wgsl`).
blend_modes! {
    Normal => "normal", "Normal";
    Darken => "darken", "Obscurcir";
    Multiply => "multiply", "Produit";
    ColorBurn => "color_burn", "Densité couleur +";
    Lighten => "lighten", "Éclaircir";
    Screen => "screen", "Écran";
    ColorDodge => "color_dodge", "Densité couleur −";
    Add => "add", "Ajout";
    Overlay => "overlay", "Superposition";
    SoftLight => "soft_light", "Lumière tamisée";
    HardLight => "hard_light", "Lumière crue";
    Difference => "difference", "Différence";
    Exclusion => "exclusion", "Exclusion";
    Subtract => "subtract", "Soustraction";
    Hue => "hue", "Teinte";
    Saturation => "saturation", "Saturation";
    Color => "color", "Couleur";
    Luminosity => "luminosity", "Luminosité";
}

/// Place du clip dans l'image. Tout est relatif au cadre : changer de format garde la mise en page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Look {
    /// Décalage depuis le centre, en pour cent de la largeur et de la hauteur du cadre.
    pub x: Param,
    pub y: Param,
    /// En pour cent de la taille ajustée au cadre.
    pub scale: Param,
    /// Étirement horizontal, en pour cent (100 : aucun).
    pub stretch: Param,
    /// En degrés, dans le sens des aiguilles d'une montre.
    pub rotation: Param,
    /// Point autour duquel on tourne et on agrandit, en pour cent de l'image (0 : son centre).
    pub anchor_x: Param,
    pub anchor_y: Param,
    /// En pour cent.
    pub opacity: Param,
    /// En pour cent de l'image, depuis chaque bord.
    pub crop_left: Param,
    pub crop_top: Param,
    pub crop_right: Param,
    pub crop_bottom: Param,
    pub blend: Blend,
    pub fit: Fit,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            x: 0.0.into(),
            y: 0.0.into(),
            scale: 100.0.into(),
            stretch: 100.0.into(),
            rotation: 0.0.into(),
            anchor_x: 0.0.into(),
            anchor_y: 0.0.into(),
            opacity: 100.0.into(),
            crop_left: 0.0.into(),
            crop_top: 0.0.into(),
            crop_right: 0.0.into(),
            crop_bottom: 0.0.into(),
            blend: Blend::Normal,
            fit: Fit::Contain,
            flip_h: false,
            flip_v: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MaskKind {
    #[default]
    Ellipse,
    Rect,
    /// Tracé libre : `points`.
    Path,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Mask {
    pub id: Id,
    pub kind: MaskKind,
    /// Centre et taille, en pour cent de l'image du clip (centre de l'image : 0, 0).
    pub x: Param,
    pub y: Param,
    pub width: Param,
    pub height: Param,
    pub rotation: Param,
    /// Bord progressif, en pour cent de la hauteur.
    pub feather: Param,
    pub opacity: Param,
    pub inverted: bool,
    /// Pour un tracé libre : de -50 à 50, autour du centre du masque.
    pub points: Vec<(f64, f64)>,
}

impl Default for Mask {
    fn default() -> Self {
        Mask {
            id: 0,
            kind: MaskKind::Ellipse,
            x: 0.0.into(),
            y: 0.0.into(),
            width: 50.0.into(),
            height: 50.0.into(),
            rotation: 0.0.into(),
            feather: 5.0.into(),
            opacity: 100.0.into(),
            inverted: false,
            points: vec![],
        }
    }
}

/// Un effet du registre (`effects.rs`), avec ses réglages.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Effect {
    pub id: Id,
    pub kind: String,
    pub disabled: bool,
    /// Seulement ce qui diffère de la valeur de départ.
    pub params: BTreeMap<String, Param>,
    /// Ce qui n'est pas un nombre : courbes, chemin d'une LUT, analyse de stabilisation.
    pub data: BTreeMap<String, String>,
    pub mask: Option<Mask>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Channels {
    #[default]
    Stereo,
    /// Une seule voie sur les deux enceintes : micro branché d'un seul côté.
    Left,
    Right,
    /// Mélange des deux voies.
    Mono,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ClipSound {
    /// En décibels.
    pub gain: Param,
    pub pan: Param,
    pub fade_in: Time,
    pub fade_out: Time,
    pub channels: Channels,
    /// Garder la hauteur de la voix quand la vitesse change.
    pub keep_pitch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Title {
    pub text: String,
    /// Vide : la police d'Open, livrée avec Vids.
    pub font: String,
    /// Hauteur du texte, en pour cent de la hauteur du cadre.
    pub size: f64,
    pub weight: u16,
    pub italic: bool,
    pub color: String,
    pub align: Align,
    /// En millièmes de cadratin.
    pub tracking: f64,
    pub line_height: f64,
    /// Largeur du bloc, en pour cent de celle du cadre.
    pub width: f64,
    /// Fond derrière le texte ; vide : aucun.
    pub back: String,
    pub back_opacity: f64,
    /// Marge du fond, en pour cent de la taille du texte.
    pub back_padding: f64,
    pub back_radius: f64,
    pub outline: String,
    /// En pour cent de la taille du texte.
    pub outline_width: f64,
    pub shadow: f64,
    /// Arrivée et départ (`effects::TITLE_MOVES`).
    pub enter: String,
    pub leave: String,
    pub enter_time: Time,
    pub leave_time: Time,
    /// Générique : le texte défile de bas en haut pendant toute la durée.
    pub roll: bool,
}

impl Default for Title {
    fn default() -> Self {
        Title {
            text: String::new(),
            font: String::new(),
            size: 9.0,
            weight: 700,
            italic: false,
            color: "#ffffff".into(),
            align: Align::Center,
            tracking: -20.0,
            line_height: 1.15,
            width: 84.0,
            back: String::new(),
            back_opacity: 100.0,
            back_padding: 40.0,
            back_radius: 25.0,
            outline: String::new(),
            outline_width: 6.0,
            shadow: 0.0,
            enter: String::new(),
            leave: String::new(),
            enter_time: Time::millis(500),
            leave_time: Time::millis(400),
            roll: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ShapeKind {
    #[default]
    Rect,
    Ellipse,
    Triangle,
    Star,
    Arrow,
    Line,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Shape {
    pub form: ShapeKind,
    /// En pour cent de la hauteur du cadre.
    pub width: f64,
    pub height: f64,
    pub radius: f64,
    /// Vide : pas de remplissage.
    pub fill: String,
    pub stroke: String,
    pub stroke_width: f64,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            form: ShapeKind::Rect,
            width: 40.0,
            height: 25.0,
            radius: 0.0,
            fill: "#ffffff".into(),
            stroke: String::new(),
            stroke_width: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Captions {
    pub items: Vec<Caption>,
    pub hidden: bool,
    /// Apparence commune ; `text` n'est pas utilisé.
    pub style: Arc<Title>,
    /// Hauteur du bas du texte, en pour cent du cadre depuis le bas.
    pub bottom: f64,
}

impl Default for Captions {
    fn default() -> Self {
        let style = Title {
            size: 5.2,
            weight: 600,
            back: "#000000".into(),
            back_opacity: 65.0,
            tracking: 0.0,
            ..Title::default()
        };
        Captions { items: vec![], hidden: false, style: Arc::new(style), bottom: 7.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Caption {
    pub id: Id,
    pub start: Time,
    pub end: Time,
    pub text: String,
}

// ─── Lecture ────────────────────────────────────────────────────────────────

/// Bornes de la vitesse : au-delà, l'image n'a plus de sens et le son devient du bruit.
pub const SPEED_MIN: f64 = 0.01;
pub const SPEED_MAX: f64 = 100.0;

impl Speed {
    pub fn is_normal(&self) -> bool {
        self.num == self.den && !self.reversed && !self.frozen && self.ramp.is_empty()
    }

    fn safe(&self) -> (i64, i64) {
        if self.num <= 0 || self.den <= 0 { (1, 1) } else { (self.num, self.den) }
    }

    /// Multiplicateur à l'instant `u` du clip.
    pub fn at(&self, u: Time) -> f64 {
        if self.frozen {
            0.0
        } else if self.ramp.is_empty() {
            let (n, d) = self.safe();
            n as f64 / d as f64
        } else {
            Param { v: 1.0, keys: self.ramp.clone() }.at(u).clamp(SPEED_MIN, SPEED_MAX)
        }
    }

    /// Temps de source parcouru entre deux instants du clip.
    pub fn advance(&self, a: Time, b: Time) -> Time {
        if self.frozen || a == b {
            return Time::ZERO;
        }
        if a > b {
            return -self.advance(b, a);
        }
        if self.ramp.is_empty() {
            let (n, d) = self.safe();
            // Les deux bouts sont arrondis séparément : deux moitiés d'un clip se recollent sans trou.
            return b.scale(n, d) - a.scale(n, d);
        }
        // Vitesse variable : intégrale par morceaux entre les images clés, avec assez de pas pour suivre les courbes.
        let p = Param { v: 1.0, keys: self.ramp.clone() };
        let primitive = |t: Time| -> f64 {
            let mut sum = 0.0;
            let origin = p.keys.first().map(|k| k.t).unwrap_or_default();
            let (lo, hi, sign) = if t < origin { (t, origin, -1.0) } else { (origin, t, 1.0) };
            let mut edges = vec![lo];
            edges.extend(p.keys.iter().map(|k| k.t).filter(|&k| k > lo && k < hi));
            edges.push(hi);
            for w in edges.windows(2) {
                let (x, y) = (w[0], w[1]);
                const STEPS: i64 = 32;
                let len = (y - x).0 as f64;
                for i in 0..STEPS {
                    let at = x + (y - x).scale(2 * i + 1, 2 * STEPS);
                    sum += p.at(at).clamp(SPEED_MIN, SPEED_MAX) * len / STEPS as f64;
                }
            }
            sum * sign
        };
        Time((primitive(b) - primitive(a)).round() as i64)
    }
}

impl Clip {
    pub fn end(&self) -> Time {
        self.start + self.duration
    }

    pub fn contains(&self, t: Time) -> bool {
        self.start <= t && t < self.end()
    }

    /// Temps du clip (celui des images clés) à un instant de la séquence.
    pub fn local(&self, t: Time) -> Time {
        t - self.start + self.lead
    }

    /// Longueur de média utilisée.
    pub fn source_len(&self) -> Time {
        self.speed.advance(self.lead, self.lead + self.duration)
    }

    /// Instant du média joué à un instant de la séquence.
    pub fn source_at(&self, t: Time) -> Time {
        let done = self.speed.advance(self.lead, self.local(t));
        if self.speed.reversed { self.source_in + self.source_len() - done } else { self.source_in + done }
    }

    pub fn media(&self) -> Option<Id> {
        match self.content {
            Content::Media { media } => Some(media),
            _ => None,
        }
    }

    pub fn nested(&self) -> Option<Id> {
        match self.content {
            Content::Sequence { sequence } | Content::Angle { sequence, .. } => Some(sequence),
            _ => None,
        }
    }

    /// Valeur réglable désignée par son chemin : `look.x`, `sound.gain`, `effect.12.exposure`, `mask.4.x`.
    pub fn param_mut(&mut self, path: &str) -> Option<&mut Param> {
        let mut parts = path.splitn(3, '.');
        match (parts.next()?, parts.next()?, parts.next()) {
            ("look", name, None) => {
                let l = &mut self.look;
                Some(match name {
                    "x" => &mut l.x,
                    "y" => &mut l.y,
                    "scale" => &mut l.scale,
                    "stretch" => &mut l.stretch,
                    "rotation" => &mut l.rotation,
                    "anchorX" => &mut l.anchor_x,
                    "anchorY" => &mut l.anchor_y,
                    "opacity" => &mut l.opacity,
                    "cropLeft" => &mut l.crop_left,
                    "cropTop" => &mut l.crop_top,
                    "cropRight" => &mut l.crop_right,
                    "cropBottom" => &mut l.crop_bottom,
                    _ => return None,
                })
            }
            ("sound", "gain", None) => Some(&mut self.sound.gain),
            ("sound", "pan", None) => Some(&mut self.sound.pan),
            ("effect", id, Some(name)) => {
                let id: Id = id.parse().ok()?;
                let e = self.effects.iter_mut().find(|e| e.id == id)?;
                match name.strip_prefix("mask.") {
                    Some(name) => e.mask.as_mut()?.param_mut(name),
                    None => e.param_mut(name),
                }
            }
            ("mask", id, Some(name)) => {
                let id: Id = id.parse().ok()?;
                self.masks.iter_mut().find(|m| m.id == id)?.param_mut(name)
            }
            _ => None,
        }
    }

    pub fn params_mut(&mut self) -> Vec<&mut Param> {
        let l = &mut self.look;
        let mut all = vec![
            &mut l.x,
            &mut l.y,
            &mut l.scale,
            &mut l.stretch,
            &mut l.rotation,
            &mut l.anchor_x,
            &mut l.anchor_y,
            &mut l.opacity,
            &mut l.crop_left,
            &mut l.crop_top,
            &mut l.crop_right,
            &mut l.crop_bottom,
            &mut self.sound.gain,
            &mut self.sound.pan,
        ];
        for m in &mut self.masks {
            all.extend(m.params_mut());
        }
        for e in &mut self.effects {
            all.extend(e.params.values_mut());
            if let Some(m) = &mut e.mask {
                all.extend(m.params_mut());
            }
        }
        all
    }
}

impl Mask {
    pub fn param_mut(&mut self, name: &str) -> Option<&mut Param> {
        Some(match name {
            "x" => &mut self.x,
            "y" => &mut self.y,
            "width" => &mut self.width,
            "height" => &mut self.height,
            "rotation" => &mut self.rotation,
            "feather" => &mut self.feather,
            "opacity" => &mut self.opacity,
            _ => return None,
        })
    }

    fn params_mut(&mut self) -> [&mut Param; 7] {
        [
            &mut self.x,
            &mut self.y,
            &mut self.width,
            &mut self.height,
            &mut self.rotation,
            &mut self.feather,
            &mut self.opacity,
        ]
    }
}

impl Effect {
    /// Le réglage demandé, créé à sa valeur de départ s'il n'a jamais été touché. `None` : l'effet n'a pas ce réglage.
    pub fn param_mut(&mut self, name: &str) -> Option<&mut Param> {
        let spec = crate::effects::find(&self.kind)?.params.iter().find(|p| p.id == name)?;
        Some(self.params.entry(name.to_owned()).or_insert_with(|| spec.default.into()))
    }

    pub fn value(&self, name: &str, t: Time) -> f64 {
        match self.params.get(name) {
            Some(p) => p.at(t),
            None => crate::effects::default_of(&self.kind, name),
        }
    }
}

impl Track {
    pub fn new(id: Id, name: &str) -> Track {
        Track { id, name: name.into(), ..Track::default() }
    }

    pub fn end(&self) -> Time {
        self.clips.last().map(|c| c.end()).unwrap_or_default()
    }

    /// Clip présent à cet instant.
    pub fn at(&self, t: Time) -> Option<&Arc<Clip>> {
        let i = self.clips.partition_point(|c| c.end() <= t);
        self.clips.get(i).filter(|c| c.start <= t)
    }

    pub fn index_of(&self, id: Id) -> Option<usize> {
        self.clips.iter().position(|c| c.id == id)
    }
}

impl Sequence {
    pub fn new(id: Id, name: &str, next_id: &mut Id) -> Sequence {
        let mut track = |name: &str| {
            let id = *next_id;
            *next_id += 1;
            Arc::new(Track::new(id, name))
        };
        let video = vec![track("V1"), track("V2"), track("V3")];
        let audio = vec![track("A1"), track("A2"), track("A3")];
        Sequence { id, name: name.into(), video, audio, auto: true, ..Sequence::default() }
    }

    pub fn tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        self.video.iter().chain(self.audio.iter())
    }

    pub fn tracks_mut(&mut self) -> impl Iterator<Item = &mut Arc<Track>> {
        self.video.iter_mut().chain(self.audio.iter_mut())
    }

    /// Fin du dernier clip. La musique s'arrête avec le reste : elle ne compte que si elle est seule.
    pub fn duration(&self) -> Time {
        let end = |music: bool| self.tracks().filter(|t| (t.role == Role::Music) == music).map(|t| t.end()).max();
        let clips = end(false).filter(|t| !t.is_zero()).or(end(true)).unwrap_or_default();
        let captions = if self.captions.hidden { None } else { self.captions.items.iter().map(|c| c.end).max() };
        clips.max(captions.unwrap_or_default())
    }

    pub fn is_empty(&self) -> bool {
        self.tracks().all(|t| t.clips.is_empty())
    }

    pub fn clip(&self, id: Id) -> Option<&Arc<Clip>> {
        self.tracks().flat_map(|t| t.clips.iter()).find(|c| c.id == id)
    }

    pub fn clips(&self) -> impl Iterator<Item = &Arc<Clip>> {
        self.tracks().flat_map(|t| t.clips.iter())
    }

    /// Une piste muette, ou écartée par le solo d'une autre, ne s'entend pas.
    pub fn audible(&self, track: &Track) -> bool {
        !track.muted && (track.solo || !self.audio.iter().any(|t| t.solo))
    }

    pub fn visible(&self, track: &Track) -> bool {
        !track.muted && (track.solo || !self.video.iter().any(|t| t.solo))
    }
}

impl Project {
    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn media(&self, id: Id) -> Option<&Arc<Media>> {
        self.media.iter().find(|m| m.id == id)
    }

    pub fn sequence(&self, id: Id) -> Option<&Arc<Sequence>> {
        self.sequences.iter().find(|s| s.id == id)
    }

    pub fn active(&self) -> Option<&Arc<Sequence>> {
        self.sequence(self.active)
    }

    pub fn sequence_mut(&mut self, id: Id) -> Option<&mut Sequence> {
        self.sequences.iter_mut().find(|s| s.id == id).map(Arc::make_mut)
    }

    /// `outer` contient-elle `inner`, directement ou non ? Une séquence ne peut pas se contenir elle-même.
    pub fn nests(&self, outer: Id, inner: Id) -> bool {
        fn walk(p: &Project, at: Id, inner: Id, depth: u32) -> bool {
            at == inner
                || (depth < 32
                    && p.sequence(at)
                        .is_some_and(|s| s.clips().filter_map(|c| c.nested()).any(|n| walk(p, n, inner, depth + 1))))
        }
        walk(self, outer, inner, 0)
    }

    /// Longueur du média ou de la séquence derrière un clip. `None` : sans limite (image, titre, couleur).
    pub fn source_duration(&self, content: &Content) -> Option<Time> {
        match content {
            Content::Media { media } => self.media(*media).filter(|m| m.kind != MediaKind::Image).map(|m| m.duration),
            Content::Sequence { sequence } | Content::Angle { sequence, .. } => {
                self.sequence(*sequence).map(|s| s.duration())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::Ease;

    #[test]
    fn source_time_follows_speed_direction_and_freeze() {
        let mut c =
            Clip { start: Time::secs(10), duration: Time::secs(4), source_in: Time::secs(1), ..Clip::default() };
        assert_eq!(c.source_at(Time::secs(12)), Time::secs(3));
        c.speed.num = 2;
        assert_eq!((c.source_len(), c.source_at(Time::secs(12))), (Time::secs(8), Time::secs(5)));
        c.speed.reversed = true;
        assert_eq!(c.source_at(Time::secs(10)), Time::secs(9));
        assert_eq!(c.source_at(Time::secs(14)), Time::secs(1));
        c.speed.frozen = true;
        assert_eq!(c.source_at(Time::secs(13)), Time::secs(1));
    }

    #[test]
    fn a_speed_ramp_adds_up_whatever_the_cut() {
        let key = |s, v| Key { t: Time::secs(s), v, ease: Ease::Linear };
        let s = Speed { ramp: vec![key(0, 1.0), key(2, 3.0)], ..Speed::default() };
        let all = s.advance(Time::ZERO, Time::secs(3));
        // 1 → 3 en 2 s : 4 s de source, puis 1 s à 3.
        assert!((all.as_secs() - 7.0).abs() < 1e-3, "{}", all.as_secs());
        let cut = s.advance(Time::ZERO, Time::millis(1300)) + s.advance(Time::millis(1300), Time::secs(3));
        assert!((cut - all).abs().as_secs() < 2e-3);
    }

    #[test]
    fn params_are_reached_by_path() {
        let mut c = Clip::default();
        c.effects.push(Effect { id: 7, kind: "grade".into(), ..Effect::default() });
        c.param_mut("effect.7.exposure").unwrap().v = 1.5;
        assert_eq!(c.effects[0].value("exposure", Time::ZERO), 1.5);
        assert_eq!(c.effects[0].value("contrast", Time::ZERO), 0.0);
        assert!(c.param_mut("effect.7.rien").is_none());
        assert!(c.param_mut("look.scale").is_some() && c.param_mut("sound.gain").is_some());
        assert!(c.param_mut("").is_none() && c.param_mut("look").is_none());
    }

    #[test]
    fn blend_ids_match_the_file_format() {
        for (b, id, _) in Blend::ALL {
            assert_eq!(serde_json::to_string(b).unwrap(), format!("\"{id}\""));
        }
    }
}
