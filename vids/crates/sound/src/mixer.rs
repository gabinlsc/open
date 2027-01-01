//! Le mélange d'une séquence. Il avance par petits pas fixes, alignés sur le temps : le résultat ne dépend pas de la
//! taille des blocs demandés, ni du chemin (aperçu ou export).

use std::collections::HashMap;
use std::sync::Arc;

use openvids_core::plan::Side;
use openvids_core::{Bus, Channels, Clip, Content, Effect, Id, Project, Role, Sequence, Time, Track};

use crate::db;
use crate::dsp::{Fx, latency};
use crate::read::{Sounds, Window};

/// Pas de calcul, en échantillons : les réglages animés suivent une ligne droite d'un pas à l'autre.
const STEP: i64 = 64;
/// Fondu imperceptible aux coupes, pour qu'elles ne claquent pas.
const DECLICK: Time = Time::millis(2);
/// La musique s'éteint en douceur avec le film.
const OUTRO: Time = Time::millis(1800);
const DEPTH: u32 = 8;

/// Crête par voie, de 0 à 1 et plus.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Level(pub f32, pub f32);

#[derive(Debug, Clone, Default)]
pub struct Levels {
    pub tracks: Vec<(Id, Level)>,
    pub master: Level,
}

/// Où se trouve un effet : la même séquence imbriquée deux fois garde deux états distincts.
type Path = (u64, Id);

#[derive(Default)]
struct State {
    fx: HashMap<Path, Fx>,
    stretch: HashMap<Path, Stretch>,
    duck: HashMap<Path, f64>,
    window: Window,
    levels: HashMap<Id, Level>,
}

pub struct Mixer {
    project: Arc<Project>,
    sequence: Id,
    rate: u32,
    /// Prochain échantillon à rendre.
    at: i64,
    ready: Vec<f32>,
    state: State,
    fresh: bool,
    master: Level,
}

struct Ctx<'a> {
    p: &'a Project,
    src: &'a dyn Sounds,
    rate: u32,
}

impl Mixer {
    pub fn new(project: Arc<Project>, sequence: Id, rate: u32, at: i64) -> Mixer {
        Mixer {
            project,
            sequence,
            rate,
            at,
            ready: Vec::new(),
            state: State::default(),
            fresh: true,
            master: Level::default(),
        }
    }

    pub fn position(&self) -> i64 {
        self.at
    }

    pub fn seek(&mut self, at: i64) {
        if at != self.at {
            self.at = at;
            self.ready.clear();
            self.state = State::default();
            self.fresh = true;
        }
    }

    /// Change le montage en cours de route : la suite l'applique, sans coupure.
    pub fn set_project(&mut self, project: Arc<Project>, sequence: Id) {
        if sequence != self.sequence {
            self.state = State::default();
            self.fresh = true;
        }
        self.project = project;
        self.sequence = sequence;
        // Ce qui était prêt d'avance vaut moins d'un pas : on le garde.
    }

    /// Rend la suite dans `out`, en stéréo entrelacée.
    pub fn render(&mut self, out: &mut [f32], src: &dyn Sounds) {
        let project = self.project.clone();
        let Some(s) = project.sequence(self.sequence) else {
            out.fill(0.0);
            self.at += (out.len() / 2) as i64;
            return;
        };
        let ctx = Ctx { p: &project, src, rate: self.rate };
        self.state.levels.clear();
        self.master = Level::default();
        let master = chain_latency(&s.master, self.rate);
        if self.fresh {
            self.fresh = false;
            // Les effets qui voient venir ont besoin d'un peu de passé avant le premier son rendu.
            let run_up = (warm(&project, s, self.rate) + STEP - 1).div_euclid(STEP) * STEP;
            let first = self.at.div_euclid(STEP) * STEP;
            let mut t = first - run_up;
            while t < first {
                step(&ctx, s, t, master, &mut self.state);
                t += STEP;
            }
            self.state.levels.clear();
            let b = step(&ctx, s, first, master, &mut self.state);
            let skip = ((self.at - first) * 2) as usize;
            self.ready = b.get(skip..).unwrap_or(&[]).to_vec();
        }
        let mut done = 0;
        while done < out.len() {
            if self.ready.is_empty() {
                let t = self.at + (done / 2) as i64;
                self.ready = step(&ctx, s, t, master, &mut self.state);
            }
            let n = self.ready.len().min(out.len() - done);
            if let (Some(d), Some(r)) = (out.get_mut(done..done + n), self.ready.get(..n)) {
                d.copy_from_slice(r);
            }
            self.ready.drain(..n);
            done += n;
        }
        self.at += (out.len() / 2) as i64;
        self.master = peak(out);
    }

