//! Réglages des clips, des pistes et de la sortie : valeurs, images clés, effets, masques, transitions.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::timeline::Edge;
use super::{Bench, Done, EditError, Result, place};
use crate::effects;
use crate::model::*;
use crate::param::Param;
use crate::time::Time;

/// Ce qu'on règle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "on", rename_all = "snake_case")]
#[ts(export)]
pub enum Target {
    Clip { id: Id },
    Track { id: Id },
    Master,
}

/// Familles de réglages qu'on peut coller d'un clip à l'autre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Part {
    Look,
    Color,
    Effects,
    Speed,
    Sound,
    Transitions,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct ClipPatch {
    pub name: Option<String>,
    pub disabled: Option<bool>,
    /// De 0 à 7 ; au-delà : aucune.
    pub label: Option<u8>,
    pub blend: Option<Blend>,
    pub fit: Option<Fit>,
    pub flip_h: Option<bool>,
    pub flip_v: Option<bool>,
    pub channels: Option<Channels>,
    pub keep_pitch: Option<bool>,
    pub fade_in: Option<Time>,
    pub fade_out: Option<Time>,
    pub title: Option<Title>,
    pub shape: Option<Shape>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct EffectPatch {
    pub disabled: Option<bool>,
    pub data: Option<BTreeMap<String, String>>,
    /// Remet tous les réglages à leur valeur de départ.
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct MaskPatch {
    pub inverted: Option<bool>,
    pub points: Option<Vec<(f64, f64)>>,
}

impl Bench<'_> {
    fn bus_mut(&mut self, target: Target) -> Result<&mut Bus> {
        match target {
            Target::Master => Ok(&mut self.seq.master),
            Target::Track { id } => {
                let t = self.seq.tracks_mut().find(|t| t.id == id).ok_or(EditError::Missing)?;
                Ok(&mut Arc::make_mut(t).bus)
            }
            Target::Clip { .. } => Err(EditError::BadValue),
        }
    }

    fn effects_mut(&mut self, target: Target) -> Result<&mut Vec<Effect>> {
        match target {
            Target::Clip { id } => {
                self.usable(&[id])?;
                Ok(&mut self.clip_mut(id).ok_or(EditError::Missing)?.effects)
            }
            other => Ok(&mut self.bus_mut(other)?.effects),
        }
    }

    /// La valeur visée, et de quoi convertir un instant de la séquence en instant de ses images clés.
    fn param(&mut self, target: Target, path: &str) -> Result<(&mut Param, Time)> {
        match target {
            Target::Clip { id } => {
                self.usable(&[id])?;
                let c = self.clip_mut(id).ok_or(EditError::Missing)?;
                let origin = c.start - c.lead;
                Ok((c.param_mut(path).ok_or(EditError::BadValue)?, origin))
            }
            other => {
                let bus = self.bus_mut(other)?;
                let p = match path.split('.').collect::<Vec<_>>().as_slice() {
                    ["gain"] => Some(&mut bus.gain),
                    ["pan"] => Some(&mut bus.pan),
                    ["effect", id, name] => {
                        let id: Id = id.parse().map_err(|_| EditError::BadValue)?;
                        bus.effects.iter_mut().find(|e| e.id == id).and_then(|e| e.param_mut(name))
                    }
                    _ => None,
                };
                Ok((p.ok_or(EditError::BadValue)?, Time::ZERO))
            }
        }
    }
}

pub(super) fn set(b: &mut Bench, target: Target, path: &str, t: Time, v: f64) -> Result<Done> {
    if !v.is_finite() {
        return Err(EditError::BadValue);
    }
    let t = b.seq.rate.floor(t);
    let (p, origin) = b.param(target, path)?;
    p.set(t - origin, v);
    Ok(Done::default())
}

pub(super) fn animate(b: &mut Bench, target: Target, path: &str, t: Time, on: bool) -> Result<Done> {
    let t = b.seq.rate.floor(t);
    let (p, origin) = b.param(target, path)?;
    if on {
        let v = p.at(t - origin);
        p.set_key(t - origin, v, None);
    } else {
        p.flatten(t - origin);
    }
    Ok(Done::default())
}

pub(super) fn key(
    b: &mut Bench,
    target: Target,
    path: &str,
    f: impl FnOnce(&mut Param, &dyn Fn(Time) -> Time),
) -> Result<Done> {
    let rate = b.seq.rate;
    let (p, origin) = b.param(target, path)?;
    f(p, &|t| rate.floor(t) - origin);
    p.repair();
    Ok(Done::default())
}

pub(super) fn patch_clips(b: &mut Bench, ids: &[Id], patch: ClipPatch) -> Result<Done> {
    for id in b.usable(ids)? {
        let patch = patch.clone();
        let Some(c) = b.clip_mut(id) else { continue };
        macro_rules! copy {
            ($($from:ident => $($to:ident).+),*) => { $(if let Some(v) = patch.$from { c.$($to).+ = v; })* };
        }
        copy!(name => name, disabled => disabled, blend => look.blend, fit => look.fit, flip_h => look.flip_h,
            flip_v => look.flip_v, channels => sound.channels, keep_pitch => sound.keep_pitch);
        if let Some(l) = patch.label {
            c.label = (l < 8).then_some(l);
        }
        // Les deux fondus se partagent la durée du clip.
        if let Some(f) = patch.fade_in {
            c.sound.fade_in = f.max(Time::ZERO).min(c.duration - c.sound.fade_out);
        }
        if let Some(f) = patch.fade_out {
            c.sound.fade_out = f.max(Time::ZERO).min(c.duration - c.sound.fade_in);
        }
        match (&mut c.content, patch.title, patch.shape, patch.color) {
            (Content::Title { title }, Some(new), _, _) => {
                if c.name == place::first_line(&title.text) {
                    c.name = place::first_line(&new.text);
                }
                *title = Arc::new(new);
            }
            (Content::Shape { shape }, _, Some(new), _) => *shape = new,
            (Content::Solid { color }, _, _, Some(new)) => *color = new,
            _ => {}
        }
    }
    Ok(Done::default())
}

pub(super) fn replace_media(b: &mut Bench, id: Id, media: Id) -> Result<Done> {
    b.usable(&[id])?;
    let m = b.project.media(media).ok_or(EditError::Missing)?;
    let link = b.seq.clip(id).and_then(|c| c.link);
    let same: Vec<Id> =
        b.seq.clips().filter(|c| c.id == id || (link.is_some() && c.link == link)).map(|c| c.id).collect();
    for id in same {
        let rate = b.seq.rate;
        let Some(c) = b.clip_mut(id) else { continue };
        c.content = Content::Media { media };
        c.name = m.name.clone();
        if m.kind != MediaKind::Image {
            if c.source_in + c.source_len() > m.duration {
                c.source_in = (m.duration - c.source_len()).max(Time::ZERO);
            }
            if c.source_in + c.source_len() > m.duration {
                let over = c.source_len() - m.duration;
                let cut = rate.time_of(rate.frames_in(over.scale(c.speed.den.max(1), c.speed.num.max(1))));
                c.duration = (c.duration - cut).max(rate.frame());
            }
        }
    }
    Ok(Done::default())
}

fn is_color(kind: &str) -> bool {
    effects::find(kind).is_some_and(|e| e.family == effects::Family::Color)
}

pub(super) fn paste_look(b: &mut Bench, ids: &[Id], from: &Clip, parts: &[Part]) -> Result<Done> {
    for id in b.usable(ids)? {
        let video = b.find(id).is_some_and(|f| f.0);
        let mut next = b.next;
        let Some(c) = b.clip_mut(id) else { continue };
        for part in parts {
            match part {
                Part::Look if video => {
                    c.look = from.look.clone();
                    c.masks = from.masks.clone();
                }
                Part::Color | Part::Effects if video => {
                    let color = *part == Part::Color;
                    c.effects.retain(|e| is_color(&e.kind) != color);
                    let new = from.effects.iter().filter(|e| is_color(&e.kind) == color && sound(&e.kind) != video);
                    let mut new: Vec<Effect> = new.cloned().collect();
                    for e in &mut new {
                        e.id = next;
                        next = next.saturating_add(1);
                        // L'analyse du mouvement ne vaut que pour la vidéo d'où elle vient.
                        if e.kind == "stabilize" {
                            e.data.clear();
                        }
                    }
                    if color {
                        c.effects.splice(0..0, new);
                    } else {
                        c.effects.extend(new);
                    }
                }
                Part::Sound if !video => {
                    c.sound = from.sound.clone();
                    c.effects = from.effects.iter().filter(|e| sound(&e.kind)).cloned().collect();
                }
                Part::Transitions => {
                    c.transition_in = from.transition_in.clone();
                    c.transition_out = from.transition_out.clone();
                }
                _ => {}
            }
        }
        b.next = next;
    }
    if parts.contains(&Part::Speed) {
        let s = &from.speed;
        super::timeline::speed(b, ids, s.num, s.den, s.reversed, true)?;
    }
    Ok(Done::default())
}

fn sound(kind: &str) -> bool {
    effects::find(kind).is_some_and(|e| e.family == effects::Family::Sound)
}

pub(super) fn add_effect(
    b: &mut Bench,
    targets: &[Target],
    kind: &str,
    values: &BTreeMap<String, f64>,
    data: &BTreeMap<String, String>,
) -> Result<Done> {
    let spec = effects::find(kind).ok_or(EditError::BadValue)?;
    let mut any = false;
    for &target in targets {
        // Un effet de son va aux sons, un effet d'image aux images.
        if let Target::Clip { id } = target {
            let Some((video, ..)) = b.find(id) else { continue };
            if video == (spec.family == effects::Family::Sound) {
                continue;
            }
        } else if spec.family != effects::Family::Sound {
            continue;
        }
        let id = b.new_id();
        let params = values.iter().filter(|(k, _)| spec.params.iter().any(|p| p.id == k.as_str()));
        let params = params.map(|(k, v)| (k.clone(), Param::from(*v))).collect();
        let e = Effect { id, kind: kind.into(), disabled: false, params, data: data.clone(), mask: None };
        let list = b.effects_mut(target)?;
        // L'étalonnage passe en premier, dans l'ordre du registre ; le reste s'ajoute à la suite.
        let rank = |k: &str| effects::EFFECTS.iter().position(|e| e.id == k).unwrap_or(usize::MAX);
        let at = if spec.family == effects::Family::Image {
            list.len()
        } else {
            list.iter().position(|o| rank(&o.kind) > rank(kind)).unwrap_or(list.len())
        };
        list.insert(at, e);
        any = true;
    }
    if any { Ok(Done::default()) } else { Err(EditError::Nothing) }
}

pub(super) fn patch_effect(b: &mut Bench, target: Target, effect: Id, patch: EffectPatch) -> Result<Done> {
    let e = b.effects_mut(target)?.iter_mut().find(|e| e.id == effect).ok_or(EditError::Missing)?;
    if patch.reset {
        e.params.clear();
    }
    if let Some(d) = patch.disabled {
        e.disabled = d;
    }
    if let Some(d) = patch.data {
        e.data = d;
    }
    Ok(Done::default())
}

pub(super) fn move_effect(b: &mut Bench, target: Target, effect: Id, index: u32) -> Result<Done> {
    let list = b.effects_mut(target)?;
    let i = list.iter().position(|e| e.id == effect).ok_or(EditError::Missing)?;
    let e = list.remove(i);
    list.insert((index as usize).min(list.len()), e);
    Ok(Done::default())
}

pub(super) fn remove_effect(b: &mut Bench, targets: &[Target], effect: Option<Id>, kind: Option<&str>) -> Result<Done> {
    let mut any = false;
    for &t in targets {
        let list = b.effects_mut(t)?;
        let before = list.len();
        list.retain(|e| Some(e.id) != effect && Some(e.kind.as_str()) != kind);
        any |= list.len() != before;
    }
    if any { Ok(Done::default()) } else { Err(EditError::Nothing) }
}

pub(super) fn add_mask(b: &mut Bench, id: Id, effect: Option<Id>, form: MaskKind) -> Result<Done> {
    b.usable(&[id])?;
    let mask = b.new_id();
    let points =
        if form == MaskKind::Path { vec![(-50.0, -50.0), (50.0, -50.0), (50.0, 50.0), (-50.0, 50.0)] } else { vec![] };
    let new = Mask { id: mask, kind: form, points, ..Mask::default() };
    let c = b.clip_mut(id).ok_or(EditError::Missing)?;
    match effect {
        None => c.masks.push(new),
        Some(e) => c.effects.iter_mut().find(|x| x.id == e).ok_or(EditError::Missing)?.mask = Some(new),
    }
    Ok(Done::default())
}

pub(super) fn patch_mask(b: &mut Bench, id: Id, effect: Option<Id>, mask: Id, patch: MaskPatch) -> Result<Done> {
    b.usable(&[id])?;
    let c = b.clip_mut(id).ok_or(EditError::Missing)?;
    let m = match effect {
        None => c.masks.iter_mut().find(|m| m.id == mask),
        Some(e) => c.effects.iter_mut().find(|x| x.id == e).and_then(|e| e.mask.as_mut()),
    }
    .ok_or(EditError::Missing)?;
    if let Some(v) = patch.inverted {
        m.inverted = v;
    }
    if let Some(p) = patch.points {
        if p.len() < 3 || p.len() > 64 || p.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            return Err(EditError::BadValue);
        }
        m.points = p;
    }
    Ok(Done::default())
}

