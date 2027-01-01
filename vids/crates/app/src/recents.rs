//! Projets récents de l'écran d'accueil : une liste dans les préférences, une vignette par projet à côté.

use std::path::{Path, PathBuf};

use crate::dto::RecentDto;
use crate::prefs::write_whole;

pub const MAX_RECENT: usize = 12;
pub const THUMB_HEIGHT: u32 = 200;

/// Met `path` en tête de liste ; renvoie les projets sortis de la liste, dont la vignette ne sert plus.
pub fn push(list: &mut Vec<PathBuf>, path: &Path) -> Vec<PathBuf> {
    list.retain(|p| p != path);
    list.insert(0, path.to_owned());
    list.split_off(list.len().min(MAX_RECENT))
}

pub fn thumb_file(dir: &Path, path: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    path.hash(&mut h);
    dir.join(format!("{:016x}.jpg", h.finish()))
}

pub fn write_thumb(dir: &Path, path: &Path, jpeg: &[u8]) {
    // Une vignette qui manque n'empêche rien.
    let _ = write_whole(&thumb_file(dir, path), jpeg);
}

/// Projets récents qui existent encore : un fichier déplacé ou supprimé n'est pas proposé.
pub fn list(recent: &[PathBuf], dir: &Path) -> Vec<RecentDto> {
    recent
        .iter()
        .filter(|p| p.is_file())
        .map(|p| RecentDto {
            path: p.display().to_string(),
            name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            has_thumb: thumb_file(dir, p).is_file(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_project_comes_first_once_and_the_list_stays_short() {
        let mut l = Vec::new();
        for i in 0..MAX_RECENT {
            assert!(push(&mut l, Path::new(&format!("{i}.ovid"))).is_empty());
        }
        assert!(push(&mut l, Path::new("3.ovid")).is_empty());
        assert_eq!((l[0].as_path(), l.len()), (Path::new("3.ovid"), MAX_RECENT));
        assert_eq!(push(&mut l, Path::new("neuf.ovid")), [PathBuf::from("0.ovid")]);
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a.ovid"), d.path().join("perdu.ovid"));
        std::fs::write(&a, b"x").unwrap();
        write_thumb(d.path(), &a, b"jpeg");
        let l = list(&[b, a], d.path());
        assert_eq!((l.len(), l[0].name.as_str(), l[0].has_thumb), (1, "a", true));
    }
}