    /// Crêtes du dernier bloc rendu.
    pub fn levels(&self) -> Levels {
        Levels { tracks: self.state.levels.iter().map(|(k, v)| (*k, *v)).collect(), master: self.master }
    }
}

fn peak(b: &[f32]) -> Level {
    b.chunks_exact(2).fold(Level::default(), |m, s| match s {
        &[l, r] => Level(m.0.max(l.abs()), m.1.max(r.abs())),
        _ => m,
    })
}

fn effects_latency(list: &[Effect], rate: u32) -> i64 {
    list.iter().map(|e| latency(e, rate)).sum()
}

fn chain_latency(b: &Bus, rate: u32) -> i64 {
    effects_latency(&b.effects, rate)
}

/// Élan nécessaire avant le premier échantillon.
fn warm(p: &Project, s: &Sequence, rate: u32) -> i64 {
    let tracks = s.audio.iter().map(|t| {
        chain_latency(&t.bus, rate) + t.clips.iter().map(|c| effects_latency(&c.effects, rate)).max().unwrap_or(0)
    });
    let any = |list: &[Effect]| list.iter().any(|e| !e.disabled);
    let busy = any(&s.master.effects)
        || s.audio.iter().any(|t| t.duck > 0.0 || any(&t.bus.effects) || t.clips.iter().any(|c| any(&c.effects)))
        || s.clips().any(|c| c.nested().and_then(|n| p.sequence(n)).is_some());
    // Un compresseur ou une musique qui baisse mettent une fraction de seconde à trouver leur place.
    chain_latency(&s.master, rate) + tracks.max().unwrap_or(0) + if busy { i64::from(rate) / 4 } else { 0 }
}

/// Un pas de la séquence principale, traitement final compris.
fn step(ctx: &Ctx, s: &Sequence, t: i64, master: i64, st: &mut State) -> Vec<f32> {
    let mut mix = tracks(ctx, s, t + master, None, 0, 0, st);
    bus(ctx, &s.master, t + master, 0, st, &mut mix);
    mix
}

fn time(ctx: &Ctx, n: i64) -> Time {
    Time::from_samples(n, ctx.rate)
}

/// Effets, volume et panoramique d'une piste ou de la sortie.
fn bus(ctx: &Ctx, b: &Bus, t: i64, path: u64, st: &mut State, buf: &mut [f32]) {
    run_effects(ctx, &b.effects, time(ctx, t), path, st, buf);
    let (a, z) = (time(ctx, t), time(ctx, t + STEP));
    apply_gain(buf, (b.gain.at(a), b.gain.at(z)), (b.pan.at(a), b.pan.at(z)));
}

fn run_effects(ctx: &Ctx, list: &[Effect], u: Time, path: u64, st: &mut State, buf: &mut [f32]) {
    for e in list.iter().filter(|e| !e.disabled) {
        let slot = st.fx.entry((path, e.id));
        let fx = match slot {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match Fx::new(&e.kind) {
                Some(f) => v.insert(f),
                None => continue,
            },
        };
        fx.run(e, u, ctx.rate, buf);
    }
}

