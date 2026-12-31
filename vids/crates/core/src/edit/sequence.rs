//! Pistes, séquences, imbrication, multicaméra, sous-titres.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{Bench, Done, EditError, Op, Result, timeline};
use crate::model::*;
use crate::time::{FrameRate, Time};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct TrackPatch {
    pub name: Option<String>,
    pub locked: Option<bool>,
    pub muted: Option<bool>,
    pub solo: Option<bool>,
    pub role: Option<Role>,
    pub duck: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct SequencePatch {
    pub name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub rate: Option<FrameRate>,
    pub background: Option<String>,
    pub captions_hidden: Option<bool>,
}

/// Remet deux points dans l'ordre ; un intervalle vide n'existe pas.
pub(super) fn ordered(a: Option<Time>, b: Option<Time>) -> (Option<Time>, Option<Time>) {
    match (a, b) {
        (Some(a), Some(b)) if a > b => (Some(b), Some(a)),
        (Some(a), Some(b)) if a == b => (Some(a), None),
        other => other,
    }
}

pub(super) fn media(p: &mut Project, id: Id, f: impl FnOnce(&mut Media)) -> Result<Done> {
    let m = p.media.iter_mut().find(|m| m.id == id).ok_or(EditError::Missing)?;
    f(Arc::make_mut(m));
    Ok(Done::default())
}

pub(super) fn remove_media(p: &mut Project, ids: &[Id]) -> Result<Done> {
    p.media.retain(|m| !ids.contains(&m.id));
    for s in &mut p.sequences {
        let uses = |c: &Arc<Clip>| c.media().is_some_and(|m| ids.contains(&m));
        if s.clips().any(uses) {
            for t in Arc::make_mut(s).tracks_mut() {
                if t.clips.iter().any(uses) {
                    Arc::make_mut(t).clips.retain(|c| !uses(c));
                }
            }
        }
    }
    Ok(Done::select(vec![]))
}

pub(super) fn add(p: &mut Project, name: &str) -> Result<Done> {
    let id = p.new_id();
    let s = Sequence::new(id, name, &mut p.next_id);
    p.sequences.push(Arc::new(s));
    p.active = id;
    Ok(Done::select(vec![]))
}

pub(super) fn duplicate(p: &mut Project, id: Id) -> Result<Done> {
    let mut s = Sequence::clone(p.sequence(id).ok_or(EditError::Missing)?);
    s.id = p.new_id();
    s.name = format!("{} (copie)", s.name);
    let mut relink = crate::lane::Relink::default();
    for t in s.tracks_mut() {
        let t = Arc::make_mut(t);
        t.id = p.new_id();
        for c in &mut t.clips {
            relink.fresh(Arc::make_mut(c), &mut p.next_id);
        }
    }
    p.active = s.id;
    p.sequences.push(Arc::new(s));
    Ok(Done::select(vec![]))
}

pub(super) fn remove(p: &mut Project, id: Id) -> Result<Done> {
    if p.sequences.len() < 2 {
        return Err(EditError::LastSequence);
    }
    p.sequence(id).ok_or(EditError::Missing)?;
    p.sequences.retain(|s| s.id != id);
    for s in &mut p.sequences {
        if s.clips().any(|c| c.nested() == Some(id)) {
            for t in Arc::make_mut(s).tracks_mut() {
                Arc::make_mut(t).clips.retain(|c| c.nested() != Some(id));
            }
        }
    }
    if p.active == id {
        p.active = p.sequences.last().map(|s| s.id).unwrap_or_default();
    }
    Ok(Done::select(vec![]))
}

/// Change la cadence : chaque coupe rejoint l'image la plus proche.
pub fn retime(s: &mut Sequence, rate: FrameRate) {
    let rate = rate.sane();
    if rate == s.rate {
        return;
    }
    s.rate = rate;
    for t in s.tracks_mut() {
        if t.clips.is_empty() {
            continue;
        }
        let t = Arc::make_mut(t);
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            let (a, z) = (rate.snap(c.start), rate.snap(c.end()));
            (c.start, c.duration) = (a, (z - a).max(rate.frame()));
        }
        t.repair();
    }
    for m in [&mut s.mark_in, &mut s.mark_out] {
        *m = m.map(|t| rate.snap(t));
    }
}

