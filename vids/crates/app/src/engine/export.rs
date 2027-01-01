//! L'export : la même image et le même son que l'aperçu, écrits dans un fichier.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use openvids_core::plan::{Item, Layer, Picture, What, needs, picture};
use openvids_core::{Caption, Clip, Fit, FrameRate, Id, Project, Time, subtitles};
use openvids_gpu::{Compositor, GpuError, Images, PlanesData, Reading, Source, Tex};
use openvids_media::{
    AudioCodec, AudioSettings, Container, Encoder, Gif, MediaError, Planes, Settings, Stills, VideoCodec,
    VideoSettings, hardware_encoders,
};
use openvids_sound::Mixer;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

use super::Files;
use super::bank::{Bank, source};
use super::sounds::SoundBank;
use super::steady::Steady;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum ExportError {
    #[error("Il n'y a rien à exporter : la séquence est vide.")]
    Empty,
    #[error("Export annulé.")]
    Cancelled,
    #[error("Ce fichier sert dans le montage : choisissez un autre nom.")]
    Busy,
    #[error("Un fichier du montage est introuvable ou illisible : {0}")]
    Unreadable(String),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error("L'export s'est arrêté de façon inattendue.")]
    Crash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Format {
    #[default]
    H264,
    H265,
    Av1,
    Webm,
    Prores,
    Dnxhr,
    M4a,
    Mp3,
    Wav,
    Flac,
    Gif,
    /// Un dossier d'images PNG.
    Png,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::H264 | Format::H265 | Format::Av1 => "mp4",
            Format::Webm => "webm",
            Format::Prores | Format::Dnxhr => "mov",
            Format::M4a => "m4a",
            Format::Mp3 => "mp3",
            Format::Wav => "wav",
            Format::Flac => "flac",
            Format::Gif => "gif",
            Format::Png => "png",
        }
    }

    /// Écrit image par image, sans son ni encodeur vidéo.
    fn stills(self) -> bool {
        matches!(self, Format::Gif | Format::Png)
    }

    fn parts(self) -> (Container, Option<VideoCodec>, AudioCodec) {
        match self {
            Format::H264 => (Container::Mp4, Some(VideoCodec::H264), AudioCodec::Aac),
            Format::H265 => (Container::Mp4, Some(VideoCodec::H265), AudioCodec::Aac),
            Format::Av1 => (Container::Mp4, Some(VideoCodec::Av1), AudioCodec::Aac),
            Format::Webm => (Container::Webm, Some(VideoCodec::Vp9), AudioCodec::Opus),
            Format::Prores => (Container::Mov, Some(VideoCodec::ProRes), AudioCodec::Pcm24),
            Format::Dnxhr => (Container::Mov, Some(VideoCodec::DnxHr), AudioCodec::Pcm24),
            Format::M4a => (Container::M4a, None, AudioCodec::Aac),
            Format::Mp3 => (Container::Mp3, None, AudioCodec::Mp3),
            Format::Wav => (Container::Wav, None, AudioCodec::Pcm24),
            Format::Flac => (Container::Flac, None, AudioCodec::Flac),
            Format::Gif | Format::Png => (Container::Mkv, None, AudioCodec::Pcm16),
        }
    }
}

/// Où vont les sous-titres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Captioning {
    #[default]
    Image,
    /// Un fichier SRT à côté de la vidéo.
    File,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ExportSettings {
    pub path: String,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    /// Partie à exporter ; rien : tout.
    pub range: Option<(Time, Time)>,
    /// Comment remplir un cadre d'une autre forme.
    pub reframe: Fit,
    /// Essayer l'encodeur de la carte graphique.
    pub hardware: bool,
    pub captions: Captioning,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            path: String::new(),
            format: Format::H264,
            width: 1920,
            height: 1080,
            rate: FrameRate::new(30, 1),
            video_kbps: 12_000,
            audio_kbps: 256,
            range: None,
            reframe: Fit::Blur,
            hardware: true,
            captions: Captioning::Image,
        }
    }
}

