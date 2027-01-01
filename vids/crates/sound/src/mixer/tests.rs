use super::*;
use crate::read::tests::Sine;
use crate::{CHUNK, to_db};
use openvids_core::*;

const S: fn(i64) -> Time = Time::secs;

/// Le média 1 vaut son numéro d'échantillon (un million = 1,0) ; le 2 est une note ; le 3 du silence.
struct Bank;
impl Sounds for Bank {
    fn rate(&self, m: Id) -> Option<u32> {
        Some(if m == 4 { 44100 } else { 48000 })
    }
    fn chunk(&self, m: Id, k: i64) -> Option<Arc<Vec<f32>>> {
        match m {
            1 => Some(Arc::new((0..CHUNK as i64).flat_map(|i| [(k * CHUNK as i64 + i) as f32 / 1e6; 2]).collect())),
            2 => Sine(48000, 1000.0).chunk(m, k),
            4 => Sine(44100, 1000.0).chunk(m, k),
            _ => None,
        }
    }
}

fn clip(id: Id, media: Id, start: i64, len: i64, from: i64) -> Clip {
    Clip {
        id,
        start: S(start),
        duration: S(len),
        source_in: S(from),
        content: Content::Media { media },
        ..Clip::default()
    }
}
fn project(tracks: Vec<Vec<Clip>>) -> Project {
    let mut p = Project { next_id: 1000, ..Project::default() };
    let id = p.active;
    let s = p.sequence_mut(id).unwrap();
    for (t, clips) in s.audio.iter_mut().zip(tracks) {
        clips.into_iter().for_each(|c| Arc::make_mut(t).put(c));
    }
    p
}
fn track(p: &mut Project, i: usize, f: impl FnOnce(&mut Track)) {
    let id = p.active;
    f(Arc::make_mut(&mut p.sequence_mut(id).unwrap().audio[i]));
}
/// Rend `len` secondes à partir de `from`, par blocs de `block` échantillons.
fn mix(p: &Project, from: f64, len: f64, block: usize) -> Vec<f32> {
    let mut m = Mixer::new(Arc::new(p.clone()), p.active, 48000, (from * 48000.0) as i64);
    let mut out = vec![0.0; (len * 48000.0) as usize * 2];
    out.chunks_mut(block * 2).for_each(|b| m.render(b, &Bank));
    out
}
fn level(b: &[f32]) -> f64 {
    to_db((b.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / b.len().max(1) as f64).sqrt())
}

#[test]
fn a_plain_clip_comes_out_untouched_at_its_place() {
    let p = project(vec![vec![clip(1, 1, 2, 3, 5)]]);
    let out = mix(&p, 1.9, 4.0, 480);
    let at = |n: usize| out[n * 2];
    assert_eq!(at(4799), 0.0);
    // Deux millisecondes de fondu, puis les échantillons exacts.
    for n in [200, 5000, 100000, 143000] {
        assert_eq!(at(4800 + n), (5 * 48000 + n) as f32 / 1e6, "{n}");
    }
    assert_eq!(at(4800 + 144000), 0.0);
}

#[test]
fn block_size_and_starting_point_change_nothing() {
    let mut a = clip(1, 2, 0, 3, 0);
    a.sound.gain = Param {
        v: 0.0,
        keys: vec![Key { t: S(0), v: -20.0, ease: Ease::Linear }, Key { t: S(3), v: 0.0, ease: Ease::Linear }],
    };
    a.effects.push(Effect {
        id: 90,
        kind: "eq".into(),
        params: [("low_g".to_string(), Param::from(6.0))].into(),
        ..Effect::default()
    });
    let mut p = project(vec![vec![a], vec![clip(2, 4, 1, 3, 0)]]);
    let id = p.active;
    p.sequence_mut(id).unwrap().master.effects.push(Effect { id: 91, kind: "limiter".into(), ..Effect::default() });
    let whole = mix(&p, 0.0, 4.0, 48000);
    for block in [64, 100, 1024, 4801] {
        assert_eq!(mix(&p, 0.0, 4.0, block), whole, "{block}");
    }
    let later = mix(&p, 1.5, 1.0, 512);
    let worst = later.iter().zip(&whole[72000 * 2..]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-3, "{worst}");
}

#[test]
fn effects_that_look_ahead_do_not_shift_the_sound() {
    let mut p = project(vec![vec![clip(1, 1, 0, 3, 0)]]);
    let dry = mix(&p, 0.5, 1.0, 512);
    track(&mut p, 0, |t| {
        t.bus.effects.push(Effect { id: 90, kind: "limiter".into(), ..Effect::default() });
        let c = Arc::make_mut(&mut t.clips[0]);
        c.effects.push(Effect {
            id: 92,
            kind: "denoise".into(),
            params: [("amount".to_string(), Param::from(0.0))].into(),
            ..Effect::default()
        });
        c.effects.push(Effect { id: 91, kind: "limiter".into(), ..Effect::default() });
    });
    let wet = mix(&p, 0.5, 1.0, 512);
    let worst = wet.iter().zip(&dry).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-6, "{worst}");
}

