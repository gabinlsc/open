//! Le cache de rendu : des morceaux de montage déjà composés, à relire tels quels quand la machine ne suit pas. Chaque
//! morceau porte l'empreinte de tout ce qui le fabrique : rien à invalider, un morceau changé change de nom.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use openvids_core::plan::{Item, Layer, Picture, What};
use openvids_core::{Clip, Content, Id, Media, MediaKind, Project, Sequence, Time, Track};

/// Longueur d'un morceau.
const PIECE: Time = Time::secs(4);
const DEPTH: u32 = 16;
/// Les morceaux rendus passent par la même réserve que les médias, sous des numéros à part.
const MARK: Id = 1 << 31;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub a: Time,
    pub b: Time,
    pub hash: u64,
    /// Demande du travail à chaque image : effets, superpositions, imbrications.
    pub heavy: bool,
}

pub fn id_of(rank: usize) -> Id {
    rank as Id | MARK
}

pub fn is_render(id: Id) -> bool {
    id & MARK != 0
}

/// L'image d'un morceau déjà rendu.
pub fn picture(s: &Sequence, p: &Piece, media: Id, t: Time) -> Picture {
    let what = What::Media { media, t: t - p.a + Time::millis(2) };
    let layer = Layer { clip: Arc::new(Clip::default()), u: Time::ZERO, since: Time::ZERO, what };
    Picture {
        width: s.width,
        height: s.height,
        background: s.background.clone(),
        items: vec![Item::Layer(layer)],
        caption: None,
    }
}

struct Prints<'a> {
    project: &'a Project,
    clips: HashMap<*const Clip, (u64, bool)>,
    sequences: HashMap<Id, u64>,
}

fn print(v: &impl serde::Serialize) -> u64 {
    let mut h = DefaultHasher::new();
    serde_json::to_vec(v).unwrap_or_default().hash(&mut h);
    h.finish()
}

impl Prints<'_> {
    fn clip(&mut self, c: &Arc<Clip>, depth: u32) -> (u64, bool) {
        if let Some(r) = self.clips.get(&Arc::as_ptr(c)) {
            return *r;
        }
        let mut h = DefaultHasher::new();
        // Ce qui ne se voit pas ne compte pas.
        let bare = Clip {
            id: 0,
            name: String::new(),
            start: Time::ZERO,
            label: None,
            link: None,
            group: None,
            sound: Default::default(),
            ..Clip::clone(c)
        };
        print(&bare).hash(&mut h);
        let mut heavy = !c.effects.is_empty()
            || !c.speed.ramp.is_empty()
            || c.transition_in.is_some()
            || c.transition_out.is_some()
            || c.content == Content::Adjustment;
        match &c.content {
            Content::Media { media } => {
                if let Some(m) = self.project.media(*media) {
                    let bare = Media {
                        name: String::new(),
                        relative: None,
                        mark_in: None,
                        mark_out: None,
                        bin: None,
                        ..Media::clone(m)
                    };
                    print(&bare).hash(&mut h);
                    heavy |= m.video.as_ref().is_some_and(super::backstage::heavy);
                }
            }
            Content::Sequence { sequence } | Content::Angle { sequence, .. } => {
                heavy = true;
                self.sequence(*sequence, depth + 1).hash(&mut h);
            }
            _ => {}
        }
        let r = (h.finish(), heavy);
        self.clips.insert(Arc::as_ptr(c), r);
        r
    }

    fn sequence(&mut self, id: Id, depth: u32) -> u64 {
        if let Some(h) = self.sequences.get(&id) {
            return *h;
        }
        let mut h = DefaultHasher::new();
        if let Some(s) = self.project.sequence(id).filter(|_| depth < DEPTH).cloned() {
            frame(&s).hash(&mut h);
            print(&s.captions).hash(&mut h);
            for t in &s.video {
                (t.muted, t.solo).hash(&mut h);
                for c in &t.clips {
                    (c.start.0, self.clip(c, depth).0).hash(&mut h);
                }
            }
        }
        let h = h.finish();
        self.sequences.insert(id, h);
        h
    }
}

fn frame(s: &Sequence) -> (u32, u32, u32, u32, &str) {
    (s.width, s.height, s.rate.num, s.rate.den, &s.background)
}

/// Clips qui comptent entre `a` et `b`, voisins compris quand leur transition déborde jusque-là.
fn around(t: &Track, a: Time, b: Time) -> &[Arc<Clip>] {
    let mut i = t.clips.partition_point(|c| c.end() <= a);
    let mut j = t.clips.partition_point(|c| c.start < b);
    if i > 0 && t.side_in(i).is_some_and(|s| s.joined && s.b > a) {
        i -= 1;
    }
    if t.side_in(j).is_some_and(|s| s.joined && s.a < b) {
        j += 1;
    }
    t.clips.get(i..j.max(i)).unwrap_or_default()
}

