//! Les coulisses : copies légères et morceaux rendus se préparent ici, un par un, et s'effacent dès qu'on lit ou qu'on
//! exporte. Tout ce qui est produit va dans le cache : on peut l'effacer sans rien perdre.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use openvids_core::plan::Picture;
use openvids_core::{Id, Media, MediaKind, Project, Time, VideoInfo};
use openvids_gpu::Compositor;
use openvids_media::light;
use serde::Serialize;
use ts_rs::TS;

use super::renders::{self, Piece};
use super::steady::{Steady, Want};
use super::thumbs::{cache_key, trim_cache};
use super::{Files, export};

/// Place accordée sur le disque aux copies légères, puis aux rendus.
const LIGHT_MAX: u64 = 60 << 30;
const RENDER_MAX: u64 = 20 << 30;

/// Une vidéo que beaucoup d'ordinateurs peinent à lire sans saccade : au-delà de la Full HD à 30 images par seconde.
pub fn heavy(v: &VideoInfo) -> bool {
    f64::from(v.width) * f64::from(v.height) * v.rate.as_f64() > 1920.0 * 1088.0 * 31.0
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case", tag = "state")]
#[ts(export)]
pub enum LightState {
    Waiting,
    Making { done: f64 },
    Ready,
    Failed,
}

/// Ce qui se prépare, pour l'interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Backstage {
    pub lights: Vec<(Id, LightState)>,
    /// Morceaux de la séquence ouverte : début, fin, déjà rendu. Seulement ceux qui demandent du travail ou sont prêts.
    pub pieces: Vec<(Time, Time, bool)>,
    /// Morceaux qui restent à rendre, sur combien de demandés, et temps restant en secondes.
    pub renders: Option<(u32, u32)>,
    /// Analyse du mouvement en cours, de 0 à 1.
    pub steady: Option<f64>,
}

struct Render {
    project: Arc<Project>,
    sequence: Id,
    piece: Piece,
}

#[derive(Default)]
struct State {
    /// Par fichier d'origine.
    lights: HashMap<PathBuf, LightState>,
    light_queue: VecDeque<(PathBuf, Media)>,
    /// Morceaux prêts, et leur numéro dans la réserve d'images.
    ready: HashMap<u64, Id>,
    next: usize,
    render_queue: VecDeque<Render>,
    asked: u32,
    steady_queue: Vec<Want>,
    steady_now: Option<(Want, f64)>,
    /// Découpage de la dernière séquence vue.
    pieces: Option<(Arc<Project>, Id, Arc<Vec<Piece>>)>,
}

impl State {
    fn add(&mut self, hash: u64) {
        self.next += 1;
        self.ready.insert(hash, renders::id_of(self.next));
    }
}

pub struct Worker {
    state: Mutex<State>,
    change: Condvar,
    lights: PathBuf,
    renders: PathBuf,
    /// Se servir des copies légères, et en faire pour les vidéos lourdes.
    pub on: AtomicBool,
    pub hardware: AtomicBool,
    pub steady: Steady,
    cancel: AtomicBool,
}

/// Ce que le reste du studio dit aux coulisses.
pub trait Stage: Send + Sync {
    /// On lit ou on exporte : les coulisses attendent.
    fn busy(&self) -> bool;
    fn files(&self, p: &Project) -> Files;
    /// Quelque chose de nouveau est prêt.
    fn ready(&self);
    fn told(&self);
}