/// Volume en décibels et panoramique, d'un bout à l'autre du pas. Au centre et à 0 dB, rien n'est touché.
fn apply_gain(buf: &mut [f32], gain: (f64, f64), pan: (f64, f64)) {
    if gain == (0.0, 0.0) && pan == (0.0, 0.0) {
        return;
    }
    // Balance : le côté opposé s'efface, l'autre ne monte pas.
    let sides = |g: f64, p: f64| {
        let g = if g <= -60.0 { 0.0 } else { db(g.min(24.0)) };
        let p = p.clamp(-1.0, 1.0);
        ((g * (1.0 - p.max(0.0))) as f32, (g * (1.0 + p.min(0.0))) as f32)
    };
    let (a, b) = (sides(gain.0, pan.0), sides(gain.1, pan.1));
    ramp(buf, a, b);
}

fn ramp(buf: &mut [f32], a: (f32, f32), b: (f32, f32)) {
    let n = (buf.len() / 2).max(1) as f32;
    for (i, s) in buf.chunks_exact_mut(2).enumerate() {
        let k = i as f32 / n;
        if let [l, r] = s {
            *l *= a.0 + (b.0 - a.0) * k;
            *r *= a.1 + (b.1 - a.1) * k;
        }
    }
}

/// Somme des pistes audio à l'échantillon `t`. `angle` : une seule, celle de cette caméra.
fn tracks(ctx: &Ctx, s: &Sequence, t: i64, angle: Option<u32>, path: u64, depth: u32, st: &mut State) -> Vec<f32> {
    let len = STEP as usize * 2;
    let mut mix = vec![0.0; len];
    if depth > DEPTH {
        return mix;
    }
    let heard = |i: usize, t: &Track| match angle {
        // En multicaméra, le son vient de la piste choisie comme son principal.
        Some(_) => s.audible(t) || (i == 0 && s.audio.iter().all(|t| t.muted)),
        None => s.audible(t),
    };
    let voices = s.audio.iter().any(|t| t.role == Role::Voice);
    let mut key = vec![0.0f32; len];
    let ducking = s.audio.iter().any(|t| t.role == Role::Music && t.duck > 0.0);
    // La musique en dernier : elle a besoin d'entendre les autres.
    for music in [false, true] {
        for (i, track) in s.audio.iter().enumerate() {
            if (track.role == Role::Music) != music || !heard(i, track) {
                continue;
            }
            let id = path.wrapping_mul(1_000_003).wrapping_add(u64::from(track.id));
            let lead = chain_latency(&track.bus, ctx.rate);
            let Some(mut b) = clips(ctx, s, track, t + lead, id, depth, st) else {
                if depth == 0 {
                    st.levels.entry(track.id).or_default();
                }
                if track.bus.effects.iter().any(|e| !e.disabled) {
                    // Un effet a encore quelque chose à rendre après la fin du son.
                    let mut b = vec![0.0; len];
                    bus(ctx, &track.bus, t + lead, id, st, &mut b);
                    mix.iter_mut().zip(&b).for_each(|(m, v)| *m += v);
                }
                if music && track.duck > 0.0 {
                    duck(ctx, track, &key, id, st);
                }
                continue;
            };
            bus(ctx, &track.bus, t + lead, id, st, &mut b);
            if music {
                if track.duck > 0.0 {
                    let (a, z) = duck(ctx, track, &key, id, st);
                    ramp(&mut b, (a, a), (z, z));
                }
                outro(ctx, s, t, &mut b);
            } else if ducking && (track.role == Role::Voice || !voices) {
                key.iter_mut().zip(&b).for_each(|(k, v)| *k += v);
            }
            if depth == 0 {
                let (l, new) = (st.levels.entry(track.id).or_default(), peak(&b));
                *l = Level(l.0.max(new.0), l.1.max(new.1));
            }
            mix.iter_mut().zip(&b).for_each(|(m, v)| *m += v);
        }
    }
    mix
}

