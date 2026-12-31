//! Vignettes et formes d'onde.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use openvids_core::{Media, MediaKind, Time};
use openvids_media::{MediaError, Peaks, Small, VideoReader, peaks, read_still, small_frame, small_still};

/// Au-delà, on se contente des images clés : une vignette de rushes d'une heure doit venir tout de suite.
const PRECISE: Time = Time::secs(90);
const OPEN: usize = 8;

type Slot = Arc<Mutex<Option<VideoReader>>>;

#[derive(Default)]
pub struct Thumbs {
    readers: Mutex<Vec<(PathBuf, Slot)>>,
}

impl Thumbs {
    pub fn get(&self, m: &Media, t: Time, height: u32) -> Result<Small, MediaError> {
        let path = Path::new(&m.path);
        if m.kind == MediaKind::Image {
            return Ok(small_still(&read_still(path)?, height));
        }
        let v = m.video.as_ref().ok_or(MediaError::Unsupported)?;
        let slot = {
            let mut list = self.readers.lock().unwrap_or_else(|e| e.into_inner());
            match list.iter().position(|r| r.0 == path) {
                Some(i) => {
                    let r = list.remove(i);
                    list.push(r.clone());
                    r.1
                }
                None => {
                    let slot = Slot::default();
                    list.push((path.into(), slot.clone()));
                    if list.len() > OPEN {
                        list.remove(0);
                    }
                    slot
                }
            }
        };
        let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
        let reader = match &mut *slot {
            Some(r) => r,
            none => none.insert(if m.duration > PRECISE {
                VideoReader::open_keys(path)?
            } else {
                VideoReader::open(path, false)?
            }),
        };
        let f = reader.frame_at(t, &mut |_, _| {})?;
        Ok(small_frame(&f, (v.width, v.height), v.turns, m.color, height))
    }

    pub fn forget(&self) {
        self.readers.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// Nom de cache d'un fichier : change si le fichier change.
pub fn cache_key(path: &Path) -> String {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(m) = std::fs::metadata(path) {
        m.len().hash(&mut h);
        m.modified().ok().hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// Forme d'onde d'un média, gardée sur le disque : un long rush ne se relit pas à chaque ouverture.
pub fn wave(dir: &Path, m: &Media, go: &dyn Fn(f64) -> bool) -> Result<Vec<i8>, MediaError> {
    let path = Path::new(&m.path);
    let file = dir.join(format!("{}.onde", cache_key(path)));
    if let Ok(b) = std::fs::read(&file) {
        if !b.is_empty() {
            return Ok(b.into_iter().map(|v| v as i8).collect());
        }
    }
    let Peaks { data, .. } = peaks(path, m.duration, go)?;
    // Le cache est un confort : s'il ne s'écrit pas, tant pis.
    if std::fs::create_dir_all(dir).is_ok() {
        let _ = std::fs::write(&file, data.iter().map(|v| *v as u8).collect::<Vec<u8>>());
    }
    Ok(data)
}

/// Garde le cache sous une taille raisonnable, les plus anciens fichiers partant d'abord.
pub fn trim_cache(dir: &Path, max: u64) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = list
        .filter_map(Result::ok)
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, len, path) in files {
        if total <= max {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

/// Formes d'onde déjà calculées, partagées avec l'interface.
pub type Waves = Mutex<HashMap<openvids_core::Id, Arc<Vec<i8>>>>;
