//! La réserve de son : des blocs décodés, en nombre borné.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use openvids_core::Id;
use openvids_media::{AudioReader, CHUNK};
use openvids_sound::Sounds;

use super::Files;

/// 384 blocs de 256 Ko : près de cinq minutes de son.
const KEEP: usize = 384;
const OPEN: usize = 16;

type Reader = Arc<Mutex<Option<AudioReader>>>;

/// Morceau de son, et la date de son dernier usage.
type Chunk = (Arc<Vec<f32>>, u64);

#[derive(Default)]
struct State {
    paths: HashMap<Id, PathBuf>,
    /// Fréquence de chaque fichier ouvert ; `None` : illisible.
    rates: HashMap<Id, Option<u32>>,
    readers: Vec<(Id, Reader)>,
    chunks: HashMap<(Id, i64), Chunk>,
    clock: u64,
}

#[derive(Default)]
pub struct SoundBank {
    state: Mutex<State>,
}

impl SoundBank {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_files(&self, files: &Files) {
        let mut s = self.lock();
        let new: HashMap<Id, PathBuf> =
            files.iter().filter(|(_, f)| f.sound).map(|(id, f)| (*id, f.path.clone())).collect();
        let gone: Vec<Id> = s.paths.iter().filter(|(id, p)| new.get(id) != Some(p)).map(|(id, _)| *id).collect();
        for id in gone {
            s.rates.remove(&id);
            s.readers.retain(|r| r.0 != id);
            s.chunks.retain(|k, _| k.0 != id);
        }
        s.paths = new;
    }

    pub fn retry(&self) {
        self.lock().rates.retain(|_, r| r.is_some());
    }

    /// Lecteur d'un média, ouvert si besoin. Le verrou général n'est pas tenu pendant l'ouverture.
    fn reader(&self, id: Id) -> Option<Reader> {
        let mut s = self.lock();
        if let Some(i) = s.readers.iter().position(|r| r.0 == id) {
            let r = s.readers.remove(i);
            s.readers.push(r.clone());
            return Some(r.1);
        }
        let path = s.paths.get(&id)?.clone();
        let slot: Reader = Arc::new(Mutex::new(None));
        s.readers.push((id, slot.clone()));
        if s.readers.len() > OPEN {
            s.readers.remove(0);
        }
        let mut open = slot.lock().unwrap_or_else(|e| e.into_inner());
        drop(s);
        *open = AudioReader::open(&path).ok();
        let rate = open.as_ref().map(|r| r.rate);
        drop(open);
        self.lock().rates.insert(id, rate);
        Some(slot)
    }
}

impl Sounds for SoundBank {
    fn rate(&self, id: Id) -> Option<u32> {
        if let Some(r) = self.lock().rates.get(&id) {
            return *r;
        }
        let r = self.reader(id)?;
        r.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| r.rate)
    }

    fn chunk(&self, id: Id, k: i64) -> Option<Arc<Vec<f32>>> {
        {
            let mut s = self.lock();
            s.clock += 1;
            let clock = s.clock;
            if let Some((c, used)) = s.chunks.get_mut(&(id, k)) {
                *used = clock;
                return Some(c.clone());
            }
            if s.rates.get(&id) == Some(&None) {
                return None;
            }
        }
        let reader = self.reader(id)?;
        let data = {
            let mut r = reader.lock().unwrap_or_else(|e| e.into_inner());
            // Un passage illisible devient un silence : le reste du montage s'entend.
            r.as_mut()?.chunk(k).unwrap_or_else(|_| vec![0.0; CHUNK * 2])
        };
        let data = Arc::new(data);
        let mut s = self.lock();
        let clock = s.clock;
        s.chunks.insert((id, k), (data.clone(), clock));
        while s.chunks.len() > KEEP {
            let Some(old) = s.chunks.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k) else { break };
            s.chunks.remove(&old);
        }
        Some(data)
    }
}
