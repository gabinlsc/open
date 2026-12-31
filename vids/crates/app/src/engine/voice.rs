//! La voix off : enregistre le micro dans un fichier WAV pendant que le montage défile.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use ts_rs::TS;

use crate::error::ApiError;

/// Où en est l'enregistrement.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VoiceState {
    pub on: bool,
    pub seconds: f64,
    /// Crête depuis la dernière question, de 0 à 1.
    pub level: f32,
    pub error: Option<String>,
}

/// Ce que le micro remplit.
#[derive(Default)]
struct Reel {
    samples: Vec<f32>,
    channels: u16,
    rate: u32,
    /// Instant du tout premier échantillon.
    first: Option<Instant>,
    frames: u64,
    peak: f32,
    error: Option<String>,
    /// L'enregistrement est écrit et fermé.
    closed: bool,
}

#[derive(Default)]
pub struct Tape {
    reel: Mutex<Reel>,
    change: Condvar,
    stop: AtomicBool,
}

impl Tape {
    fn lock(&self) -> MutexGuard<'_, Reel> {
        self.reel.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Un bloc arrive ; son premier échantillon a été capté il y a `ago`.
    fn push(&self, block: impl Iterator<Item = f32>, ago: Duration) {
        let mut r = self.lock();
        let before = r.samples.len();
        r.samples.extend(block);
        let n = r.samples.len() - before;
        r.first.get_or_insert_with(|| Instant::now().checked_sub(ago).unwrap_or_else(Instant::now));
        r.peak = r.samples.get(before..).unwrap_or(&[]).iter().fold(r.peak, |m, v| m.max(v.abs()));
        r.frames += n as u64 / u64::from(r.channels.max(1));
        self.change.notify_all();
    }

    fn fail(&self, message: impl ToString) {
        let mut r = self.lock();
        r.error.get_or_insert(message.to_string());
        self.stop.store(true, Ordering::Release);
        self.change.notify_all();
    }
}

/// Un enregistrement en cours. Le lâcher l'arrête.
pub struct Voice {
    tape: Arc<Tape>,
    pub path: PathBuf,
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.tape.stop.store(true, Ordering::Release);
        self.tape.change.notify_all();
    }
}

impl Voice {
    /// Ouvre le micro (celui de Windows si `mic` est absent) et attend qu'il donne vraiment du son.
    pub fn start(mic: Option<String>, path: PathBuf) -> Result<Voice, ApiError> {
        let no = |m: &str| ApiError::new("mic", m);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = File::create(&path)?;
        let tape = Arc::new(Tape::default());
        let voice = Voice { tape: tape.clone(), path };
        let t = tape.clone();
        std::thread::Builder::new().name("openvids-micro".into()).spawn(move || input::run(mic, &t))?;
        let r = tape.lock();
        let (r, _) = tape
            .change
            .wait_timeout_while(r, Duration::from_secs(4), |r| r.first.is_none() && r.error.is_none())
            .unwrap_or_else(|e| e.into_inner());
        if let Some(e) = &r.error {
            let e = e.clone();
            drop(r);
            let _ = std::fs::remove_file(&voice.path);
            return Err(no(&e));
        }
        if r.first.is_none() {
            drop(r);
            let _ = std::fs::remove_file(&voice.path);
            return Err(no(SILENT));
        }
        drop(r);
        std::thread::Builder::new().name("openvids-voix".into()).spawn(move || {
            let done = write(&tape, file);
            let mut r = tape.lock();
            if let Err(e) = done {
                r.error.get_or_insert(ApiError::from(e).message);
            }
            r.closed = true;
            tape.stop.store(true, Ordering::Release);
            tape.change.notify_all();
        })?;
        Ok(voice)
    }

    pub fn state(&self) -> VoiceState {
        let mut r = self.tape.lock();
        VoiceState {
            on: !self.tape.stop.load(Ordering::Acquire),
            seconds: r.frames as f64 / f64::from(r.rate.max(1)),
            level: std::mem::take(&mut r.peak),
            error: r.error.clone(),
        }
    }

