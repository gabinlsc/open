//! Récupération après plantage : le projet modifié est recopié régulièrement dans un dossier à part, et la copie part
//! dès qu'il est enregistré ou fermé. Au démarrage, ce qui reste est la trace d'une fermeture anormale.

use std::path::{Path, PathBuf};

use openvids_core::{Project, file};
use serde::{Deserialize, Serialize};

use crate::dto::RecoveryDto;
use crate::prefs::write_whole;

#[derive(Serialize, Deserialize)]
struct Copy {
    name: String,
    path: Option<PathBuf>,
    /// Le fichier `.ovid` tel qu'il aurait été écrit.
    project: String,
}

/// Une copie par fenêtre ouverte.
pub fn file_for(dir: &Path) -> PathBuf {
    dir.join(format!("{}.secours", std::process::id()))
}

pub fn write(dir: &Path, name: &str, path: Option<&Path>, project: &Project) -> std::io::Result<()> {
    let text = file::encode(project).map_err(std::io::Error::other)?;
    let copy = Copy { name: name.into(), path: path.map(Path::to_owned), project: text };
    write_whole(&file_for(dir), &serde_json::to_vec(&copy).map_err(std::io::Error::other)?)
}

fn read(path: &Path) -> Option<Copy> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Copies laissées par des sessions mortes.
pub fn list(dir: &Path) -> Vec<RecoveryDto> {
    let Ok(read_dir) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<RecoveryDto> = read_dir
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "secours") && *p != file_for(dir) && !alive(p))
        .filter_map(|p| {
            let c = read(&p)?;
            let age = p.metadata().ok()?.modified().ok()?.elapsed().map_or(0, |d| d.as_secs());
            let file = p.file_name()?.to_str()?.to_owned();
            Some(RecoveryDto { name: c.name, file, path: c.path.map(|p| p.display().to_string()), age })
        })
        .collect();
    out.sort_by_key(|r| r.age);
    out
}

/// Une autre fenêtre de Vids est-elle en train de travailler sur cette copie ?
fn alive(p: &Path) -> bool {
    let id: Option<u32> = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok());
    id.is_some_and(running)
}

#[cfg(all(windows, feature = "shell"))]
fn running(id: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    // SAFETY: poignée ouverte puis fermée ici, tampon à nous.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if h.is_null() {
            return false;
        }
        let mut code = 0;
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok =
            GetExitCodeProcess(h, &mut code) != 0 && QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        // Windows réutilise les numéros : il faut que ce soit bien Vids.
        let name = String::from_utf16_lossy(name.get(..len as usize).unwrap_or_default()).to_lowercase();
        ok && code == 259 && name.contains("openvids")
    }
}
#[cfg(not(all(windows, feature = "shell")))]
fn running(id: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{id}/cmdline")).is_ok_and(|c| c.contains("banc"))
}

/// Un nom de fichier venu de l'interface ne doit jamais sortir du dossier.
fn resolve(dir: &Path, file: &str) -> Option<PathBuf> {
    let ok = !file.is_empty() && !file.contains(['/', '\\', ':']) && !file.contains("..") && file.ends_with(".secours");
    ok.then(|| dir.join(file))
}

/// Projet, nom et emplacement d'origine.
pub fn load(dir: &Path, file: &str) -> Result<(Project, String, Option<PathBuf>), file::FileError> {
    let c = resolve(dir, file).and_then(|p| read(&p)).ok_or(file::FileError::NotAProject)?;
    Ok((file::decode(&c.project)?, c.name, c.path))
}

pub fn discard(dir: &Path, file: &str) {
    if let Some(p) = resolve(dir, file) {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_project_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let p = Project { name: "Vacances".into(), ..Project::default() };
        write(d, "Vacances", Some(Path::new("/films/v.ovid")), &p).unwrap();
        // La nôtre n'est pas à récupérer.
        assert!(list(d).is_empty());
        std::fs::rename(file_for(d), d.join("999999999.secours")).unwrap();
        let l = list(d);
        assert_eq!((l.len(), l[0].name.as_str(), l[0].path.as_deref()), (1, "Vacances", Some("/films/v.ovid")));
        assert_eq!(load(d, &l[0].file).unwrap().0, p);
        assert!(load(d, "../999999999.secours").is_err());
        discard(d, &l[0].file);
        assert!(list(d).is_empty());
    }
}
