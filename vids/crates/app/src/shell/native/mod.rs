//! Les fenêtres natives qui portent l'image des moniteurs. Sous Windows seulement ; le banc d'essai s'en passe.

#[cfg(all(windows, not(feature = "bench")))]
mod windows;
#[cfg(all(windows, not(feature = "bench")))]
pub use windows::Canvas;

#[cfg(any(not(windows), feature = "bench"))]
mod headless;
#[cfg(any(not(windows), feature = "bench"))]
pub use headless::Canvas;
