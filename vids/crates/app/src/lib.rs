//! Application OpenVids : moteur de lecture et d'export, projet ouvert, moniteurs (portables), et coque Tauri (Windows).

pub mod dto;
pub mod engine;
pub mod error;
pub mod exchange;
pub mod gestures;
pub mod handles;
pub mod paint;
pub mod prefs;
pub mod recents;
pub mod recovery;
pub mod session;
pub mod studio;

#[cfg(any(feature = "shell", feature = "bench"))]
#[cfg_attr(feature = "bench", allow(dead_code))]
pub mod shell;
