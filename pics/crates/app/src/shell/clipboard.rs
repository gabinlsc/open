//! Presse-papiers du système. Ce qu'OpenPics a copié lui-même revient par la session, calque entier compris ; ici, on
//! ne lit que ce qui vient d'ailleurs.

use std::path::PathBuf;

pub enum Content {
    /// Largeur, hauteur, pixels RGBA.
    Image(u32, u32, Vec<u8>),
    Files(Vec<PathBuf>),
    Text(String),
}

#[cfg(windows)]
mod system {
    use super::Content;
    use std::borrow::Cow;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;

    /// Numéro du presse-papiers juste après notre dernière copie : s'il n'a pas bougé, son contenu est le nôtre.
    static OURS: AtomicU32 = AtomicU32::new(0);

    fn sequence() -> u32 {
        // SAFETY: simple lecture, sans argument.
        unsafe { GetClipboardSequenceNumber() }
    }

    pub fn set_image(w: u32, h: u32, rgba: Vec<u8>) {
        let image = arboard::ImageData { width: w as usize, height: h as usize, bytes: Cow::Owned(rgba) };
        // Presse-papiers occupé par une autre application : la copie reste collable ici.
        let _ = arboard::Clipboard::new().and_then(|mut c| c.set_image(image));
        OURS.store(sequence(), Ordering::Relaxed);
    }

    pub fn foreign() -> Option<Content> {
        if sequence() == OURS.load(Ordering::Relaxed) {
            return None;
        }
        let mut c = arboard::Clipboard::new().ok()?;
        if let Ok(files) = c.get().file_list() {
            if !files.is_empty() {
                return Some(Content::Files(files));
            }
        }
        if let Ok(i) = c.get_image() {
            return Some(Content::Image(i.width as u32, i.height as u32, i.bytes.into_owned()));
        }
        c.get_text().ok().filter(|t| !t.trim().is_empty()).map(Content::Text)
    }
}

#[cfg(not(windows))]
mod system {
    use super::Content;

    pub fn set_image(_w: u32, _h: u32, _rgba: Vec<u8>) {}

    pub fn foreign() -> Option<Content> {
        None
    }
}

pub use system::{foreign, set_image};
