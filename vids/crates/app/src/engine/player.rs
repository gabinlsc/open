//! La lecture. L'horloge, c'est le son : le temps affiché est celui des échantillons réellement joués. Sans carte
//! son, une horloge régulière prend le relais et tout le reste fonctionne pareil.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use openvids_core::{Id, Project, Time};
use openvids_sound::{Levels, Loudness, Meter, Mixer};

use super::sounds::SoundBank;

/// Blocs calculés d'un coup, en échantillons.
const BLOCK: usize = 512;
/// Son préparé d'avance : assez pour ne pas craquer, assez peu pour qu'un réglage s'entende tout de suite.
const AHEAD: f64 = 0.10;

/// Ce que la carte son consomme.
pub struct Ring {
    queue: Mutex<VecDeque<f32>>,
    clock: Mutex<Clock>,
    rate: AtomicU64,
    device: AtomicBool,
    /// Le périphérique a disparu ou changé : à rouvrir.
    lost: AtomicBool,
}

#[derive(Clone, Copy)]
struct Clock {
    /// Échantillons pris par la carte depuis la dernière remise à zéro.
    taken: u64,
    /// Dernière prise, sa longueur, et le retard de la carte.
    at: Instant,
    last: u64,
    latency: Duration,
}

impl Ring {
    fn new() -> Ring {
        Ring {
            queue: Mutex::new(VecDeque::new()),
            clock: Mutex::new(Clock { taken: 0, at: Instant::now(), last: 0, latency: Duration::ZERO }),
            rate: AtomicU64::new(48000),
            device: AtomicBool::new(false),
            lost: AtomicBool::new(false),
        }
    }

    fn rate(&self) -> u32 {
        self.rate.load(Ordering::Acquire) as u32
    }

    fn flush(&self) {
        let mut q = lock(&self.queue);
        q.clear();
        let mut c = lock(&self.clock);
        *c = Clock { taken: 0, at: Instant::now(), last: 0, latency: c.latency };
    }

    /// Échantillons entendus depuis la remise à zéro.
    fn heard(&self) -> f64 {
        let c = *lock(&self.clock);
        let rate = f64::from(self.rate());
        if !self.device.load(Ordering::Acquire) {
            return c.at.elapsed().as_secs_f64() * rate;
        }
        // Entre deux prises, le temps avance avec l'horloge de la machine, sans dépasser ce qui a été pris.
        let since = (c.at.elapsed().as_secs_f64() * rate).min(c.last as f64);
        (c.taken as f64 - c.last as f64 + since - c.latency.as_secs_f64() * rate).max(0.0)
    }