impl ExportSettings {
    /// Poids attendu du fichier, en octets.
    pub fn estimate(&self, length: Time) -> u64 {
        let secs = length.as_secs().max(0.0);
        let pixels = f64::from(self.width) * f64::from(self.height) * self.rate.as_f64();
        let video = match self.format {
            Format::H264 | Format::H265 | Format::Av1 | Format::Webm => f64::from(self.video_kbps) * 1000.0,
            // Débits fixés par la norme, rapportés au nombre de pixels.
            Format::Prores => pixels * 3.54,
            Format::Dnxhr => pixels * 3.5,
            // Très variable d'un film à l'autre : un ordre de grandeur.
            Format::Gif => pixels * 2.6,
            Format::Png => pixels * 9.0,
            _ => 0.0,
        };
        let audio = match self.format {
            Format::Prores | Format::Dnxhr | Format::Wav => 48000.0 * 48.0,
            Format::Flac => 48000.0 * 28.0,
            Format::Gif | Format::Png => 0.0,
            _ => f64::from(self.audio_kbps) * 1000.0,
        };
        ((video + audio) * secs / 8.0 * 1.005) as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Progress {
    /// De 0 à 1.
    pub done: f64,
    /// Secondes restantes, quand on peut le dire.
    pub left: Option<f64>,
    /// Images par seconde.
    pub speed: f64,
}

/// Images exactes : l'export attend, il ne montre jamais une voisine.
struct Exact<'a> {
    bank: &'a Bank,
    project: &'a Project,
    steady: &'a Steady,
}

impl Images for Exact<'_> {
    fn image(&self, media: Id, t: Time) -> Option<Source> {
        source(self.project, media, self.bank.wait(media, t, Duration::from_secs(60))?)
    }
    fn motion(&self, media: Id, e: &openvids_core::Effect, t: Time, u: Time) -> Option<openvids_gpu::Motion> {
        self.steady.motion(self.project, media, e, t, u)
    }
}

/// Image d'une séquence dans un cadre d'une autre forme.
pub fn reframe(p: Picture, width: u32, height: u32, fit: Fit) -> Picture {
    let same = u64::from(p.width) * u64::from(height);
    let other = u64::from(p.height) * u64::from(width);
    // À un millième près, c'est la même forme : 1920 × 1080 et 854 × 480.
    if same.abs_diff(other) * 500 <= same.max(other) {
        return p;
    }
    let mut clip = Clip::default();
    clip.look.fit = fit;
    let (background, w, h) = (p.background.clone(), width, height);
    let layer = Layer { clip: Arc::new(clip), u: Time::ZERO, since: Time::ZERO, what: What::Nested(Box::new(p)) };
    Picture { width: w, height: h, background, items: vec![Item::Layer(layer)], caption: None }
}

enum Piece {
    Video(PlanesData),
    Audio(Vec<f32>),
}

const RATE: u32 = 48000;

