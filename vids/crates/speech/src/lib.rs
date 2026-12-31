//! De la voix aux mots, sur l'ordinateur : Silero (licence MIT) trouve où l'on parle, Whisper d'OpenAI (licence MIT)
//! écrit ce qui est dit. Les deux tournent avec whisper.cpp.

use std::ffi::{c_int, c_void};
use std::ops::Range;
use std::path::Path;

use openvids_core::Time;
use openvids_core::subtitles::Word;
use thiserror::Error;
use whisper_rs::whisper_rs_sys::{whisper_context, whisper_state};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperVadContext, WhisperVadContextParams,
};

/// Échantillons par seconde attendus par le modèle, en mono.
pub const RATE: u32 = 16000;

#[derive(Debug, Error, Clone, Copy, PartialEq)]
pub enum SpeechError {
    #[error("Le modèle de transcription est introuvable ou abîmé. Réinstallez OpenVids.")]
    Model,
    #[error("Ce processeur est trop ancien pour la transcription automatique.")]
    Processor,
    #[error("La transcription s'est arrêtée de façon inattendue.")]
    Failed,
}

/// whisper.cpp est compilé pour AVX2 : l'appeler ailleurs planterait.
fn able() -> bool {
    #[cfg(target_arch = "x86_64")]
    return ["avx2", "fma", "f16c", "bmi2"].iter().all(|f| match *f {
        "avx2" => std::is_x86_feature_detected!("avx2"),
        "fma" => std::is_x86_feature_detected!("fma"),
        "f16c" => std::is_x86_feature_detected!("f16c"),
        _ => std::is_x86_feature_detected!("bmi2"),
    });
    #[cfg(not(target_arch = "x86_64"))]
    true
}

/// Pas du détecteur de voix, en échantillons.
const HOP: usize = 512;

pub struct Listener {
    context: WhisperContext,
    voice: WhisperVadContext,
    /// Langue entendue ou choisie : le début du film décide pour la suite.
    language: Option<String>,
}

