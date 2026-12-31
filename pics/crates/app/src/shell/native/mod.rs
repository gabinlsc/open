//! Fenêtre native qui porte le canvas (option A de l'architecture : fenêtre enfant + swapchain
//! wgpu). Sous Windows seulement ; ailleurs l'application démarre sans canvas et l'indique.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Canvas;
#[cfg(all(windows, not(feature = "bench")))]
pub use windows::missing_webview;

#[cfg(all(not(windows), feature = "bench"))]
mod headless;
#[cfg(all(not(windows), feature = "bench"))]
pub use headless::Canvas;

#[cfg(all(not(windows), not(feature = "bench")))]
mod unsupported;
#[cfg(all(not(windows), not(feature = "bench")))]
pub use unsupported::Canvas;