pub(super) fn patch(p: &mut Project, id: Id, patch: SequencePatch) -> Result<Done> {
    let s = p.sequence_mut(id).ok_or(EditError::Missing)?;
    if let Some(n) = patch.name {
        s.name = n;
    }
    let even = |v: u32| v.clamp(16, 8192) / 2 * 2;
    if let Some(w) = patch.width {
        s.width = even(w);
        s.auto = false;
    }
    if let Some(h) = patch.height {
        s.height = even(h);
        s.auto = false;
    }
    if let Some(r) = patch.rate {
        retime(s, r);
        s.auto = false;
    }
    if let Some(c) = patch.background {
        s.background = c;
    }
    if let Some(h) = patch.captions_hidden {
        s.captions.hidden = h;
    }
    Ok(Done::default())
}

/// Remplace des clips par une séquence qui les contient.
pub(super) fn nest(p: &mut Project, ids: &[Id], name: &str) -> Result<Done> {
    let outer = p.active;
    let s = p.active().ok_or(EditError::Missing)?.clone();
    let mut found = Vec::new();
    for (video, tracks) in [(true, &s.video), (false, &s.audio)] {
        for (i, t) in tracks.iter().enumerate() {
            for c in t.clips.iter().filter(|c| ids.contains(&c.id)) {
                if t.locked {
                    return Err(EditError::Locked);
                }
                found.push((video, i, c.clone()));
            }
        }
    }
    let start = found.iter().map(|f| f.2.start).min().ok_or(EditError::Nothing)?;
    let end = found.iter().map(|f| f.2.end()).max().ok_or(EditError::Nothing)?;
    let low = |video| found.iter().filter(|f| f.0 == video).map(|f| f.1).min();
    let (low_v, low_a) = (low(true), low(false));

    let id = p.new_id();
    let mut inner = Sequence {
        width: s.width,
        height: s.height,
        rate: s.rate,
        background: s.background.clone(),
        auto: false,
        ..Sequence::new(id, name, &mut p.next_id)
    };
    for (video, i, c) in &found {
        let i = i - if *video { low_v } else { low_a }.unwrap_or(0);
        let tracks = if *video { &mut inner.video } else { &mut inner.audio };
        while tracks.len() <= i {
            let id = p.next_id;
            p.next_id += 1;
            let name = format!("{}{}", if *video { "V" } else { "A" }, tracks.len() + 1);
            tracks.push(Arc::new(Track::new(id, &name)));
        }
        if let Some(t) = tracks.get_mut(i) {
            let mut c = Clip::clone(c);
            c.start -= start;
            Arc::make_mut(t).put(c);
        }
    }
    p.sequences.push(Arc::new(inner));

    let link = (low_v.is_some() && low_a.is_some()).then(|| p.new_id());
    let mut select = Vec::new();
    let (first, second) = (p.new_id(), p.new_id());
    let mut next = p.next_id;
    let seq = p.sequence_mut(outer).ok_or(EditError::Missing)?;
    for t in seq.tracks_mut() {
        if t.clips.iter().any(|c| ids.contains(&c.id)) {
            Arc::make_mut(t).clips.retain(|c| !ids.contains(&c.id));
        }
    }
    for (video, low, clip_id) in [(true, low_v, first), (false, low_a, second)] {
        let Some(low) = low else { continue };
        let c = Clip {
            id: clip_id,
            name: name.into(),
            start,
            duration: end - start,
            content: Content::Sequence { sequence: id },
            link,
            ..Clip::default()
        };
        // La place est libre sur cette piste, sauf si un clip non choisi se trouvait au milieu : on passe au-dessus.
        let n = if video { seq.video.len() } else { seq.audio.len() };
        let tracks = if video { &mut seq.video } else { &mut seq.audio };
        let i = (low..n).find(|&i| tracks.get(i).is_some_and(|t| !t.locked && t.is_free(start, end)));
        let i = match i {
            Some(i) => i,
            None => {
                tracks.push(Arc::new(Track::new(next, &format!("{}{}", if video { "V" } else { "A" }, n + 1))));
                next += 1;
                n
            }
        };
        if let Some(t) = tracks.get_mut(i) {
            select.push(c.id);
            Arc::make_mut(t).put(c);
        }
    }
    p.next_id = next;
    Ok(Done::select(select))
}

