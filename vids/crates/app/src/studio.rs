//! Le studio : le projet ouvert et tout ce qui le fait vivre (lecture, images, son, moniteurs, exports). Sans fenêtre :
//! l'interface et les essais s'en servent de la même façon.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use openvids_core::edit::{Done, Mode, Op, Source};
use openvids_core::quiet::Levels;
use openvids_core::{
    Caption, Clip, Content, EditError, Id, Media, MediaKind, Project, Sequence, Time, Track, subtitles,
};
use openvids_exchange::{ExchangeError, Kind};
use openvids_media::{Cuts, MediaError, cuts, probe, to_ocv, write_ocv};

use crate::dto::*;
use crate::engine::backstage::{Stage, Worker};
use crate::engine::bank::{Bank, default_budget};
use crate::engine::export::{self, ExportError, ExportSettings};
use crate::engine::player::Player;
use crate::engine::sounds::SoundBank;
use crate::engine::thumbs::{Thumbs, trim_cache, wave};
use crate::engine::transcribe::transcribe;
use crate::engine::voice::{self, Voice, VoiceState};
use crate::engine::{Files, files, level, quiet};
use crate::error::ApiError;
use crate::handles::Handles;
use crate::session::Session;
use crate::{exchange, recovery, session};

/// Ce que le studio dit à l'extérieur.
pub trait Out: Send + Sync {
    fn event(&self, name: &'static str, payload: serde_json::Value);
    /// Un moniteur est à redessiner.
    fn redraw(&self);
}

/// Réglages d'affichage d'un moniteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// Pixels de fenêtre par pixel d'image ; rien : l'image entière.
    pub scale: Option<f64>,
    pub pan: (f64, f64),
}

pub struct Monitor {
    pub project: Arc<Project>,
    pub sequence: Id,
    /// Position quand un autre moniteur a la main.
    parked: Time,
    range: Option<(Time, Time)>,
    pub zoom: Zoom,
}

impl Monitor {
    fn new() -> Monitor {
        Monitor {
            project: Arc::new(Project::default()),
            sequence: 0,
            parked: Time::ZERO,
            range: None,
            zoom: Zoom { scale: None, pan: (0.0, 0.0) },
        }
    }
    pub fn sequence(&self) -> Option<&Arc<Sequence>> {
        self.project.sequence(self.sequence)
    }
}

pub struct Monitors {
    pub list: [Monitor; 2],
    pub active: Which,
    /// Média ouvert dans le moniteur source.
    pub source: Option<Id>,
    /// Position laissée dans chaque séquence.
    places: HashMap<Id, Time>,
}

/// Forme d'onde d'un fichier ; un seul fil la calcule, les autres l'attendent.
type WaveSlot = Arc<Mutex<Option<Arc<Vec<i8>>>>>;

struct Job {
    dto: JobDto,
    settings: ExportSettings,
    project: Arc<Project>,
    sequence: Id,
    stop: Arc<AtomicBool>,
}

#[derive(Debug, Clone)]
pub struct Dirs {
    /// Formes d'onde, copies légères, rendus : tout peut être effacé sans rien perdre.
    pub cache: PathBuf,
    pub recovery: PathBuf,
    /// Voix enregistrées et images retouchées, tant que le projet n'a pas encore son propre dossier.
    pub own: PathBuf,
    /// Dossier des modèles de transcription livrés avec l'appli.
    pub models: PathBuf,
}

/// Voix off en cours.
struct Take {
    voice: Voice,
    /// Où la poser, et ce qu'il faut sauter au début du fichier.
    at: Time,
    skip: Time,
    played: bool,
    volume: f32,
}

type Stamp = Option<(u64, std::time::SystemTime)>;

#[derive(Default)]
struct Watched {
    path: String,
    seen: Stamp,
    /// Vue une fois ainsi : on attend qu'elle ne bouge plus, elle est peut-être en train de s'écrire.
    fresh: Stamp,
    age: u32,
}

fn stamp(path: &str) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Dit l'avancement, de 0 à 1, et répond faux quand il faut s'arrêter.
type Go = Arc<dyn Fn(f64) -> bool + Send + Sync>;

/// Fenêtres des moniteurs, en pixels physiques.
#[derive(Debug, Clone, Copy)]
pub struct Screens {
    pub size: [(u32, u32); 2],
    pub visible: [bool; 2],
    /// Pixels physiques par pixel d'interface.
    pub dpr: f64,
    pub theme: ResolvedTheme,
}

pub struct Studio {
    pub session: Mutex<Session>,
    pub monitors: Mutex<Monitors>,
    pub handles: Mutex<Handles>,
    screens: Mutex<Screens>,
    pub bank: Bank,
    pub sounds: Arc<SoundBank>,
    pub player: Player,
    pub thumbs: Thumbs,
    pub worker: Arc<Worker>,
    pub dirs: Dirs,
    pub quality: AtomicU32,
    pub hardware: AtomicBool,
    /// Change à chaque fois que l'image d'un moniteur peut changer.
    generation: AtomicU64,
    waves: Mutex<HashMap<PathBuf, WaveSlot>>,
    jobs: Mutex<Vec<Job>>,
    jobs_change: Condvar,
    next_job: AtomicU32,
    take: Mutex<Option<Take>>,
    /// Demande d'arrêt de la transcription en cours.
    /// Analyse en cours (transcription, silences, plans) : une à la fois, qu'on peut arrêter.
    analysing: Mutex<Option<Arc<AtomicBool>>>,
    quiet: Mutex<Option<(Arc<Project>, Id, Levels)>>,
    scenes: Mutex<HashMap<(PathBuf, Time, Time), Cuts>>,
    /// Images fixes surveillées : ce qu'on en a vu, et combien de fois elles ont changé.
    images: Mutex<HashMap<Id, Watched>>,
    out: Arc<dyn Out>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Un panic dans un autre fil empoisonne le verrou ; l'état reste cohérent, chaque méthode le laissant valide avant
    // de pouvoir échouer.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn json<T: serde::Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap_or(serde_json::Value::Null)
}

