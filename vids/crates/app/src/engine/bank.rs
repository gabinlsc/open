//! La réserve d'images décodées. Chaque média a son fil de décodage ; la mémoire totale est bornée. L'affichage ne
//! décode jamais : il annonce ce dont il aura besoin, et prend ce qui est prêt.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use openvids_core::{Id, MediaKind, Project, Time};
use openvids_gpu::{Images, Pixels, Source};
use openvids_media::{MediaError, VideoReader, read_still};

use super::steady::Steady;
use super::{File, Files};

const ALWAYS: Time = Time(i64::MAX);
const NEVER: Time = Time(i64::MIN);
/// Lecteurs ouverts sur un même fichier : deux plans du même film peuvent se croiser dans une transition.
const READERS: usize = 3;
/// Un fil sans travail ferme ses fichiers.
const IDLE: Duration = Duration::from_secs(20);

struct Held {
    until: Time,
    pixels: Pixels,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Lane {
    file: Option<File>,
    /// Change avec le fichier : un fil parti sur l'ancien jette son travail.
    age: u64,
    frames: BTreeMap<Time, Held>,
    wants: Vec<Time>,
    running: bool,
    /// Poids des lecteurs ouverts, et dernière fois qu'on a voulu une image d'ici.
    open: usize,
    seen: u64,
    failed: Option<MediaError>,
    /// Lecture en échec à cet instant : on ne s'acharne pas.
    bad: Vec<Time>,
}

impl Lane {
    fn at(&self, t: Time) -> Option<(&Time, &Held)> {
        self.frames.range(..=t).next_back().filter(|(_, h)| t < h.until)
    }
    /// La prochaine à décoder. Réserve pleine : seulement ce qui presse, rien d'avance.
    fn next(&self, full: bool) -> Option<Time> {
        self.wants
            .iter()
            .take(if full { 2 } else { usize::MAX })
            .copied()
            .find(|&t| self.at(t).is_none() && !self.bad.contains(&t))
    }
}

struct State {
    lanes: HashMap<Id, Lane>,
    bytes: usize,
    clock: u64,
}

impl State {
    fn open(&self) -> usize {
        self.lanes.values().map(|l| l.open).sum()
    }
    /// Trop de fichiers ouverts : à celui qui sert depuis le plus longtemps de céder, jamais à ceux de l'image en cours.
    fn must_close(&self, id: Id, limit: usize) -> bool {
        let idle = |l: &Lane| l.open > 0 && l.wants.is_empty();
        let Some(me) = self.lanes.get(&id).filter(|l| idle(l)) else { return false };
        self.open() > limit && self.lanes.iter().all(|(i, l)| !idle(l) || (me.seen, id) <= (l.seen, *i))
    }
}

struct Inner {
    state: Mutex<State>,
    change: Condvar,
    /// Prévient l'affichage qu'une image attendue est arrivée.
    wake: Box<dyn Fn() + Send + Sync>,
    budget: usize,
    hardware: AtomicBool,
    closing: AtomicBool,
}

pub struct Bank {
    inner: Arc<Inner>,
}

impl Drop for Bank {
    fn drop(&mut self) {
        self.inner.closing.store(true, Ordering::Release);
        self.inner.change.notify_all();
    }
}

/// Un quart de la mémoire de la machine, 1,5 Go au plus.
pub fn default_budget() -> usize {
    let total = memory().unwrap_or(4 << 30);
    (total / 4).clamp(256 << 20, 1536 << 20) as usize
}

#[cfg(all(windows, feature = "shell"))]
fn memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: la structure est à nous, et sa taille est annoncée comme l'exige Windows.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullTotalPhys)
    }
}
#[cfg(not(all(windows, feature = "shell")))]
fn memory() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemTotal"))?;
    line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|k| k * 1024)
}

/// Ce que la réserve a pour un instant.
pub struct Got {
    pub pixels: Pixels,
    /// L'image exacte, et non sa voisine la plus proche.
    pub exact: bool,
}