/// Baisse la musique tant que quelqu'un parle. Rend le gain au début et à la fin du pas.
fn duck(ctx: &Ctx, track: &Track, key: &[f32], id: u64, st: &mut State) -> (f32, f32) {
    let loud = key.iter().fold(0f32, |m, v| m.max(v.abs())) > 0.018;
    // L'état : de 0 (musique entière) à 1 (baissée), avec une seconde de patience entre deux mots.
    let hold = st.duck.entry((id, 0)).or_insert(0.0);
    let dt = STEP as f64 / f64::from(ctx.rate);
    *hold = if loud { 0.7 } else { (*hold - dt).max(0.0) };
    let want = if *hold > 0.0 { 1.0 } else { 0.0 };
    let depth = st.duck.entry((id, 1)).or_insert(0.0);
    let before = *depth;
    let speed = if want > before { 0.12 } else { 0.5 };
    *depth += (want - before) * (1.0 - (-dt / speed).exp());
    (db(-track.duck * before) as f32, db(-track.duck * *depth) as f32)
}

/// La musique plus longue que le film se termine avec lui.
fn outro(ctx: &Ctx, s: &Sequence, t: i64, buf: &mut [f32]) {
    let end = s.duration();
    let rest = s.tracks().any(|t| t.role != Role::Music && !t.clips.is_empty());
    let g = |n: i64| {
        let left = end - time(ctx, n);
        if left >= OUTRO { 1.0 } else { (left.0.max(0) as f64 / OUTRO.0 as f64).powi(2) as f32 }
    };
    let (a, z) = (g(t), g(t + STEP));
    if rest && z < 1.0 {
        ramp(buf, (a, a), (z, z));
    }
}

/// Ce que jouent les clips d'une piste pendant ce pas. `None` : rien.
fn clips(ctx: &Ctx, s: &Sequence, track: &Track, t: i64, path: u64, depth: u32, st: &mut State) -> Option<Vec<f32>> {
    let mut mix: Option<Vec<f32>> = None;
    let from = track.clips.partition_point(|c| c.end() + Time::secs(30) < time(ctx, t));
    for i in from..track.clips.len() {
        let Some(c) = track.clips.get(i) else { break };
        if c.disabled {
            continue;
        }
        let (side_in, side_out) = (track.side_in(i), track.side_out(i));
        // Un fondu enchaîné fait commencer le clip avant sa coupe et finir après.
        let begin = side_in.map_or(c.start, |s| s.a);
        let end = side_out.map_or(c.end(), |s| s.b);
        let lead = effects_latency(&c.effects, ctx.rate);
        let at = t + lead;
        if begin > time(ctx, t + STEP) {
            // Trop tôt, et les suivants encore plus.
            break;
        }
        // Pendant `lead` échantillons après la fin, l'effet rend ce qu'il retient : on l'alimente en silence.
        if end <= time(ctx, t) {
            continue;
        }
        let mut b = source(ctx, s, c, at, path, depth, st);
        // Les fondus suivent le son, pas l'avance prise par les effets : ils s'appliquent après.
        run_effects(ctx, &c.effects, c.local(time(ctx, at)), path, st, &mut b);
        let g = |n: i64| {
            let x = time(ctx, n);
            fade(c, x)
                * edge(side_in, x, true)
                * edge(side_out, x, false)
                * click(ctx.p, track, i, x, side_in, side_out)
        };
        let (a, z) = (g(t), g(t + STEP));
        let (ua, uz) = (c.local(time(ctx, t)), c.local(time(ctx, t + STEP)));
        apply_gain(&mut b, (c.sound.gain.at(ua), c.sound.gain.at(uz)), (c.sound.pan.at(ua), c.sound.pan.at(uz)));
        // Le pas peut contenir le début ou la fin du clip, à l'échantillon près.
        let n = |x: Time| (x + Time(1)).samples(ctx.rate);
        let (first, last) = (n(begin), n(end));
        if a != 1.0 || z != 1.0 || first > t || last < t + STEP {
            for (k, s) in b.chunks_exact_mut(2).enumerate() {
                let n = t + k as i64;
                let v = if n < first || n >= last {
                    0.0
                } else if first > t || last < t + STEP {
                    g(n)
                } else {
                    a + (z - a) * k as f64 / STEP as f64
                };
                s.iter_mut().for_each(|x| *x *= v as f32);
            }
        }
        match &mut mix {
            Some(m) => m.iter_mut().zip(&b).for_each(|(m, v)| *m += v),
            None => mix = Some(b),
        }
    }
    mix
}

