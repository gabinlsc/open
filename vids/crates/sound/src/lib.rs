//! Le son d'une séquence, bloc par bloc. L'aperçu et l'export passent par le même `Mixer` : ils s'entendent pareil.

mod dsp;
mod loudness;
mod mixer;
mod read;
pub mod sync;

pub use loudness::{Loudness, Meter};
pub use mixer::{Level, Levels, Mixer};
pub use read::Sounds;

/// Longueur des blocs rendus par `Sounds`, en échantillons.
pub const CHUNK: usize = 32_768;

pub fn db(v: f64) -> f64 {
    10f64.powf(v / 20.0)
}

pub fn to_db(v: f64) -> f64 {
    if v <= 1e-9 { -180.0 } else { 20.0 * v.log10() }
}
