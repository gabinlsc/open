//! Lecture et écriture des médias avec FFmpeg. Seul crate d'OpenVids à contenir de l'`unsafe` pour FFmpeg : dehors, on ne
//! voit que des types sûrs. Rien ici ne parle au réseau : nos bibliothèques sont construites sans.
#![allow(clippy::missing_safety_doc)]

mod audio;
mod comb;
mod encode;
mod ff;
mod light;
mod motion;
mod pictures;
mod probe;
mod reserve;
mod scenes;
mod small;
mod still;
mod video;

pub use audio::{AudioReader, CHUNK, Chunk, Peaks, peaks};
pub use encode::{
    AudioCodec, AudioSettings, Container, Encoder, Planes, Settings, VideoCodec, VideoSettings, hardware_encoders,
};
pub use ff::{Frame, Matrix, Pixels, Plane, versions};
pub use light::light;
pub use motion::{Step, motion};
pub use pictures::{Gif, Stills, to_ocv, write_ocv};
pub use probe::{is_still, probe, timecode};
pub use scenes::{Cuts, cuts};
pub use small::{Small, small_frame, small_still};
pub use still::{Still, read_still};
pub use video::VideoReader;

use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MediaError {
    #[error("Le fichier est introuvable : {0}")]
    Missing(PathBuf),
    #[error("Ce fichier ne contient ni vidéo, ni son, ni image que Vids sache lire.")]
    Unsupported,
    #[error("Le fichier est abîmé ou incomplet.")]
    Damaged,
    #[error("Il n'y a plus assez de place sur le disque.")]
    DiskFull,
    #[error("Vids n'a pas le droit d'écrire à cet endroit.")]
    Denied,
    #[error("Il n'y a plus assez de mémoire.")]
    Memory,
    #[error("Cet encodeur n'est pas disponible sur cet ordinateur.")]
    NoEncoder,
    #[error("Le fichier n'a pas pu être écrit.")]
    Write,
    /// Détail technique, pour le journal.
    #[error("La vidéo n'a pas pu être traitée ({0}).")]
    Codec(String),
}

pub type Result<T, E = MediaError> = std::result::Result<T, E>;
