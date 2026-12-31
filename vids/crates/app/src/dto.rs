//! Types échangés avec l'interface. Les définitions TypeScript sont générées (ts-rs) dans `ui/src/gen/`.

use std::collections::HashMap;
use std::sync::Arc;

use openvids_core::effects::{EffectSpec, Named};
use openvids_core::history::HistoryView;
use openvids_core::{Blend, Clip, Id, Project, Sequence, Time, Track};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::prefs::Prefs;

/// Projet et état d'enregistrement : tout ce que l'interface affiche en découle.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Snapshot {
    pub project: Arc<Project>,
    #[ts(type = "number")]
    pub revision: u64,
    pub path: Option<String>,
    pub name: String,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub history: HistoryView,
    /// Médias dont le fichier est introuvable.
    pub missing: Vec<Id>,
}

/// Un clip tel quel, ou le numéro d'un clip que l'interface a déjà.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum Piece {
    Same(Id),
    New(Arc<Clip>),
}

/// La séquence pendant un geste : seulement ce qui a changé. Une heure de montage pèse des mégaoctets, un plan qu'on
/// déplace quelques centaines d'octets.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Sketch {
    /// Pistes sans leurs clips.
    pub sequence: Sequence,
    /// Clips de chaque piste, image puis son.
    pub clips: Vec<Vec<Piece>>,
}

impl Sketch {
    pub fn new(was: &Sequence, now: &Sequence) -> Sketch {
        let known: HashMap<Id, &Arc<Clip>> =
            was.video.iter().chain(&was.audio).flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
        let clips = now.video.iter().chain(&now.audio).map(|t| {
            let same = |c: &Arc<Clip>| known.get(&c.id).is_some_and(|k| Arc::ptr_eq(k, c) || *k == c);
            t.clips.iter().map(|c| if same(c) { Piece::Same(c.id) } else { Piece::New(c.clone()) }).collect()
        });
        let bare = |t: &Arc<Track>| {
            let mut t = Track::clone(t);
            t.clips.clear();
            Arc::new(t)
        };
        Sketch {
            clips: clips.collect(),
            sequence: Sequence {
                video: now.video.iter().map(bare).collect(),
                audio: now.audio.iter().map(bare).collect(),
                ..now.clone()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Which {
    #[default]
    Program,
    Source,
}

impl Which {
    pub const ALL: [Which; 2] = [Which::Program, Which::Source];
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Où en est la lecture. Envoyé à chaque image montrée.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Tick {
    pub monitor: Which,
    pub t: Time,
    /// Vitesse ; rien : en pause.
    pub speed: Option<f64>,
    /// Crêtes par piste, puis générale : gauche, droite.
    pub levels: Vec<(Id, f32, f32)>,
    pub master: (f32, f32),
    pub lufs: Option<Lufs>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Lufs {
    pub momentary: f64,
    pub short: f64,
    pub integrated: f64,
    pub peak: f64,
}

/// Fenêtre d'un moniteur, en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanvasRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ResolvedTheme {
    #[default]
    Light,
    Dark,
}

/// Ce qui s'est passé sur l'image d'un moniteur, que l'interface doit savoir.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum CanvasEvent {
    /// Un clic, où qu'il soit : ce qu'on tapait est fini.
    Press {
        monitor: Which,
    },
    Select {
        id: Option<Id>,
    },
    /// Double-clic sur un titre.
    EditText {
        id: Id,
    },
    /// Clic droit, en pixels de la fenêtre native.
    Menu {
        monitor: Which,
        x: f64,
        y: f64,
    },
    /// Zoom changé à la molette.
    Zoom {
        monitor: Which,
        zoom: Option<f64>,
    },
    /// Couleur prélevée.
    Color {
        color: String,
    },
    /// Clic du mode multicaméra.
    Angle {
        angle: u32,
    },
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentDto {
    pub path: String,
    pub name: String,
    pub has_thumb: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecoveryDto {
    pub name: String,
    pub file: String,
    pub path: Option<String>,
    /// Secondes depuis la dernière copie.
    #[ts(type = "number")]
    pub age: u64,
}

/// Résultat d'une importation.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Imported {
    pub ids: Vec<Id>,
    /// Clips posés dans la séquence.
    pub select: Vec<Id>,
    /// « film.avi » : raison.
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum JobState {
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QuietSettings {
    /// En décibels ; rien : celui que Vids conseille.
    pub threshold: Option<f32>,
    /// Les pauses plus courtes restent.
    pub least: Time,
    /// Ce qu'on garde de chaque côté des mots.
    pub margin: Time,
}

/// Les silences du montage, et de quoi les dessiner.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Quiet {
    pub advised: f32,
    pub ranges: Vec<(Time, Time)>,
    pub removed: Time,
    pub length: Time,
    /// Durée d'une barre.
    pub span: Time,
    /// De 0 (rien) à 255 (0 dB) : 72 dB en tout.
    pub bars: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobDto {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub state: JobState,
    pub done: f64,
    pub left: Option<f64>,
    pub error: Option<String>,
    #[ts(type = "number")]
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppStatus {
    pub version: String,
    pub portable: bool,
    pub gpu_error: Option<String>,
    pub prefs: Prefs,
}

/// Ce que le moteur sait faire : l'interface n'en garde aucune liste.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Catalog {
    pub effects: &'static [EffectSpec],
    pub transitions: &'static [Named],
    pub crossfades: &'static [Named],
    pub title_moves: &'static [Named],
    pub blends: Vec<(Blend, &'static str)>,
    /// Encodeurs de la carte graphique, par format.
    pub hardware: Vec<(String, String)>,
}

/// Une chose qui ne passe pas dans un autre logiciel, et combien de fois.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Left {
    pub what: &'static str,
    pub count: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sketch_only_carries_what_changed() {
        let clip = |id: Id, at: i64| Arc::new(Clip { id, start: Time::secs(at), ..Default::default() });
        let track = |id, clips| Arc::new(Track { id, clips, ..Default::default() });
        let (a, b) = (track(1, vec![clip(10, 0), clip(11, 1)]), track(2, vec![clip(20, 0)]));
        let was = Sequence { video: vec![a.clone()], audio: vec![b.clone()], ..Default::default() };
        let moved = track(1, vec![clip(10, 0), clip(11, 5), clip(12, 9)]);
        let s = Sketch::new(&was, &Sequence { video: vec![moved], audio: vec![b], ..Default::default() });
        let new = |id, at| Piece::New(clip(id, at));
        assert_eq!(s.clips, [vec![Piece::Same(10), new(11, 5), new(12, 9)], vec![Piece::Same(20)]]);
        assert!(s.sequence.video.iter().chain(&s.sequence.audio).all(|t| t.clips.is_empty()));
    }
}
