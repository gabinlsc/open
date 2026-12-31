//! Déplacer, rogner, couper, supprimer, changer la vitesse.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{Bench, Done, EditError, Result};
use crate::lane::{self, Relink, trim_head, trim_tail};
use crate::model::*;
use crate::param::Key;
use crate::time::Time;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Edge {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TrimMode {
    /// S'arrête contre le voisin et laisse un vide.
    Normal,
    /// Propagation : la suite se décale.
    Ripple,
    /// Compensation : la coupe glisse entre deux clips.
    Roll,
}

/// Décale la suite sur toutes les pistes déverrouillées, ainsi que les repères et les sous-titres. Une piste de musique
/// ne bouge pas : elle accompagne le film entier, pas un plan.
pub(super) fn ripple_all(b: &mut Bench, t: Time, d: Time) {
    for track in b.seq.tracks_mut() {
        if !track.locked && track.role != Role::Music && track.clips.last().is_some_and(|c| c.end() > t.min(t + d)) {
            Arc::make_mut(track).ripple(t, d);
        }
    }
    let floor = if d < Time::ZERO { t + d } else { t };
    let moved = |x: Time| {
        if x >= t {
            x + d
        } else if x > floor {
            floor
        } else {
            x
        }
    };
    for m in &mut b.seq.markers {
        m.t = moved(m.t);
    }
    for c in &mut b.seq.captions.items {
        let (a, z) = (moved(c.start), moved(c.end));
        (c.start, c.end) = (a, z);
    }
    b.seq.captions.items.retain(|c| c.end > c.start);
}

fn take(b: &mut Bench, ids: &[Id]) -> Vec<(bool, usize, Clip)> {
    let mut out = Vec::new();
    for &id in ids {
        if let Some((v, t, i)) = b.find(id) {
            if let Some(track) = b.track_mut(v, t) {
                out.push((v, t, Clip::clone(&track.clips.remove(i))));
            }
        }
    }
    out.sort_by_key(|(v, t, c)| (c.start, !v, *t));
    out
}

/// Intervalles couverts, fusionnés, du premier au dernier.
fn spans(clips: impl Iterator<Item = (Time, Time)>) -> Vec<(Time, Time)> {
    let mut all: Vec<_> = clips.filter(|(a, b)| b > a).collect();
    all.sort();
    let mut out: Vec<(Time, Time)> = Vec::new();
    for (a, b) in all {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Ouvre un espace de `d` à l'instant `t` : coupe ce qui passe dessous sur les pistes visées (et leurs clips liés),
/// décale la suite partout. Une musique posée sur une autre piste continue sans être coupée.
pub(super) fn open(b: &mut Bench, t: Time, d: Time, targets: &[(bool, usize)]) {
    let mut relink = Relink::default();
    let mut links = Vec::new();
    for &(v, i) in targets {
        if let Some(c) = b.track(v, i).and_then(|track| track.at(t)).filter(|c| c.start < t) {
            links.extend(c.link);
        }
    }
    let all: Vec<(bool, usize)> =
        (0..b.seq.video.len()).map(|i| (true, i)).chain((0..b.seq.audio.len()).map(|i| (false, i))).collect();
    for (v, i) in all {
        let mut next = b.next;
        let Some(track) = b.track(v, i) else { continue };
        let tied = track.at(t).and_then(|c| c.link).is_some_and(|l| links.contains(&l));
        if !track.locked && (targets.contains(&(v, i)) || tied) {
            if let Some(track) = b.track_mut(v, i) {
                track.cut(t, &mut relink, &mut next);
            }
        }
        b.next = next;
    }
    ripple_all(b, t, d);
}

pub(super) fn shift(b: &mut Bench, ids: &[Id], dt: Time, dv: i32, da: i32, insert: bool, copy: bool) -> Result<Done> {
    let ids = b.usable(ids)?;
    let rate = b.seq.rate;
    let mut clips: Vec<(bool, usize, Clip)> = if copy {
        ids.iter()
            .filter_map(|&id| {
                let (v, t, i) = b.find(id)?;
                Some((v, t, Clip::clone(b.track(v, t)?.clips.get(i)?)))
            })
            .collect()
    } else {
        take(b, &ids)
    };
    let first = clips.iter().map(|c| c.2.start).min().ok_or(EditError::Nothing)?;
    let mut to = rate.snap((first + dt).max(Time::ZERO));

    // Le décalage de piste s'arrête à la première piste ; au-dessus de la dernière, on en crée.
    for (video, by) in [(true, dv), (false, da)] {
        let lowest = clips.iter().filter(|c| c.0 == video).map(|c| c.1).min().unwrap_or(0);
        let by = i64::from(by).max(-(lowest as i64));
        for c in clips.iter_mut().filter(|c| c.0 == video) {
            c.1 = (c.1 as i64 + by).max(0) as usize;
            while c.1 >= if video { b.seq.video.len() } else { b.seq.audio.len() } {
                super::sequence::push_track(b, video);
            }
        }
    }
    if clips.iter().any(|&(v, t, _)| b.track(v, t).is_some_and(|t| t.locked)) {
        return Err(EditError::Locked);
    }

    if insert {
        if !copy {
            for (x, y) in spans(clips.iter().map(|c| (c.2.start, c.2.end()))).into_iter().rev() {
                ripple_all(b, y, x - y);
                if to >= y {
                    to -= y - x;
                } else if to > x {
                    to = x;
                }
            }
        }
        let len = clips.iter().map(|c| c.2.end()).max().unwrap_or(first) - first;
        let mut targets: Vec<(bool, usize)> = clips.iter().map(|c| (c.0, c.1)).collect();
        targets.dedup();
        open(b, to, len, &targets);
    }
    let mut relink = Relink::default();
    let mut next = b.next;
    for (_, _, c) in &mut clips {
        c.start = c.start - first + to;
        if copy {
            relink.fresh(c, &mut next);
        }
    }
    // On creuse partout d'abord : un clip déplacé ne doit jamais entamer son voisin de voyage.
    let mut cuts = Relink::default();
    for (v, t, c) in &clips {
        if let Some(track) = b.track_mut(*v, *t) {
            track.carve(c.start, c.end(), &mut cuts, &mut next);
        }
    }
    let select = clips.iter().map(|c| c.2.id).collect();
    for (v, t, c) in clips {
        if let Some(track) = b.track_mut(v, t) {
            track.put(c);
        }
    }
    b.next = next;
    Ok(Done::select(select))
}

pub(super) fn reorder(b: &mut Bench, id: Id, before: Option<Id>) -> Result<Done> {
    let (v, t, i) = b.find(id).ok_or(EditError::Missing)?;
    let track = b.track(v, t).ok_or(EditError::Missing)?;
    let clip = track.clips.get(i).ok_or(EditError::Missing)?.clone();
    if before == Some(id) || (before.is_some() && track.clips.get(i + 1).map(|c| c.id) == before) {
        return Err(EditError::Nothing);
    }
    let to = match before {
        Some(o) => track.index_of(o).and_then(|i| track.clips.get(i)).ok_or(EditError::Missing)?.start,
        None => track.end(),
    };
    if to == clip.end() {
        return Err(EditError::Nothing);
    }
    // Les titres et images posés sur ce plan partent avec lui, la musique reste.
    let mut ids = vec![id];
    for (k, other) in b.seq.video.iter().enumerate() {
        if k != t && !other.locked {
            ids.extend(other.clips.iter().filter(|c| clip.contains(c.start) && c.end() <= clip.end()).map(|c| c.id));
        }
    }
    let links: Vec<Id> = ids.iter().filter_map(|&i| b.seq.clip(i)?.link).collect();
    ids.extend(b.seq.clips().filter(|c| c.link.is_some_and(|l| links.contains(&l))).map(|c| c.id));
    let mut done = shift(b, &ids, to - clip.start, 0, 0, true, false)?;
    done.select = Some(vec![id]);
    done.go = b.seq.clip(id).map(|c| c.start);
    Ok(done)
}

pub(super) fn trim(b: &mut Bench, ids: &[Id], edge: Edge, dt: Time, mode: TrimMode) -> Result<Done> {
    let ids = b.usable(ids)?;
    let rate = b.seq.rate;
    let one = rate.frame();
    // Le point rogné tombe sur une image : on aligne d'après le premier clip.
    let first = ids.first().and_then(|&i| b.seq.clip(i)).ok_or(EditError::Missing)?;
    let point = if edge == Edge::Start { first.start } else { first.end() };
    let mut d = rate.snap(point + dt) - point;

    // Voisin collé, pour la compensation.
    let neighbour = |b: &Bench, id: Id| -> Option<Clip> {
        let (v, t, i) = b.find(id)?;
        let clips = &b.track(v, t)?.clips;
        let c = clips.get(i)?;
        match edge {
            Edge::Start => clips.get(i.checked_sub(1)?).filter(|p| p.end() == c.start),
            Edge::End => clips.get(i + 1).filter(|n| n.start == c.end()),
        }
        .map(|c| Clip::clone(c))
    };

    let (mut lo, mut hi) = (-Time::MAX, Time::MAX);
    for &id in &ids {
        let Some((v, t, i)) = b.find(id) else { continue };
        let Some(track) = b.track(v, t) else { continue };
        let Some(c) = track.clips.get(i) else { continue };
        let len = b.source_len(c);
        let out = lane::room(c, len, rate, edge == Edge::Start);
        let inside = c.duration - one;
        let prev = i.checked_sub(1).and_then(|j| track.clips.get(j)).map(|p| p.end()).unwrap_or_default();
        let next = track.clips.get(i + 1).map_or(Time::MAX, |n| n.start);
        let (mut l, mut h) = match edge {
            Edge::Start => (-out, inside),
            Edge::End => (-inside, out),
        };
        match mode {
            TrimMode::Ripple => {}
            TrimMode::Normal => match edge {
                Edge::Start => l = l.max(prev - c.start),
                Edge::End => h = h.min(next - c.end()),
            },
            TrimMode::Roll => match neighbour(b, id) {
                Some(n) => {
                    let room = lane::room(&n, b.source_len(&n), rate, edge == Edge::End);
                    match edge {
                        Edge::Start => {
                            l = l.max(one - n.duration);
                            h = h.min(room);
                        }
                        Edge::End => {
                            l = l.max(-room);
                            h = h.min(n.duration - one);
                        }
                    }
                }
                None => match edge {
                    Edge::Start => l = l.max(prev - c.start),
                    Edge::End => h = h.min(next - c.end()),
                },
            },
        }
        lo = lo.max(l);
        hi = hi.min(h);
    }
    d = d.max(lo).min(hi.max(lo));
    if d.is_zero() {
        return Ok(Done::default());
    }

    let mut at = None;
    for &id in &ids {
        if mode == TrimMode::Roll {
            if let Some(n) = neighbour(b, id) {
                if let Some(n) = b.clip_mut(n.id) {
                    if edge == Edge::Start { trim_tail(n, -d) } else { trim_head(n, d) }
                }
            }
        }
        if let Some(c) = b.clip_mut(id) {
            at = Some(at.map_or(c.end(), |a: Time| a.min(c.end())));
            if edge == Edge::Start {
                let start = c.start;
                trim_head(c, d);
                if mode == TrimMode::Ripple {
                    c.start = start;
                }
            } else {
                trim_tail(c, -d);
            }
        }
    }
    if let (TrimMode::Ripple, Some(end)) = (mode, at) {
        // Les clips rognés gardent leur place : on décale ce qui commence à leur ancienne fin.
        let by = if edge == Edge::Start { -d } else { d };
        ripple_all(b, end, by);
    }
    straighten(b);
    Ok(Done::default())
}

pub(super) fn slip(b: &mut Bench, ids: &[Id], dt: Time) -> Result<Done> {
    let ids = b.usable(ids)?;
    let mut d = dt;
    for c in ids.iter().filter_map(|&i| b.seq.clip(i)) {
        if let Some(len) = b.source_len(c) {
            d = d.max(-c.source_in).min((len - c.source_len() - c.source_in).max(-c.source_in));
        }
    }
    for id in ids {
        if let Some(c) = b.clip_mut(id) {
            c.source_in += d;
        }
    }
    Ok(Done::default())
}

pub(super) fn slide(b: &mut Bench, ids: &[Id], dt: Time) -> Result<Done> {
    let ids = b.usable(ids)?;
    let rate = b.seq.rate;
    let one = rate.frame();
    let mut d = rate.snap(dt);
    let mut around = Vec::new();
    for &id in &ids {
        let Some((v, t, i)) = b.find(id) else { continue };
        let Some(track) = b.track(v, t) else { continue };
        let Some(c) = track.clips.get(i) else { continue };
        let prev = i.checked_sub(1).and_then(|j| track.clips.get(j));
        let next = track.clips.get(i + 1);
        let (mut lo, mut hi) = (-c.start, Time::MAX);
        if let Some(p) = prev {
            if p.end() == c.start {
                lo = lo.max(one - p.duration);
                hi = hi.min(lane::room(p, b.source_len(p), rate, false));
                around.push((p.id, Edge::End));
            } else {
                lo = lo.max(p.end() - c.start);
            }
        }
        if let Some(n) = next {
            if n.start == c.end() {
                hi = hi.min(n.duration - one);
                lo = lo.max(-lane::room(n, b.source_len(n), rate, true));
                around.push((n.id, Edge::Start));
            } else {
                hi = hi.min(n.start - c.end());
            }
        }
        d = d.max(lo).min(hi);
    }
    for (id, edge) in around {
        if let Some(c) = b.clip_mut(id) {
            if edge == Edge::End { trim_tail(c, -d) } else { trim_head(c, d) }
        }
    }
    for id in ids {
        if let Some(c) = b.clip_mut(id) {
            c.start += d;
        }
    }
    Ok(Done::default())
}

/// Étire un clip : sa durée change, pas ce qu'il montre.
pub(super) fn stretch(b: &mut Bench, ids: &[Id], edge: Edge, dt: Time) -> Result<Done> {
    let ids = b.usable(ids)?;
    let rate = b.seq.rate;
    let one = rate.frame();
    for id in ids {
        let Some((v, t, i)) = b.find(id) else { continue };
        let Some(track) = b.track(v, t) else { continue };
        let (lo, hi) = (
            i.checked_sub(1).and_then(|j| track.clips.get(j)).map(|p| p.end()).unwrap_or_default(),
            track.clips.get(i + 1).map_or(Time::MAX, |n| n.start),
        );
        let Some(c) = b.clip_mut(id) else { continue };
        let (old, used) = (c.duration, c.source_len());
        // La vitesse reste entre un centième et cent fois la normale.
        let limit = |d: Time| {
            if c.speed.frozen { d } else { d.min(rate.floor(used.scale(100, 1))).max(rate.snap(used.scale(1, 100))) }
                .max(one)
        };
        let (start, new) = match edge {
            Edge::Start => {
                let new = limit(c.end() - rate.snap(c.start + dt).max(lo));
                (c.end() - new, new)
            }
            Edge::End => (c.start, limit(rate.snap(c.end() + dt).min(hi) - c.start)),
        };
        rescale(c, old, new);
        c.start = start;
        settle(b, id);
    }
    Ok(Done::default())
}

/// Même contenu en `new` au lieu de `old` : vitesse, images clés et fondus suivent.
fn rescale(c: &mut Clip, old: Time, new: Time) {
    if old == new || old <= Time::ZERO {
        return;
    }
    if c.speed.ramp.is_empty() {
        let n = i128::from(c.speed.num) * i128::from(old.0);
        let d = i128::from(c.speed.den) * i128::from(new.0);
        (c.speed.num, c.speed.den) = reduce(n, d);
    } else {
        let k = old.0 as f64 / new.0 as f64;
        for key in &mut c.speed.ramp {
            key.v *= k;
            key.t = key.t.scale(new.0, old.0);
        }
    }
    for p in c.params_mut() {
        for k in &mut p.keys {
            k.t = k.t.scale(new.0, old.0);
        }
    }
    c.lead = c.lead.scale(new.0, old.0);
    c.duration = new;
}

/// Fraction réduite, ramenée à une taille raisonnable et à des vitesses utiles.
pub(super) fn reduce(n: i128, d: i128) -> (i64, i64) {
    if n <= 0 || d <= 0 {
        return (1, 1);
    }
    let (mut a, mut b) = (n, d);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let (mut n, mut d) = (n / a, d / a);
    while n > 1 << 40 || d > 1 << 40 {
        n >>= 1;
        d >>= 1;
    }
    let (n, d) = (n.max(1) as i64, d.max(1) as i64);
    if n / d >= SPEED_MAX as i64 {
        (SPEED_MAX as i64, 1)
    } else if d / n >= (1.0 / SPEED_MIN) as i64 {
        (1, (1.0 / SPEED_MIN) as i64)
    } else {
        (n, d)
    }
}

pub(super) fn split_at(b: &mut Bench, t: Time, ids: Option<&[Id]>) -> Result<Done> {
    let t = b.seq.rate.snap(t);
    let mut relink = Relink::default();
    let mut next = b.next;
    let mut right = Vec::new();
    let mut locked = false;
    for track in b.seq.tracks_mut() {
        let Some(c) = track.clips.iter().find(|c| c.start < t && t < c.end()) else { continue };
        if ids.is_some_and(|ids| !ids.contains(&c.id)) {
            continue;
        }
        if track.locked {
            locked = true;
            continue;
        }
        right.extend(Arc::make_mut(track).cut(t, &mut relink, &mut next));
    }
    b.next = next;
    match (right.is_empty(), locked) {
        (true, true) => Err(EditError::Locked),
        (true, false) => Err(EditError::Nothing),
        _ => Ok(Done::select(right)),
    }
}

pub(super) fn split_all(b: &mut Bench, mut times: Vec<Time>, ids: Vec<Id>) -> Result<Done> {
    let links: Vec<Id> = b.seq.clips().filter(|c| ids.contains(&c.id)).filter_map(|c| c.link).collect();
    let mut ids: Vec<Id> = b
        .seq
        .clips()
        .filter(|c| ids.contains(&c.id) || c.link.is_some_and(|l| links.contains(&l)))
        .map(|c| c.id)
        .collect();
    times.sort();
    let mut any = false;
    for t in times {
        // Un instant déjà coupé n'empêche pas les suivants.
        match split_at(b, t, Some(&ids)) {
            Ok(d) => {
                any = true;
                ids.extend(d.select.unwrap_or_default());
            }
            Err(EditError::Nothing) => {}
            Err(e) => return Err(e),
        }
    }
    if any { Ok(Done::select(vec![])) } else { Err(EditError::Nothing) }
}

pub(super) fn delete(b: &mut Bench, ids: &[Id], ripple: bool) -> Result<Done> {
    let ids = b.usable(ids)?;
    let gone = take(b, &ids);
    if ripple {
        for (x, y) in spans(gone.iter().map(|c| (c.2.start, c.2.end()))).into_iter().rev() {
            ripple_all(b, y, x - y);
        }
    }
    Ok(Done::select(vec![]))
}

pub(super) fn close_gap(b: &mut Bench, track: Id, t: Time) -> Result<Done> {
    let track = b.seq.tracks().find(|x| x.id == track).ok_or(EditError::Missing)?;
    if track.locked {
        return Err(EditError::Locked);
    }
    let (x, y) = track.gap(t).ok_or(EditError::Nothing)?;
    ripple_all(b, y, x - y);
    Ok(Done::default())
}

pub(super) fn remove_range(b: &mut Bench, x: Time, y: Time, ripple: bool) -> Result<Done> {
    let (x, y) = (b.seq.rate.snap(x.max(Time::ZERO)), b.seq.rate.snap(y));
    if x >= y {
        return Err(EditError::Nothing);
    }
    let mut relink = Relink::default();
    let mut next = b.next;
    for track in b.seq.tracks_mut().filter(|t| !t.locked && !(ripple && t.role == Role::Music)) {
        if !track.is_free(x, y) {
            Arc::make_mut(track).carve(x, y, &mut relink, &mut next);
        }
    }
    b.next = next;
    if ripple {
        ripple_all(b, y, x - y);
        (b.seq.mark_in, b.seq.mark_out) = (None, None);
    }
    Ok(Done { select: Some(vec![]), go: Some(x) })
}

pub(super) fn remove_ranges(b: &mut Bench, ranges: &[(Time, Time)]) -> Result<Done> {
    let all = spans(ranges.iter().copied());
    if all.is_empty() {
        return Err(EditError::Nothing);
    }
    for (x, y) in all.into_iter().rev() {
        // Un intervalle plus court qu'une image s'arrondit à rien : on l'ignore.
        let _ = remove_range(b, x, y, true);
    }
    Ok(Done::select(vec![]))
}

pub(super) fn tie(b: &mut Bench, ids: &[Id], on: bool, group: bool) -> Result<Done> {
    let ids = b.usable(ids)?;
    if on && ids.len() < 2 {
        return Err(EditError::Nothing);
    }
    let id = on.then(|| b.new_id());
    for i in ids {
        if let Some(c) = b.clip_mut(i) {
            if group { c.group = id } else { c.link = id }
        }
    }
    Ok(Done::default())
}

pub(super) fn speed(b: &mut Bench, ids: &[Id], num: i64, den: i64, reversed: bool, ripple: bool) -> Result<Done> {
    let ids = b.usable(ids)?;
    if num <= 0 || den <= 0 {
        return Err(EditError::BadValue);
    }
    let (num, den) = reduce(num.into(), den.into());
    retempo(b, &ids, ripple, |c| {
        let old = c.duration;
        let used = c.source_len();
        if c.speed.frozen {
            c.speed.reversed = reversed;
            return old;
        }
        c.speed = Speed { num, den, reversed, frozen: false, ramp: vec![] };
        let new = used.scale(den, num);
        for p in c.params_mut() {
            for k in &mut p.keys {
                k.t = k.t.scale(new.0, old.0.max(1));
            }
        }
        c.lead = c.lead.scale(new.0, old.0.max(1));
        new
    })
}

/// Change la durée de clips. La suite se décale, ou bien le clip s'arrête au suivant.
fn retempo(b: &mut Bench, ids: &[Id], ripple: bool, mut f: impl FnMut(&mut Clip) -> Time) -> Result<Done> {
    let rate = b.seq.rate;
    let mut moves: Vec<(Time, Time)> = Vec::new();
    for &id in ids {
        let Some((v, t, i)) = b.find(id) else { continue };
        let next = b.track(v, t).and_then(|t| t.clips.get(i + 1)).map_or(Time::MAX, |n| n.start);
        let Some(c) = b.clip_mut(id) else { continue };
        let old = c.end();
        // Jamais au-delà de la source : on arrondit vers le bas.
        let mut new = rate.floor(f(c) + Time(1)).max(rate.frame());
        if !ripple {
            new = new.min(next - c.start);
        }
        c.duration = new;
        moves.push((old, c.end() - old));
        settle(b, id);
    }
    // De droite à gauche : chaque décalage laisse en place ce qui reste à traiter. Un clip et son audio lié comptent
    // pour un.
    moves.sort();
    moves.dedup();
    if ripple {
        for (old, d) in moves.into_iter().rev() {
            ripple_all(b, old, d);
        }
    }
    straighten(b);
    Ok(Done::default())
}

/// Un clip d'une image, accéléré, demande plus que ce qu'il reste de source : il recule son point d'entrée.
fn settle(b: &mut Bench, id: Id) {
    let Some(len) = b.seq.clip(id).and_then(|c| b.source_len(c)) else { return };
    if let Some(c) = b.clip_mut(id) {
        if !lane::fits(c, Some(len)) {
            c.source_in = (len - c.source_len()).max(Time::ZERO);
        }
    }
}

/// Dernier filet : aucune opération ne rend une piste avec des clips qui se chevauchent.
fn straighten(b: &mut Bench) {
    for track in b.seq.tracks_mut() {
        if track.clips.windows(2).any(|w| matches!(w, [a, b] if b.start < a.end())) {
            Arc::make_mut(track).repair();
        }
    }
}

pub(super) fn ramp(b: &mut Bench, ids: &[Id], keys: Vec<Key>) -> Result<Done> {
    let ids = b.usable(ids)?;
    let mut p = crate::param::Param { v: 1.0, keys };
    p.repair();
    for k in &mut p.keys {
        k.v = k.v.clamp(SPEED_MIN, SPEED_MAX);
    }
    let lens: Vec<Option<Time>> = ids.iter().map(|&i| b.seq.clip(i).and_then(|c| b.source_len(c))).collect();
    let rate = b.seq.rate;
    let mut at = 0;
    retempo(b, &ids, true, |c| {
        let len = lens.get(ids.iter().position(|&i| i == c.id).unwrap_or(at)).copied().flatten();
        at += 1;
        let used = c.source_len();
        c.speed.ramp = p.keys.clone();
        c.speed.frozen = false;
        // On garde le contenu : la durée s'ajuste jusqu'à montrer la même portion de source.
        let (mut lo, mut hi) = (1, rate.frames_in(used).saturating_mul((1.0 / SPEED_MIN) as i64).max(2));
        while lo < hi {
            let mid = lo + (hi - lo + 1) / 2;
            c.duration = rate.time_of(mid);
            if c.source_len() <= used && lane::fits(c, len) { lo = mid } else { hi = mid - 1 }
        }
        rate.time_of(lo)
    })
}

pub(super) fn freeze(b: &mut Bench, id: Id, t: Time, duration: Time) -> Result<Done> {
    b.usable(&[id])?;
    let rate = b.seq.rate;
    let t = rate.floor(t);
    let duration = rate.snap(duration).max(rate.frame());
    let (v, i, _) = b.find(id).ok_or(EditError::Missing)?;
    let c = b.seq.clip(id).filter(|c| v && c.contains(t)).ok_or(EditError::Nothing)?;
    let mut still = Clip::clone(c);
    still.source_in = c.source_at(t);
    still.lead = c.local(t);
    still.speed = Speed { frozen: true, ..Speed::default() };
    still.start = t;
    still.duration = duration;
    (still.transition_in, still.transition_out) = (None, None);
    still.link = None;
    // Les réglages animés gardent leur valeur du moment.
    let at = still.lead;
    for p in still.params_mut() {
        p.flatten(at);
    }
    open(b, t, duration, &[(v, i)]);
    still.id = b.new_id();
    let id = still.id;
    if let Some(track) = b.track_mut(v, i) {
        track.put(still);
    }
    Ok(Done::select(vec![id]))
}
