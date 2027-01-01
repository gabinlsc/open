//! Les gestes de base sur une piste : creuser, poser, décaler, couper. Une piste reste toujours triée et sans
//! chevauchement ; tout le reste du montage s'écrit avec ces quelques fonctions.

use std::collections::HashMap;
use std::sync::Arc;

use crate::model::{Clip, Id, Track};
use crate::time::{FrameRate, Time};

/// Une source plus longue que nécessaire ne dépasse jamais un jour : borne des recherches.
const DAY: Time = Time::secs(86_400);

/// Rogne le début d'un clip de `d` (négatif : le rallonge). L'image affichée à chaque instant ne change pas.
pub fn trim_head(c: &mut Clip, d: Time) {
    let used = c.speed.advance(c.lead, c.lead + d);
    if !c.speed.reversed {
        c.source_in += used;
    }
    c.start += d;
    c.lead += d;
    c.duration -= d;
}

/// Rogne la fin d'un clip de `d` (négatif : le rallonge).
pub fn trim_tail(c: &mut Clip, d: Time) {
    let end = c.lead + c.duration;
    let used = c.speed.advance(end - d, end);
    if c.speed.reversed {
        c.source_in += used;
    }
    c.duration -= d;
}

/// Coupe un clip en deux à l'instant `t` (à l'intérieur). La partie droite n'a pas encore d'identifiant à elle.
pub fn split(c: &Clip, t: Time) -> (Clip, Clip) {
    let (mut a, mut b) = (c.clone(), c.clone());
    trim_tail(&mut a, c.end() - t);
    trim_head(&mut b, t - c.start);
    a.transition_out = None;
    a.sound.fade_out = Time::ZERO;
    b.transition_in = None;
    b.sound.fade_in = Time::ZERO;
    (a, b)
}

/// Le clip tient-il dans sa source, longue de `len` ?
pub fn fits(c: &Clip, len: Option<Time>) -> bool {
    match len {
        None => true,
        Some(len) => c.source_in >= Time::ZERO && c.source_in + c.source_len() <= len,
    }
}

/// Le plus grand nombre d'images dont on peut rallonger un clip (par le début ou la fin) sans sortir de sa source.
pub fn room(c: &Clip, len: Option<Time>, rate: FrameRate, head: bool) -> Time {
    if len.is_none() || c.speed.frozen {
        return DAY;
    }
    let ok = |n: i64| {
        let mut x = c.clone();
        let d = -rate.time_of(n);
        if head {
            trim_head(&mut x, d)
        } else {
            trim_tail(&mut x, d)
        }
        fits(&x, len)
    };
    let (mut lo, mut hi) = (0, rate.frame_at(DAY));
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        if ok(mid) { lo = mid } else { hi = mid - 1 }
    }
    rate.time_of(lo)
}

/// Donne de nouveaux liens et groupes à des clips copiés ou coupés, en gardant ensemble ceux qui l'étaient.
#[derive(Default)]
pub struct Relink {
    links: HashMap<Id, Id>,
    groups: HashMap<Id, Id>,
}

impl Relink {
    pub fn fresh(&mut self, c: &mut Clip, next_id: &mut Id) {
        c.id = *next_id;
        *next_id = next_id.saturating_add(1);
        let mut take = || {
            let id = *next_id;
            *next_id = next_id.saturating_add(1);
            id
        };
        c.link = c.link.map(|l| *self.links.entry(l).or_insert_with(&mut take));
        c.group = c.group.map(|g| *self.groups.entry(g).or_insert_with(&mut take));
    }
}

impl Track {
    /// Pose un clip dans un endroit libre.
    pub fn put(&mut self, c: Clip) {
        let i = self.clips.partition_point(|o| o.start < c.start);
        self.clips.insert(i, Arc::new(c));
    }

    pub fn is_free(&self, a: Time, b: Time) -> bool {
        let i = self.clips.partition_point(|c| c.end() <= a);
        self.clips.get(i).is_none_or(|c| c.start >= b)
    }

    /// Vide l'intervalle : ce qui dépasse est rogné, un clip plus long est coupé en deux.
    pub fn carve(&mut self, a: Time, b: Time, relink: &mut Relink, next_id: &mut Id) {
        if a >= b || self.is_free(a, b) {
            return;
        }
        let mut out = Vec::with_capacity(self.clips.len() + 1);
        for c in self.clips.drain(..) {
            if c.end() <= a || c.start >= b {
                out.push(c);
                continue;
            }
            if c.start < a {
                let mut left = Clip::clone(&c);
                let cut = left.end() - a;
                trim_tail(&mut left, cut);
                left.transition_out = None;
                out.push(Arc::new(left));
            }
            if c.end() > b {
                let mut right = Clip::clone(&c);
                trim_head(&mut right, b - c.start);
                right.transition_in = None;
                if c.start < a {
                    relink.fresh(&mut right, next_id);
                }
                out.push(Arc::new(right));
            }
        }
        self.clips = out;
    }

    /// Coupe à l'instant `t` le clip qui s'y trouve. Rend l'identifiant de la partie droite.
    pub fn cut(&mut self, t: Time, relink: &mut Relink, next_id: &mut Id) -> Option<Id> {
        let i = self.clips.iter().position(|c| c.start < t && t < c.end())?;
        let (a, mut b) = split(self.clips.get(i)?, t);
        relink.fresh(&mut b, next_id);
        let id = b.id;
        self.clips.splice(i..=i, [Arc::new(a), Arc::new(b)]);
        Some(id)
    }

