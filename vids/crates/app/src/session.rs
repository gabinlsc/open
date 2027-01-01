//! Le projet ouvert : ses fichiers, son historique, son enregistrement. Rien ici ne connaît la lecture ni l'affichage.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openvids_core::edit::{self, Done, Op};
use openvids_core::{Clip, Content, EditError, History, Id, Media, MediaKind, Project, file};

use crate::dto::Snapshot;
use crate::error::ApiError;
use crate::prefs::write_whole;

pub const EXTENSION: &str = "ovid";

pub struct Session {
    history: History,
    /// Montage à l'essai pendant un geste, pas encore validé.
    preview: Option<Arc<Project>>,
    path: Option<PathBuf>,
    missing: BTreeSet<Id>,
    /// Dernière version recopiée dans le dossier de secours.
    copied: u64,
}

impl Default for Session {
    fn default() -> Self {
        Session::new(Project::default(), None, true)
    }
}

impl Session {
    pub fn new(project: Project, path: Option<PathBuf>, saved: bool) -> Session {
        let mut s = Session {
            history: History::new(project, saved),
            preview: None,
            path,
            missing: BTreeSet::new(),
            copied: if saved { 1 } else { 0 },
        };
        s.look_for_files();
        s
    }

    pub fn open(path: &Path) -> Result<Session, ApiError> {
        let text = std::fs::read(path)?;
        let text = String::from_utf8(text).map_err(|_| file::FileError::NotAProject)?;
        Ok(Session::new(file::decode(&text)?, Some(path.to_owned()), true))
    }

    /// Le projet à montrer : celui de l'essai en cours, sinon le vrai.
    pub fn project(&self) -> &Arc<Project> {
        self.preview.as_ref().unwrap_or(self.history.project())
    }

