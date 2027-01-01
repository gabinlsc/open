//! Lecture et export. Rien ici ne connaît l'interface : tout se teste sans fenêtre.

pub mod backstage;
pub mod bank;
pub mod export;
pub mod level;
pub mod player;
pub mod quiet;
pub mod renders;
pub mod sounds;
pub mod steady;
pub mod sync;
pub mod thumbs;
pub mod transcribe;
pub mod voice;

use std::collections::HashMap;
use std::path::PathBuf;

use openvids_core::{Id, Media, MediaKind, Project};

/// Fichier à lire pour chaque média : l'original, ou sa copie légère.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub path: PathBuf,
    pub kind: MediaKind,
    pub sound: bool,
    /// Compte les modifications du fichier par un autre logiciel.
    pub age: u32,
}

pub type Files = HashMap<Id, File>;

/// `proxy` donne la copie légère d'un média, s'il en a une et qu'on veut s'en servir.
pub fn files(p: &Project, proxy: &dyn Fn(&Media) -> Option<PathBuf>) -> Files {
    p.media
        .iter()
        .map(|m| {
            let path = proxy(m).unwrap_or_else(|| PathBuf::from(&m.path));
            (m.id, File { path, kind: m.kind, sound: m.audio.is_some(), age: 0 })
        })
        .collect()
}
