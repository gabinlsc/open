//! Un montage qui passe d'un logiciel à l'autre. Chaque format connaît des choses différentes : tout passe par un
//! montage réduit à ce que les trois savent dire (`Montage`), et l'on dit ce qui reste derrière (`Left`).

mod edl;
mod fcp;
mod model;
mod otio;
mod url;

pub use edl::{shortened, time_of};
pub use model::{Cut, File, Lane, Left, Mark, Montage};

use thiserror::Error;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeError {
    #[error("Ce fichier n'est pas un montage que Vids sache lire.")]
    Unknown,
    #[error("Ce fichier de montage est abîmé ou incomplet.")]
    Damaged,
    #[error("Ce montage est vide.")]
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Otio,
    Fcp,
    Edl,
}

impl Kind {
    pub fn from_extension(ext: &str) -> Option<Kind> {
        match ext.to_ascii_lowercase().as_str() {
            "otio" => Some(Kind::Otio),
            "xml" => Some(Kind::Fcp),
            "edl" => Some(Kind::Edl),
            _ => None,
        }
    }
}

pub fn write(m: &Montage, kind: Kind) -> String {
    match kind {
        Kind::Otio => otio::write(m),
        Kind::Fcp => fcp::write(m),
        Kind::Edl => edl::write(m),
    }
}

/// `rate` : cadence à supposer quand le format ne la dit pas (EDL).
pub fn read(text: &str, kind: Kind, rate: openvids_core::FrameRate) -> Result<Montage, ExchangeError> {
    let m = match kind {
        Kind::Otio => otio::read(text),
        Kind::Fcp => fcp::read(text),
        Kind::Edl => edl::read(text, rate),
    }?;
    if m.video.iter().chain(&m.audio).all(|l| l.cuts.is_empty()) { Err(ExchangeError::Empty) } else { Ok(m) }
}

#[cfg(test)]
mod tests;