    pub fn committed(&self) -> &Arc<Project> {
        self.history.project()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn dirty(&self) -> bool {
        self.history.dirty()
    }

    /// Un projet neuf et intact : le fermer ne fait rien perdre.
    pub fn is_blank(&self) -> bool {
        self.path.is_none()
            && self.committed().media.is_empty()
            && self.committed().sequences.iter().all(|s| s.is_empty())
    }

    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => self.committed().name.clone(),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: self.committed().clone(),
            revision: self.history.revision(),
            path: self.path.as_ref().map(|p| p.display().to_string()),
            name: self.name(),
            dirty: self.dirty(),
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            history: self.history.view(),
            missing: self.missing.iter().copied().collect(),
        }
    }

    pub fn apply(&mut self, op: Op) -> Result<Done, EditError> {
        self.preview = None;
        self.history.apply(op)
    }

    /// Montre le résultat d'une opération sans la valider.
    pub fn preview(&mut self, op: Op) -> Result<(), EditError> {
        let mut p = Project::clone(self.committed());
        match edit::apply(&mut p, op) {
            Ok(_) => {
                self.preview = Some(Arc::new(p));
                Ok(())
            }
            Err(e) => {
                self.preview = None;
                Err(e)
            }
        }
    }

    /// Vrai si un essai était en cours.
    pub fn cancel(&mut self) -> bool {
        self.preview.take().is_some()
    }

    pub fn undo(&mut self) -> Option<&'static str> {
        self.preview = None;
        self.history.undo()
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.preview = None;
        self.history.redo()
    }

    pub fn go(&mut self, at: usize) {
        self.preview = None;
        self.history.go(at);
    }

    /// Change le projet d'un coup, en une étape à annuler.
    pub fn change(
        &mut self,
        label: &'static str,
        f: impl FnOnce(&mut Project) -> Result<Done, EditError>,
    ) -> Result<Done, EditError> {
        let mut p = Project::clone(self.committed());
        let done = f(&mut p)?;
        self.preview = None;
        self.history.commit(p, label);
        Ok(done)
    }

    // ─── Fichiers ───────────────────────────────────────────────────────

    /// Ajoute des médias analysés, sans doublon, et rend leurs identifiants dans l'ordre donné.
    pub fn add_media(p: &mut Project, list: Vec<Media>) -> Vec<Id> {
        list.into_iter()
            .map(|mut m| match p.media.iter().find(|x| x.path == m.path) {
                Some(x) => x.id,
                None => {
                    m.id = p.new_id();
                    let id = m.id;
                    p.media.push(Arc::new(m));
                    id
                }
            })
            .collect()
    }

    /// Cherche les fichiers qui ont bougé avec le projet : même place à côté de lui, ou dans son dossier.
    fn look_for_files(&mut self) {
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_owned);
        let mut p = Project::clone(self.committed());
        let mut moved = false;
        self.missing.clear();
        for m in &mut p.media {
            if Path::new(&m.path).is_file() {
                continue;
            }
            let beside = base.as_ref().and_then(|b| {
                let near = m.relative.as_ref().map(|r| b.join(r));
                let name = file_name(&m.path).map(|n| b.join(n));
                near.into_iter().chain(name).find(|f| same_file(f, m))
            });
            match beside {
                Some(f) => {
                    Arc::make_mut(m).path = f.display().to_string();
                    moved = true;
                }
                None => {
                    self.missing.insert(m.id);
                }
            }
        }
        if moved {
            // Suivre ses fichiers n'est pas une modification à enregistrer.
            let clean = !self.dirty();
            self.history.replace(p);
            if clean {
                self.history.mark_saved();
            }
        }
    }

    pub fn missing(&self) -> &BTreeSet<Id> {
        &self.missing
    }

    /// Un fichier a disparu en cours de route, ou est revenu.
    pub fn check_files(&mut self) -> bool {
        let lost: BTreeSet<Id> =
            self.committed().media.iter().filter(|m| !Path::new(&m.path).is_file()).map(|m| m.id).collect();
        let changed = lost != self.missing;
        self.missing = lost;
        changed
    }

    /// Rattache des médias à d'autres fichiers. Remplace aussi leur description : la version peut différer.
    pub fn relink(&mut self, list: Vec<(Id, Media)>) -> Result<(), EditError> {
        self.change("Retrouver un fichier", |p| {
            for (id, new) in list {
                let Some(m) = p.media.iter_mut().find(|m| m.id == id) else { continue };
                let old = m.clone();
                *m = Arc::new(Media {
                    id,
                    name: old.name.clone(),
                    bin: old.bin,
                    mark_in: old.mark_in,
                    mark_out: old.mark_out,
                    color: old.color,
                    ..new
                });
            }
            Ok(Done::default())
        })?;
        self.check_files();
        Ok(())
    }

    /// Écrit le projet. Les chemins relatifs suivent son nouvel emplacement.
    pub fn save(&mut self, to: Option<&Path>) -> Result<PathBuf, ApiError> {
        let path = to
            .map(|p| {
                if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION)) {
                    p.to_owned()
                } else {
                    with_extension(p)
                }
            })
            .or_else(|| self.path.clone())
            .ok_or_else(|| {
                ApiError::new("needs_path", "Ce projet n'a pas encore de fichier : choisissez un emplacement.")
            })?;
        let mut p = Project::clone(self.committed());
        p.name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = path.parent().map(Path::to_owned).unwrap_or_default();
        for m in &mut p.media {
            let relative = Path::new(&m.path).strip_prefix(&dir).ok().map(|r| r.to_string_lossy().replace('\\', "/"));
            if m.relative != relative {
                Arc::make_mut(m).relative = relative;
            }
        }
        write_whole(&path, file::encode(&p)?.as_bytes())?;
        self.history.replace(p);
        self.history.mark_saved();
        self.path = Some(path.clone());
        self.copied = self.history.revision();
        Ok(path)
    }

    /// Projet à recopier dans le dossier de secours, s'il a changé depuis la dernière fois.
    pub fn to_copy(&mut self) -> Option<(String, Option<PathBuf>, Arc<Project>)> {
        if self.copied == self.history.revision() || !self.dirty() || self.is_blank() {
            return None;
        }
        self.copied = self.history.revision();
        Some((self.name(), self.path.clone(), self.committed().clone()))
    }

    /// Image qui représente le projet : le milieu du premier plan.
    pub fn cover(&self) -> Option<(Arc<Media>, openvids_core::Time)> {
        let p = self.committed();
        let first: Option<&Arc<Clip>> = p.active().and_then(|s| {
            s.video
                .iter()
                .flat_map(|t| &t.clips)
                .filter(|c| matches!(c.content, Content::Media { .. }))
                .min_by_key(|c| c.start)
        });
        match first {
            Some(c) => Some((p.media(c.media()?)?.clone(), c.source_at(c.start + c.duration.scale(1, 2)))),
            None => p.media.iter().find(|m| m.kind != MediaKind::Audio).map(|m| (m.clone(), m.duration.scale(1, 3))),
        }
    }
}

fn with_extension(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".");
    s.push(EXTENSION);
    s.into()
}

