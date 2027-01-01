//! Transcription du montage : on écoute tout sauf la musique (ou la musique aussi, si rien n'est dit ailleurs), par morceaux, pour ne jamais remplir la mémoire.

use std::path::Path;
use std::sync::Arc;

use openvids_core::subtitles::{Word, lay_out};
use openvids_core::{Caption, Id, Project, Role, Time, Track};
use openvids_sound::Mixer;
use openvids_speech::{Listener, RATE, SpeechError};

use super::Files;
use super::sounds::SoundBank;

const HIGH: u32 = RATE * 3;
/// Longueur d'un morceau, et zone à sa fin où chercher un silence pour couper.
const PART: usize = RATE as usize * 180;
const EDGE: usize = RATE as usize * 25;

/// Ramène 48 kHz en stéréo à 16 kHz en mono, sans repliement des aigus.
struct Down {
    taps: Vec<f32>,
    tail: Vec<f32>,
}

impl Down {
    fn new() -> Down {
        let n = 63;
        let mid = (n / 2) as f32;
        let taps: Vec<f32> = (0..n)
            .map(|i| {
                let x = i as f32 - mid;
                let pi = std::f32::consts::PI;
                // Coupe à 7,2 kHz.
                let c = 0.30;
                let sinc = if x == 0.0 { c } else { (pi * c * x).sin() / (pi * x) };
                sinc * (0.54 + 0.46 * (pi * x / (mid + 1.0)).cos())
            })
            .collect();
        Down { tail: vec![0.0; n / 2], taps }
    }

    fn push(&mut self, stereo: &[f32], out: &mut Vec<f32>) {
        self.tail.extend(stereo.chunks_exact(2).map(|s| s.iter().sum::<f32>() * 0.5));
        let mut at = 0;
        while let Some(w) = self.tail.get(at..at + self.taps.len()) {
            out.push(w.iter().zip(&self.taps).map(|(a, b)| a * b).sum());
            at += 3;
        }
        self.tail.drain(..at.min(self.tail.len()));
    }
}

/// Endroit le plus calme de la fin d'un morceau : on ne coupe pas un mot en deux.
fn quiet(sound: &[f32]) -> usize {
    let block = RATE as usize / 5;
    let from = sound.len().saturating_sub(EDGE);
    let power = |i: usize| sound.get(i..i + block).map_or(f32::MAX, |b| b.iter().map(|v| v * v).sum::<f32>());
    (from..sound.len().saturating_sub(block))
        .step_by(block / 2)
        .min_by(|&a, &b| power(a).total_cmp(&power(b)))
        .map_or(sound.len(), |i| i + block / 2)
}

pub struct Heard {
    pub items: Vec<Caption>,
    pub language: Option<String>,
}

/// `Ok(None)` : `go` a demandé d'arrêter.
pub fn transcribe(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    models: &Path,
    language: Option<String>,
    go: Arc<dyn Fn(f64) -> bool + Send + Sync>,
) -> Result<Option<Heard>, SpeechError> {
    let music = |t: &Arc<Track>| t.role == Role::Music && !t.clips.is_empty() && !t.muted;
    let first = pass(project, sequence, files, models, language.clone(), go.clone(), false)?;
    let again = first.as_ref().is_some_and(|h| h.items.is_empty())
        && project.sequence(sequence).is_some_and(|s| s.audio.iter().any(music));
    // Une voix posée seule a pu se ranger sur la piste de musique.
    if again { pass(project, sequence, files, models, language, go, true) } else { Ok(first) }
}

/// Le montage sans sa musique, sauf si `music`, et sans traitement de sortie.
pub fn voices(project: &Project, sequence: Id, music: bool) -> Arc<Project> {
    let mut p = Project::clone(project);
    if let Some(s) = p.sequence_mut(sequence) {
        for t in s.audio.iter_mut().filter(|t| t.role == Role::Music && !music) {
            Arc::make_mut(t).muted = true;
        }
        s.master = Default::default();
    }
    Arc::new(p)
}

fn pass(
    project: &Arc<Project>,
    sequence: Id,
    files: &Files,
    models: &Path,
    language: Option<String>,
    go: Arc<dyn Fn(f64) -> bool + Send + Sync>,
    music: bool,
) -> Result<Option<Heard>, SpeechError> {
    let p = voices(project, sequence, music);
    let sounds = SoundBank::default();
    sounds.set_files(files);
    let total = p.sequence(sequence).map(|s| s.duration()).unwrap_or_default().samples(HIGH);
    let mut ear = Listener::open(models, language)?;
    let mut mixer = Mixer::new(p, sequence, HIGH, 0);
    let mut down = Down::new();
    let (mut sound, mut words): (Vec<f32>, Vec<Word>) = (vec![], vec![]);
    let (mut read, mut from) = (0i64, 0usize);
    while read < total || !sound.is_empty() {
        while read < total && sound.len() < PART {
            let n = (total - read).min(i64::from(HIGH));
            let mut b = vec![0.0; n as usize * 2];
            mixer.render(&mut b, &sounds);
            down.push(&b, &mut sound);
            read += n;
            if !go(from as f64 * 3.0 / total.max(1) as f64) {
                return Ok(None);
            }
        }
        let cut = if read < total { quiet(&sound) } else { sound.len() };
        let part: Vec<f32> = sound.drain(..cut.clamp(1, sound.len().max(1)).min(sound.len())).collect();
        if part.is_empty() {
            break;
        }
        let at = Time::from_samples(from as i64, RATE);
        let (a, len, whole) = (from as f64, part.len() as f64, (total / 3).max(1) as f64);
        from += part.len();
        match ear.listen(&part, at, |x| go(((a + len * x) / whole).min(1.0)))? {
            Some(w) => words.extend(w),
            None => return Ok(None),
        }
    }
    Ok(Some(Heard { items: lay_out(&words), language: ear.language().map(str::to_owned) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_voice_band_passes_and_the_highs_do_not_fold_back() {
        let tone = |hz: f32| -> f32 {
            let s: Vec<f32> =
                (0..48000).flat_map(|i| [(i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin(); 2]).collect();
            let (mut d, mut out) = (Down::new(), vec![]);
            s.chunks(1000).for_each(|b| d.push(b, &mut out));
            assert!((out.len() as i64 - 16000).abs() < 20);
            out.iter().skip(200).take(15000).map(|v| v * v).sum::<f32>() / 15000.0
        };
        assert!((tone(1000.0) - 0.5).abs() < 0.02);
        assert!(tone(11000.0) < 0.0005);
    }

    #[test]
    fn the_cut_falls_in_the_silence() {
        let r = RATE as usize;
        let sound: Vec<f32> = (0..60 * r).map(|i| if (50 * r..51 * r).contains(&i) { 0.0 } else { 0.3 }).collect();
        assert!((50 * r..51 * r).contains(&quiet(&sound)));
    }
}
