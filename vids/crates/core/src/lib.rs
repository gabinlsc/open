//! Cœur d'OpenVids. Pur calcul : ni fichier, ni carte graphique, ni son. Se teste partout.

pub mod edit;
pub mod effects;
pub mod file;
pub mod history;
pub mod lane;
pub mod model;
pub mod param;
pub mod place;
pub mod plan;
pub mod quiet;
pub mod subtitles;
pub mod time;

pub use edit::{Done, EditError, Op};
pub use history::History;
pub use model::*;
pub use param::{Ease, Key, Param};
pub use time::{FrameRate, TICKS_PER_SECOND, Time};