    /// Décale de `d` tous les clips qui commencent à `t` ou après. Vers la gauche, un clip gêné s'arrête contre le
    /// précédent : un raccord ne détruit jamais rien sur les autres pistes.
    pub fn ripple(&mut self, t: Time, d: Time) {
        if d.is_zero() {
            return;
        }
        let mut wall = Time::ZERO;
        let floor = if d < Time::ZERO { (t + d).max(Time::ZERO) } else { Time::ZERO };
        for c in &mut self.clips {
            let start = if d > Time::ZERO {
                if c.start >= t { c.start + d } else { c.start }
            } else if c.start >= t {
                (c.start + d).max(wall)
            } else if c.start > floor {
                // Dans la partie retirée : on se range au plus près.
                floor.max(wall)
            } else {
                c.start
            };
            if start != c.start {
                Arc::make_mut(c).start = start;
            }
            wall = c.end();
        }
    }

    /// Longueur du vide qui contient `t`, s'il est suivi d'un clip.
    pub fn gap(&self, t: Time) -> Option<(Time, Time)> {
        let i = self.clips.partition_point(|c| c.end() <= t);
        let next = self.clips.get(i)?;
        if next.start <= t {
            return None;
        }
        let from = i.checked_sub(1).and_then(|j| self.clips.get(j)).map(|c| c.end()).unwrap_or_default();
        Some((from, next.start))
    }

    /// Remet la piste en ordre : fichier abîmé ou écrit à la main.
    pub fn repair(&mut self) {
        self.clips.retain(|c| c.duration > Time::ZERO);
        self.clips.sort_by_key(|c| c.start);
        let mut wall = Time::ZERO;
        for c in &mut self.clips {
            if c.start < wall {
                Arc::make_mut(c).start = wall;
            }
            wall = c.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::{Ease, Key};

    fn clip(id: Id, start: i64, len: i64) -> Clip {
        Clip { id, start: Time::secs(start), duration: Time::secs(len), source_in: Time::secs(100), ..Clip::default() }
    }
    fn track(clips: &[(i64, i64)]) -> Track {
        let mut t = Track::default();
        for (i, &(s, l)) in clips.iter().enumerate() {
            t.put(clip(i as Id + 1, s, l));
        }
        t
    }
    fn spans(t: &Track) -> Vec<(i64, i64)> {
        t.clips.iter().map(|c| (c.start.0 / Time::secs(1).0, c.end().0 / Time::secs(1).0)).collect()
    }

    #[test]
    fn splitting_never_changes_what_is_shown() {
        for reversed in [false, true] {
            for ramp in [
                vec![],
                vec![
                    Key { t: Time::ZERO, v: 0.5, ease: Ease::Linear },
                    Key { t: Time::secs(8), v: 2.0, ease: Ease::Linear },
                ],
            ] {
                let mut c = clip(1, 2, 8);
                c.speed.num = 3;
                c.speed.den = 2;
                c.speed.reversed = reversed;
                c.speed.ramp = ramp;
                let (a, b) = split(&c, Time::millis(5100));
                assert_eq!((a.start, a.end(), b.start, b.end()), (c.start, b.start, a.end(), c.end()));
                for ms in [2000, 3000, 5000] {
                    assert!((a.source_at(Time::millis(ms)) - c.source_at(Time::millis(ms))).abs() < Time::millis(3));
                    let later = Time::millis(ms + 4000);
                    assert!((b.source_at(later) - c.source_at(later)).abs() < Time::millis(3), "{reversed} {ms}");
                }
                assert_eq!(b.local(Time::secs(9)), c.local(Time::secs(9)));
            }
        }
    }

    #[test]
    fn carving_trims_and_splits() {
        let mut t = track(&[(0, 4), (4, 10), (20, 2)]);
        let mut next = 50;
        t.carve(Time::secs(2), Time::secs(6), &mut Relink::default(), &mut next);
        assert_eq!(spans(&t), [(0, 2), (6, 14), (20, 22)]);
        t.carve(Time::secs(8), Time::secs(9), &mut Relink::default(), &mut next);
        assert_eq!(spans(&t), [(0, 2), (6, 8), (9, 14), (20, 22)]);
        assert_eq!(t.clips[2].id, 50);
        assert_eq!(t.clips[2].source_in, Time::secs(105));
    }

    #[test]
    fn a_ripple_never_overlaps() {
        let mut t = track(&[(0, 4), (5, 2), (7, 1), (12, 3)]);
        t.ripple(Time::secs(7), -Time::secs(3));
        assert_eq!(spans(&t), [(0, 4), (4, 6), (6, 7), (9, 12)]);
        t.ripple(Time::secs(6), Time::secs(2));
        assert_eq!(spans(&t), [(0, 4), (4, 6), (8, 9), (11, 14)]);
    }

    #[test]
    fn room_stops_at_the_source() {
        let mut c = clip(1, 10, 4);
        c.source_in = Time::secs(3);
        let r = FrameRate::new(25, 1);
        let len = Some(Time::secs(9));
        assert_eq!(room(&c, len, r, true), Time::secs(3));
        assert_eq!(room(&c, len, r, false), Time::secs(2));
        c.speed.reversed = true;
        assert_eq!(room(&c, len, r, true), Time::secs(2));
        c.speed.reversed = false;
        c.speed.num = 1;
        c.speed.den = 2;
        assert_eq!(room(&c, len, r, false), Time::secs(8));
    }
}
