//! Poser des médias, des titres et des clips copiés dans la séquence.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{Bench, Copied, Done, EditError, Result, timeline};
use crate::lane::Relink;
use crate::model::*;
use crate::time::{FrameRate, Time};

/// Durée d'une image, d'un titre ou d'une forme posés sans précision.
pub const STILL: Time = Time::secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Mode {
    /// Pousse la suite.
    Insert,
    /// Remplace ce qui est dessous.
    #[default]
    Overwrite,
    /// À la suite du dernier plan.
    Append,
    /// Par-dessus : sur la première piste libre, sans rien toucher.
    Above,
    /// Sur la piste de musique, du début.
    Music,
}

/// Montage à trois ou quatre points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Ends {
    /// Fin voulue dans la séquence : la source s'arrête là.
    #[serde(default)]
    pub until: Option<Time>,
    /// Le point commun est la fin, pas le début : on recule depuis elle.
    #[serde(default)]
    pub back: bool,
    /// Quatre points : la vitesse change pour tout faire tenir.
    #[serde(default)]
    pub fit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Source {
    pub content: Content,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub from: Option<Time>,
    #[serde(default)]
    pub to: Option<Time>,
    #[serde(default)]
    pub duration: Option<Time>,
    #[serde(default)]
    pub no_video: bool,
    #[serde(default)]
    pub no_audio: bool,
}

/// Ce que contient une source : nom, image, son, longueur.
fn describe(p: &Project, content: &Content) -> Result<(String, bool, bool, Option<Time>)> {
    Ok(match content {
        Content::Media { media } => {
            let m = p.media(*media).ok_or(EditError::Missing)?;
            (m.name.clone(), m.kind != MediaKind::Audio, m.audio.is_some(), p.source_duration(content))
        }
        Content::Sequence { sequence } | Content::Angle { sequence, .. } => {
            let s = p.sequence(*sequence).ok_or(EditError::Missing)?;
            if p.nests(*sequence, p.active) {
                return Err(EditError::Loop);
            }
            (
                s.name.clone(),
                true,
                s.audio.iter().any(|t| !t.clips.is_empty()) || nested_sound(p, s, 0),
                Some(s.duration()),
            )
        }
        Content::Title { title } => (first_line(&title.text), true, false, None),
        Content::Shape { .. } => ("Forme".into(), true, false, None),
        Content::Solid { .. } => ("Couleur".into(), true, false, None),
        Content::Adjustment => ("Calque de réglage".into(), true, false, None),
    })
}

fn nested_sound(p: &Project, s: &Sequence, depth: u32) -> bool {
    depth < 16
        && s.clips()
            .filter_map(|c| p.sequence(c.nested()?))
            .any(|n| n.audio.iter().any(|t| !t.clips.is_empty()) || nested_sound(p, n, depth + 1))
}

pub(super) fn first_line(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Titre").trim();
    line.chars().take(60).collect()
}

/// Le premier média posé donne son format à une séquence qui n'en a pas encore.
fn adopt(b: &mut Bench, sources: &[Source]) {
    if !b.seq.auto {
        return;
    }
    let videos = || {
        sources.iter().filter(|s| !s.no_video).filter_map(|s| match s.content {
            Content::Media { media } => b.project.media(media),
            _ => None,
        })
    };
    // Des caméras ou une séquence toute faite : même taille, même cadence.
    let nested = sources.iter().filter(|s| !s.no_video).find_map(|s| match s.content {
        Content::Sequence { sequence } | Content::Angle { sequence, .. } => b.project.sequence(sequence).cloned(),
        _ => None,
    });
    if let Some(n) = nested {
        (b.seq.width, b.seq.height) = (n.width, n.height);
        super::sequence::retime(&mut b.seq, n.rate);
        b.seq.auto = false;
        return;
    }
    if let Some(v) = videos().filter(|m| m.kind == MediaKind::Video).find_map(|m| m.video.clone()) {
        let (w, h) = (v.width.clamp(16, 8192), v.height.clamp(16, 8192));
        (b.seq.width, b.seq.height) = (w + w % 2, h + h % 2);
        let mut rate = v.rate.normalized();
        // Un ralenti de téléphone à 120 ou 240 images par seconde se monte à sa cadence de lecture habituelle.
        while rate.as_f64() > 61.0 {
            rate = FrameRate::new(rate.num, rate.den * 2).normalized();
        }
        if v.variable && rate.den == 1 && ![24, 25, 30, 50, 60].contains(&rate.num) {
            rate = FrameRate::new(if rate.as_f64() > 40.0 { 60 } else { 30 }, 1);
        }
        super::sequence::retime(&mut b.seq, rate);
        b.seq.auto = false;
    } else if b.seq.is_empty() {
        // Des photos : le cadre prend leur sens, sans prendre leur taille.
        if let Some(v) = videos().find_map(|m| m.video.clone()) {
            let tall = v.height > v.width;
            (b.seq.width, b.seq.height) = if tall { (1080, 1920) } else { (1920, 1080) };
        }
    }
}