impl Studio {
    pub fn new(dirs: Dirs, hardware: bool, audible: bool, out: Arc<dyn Out>) -> Arc<Studio> {
        let sounds = Arc::new(SoundBank::default());
        let (a, b) = (out.clone(), out.clone());
        let s = Arc::new(Studio {
            session: Mutex::new(Session::default()),
            monitors: Mutex::new(Monitors {
                list: [Monitor::new(), Monitor::new()],
                active: Which::Program,
                source: None,
                places: HashMap::new(),
            }),
            handles: Mutex::new(Handles::default()),
            screens: Mutex::new(Screens {
                size: [(1, 1); 2],
                visible: [false; 2],
                dpr: 1.0,
                theme: ResolvedTheme::Light,
            }),
            bank: Bank::new(default_budget(), hardware, move || a.redraw()),
            player: Player::new(sounds.clone(), audible, move || b.redraw()),
            sounds,
            thumbs: Thumbs::default(),
            worker: Arc::new(Worker::new(&dirs.cache, false, hardware)),
            dirs,
            quality: AtomicU32::new(1),
            hardware: AtomicBool::new(hardware),
            generation: AtomicU64::new(1),
            waves: Mutex::default(),
            jobs: Mutex::default(),
            jobs_change: Condvar::new(),
            next_job: AtomicU32::new(1),
            take: Mutex::default(),
            analysing: Mutex::default(),
            quiet: Mutex::default(),
            scenes: Mutex::default(),
            images: Mutex::default(),
            out,
        });
        let weak = Arc::downgrade(&s);
        let _ = std::thread::Builder::new().name("openvids-export".into()).spawn(move || {
            while let Some(s) = weak.upgrade() {
                s.work();
            }
        });
        let (weak, inner) = (Arc::downgrade(&s), Arc::downgrade(&s));
        let _ = std::thread::Builder::new()
            .name("openvids-coulisses".into())
            .spawn(move || Worker::run(&weak, || inner.upgrade().map(|s| s.worker.clone())));
        let dir = s.dirs.cache.clone();
        std::thread::spawn(move || trim_cache(&dir.join("ondes"), 256 << 20));
        s.sync();
        s
    }

