//! Stabilisation : correction du tremblement, à partir de l'analyse du mouvement faite d'avance.

use openvids_core::{Effect, Time};
use openvids_gpu::Motion;

pub fn motion(_e: &Effect, _t: Time, _u: Time) -> Option<Motion> {
    None
}