pub(super) fn place(
    b: &mut Bench,
    sources: Vec<Source>,
    at: Time,
    mode: Mode,
    video: Option<Id>,
    audio: Option<Id>,
    ends: Ends,
) -> Result<Done> {
    if sources.is_empty() {
        return Err(EditError::Nothing);
    }
    adopt(b, &sources);
    let rate = b.seq.rate;
    let mut clips: Vec<(Option<Clip>, Option<Clip>)> = Vec::new();
    let mut length = Time::ZERO;
    let one = sources.len() == 1;
    for s in sources {
        let (name, has_video, has_audio, len) = describe(b.project, &s.content)?;
        let (has_video, has_audio) = (has_video && !s.no_video, has_audio && !s.no_audio);
        let from = s.from.unwrap_or_default().max(Time::ZERO);
        let to = match (s.to, len) {
            (Some(t), Some(l)) => t.min(l),
            (Some(t), None) => t,
            (None, Some(l)) => l,
            (None, None) => from + s.duration.unwrap_or(STILL),
        };
        let mut source_in = from;
        let mut wanted = to - from;
        let mut speed = Speed::default();
        if let (true, Some(until)) = (one, ends.until) {
            let hole = rate.snap(until) - rate.snap(at);
            if ends.fit && len.is_some() && hole > Time::ZERO {
                (speed.num, speed.den) = timeline::reduce(wanted.0.into(), hole.0.into());
                wanted = hole;
            } else if hole > Time::ZERO && (hole < wanted || len.is_none()) {
                if ends.back {
                    source_in += wanted - hole;
                }
                wanted = hole;
            }
        }
        // La dernière image d'une vidéo est souvent un peu courte : on ne garde que des images entières.
        let mut duration = rate.floor(wanted);
        if duration.is_zero() {
            duration = rate.frame();
        }
        let base = Clip {
            name: s.name.unwrap_or(name),
            start: length,
            duration,
            content: s.content,
            source_in,
            speed,
            ..Clip::default()
        };
        length += duration;
        let link = (has_video && has_audio).then(|| b.new_id());
        let mut make = |on: bool| {
            on.then(|| {
                let id = b.new_id();
                Clip { id, link, ..base.clone() }
            })
        };
        let pair = (make(has_video), make(has_audio));
        if pair.0.is_none() && pair.1.is_none() {
            return Err(EditError::Nothing);
        }
        clips.push(pair);
    }

    let any = |video: bool| clips.iter().any(|c| if video { c.0.is_some() } else { c.1.is_some() });
    let (has_video, has_audio) = (any(true), any(false));
    let index = |b: &Bench, video: bool, id: Option<Id>| {
        let tracks = if video { &b.seq.video } else { &b.seq.audio };
        id.and_then(|id| tracks.iter().position(|t| t.id == id))
    };
    let mut at = rate.snap(at.max(Time::ZERO));
    if ends.back && ends.until.is_some() {
        if let Some(until) = ends.until {
            at = rate.snap(until) - length;
        }
        at = at.max(Time::ZERO);
    }

    let (v, a) = match mode {
        Mode::Append => {
            let v = index(b, true, video).unwrap_or(0);
            let a = index(b, false, audio).unwrap_or(0);
            let end = |on: bool, t: Option<&std::sync::Arc<Track>>| if on { t.map(|t| t.end()) } else { None };
            at = end(has_video, b.seq.video.get(v)).max(end(has_audio, b.seq.audio.get(a))).unwrap_or_default();
            (v, a)
        }
        Mode::Above => {
            let v = free(b, true, index(b, true, video).unwrap_or(1), at, length, has_video);
            let a = free(b, false, index(b, false, audio).unwrap_or(1), at, length, has_audio);
            (v, a)
        }
        Mode::Music => {
            let a = music(b, at, length);
            (0, a)
        }
        _ => (index(b, true, video).unwrap_or(0), index(b, false, audio).unwrap_or(0)),
    };
    for (on, video, i) in [(has_video, true, v), (has_audio, false, a)] {
        if on {
            match b.track(video, i) {
                Some(t) if t.locked => return Err(EditError::Locked),
                Some(_) => {}
                None => return Err(EditError::Missing),
            }
        }
    }
    if mode == Mode::Insert {
        let targets: Vec<(bool, usize)> =
            [(has_video, (true, v)), (has_audio, (false, a))].into_iter().filter(|t| t.0).map(|t| t.1).collect();
        timeline::open(b, at, length, &targets);
    }
    let mut relink = Relink::default();
    let mut next = b.next;
    let mut select = Vec::new();
    for (video, i, on) in [(true, v, has_video), (false, a, has_audio)] {
        let Some(track) = on.then(|| b.track_mut(video, i)).flatten() else { continue };
        if mode != Mode::Insert {
            track.carve(at, at + length, &mut relink, &mut next);
        }
        for pair in &mut clips {
            if let Some(mut c) = if video { pair.0.take() } else { pair.1.take() } {
                c.start += at;
                select.push(c.id);
                track.put(c);
            }
        }
    }
    b.next = next;
    Ok(Done { select: Some(select), go: Some(at) })
}

