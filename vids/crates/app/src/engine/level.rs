//! Volume final : on mesure le film entier, comme le font les plateformes, puis on le règle d'un coup.

use std::sync::Arc;

use openvids_core::{Clip, Content, Effect, Id, Project, Sequence, Time, Track};
use openvids_sound::{Loudness, Meter, Mixer};

use super::Files;
use super::sounds::SoundBank;

const RATE: u32 = 48000;
/// Marge sous la pleine échelle : la conversion en AAC fait un peu remonter les crêtes.
const CEILING: f64 = -1.5;

/// Écoute toute la séquence. `None` : `go` a demandé d'arrêter.
fn measure(p: &Arc<Project>, id: Id, sounds: &SoundBank, go: &dyn Fn(f64) -> bool) -> Option<Meter> {
    let total = p.sequence(id)?.duration().samples(RATE);
    let mut mixer = Mixer::new(p.clone(), id, RATE, 0);
    let mut loud = Loudness::new(RATE);
    let mut done = 0;
    while done < total {
        let n = (total - done).min(i64::from(RATE));
        let mut block = vec![0.0; n as usize * 2];
        mixer.render(&mut block, sounds);
        loud.push(&block);
        done += n;
        if !go(done as f64 / total as f64) {
            return None;
        }
    }
    Some(loud.meter())
}

fn heard(m: &Meter) -> bool {
    m.integrated > -69.0
}

/// Ce qu'il faut changer dans la sortie du film.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub gain: f64,
    pub lufs: f64,
    pub peak: f64,
}

/// Limiteur de fin de chaîne : celui qui existe, sinon un nouveau.
fn limiter(p: &mut Project, id: Id) -> Option<&mut Effect> {
    let fresh = p.new_id();
    let s = p.sequence_mut(id)?;
    let list = &mut s.master.effects;
    if list.last().is_none_or(|e| e.kind != "limiter") {
        // Un limiteur au milieu de la chaîne ne protège pas ce qui vient après.
        list.push(Effect { id: fresh, kind: "limiter".into(), ..Effect::default() });
    }
    let e = list.last_mut()?;
    e.disabled = false;
    Some(e)
}

pub fn set_output(p: &mut Project, id: Id, gain: f64) {
    if let Some(e) = limiter(p, id) {
        for (name, v) in [("gain", gain), ("ceiling", CEILING)] {
            let x = e.params.entry(name.to_owned()).or_default();
            x.keys.clear();
            x.v = v;
        }
    }
}

/// Cherche le réglage qui amène la séquence à `target` LUFS. `Ok(None)` : arrêté ; `Err(())` : rien à entendre.
#[allow(clippy::result_unit_err)]
pub fn output(p: &Project, id: Id, files: &Files, target: f64, go: &dyn Fn(f64) -> bool) -> Result<Option<Level>, ()> {
    let sounds = SoundBank::default();
    sounds.set_files(files);
    let mut p = p.clone();
    let mut gain = 0.0;
    // Le limiteur retient un peu de ce qu'on ajoute : on remesure jusqu'à tomber juste.
    const TURNS: usize = 4;
    let mut last = None;
    for i in 0..TURNS {
        set_output(&mut p, id, gain);
        let at = |x: f64| go((i as f64 + x) / TURNS as f64);
        let Some(m) = measure(&Arc::new(p.clone()), id, &sounds, &at) else { return Ok(None) };
        if !heard(&m) {
            return Err(());
        }
        last = Some(Level { gain, lufs: m.integrated, peak: m.peak });
        let off = target - m.integrated;
        let next = ((gain + off).clamp(-24.0, 24.0) * 100.0).round() / 100.0;
        if off.abs() < 0.1 || next == gain || i + 1 == TURNS {
            break;
        }
        gain = next;
    }
    Ok(last)
}

/// Volume à ajouter à un clip pour l'amener à `target` LUFS, sans que ses crêtes ne dépassent.
pub fn clip(p: &Project, c: &Clip, files: &Files, target: f64) -> Option<f64> {
    let sounds = SoundBank::default();
    sounds.set_files(files);
    let mut alone = Project { media: p.media.clone(), sequences: p.sequences.clone(), ..Project::default() };
    let mut c = c.clone();
    c.start = Time::ZERO;
    c.disabled = false;
    (c.sound.fade_in, c.sound.fade_out) = (Time::ZERO, Time::ZERO);
    c.sound.gain = Default::default();
    c.sound.pan = Default::default();
    (c.transition_in, c.transition_out) = (None, None);
    if matches!(c.content, Content::Title { .. }) {
        return None;
    }
    let id = u32::MAX;
    let track = Track { id: u32::MAX - 1, clips: vec![Arc::new(c)], ..Track::default() };
    alone.sequences.push(Arc::new(Sequence { id, audio: vec![Arc::new(track)], video: vec![], ..Sequence::default() }));
    let m = measure(&Arc::new(alone), id, &sounds, &|_| true)?;
    heard(&m).then_some((target - m.integrated).min(CEILING - m.peak).clamp(-40.0, 24.0))
}