    pub fn session(&self) -> MutexGuard<'_, Session> {
        lock(&self.session)
    }

    pub fn monitors(&self) -> MutexGuard<'_, Monitors> {
        lock(&self.monitors)
    }

    pub fn handles(&self) -> MutexGuard<'_, Handles> {
        lock(&self.handles)
    }

    pub fn screens(&self) -> Screens {
        *lock(&self.screens)
    }

    pub fn set_screens(&self, f: impl FnOnce(&mut Screens)) {
        f(&mut lock(&self.screens));
        self.redraw();
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn emit(&self, name: &'static str, payload: serde_json::Value) {
        self.out.event(name, payload);
    }

    pub fn redraw(&self) {
        self.out.redraw();
    }

    // ─── Projet ─────────────────────────────────────────────────────────

    /// Ce que l'aperçu lit : les copies légères et les morceaux rendus prennent la place de ce qu'ils remplacent.
    fn seen(&self, p: &Arc<Project>) -> Files {
        let mut f = files(p, &|m| self.worker.light_of(m));
        let known = lock(&self.images);
        f.iter_mut().for_each(|(id, f)| f.age = known.get(id).map_or(0, |w| w.age));
        drop(known);
        f.extend(self.worker.render_files(p, p.active));
        f
    }

    /// Copies légères : s'en servir ou non.
    pub fn set_lights(&self, on: bool) {
        self.worker.on.store(on, Ordering::Release);
        self.sync();
        self.told();
    }

    pub fn backstage(&self) -> crate::engine::backstage::Backstage {
        let p = self.session().project().clone();
        self.worker.status(&p, p.active)
    }

    /// Prépare l'image entre deux points de la séquence ouverte.
    pub fn render(&self, a: Time, b: Time, all: bool) -> u32 {
        let p = self.session().committed().clone();
        let n = self.worker.render(&p, p.active, a, b, all);
        self.told();
        n
    }

    /// Le projet a changé : la lecture et l'affichage suivent.
    pub fn sync(&self) {
        let project = self.session().project().clone();
        self.worker.want_lights(&project, None);
        self.worker.want_steady(&project);
        self.bank.set_files(&self.seen(&project));
        self.sounds.set_files(&files(&project, &|_| None));
        let mut m = self.monitors();
        let Monitors { list: [program, source], active, source: open, places } = &mut *m;
        let sequence = project.active;
        if program.sequence != sequence {
            // Chaque séquence garde sa place.
            let now = if *active == Which::Program { self.player.now() } else { program.parked };
            places.insert(program.sequence, now);
            let back = places.get(&sequence).copied().unwrap_or_default();
            program.sequence = sequence;
            program.range = None;
            program.parked = back;
            program.project = project.clone();
            if *active == Which::Program {
                self.player.pause();
                self.player.load(project.clone(), sequence);
                self.player.seek(back);
            }
        }
        program.project = project.clone();
        if let Some(id) = *open {
            match project.media(id) {
                Some(media) => source.project = Arc::new(alone(media, &project)),
                None => *open = None,
            }
        }
        match active {
            Which::Program => self.player.load(program.project.clone(), program.sequence),
            Which::Source => self.player.load(source.project.clone(), source.sequence),
        }
        drop(m);
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.redraw();
    }

    pub fn emit_state(&self) {
        let snap = self.session().snapshot();
        self.emit("state:changed", json(&snap));
    }

    /// Après un changement validé.
    pub fn changed(&self) {
        self.sync();
        self.emit_state();
    }

    pub fn replace(&self, s: Session) {
        self.player.pause();
        *self.session() = s;
        {
            let mut m = self.monitors();
            m.places.clear();
            m.source = None;
            m.active = Which::Program;
            m.list = [Monitor::new(), Monitor::new()];
        }
        self.bank.set_files(&Files::new());
        self.sounds.set_files(&Files::new());
        self.thumbs.forget();
        lock(&self.waves).clear();
        lock(&self.handles).overlay = Default::default();
        self.player.set_loop(None);
        self.player.seek(Time::ZERO);
        self.changed();
    }

    pub fn apply(&self, op: Op) -> Result<Done, EditError> {
        let r = self.session().apply(op);
        // Une opération refusée efface aussi l'essai en cours.
        if r.is_err() {
            self.sync();
            return r;
        }
        self.changed();
        if let Some(t) = r.as_ref().ok().and_then(|d| d.go) {
            self.seek(Which::Program, t);
        }
        r
    }

    /// Montre une opération sans la garder. Rend la séquence telle qu'elle serait.
    pub fn preview(&self, op: Op) -> Result<Option<Sketch>, EditError> {
        let r = {
            let mut s = self.session();
            s.preview(op).map(|()| {
                let was = s.committed().active();
                s.project().active().zip(was).map(|(now, was)| Sketch::new(was, now))
            })
        };
        self.sync();
        r
    }

    pub fn cancel(&self) {
        let was = self.session().cancel();
        if was {
            self.sync();
        }
    }

    pub fn undo(&self) -> Option<&'static str> {
        let l = self.session().undo();
        self.changed();
        l
    }

    pub fn redo(&self) -> Option<&'static str> {
        let l = self.session().redo();
        self.changed();
        l
    }

    // ─── Fichiers ───────────────────────────────────────────────────────

    /// Analyse des fichiers en parallèle, sans rien bloquer.
    fn analyse(&self, paths: &[PathBuf]) -> Vec<(PathBuf, Result<Media, MediaError>)> {
        let next = AtomicU32::new(0);
        let done = AtomicU32::new(0);
        let results: Mutex<Vec<(usize, Result<Media, MediaError>)>> = Mutex::default();
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(4).min(paths.len().max(1));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    while let Some((i, p)) = {
                        let i = next.fetch_add(1, Ordering::Relaxed) as usize;
                        paths.get(i).map(|p| (i, p))
                    } {
                        let m = probe(p);
                        lock(&results).push((i, m));
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if paths.len() > 3 {
                            self.emit("import:progress", serde_json::json!({ "done": n, "total": paths.len() }));
                        }
                    }
                });
            }
        });
        let mut r = std::mem::take(&mut *lock(&results));
        r.sort_by_key(|x| x.0);
        r.into_iter().filter_map(|(i, m)| Some((paths.get(i)?.clone(), m))).collect()
    }

    /// Importe des fichiers et des dossiers. `place` : les poser aussi dans la séquence.
    pub fn import(
        &self,
        paths: &[PathBuf],
        place: Option<(Mode, Time)>,
        bin: Option<Id>,
    ) -> Result<Imported, EditError> {
        let paths = expand(paths);
        let known: HashMap<String, Id> =
            self.session().committed().media.iter().map(|m| (m.path.clone(), m.id)).collect();
        let new: Vec<PathBuf> =
            paths.iter().filter(|p| !known.contains_key(&p.display().to_string())).cloned().collect();
        let mut out = Imported::default();
        let mut found: HashMap<PathBuf, Media> = HashMap::new();
        for (p, r) in self.analyse(&new) {
            match r {
                Ok(m) => {
                    found.insert(p, Media { bin, ..m });
                }
                Err(e) => {
                    out.failed.push((p.file_name().unwrap_or_default().to_string_lossy().into_owned(), e.to_string()))
                }
            }
        }
        if found.is_empty() && paths.iter().all(|p| !known.contains_key(&p.display().to_string())) {
            return Ok(out);
        }
        let ids = &mut out.ids;
        let done = self.session().change("Importer", |p| {
            for path in &paths {
                match found.remove(path) {
                    Some(m) => ids.extend(Session::add_media(p, vec![m])),
                    None => ids.extend(known.get(&path.display().to_string())),
                }
            }
            let Some((mode, at)) = place else { return Ok(Done::default()) };
            put(p, ids, mode, at)
        })?;
        out.select = done.select.unwrap_or_default();
        self.changed();
        if let Some(t) = done.go {
            self.seek(Which::Program, t);
        }
        Ok(out)
    }

    /// Rattache un média à un fichier, et du même coup ceux qui manquent dans le même dossier.
    pub fn relink(&self, id: Id, path: &Path) -> Result<usize, ApiError> {
        let media = probe(path)?;
        let kind = self.session().committed().media(id).map(|m| m.kind);
        if kind.is_some_and(|k| (k == MediaKind::Audio) != (media.kind == MediaKind::Audio)) {
            return Err(ApiError::new("media", "Ce fichier n'est pas du même genre que celui à remplacer."));
        }
        let mut list = vec![(id, media)];
        if let Some(dir) = path.parent() {
            list.extend(self.lost_in(dir, Some(id)));
        }
        self.reattach(list)
    }

    pub fn find_in(&self, dir: &Path) -> Result<usize, ApiError> {
        let list = self.lost_in(dir, None);
        if list.is_empty() { Ok(0) } else { self.reattach(list) }
    }

    fn lost_in(&self, dir: &Path, except: Option<Id>) -> Vec<(Id, Media)> {
        let lost: Vec<Arc<Media>> = {
            let s = self.session();
            s.committed()
                .media
                .iter()
                .filter(|m| s.missing().contains(&m.id) && Some(m.id) != except)
                .cloned()
                .collect()
        };
        session::search(dir, &lost).into_iter().filter_map(|(id, p)| Some((id, probe(&p).ok()?))).collect()
    }

    fn reattach(&self, list: Vec<(Id, Media)>) -> Result<usize, ApiError> {
        let n = list.len();
        self.session().relink(list)?;
        self.bank.retry();
        self.sounds.retry();
        self.changed();
        Ok(n)
    }

    /// Un disque débranché, un fichier déplacé pendant qu'on travaille : l'interface le dit.
    pub fn check_files(&self) {
        if self.session().check_files() {
            self.bank.retry();
            self.sounds.retry();
            self.changed();
        }
    }

    /// Forme d'onde d'un média : calculée une fois, gardée sur le disque.
    pub fn wave(&self, id: Id) -> Result<Arc<Vec<i8>>, MediaError> {
        let m = self.session().committed().media(id).cloned().ok_or(MediaError::Unsupported)?;
        let slot = lock(&self.waves).entry(PathBuf::from(&m.path)).or_default().clone();
        let mut slot = lock(&slot);
        if let Some(w) = &*slot {
            return Ok(w.clone());
        }
        let w = Arc::new(wave(&self.dirs.cache.join("ondes"), &m, &|_| true)?);
        *slot = Some(w.clone());
        Ok(w)
    }

    /// Cale des médias par leur son : début de chacun par rapport au premier.
    pub fn align(&self, ids: &[Id]) -> Result<Vec<Option<Time>>, ApiError> {
        let project = self.session().committed().clone();
        let list: Vec<&Arc<Media>> = ids.iter().filter_map(|i| project.media(*i)).collect();
        let takes: Vec<(&Path, Time)> = list.iter().map(|m| (Path::new(&m.path), m.duration)).collect();
        let last = Mutex::new(std::time::Instant::now());
        Ok(crate::engine::sync::align(&takes, &|p| {
            let mut last = lock(&last);
            if last.elapsed() > Duration::from_millis(150) {
                *last = std::time::Instant::now();
                self.emit("import:progress", serde_json::json!({ "done": (p * 100.0) as u32, "total": 100 }));
            }
            true
        })?)
    }

    // ─── Voix off et volume ─────────────────────────────────────────────

    /// Enregistre le micro à partir de `at`, pendant que le montage défile. `heard` : l'entendre aussi (au casque).
    pub fn voice_start(&self, mic: Option<String>, at: Time, heard: bool) -> Result<(), ApiError> {
        let mut take = lock(&self.take);
        if take.is_some() {
            return Err(ApiError::new("mic", "Un enregistrement est déjà en cours."));
        }
        let dir = self.beside("voix");
        let end = {
            let s = self.session();
            let p = s.project();
            p.sequence(p.active).map(|s| s.duration()).unwrap_or_default()
        };
        self.pause();
        let voice = Voice::start(mic, voice::free_name(&dir))?;
        let volume = self.player.volume();
        // Après la fin du montage, on parle dans le vide : rien à faire défiler.
        let played = at < end;
        let since = |v: &Voice| Time::from_secs_lossy(v.since().as_secs_f64());
        let mut start = at - since(&voice);
        if played {
            if !heard {
                self.player.set_volume(0.0);
            }
            self.set_loop(Which::Program, None);
            self.focus(Which::Program);
            self.player.seek(at);
            self.play(Which::Program, 1.0);
            // Le film avance avec la carte son, qui met un instant à partir (parfois plus d'une seconde, avec un casque
            // sans fil) : on compare les deux horloges une fois qu'il roule.
            for _ in 0..300 {
                std::thread::sleep(Duration::from_millis(10));
                if self.player.now() > at + Time::millis(200) || self.player.playing().is_none() {
                    break;
                }
            }
            start = self.player.now() - since(&voice);
        }
        *take = Some(Take { voice, at, skip: (at - start).max(Time::ZERO), played, volume });
        Ok(())
    }

    pub fn voice_state(&self) -> VoiceState {
        let take = lock(&self.take);
        let Some(t) = &*take else { return VoiceState::default() };
        let mut s = t.voice.state();
        s.seconds = (s.seconds - t.skip.as_secs()).max(0.0);
        // Pause demandée avant la fin : c'est fini aussi pour la voix, sinon la suite ne serait plus calée.
        let end = {
            let p = self.session().project().clone();
            p.sequence(p.active).map(|s| s.duration()).unwrap_or_default()
        };
        if t.played && self.player.playing().is_none() && self.player.now() + Time::millis(60) < end {
            s.on = false;
        }
        s
    }

    /// Termine. `keep` : poser la voix dans le montage, sur la première piste libre.
    pub fn voice_stop(&self, keep: bool) -> Result<Vec<Id>, ApiError> {
        let Some(t) = lock(&self.take).take() else { return Ok(vec![]) };
        t.voice.finish();
        self.pause();
        self.player.set_volume(t.volume);
        let path = t.voice.path.clone();
        if !keep {
            let _ = std::fs::remove_file(&path);
            return Ok(vec![]);
        }
        let media = probe(&path)?;
        let done = self.session().change("Voix off", |p| {
            let id = Session::add_media(p, vec![media]).first().copied().ok_or(EditError::Missing)?;
            let source = Source {
                content: Content::Media { media: id },
                name: None,
                from: Some(t.skip),
                to: None,
                duration: None,
                no_video: true,
                no_audio: false,
            };
            let op = Op::Place {
                sources: vec![source],
                at: t.at,
                mode: Mode::Above,
                video: None,
                audio: None,
                ends: Default::default(),
            };
            openvids_core::edit::apply(p, op)
        })?;
        self.changed();
        Ok(done.select.unwrap_or_default())
    }

    // ─── Sous-titres ────────────────────────────────────────────────────

    /// Écrit les sous-titres à partir de ce qui est dit. Rend leur nombre, ou rien si on l'a arrêté.
    pub fn transcribe(self: &Arc<Self>, language: Option<String>) -> Result<Option<usize>, ApiError> {
        let (project, id) = self.opened();
        let heard = self.task("speech", |go| {
            Ok(transcribe(&project, id, &files(&project, &|_| None), &self.dirs.models, language, go)?)
        })?;
        let Some(heard) = heard else { return Ok(None) };
        if heard.items.is_empty() {
            return Err(ApiError::new("speech", "Personne ne parle dans ce film, ou pas assez fort."));
        }
        self.set_captions(id, heard.items).map(Some)
    }

    fn opened(&self) -> (Arc<Project>, Id) {
        let s = self.session();
        (s.committed().clone(), s.committed().active)
    }

    /// Une analyse longue, qui dit où elle en est.
    fn task<T>(
        self: &Arc<Self>,
        what: &'static str,
        work: impl FnOnce(Go) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut now = lock(&self.analysing);
            if now.is_some() {
                return Err(ApiError::new("task", "Une analyse est déjà en cours."));
            }
            *now = Some(stop.clone());
        }
        let (weak, last) = (Arc::downgrade(self), Mutex::new(std::time::Instant::now()));
        let go = Arc::new(move |p: f64| {
            let mut last = lock(&last);
            if last.elapsed() > Duration::from_millis(150) {
                *last = std::time::Instant::now();
                if let Some(s) = weak.upgrade() {
                    s.emit("task:changed", serde_json::json!({ "what": what, "done": p }));
                }
            }
            !stop.load(Ordering::Acquire)
        });
        self.emit("task:changed", serde_json::json!({ "what": what, "done": 0.0 }));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(go)));
        *lock(&self.analysing) = None;
        self.emit("task:changed", serde_json::Value::Null);
        r.unwrap_or(Err(ApiError::new("task", "L'analyse s'est arrêtée de façon inattendue.")))
    }

    // ─── Silences et changements de plan ────────────────────────────────

    /// Silences de la séquence ouverte. Le son n'est écouté qu'une fois : changer les réglages est immédiat.
    pub fn silences(self: &Arc<Self>, set: &QuietSettings) -> Result<Option<Quiet>, ApiError> {
        let (project, id) = self.opened();
        let known = lock(&self.quiet).as_ref().is_some_and(|(p, i, _)| Arc::ptr_eq(p, &project) && *i == id);
        if !known {
            let heard = self
                .task("silences", |go| Ok(quiet::levels(&project, id, &files(&project, &|_| None), &mut |p| go(p))))?;
            let Some(l) = heard else { return Ok(None) };
            *lock(&self.quiet) = Some((project.clone(), id, l));
        }
        let kept = lock(&self.quiet);
        let Some((_, _, l)) = &*kept else { return Ok(None) };
        let advised = l.threshold();
        let ranges = l.silences(set.threshold.unwrap_or(advised), set.least, set.margin);
        let length = Time(l.step.0 * l.db.len() as i64);
        let per = l.db.len().div_ceil(BARS).max(1);
        let bars =
            l.db.chunks(per)
                .map(|c| c.iter().flatten().fold(-90.0f32, |m, d| m.max(*d)))
                .map(|d| ((d + 72.0) / 72.0 * 255.0).clamp(0.0, 255.0) as u8)
                .collect();
        let removed = ranges.iter().fold(Time::ZERO, |s, (a, b)| s + (*b - *a));
        Ok(Some(Quiet { advised, ranges, removed, length, span: Time(l.step.0 * per as i64), bars }))
    }

    /// Débuts de plan dans ces clips, en temps de la séquence. `keen` de 0 à 1.
    pub fn scenes(self: &Arc<Self>, ids: &[Id], keen: f64) -> Result<Option<Vec<Time>>, ApiError> {
        let (project, id) = self.opened();
        let seq = project.sequence(id).ok_or(EditError::Missing)?;
        let list: Vec<(&Clip, &Media, (PathBuf, Time, Time))> = seq
            .video
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| ids.contains(&c.id) && !c.speed.frozen)
            .filter_map(|c| {
                let m = project.media(c.media()?).filter(|m| m.kind == MediaKind::Video)?;
                Some((&**c, &**m, (PathBuf::from(&m.path), c.source_in, c.source_in + c.source_len())))
            })
            .collect();
        if list.is_empty() {
            return Err(ApiError::new("scenes", "Choisissez d'abord une vidéo du montage."));
        }
        let hardware = self.hardware.load(Ordering::Acquire);
        let new: Vec<_> = list.iter().filter(|x| !lock(&self.scenes).contains_key(&x.2)).collect();
        if !new.is_empty() {
            let whole: f64 = new.iter().map(|x| (x.2.2 - x.2.1).as_secs()).sum::<f64>().max(0.001);
            let went = self.task("scenes", |go| {
                let mut done = 0.0;
                for (_, _, key) in &new {
                    let len = (key.2 - key.1).as_secs();
                    let Some(c) = cuts(&key.0, (key.1, key.2), hardware, &mut |p| go((done + p * len) / whole))? else {
                        return Ok(false);
                    };
                    lock(&self.scenes).insert(key.clone(), c);
                    done += len;
                }
                Ok(true)
            })?;
            if !went {
                return Ok(None);
            }
        }
        let known = lock(&self.scenes);
        let mut out = vec![];
        for (c, _, key) in &list {
            let Some(cuts) = known.get(key) else { continue };
            let frames = seq.rate.frames_in(c.duration);
            let at = |n: i64| c.start + seq.rate.time_of(n);
            for t in cuts.at(keen) {
                // La vitesse peut varier : on cherche la première image du montage qui montre le nouveau plan.
                let (mut lo, mut hi) = (0, frames);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let past = if c.speed.reversed { c.source_at(at(mid)) < t } else { c.source_at(at(mid)) >= t };
                    if past { hi = mid } else { lo = mid + 1 }
                }
                if lo > 0 && lo < frames {
                    out.push(at(lo));
                }
            }
        }
        out.sort();
        out.dedup();
        Ok(Some(out))
    }

    // ─── OpenPics ───────────────────────────────────────────────────────

    /// Dossier à côté du projet, ou dans les données de l'appli tant qu'il n'est pas enregistré.
    fn beside(&self, what: &str) -> PathBuf {
        let s = self.session();
        let own = s.path().and_then(|p| Some((p.parent()?, p.file_stem()?.to_string_lossy().into_owned())));
        own.map_or_else(|| self.dirs.own.join(what), |(d, n)| d.join(format!("{n} - {what}")))
    }

    /// Prépare une image à retoucher et rend son fichier `.ocv`. Une photo du montage : son clip montre désormais la
    /// version retouchée. Sinon : l'image du film à cet instant, posée au-dessus.
    pub fn to_pics(&self, clip: Option<Id>, t: Time) -> Result<PathBuf, ApiError> {
        let (project, id) = self.opened();
        let seq = project.sequence(id).ok_or(EditError::Missing)?;
        let photo = clip.and_then(|c| {
            let c = seq.clips().find(|x| x.id == c)?;
            Some((c.id, project.media(c.media()?).filter(|m| m.kind == MediaKind::Image)?))
        });
        if let Some((_, m)) = photo {
            if Path::new(&m.path).extension().is_some_and(|e| e.eq_ignore_ascii_case("ocv")) {
                return Ok(PathBuf::from(&m.path));
            }
        }
        let name =
            photo.and_then(|(_, m)| Path::new(&m.name).file_stem()).map_or("Image".into(), |n| n.to_string_lossy());
        let dir = self.beside("images");
        let path = (1..10000)
            .map(|n| {
                dir.join(if photo.is_some() && n == 1 { format!("{name}.ocv") } else { format!("{name} {n}.ocv") })
            })
            .find(|p| !p.exists())
            .ok_or(MediaError::Write)?;
        match photo {
            Some((_, m)) => to_ocv(Path::new(&m.path), &path)?,
            None => {
                let files = files(&project, &|_| None);
                let (w, h, rgba) = export::single(&project, id, &files, &self.worker.steady, t)
                    .map_err(|e| ApiError::new("export", e.to_string()))?;
                write_ocv(&path, &rgba, w, h)?;
            }
        }
        let media = probe(&path)?;
        self.session().change("Retoucher dans OpenPics", |p| {
            let new = Session::add_media(p, vec![media]).first().copied().ok_or(EditError::Missing)?;
            let op = match photo {
                Some((clip, _)) => Op::Relink { id: clip, media: new },
                None => {
                    let source = Source {
                        content: Content::Media { media: new },
                        name: None,
                        from: None,
                        to: None,
                        duration: Some(Time::secs(2)),
                        no_video: false,
                        no_audio: true,
                    };
                    let ends = Default::default();
                    Op::Place { sources: vec![source], at: t, mode: Mode::Above, video: None, audio: None, ends }
                }
            };
            openvids_core::edit::apply(p, op)
        })?;
        // La date du fichier se note maintenant : une retouche enregistrée dans la seconde passerait inaperçue.
        self.check_images();
        self.changed();
        Ok(path)
    }

    /// Une image retouchée dans un autre logiciel se met à jour toute seule dans le montage.
    pub fn check_images(&self) {
        let project = self.session().committed().clone();
        let mut touched = vec![];
        {
            let mut known = lock(&self.images);
            known.retain(|id, _| project.media(*id).is_some());
            for m in project.media.iter().filter(|m| m.kind == MediaKind::Image) {
                let now = stamp(&m.path);
                let w = known.entry(m.id).or_default();
                if w.path != m.path {
                    *w = Watched { path: m.path.clone(), seen: now, fresh: now, age: w.age };
                } else if now.is_some() && now != w.seen {
                    if now == w.fresh {
                        (w.seen, w.age) = (now, w.age + 1);
                        touched.push(m.clone());
                    }
                    w.fresh = now;
                }
            }
        }
        if touched.is_empty() {
            return;
        }
        // Un recadrage change aussi la taille.
        let sized: Vec<(Id, Media)> = touched
            .iter()
            .filter_map(|m| Some((m.id, probe(Path::new(&m.path)).ok()?, m)))
            .filter(|(_, new, m)| {
                let size = |m: &Media| m.video.as_ref().map(|v| (v.width, v.height));
                size(new) != size(m)
            })
            .map(|(id, new, _)| (id, new))
            .collect();
        if !sized.is_empty() {
            let _ = self.session().relink(sized);
        }
        self.bank.retry();
        self.emit("media:touched", json(&touched.iter().map(|m| m.id).collect::<Vec<_>>()));
        self.changed();
    }

    pub fn task_stop(&self) {
        if let Some(s) = &*lock(&self.analysing) {
            s.store(true, Ordering::Release);
        }
    }

    fn set_captions(&self, sequence: Id, items: Vec<Caption>) -> Result<usize, ApiError> {
        let n = items.len();
        self.session().change("Sous-titres", |p| {
            // La séquence a pu être fermée pendant l'écoute : c'est la sienne qu'on remplit.
            let now = std::mem::replace(&mut p.active, sequence);
            let r = openvids_core::edit::apply(p, Op::SetCaptions { items });
            p.active = now;
            r
        })?;
        self.changed();
        Ok(n)
    }

    pub fn captions_import(&self, path: &Path) -> Result<usize, ApiError> {
        // Un fichier de sous-titres pèse quelques centaines de Ko : au-delà, c'est autre chose.
        if std::fs::metadata(path)?.len() > 32 << 20 {
            return Err(ApiError::new("captions", "Ce fichier ne contient pas de sous-titres."));
        }
        let items = subtitles::parse(&subtitles::decode(&std::fs::read(path)?));
        if items.is_empty() {
            return Err(ApiError::new("captions", "Ce fichier ne contient pas de sous-titres."));
        }
        let id = self.session().committed().active;
        self.set_captions(id, items)
    }

    /// `.vtt` ou `.srt`, selon le nom.
    pub fn captions_export(&self, path: &Path) -> Result<(), ApiError> {
        let p = self.session().committed().clone();
        let Some(s) = p.sequence(p.active) else { return Ok(()) };
        let vtt = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vtt"));
        let text = if vtt { subtitles::vtt(&s.captions.items) } else { subtitles::srt(&s.captions.items) };
        Ok(std::fs::write(path, text)?)
    }

    /// Ce que l'autre logiciel ne recevra pas. Sans `path`, rien n'est écrit.
    pub fn montage_export(&self, format: &str, path: Option<&Path>) -> Result<Vec<Left>, ApiError> {
        let kind = Kind::from_extension(format).ok_or_else(|| ApiError::new("exchange", ExchangeError::Unknown))?;
        let p = self.session().committed().clone();
        let Some((text, left)) = exchange::export(&p, kind) else { return Ok(vec![]) };
        if let Some(path) = path {
            std::fs::write(path, text)?;
        }
        Ok(left.into_iter().map(|(what, count)| Left { what, count: count as u32 }).collect())
    }

    /// Ouvre un montage fait ailleurs dans une nouvelle séquence.
    pub fn montage_import(&self, path: &Path) -> Result<(), ApiError> {
        let p = self.session().committed().clone();
        let read = exchange::load(path, &p)?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.session().change("Ouvrir un montage", |p| {
            exchange::place(p, read, &name);
            Ok(Done::default())
        })?;
        self.session().check_files();
        self.changed();
        self.seek(Which::Program, Time::ZERO);
        Ok(())
    }

    fn told_progress(&self) -> impl Fn(f64) -> bool + '_ {
        let last = Mutex::new(std::time::Instant::now());
        move |p| {
            let mut last = lock(&last);
            if last.elapsed() > Duration::from_millis(150) {
                *last = std::time::Instant::now();
                self.emit("import:progress", serde_json::json!({ "done": (p * 100.0) as u32, "total": 100 }));
            }
            true
        }
    }

    /// Règle la sortie du film à `target` LUFS, crêtes comprises.
    pub fn level_output(&self, target: f64) -> Result<level::Level, ApiError> {
        let p = self.session().committed().clone();
        let id = p.active;
        let silent = || ApiError::new("sound", "Il n'y a aucun son à régler dans ce montage.");
        let l = level::output(&p, id, &files(&p, &|_| None), target.clamp(-40.0, -6.0), &self.told_progress())
            .map_err(|()| silent())?
            .ok_or_else(silent)?;
        self.session().change("Régler le volume", |p| {
            level::set_output(p, id, l.gain);
            Ok(Done::default())
        })?;
        self.changed();
        Ok(l)
    }

    /// Met des clips au même volume perçu. Rend combien ont changé.
    pub fn level_clips(&self, ids: &[Id], target: f64) -> Result<usize, ApiError> {
        let p = self.session().committed().clone();
        let Some(s) = p.sequence(p.active) else { return Ok(0) };
        let f = files(&p, &|_| None);
        let list: Vec<&Arc<Clip>> = s.audio.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id)).collect();
        let told = self.told_progress();
        let mut set: Vec<(Id, f64)> = vec![];
        for (i, c) in list.iter().enumerate() {
            told(i as f64 / list.len() as f64);
            if let Some(g) = level::clip(&p, c, &f, target.clamp(-40.0, -6.0)) {
                set.push((c.id, (g * 10.0).round() / 10.0));
            }
        }
        if set.is_empty() {
            return Err(ApiError::new("sound", "Il n'y a aucun son à régler dans ces plans."));
        }
        self.session().change("Égaliser les volumes", |p| {
            let active = p.active;
            let Some(s) = p.sequence_mut(active) else { return Ok(Done::default()) };
            for t in s.audio.iter_mut().filter(|t| t.clips.iter().any(|c| set.iter().any(|x| x.0 == c.id))) {
                for c in &mut Arc::make_mut(t).clips {
                    let Some((_, g)) = set.iter().find(|x| x.0 == c.id) else { continue };
                    let gain = &mut Arc::make_mut(c).sound.gain;
                    // Une courbe de volume garde sa forme : elle monte ou descend d'un bloc.
                    gain.keys.iter_mut().for_each(|k| k.v = (k.v + g).clamp(-60.0, 24.0));
                    gain.v = *g;
                }
            }
            Ok(Done::default())
        })?;
        self.changed();
        Ok(set.len())
    }

    /// Recopie le projet dans le dossier de secours s'il a changé.
    pub fn copy_for_recovery(&self) {
        let job = self.session().to_copy();
        if let Some((name, path, p)) = job {
            // Un disque plein ne doit pas gêner le travail en cours : l'enregistrement le dira.
            let _ = recovery::write(&self.dirs.recovery, &name, path.as_deref(), &p);
        }
    }

    pub fn drop_recovery(&self) {
        let _ = std::fs::remove_file(recovery::file_for(&self.dirs.recovery));
    }

    // ─── Lecture ────────────────────────────────────────────────────────

    pub fn time(&self, which: Which) -> Time {
        let m = self.monitors();
        self.time_in(&m, which)
    }

    pub fn time_in(&self, m: &Monitors, which: Which) -> Time {
        if m.active == which { self.player.now() } else { m.list.get(which.index()).map_or(Time::ZERO, |x| x.parked) }
    }

    /// Donne la main à un moniteur.
    pub fn focus(&self, which: Which) {
        let mut m = self.monitors();
        if m.active == which {
            return;
        }
        let now = self.player.now();
        self.player.pause();
        let old = m.active.index();
        if let Some(x) = m.list.get_mut(old) {
            x.parked = now;
        }
        m.active = which;
        if let Some(x) = m.list.get(which.index()) {
            self.player.load(x.project.clone(), x.sequence);
            self.player.set_loop(x.range);
            self.player.seek(x.parked);
        }
    }

    pub fn play(&self, which: Which, speed: f64) {
        self.focus(which);
        self.player.play(speed);
        self.redraw();
    }

    pub fn pause(&self) {
        // On s'arrête sur une image, pas entre deux.
        let was = self.player.playing().is_some();
        self.player.pause();
        if was {
            let m = self.monitors();
            let rate = m.list.get(m.active.index()).and_then(|x| x.sequence().map(|s| s.rate));
            if let Some(r) = rate {
                self.player.seek(r.floor(self.player.now()));
            }
        }
        self.redraw();
    }

    pub fn seek(&self, which: Which, t: Time) {
        {
            let mut m = self.monitors();
            if m.active == which {
                self.player.seek(t);
            } else if let Some(x) = m.list.get_mut(which.index()) {
                x.parked = t.max(Time::ZERO);
            }
        }
        self.redraw();
    }

    pub fn set_loop(&self, which: Which, range: Option<(Time, Time)>) {
        let mut m = self.monitors();
        let active = m.active == which;
        if let Some(x) = m.list.get_mut(which.index()) {
            x.range = range;
        }
        if active {
            self.player.set_loop(range);
        }
    }

    /// Ouvre un média dans le moniteur source.
    pub fn open_source(&self, id: Option<Id>) {
        let project = self.session().project().clone();
        {
            let mut m = self.monitors();
            if m.source == id {
                return;
            }
            m.source = id;
            let at = id.and_then(|i| project.media(i)).and_then(|x| x.mark_in).unwrap_or_default();
            if let Some(x) = m.list.get_mut(Which::Source.index()) {
                *x = Monitor::new();
                x.sequence = 1;
                x.parked = at;
                if let Some(media) = id.and_then(|i| project.media(i)) {
                    x.project = Arc::new(alone(media, &project));
                }
            }
            if m.active == Which::Source {
                self.player.pause();
                if let Some(x) = m.list.get(Which::Source.index()) {
                    self.player.load(x.project.clone(), x.sequence);
                    self.player.seek(at);
                }
            }
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.redraw();
    }

    // ─── Export ─────────────────────────────────────────────────────────

    pub fn jobs(&self) -> Vec<JobDto> {
        lock(&self.jobs).iter().map(|j| j.dto.clone()).collect()
    }

    fn emit_jobs(&self) {
        self.emit("export:changed", json(&self.jobs()));
    }

    pub fn export(&self, settings: ExportSettings, sequence: Option<Id>) -> u32 {
        let project = self.session().committed().clone();
        let sequence = sequence.unwrap_or(project.active);
        let id = self.next_job.fetch_add(1, Ordering::Relaxed);
        let name = Path::new(&settings.path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let dto = JobDto {
            id,
            name,
            path: settings.path.clone(),
            state: JobState::Waiting,
            done: 0.0,
            left: None,
            error: None,
            bytes: 0,
        };
        lock(&self.jobs).push(Job { dto, settings, project, sequence, stop: Arc::default() });
        self.jobs_change.notify_all();
        self.emit_jobs();
        id
    }

    /// Arrête un export, ou retire de la liste celui qui est fini.
    pub fn cancel_job(&self, id: u32) {
        {
            let mut jobs = lock(&self.jobs);
            if let Some(i) = jobs.iter().position(|j| j.dto.id == id) {
                match jobs.get(i).map(|j| j.dto.state) {
                    Some(JobState::Running) => {
                        if let Some(j) = jobs.get(i) {
                            j.stop.store(true, Ordering::Release);
                        }
                    }
                    _ => {
                        jobs.remove(i);
                    }
                }
            }
        }
        self.emit_jobs();
    }

    pub fn exporting(&self) -> bool {
        lock(&self.jobs).iter().any(|j| matches!(j.dto.state, JobState::Waiting | JobState::Running))
    }

    fn job(&self, id: u32, f: impl FnOnce(&mut JobDto)) {
        if let Some(j) = lock(&self.jobs).iter_mut().find(|j| j.dto.id == id) {
            f(&mut j.dto);
        }
        self.emit_jobs();
    }

    /// Un tour du fil d'export : attend un peu, puis traite le premier de la file.
    fn work(&self) {
        let next = {
            let jobs = lock(&self.jobs);
            let wait = |j: &mut Vec<Job>| !j.iter().any(|j| j.dto.state == JobState::Waiting);
            let (mut jobs, _) = self
                .jobs_change
                .wait_timeout_while(jobs, Duration::from_secs(2), wait)
                .unwrap_or_else(|e| e.into_inner());
            jobs.iter_mut().find(|j| j.dto.state == JobState::Waiting).map(|j| {
                j.dto.state = JobState::Running;
                (j.dto.id, j.settings.clone(), j.project.clone(), j.sequence, j.stop.clone())
            })
        };
        let Some((id, settings, project, sequence, stop)) = next else { return };
        self.emit_jobs();
        // Toujours les originaux, jamais les copies légères.
        let files = files(&project, &|_| None);
        let mut last = std::time::Instant::now() - Duration::from_secs(1);
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            export::run(&project, sequence, &files, &self.worker.steady, &settings, &mut |p| {
                if last.elapsed() > Duration::from_millis(150) {
                    last = std::time::Instant::now();
                    self.job(id, |j| (j.done, j.left) = (p.done, p.left));
                }
                !stop.load(Ordering::Acquire)
            })
        }))
        .unwrap_or(Err(ExportError::Crash));
        self.job(id, |j| match run {
            Ok(path) => {
                (j.state, j.done, j.left) = (JobState::Done, 1.0, None);
                j.bytes = weight(&path);
                j.path = path.display().to_string();
            }
            Err(ExportError::Cancelled) => j.state = JobState::Cancelled,
            Err(e) => (j.state, j.error) = (JobState::Failed, Some(e.to_string())),
        });
    }
}

