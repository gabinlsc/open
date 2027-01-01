//! Niveau de la voix tout au long du montage, pour en retirer les silences.

use std::sync::Arc;

use openvids_core::quiet::Levels;
use openvids_core::{Id, Project, Role, Time};
use openvids_sound::Mixer;

use super::Files;
use super::sounds::SoundBank;
use super::transcribe::voices;

const RATE: u32 = 48000;
const STEP: usize = RATE as usize / 50;

/// `None` : `go` a demandé d'arrêter.
pub fn levels(project: &Arc<Project>, sequence: Id, files: &Files, go: &mut dyn FnMut(f64) -> bool) -> Option<Levels> {
    let step = Time::from_samples(STEP as i64, RATE);
    let Some(s) = project.sequence(sequence) else { return Some(Levels { step, db: vec![] }) };
    // Une voix posée seule a pu se ranger sur la piste de musique.
    let music = !s.audio.iter().any(|t| t.role != Role::Music && !t.muted && !t.clips.is_empty());
    // Là où aucun son n'est posé, une image muette est là exprès.
    let heard: Vec<(Time, Time)> = s
        .audio
        .iter()
        .filter(|t| !t.muted && (music || t.role != Role::Music))
        .flat_map(|t| t.clips.iter())
        .filter(|c| !c.disabled)
        .map(|c| (c.start, c.end()))
        .collect();
    let sounds = SoundBank::default();
    sounds.set_files(files);
    let blocks = s.duration().samples(RATE) as usize / STEP;
    let mut mixer = Mixer::new(voices(project, sequence, music), sequence, RATE, 0);
    let mut db = Vec::with_capacity(blocks);
    let mut block = vec![0.0f32; STEP * 2];
    for i in 0..blocks {
        if i % 50 == 0 && !go(i as f64 / blocks as f64) {
            return None;
        }
        block.fill(0.0);
        mixer.render(&mut block, &sounds);
        let at = Time(step.0 * i as i64);
        let on = heard.iter().any(|(a, b)| *a <= at && at < *b);
        let power = block.iter().map(|v| v * v).sum::<f32>() / block.len() as f32;
        db.push(on.then_some(10.0 * power.max(1e-10).log10()));
    }
    Some(Levels { step, db })
}