    /// Temps écoulé depuis le premier échantillon.
    pub fn since(&self) -> Duration {
        self.tape.lock().first.map(|f| f.elapsed()).unwrap_or_default()
    }

    /// Arrête et attend que le fichier soit fermé.
    pub fn finish(&self) {
        self.tape.stop.store(true, Ordering::Release);
        self.tape.change.notify_all();
        let r = self.tape.lock();
        let _ = self.tape.change.wait_timeout_while(r, Duration::from_secs(10), |r| !r.closed);
    }
}

const SILENT: &str = "Le micro ne donne aucun son. Vérifiez qu'il est branché et que Windows autorise les applications à s'en servir (Paramètres, Confidentialité, Microphone).";
#[cfg_attr(not(windows), allow(dead_code))]
const ABSENT: &str = "Aucun micro trouvé. Branchez-en un, puis réessayez.";

/// Écrit au fil de l'eau : une heure de voix ne remplit pas la mémoire, et une panne de courant laisse un fichier lisible.
fn write(tape: &Tape, file: File) -> std::io::Result<()> {
    let mut out = BufWriter::new(file);
    let (channels, rate) = {
        let r = tape.lock();
        (r.channels, r.rate)
    };
    let header = |bytes: u32| {
        let frame = u32::from(channels) * 4;
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + bytes).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(3u16.to_le_bytes());
        h.extend(channels.to_le_bytes());
        h.extend(rate.to_le_bytes());
        h.extend((rate * frame).to_le_bytes());
        h.extend((frame as u16).to_le_bytes());
        h.extend(32u16.to_le_bytes());
        h.extend(b"data");
        h.extend(bytes.to_le_bytes());
        h
    };
    out.write_all(&header(0))?;
    let mut bytes = 0u32;
    let mut told = Instant::now();
    loop {
        let (block, last) = {
            let r = tape.lock();
            let wait = |r: &mut Reel| r.samples.is_empty() && !tape.stop.load(Ordering::Acquire);
            let (mut r, _) =
                tape.change.wait_timeout_while(r, Duration::from_millis(500), wait).unwrap_or_else(|e| e.into_inner());
            (std::mem::take(&mut r.samples), tape.stop.load(Ordering::Acquire))
        };
        let raw: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        // Un fichier WAV s'arrête à 4 Go : trois heures en stéréo.
        let Some(sum) = bytes.checked_add(raw.len() as u32).filter(|b| *b < u32::MAX - 64) else {
            tape.stop.store(true, Ordering::Release);
            out.seek(SeekFrom::Start(0))?;
            out.write_all(&header(bytes))?;
            return out.flush();
        };
        out.write_all(&raw)?;
        bytes = sum;
        if last || told.elapsed() > Duration::from_secs(1) {
            told = Instant::now();
            out.seek(SeekFrom::Start(0))?;
            out.write_all(&header(bytes))?;
            out.seek(SeekFrom::End(0))?;
            out.flush()?;
        }
        if last {
            return Ok(());
        }
    }
}