/// Exporte, et rend le chemin du fichier. `go` reçoit l'avancement et répond faux pour annuler.
pub fn run(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    steady: &Steady,
    set: &ExportSettings,
    go: &mut dyn FnMut(Progress) -> bool,
) -> Result<PathBuf, ExportError> {
    let path = PathBuf::from(&set.path);
    // Écrire par-dessus une vidéo du montage la détruirait.
    let same = |f: &Path| f == path || matches!((f.canonicalize(), path.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if project.media.iter().any(|m| same(Path::new(&m.path))) {
        return Err(ExportError::Busy);
    }
    let hardware =
        if set.hardware { set.format.parts().1.and_then(|c| hardware_encoders(c).first().copied()) } else { None };
    let mut dressed = Project::clone(project);
    if let Some(s) = dressed.sequence_mut(sequence) {
        s.captions.hidden = set.captions != Captioning::Image;
    }
    let project = &Arc::new(dressed);
    let gpu = &mut None;
    let done = match insist(project, sequence, files, steady, set, hardware, gpu, go) {
        // L'encodeur de la carte a lâché en route : on recommence en logiciel plutôt que d'échouer.
        Err(ExportError::Media(e)) if hardware.is_some() && !matches!(e, MediaError::DiskFull) => {
            insist(project, sequence, files, steady, set, None, gpu, go)
        }
        other => other,
    }?;
    if set.captions == Captioning::File {
        beside(project, sequence, set, &done).map_err(|e| match e.kind() {
            std::io::ErrorKind::StorageFull => MediaError::DiskFull,
            std::io::ErrorKind::PermissionDenied => MediaError::Denied,
            _ => MediaError::Write,
        })?;
    }
    Ok(done)
}

/// Les sous-titres de la partie exportée, à côté de la vidéo et sous le même nom.
fn beside(project: &Project, sequence: Id, set: &ExportSettings, video: &Path) -> std::io::Result<()> {
    let Some(s) = project.sequence(sequence) else { return Ok(()) };
    let (a, b) = set.range.unwrap_or((Time::ZERO, s.duration()));
    let kept = s.captions.items.iter().filter(|c| c.start < b && c.end > a);
    let items: Vec<_> =
        kept.map(|c| Caption { start: c.start.max(a) - a, end: c.end.min(b) - a, ..c.clone() }).collect();
    if items.is_empty() {
        return Ok(());
    }
    let text = subtitles::srt(&items);
    let mut path = video.with_extension("srt");
    // Un autre fichier porte déjà ce nom : peut-être celui qu'on a importé. On n'y touche pas.
    if path.exists() && std::fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
        let stem = video.file_stem().unwrap_or_default().to_string_lossy();
        path = (2..1000)
            .map(|n| video.with_file_name(format!("{stem} {n}.srt")))
            .find(|p| !p.exists())
            .ok_or(std::io::ErrorKind::AlreadyExists)?;
    }
    std::fs::write(path, text)
}

/// Compose un morceau pour le cache de rendu. `gpu` sert d'un morceau à l'autre.
pub fn piece(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    steady: &Steady,
    path: &Path,
    (a, b): (Time, Time),
    gpu: &mut Option<Compositor>,
    go: &mut dyn FnMut(Progress) -> bool,
) -> Result<(), ExportError> {
    let s = project.sequence(sequence).ok_or(ExportError::Empty)?;
    let set = ExportSettings {
        path: path.display().to_string(),
        format: Format::Dnxhr,
        width: s.width,
        height: s.height,
        rate: s.rate,
        range: Some((a, b)),
        ..ExportSettings::default()
    };
    insist(project, sequence, files, steady, &set, None, gpu, go).map(|_| ())
}

/// Une carte qui redémarre en plein export ne le fait pas échouer : il repart sur une carte neuve.
fn insist(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    steady: &Steady,
    set: &ExportSettings,
    hardware: Option<&'static str>,
    gpu: &mut Option<Compositor>,
    go: &mut dyn FnMut(Progress) -> bool,
) -> Result<PathBuf, ExportError> {
    let mut tries = 0;
    loop {
        let r = attempt(project, sequence, files, steady, set, hardware, gpu, go);
        if !matches!(r, Err(ExportError::Gpu(GpuError::Lost))) || tries == 3 {
            return r;
        }
        tries += 1;
        *gpu = None;
        std::thread::sleep(Duration::from_millis(500 * tries));
    }
}

fn attempt(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    steady: &Steady,
    set: &ExportSettings,
    hardware: Option<&'static str>,
    gpu: &mut Option<Compositor>,
    go: &mut dyn FnMut(Progress) -> bool,
) -> Result<PathBuf, ExportError> {
    let s = project.sequence(sequence).ok_or(ExportError::Empty)?;
    let whole = (Time::ZERO, s.duration());
    let (a, b) = set.range.map_or(whole, |(a, b)| (a.max(whole.0), b.min(whole.1)));
    if b <= a {
        return Err(ExportError::Empty);
    }
    let (container, codec, sound) = set.format.parts();
    if codec.is_some() || set.format.stills() {
        // L'aperçu n'a peut-être pas fini d'analyser le mouvement : le film, lui, ne part pas sans.
        for w in steady.missing(project) {
            match steady.learn(&w, set.hardware, &mut |_| go(Progress { done: 0.0, left: None, speed: 0.0 })) {
                Ok(true) => {}
                Ok(false) => return Err(ExportError::Cancelled),
                Err(_) => steady.give_up(&w),
            }
        }
    }
    // Les encodeurs veulent des côtés pairs.
    let (width, height) = ((set.width.clamp(16, 8192)) & !1, (set.height.clamp(16, 8192)) & !1);
    let rate = set.rate.sane();
    if set.format.stills() {
        let shape = Shape { project, sequence, files, steady, set, size: (width, height), rate, from: a };
        return pictures(&shape, b, gpu, go);
    }
    let video = codec.map(|codec| VideoSettings {
        codec,
        width,
        height,
        rate,
        kbps: set.video_kbps.max(50),
        hardware,
        fast: false,
    });
    let audio = Some(AudioSettings { codec: sound, rate: RATE, kbps: set.audio_kbps.clamp(32, 512) });
    let mut encoder = Encoder::open(Path::new(&set.path), &Settings { container, video, audio })?;

    let sounds = SoundBank::default();
    sounds.set_files(files);
    let start = a.samples(RATE);
    let mut mixer = Mixer::new(project.clone(), sequence, RATE, start);
    let mut clock = Pace::new();

    let Some(codec) = codec else {
        // Son seul.
        let total = b.samples(RATE) - start;
        let mut done = 0;
        while done < total {
            let n = (total - done).min(RATE as i64 / 2);
            let mut block = vec![0.0; n as usize * 2];
            mixer.render(&mut block, &sounds);
            encoder.audio(&block)?;
            done += n;
            if !go(clock.at(done as f64 / total as f64, 0)) {
                return Err(ExportError::Cancelled);
            }
        }
        return Ok(encoder.finish()?);
    };

    // La dernière image couvre la fin : jamais une image noire en trop, jamais une image en moins.
    let frames = rate.frames_in(b - a).max(1);
    let (half, deep) = codec.layout();
    if gpu.is_none() {
        *gpu = Some(Compositor::headless()?);
    }
    let gpu = gpu.as_mut().ok_or(ExportError::Empty)?;
    let mut film = Film::new(Shape { project, sequence, files, steady, set, size: (width, height), rate, from: a });

    // L'encodeur tourne à part : la carte graphique n'attend pas le processeur.
    let (send, receive): (SyncSender<Piece>, Receiver<Piece>) = sync_channel(6);
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || -> Result<Encoder, MediaError> {
            for piece in receive {
                match piece {
                    Piece::Video(d) => {
                        encoder.video(Planes { y: &d.y, y_stride: d.y_stride, uv: &d.uv, uv_stride: d.uv_stride })?
                    }
                    Piece::Audio(s) => encoder.audio(&s)?,
                }
            }
            Ok(encoder)
        });
        let mut waiting: VecDeque<Reading> = VecDeque::new();
        let mut compose = || -> Result<(), ExportError> {
            for n in 0..frames {
                let tex = film.frame(gpu, n, frames)?;
                waiting.push_back(gpu.read_planes(&tex, half, deep));
                drop(tex);
                if waiting.len() > 2 {
                    if let Some(r) = waiting.pop_front() {
                        let d = gpu.finish_planes(r)?;
                        if send.send(Piece::Video(d)).is_err() {
                            return Ok(());
                        }
                    }
                }
                // Le son qui va avec cette image.
                let to = if n + 1 == frames { b } else { a + rate.time_of(n + 1) }.samples(RATE);
                let len = (to - mixer.position()).max(0) as usize;
                let mut block = vec![0.0; len * 2];
                mixer.render(&mut block, &sounds);
                if send.send(Piece::Audio(block)).is_err() {
                    return Ok(());
                }
                if !go(clock.at((n + 1) as f64 / frames as f64, n + 1)) {
                    return Err(ExportError::Cancelled);
                }
            }
            for r in waiting.drain(..) {
                let d = gpu.finish_planes(r)?;
                if send.send(Piece::Video(d)).is_err() {
                    return Ok(());
                }
            }
            Ok(())
        };
        let composed = compose();
        drop(send);
        let written = writer.join().map_err(|_| ExportError::Crash)?;
        // Une erreur d'écriture explique tout le reste : elle passe en premier.
        let encoder = written?;
        composed?;
        Ok(encoder.finish()?)
    })
}