/// Dernier morceau d'un chemin, qu'il vienne de Windows ou d'ailleurs.
pub fn file_name(path: &str) -> Option<&str> {
    path.rsplit(['/', '\\']).next().filter(|n| !n.is_empty())
}

/// Même poids : c'est bien le même fichier, et pas un homonyme.
fn same_file(f: &Path, m: &Media) -> bool {
    f.metadata().is_ok_and(|d| d.is_file() && (m.bytes == 0 || d.len() == m.bytes))
}

/// Cherche des fichiers perdus dans un dossier et ses sous-dossiers.
pub fn search(dir: &Path, wanted: &[Arc<Media>]) -> Vec<(Id, PathBuf)> {
    let mut found = Vec::new();
    let mut stack = vec![(dir.to_owned(), 0)];
    let mut seen = 0;
    while let Some((d, depth)) = stack.pop() {
        let Ok(list) = std::fs::read_dir(&d) else { continue };
        for e in list.filter_map(Result::ok) {
            seen += 1;
            // Un disque entier choisi par erreur ne doit pas durer des heures.
            if seen > 200_000 || found.len() == wanted.len() {
                return found;
            }
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() && depth < 8 {
                stack.push((e.path(), depth + 1));
            } else if kind.is_file() {
                let name = e.file_name();
                for m in wanted {
                    let same =
                        file_name(&m.path).is_some_and(|n| name.to_str().is_some_and(|x| x.eq_ignore_ascii_case(n)));
                    if same && !found.iter().any(|f: &(Id, PathBuf)| f.0 == m.id) && same_file(&e.path(), m) {
                        found.push((m.id, e.path()));
                    }
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use openvids_core::Time;

    fn media(path: &Path, bytes: u64) -> Media {
        Media {
            path: path.display().to_string(),
            name: "film".into(),
            bytes,
            duration: Time::secs(4),
            ..Media::default()
        }
    }

    #[test]
    fn a_project_moved_with_its_files_opens_whole() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(a.join("rushes")).unwrap();
        std::fs::write(a.join("rushes/film.mp4"), b"12345").unwrap();
        std::fs::write(a.join("son.wav"), b"123").unwrap();
        let mut s = Session::default();
        assert!(s.is_blank() && !s.dirty());
        s.change("Importer", |p| {
            let ids = Session::add_media(p, vec![media(&a.join("rushes/film.mp4"), 5), media(&a.join("son.wav"), 3)]);
            // Le même fichier ne s'ajoute pas deux fois.
            assert_eq!(Session::add_media(p, vec![media(&a.join("son.wav"), 3)]), ids[1..]);
            Ok(Done::default())
        })
        .unwrap();
        assert!(s.dirty());
        assert_eq!(s.save(None).unwrap_err().code, "needs_path");
        let saved = s.save(Some(&a.join("Vacances"))).unwrap();
        assert!(saved.ends_with("Vacances.ovid") && !s.dirty() && s.name() == "Vacances");

        std::fs::rename(&a, &b).unwrap();
        let s = Session::open(&b.join("Vacances.ovid")).unwrap();
        assert!(s.missing().is_empty() && !s.dirty());
        assert!(s.committed().media[0].path.contains("b"));

        // Perdu pour de bon, puis retrouvé ailleurs.
        std::fs::create_dir_all(dir.path().join("c/d")).unwrap();
        std::fs::rename(b.join("rushes/film.mp4"), dir.path().join("c/d/FILM.mp4")).unwrap();
        std::fs::write(dir.path().join("c/film.mp4"), b"homonyme").unwrap();
        let mut s = Session::open(&b.join("Vacances.ovid")).unwrap();
        assert_eq!(s.missing().len(), 1);
        let lost: Vec<_> = s.committed().media.iter().filter(|m| s.missing().contains(&m.id)).cloned().collect();
        let found = search(&dir.path().join("c"), &lost);
        assert_eq!(found.len(), 1);
        assert!(found[0].1.ends_with("d/FILM.mp4"));
        s.relink(vec![(found[0].0, media(&found[0].1, 5))]).unwrap();
        assert!(s.missing().is_empty() && s.dirty());
    }

    #[test]
    fn a_broken_file_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.ovid");
        assert_eq!(Session::open(&p).err().unwrap().code, "io");
        std::fs::write(&p, [0xff, 0xfe, 0]).unwrap();
        assert_eq!(Session::open(&p).err().unwrap().code, "file");
        std::fs::write(&p, "{\"app\":\"OpenVids\",\"version\":1,\"proj").unwrap();
        assert_eq!(Session::open(&p).err().unwrap().code, "file");
    }
}