impl Listener {
    /// `models` : dossier des deux modèles. `language` : code à deux lettres ; rien : la reconnaître.
    pub fn open(models: &Path, language: Option<String>) -> Result<Listener, SpeechError> {
        if !able() {
            return Err(SpeechError::Processor);
        }
        whisper_rs::install_logging_hooks();
        let file = |name: &str| -> Result<String, SpeechError> {
            let path = models.join(name);
            // La bibliothèque arrête tout net sur un fichier qui n'est pas un modèle : on regarde sa signature d'abord.
            let mut head = [0u8; 4];
            let read = std::fs::File::open(&path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
            let text = path.to_str().filter(|_| read.is_ok() && &head == b"lmgg").ok_or(SpeechError::Model)?;
            Ok(text.to_owned())
        };
        let (ear, voice) = (file("ggml-base-q5_1.bin")?, file("ggml-silero-v6.2.0.bin")?);
        let mut o = WhisperContextParameters::new();
        o.use_gpu(false);
        let context = WhisperContext::new_with_params(&ear, o).map_err(|_| SpeechError::Model)?;
        let mut o = WhisperVadContextParams::new();
        o.set_n_threads(1);
        let voice = WhisperVadContext::new(&voice, o).map_err(|_| SpeechError::Model)?;
        Ok(Listener { context, voice, language })
    }

    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// Mots entendus dans `sound` (mono, 16 kHz), datés depuis `at`. `Ok(None)` : `go` a demandé d'arrêter.
    pub fn listen(
        &mut self,
        sound: &[f32],
        at: Time,
        mut go: impl FnMut(f64) -> bool,
    ) -> Result<Option<Vec<Word>>, SpeechError> {
        self.voice.detect_speech(sound).map_err(|_| SpeechError::Failed)?;
        let on = spoken(self.voice.probabilities());
        let parts = phrases(&on);
        let whole: usize = parts.iter().map(|p| p.len()).sum();
        let mut out: Vec<Word> = vec![];
        let mut done = 0;
        for part in parts {
            let Some(piece) = sound.get(part.start * HOP..(part.end * HOP).min(sound.len())) else { continue };
            let from = at + Time::from_samples((part.start * HOP) as i64, RATE);
            let (a, len) = (done as f64, part.len() as f64);
            let Some(mut words) = self.write(piece, from, &mut |x| go((a + len * x) / whole.max(1) as f64))? else {
                return Ok(None);
            };
            settle(&mut words, on.get(part.clone()).unwrap_or(&[]), from);
            // Une même phrase qui tourne en boucle : le modèle s'est perdu, on n'en garde qu'une.
            unloop(&mut words);
            out.extend(words);
            done += part.len();
        }
        Ok(Some(out))
    }

    fn write(
        &mut self,
        sound: &[f32],
        at: Time,
        go: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<Vec<Word>>, SpeechError> {
        // En dessous d'une seconde, le modèle n'entend rien et invente.
        let mut padded;
        let sound = if sound.len() < RATE as usize * 11 / 10 {
            padded = sound.to_vec();
            padded.resize(RATE as usize * 11 / 10, 0.0);
            &padded
        } else {
            sound
        };
        let mut state = self.context.create_state().map_err(|_| SpeechError::Failed)?;
        let mut p = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
        // Laisse de quoi garder l'interface vive.
        let cores = std::thread::available_parallelism().map_or(4, usize::from);
        p.set_n_threads(cores.saturating_sub(1).clamp(1, 8) as i32);
        let language = self.language.clone();
        p.set_language(Some(language.as_deref().unwrap_or("auto")));
        p.set_translate(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);
        p.set_token_timestamps(true);
        // « [Musique] », « (rires) » : ce ne sont pas des paroles.
        p.set_suppress_nst(true);
        // Sans mémoire d'une fenêtre à l'autre : une phrase mal entendue ne se répète pas jusqu'à la fin.
        p.set_no_context(true);
        let mut watch = Watch { done: 0.0, go, stop: false };
        let data = (&raw mut watch).cast::<c_void>();
        // SAFETY: `watch` vit jusqu'après `full`, et whisper.cpp n'appelle ces fonctions que depuis ce fil, pendant `full`.
        // (La version « sûre » de whisper-rs 0.16 relit la fermeture d'arrêt avec le mauvais type.)
        unsafe {
            p.set_progress_callback(Some(on_progress));
            p.set_progress_callback_user_data(data);
            p.set_abort_callback(Some(on_abort));
            p.set_abort_callback_user_data(data);
        }
        let done = state.full(p, sound);
        if watch.stop {
            return Ok(None);
        }
        done.map_err(|_| SpeechError::Failed)?;
        if self.language.is_none() {
            self.language = whisper_rs::get_lang_str(state.full_lang_id_from_state()).map(str::to_owned);
        }
        let end = at + Time::from_samples(sound.len() as i64, RATE);
        Ok(Some(words(&self.context, &state, at, end)))
    }
}

/// Où l'on parle, pas à pas : une voix s'installe d'un coup et s'éteint doucement.
fn spoken(chances: &[f32]) -> Vec<bool> {
    let mut on = false;
    let mut out: Vec<bool> = chances
        .iter()
        .map(|&p| {
            on = p > if on { 0.35 } else { 0.5 };
            on
        })
        .collect();
    // Un éclat de moins de 200 ms n'est pas une parole.
    let mut i = 0;
    while i < out.len() {
        let n = out.get(i..).map_or(0, |r| r.iter().take_while(|v| **v).count());
        if (1..6).contains(&n) {
            out.iter_mut().skip(i).take(n).for_each(|v| *v = false);
        }
        i += n.max(1);
    }
    out
}

/// Regroupe les paroles en morceaux de moins de trente secondes (ce que le modèle lit d'un coup), coupés aux silences.
fn phrases(on: &[bool]) -> Vec<Range<usize>> {
    const LONG: usize = 27 * RATE as usize / HOP;
    const GAP: usize = 2 * RATE as usize / HOP;
    const PAD: usize = 6;
    let mut out: Vec<Range<usize>> = vec![];
    for (i, _) in on.iter().enumerate().filter(|(_, v)| **v) {
        match out.last_mut() {
            Some(r) if i - r.end < 10 || (i - r.end < GAP && i - r.start < LONG) => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    for i in 0..out.len() {
        let after = out.get(i + 1).map_or(on.len(), |r| r.start);
        let before = i.checked_sub(1).and_then(|j| out.get(j)).map_or(0, |r| r.end);
        if let Some(r) = out.get_mut(i) {
            *r = r.start.saturating_sub(PAD).max(before)..(r.end + PAD).min(after);
        }
    }
    out
}

/// Retire les répétitions : la même suite d'au moins trois mots, trois fois de rang.
fn unloop(words: &mut Vec<Word>) {
    let mut i = 0;
    while i < words.len() {
        let same = |n: usize, k: usize| {
            let (Some(a), Some(b)) = (words.get(i..i + n), words.get(i + n * k..i + n * (k + 1))) else { return false };
            a.iter().zip(b).all(|(a, b)| a.text == b.text)
        };
        if let Some(n) = (3..=20).find(|&n| same(n, 1) && same(n, 2)) {
            let times = (1..).take_while(|&k| same(n, k)).count();
            words.drain(i + n..i + n * (times + 1));
            i += n;
        } else {
            i += 1;
        }
    }
}

/// Ce que les rappels de whisper.cpp se partagent.
struct Watch<'a> {
    done: f64,
    go: &'a mut dyn FnMut(f64) -> bool,
    stop: bool,
}

unsafe extern "C" fn on_progress(_: *mut whisper_context, _: *mut whisper_state, percent: c_int, data: *mut c_void) {
    // SAFETY: `data` est le `Watch` posé par `listen`.
    if let Some(w) = unsafe { data.cast::<Watch>().as_mut() } {
        w.done = f64::from(percent) / 100.0;
    }
}

unsafe extern "C" fn on_abort(data: *mut c_void) -> bool {
    // SAFETY: idem.
    let Some(w) = (unsafe { data.cast::<Watch>().as_mut() }) else { return true };
    w.stop = w.stop || !(w.go)(w.done);
    w.stop
}

/// Rassemble les morceaux de mots. Un mot commence par une espace ; la ponctuation se colle au mot d'avant.
fn words(context: &WhisperContext, state: &whisper_rs::WhisperState, at: Time, end: Time) -> Vec<Word> {
    let special = context.token_eot();
    let mut raw: Vec<(Vec<u8>, i64, i64)> = vec![];
    for s in state.as_iter() {
        let mut first = true;
        for i in 0..s.n_tokens() {
            let Some(t) = s.get_token(i) else { continue };
            if t.token_id() >= special {
                continue;
            }
            let Ok(b) = t.to_bytes() else { continue };
            let d = t.token_data();
            match raw.last_mut() {
                Some(w) if !first && !b.starts_with(b" ") => {
                    w.0.extend_from_slice(b);
                    w.2 = d.t1.max(w.2);
                }
                _ => raw.push((b.to_vec(), d.t0, d.t1)),
            }
            first = false;
        }
    }
    // Le modèle compte en centièmes de seconde.
    let date = |c: i64| (at + Time::millis(c.max(0) * 10)).min(end);
    let mut out: Vec<Word> = vec![];
    for (b, a, z) in raw {
        let text = String::from_utf8_lossy(&b).trim().to_owned();
        if text.is_empty() {
            continue;
        }
        let start = date(a).max(out.last().map_or(at, |w| w.start));
        out.push(Word { start, end: date(z).max(start), text });
    }
    out
}

/// Le modèle date mal ce qui touche à un silence : un mot ne commence ni ne finit là où personne ne parle.
fn settle(words: &mut [Word], on: &[bool], at: Time) {
    /// Un silence, pour couper : 200 ms.
    const HUSH: usize = 6;
    let place = |t: Time| ((t - at).samples(RATE).max(0) as usize / HOP).min(on.len());
    let date = |i: usize| at + Time::from_samples((i * HOP) as i64, RATE);
    let quiet = |i: usize| on.get(i..(i + HUSH).min(on.len())).is_some_and(|w| w.iter().all(|v| !v));
    let mut last = at;
    let mut ended = 0;
    for w in words {
        let i = place(w.start);
        if quiet(i) {
            if let Some(n) = on.iter().skip(i).position(|v| *v) {
                // Un peu avant l'attaque : la première consonne est faible.
                w.start = date((i + n).saturating_sub(1));
            }
        } else if let Some(n) = (ended..i).rev().find(|&n| quiet(n)) {
            // Mot daté trop tard : il a commencé dès la fin du silence qui le sépare du précédent.
            w.start = date(n + HUSH - 1);
        }
        w.start = w.start.max(last);
        last = w.start;
        let j = place(w.end);
        if j > HUSH && quiet(j - HUSH) {
            if let Some(n) = on.get(..j).and_then(|v| v.iter().rposition(|v| *v)) {
                w.end = date(n + 3);
            }
        }
        // Le temps de dire le mot, largement : le modèle étire ceux que suit un silence.
        let most = Time::millis(600 + 110 * w.text.chars().count() as i64);
        w.end = w.end.clamp(w.start, w.start + most);
        ended = place(w.end).saturating_sub(2);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn w(a: i64, b: i64, text: &str) -> Word {
        Word { start: Time::millis(a), end: Time::millis(b), text: text.into() }
    }

    /// On parle entre ces secondes.
    fn talk(length: f64, spans: &[(f64, f64)]) -> Vec<bool> {
        let hop = HOP as f64 / f64::from(RATE);
        let at = |i: usize| i as f64 * hop;
        (0..(length / hop) as usize).map(|i| spans.iter().any(|s| at(i) >= s.0 && at(i) < s.1)).collect()
    }

    #[test]
    fn words_leave_the_silence() {
        let on = talk(8.0, &[(2.0, 3.0), (5.0, 6.0)]);
        let mut v = vec![w(0, 1000, "a"), w(2100, 2800, "a"), w(5300, 5400, "a"), w(5400, 8000, "a")];
        settle(&mut v, &on, Time::ZERO);
        let near = |t: Time, s: f64| assert!((t.as_secs() - s).abs() < 0.15, "{} pour {s}", t.as_secs());
        near(v[0].start, 2.0);
        near(v[1].end, 2.8);
        near(v[2].start, 5.0);
        near(v[3].end, 6.05);
    }

    #[test]
    fn long_speech_is_cut_in_the_silences() {
        assert!(phrases(&talk(5.0, &[])).is_empty());
        // Phrases de 9 s, séparées de 0,6 s ; puis une autre, loin.
        let on = talk(80.0, &[(1.0, 10.0), (10.6, 19.6), (20.2, 29.2), (29.8, 38.8), (60.0, 61.0)]);
        let hop = HOP as f64 / f64::from(RATE);
        let p: Vec<(f64, f64)> = phrases(&on).iter().map(|r| (r.start as f64 * hop, r.end as f64 * hop)).collect();
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(p.iter().all(|(a, b)| b - a < 30.0));
        assert!(p[2].0 > 59.0 && p[2].1 < 61.5);
    }

    #[test]
    fn a_loop_is_said_once() {
        let text = "bonjour je vous vois je vous vois je vous vois je vous vois merci merci";
        let mut v: Vec<Word> = text.split(' ').map(|t| w(0, 1, t)).collect();
        unloop(&mut v);
        let left: Vec<&str> = v.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(left.join(" "), "bonjour je vous vois merci merci");
    }

    #[test]
    fn a_bad_model_is_refused_without_a_crash() {
        let d = std::env::temp_dir().join(format!("openvids-modele-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("ggml-base-q5_1.bin"), b"ce n'est pas un modele").unwrap();
        let r = Listener::open(&d, None).err();
        let _ = std::fs::remove_dir_all(&d);
        assert!(matches!(r, Some(SpeechError::Model | SpeechError::Processor)));
        assert!(Listener::open(Path::new("/nulle/part"), None).is_err());
    }
}