/// Fondus réglés sur le clip : courbe douce, sans marche.
fn fade(c: &Clip, t: Time) -> f64 {
    let part = |d: Time, len: Time| {
        if len <= Time::ZERO { 1.0 } else { (d.0 as f64 / len.0 as f64).clamp(0.0, 1.0) }
    };
    let curve = |x: f64| (x * std::f64::consts::FRAC_PI_2).sin().powi(2);
    curve(part(t - c.start, c.sound.fade_in)) * curve(part(c.end() - t, c.sound.fade_out))
}

/// Transition à un bord. À puissance constante : le niveau perçu ne creuse pas au milieu.
fn edge(side: Option<Side<'_>>, t: Time, start: bool) -> f64 {
    let Some(s) = side else { return 1.0 };
    let x = ((t - s.a).0 as f64 / (s.b - s.a).0.max(1) as f64).clamp(0.0, 1.0);
    let x = if start { x } else { 1.0 - x };
    if s.kind == "linear" || !s.joined { x } else { (x * std::f64::consts::FRAC_PI_2).sin() }
}

/// Deux millisecondes de fondu à une coupe franche, sauf si le son continue de l'autre côté.
fn click(p: &Project, track: &Track, i: usize, t: Time, side_in: Option<Side<'_>>, side_out: Option<Side<'_>>) -> f64 {
    let Some(c) = track.clips.get(i) else { return 1.0 };
    let follows = |a: &Clip, b: &Clip| {
        a.end() == b.start
            && a.content == b.content
            && a.speed == b.speed
            && !a.speed.reversed
            && !b.disabled
            && !a.disabled
            && (a.source_in + a.source_len() - b.source_in).abs() < Time::millis(1)
    };
    let mut g = 1.0;
    let near = |d: Time| (d.0 as f64 / DECLICK.0 as f64).clamp(0.0, 1.0);
    if side_in.is_none() && t < c.start + DECLICK {
        let joined = i.checked_sub(1).and_then(|j| track.clips.get(j)).is_some_and(|p| follows(p, c));
        if !joined && (c.source_in > Time::ZERO || c.speed.reversed) {
            g *= near(t - c.start);
        }
    }
    if side_out.is_none() && t > c.end() - DECLICK {
        // Jouée jusqu'au bout, une source se termine d'elle-même.
        let whole = p.source_duration(&c.content).is_some_and(|l| c.source_in + c.source_len() >= l);
        if !whole && !track.clips.get(i + 1).is_some_and(|n| follows(c, n)) {
            g *= near(c.end() - t);
        }
    }
    g
}