/// Découpe une séquence en morceaux, avec leur empreinte.
pub fn pieces(p: &Project, id: Id) -> Vec<Piece> {
    let Some(s) = p.sequence(id) else { return vec![] };
    let mut prints = Prints { project: p, clips: HashMap::new(), sequences: HashMap::new() };
    let frames = s.rate.frames_in(PIECE).max(1);
    let end = s.duration();
    let mut out = vec![];
    let mut n = 0;
    loop {
        let (a, b) = (s.rate.time_of(n), s.rate.time_of(n + frames).min(end));
        if a >= end || b <= a {
            return out;
        }
        n += frames;
        let mut h = DefaultHasher::new();
        frame(s).hash(&mut h);
        (b - a).0.hash(&mut h);
        let (mut heavy, mut layers) = (false, 0);
        for t in s.video.iter().filter(|t| s.visible(t)) {
            let list = around(t, a, b);
            // Un titre ou une photo par-dessus ne coûte presque rien ; deux vidéos à décoder, si.
            layers += usize::from(list.iter().any(|c| c.start < b && c.end() > a && !c.disabled && films(p, c)));
            "piste".hash(&mut h);
            for c in list {
                let (hash, big) = prints.clip(c, 0);
                (c.start - a).0.hash(&mut h);
                hash.hash(&mut h);
                heavy |= big;
            }
        }
        if !s.captions.hidden {
            let mut any = false;
            for c in s.captions.items.iter().filter(|c| c.start < b && c.end > a) {
                ((c.start - a).0, (c.end - a).0, &c.text).hash(&mut h);
                any = true;
            }
            if any {
                (print(&s.captions.style), s.captions.bottom.to_bits()).hash(&mut h);
            }
        }
        out.push(Piece { a, b, hash: h.finish(), heavy: heavy || layers > 1 });
    }
}

fn films(p: &Project, c: &Clip) -> bool {
    match &c.content {
        Content::Media { media } => p.media(*media).is_some_and(|m| m.kind == MediaKind::Video),
        Content::Sequence { .. } | Content::Angle { .. } => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openvids_core::edit::{Op, Target, apply};

    fn project() -> Project {
        let mut p = Project::default();
        let id = p.active;
        let s = p.sequence_mut(id).unwrap();
        for (n, start) in [(10, 0), (11, 6), (12, 12)] {
            let c = Clip {
                id: n,
                start: Time::secs(start),
                duration: Time::secs(6),
                content: Content::Solid { color: format!("#0000{n}") },
                ..Clip::default()
            };
            Arc::make_mut(&mut s.video[0]).put(c);
        }
        p.next_id = 100;
        p
    }

    #[test]
    fn only_what_changed_gets_a_new_print() {
        let mut p = project();
        let a = pieces(&p, p.active);
        assert_eq!(a.len(), 5);
        assert_eq!((a[4].a, a[4].b), (Time::secs(16), Time::secs(18)));
        // Le son et les noms ne se voient pas.
        let sound = Op::Set { target: Target::Clip { id: 12 }, path: "sound.gain".into(), t: Time::ZERO, v: -6.0 };
        apply(&mut p, sound).unwrap();
        assert_eq!(pieces(&p, p.active), a);
        let look = Op::Set { target: Target::Clip { id: 12 }, path: "look.scale".into(), t: Time::ZERO, v: 50.0 };
        apply(&mut p, look).unwrap();
        let b = pieces(&p, p.active);
        let same: Vec<bool> = a.iter().zip(&b).map(|(a, b)| a == b).collect();
        assert_eq!(same, [true, true, true, false, false]);
    }

    #[test]
    fn a_change_inside_a_nested_sequence_is_seen_outside() {
        let mut p = project();
        apply(&mut p, Op::Nest { ids: vec![10, 11], name: "Dedans".into() }).unwrap();
        let (outer, inner) = (p.active, p.sequences.iter().map(|s| s.id).max().unwrap());
        let a = pieces(&p, outer);
        assert!(a[0].heavy);
        Arc::make_mut(&mut p.sequence_mut(inner).unwrap().video[0]).muted = true;
        let b = pieces(&p, outer);
        assert_ne!(a[0].hash, b[0].hash);
        assert_eq!(a[4], b[4]);
    }
}
