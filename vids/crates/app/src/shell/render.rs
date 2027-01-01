//! Fil de rendu : seul maître de la carte graphique.
//!
//! Il tourne à part pour que l'affichage ne bloque ni l'interface ni la souris. Les demandes arrivent par un canal et
//! sont fusionnées : dix changements entre deux images ne donnent qu'un dessin, à l'état le plus récent. Pendant la
//! lecture, il se réveille seul à chaque image.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openvids_gpu::{Compositor, GpuError, Screen, Stroke, Tex, View, WindowTarget};

use crate::dto::{Lufs, Tick, Which};
use crate::paint::Painter;
use crate::studio::{Studio, json};

/// Image lue : largeur, hauteur, pixels RGBA.
pub type Frame = (u32, u32, Vec<u8>);

pub enum RenderMsg {
    Redraw,
    /// La fenêtre d'un moniteur, telle qu'on la voit, poignées comprises.
    Snapshot(Which, Sender<Option<Frame>>),
    /// L'image composée seule, réduite à cette largeur.
    Shot(Which, u32, Sender<Option<Frame>>),
    /// Pour le banc : la carte redémarre, là, maintenant.
    #[cfg(feature = "bench")]
    Lose,
    Stop,
}

/// Images dessinées depuis le départ, et si la dernière a tout ce qu'il lui faut : le banc attend ainsi l'image juste.
#[cfg(feature = "bench")]
pub static DRAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "bench")]
pub static COMPLETE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Là où l'image arrive : une vraie fenêtre, ou rien, pour le banc.
pub enum Surface {
    Window(Screen),
    #[cfg_attr(not(feature = "bench"), allow(dead_code))]
    Nowhere,
}

/// Les poignées natives ne sont pas `Send` par construction. Sous Windows ce sont des entiers ; la fenêtre vit plus
/// longtemps que le fil.
struct SendTargets([WindowTarget; 2]);
// SAFETY: voir ci-dessus ; les poignées ne servent qu'à créer les surfaces, une fois.
unsafe impl Send for SendTargets {}

pub struct RenderThread {
    pub tx: Sender<RenderMsg>,
    handle: Option<JoinHandle<()>>,
}

/// L'image ne peut plus s'afficher, et pourquoi ; ou plus rien à signaler.
pub type Failed = Arc<dyn Fn(Option<String>) + Send + Sync>;

/// Pourquoi le dessin s'arrête.
enum End {
    Stopped,
    Lost,
}