/// Le son brut d'un clip pendant ce pas, à la bonne vitesse.
fn source(ctx: &Ctx, s: &Sequence, c: &Clip, t: i64, path: u64, depth: u32, st: &mut State) -> Vec<f32> {
    let _ = s;
    let mut out = vec![0.0; STEP as usize * 2];
    if c.speed.frozen {
        return out;
    }
    let id = path.wrapping_mul(1_000_003).wrapping_add(u64::from(c.id));
    match &c.content {
        Content::Media { media } => {
            let Some(rate) = ctx.src.rate(*media) else { return out };
            let mut read =
                |from: f64, to: f64, out: &mut [f32], w: &mut Window| w.sweep(ctx.src, *media, from, to, out);
            sound_of(ctx, c, t, rate, (id, c.id), st, &mut out, &mut read);
        }
        Content::Sequence { sequence } | Content::Angle { sequence, .. } => {
            let Some(inner) = ctx.p.sequence(*sequence) else { return out };
            let angle = if let Content::Angle { angle, .. } = c.content { Some(angle) } else { None };
            if c.speed.is_normal() {
                // Même vitesse : on calcule les pas de la séquence imbriquée, puis on les recolle.
                let shift = ((c.source_in - c.start) + Time(1)).samples(ctx.rate);
                let from = t + shift;
                let first = from.div_euclid(STEP) * STEP;
                let mut all = tracks(ctx, inner, first, angle, id, depth + 1, st);
                bus(ctx, &inner.master, first, id, st, &mut all);
                if first != from {
                    // Le pas suivant sera recalculé au tour d'après : les états des effets avancent donc deux fois. On
                    // garde un jeu d'états séparé pour cette moitié.
                    let mut more = tracks(ctx, inner, first + STEP, angle, id ^ 0x5555, depth + 1, st);
                    bus(ctx, &inner.master, first + STEP, id ^ 0x5555, st, &mut more);
                    all.extend(more);
                }
                let skip = (from - first) as usize * 2;
                if let Some(part) = all.get(skip..skip + out.len()) {
                    out.copy_from_slice(part);
                }
            } else {
                let nested = Nested { ctx, inner, angle, id, depth };
                let mut read = |from: f64, to: f64, out: &mut [f32], w: &mut Window| w.sweep(&nested, 0, from, to, out);
                sound_of(ctx, c, t, ctx.rate, (id, c.id), st, &mut out, &mut read);
            }
        }
        _ => {}
    }
    for s in out.chunks_exact_mut(2) {
        if let [l, r] = s {
            match c.sound.channels {
                Channels::Stereo => {}
                Channels::Left => *r = *l,
                Channels::Right => *l = *r,
                Channels::Mono => {
                    let m = (*l + *r) * 0.5;
                    (*l, *r) = (m, m);
                }
            }
        }
    }
    out
}

/// Séquence imbriquée lue comme un fichier, pour en changer la vitesse.
struct Nested<'a> {
    ctx: &'a Ctx<'a>,
    inner: &'a Sequence,
    angle: Option<u32>,
    id: u64,
    depth: u32,
}

impl Sounds for Nested<'_> {
    fn rate(&self, _: Id) -> Option<u32> {
        Some(self.ctx.rate)
    }
    fn chunk(&self, _: Id, k: i64) -> Option<Arc<Vec<f32>>> {
        // Rarement employé, et sans état d'un bloc à l'autre : lent mais juste.
        let mut st = State::default();
        let first = k * crate::CHUNK as i64;
        let steps = crate::CHUNK as i64 / STEP;
        let all = (0..steps)
            .flat_map(|i| tracks(self.ctx, self.inner, first + i * STEP, self.angle, self.id, self.depth + 1, &mut st));
        Some(Arc::new(all.collect()))
    }
}

type Reader<'a> = dyn FnMut(f64, f64, &mut [f32], &mut Window) + 'a;

fn sound_of(ctx: &Ctx, c: &Clip, t: i64, rate: u32, key: Path, st: &mut State, out: &mut [f32], read: &mut Reader<'_>) {
    let position = |n: i64| source_position(ctx, c, n, rate);
    let normal = c.speed.is_normal();
    if normal && rate == ctx.rate {
        // Décalage constant sur tout le clip, arrondi à l'échantillon : copie à l'identique.
        let shift = ((c.source_in - c.start).0 as f64 * f64::from(rate) / Time::secs(1).0 as f64).round();
        read(t as f64 + shift, (t + STEP) as f64 + shift, out, &mut st.window);
        return;
    }
    if normal || !c.sound.keep_pitch {
        read(position(t), position(t + STEP), out, &mut st.window);
        return;
    }
    let mut stretch = st.stretch.remove(&key).unwrap_or_default();
    stretch.read(ctx, c, t, rate, out, read, &mut st.window);
    st.stretch.insert(key, stretch);
}