    /// Appelé par la carte son. Rien à jouer : du silence, et l'horloge attend.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn take(&self, out: &mut [f32], channels: usize, latency: Duration) {
        let mut n = 0;
        if let Ok(mut q) = self.queue.try_lock() {
            for frame in out.chunks_mut(channels.max(1)) {
                let (Some(l), Some(r)) = (q.pop_front(), q.pop_front()) else {
                    frame.fill(0.0);
                    continue;
                };
                n += 1;
                match frame {
                    [m] => *m = (l + r) * 0.5,
                    [a, b, rest @ ..] => {
                        (*a, *b) = (l, r);
                        rest.fill(0.0);
                    }
                    [] => {}
                }
            }
        } else {
            out.fill(0.0);
        }
        if n > 0 {
            if let Ok(mut c) = self.clock.lock() {
                *c = Clock { taken: c.taken + n, at: Instant::now(), last: n, latency };
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct State {
    project: Arc<Project>,
    sequence: Id,
    playing: bool,
    speed: f64,
    base: Time,
    /// Change à chaque départ ou saut : le fil de mélange repart de `base`.
    epoch: u64,
    /// Bornes de lecture en boucle.
    range: Option<(Time, Time)>,
    end: Time,
    volume: f32,
}

/// Niveaux à montrer, à l'instant où ils s'entendent.
#[derive(Debug, Clone, Default)]
pub struct Meters {
    pub levels: Levels,
    pub meter: Option<Meter>,
}

struct Inner {
    state: Mutex<State>,
    change: Condvar,
    sounds: Arc<SoundBank>,
    ring: Arc<Ring>,
    meters: Mutex<VecDeque<(u64, Meters)>>,
    closing: AtomicBool,
    /// La lecture s'est arrêtée seule.
    stopped: Box<dyn Fn() + Send + Sync>,
}

pub struct Player {
    inner: Arc<Inner>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.inner.closing.store(true, Ordering::Release);
        self.inner.change.notify_all();
    }
}

impl Player {
    /// `audible` : ouvrir la carte son.
    pub fn new(sounds: Arc<SoundBank>, audible: bool, stopped: impl Fn() + Send + Sync + 'static) -> Player {
        let ring = Arc::new(Ring::new());
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                project: Arc::new(Project::default()),
                sequence: 0,
                playing: false,
                speed: 1.0,
                base: Time::ZERO,
                epoch: 0,
                range: None,
                end: Time::ZERO,
                volume: 1.0,
            }),
            change: Condvar::new(),
            sounds,
            ring: ring.clone(),
            meters: Mutex::new(VecDeque::new()),
            closing: AtomicBool::new(false),
            stopped: Box::new(stopped),
        });
        if audible {
            let i = inner.clone();
            let _ =
                std::thread::Builder::new().name("openvids-son".into()).spawn(move || output::run(&i.ring, &i.closing));
        }
        let i = inner.clone();
        let _ = std::thread::Builder::new().name("openvids-melange".into()).spawn(move || mix(&i));
        Player { inner }
    }

    fn set(&self, f: impl FnOnce(&mut State)) {
        f(&mut lock(&self.inner.state));
        self.inner.change.notify_all();
    }

    /// Change ce qu'on joue. Pendant la lecture, la suite l'applique sans coupure.
    pub fn load(&self, project: Arc<Project>, sequence: Id) {
        let end = project.sequence(sequence).map(|s| s.duration()).unwrap_or_default();
        let now = self.now();
        self.set(|s| {
            if s.sequence != sequence {
                s.epoch += 1;
                s.base = now;
            }
            (s.project, s.sequence, s.end) = (project, sequence, end);
        });
    }

    pub fn now(&self) -> Time {
        let s = lock(&self.inner.state);
        self.inner.time(&s)
    }

    pub fn playing(&self) -> Option<f64> {
        let s = lock(&self.inner.state);
        s.playing.then_some(s.speed)
    }

    /// `speed` négatif : en arrière.
    pub fn play(&self, speed: f64) {
        let now = self.now();
        self.set(|s| {
            let (a, b) = s.range.unwrap_or((Time::ZERO, s.end));
            // Au bout, on repart du début.
            s.base = if speed > 0.0 && (now >= b || now < a) {
                a
            } else if speed < 0.0 && now <= a {
                b
            } else {
                now
            };
            s.speed = if speed == 0.0 || !speed.is_finite() { 1.0 } else { speed.clamp(-32.0, 32.0) };
            s.playing = s.end > Time::ZERO;
            s.epoch += 1;
        });
        lock(&self.inner.meters).clear();
    }

    pub fn pause(&self) {
        let now = self.now();
        self.set(|s| {
            if s.playing {
                (s.playing, s.base, s.epoch) = (false, now, s.epoch + 1);
            }
        });
        self.inner.ring.flush();
        lock(&self.inner.meters).clear();
    }

    pub fn seek(&self, t: Time) {
        self.set(|s| (s.base, s.epoch) = (t.max(Time::ZERO), s.epoch + 1));
    }

    pub fn set_loop(&self, range: Option<(Time, Time)>) {
        self.set(|s| s.range = range.filter(|r| r.0 < r.1));
    }

    pub fn volume(&self) -> f32 {
        lock(&self.inner.state).volume
    }

    pub fn set_volume(&self, v: f32) {
        self.set(|s| s.volume = v.clamp(0.0, 1.0));
    }

    pub fn meters(&self) -> Meters {
        let heard = self.inner.ring.heard() as u64;
        let mut m = lock(&self.inner.meters);
        while m.len() > 1 && m.get(1).is_some_and(|x| x.0 <= heard) {
            m.pop_front();
        }
        m.front().map(|x| x.1.clone()).unwrap_or_default()
    }

    /// Nom de la sortie : vrai si une carte son joue.
    pub fn audible(&self) -> bool {
        self.inner.ring.device.load(Ordering::Acquire)
    }
}

impl Inner {
    fn time(&self, s: &State) -> Time {
        if !s.playing {
            return s.base;
        }
        let gone = self.ring.heard() / f64::from(self.ring.rate()) * s.speed;
        (s.base + Time::from_secs_lossy(gone)).max(Time::ZERO).min(s.range.map_or(s.end, |r| r.1.max(s.base)))
    }
}