impl RenderThread {
    /// # Safety
    /// Les fenêtres doivent rester en vie plus longtemps que ce fil (arrêté par `stop`).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub unsafe fn spawn(targets: [WindowTarget; 2], studio: Arc<Studio>, failed: Failed) -> RenderThread {
        let targets = SendTargets(targets);
        RenderThread::start(studio, failed, move || {
            let targets = &targets;
            let SendTargets([a, b]) = *targets;
            // SAFETY: garanti par l'appelant.
            unsafe {
                let (gpu, first) = Compositor::for_window(a, (1, 1))?;
                let second = gpu.screen(b, (1, 1))?;
                Ok((gpu, [Surface::Window(first), Surface::Window(second)]))
            }
        })
    }

    #[cfg_attr(not(feature = "bench"), allow(dead_code))]
    pub fn headless(studio: Arc<Studio>, failed: Failed) -> RenderThread {
        RenderThread::start(studio, failed, || Ok((Compositor::headless()?, [Surface::Nowhere, Surface::Nowhere])))
    }

    fn start(
        studio: Arc<Studio>,
        failed: Failed,
        open: impl Fn() -> Result<(Compositor, [Surface; 2]), GpuError> + Send + 'static,
    ) -> RenderThread {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("openvids-image".into())
            .spawn(move || keep(&studio, &failed, &rx, open))
            .ok();
        RenderThread { tx, handle }
    }

    pub fn stop(mut self) {
        let _ = self.tx.send(RenderMsg::Stop);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Dessine jusqu'à l'arrêt. Une carte qui redémarre (veille, pilote mis à jour, blocage) est rouverte, sans que
/// personne n'ait à relancer l'application.
fn keep(
    studio: &Arc<Studio>,
    failed: &Failed,
    rx: &Receiver<RenderMsg>,
    open: impl Fn() -> Result<(Compositor, [Surface; 2]), GpuError>,
) {
    let (mut again, mut tries) = (false, 0u32);
    loop {
        match open() {
            Ok((gpu, surfaces)) => {
                if again {
                    failed(None);
                }
                let since = Instant::now();
                let run = std::panic::AssertUnwindSafe(|| run(gpu, surfaces, rx, studio, failed, again));
                match std::panic::catch_unwind(run) {
                    Ok(End::Stopped) => return,
                    Ok(End::Lost) => {}
                    // Un pilote perdu peut aussi finir en panique : on rouvre, mais on n'insiste pas.
                    Err(_) if tries < 3 => {}
                    Err(_) => {
                        return failed(Some(
                            "Le moteur d'image s'est arrêté. Enregistrez votre projet, puis relancez Vids.".into(),
                        ));
                    }
                }
                if since.elapsed() > Duration::from_secs(30) {
                    tries = 0;
                }
            }
            // Au départ, pas de carte : le dire. Ensuite, elle finira par revenir.
            Err(e) if !again => return failed(Some(e.to_string())),
            Err(e) => failed(Some(e.to_string())),
        }
        (again, tries) = (true, tries + 1);
        let until = Instant::now() + Duration::from_millis(200 * u64::from(tries.min(10)));
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(RenderMsg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

/// Ce qui est à l'écran : inutile de le redessiner s'il n'a pas changé.
#[derive(Default)]
struct Last {
    tex: Option<Arc<Tex>>,
    view: Option<View>,
    strokes: Vec<Stroke>,
    size: (u32, u32),
}

fn run(
    gpu: Compositor,
    mut surfaces: [Surface; 2],
    rx: &Receiver<RenderMsg>,
    studio: &Arc<Studio>,
    failed: &Failed,
    mut at_once: bool,
) -> End {
    let mut painter = Painter::new(gpu);
    let mut last: [Last; 2] = Default::default();
    let mut last_error: Option<String> = None;
    let mut told: Option<(Which, openvids_core::Time, Option<f64>)> = None;
    let mut told_at = Instant::now();
    loop {
        let playing = studio.player.playing().is_some();
        let first = if std::mem::take(&mut at_once) {
            None
        } else if playing {
            match rx.recv_timeout(until_next_frame(studio)) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return End::Stopped,
            }
        } else {
            // Rien à dessiner : un coup d'œil à la carte de temps en temps, elle peut redémarrer sans prévenir.
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) if painter.gpu.lost() => return End::Lost,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return End::Stopped,
            }
        };
        let mut forced = false;
        let (mut snapshots, mut shots) = (vec![], vec![]);
        for msg in first.into_iter().chain(rx.try_iter()) {
            match msg {
                RenderMsg::Redraw => forced = true,
                RenderMsg::Snapshot(w, r) => snapshots.push((w, r)),
                RenderMsg::Shot(w, k, r) => shots.push((w, k, r)),
                #[cfg(feature = "bench")]
                RenderMsg::Lose => painter.gpu.lose(),
                RenderMsg::Stop => return End::Stopped,
            }
        }
        if painter.gpu.lost() {
            return End::Lost;
        }
        let screens = studio.screens();
        let visible: Vec<Which> =
            Which::ALL.into_iter().filter(|w| screens.visible.get(w.index()) == Some(&true)).collect();
        Painter::prepare(studio, &visible);
        #[cfg(feature = "bench")]
        let mut all_complete = true;
        for w in Which::ALL {
            let i = w.index();
            let asked = snapshots.iter().any(|s| s.0 == w) || shots.iter().any(|s| s.0 == w);
            if !visible.contains(&w) && !asked {
                continue;
            }
            let (Some(last), Some(surface)) = (last.get_mut(i), surfaces.get_mut(i)) else { continue };
            let size = screens.size.get(i).copied().unwrap_or((1, 1));
            let result = painter.paint(studio, w).and_then(|p| {
                let same_tex = match (&p.tex, &last.tex) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
                let same = same_tex && last.view == Some(p.view) && last.strokes == p.strokes && last.size == size;
                #[cfg(feature = "bench")]
                {
                    use std::sync::atomic::Ordering::Relaxed;
                    all_complete &= p.complete;
                    if !same {
                        DRAWN.fetch_add(1, Relaxed);
                    }
                }
                if let Surface::Window(s) = surface {
                    if !same || (forced && !playing) {
                        painter.gpu.resize(s, size.0, size.1);
                        painter.gpu.show(s, p.tex.as_deref(), &p.view, &p.strokes)?;
                    }
                }
                for (_, reply) in snapshots.iter().filter(|s| s.0 == w) {
                    let px = painter.gpu.show_offscreen(size, p.tex.as_deref(), &p.view, &p.strokes)?;
                    let _ = reply.send(Some((size.0, size.1, px)));
                }
                *last = Last { tex: p.tex, view: Some(p.view), strokes: p.strokes, size };
                Ok(())
            });
            // Une même erreur à chaque image ne doit pas inonder l'interface.
            match result {
                Ok(()) => last_error = None,
                Err(GpuError::Lost) => return End::Lost,
                Err(e) => {
                    let text = e.to_string();
                    if last_error.as_deref() != Some(text.as_str()) {
                        failed(Some(text.clone()));
                        last_error = Some(text);
                    }
                }
            }
        }
        #[cfg(feature = "bench")]
        COMPLETE.store(all_complete, std::sync::atomic::Ordering::Relaxed);
        for (w, k, reply) in shots {
            let _ = reply.send(painter.shot(w, k));
        }
        // Où on en est, trente fois par seconde au plus.
        let (which, t) = {
            let m = studio.monitors();
            (m.active, studio.time_in(&m, m.active))
        };
        let speed = studio.player.playing();
        let now = (which, t, speed);
        let hurry = told.is_none_or(|x| x.2 != speed || x.0 != which) || speed.is_none();
        if told != Some(now) && (hurry || told_at.elapsed() >= Duration::from_millis(30)) {
            let meters = studio.player.meters();
            let tick = Tick {
                monitor: which,
                t,
                speed,
                levels: meters.levels.tracks.iter().map(|(id, l)| (*id, l.0, l.1)).collect(),
                master: (meters.levels.master.0, meters.levels.master.1),
                lufs: meters.meter.map(|m| Lufs {
                    momentary: m.momentary,
                    short: m.short,
                    integrated: m.integrated,
                    peak: m.peak,
                }),
            };
            studio.emit("play:tick", json(&tick));
            told = Some(now);
            told_at = Instant::now();
        }
    }
}

/// Temps avant l'image suivante du montage.
fn until_next_frame(studio: &Studio) -> Duration {
    let m = studio.monitors();
    let t = studio.time_in(&m, m.active);
    let rate = m.list.get(m.active.index()).and_then(|x| x.sequence().map(|s| s.rate));
    let speed = studio.player.playing().unwrap_or(1.0).abs().max(0.1);
    let left = rate.map_or(0.02, |r| (r.time_of(r.frame_at(t) + 1) - t).as_secs() / speed);
    Duration::from_secs_f64(left.clamp(0.002, 0.03))
}