/// De quoi composer les images d'un film, l'une après l'autre.
#[derive(Clone, Copy)]
struct Shape<'a> {
    project: &'a Arc<Project>,
    sequence: Id,
    files: &'a Files,
    steady: &'a Steady,
    set: &'a ExportSettings,
    size: (u32, u32),
    rate: FrameRate,
    from: Time,
}

struct Film<'a> {
    shape: Shape<'a>,
    bank: Bank,
    /// Images annoncées d'avance au décodage.
    ahead: VecDeque<Vec<(Id, Time)>>,
    planned: i64,
}

impl<'a> Film<'a> {
    fn new(shape: Shape<'a>) -> Film<'a> {
        let bank = Bank::new(super::bank::default_budget() / 2, shape.set.hardware, || {});
        bank.set_files(shape.files);
        Film { shape, bank, ahead: VecDeque::new(), planned: 0 }
    }

    fn plan(&self, n: i64) -> Option<Picture> {
        let s = &self.shape;
        let p = picture(s.project, s.sequence, s.from + s.rate.time_of(n))?;
        Some(reframe(p, s.size.0, s.size.1, s.set.reframe))
    }

    /// L'image `n`, demandées dans l'ordre. `end` : combien il y en aura.
    fn frame(&mut self, gpu: &mut Compositor, n: i64, end: i64) -> Result<Arc<Tex>, ExportError> {
        while self.planned < end && self.planned < n + 8 {
            let mut list = vec![];
            if let Some(p) = self.plan(self.planned) {
                needs(&p, &mut list);
            }
            self.ahead.push_back(list);
            self.planned += 1;
        }
        let want: Vec<(Id, Time)> = self.ahead.iter().flatten().copied().collect();
        self.bank.want(&want);
        let Shape { project, steady, size, .. } = self.shape;
        let pic = self.plan(n).ok_or(ExportError::Empty)?;
        let tex = gpu.picture(&pic, size.0, size.1, &Exact { bank: &self.bank, project, steady })?;
        for (id, _) in self.ahead.pop_front().unwrap_or_default() {
            if self.bank.failed(id).is_some() {
                return Err(ExportError::Unreadable(project.media(id).map(|m| m.name.clone()).unwrap_or_default()));
            }
        }
        Ok(tex)
    }

    /// Une image prise au hasard du film, sans rien annoncer.
    fn alone(&self, gpu: &mut Compositor, n: i64) -> Result<Vec<u8>, ExportError> {
        let mut list = vec![];
        let pic = self.plan(n).ok_or(ExportError::Empty)?;
        needs(&pic, &mut list);
        self.bank.want(&list);
        let Shape { project, steady, size, .. } = self.shape;
        let tex = gpu.picture(&pic, size.0, size.1, &Exact { bank: &self.bank, project, steady })?;
        Ok(gpu.rgba(&tex)?)
    }
}

/// Une image du montage à la taille de la séquence, en RVBA.
pub fn single(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    steady: &Steady,
    t: Time,
) -> Result<(u32, u32, Vec<u8>), ExportError> {
    let s = project.sequence(sequence).ok_or(ExportError::Empty)?;
    let size = (s.width, s.height);
    let set = ExportSettings { hardware: false, ..ExportSettings::default() };
    let film =
        Film::new(Shape { project, sequence, files, steady, set: &set, size, rate: s.rate, from: s.rate.snap(t) });
    let rgba = film.alone(&mut Compositor::headless()?, 0)?;
    Ok((size.0, size.1, rgba))
}

enum Album {
    Gif(Box<Gif>),
    Stills(Stills),
}

/// GIF ou suite d'images.
fn pictures(
    shape: &Shape<'_>,
    end: Time,
    gpu: &mut Option<Compositor>,
    go: &mut dyn FnMut(Progress) -> bool,
) -> Result<PathBuf, ExportError> {
    if gpu.is_none() {
        *gpu = Some(Compositor::headless()?);
    }
    let gpu = gpu.as_mut().ok_or(ExportError::Empty)?;
    let Shape { set, size, rate, .. } = *shape;
    let frames = rate.frames_in(end - shape.from).max(1);
    let path = Path::new(&set.path);
    let mut out = if set.format == Format::Gif {
        // Les couleurs se choisissent sur tout le film, sinon elles sautent d'une image à l'autre.
        let look = Film::new(*shape);
        let n = frames.min(16);
        let samples = (0..n)
            .map(|i| {
                if !go(Progress { done: 0.0, left: None, speed: 0.0 }) {
                    return Err(ExportError::Cancelled);
                }
                look.alone(gpu, (2 * i + 1) * frames / (2 * n))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Album::Gif(Box::new(Gif::open(path, size, rate, &samples)?))
    } else {
        Album::Stills(Stills::open(path, size)?)
    };
    let mut film = Film::new(*shape);
    let mut clock = Pace::new();
    let mut batch = vec![];
    for n in 0..frames {
        let tex = film.frame(gpu, n, frames)?;
        let rgba = gpu.rgba(&tex)?;
        match &mut out {
            Album::Gif(gif) => gif.frame(&rgba)?,
            Album::Stills(stills) => {
                batch.push(rgba);
                if batch.len() == 8 || n + 1 == frames {
                    stills.frames(&batch)?;
                    batch.clear();
                }
            }
        }
        if !go(clock.at((n + 1) as f64 / frames as f64, n + 1)) {
            return Err(ExportError::Cancelled);
        }
    }
    Ok(match out {
        Album::Gif(gif) => gif.finish()?,
        Album::Stills(stills) => stills.finish(),
    })
}

/// Vitesse et temps restant, lissés.
struct Pace {
    start: Instant,
}

impl Pace {
    fn new() -> Pace {
        Pace { start: Instant::now() }
    }
    fn at(&mut self, done: f64, frames: i64) -> Progress {
        let secs = self.start.elapsed().as_secs_f64();
        let left = (secs > 1.0 && done > 0.01).then_some(secs / done * (1.0 - done));
        Progress { done: done.clamp(0.0, 1.0), left, speed: frames as f64 / secs.max(0.001) }
    }
}