#[test]
fn gain_pan_mute_and_solo() {
    let mut p = project(vec![vec![clip(1, 2, 0, 3, 0)], vec![clip(2, 2, 0, 3, 0)]]);
    let one = level(&mix(&p, 1.0, 1.0, 512));
    track(&mut p, 1, |t| t.muted = true);
    assert!((one - level(&mix(&p, 1.0, 1.0, 512)) - 6.02).abs() < 0.01);
    track(&mut p, 0, |t| t.bus.gain = (-6.0).into());
    assert!((level(&mix(&p, 1.0, 1.0, 512)) - one + 12.04).abs() < 0.03);
    track(&mut p, 0, |t| t.bus.pan = 1.0.into());
    let b = mix(&p, 1.0, 1.0, 512);
    assert!(b.iter().step_by(2).all(|v| *v == 0.0) && b.iter().skip(1).step_by(2).any(|v| *v > 0.1));
    track(&mut p, 1, |t| (t.muted, t.solo) = (false, true));
    assert!((level(&mix(&p, 1.0, 1.0, 512)) - one + 6.02).abs() < 0.01);
}

#[test]
fn fades_and_crossfades_hold_the_level() {
    let mut a = clip(1, 2, 0, 2, 0);
    a.sound.fade_in = S(1);
    let mut b = clip(2, 4, 2, 2, 0);
    b.source_in = S(3);
    b.transition_in = Some(Transition { kind: "constant".into(), duration: S(1) });
    let p = project(vec![vec![a, b]]);
    let full = level(&mix(&p, 1.1, 0.3, 512));
    assert!(level(&mix(&p, 0.0, 0.1, 512)) < full - 20.0);
    assert!((level(&mix(&p, 0.45, 0.1, 512)) - full + 6.0).abs() < 1.0);
    // Au début du fondu enchaîné, seul le premier s'entend ; à la fin, seul le second.
    assert!((level(&mix(&p, 2.6, 0.3, 512)) - full).abs() < 0.1);
    let silent = level(&mix(&p, 4.0, 0.2, 512));
    assert!(silent < -100.0, "{silent}");
}

#[test]
fn cutting_a_sound_in_two_is_inaudible() {
    let whole = project(vec![vec![clip(1, 2, 0, 4, 0)]]);
    let mut cut = whole.clone();
    edit::apply(&mut cut, Op::Split { t: Time::millis(1700), ids: None }).unwrap();
    assert_eq!(mix(&whole, 1.0, 2.0, 512), mix(&cut, 1.0, 2.0, 512));
}

#[test]
fn music_makes_room_for_voices_and_ends_with_the_film() {
    let mut p = project(vec![vec![clip(1, 2, 2, 2, 0), clip(2, 3, 4, 6, 0)], vec![clip(3, 4, 0, 60, 0)]]);
    track(&mut p, 1, |t| (t.role, t.duck) = (Role::Music, 12.0));
    let alone = level(&mix(&p, 1.0, 0.5, 512));
    // La voix et la musique ont la même hauteur : on coupe la voix pour ne mesurer que la musique.
    assert_eq!(p.active().unwrap().duration(), S(10));
    let mut m = Mixer::new(Arc::new(p.clone()), p.active, 48000, 0);
    let mut out = vec![0.0; 48000 * 2 * 3];
    m.render(&mut out, &Bank);
    let mut m = Mixer::new(Arc::new(p.clone()), p.active, 48000, 48000 * 3);
    m.render(&mut out[..9600], &Bank);
    let music = m.levels().tracks.iter().find(|t| t.0 == p.active().unwrap().audio[1].id).unwrap().1.0;
    assert!((to_db(f64::from(music)) + 6.02 + 12.0).abs() < 1.5, "{}", to_db(f64::from(music)));
    assert!((level(&mix(&p, 7.0, 0.5, 512)) - alone).abs() < 0.2, "la musique est revenue");
    assert!(level(&mix(&p, 9.9, 0.1, 512)) < alone - 40.0);
    assert!(level(&mix(&p, 10.0, 1.0, 512)) < -100.0);
}

#[test]
fn speed_reverse_and_pitch() {
    // Le média 1 croît d'un par échantillon : on lit la vitesse sur la pente.
    let mut c = clip(1, 1, 0, 2, 1);
    c.speed.num = 2;
    let out = mix(&project(vec![vec![c.clone()]]), 0.5, 0.1, 512);
    assert!((out[0] - 0.096).abs() < 1e-5 && (out[200] - out[0] - 200e-6).abs() < 1e-6);
    c.speed.reversed = true;
    let out = mix(&project(vec![vec![c.clone()]]), 0.5, 0.1, 512);
    assert!((out[0] - 0.192).abs() < 1e-5 && (out[200] - out[0] + 200e-6).abs() < 1e-6);
    // Deux fois plus vite : une octave plus haut, sauf si l'on garde la hauteur.
    let crossings = |keep| {
        let mut c = clip(1, 2, 0, 3, 0);
        c.speed.num = 2;
        c.sound.keep_pitch = keep;
        let out = mix(&project(vec![vec![c]]), 1.0, 1.0, 512);
        let l: Vec<f32> = out.iter().step_by(2).copied().collect();
        let n = l.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        (n as i64, level(&out))
    };
    let (n, plain) = crossings(false);
    assert!((n - 2000).abs() < 5, "{n}");
    let (n, kept) = crossings(true);
    assert!((n - 1000).abs() < 10, "{n}");
    assert!((plain - kept).abs() < 0.5, "{plain} {kept}");
}

#[test]
fn nested_sequences_sound_the_same() {
    let mut p = project(vec![vec![clip(1, 1, 1, 3, 2), clip(2, 2, 4, 3, 0)]]);
    let before = mix(&p, 0.0, 8.0, 512);
    edit::apply(&mut p, Op::Nest { ids: vec![1, 2], name: "Bloc".into() }).unwrap();
    let after = mix(&p, 0.0, 8.0, 512);
    let worst = before.iter().zip(&after).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "{worst}");
}