pub(super) fn remove_mask(b: &mut Bench, id: Id, effect: Option<Id>, mask: Id) -> Result<Done> {
    b.usable(&[id])?;
    let c = b.clip_mut(id).ok_or(EditError::Missing)?;
    match effect {
        None => c.masks.retain(|m| m.id != mask),
        Some(e) => c.effects.iter_mut().filter(|x| x.id == e).for_each(|e| e.mask = None),
    }
    Ok(Done::default())
}

pub(super) fn set_transition(b: &mut Bench, ids: &[Id], edge: Edge, transition: Option<Transition>) -> Result<Done> {
    let rate = b.seq.rate;
    for id in b.usable(ids)? {
        let Some((v, t, i)) = b.find(id) else { continue };
        let known = |k: &str| {
            let list = if v { effects::TRANSITIONS } else { effects::CROSSFADES };
            if list.iter().any(|n| n.id == k) {
                k.to_owned()
            } else {
                list.first().map(|n| n.id).unwrap_or_default().into()
            }
        };
        let new = transition
            .as_ref()
            .map(|t| Transition { kind: known(&t.kind), duration: rate.snap(t.duration).max(rate.frame()) });
        // Une coupe n'a qu'une transition : elle appartient au clip qui commence.
        let Some(track) = b.track_mut(v, t) else { continue };
        let touching = track.clips.get(i).zip(track.clips.get(i + 1)).is_some_and(|(a, b)| a.end() == b.start);
        let (i, edge) = if edge == Edge::End && touching { (i + 1, Edge::Start) } else { (i, edge) };
        if edge == Edge::Start {
            let joined = i.checked_sub(1).and_then(|j| track.clips.get(j)).zip(track.clips.get(i));
            if joined.is_some_and(|(a, b)| a.end() == b.start) {
                if let Some(a) = track.clips.get_mut(i - 1) {
                    Arc::make_mut(a).transition_out = None;
                }
            }
        }
        if let Some(c) = track.clips.get_mut(i) {
            let c = Arc::make_mut(c);
            if edge == Edge::Start { c.transition_in = new } else { c.transition_out = new }
        }
    }
    Ok(Done::default())
}

pub(super) fn transitions_everywhere(b: &mut Bench, transition: Option<Transition>) -> Result<Done> {
    let mut ids = Vec::new();
    for track in [b.seq.video.first(), b.seq.audio.first()].into_iter().flatten().filter(|t| !t.locked) {
        ids.extend(track.clips.windows(2).filter_map(|w| match w {
            [a, b] if a.end() == b.start => Some(b.id),
            _ => None,
        }));
    }
    if ids.is_empty() {
        return Err(EditError::Nothing);
    }
    set_transition(b, &ids, Edge::Start, transition)
}
