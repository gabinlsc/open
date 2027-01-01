//! Moteur d'image d'OpenVids. `Compositor::picture` compose une image décrite par `openvids_core::plan` ; l'aperçu
//! l'affiche, l'export la relit. C'est la même image.

mod compose;
mod device;
mod effects;
mod lut;
mod output;
mod screen;
mod source;
pub mod text;

use thiserror::Error;

pub use compose::Compositor;
pub use device::{Gpu, Tex, WindowTarget};
pub use output::{PlanesData, Reading};
pub use screen::{Screen, Stroke, View};
pub use source::{Images, Motion, Pixels, Source};

#[derive(Debug, Error, Clone, PartialEq)]
pub enum GpuError {
    #[error("aucune carte graphique compatible n'a été trouvée : {0}")]
    NoAdapter(String),
    /// Pilote mis à jour, mise en veille, carte bloquée : Windows l'a redémarrée. Tout est à rouvrir.
    #[error("la carte graphique a redémarré")]
    Lost,
    #[error("la carte graphique a refusé une opération : {0}")]
    Device(String),
    #[error("impossible d'afficher l'image : {0}")]
    Surface(String),
    #[error("l'image calculée est illisible : {0}")]
    Readback(String),
    #[error("{0}")]
    Lut(&'static str),
}

pub use lut::{curve, read as read_lut};