fn mix(inner: &Inner) {
    let mut epoch = u64::MAX;
    let mut mixer: Option<Mixer> = None;
    let mut loud = Loudness::new(48000);
    // Position dans la séquence, en échantillons, et échantillons déjà donnés.
    let (mut at, mut given) = (0f64, 0u64);
    let mut rate = 48000;
    loop {
        let (project, sequence, speed, volume, base) = {
            let mut s = lock(&inner.state);
            loop {
                if inner.closing.load(Ordering::Acquire) {
                    return;
                }
                if s.playing {
                    break;
                }
                epoch = u64::MAX;
                s = inner.change.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            if s.epoch != epoch || rate != inner.ring.rate() {
                if s.epoch == epoch {
                    // La carte son a changé de fréquence en route.
                    s.base = inner.time(&s);
                }
                epoch = s.epoch;
                rate = inner.ring.rate();
                inner.ring.flush();
                lock(&inner.meters).clear();
                mixer = None;
                loud = Loudness::new(rate);
                at = s.base.samples(rate) as f64;
                given = 0;
            }
            let now = inner.time(&s);
            let (a, b) = s.range.unwrap_or((Time::ZERO, s.end));
            let over = if s.speed > 0.0 { now >= b } else { now <= a };
            if over {
                if s.range.is_some() {
                    s.base = if s.speed > 0.0 { a } else { b };
                    s.epoch += 1;
                    continue;
                }
                (s.playing, s.base, s.epoch) = (false, if s.speed > 0.0 { b } else { a }, s.epoch + 1);
                inner.ring.flush();
                drop(s);
                (inner.stopped)();
                continue;
            }
            (s.project.clone(), s.sequence, s.speed, s.volume, s.base)
        };
        let _ = base;
        let ahead = given as f64 - inner.ring.heard();
        if ahead > AHEAD * f64::from(rate) {
            let s = lock(&inner.state);
            let _ = inner.change.wait_timeout(s, Duration::from_millis(8));
            continue;
        }
        // Sans carte son, un calcul en retard ne doit pas s'accumuler : on saute.
        let late = -ahead > f64::from(rate) * 0.5 && !inner.ring.device.load(Ordering::Acquire);
        if late {
            let skip = (-ahead) as u64;
            given += skip;
            at += skip as f64 * speed;
            mixer = None;
        }
        let step = speed.abs();
        let n = ((BLOCK as f64 * step).round() as usize).max(1);
        let from = if speed > 0.0 { at.round() as i64 } else { at.round() as i64 - n as i64 };
        let m = mixer.get_or_insert_with(|| Mixer::new(project.clone(), sequence, rate, from));
        m.set_project(project, sequence);
        m.seek(from);
        let mut raw = vec![0.0; n * 2];
        m.render(&mut raw, &*inner.sounds);
        let levels = m.levels();
        let mut out = if n == BLOCK { raw } else { resize(&raw, BLOCK) };
        if speed < 0.0 {
            let l: Vec<f32> = out.chunks_exact(2).rev().flatten().copied().collect();
            out = l;
        }
        loud.push(&out);
        if volume != 1.0 {
            out.iter_mut().for_each(|v| *v *= volume);
        }
        // Au-dessus de la pleine échelle, la carte son couperait net.
        out.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
        at += n as f64 * speed.signum();
        {
            let mut l = lock(&inner.meters);
            l.push_back((given, Meters { levels, meter: Some(loud.meter()) }));
            while l.len() > 400 {
                l.pop_front();
            }
        }
        // Un saut demandé pendant le calcul : ce bloc est déjà périmé.
        let fresh = lock(&inner.state).epoch == epoch;
        if fresh {
            if inner.ring.device.load(Ordering::Acquire) {
                lock(&inner.ring.queue).extend(out);
            }
            given += BLOCK as u64;
        }
    }
}

/// Change la longueur d'un bloc : moyenne pour accélérer, ligne droite pour ralentir.
fn resize(raw: &[f32], n: usize) -> Vec<f32> {
    let len = raw.len() / 2;
    let k = len as f64 / n as f64;
    let at = |i: usize, ch: usize| raw.get(i.min(len - 1) * 2 + ch).copied().unwrap_or(0.0);
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        for ch in 0..2 {
            let x = i as f64 * k;
            out.push(if k > 1.0 {
                let (a, b) = (x as usize, ((x + k).ceil() as usize).min(len).max(x as usize + 1));
                (a..b).map(|j| at(j, ch)).sum::<f32>() / (b - a) as f32
            } else {
                let f = x.fract() as f32;
                at(x as usize, ch) * (1.0 - f) + at(x as usize + 1, ch) * f
            });
        }
    }
    out
}

