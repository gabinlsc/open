use serde::Serialize;
use ts_rs::TS;

/// Erreur renvoyée à l'interface : un code stable (pour réagir) et un message (pour l'afficher).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn new(code: &'static str, message: impl ToString) -> ApiError {
        ApiError { code, message: message.to_string() }
    }
}

impl From<openvids_core::EditError> for ApiError {
    fn from(e: openvids_core::EditError) -> Self {
        // « Rien à faire » n'est pas une erreur : l'interface se tait.
        ApiError::new(if e == openvids_core::EditError::Nothing { "nothing" } else { "edit" }, e)
    }
}
impl From<openvids_core::file::FileError> for ApiError {
    fn from(e: openvids_core::file::FileError) -> Self {
        ApiError::new("file", e)
    }
}
impl From<openvids_speech::SpeechError> for ApiError {
    fn from(e: openvids_speech::SpeechError) -> Self {
        ApiError::new("speech", e)
    }
}
impl From<openvids_media::MediaError> for ApiError {
    fn from(e: openvids_media::MediaError) -> Self {
        ApiError::new("media", e)
    }
}
impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        let m = match e.kind() {
            StorageFull => "Il n'y a plus assez de place sur le disque.",
            PermissionDenied => "Vids n'a pas le droit d'écrire à cet endroit.",
            NotFound => "Le fichier est introuvable.",
            _ => "Le fichier n'a pas pu être lu ou écrit.",
        };
        ApiError::new("io", m)
    }
}
