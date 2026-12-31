//! Fichiers récents de l'écran d'accueil : une liste dans les préférences, une vignette par fichier à côté.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use openpics_core::TileGrid;

use crate::dto::RecentDto;

pub const MAX_RECENT: usize = 12;
pub const THUMB_SIDE: u32 = 360;

/// Met `path` en tête de liste ; renvoie les fichiers sortis de la liste, dont la vignette ne sert plus.
pub fn push(list: &mut Vec<PathBuf>, path: &Path) -> Vec<PathBuf> {
    list.retain(|p| p != path);
    list.insert(0, path.to_owned());
    list.split_off(list.len().min(MAX_RECENT))
}

pub fn thumb_file(dir: &Path, path: &Path) -> PathBuf {
    let mut h = std::hash::DefaultHasher::new();
    path.hash(&mut h);
    dir.join(format!("{:016x}.png", h.finish()))
}

pub fn write_thumb(dir: &Path, path: &Path, image: &TileGrid) -> Result<(), openpics_io::IoError> {
    std::fs::create_dir_all(dir)?;
    let size = openpics_core::Size::new(image.width(), image.height());
    let mut doc = openpics_core::Document::new(openpics_core::DocId(0), "vignette", size)?;
    if let Some(l) = doc.layers.first_mut() {
        l.pixels = image.clone();
    }
    let bytes = openpics_io::encode(&doc, openpics_io::Format::Png, &openpics_io::ExportOptions::default())?;
    openpics_io::write_bytes(&thumb_file(dir, path), &bytes)
}

/// Fichiers récents qui existent encore : un fichier déplacé ou supprimé n'est pas proposé.
pub fn list(recent: &[PathBuf], dir: &Path) -> Vec<RecentDto> {
    recent
        .iter()
        .filter(|p| p.is_file())
        .map(|p| RecentDto {
            path: p.display().to_string(),
            name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            has_thumb: thumb_file(dir, p).is_file(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_file_comes_first_once_and_the_list_stays_short() {
        let mut l = Vec::new();
        for i in 0..MAX_RECENT {
            assert!(push(&mut l, Path::new(&format!("{i}.png"))).is_empty());
        }
        assert!(push(&mut l, Path::new("3.png")).is_empty());
        assert_eq!((l[0].as_path(), l.len()), (Path::new("3.png"), MAX_RECENT));
        assert_eq!(push(&mut l, Path::new("neuf.png")), [PathBuf::from("0.png")]);
    }

    #[test]
    fn only_existing_files_are_listed_with_their_thumbnail() {
        let d = tempfile::tempdir().unwrap();
        let thumbs = d.path().join("vignettes");
        let (a, b) = (d.path().join("a.png"), d.path().join("perdu.png"));
        std::fs::write(&a, b"x").unwrap();
        write_thumb(&thumbs, &a, &TileGrid::from_rgba8(2, 1, &[9; 8]).unwrap()).unwrap();
        let l = list(&[b, a.clone()], &thumbs);
        assert_eq!((l.len(), l[0].name.as_str(), l[0].has_thumb), (1, "a.png", true));
        let back = openpics_io::read_image(&thumb_file(&thumbs, &a)).unwrap();
        assert_eq!((back.width(), back.height()), (2, 1));
    }
}