/// Première piste, à partir de `from`, déverrouillée et libre à cet endroit. Il s'en crée une s'il le faut.
fn free(b: &mut Bench, video: bool, from: usize, at: Time, len: Time, needed: bool) -> usize {
    let tracks = if video { &b.seq.video } else { &b.seq.audio };
    let found = (from..tracks.len())
        .find(|&i| tracks.get(i).is_some_and(|t| !t.locked && t.role != Role::Music && t.is_free(at, at + len)));
    match found {
        Some(i) => i,
        None if !needed => 0,
        None => super::sequence::push_track(b, video),
    }
}

/// Piste de musique : celle qui existe si elle a de la place, sinon une piste vide, sinon une nouvelle.
fn music(b: &mut Bench, at: Time, len: Time) -> usize {
    let ok = |t: &Track| !t.locked && t.is_free(at, at + len);
    let i = b
        .seq
        .audio
        .iter()
        .position(|t| t.role == Role::Music && ok(t))
        .or_else(|| {
            (1..b.seq.audio.len()).rev().find(|&i| b.seq.audio.get(i).is_some_and(|t| ok(t) && t.clips.is_empty()))
        })
        .unwrap_or_else(|| super::sequence::push_track(b, false));
    if let Some(t) = b.track_mut(false, i) {
        if t.role != Role::Music {
            t.role = Role::Music;
            t.duck = 12.0;
        }
    }
    i
}

pub(super) fn paste(b: &mut Bench, clips: Vec<Copied>, at: Time, insert: bool) -> Result<Done> {
    let at = b.seq.rate.snap(at.max(Time::ZERO));
    let first = clips.iter().map(|c| c.clip.start).min().ok_or(EditError::Nothing)?;
    let last = clips.iter().map(|c| c.clip.end()).max().ok_or(EditError::Nothing)?;
    for c in &clips {
        // Le média a pu être retiré depuis, ou la séquence contenir celle-ci.
        describe(b.project, &c.clip.content)?;
        let tracks = if c.video { b.seq.video.len() } else { b.seq.audio.len() };
        for _ in tracks..=(c.track as usize).min(99) {
            super::sequence::push_track(b, c.video);
        }
    }
    let targets: Vec<(bool, usize)> = clips.iter().map(|c| (c.video, c.track as usize)).collect();
    if targets.iter().any(|&(v, i)| b.track(v, i).is_none_or(|t| t.locked)) {
        return Err(EditError::Locked);
    }
    if insert {
        timeline::open(b, at, last - first, &targets);
    }
    let mut next = b.next;
    let (mut relink, mut cuts) = (Relink::default(), Relink::default());
    let mut select = Vec::new();
    let rate = b.seq.rate;
    for Copied { video, track, mut clip } in clips {
        relink.fresh(&mut clip, &mut next);
        // Copié depuis une séquence d'une autre cadence : on se recale sur les images.
        let start = rate.snap(clip.start - first + at);
        let end = rate.snap(clip.end() - first + at).max(start + rate.frame());
        (clip.start, clip.duration) = (start, end - start);
        select.push(clip.id);
        if let Some(track) = b.track_mut(video, track as usize) {
            track.carve(start, end, &mut cuts, &mut next);
            track.put(clip);
        }
    }
    b.next = next;
    Ok(Done { select: Some(select), go: Some(at + last - first) })
}