/// Un nom libre dans ce dossier : « Voix 1.wav », « Voix 2.wav »…
pub fn free_name(dir: &Path) -> PathBuf {
    (1..100_000)
        .map(|n| dir.join(format!("Voix {n}.wav")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join("Voix.wav"))
}

/// Micros branchés, celui de Windows en premier.
pub fn microphones() -> Vec<String> {
    input::list()
}

#[cfg(windows)]
mod input {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    pub fn list() -> Vec<String> {
        let host = cpal::default_host();
        let first = host.default_input_device().and_then(|d| d.name().ok());
        let mut all: Vec<String> = first.into_iter().collect();
        for n in host.input_devices().into_iter().flatten().filter_map(|d| d.name().ok()) {
            if !all.contains(&n) {
                all.push(n);
            }
        }
        all
    }

    pub fn run(mic: Option<String>, tape: &Arc<Tape>) {
        let host = cpal::default_host();
        let named = |n: &String| host.input_devices().ok()?.find(|d| d.name().is_ok_and(|x| x == *n));
        let Some(device) = mic.as_ref().and_then(named).or_else(|| host.default_input_device()) else {
            return tape.fail(ABSENT);
        };
        match open(&device, tape) {
            // Le flux ne change pas de fil : il vit ici jusqu'à la fin.
            Some(_stream) => {
                while !tape.stop.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
            None => tape.fail(SILENT),
        }
    }

    fn open(device: &cpal::Device, tape: &Arc<Tape>) -> Option<cpal::Stream> {
        let config = device.default_input_config().ok()?;
        {
            let mut r = tape.lock();
            (r.channels, r.rate) = (config.channels().clamp(1, 2), config.sample_rate().0);
        }
        let all = usize::from(config.channels().max(1));
        // Au-delà de deux voies, les deux premières suffisent.
        let kept = all.min(2);
        let ago = |i: &cpal::InputCallbackInfo| {
            let t = i.timestamp();
            t.callback.duration_since(&t.capture).unwrap_or_default().min(Duration::from_millis(500))
        };
        let lost = tape.clone();
        let failed = move |_| lost.fail("Le micro s'est débranché. Ce qui était enregistré est gardé.");
        let t = tape.clone();
        macro_rules! stream {
            ($kind:ty, $to:expr) => {
                device.build_input_stream(
                    &config.clone().into(),
                    move |b: &[$kind], i: &_| {
                        t.push(b.chunks_exact(all).flat_map(|f| f.iter().take(kept)).map($to), ago(i))
                    },
                    failed,
                    None,
                )
            };
        }
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => stream!(f32, |v| *v),
            cpal::SampleFormat::I16 => stream!(i16, |v| f32::from(*v) / 32768.0),
            cpal::SampleFormat::I32 => stream!(i32, |v| *v as f32 / 2_147_483_648.0),
            _ => return None,
        }
        .ok()?;
        stream.play().ok()?;
        Some(stream)
    }
}

/// Hors de Windows, seulement pour les essais : un micro qui siffle doucement.
#[cfg(not(windows))]
mod input {
    use super::*;

    pub fn list() -> Vec<String> {
        vec!["Micro d'essai".into()]
    }

    pub fn run(mic: Option<String>, tape: &Arc<Tape>) {
        if mic.as_deref() == Some("absent") {
            return tape.fail(ABSENT);
        }
        let block = 480;
        {
            let mut r = tape.lock();
            (r.channels, r.rate) = (1, 48000);
        }
        let start = Instant::now();
        let mut n = 0u64;
        while !tape.stop.load(Ordering::Acquire) {
            let due = start + Duration::from_micros((n + block) * 1_000_000 / 48000);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            let tone = (n..n + block).map(|i| ((i as f32 / 48000.0 * 300.0 * std::f32::consts::TAU).sin()) * 0.25);
            tape.push(tone, Duration::from_millis(10));
            n += block;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_recording_is_a_readable_file() {
        let dir = tempfile::tempdir().unwrap();
        let v = Voice::start(None, free_name(dir.path())).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        let s = v.state();
        assert!(s.on && s.seconds > 0.2 && s.level > 0.2 && s.error.is_none(), "{s:?}");
        v.finish();
        let m = openvids_media::probe(&v.path).unwrap();
        assert!((m.duration.as_secs() - v.state().seconds).abs() < 0.03, "{:?} {:?}", m.duration, v.state());
        assert_eq!(free_name(dir.path()).file_name().unwrap(), "Voix 2.wav");
    }

    #[test]
    fn no_microphone_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Voice::start(Some("absent".into()), free_name(dir.path())).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
