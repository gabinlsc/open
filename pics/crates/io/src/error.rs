use std::io::ErrorKind;

use thiserror::Error;

/// Le texte est montré tel quel : il dit ce qui ne va pas à quelqu'un qui ne programme pas. La cause exacte reste
/// disponible par `source()`.
#[derive(Debug, Error)]
pub enum IoError {
    #[error("{}", file_problem(.0))]
    Io(#[from] std::io::Error),
    #[error("{}", image_problem(.0))]
    Image(#[from] image::ImageError),
    #[error("cette image est abîmée, ou son format n'est pas pris en charge")]
    Unreadable,
    #[error("cette image est trop grande")]
    TooLarge,
    #[error("{}", archive_problem(.0))]
    Zip(#[from] zip::result::ZipError),
    #[error("ce projet .ocv est abîmé")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Core(#[from] openpics_core::CoreError),
    #[error("format non pris en charge : {0}")]
    UnsupportedFormat(String),
    #[error("ce projet .ocv est abîmé : {0}")]
    Invalid(String),
    #[error("créé par une version plus récente d'OpenPics (schéma {found}, cette version lit jusqu'au schéma {known})")]
    TooRecent { found: u32, known: u32 },
}

fn file_problem(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => "fichier ou dossier introuvable".into(),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "l'accès à ce fichier est refusé".into(),
        ErrorKind::StorageFull => "il n'y a plus de place sur le disque".into(),
        ErrorKind::UnexpectedEof => "ce fichier est incomplet".into(),
        _ => format!("erreur de fichier : {e}"),
    }
}

fn image_problem(e: &image::ImageError) -> String {
    match e {
        image::ImageError::IoError(e) if e.kind() != ErrorKind::InvalidData => file_problem(e),
        image::ImageError::Limits(_) => "cette image est trop grande".into(),
        _ => "cette image est abîmée, ou son format n'est pas pris en charge".into(),
    }
}

fn archive_problem(e: &zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::Io(e) if !matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::UnexpectedEof) => {
            file_problem(e)
        }
        _ => "ce projet .ocv est abîmé".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_plain_words() {
        let io = |k: ErrorKind| IoError::from(std::io::Error::from(k)).to_string();
        assert_eq!(io(ErrorKind::NotFound), "fichier ou dossier introuvable");
        assert_eq!(io(ErrorKind::PermissionDenied), "l'accès à ce fichier est refusé");
        let not_a_zip = zip::ZipArchive::new(std::io::Cursor::new(b"non")).err().unwrap();
        assert_eq!(IoError::from(not_a_zip).to_string(), "ce projet .ocv est abîmé");
        let not_an_image = image::load_from_memory(b"non").err().unwrap();
        assert!(IoError::from(not_an_image).to_string().starts_with("cette image est abîmée"));
    }
}