/// Position dans le média, en échantillons du média.
fn source_position(ctx: &Ctx, c: &Clip, n: i64, rate: u32) -> f64 {
    c.source_at(time(ctx, n)).0 as f64 * f64::from(rate) / Time::secs(1).0 as f64
}

/// Changer la vitesse sans changer la hauteur : des grains de 40 ms, recollés là où les ondes se ressemblent le plus.
#[derive(Default)]
struct Stretch {
    /// Rang du dernier grain et position de sa source.
    grain: Option<(i64, f64)>,
    /// Deux grains qui se recouvrent.
    a: Vec<f32>,
    b: Vec<f32>,
}

impl Stretch {
    fn read(&mut self, ctx: &Ctx, c: &Clip, t: i64, rate: u32, out: &mut [f32], read: &mut Reader<'_>, w: &mut Window) {
        let hop = (i64::from(ctx.rate) / 50 / STEP).max(1) * STEP;
        let len = hop as usize * 2;
        let ratio = f64::from(rate) / f64::from(ctx.rate);
        let k = t.div_euclid(hop);
        let dir = if c.speed.reversed { -1.0 } else { 1.0 };
        let mut grain = |from: f64| {
            let mut g = vec![0.0; len * 2];
            read(from, from + dir * ratio * (hop * 2) as f64, &mut g, w);
            g
        };
        if self.grain.map(|g| g.0) != Some(k) {
            let next = match self.grain {
                Some((g, _)) if g + 1 == k => None,
                _ => Some(()),
            };
            if next.is_some() {
                let from = source_position(ctx, c, k * hop, rate);
                self.a = grain(from - dir * ratio * hop as f64);
                self.b = grain(from);
                self.grain = Some((k, from));
            } else if let Some((_, last)) = self.grain {
                // La suite naturelle du grain précédent, et la place où il faudrait être.
                self.a = std::mem::take(&mut self.b);
                let tail = self.a.get(len..).unwrap_or(&[]).to_vec();
                let ideal = source_position(ctx, c, k * hop, rate);
                let reach = i64::from(rate) / 100;
                let wide = {
                    let n = ((hop + reach * 2) * 2) as usize;
                    let mut b = vec![0.0; n];
                    let start = ideal - dir * ratio * reach as f64;
                    read(start, start + dir * ratio * (n / 2) as f64, &mut b, w);
                    b
                };
                let mut best = (f32::MIN, 0i64);
                for shift in (0..=reach * 2).step_by(4) {
                    let part = wide.get(shift as usize * 2..).unwrap_or(&[]);
                    let (mut dot, mut power) = (0f32, 1e-6f32);
                    for (x, y) in part.iter().step_by(6).zip(tail.iter().step_by(6)) {
                        dot += x * y;
                        power += x * x;
                    }
                    let score = dot / power.sqrt();
                    if score > best.0 {
                        best = (score, shift);
                    }
                }
                let _ = last;
                let from = ideal + dir * ratio * (best.1 - reach) as f64;
                let mut g = vec![0.0; len * 2];
                read(from, from + dir * ratio * (hop * 2) as f64, &mut g, w);
                self.b = g;
                self.grain = Some((k, from));
            }
        }
        let off = (t - k * hop) as usize;
        for (i, s) in out.chunks_exact_mut(2).enumerate() {
            let n = off + i;
            let x = (std::f32::consts::PI * n as f32 / hop as f32).cos() * 0.5 + 0.5;
            for (ch, v) in s.iter_mut().enumerate() {
                let a = self.a.get(len + n * 2 + ch).copied().unwrap_or(0.0);
                let b = self.b.get(n * 2 + ch).copied().unwrap_or(0.0);
                *v = a * x + b * (1.0 - x);
            }
        }
    }
}

#[cfg(test)]
mod tests;