/// Séquence d'angles : une piste par caméra, calées entre elles. `angles` donne le début de chaque média.
pub(super) fn multicam(p: &mut Project, name: &str, angles: &[(Id, Time)]) -> Result<Done> {
    if angles.len() < 2 {
        return Err(EditError::Nothing);
    }
    let base = angles.iter().map(|a| a.1).min().unwrap_or_default();
    let id = p.new_id();
    let mut s = Sequence { id, name: name.into(), multicam: true, ..Sequence::default() };
    let first = angles.iter().filter_map(|a| p.media(a.0)?.video.clone()).next().ok_or(EditError::Nothing)?;
    (s.width, s.height) = (first.width / 2 * 2, first.height / 2 * 2);
    s.rate = first.rate.normalized();
    let rate = s.rate;
    for (i, &(m, at)) in angles.iter().enumerate() {
        let m = p.media(m).ok_or(EditError::Missing)?.clone();
        let start = rate.snap(at - base);
        // Le calage sur l'image laisse un reste : il passe dans le point d'entrée, le son reste synchrone.
        let source_in = (start - (at - base)).max(Time::ZERO);
        let duration = rate.floor(m.duration - source_in).max(rate.frame());
        let link = p.new_id();
        let clip = Clip {
            id: 0,
            name: m.name.clone(),
            start,
            duration,
            source_in,
            content: Content::Media { media: m.id },
            link: Some(link),
            ..Clip::default()
        };
        let mut track = Track::new(p.new_id(), &m.name);
        let mut sound = Track::new(p.new_id(), &m.name);
        // Un seul son : celui de la première caméra. Les autres restent là, coupés.
        sound.muted = i > 0;
        if m.video.is_some() {
            track.put(Clip { id: p.new_id(), ..clip.clone() });
        }
        if m.audio.is_some() {
            sound.put(Clip { id: p.new_id(), ..clip });
        }
        s.video.push(Arc::new(track));
        s.audio.push(Arc::new(sound));
    }
    p.sequences.push(Arc::new(s));
    Ok(Done::default())
}

pub(super) fn cut_angle(b: &mut Bench, t: Time, angle: u32) -> Result<Done> {
    let t = b.seq.rate.floor(t);
    let c = b
        .seq
        .video
        .iter()
        .rev()
        .filter(|t| !t.locked)
        .filter_map(|track| track.at(t))
        .find(|c| matches!(c.content, Content::Angle { .. }))
        .ok_or(EditError::Nothing)?;
    if matches!(c.content, Content::Angle { angle: a, .. } if a == angle) {
        return Err(EditError::Nothing);
    }
    let mut id = c.id;
    if c.start < t {
        id = *timeline::split_at(b, t, Some(&[id]))?.select.unwrap_or_default().first().ok_or(EditError::Nothing)?;
    }
    set_angle(b, &[id], angle)
}

pub(super) fn set_angle(b: &mut Bench, ids: &[Id], new: u32) -> Result<Done> {
    for id in b.usable(ids)? {
        let count = b.seq.clip(id).and_then(|c| b.project.sequence(c.nested()?)).map_or(0, |s| s.video.len() as u32);
        if let Some(c) = b.clip_mut(id) {
            match c.content {
                Content::Angle { sequence, .. } if new < count => c.content = Content::Angle { sequence, angle: new },
                Content::Sequence { sequence } if new < count => c.content = Content::Angle { sequence, angle: new },
                _ => {}
            }
        }
    }
    Ok(Done::select(ids.to_vec()))
}

/// Ajoute une piste au bout. Rend son rang.
pub(super) fn push_track(b: &mut Bench, video: bool) -> usize {
    let id = b.new_id();
    let tracks = if video { &mut b.seq.video } else { &mut b.seq.audio };
    // Un nom encore libre : « V3 » a pu être supprimée.
    let letter = if video { 'V' } else { 'A' };
    let used: BTreeSet<&str> = tracks.iter().map(|t| t.name.as_str()).collect();
    let name =
        (tracks.len() + 1..).map(|n| format!("{letter}{n}")).find(|n| !used.contains(n.as_str())).unwrap_or_default();
    tracks.push(Arc::new(Track::new(id, &name)));
    tracks.len() - 1
}

pub(super) fn add_track(b: &mut Bench, video: bool, above: Option<Id>) -> Result<Done> {
    let i = push_track(b, video);
    let tracks = if video { &mut b.seq.video } else { &mut b.seq.audio };
    if let Some(at) = above.and_then(|id| tracks.iter().position(|t| t.id == id)) {
        let t = tracks.remove(i);
        tracks.insert(at + 1, t);
    }
    Ok(Done::default())
}