/// Sortie de son. Suit le périphérique choisi dans Windows : casque branché, enceinte éteinte…
#[cfg(windows)]
mod output {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    pub fn run(ring: &Arc<Ring>, closing: &AtomicBool) {
        let mut open: Option<(String, cpal::Stream)> = None;
        while !closing.load(Ordering::Acquire) {
            let device = cpal::default_host().default_output_device();
            let name = device.as_ref().and_then(|d| d.name().ok());
            let same = open.as_ref().map(|o| &o.0) == name.as_ref();
            if !same || ring.lost.swap(false, Ordering::AcqRel) {
                open = None;
                ring.device.store(false, Ordering::Release);
                if let (Some(d), Some(n)) = (device, name) {
                    if let Some(s) = start(&d, ring) {
                        ring.flush();
                        ring.device.store(true, Ordering::Release);
                        open = Some((n, s));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(700));
        }
    }

    fn start(device: &cpal::Device, ring: &Arc<Ring>) -> Option<cpal::Stream> {
        let config = device.default_output_config().ok()?;
        let channels = usize::from(config.channels());
        ring.rate.store(config.sample_rate().0.into(), Ordering::Release);
        let (r, lost) = (ring.clone(), ring.clone());
        let failed = move |_| lost.lost.store(true, Ordering::Release);
        let late = |i: &cpal::OutputCallbackInfo| {
            let t = i.timestamp();
            t.playback.duration_since(&t.callback).unwrap_or_default().min(Duration::from_millis(500))
        };
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config.into(),
                move |out: &mut [f32], i: &_| r.take(out, channels, late(i)),
                failed,
                None,
            ),
            cpal::SampleFormat::I16 => {
                let mut b = vec![];
                device.build_output_stream(
                    &config.into(),
                    move |out: &mut [i16], i: &_| {
                        b.resize(out.len(), 0.0);
                        r.take(&mut b, channels, late(i));
                        out.iter_mut().zip(&b).for_each(|(o, v)| *o = (*v * 32767.0) as i16);
                    },
                    failed,
                    None,
                )
            }
            _ => return None,
        }
        .ok()?;
        stream.play().ok()?;
        Some(stream)
    }
}

#[cfg(not(windows))]
mod output {
    use super::*;
    pub fn run(ring: &Arc<Ring>, _: &AtomicBool) {
        ring.lost.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openvids_core::{Clip, Content};

    fn project(secs: i64) -> (Arc<Project>, Id) {
        let mut p = Project::default();
        let id = p.active;
        let c = Clip { id: 900, duration: Time::secs(secs), content: Content::Adjustment, ..Clip::default() };
        Arc::make_mut(&mut p.sequence_mut(id).unwrap().video[0]).put(c);
        (Arc::new(p), id)
    }

    #[test]
    fn the_clock_runs_stops_and_loops() {
        let stops = Arc::new(AtomicU64::new(0));
        let n = stops.clone();
        let p = Player::new(Arc::default(), false, move || {
            n.fetch_add(1, Ordering::AcqRel);
        });
        let (project, id) = project(1);
        p.load(project, id);
        p.play(1.0);
        std::thread::sleep(Duration::from_millis(400));
        let t = p.now().as_secs();
        assert!((0.3..0.6).contains(&t), "{t}");
        p.pause();
        let t = p.now();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!((p.now(), p.playing()), (t, None));
        // Jusqu'au bout : s'arrête sur la fin, et repart du début.
        p.play(2.0);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!((p.now(), p.playing(), stops.load(Ordering::Acquire)), (Time::secs(1), None, 1));
        p.play(1.0);
        std::thread::sleep(Duration::from_millis(100));
        assert!(p.now() < Time::millis(400));
        p.seek(Time::millis(800));
        p.play(-1.0);
        std::thread::sleep(Duration::from_millis(300));
        assert!(p.now() < Time::millis(700) && p.playing() == Some(-1.0));
        p.set_loop(Some((Time::ZERO, Time::millis(200))));
        p.play(1.0);
        std::thread::sleep(Duration::from_millis(700));
        assert!(p.now() <= Time::millis(200) && p.playing().is_some());
    }

    #[test]
    fn resizing_keeps_the_level() {
        let raw = vec![0.5; 2048];
        for n in [100, 512, 1024, 3000] {
            let r = resize(&raw, n);
            assert!(r.len() == n * 2 && r.iter().all(|v| (v - 0.5).abs() < 1e-6));
        }
    }
}
