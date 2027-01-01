//! Préférences : un fichier JSON local, jamais envoyé nulle part.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::dto::ThemeChoice;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Prefs {
    pub theme: ThemeChoice,
    /// Mode Expert : tous les panneaux.
    pub expert: bool,
    /// Se servir de la carte graphique pour décoder et encoder.
    pub hardware: bool,
    /// Finesse de l'aperçu : 1 entière, 2 moitié, 4 quart.
    pub quality: u8,
    /// Copies légères créées toutes seules pour les vidéos lourdes.
    pub proxies: bool,
    pub volume: f32,
    /// Projets récents, du plus récent au plus ancien. Ils ne quittent jamais la machine.
    #[ts(type = "string[]")]
    pub recent: Vec<PathBuf>,
    /// OpenPics, quand il n'est pas là où on l'attend.
    #[ts(type = "string | null")]
    pub pics: Option<PathBuf>,
    /// Ce que l'interface veut retrouver : raccourcis, espaces de travail, préréglages. Elle seule sait le lire.
    #[ts(type = "Record<string, unknown>")]
    pub ui: serde_json::Map<String, serde_json::Value>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            theme: ThemeChoice::System,
            expert: false,
            hardware: true,
            quality: 1,
            proxies: false,
            volume: 1.0,
            recent: Vec::new(),
            pics: None,
            ui: serde_json::Map::new(),
        }
    }
}

impl Prefs {
    /// Un fichier absent, illisible ou corrompu redonne les valeurs par défaut : une préférence cassée ne doit jamais
    /// empêcher de démarrer.
    pub fn load(path: &Path) -> Prefs {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_whole(path, &serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)
    }
}

/// Écrit à côté puis remplace : une coupure de courant laisse l'ancien fichier ou le nouveau, jamais un morceau.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = dir.join(name);
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Mode portable : un fichier `portable` à côté de l'exécutable range les données dans `data/` à côté de lui, et rien
/// n'est écrit ailleurs sur la machine.
pub fn config_dir(exe_dir: Option<&Path>, default_dir: PathBuf) -> PathBuf {
    match exe_dir {
        Some(dir) if dir.join("portable").exists() => dir.join("data"),
        _ => default_dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults_on_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/prefs.json");
        assert_eq!(Prefs::load(&p).theme, ThemeChoice::System);
        let prefs = Prefs { theme: ThemeChoice::Dark, expert: true, ..Prefs::default() };
        prefs.save(&p).unwrap();
        assert!(Prefs::load(&p).expert);
        std::fs::write(&p, br#"{"theme":"light"}"#).unwrap();
        let back = Prefs::load(&p);
        assert!(back.theme == ThemeChoice::Light && back.hardware);
        std::fs::write(&p, b"{ not json").unwrap();
        assert_eq!(Prefs::load(&p).theme, ThemeChoice::System);
        assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn portable_flag_redirects_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let default = PathBuf::from("/appdata");
        assert_eq!(config_dir(Some(dir.path()), default.clone()), default);
        std::fs::write(dir.path().join("portable"), b"").unwrap();
        assert_eq!(config_dir(Some(dir.path()), default), dir.path().join("data"));
    }
}