pub(super) fn remove_track(b: &mut Bench, id: Id) -> Result<Done> {
    let video = b.seq.video.iter().any(|t| t.id == id);
    let tracks = if video { &mut b.seq.video } else { &mut b.seq.audio };
    let i = tracks.iter().position(|t| t.id == id).ok_or(EditError::Missing)?;
    if tracks.len() < 2 {
        return Err(EditError::LastTrack);
    }
    if tracks.get(i).is_some_and(|t| t.locked) {
        return Err(EditError::Locked);
    }
    tracks.remove(i);
    Ok(Done::default())
}

pub(super) fn move_track(b: &mut Bench, id: Id, index: u32) -> Result<Done> {
    let video = b.seq.video.iter().any(|t| t.id == id);
    let tracks = if video { &mut b.seq.video } else { &mut b.seq.audio };
    let i = tracks.iter().position(|t| t.id == id).ok_or(EditError::Missing)?;
    let t = tracks.remove(i);
    tracks.insert((index as usize).min(tracks.len()), t);
    Ok(Done::default())
}

pub(super) fn patch_track(b: &mut Bench, id: Id, patch: TrackPatch) -> Result<Done> {
    let t = Arc::make_mut(b.seq.tracks_mut().find(|t| t.id == id).ok_or(EditError::Missing)?);
    macro_rules! copy {
        ($($f:ident),*) => { $(if let Some(v) = patch.$f { t.$f = v; })* };
    }
    copy!(name, locked, muted, solo, role);
    if let Some(d) = patch.duck {
        t.duck = if d.is_finite() { d.clamp(0.0, 60.0) } else { 0.0 };
    }
    Ok(Done::default())
}

pub(super) fn captions(b: &mut Bench, op: Op) -> Result<Done> {
    let rate = b.seq.rate;
    let id = b.new_id();
    let mut next = b.next;
    let list = &mut b.seq.captions;
    let mut select = None;
    match op {
        Op::SetCaptions { items } => {
            list.items = items;
            for c in &mut list.items {
                c.id = next;
                next += 1;
            }
        }
        Op::AddCaption { start, end, text } => {
            list.items.push(Caption { id, start, end, text });
            select = Some(vec![id]);
        }
        Op::PatchCaption { id, start, end, text } => {
            let c = list.items.iter_mut().find(|c| c.id == id).ok_or(EditError::Missing)?;
            *c = Caption { id, start, end, text };
        }
        Op::RemoveCaptions { ids } => list.items.retain(|c| !ids.contains(&c.id)),
        Op::SplitCaption { id: old, t, at } => {
            let c = list.items.iter_mut().find(|c| c.id == old).ok_or(EditError::Missing)?;
            if t <= c.start || t >= c.end {
                return Err(EditError::Nothing);
            }
            let head: String = c.text.chars().take(at as usize).collect();
            let tail: String = c.text.chars().skip(at as usize).collect();
            let end = c.end;
            c.end = t;
            c.text = head.trim_end().into();
            list.items.push(Caption { id, start: t, end, text: tail.trim_start().into() });
            select = Some(vec![id]);
        }
        Op::MergeCaption { id } => {
            let i = list.items.iter().position(|c| c.id == id).ok_or(EditError::Missing)?;
            if i + 1 >= list.items.len() {
                return Err(EditError::Nothing);
            }
            let n = list.items.remove(i + 1);
            if let Some(c) = list.items.get_mut(i) {
                c.end = n.end;
                c.text = format!("{}\n{}", c.text, n.text);
            }
        }
        Op::CaptionStyle { style, bottom } => {
            list.style = Arc::new(style);
            list.bottom = if bottom.is_finite() { bottom.clamp(0.0, 95.0) } else { 7.0 };
        }
        _ => return Err(EditError::BadValue),
    }
    repair_captions(list, rate);
    b.next = next;
    Ok(Done { select, go: None })
}

/// Trie les sous-titres et empêche deux d'entre eux de s'afficher ensemble.
pub(crate) fn repair_captions(list: &mut Captions, rate: FrameRate) {
    for c in &mut list.items {
        c.start = c.start.max(Time::ZERO);
        c.end = c.end.max(c.start + rate.frame());
    }
    list.items.sort_by_key(|c| c.start);
    for i in 1..list.items.len() {
        let next = list.items.get(i).map(|c| c.start).unwrap_or_default();
        if let Some(c) = list.items.get_mut(i - 1) {
            c.end = c.end.min(next);
        }
    }
    list.items.retain(|c| c.end > c.start);
}