impl Bank {
    pub fn new(budget: usize, hardware: bool, wake: impl Fn() + Send + Sync + 'static) -> Bank {
        Bank {
            inner: Arc::new(Inner {
                state: Mutex::new(State { lanes: HashMap::new(), bytes: 0, clock: 0 }),
                change: Condvar::new(),
                wake: Box::new(wake),
                budget,
                hardware: AtomicBool::new(hardware),
                closing: AtomicBool::new(false),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_files(&self, files: &Files) {
        let mut s = self.lock();
        let State { lanes, bytes, .. } = &mut *s;
        for (id, lane) in lanes.iter_mut() {
            let new = files.get(id);
            if lane.file.as_ref() != new {
                *bytes -= lane.frames.values().map(|h| h.bytes).sum::<usize>();
                *lane = Lane {
                    file: new.cloned(),
                    age: lane.age + 1,
                    running: lane.running,
                    open: lane.open,
                    ..Lane::default()
                };
            }
        }
        for (id, f) in files {
            lanes.entry(*id).or_insert_with(|| Lane { file: Some(f.clone()), ..Lane::default() });
        }
        drop(s);
        self.inner.change.notify_all();
    }

    /// Un fichier retrouvé ou réparé mérite un nouvel essai.
    pub fn retry(&self) {
        let mut s = self.lock();
        s.lanes.values_mut().for_each(|l| (l.failed, l.bad) = (None, vec![]));
    }

    /// Images voulues, les plus urgentes d'abord. Remplace la demande précédente.
    pub fn want(&self, list: &[(Id, Time)]) {
        let mut s = self.lock();
        s.clock += 1;
        let clock = s.clock;
        s.lanes.values_mut().for_each(|l| l.wants.clear());
        let mut start = vec![];
        for &(id, t) in list {
            let Some(lane) = s.lanes.get_mut(&id) else { continue };
            if !lane.file.as_ref().is_some_and(|f| f.kind != MediaKind::Audio) || lane.failed.is_some() {
                continue;
            }
            lane.wants.push(t);
            lane.seen = clock;
            if let Some(h) = lane.frames.range_mut(..=t).next_back().map(|(_, h)| h).filter(|h| t < h.until) {
                h.used = clock;
            } else if !lane.running {
                lane.running = true;
                start.push(id);
            }
        }
        drop(s);
        self.inner.change.notify_all();
        for id in start {
            let inner = self.inner.clone();
            let ok =
                std::thread::Builder::new().name("openvids-images".into()).spawn(move || decode(&inner, id)).is_ok();
            if !ok {
                if let Some(l) = self.lock().lanes.get_mut(&id) {
                    l.running = false;
                }
            }
        }
    }

    pub fn get(&self, id: Id, t: Time) -> Option<Got> {
        let s = self.lock();
        let lane = s.lanes.get(&id)?;
        if let Some((_, h)) = lane.at(t) {
            return Some(Got { pixels: h.pixels.clone(), exact: true });
        }
        // La plus proche, en attendant mieux.
        let before = lane.frames.range(..=t).next_back();
        let after = lane.frames.range(t..).next();
        let gap = |x: &Option<(&Time, &Held)>| x.map_or(i64::MAX, |(k, _)| t.0.saturating_sub(k.0).saturating_abs());
        let near = if gap(&before) <= gap(&after) { before } else { after };
        near.map(|(_, h)| Got { pixels: h.pixels.clone(), exact: false })
    }

    /// Ce média ne se lit pas : inutile d'attendre.
    pub fn failed(&self, id: Id) -> Option<MediaError> {
        self.lock().lanes.get(&id).and_then(|l| l.failed.clone())
    }

    /// Attend l'image exacte : export et images figées.
    pub fn wait(&self, id: Id, t: Time, limit: Duration) -> Option<Pixels> {
        let end = Instant::now() + limit;
        let mut s = self.lock();
        loop {
            let lane = s.lanes.get(&id)?;
            if let Some((_, h)) = lane.at(t) {
                return Some(h.pixels.clone());
            }
            if lane.failed.is_some() || lane.bad.contains(&t) || !lane.wants.contains(&t) {
                // Une image abîmée au milieu d'un film : sa voisine vaut mieux qu'un trou.
                return lane.frames.range(..=t).next_back().map(|(_, h)| h.pixels.clone());
            }
            let left = end.checked_duration_since(Instant::now())?;
            s = self.inner.change.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    pub fn bytes(&self) -> usize {
        self.lock().bytes
    }

    pub fn set_hardware(&self, on: bool) {
        self.inner.hardware.store(on, Ordering::Release);
    }
}

/// Poids permis aux lecteurs ouverts : chacun garde une vingtaine d'images, 250 Mo en 4K.
fn open_limit(budget: usize) -> usize {
    budget / 2
}

fn decode(inner: &Inner, id: Id) {
    loop {
        let mut readers: Vec<(VideoReader, u64)> = vec![];
        work(inner, id, &mut readers);
        drop(readers);
        // Le poids se rend une fois la mémoire vraiment rendue. Une demande a pu arriver entre-temps : on y retourne.
        let mut s = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let full = s.bytes >= inner.budget;
        let stop = inner.closing.load(Ordering::Acquire);
        let Some(l) = s.lanes.get_mut(&id) else { return };
        l.open = 0;
        l.running = !stop && l.failed.is_none() && l.file.is_some() && l.next(full).is_some();
        let again = l.running;
        drop(s);
        inner.change.notify_all();
        if !again {
            return;
        }
    }
}

fn work(inner: &Inner, id: Id, readers: &mut Vec<(VideoReader, u64)>) {
    let limit = open_limit(inner.budget);
    let weigh = |r: &[(VideoReader, u64)]| r.iter().map(|r| r.0.weight()).sum::<usize>();
    let mut age = u64::MAX;
    let mut turn = 0u64;
    let lock = || inner.state.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        // Attendre du travail.
        let mut s = lock();
        let since = Instant::now();
        let (file, t) = loop {
            let stop = inner.closing.load(Ordering::Acquire);
            let full = s.bytes >= inner.budget;
            let Some(lane) = s.lanes.get_mut(&id) else { return };
            if stop || lane.failed.is_some() || lane.file.is_none() || since.elapsed() > IDLE {
                return;
            }
            if lane.age != age {
                age = lane.age;
                lane.open = 0;
                readers.clear();
            }
            if let (Some(t), Some(f)) = (lane.next(full), lane.file.clone()) {
                break (f, t);
            }
            if s.must_close(id, limit) {
                return;
            }
            s = inner.change.wait_timeout(s, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner()).0;
        };
        // Un second lecteur sur le même fichier est un confort : seulement s'il reste de la place.
        let room = readers.first().is_none_or(|r| s.open() + r.0.weight() <= limit);
        drop(s);

        if file.kind == MediaKind::Image {
            let still = read_still(&file.path);
            let mut s = lock();
            match still {
                Ok(p) => put(&mut s, inner, id, age, (NEVER, ALWAYS), Pixels::Still(Arc::new(p))),
                Err(e) => fail(&mut s, id, age, e),
            }
            drop(s);
            inner.change.notify_all();
            (inner.wake)();
            continue;
        }

        // Le lecteur déjà bien placé, sinon le moins utilisé, sinon un nouveau.
        turn += 1;
        let i = match readers.iter().position(|(r, _)| r.near(t)) {
            Some(i) => i,
            None if readers.len() < READERS && room => {
                match VideoReader::open(&file.path, inner.hardware.load(Ordering::Acquire)) {
                    Ok(r) => {
                        readers.push((r, turn));
                        if let Some(l) = lock().lanes.get_mut(&id) {
                            l.open = weigh(readers);
                        }
                        // Aux fichiers qui ne servent plus de se fermer.
                        inner.change.notify_all();
                        readers.len() - 1
                    }
                    Err(e) => {
                        fail(&mut lock(), id, age, e);
                        inner.change.notify_all();
                        (inner.wake)();
                        continue;
                    }
                }
            }
            None => readers.iter().enumerate().min_by_key(|(_, r)| r.1).map_or(0, |(i, _)| i),
        };
        let Some((reader, used)) = readers.get_mut(i) else { continue };
        *used = turn;
        let result = reader.frame_at(t, &mut |f, until| {
            let mut s = lock();
            put(&mut s, inner, id, age, (f.t, until), Pixels::Frame(f.clone()));
        });
        let mut s = lock();
        match result {
            Ok(f) => {
                // Avant la première image, ou après la dernière : elle vaut pour tout ce qui dépasse.
                let covered = s.lanes.get(&id).is_some_and(|l| l.at(t).is_some());
                if !covered {
                    let span = if t < f.t { (NEVER, f.t + Time(1)) } else { (f.t, ALWAYS) };
                    put(&mut s, inner, id, age, span, Pixels::Frame(f));
                }
            }
            Err(e) => {
                if let Some(l) = s.lanes.get_mut(&id).filter(|l| l.age == age) {
                    l.bad.push(t);
                    // Quelques images perdues, c'est un fichier abîmé ; beaucoup d'affilée, il est illisible.
                    if l.frames.is_empty() || l.bad.len() > 200 {
                        l.failed = Some(e);
                    }
                }
                readers.remove(i);
                if let Some(l) = s.lanes.get_mut(&id) {
                    l.open = weigh(readers);
                }
            }
        }
        drop(s);
        inner.change.notify_all();
        (inner.wake)();
    }
}

fn fail(s: &mut State, id: Id, age: u64, e: MediaError) {
    if let Some(l) = s.lanes.get_mut(&id).filter(|l| l.age == age) {
        l.failed = Some(e);
    }
}

fn put(s: &mut State, inner: &Inner, id: Id, age: u64, (from, until): (Time, Time), pixels: Pixels) {
    let clock = s.clock;
    let Some(lane) = s.lanes.get_mut(&id).filter(|l| l.age == age) else { return };
    let bytes = match &pixels {
        Pixels::Frame(f) => f.bytes(),
        Pixels::Still(p) => p.rgba.len(),
    };
    let wanted = lane.wants.iter().any(|&t| from <= t && t < until);
    let held = Held { until, pixels, bytes, used: if wanted { clock } else { clock.saturating_sub(1) } };
    let old = lane.frames.insert(from, held).map_or(0, |h| h.bytes);
    s.bytes = s.bytes + bytes - old;
    // Trop plein : on oublie ce qui n'a pas servi depuis le plus longtemps, jamais ce qu'on attend.
    while s.bytes > inner.budget {
        let oldest = s
            .lanes
            .iter()
            .flat_map(|(id, l)| l.frames.iter().map(move |(t, h)| (h.used, *id, *t, h.until, &l.wants)))
            .filter(|(_, i, t, until, wants)| (*i, *t) != (id, from) && !wants.iter().any(|w| t <= w && w < until))
            .min_by_key(|x| (x.0, x.2))
            .map(|x| (x.1, x.2));
        let Some((i, t)) = oldest else { break };
        let gone = s.lanes.get_mut(&i).and_then(|l| l.frames.remove(&t)).map_or(0, |h| h.bytes);
        s.bytes -= gone;
    }
}

/// Une image de média telle que le moteur graphique la veut.
pub fn source(p: &Project, id: Id, pixels: Pixels) -> Option<Source> {
    if super::renders::is_render(id) {
        let Pixels::Frame(f) = &pixels else { return None };
        return Some(Source { width: f.width, height: f.height, pixels, turns: 0, color: None });
    }
    let m = p.media(id)?;
    let v = m.video.as_ref()?;
    Some(Source { pixels, width: v.width.max(1), height: v.height.max(1), turns: v.turns, color: m.color })
}

/// Vue de la réserve pour composer une image : dit si elle était complète.
pub struct Ready<'a> {
    pub bank: &'a Bank,
    pub project: &'a Project,
    pub steady: &'a Steady,
    pub complete: std::cell::Cell<bool>,
    pub empty: std::cell::Cell<bool>,
}

impl<'a> Ready<'a> {
    pub fn new(bank: &'a Bank, project: &'a Project, steady: &'a Steady) -> Ready<'a> {
        Ready { bank, project, steady, complete: true.into(), empty: false.into() }
    }
}

impl Images for Ready<'_> {
    fn image(&self, media: Id, t: Time) -> Option<Source> {
        let got = self.bank.get(media, t);
        if !got.as_ref().is_some_and(|g| g.exact) && self.bank.failed(media).is_none() {
            self.complete.set(false);
            self.empty.set(self.empty.get() || got.is_none());
        }
        source(self.project, media, got?.pixels)
    }
    fn motion(&self, media: Id, e: &openvids_core::Effect, t: Time, u: Time) -> Option<openvids_gpu::Motion> {
        self.steady.motion(self.project, media, e, t, u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_idle_file_closes_first_and_never_one_on_screen() {
        let lane = |open, seen, wants: &[i64]| Lane {
            open,
            seen,
            wants: wants.iter().map(|&t| Time(t)).collect(),
            ..Lane::default()
        };
        let lanes = [(1, lane(300, 9, &[0])), (2, lane(300, 2, &[])), (3, lane(300, 5, &[])), (4, lane(0, 1, &[]))];
        let mut s = State { lanes: lanes.into_iter().collect(), bytes: 0, clock: 9 };
        let closing = |s: &State, limit| (1..=4).filter(|&i| s.must_close(i, limit)).collect::<Vec<_>>();
        assert_eq!(closing(&s, 900), [0u32; 0]);
        assert_eq!(closing(&s, 700), [2]);
        s.lanes.insert(2, lane(0, 2, &[]));
        assert_eq!(closing(&s, 500), [3]);
        // Il ne reste que ce qu'on regarde : on dépasse plutôt que de ne rien montrer.
        s.lanes.insert(3, lane(0, 5, &[]));
        assert_eq!(closing(&s, 100), [0u32; 0]);
    }
}
