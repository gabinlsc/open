//! Types échangés avec l'interface. Les définitions TypeScript sont générées (ts-rs) dans `ui/src/gen/`.

use std::sync::Arc;

use openvids_core::effects::{EffectSpec, Named};
use openvids_core::history::HistoryView;
use openvids_core::{Blend, Id, Project, Time};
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