/// Poids d'un fichier, ou de tout ce que contient un dossier d'images.
fn weight(path: &Path) -> u64 {
    match std::fs::read_dir(path) {
        Ok(list) => list.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum(),
        Err(_) => path.metadata().map_or(0, |m| m.len()),
    }
}

/// Barres du dessin des silences.
const BARS: usize = 600;

impl Stage for Studio {
    fn busy(&self) -> bool {
        self.player.playing().is_some() || lock(&self.jobs).iter().any(|j| j.dto.state == JobState::Running)
    }
    fn files(&self, p: &Project) -> Files {
        files(p, &|_| None)
    }
    fn ready(&self) {
        let project = self.session().project().clone();
        self.bank.set_files(&self.seen(&project));
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.redraw();
        self.told();
    }
    fn told(&self) {
        self.emit("backstage:changed", json(&self.backstage()));
    }
}

/// Pose des médias : les sons sur la piste de musique, le reste à la suite.
fn put(p: &mut Project, ids: &[Id], mode: Mode, at: Time) -> Result<Done, EditError> {
    let source = |id: Id| Source {
        content: Content::Media { media: id },
        name: None,
        from: None,
        to: None,
        duration: None,
        no_video: false,
        no_audio: false,
    };
    let audio = |id: &Id| p.media(*id).is_some_and(|m| m.kind == MediaKind::Audio);
    let (music, films): (Vec<Id>, Vec<Id>) = ids.iter().copied().partition(audio);
    let mut done = Done::default();
    for (list, mode) in [(films, mode), (music, if mode == Mode::Append { Mode::Music } else { mode })] {
        if list.is_empty() {
            continue;
        }
        let sources = list.into_iter().map(source).collect();
        let d = openvids_core::edit::apply(
            p,
            Op::Place { sources, at, mode, video: None, audio: None, ends: Default::default() },
        )?;
        done = Done { select: d.select.or(done.select), go: done.go.or(d.go) };
    }
    Ok(done)
}

