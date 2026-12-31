//! Application OpenPics : logique de session (portable) et coque Tauri (Windows).

pub mod batch;
pub mod dto;
pub mod error;
pub mod frame;
pub mod prefs;
pub mod recents;
pub mod recovery;
pub mod saved_actions;
pub mod session;

#[cfg(any(feature = "shell", feature = "bench"))]
#[cfg_attr(feature = "bench", allow(dead_code))]
pub mod shell;