impl Worker {
    pub fn new(cache: &Path, on: bool, hardware: bool) -> Worker {
        let renders = cache.join("rendus");
        // Les morceaux rendus lors d'une autre séance servent encore.
        let mut state = State::default();
        for e in std::fs::read_dir(&renders).into_iter().flatten().filter_map(Result::ok) {
            if let Some(Ok(h)) =
                e.file_name().to_string_lossy().strip_suffix(".mov").map(|n| u64::from_str_radix(n, 16))
            {
                state.add(h);
            }
        }
        Worker {
            state: Mutex::new(state),
            change: Condvar::new(),
            lights: cache.join("copies"),
            renders,
            on: on.into(),
            hardware: hardware.into(),
            steady: Steady::default(),
            cancel: false.into(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn light_file(&self, path: &Path) -> PathBuf {
        self.lights.join(format!("{}.mp4", cache_key(path)))
    }

    fn render_file(&self, hash: u64) -> PathBuf {
        self.renders.join(format!("{hash:016x}.mov"))
    }

    // ─── Copies légères ─────────────────────────────────────────────────

    /// La copie d'un média, si elle est prête et qu'on veut s'en servir.
    pub fn light_of(&self, m: &Media) -> Option<PathBuf> {
        if !self.on.load(Ordering::Acquire) || m.kind != MediaKind::Video {
            return None;
        }
        let path = Path::new(&m.path);
        (self.lock().lights.get(path) == Some(&LightState::Ready)).then(|| self.light_file(path))
    }

    /// Prévoit les copies qui manquent : les vidéos lourdes, ou celles qu'on demande.
    pub fn want_lights(&self, p: &Project, only: Option<&[Id]>) -> bool {
        if !self.on.load(Ordering::Acquire) {
            return false;
        }
        let mut new = false;
        for m in &p.media {
            let Some(v) = &m.video else { continue };
            let wanted = only.map_or_else(|| heavy(v), |ids| ids.contains(&m.id));
            let path = PathBuf::from(&m.path);
            if m.kind != MediaKind::Video || !wanted || v.alpha {
                continue;
            }
            let mut s = self.lock();
            let known = s.lights.get(&path).copied();
            if known.is_some_and(|k| only.is_none() || k != LightState::Failed) {
                continue;
            }
            new = true;
            if self.light_file(&path).is_file() {
                s.lights.insert(path, LightState::Ready);
            } else if path.is_file() {
                s.lights.insert(path.clone(), LightState::Waiting);
                s.light_queue.push_back((path, Media::clone(m)));
            }
        }
        self.change.notify_all();
        new
    }

    // ─── Stabilisation ──────────────────────────────────────────────────

    /// Prévoit l'analyse des clips à stabiliser.
    pub fn want_steady(&self, p: &Project) {
        let mut list = self.steady.missing(p);
        let mut s = self.lock();
        if let Some((now, _)) = &s.steady_now {
            list.retain(|w| w != now);
        }
        if !list.is_empty() || !s.steady_queue.is_empty() {
            s.steady_queue = list;
            self.change.notify_all();
        }
    }

    // ─── Rendus ─────────────────────────────────────────────────────────

    fn pieces(&self, p: &Arc<Project>, id: Id) -> Arc<Vec<Piece>> {
        if let Some((q, i, list)) = &self.lock().pieces {
            if Arc::ptr_eq(p, q) && *i == id {
                return list.clone();
            }
        }
        let list = Arc::new(renders::pieces(p, id));
        self.lock().pieces = Some((p.clone(), id, list.clone()));
        list
    }

    /// L'image toute prête à cet instant, s'il y en a une.
    pub fn picture(&self, p: &Arc<Project>, id: Id, t: Time) -> Option<Picture> {
        if self.lock().ready.is_empty() {
            return None;
        }
        let list = self.pieces(p, id);
        let piece = list.get(list.partition_point(|x| x.b <= t)).filter(|x| x.a <= t)?;
        let media = *self.lock().ready.get(&piece.hash)?;
        Some(renders::picture(p.sequence(id)?, piece, media, t))
    }

    /// Fichiers des morceaux prêts de cette séquence.
    pub fn render_files(&self, p: &Arc<Project>, id: Id) -> Files {
        if self.lock().ready.is_empty() {
            return Files::new();
        }
        let list = self.pieces(p, id);
        let s = self.lock();
        list.iter()
            .filter_map(|x| {
                let file = super::File { path: self.render_file(x.hash), kind: MediaKind::Video, sound: false, age: 0 };
                Some((*s.ready.get(&x.hash)?, file))
            })
            .collect()
    }

    /// Demande le rendu de ce qui se trouve entre `a` et `b`. Rend le nombre de morceaux à faire.
    pub fn render(&self, p: &Arc<Project>, id: Id, a: Time, b: Time, all: bool) -> u32 {
        let list = self.pieces(p, id);
        let mut s = self.lock();
        s.render_queue.clear();
        for x in list.iter().filter(|x| x.b > a && x.a < b && (all || x.heavy)) {
            if !s.ready.contains_key(&x.hash) {
                s.render_queue.push_back(Render { project: p.clone(), sequence: id, piece: *x });
            }
        }
        s.asked = s.render_queue.len() as u32;
        self.cancel.store(false, Ordering::Release);
        self.change.notify_all();
        s.asked
    }

    pub fn stop_renders(&self) {
        let mut s = self.lock();
        s.render_queue.clear();
        s.asked = 0;
        self.cancel.store(true, Ordering::Release);
    }

    // ─── Suivi ──────────────────────────────────────────────────────────

    pub fn status(&self, p: &Arc<Project>, id: Id) -> Backstage {
        let list = self.pieces(p, id);
        let s = self.lock();
        let mut pieces: Vec<(Time, Time, bool)> = vec![];
        for x in list.iter() {
            let ready = s.ready.contains_key(&x.hash);
            if !ready && !x.heavy {
                continue;
            }
            match pieces.last_mut() {
                Some(l) if l.1 == x.a && l.2 == ready => l.1 = x.b,
                _ => pieces.push((x.a, x.b, ready)),
            }
        }
        let lights = p.media.iter().filter_map(|m| Some((m.id, *s.lights.get(Path::new(&m.path))?))).collect();
        let renders = (s.asked > 0).then(|| (s.asked - (s.render_queue.len() as u32).min(s.asked), s.asked));
        let steady = s.steady_now.as_ref().map(|x| x.1).or((!s.steady_queue.is_empty()).then_some(0.0));
        Backstage { lights, pieces, renders, steady }
    }

    /// Place occupée sur le disque, en octets.
    pub fn size(&self) -> u64 {
        [&self.lights, &self.renders]
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|d| d.filter_map(Result::ok))
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum()
    }

    pub fn clear(&self) {
        self.stop_renders();
        {
            let mut s = self.lock();
            s.ready.clear();
            s.lights.clear();
            s.light_queue.clear();
        }
        for d in [&self.lights, &self.renders] {
            for e in std::fs::read_dir(d).into_iter().flatten().filter_map(Result::ok) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    /// Le fil des coulisses. S'arrête avec le studio.
    pub fn run(stage: &Weak<impl Stage>, me: impl Fn() -> Option<Arc<Worker>>) {
        let mut gpu: Option<Compositor> = None;
        let mut tidy = true;
        loop {
            let Some(w) = me() else { return };
            if tidy {
                trim_cache(&w.lights, LIGHT_MAX);
                trim_cache(&w.renders, RENDER_MAX);
                tidy = false;
            }
            enum Task {
                Light(PathBuf, Box<Media>),
                Render(Render),
                Steady(Want),
            }
            let task = {
                let mut s = w.lock();
                // Ce qu'on a demandé passe avant ce qui se fait tout seul.
                if let Some(r) = s.render_queue.pop_front() {
                    Some(Task::Render(r))
                } else if let Some(x) = s.steady_queue.pop() {
                    s.steady_now = Some((x.clone(), 0.0));
                    Some(Task::Steady(x))
                } else if let Some((p, m)) = s.light_queue.pop_front() {
                    s.lights.insert(p.clone(), LightState::Making { done: 0.0 });
                    Some(Task::Light(p, Box::new(m)))
                } else {
                    s.asked = 0;
                    drop(w.change.wait_timeout(s, Duration::from_secs(1)));
                    None
                }
            };
            let Some(task) = task else {
                if gpu.take().is_some() {
                    if let Some(s) = stage.upgrade() {
                        s.told();
                    }
                }
                continue;
            };
            let mut told = Instant::now();
            // Attend que la lecture ou l'export finisse ; faux s'il faut tout arrêter.
            let mut breathe = |done: f64, path: Option<&Path>| -> bool {
                if let (Some(p), true) = (path, told.elapsed() > Duration::from_millis(400)) {
                    told = Instant::now();
                    if let Some(l) = w.lock().lights.get_mut(p) {
                        *l = LightState::Making { done };
                    }
                    if let Some(s) = stage.upgrade() {
                        s.told();
                    }
                }
                loop {
                    match stage.upgrade() {
                        None => return false,
                        Some(s) if !s.busy() => return true,
                        Some(_) => {}
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            };
            match task {
                Task::Steady(want) => {
                    let hardware = w.hardware.load(Ordering::Acquire);
                    let mut told = Instant::now();
                    // Contrairement au reste, elle n'attend pas la fin de la lecture : on la regarde, justement.
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        w.steady.learn(&want, hardware, &mut |d| {
                            if told.elapsed() > Duration::from_millis(300) {
                                told = Instant::now();
                                w.lock().steady_now = Some((want.clone(), d));
                                if let Some(s) = stage.upgrade() {
                                    s.told();
                                }
                            }
                            stage.upgrade().is_some()
                        })
                    }));
                    if !matches!(r, Ok(Ok(_))) {
                        w.steady.give_up(&want);
                    }
                    w.lock().steady_now = None;
                }
                Task::Light(path, m) => {
                    let to = w.light_file(&path);
                    let _ = std::fs::create_dir_all(&w.lights);
                    let rate = m.video.as_ref().map(|v| v.rate).unwrap_or_default();
                    let hardware = w.hardware.load(Ordering::Acquire);
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        light(&path, &to, rate, m.duration, hardware, &mut |d| {
                            w.on.load(Ordering::Acquire) && breathe(d, Some(&path))
                        })
                    }));
                    let state =
                        if matches!(r, Ok(Ok(()))) { Some(LightState::Ready) } else { Some(LightState::Failed) };
                    // Arrêtée exprès : elle reprendra si on la redemande.
                    let state = state.filter(|_| w.on.load(Ordering::Acquire));
                    let mut s = w.lock();
                    match state {
                        Some(x) => s.lights.insert(path, x),
                        None => s.lights.remove(&path),
                    };
                }
                Task::Render(r) => {
                    let to = w.render_file(r.piece.hash);
                    let _ = std::fs::create_dir_all(&w.renders);
                    let Some(files) = stage.upgrade().map(|s| s.files(&r.project)) else { return };
                    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        export::piece(
                            &r.project,
                            r.sequence,
                            &files,
                            &w.steady,
                            &to,
                            (r.piece.a, r.piece.b),
                            &mut gpu,
                            &mut |_| !w.cancel.load(Ordering::Acquire) && breathe(0.0, None),
                        )
                    }));
                    match done {
                        Ok(Ok(())) => {
                            w.lock().add(r.piece.hash);
                        }
                        // Disque plein, carte perdue : inutile d'insister sur les suivants.
                        _ => {
                            gpu = None;
                            w.stop_renders();
                        }
                    }
                }
            }
            if let Some(s) = stage.upgrade() {
                s.ready();
            }
        }
    }
}