/// Fichiers contenus dans les dossiers donnés, un niveau, dans l'ordre des noms.
fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = vec![];
    for p in paths {
        if p.is_dir() {
            let mut inner: Vec<PathBuf> = std::fs::read_dir(p)
                .map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file()).collect())
                .unwrap_or_default();
            inner.retain(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')));
            inner.sort();
            out.extend(inner);
        } else {
            out.push(p.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// Un petit projet qui ne contient que ce média : de quoi le lire dans le moniteur source.
fn alone(m: &Arc<Media>, from: &Project) -> Project {
    let mut p = Project { media: vec![m.clone()], ..Project::default() };
    let id = p.active;
    let main = from.active();
    let clip = Clip {
        id: 1,
        duration: if m.kind == MediaKind::Image { Time::secs(5) } else { m.duration },
        content: Content::Media { media: m.id },
        ..Clip::default()
    };
    if let Some(s) = p.sequence_mut(id) {
        s.id = 1;
        match &m.video {
            Some(v) => {
                (s.width, s.height) = (v.width.max(16) / 2 * 2, v.height.max(16) / 2 * 2);
                s.rate = if m.kind == MediaKind::Image { main.map_or(s.rate, |m| m.rate) } else { v.rate };
            }
            None => s.rate = main.map_or(s.rate, |m| m.rate),
        }
        let clip = Arc::new(Clip { duration: s.rate.snap(clip.duration).max(s.rate.frame()), ..clip });
        let track = |on: bool| {
            Arc::new(Track { id: 2, clips: if on { vec![clip.clone()] } else { vec![] }, ..Track::default() })
        };
        s.video = vec![track(m.video.is_some())];
        s.audio = vec![track(m.audio.is_some())];
    }
    p.active = 1;
    p
}
