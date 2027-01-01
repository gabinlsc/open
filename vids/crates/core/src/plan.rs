//! Que montrer à un instant donné ? L'aperçu et l'export posent tous deux la question ici, et reçoivent la même réponse.

use std::sync::Arc;

use crate::model::*;
use crate::time::Time;

/// Une image à composer, de bas en haut.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub background: String,
    pub items: Vec<Item>,
    /// Sous-titre à incruster.
    pub caption: Option<(String, Arc<Title>, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Layer(Layer),
    /// Les effets de ce clip s'appliquent à tout ce qui est déjà composé.
    Adjust(Layer),
    /// `progress` va de 0 à 1. Un côté absent est transparent.
    Transition {
        kind: String,
        progress: f64,
        from: Option<Layer>,
        to: Option<Layer>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub clip: Arc<Clip>,
    /// Temps des images clés.
    pub u: Time,
    /// Temps depuis le début du clip, et durée totale : mouvements de titre, générique.
    pub since: Time,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// Image d'un média à cet instant.
    Media {
        media: Id,
        t: Time,
    },
    Nested(Box<Picture>),
    /// Titre, forme, couleur : tout est dans le clip.
    Drawn,
}

/// Une vidéo sur 24 images par seconde ne se range pas toujours exactement sur nos images : un conteneur peut arrondir
/// ses dates à la milliseconde. On vise donc un peu après le début de l'image.
const AIM: Time = Time::millis(2);

/// Imbrication maximale : au-delà, un projet abîmé.
const DEPTH: u32 = 16;

/// Ce qui occupe une piste à un instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot<'a> {
    Clip(&'a Arc<Clip>),
    Between { kind: &'a str, from: Option<&'a Arc<Clip>>, to: Option<&'a Arc<Clip>>, a: Time, b: Time },
}

/// Fondu à une extrémité d'un clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side<'a> {
    pub kind: &'a str,
    pub a: Time,
    pub b: Time,
    /// Un autre clip est de l'autre côté.
    pub joined: bool,
}

impl Track {
    /// Transition au début du clip `i` : à cheval sur la coupe si un clip le touche.
    pub fn side_in(&self, i: usize) -> Option<Side<'_>> {
        let c = self.clips.get(i)?;
        let t = c.transition_in.as_ref()?;
        match i.checked_sub(1).and_then(|j| self.clips.get(j)).filter(|p| p.end() == c.start) {
            Some(p) => {
                let half = t.duration.scale(1, 2).min(p.duration).min(c.duration);
                Some(Side { kind: &t.kind, a: c.start - half, b: c.start + half, joined: true })
            }
            None => Some(Side { kind: &t.kind, a: c.start, b: c.start + t.duration.min(c.duration), joined: false }),
        }
    }

    /// Transition à la fin du clip `i`. Contre un autre clip, c'est celle du suivant.
    pub fn side_out(&self, i: usize) -> Option<Side<'_>> {
        let c = self.clips.get(i)?;
        if self.clips.get(i + 1).is_some_and(|n| n.start == c.end()) {
            return self.side_in(i + 1);
        }
        let t = c.transition_out.as_ref()?;
        Some(Side { kind: &t.kind, a: c.end() - t.duration.min(c.duration), b: c.end(), joined: false })
    }

    pub fn spot(&self, t: Time) -> Option<Spot<'_>> {
        let i = self.clips.partition_point(|c| c.end() <= t);
        // Le clip présent, puis le suivant : sa transition peut déjà avoir commencé.
        if let Some(c) = self.clips.get(i) {
            if c.start <= t {
                if let Some(s) = self.side_in(i).filter(|s| s.a <= t && t < s.b) {
                    let from = if s.joined { i.checked_sub(1).and_then(|j| self.clips.get(j)) } else { None };
                    return Some(Spot::Between { kind: s.kind, from, to: Some(c), a: s.a, b: s.b });
                }
                if let Some(s) = self.side_out(i).filter(|s| s.a <= t && t < s.b) {
                    let to = if s.joined { self.clips.get(i + 1) } else { None };
                    return Some(Spot::Between { kind: s.kind, from: Some(c), to, a: s.a, b: s.b });
                }
                return Some(Spot::Clip(c));
            }
        }
        None
    }
}

/// Image d'une séquence à l'instant `t`.
pub fn picture(p: &Project, id: Id, t: Time) -> Option<Picture> {
    build(p, p.sequence(id)?, t, None, 0)
}

/// Toutes les caméras côte à côte, pour choisir.
#[derive(Debug, Clone, PartialEq)]
pub struct Angles {
    pub picture: Picture,
    /// Case de chaque caméra : gauche, haut, largeur, hauteur, de 0 à 1.
    pub cells: Vec<[f64; 4]>,
    pub shown: u32,
}

/// Le plan multicaméra du dessus à cet instant : celui que `CutAngle` coupe.
pub fn angle_clip(s: &Sequence, t: Time) -> Option<&Arc<Clip>> {
    s.video
        .iter()
        .rev()
        .filter(|t| !t.locked)
        .filter_map(|track| track.at(t))
        .find(|c| matches!(c.content, Content::Angle { .. }))
}

pub fn angles(p: &Project, id: Id, t: Time) -> Option<Angles> {
    let s = p.sequence(id)?;
    let c = angle_clip(s, t)?;
    let Content::Angle { sequence, angle } = c.content else { return None };
    let inner = p.sequence(sequence)?;
    let count = inner.video.len().min(16);
    let side = (1..=4).find(|n| n * n >= count)?;
    let (mut items, mut cells) = (vec![], vec![]);
    let rows = count.div_ceil(side);
    // Les bandes vides se partagent en haut et en bas.
    let top = (side - rows) as f64 / 2.0;
    for i in 0..count {
        let size = 1.0 / side as f64;
        let (x, y) = ((i % side) as f64 * size, ((i / side) as f64 + top) * size);
        cells.push([x, y, size, size]);
        let Some(pic) = build(p, inner, source_time(s, c, t), Some(i as u32), 1) else { continue };
        let mut view = Clip::default();
        view.look.fit = Fit::Contain;
        view.look.scale = (size * 98.0).into();
        view.look.x = ((x + size / 2.0 - 0.5) * 100.0).into();
        view.look.y = ((y + size / 2.0 - 0.5) * 100.0).into();
        items.push(Item::Layer(Layer {
            clip: Arc::new(view),
            u: Time::ZERO,
            since: Time::ZERO,
            what: What::Nested(Box::new(pic)),
        }));
    }
    let picture = Picture { width: s.width, height: s.height, background: "#000000".into(), items, caption: None };
    Some(Angles { picture, cells, shown: angle })
}

fn build(p: &Project, s: &Sequence, t: Time, angle: Option<u32>, depth: u32) -> Option<Picture> {
    if depth > DEPTH {
        return None;
    }
    let mut items = Vec::new();
    for (i, track) in s.video.iter().enumerate() {
        if match angle {
            Some(a) => a as usize != i,
            None => !s.visible(track),
        } {
            continue;
        }
        match track.spot(t) {
            None => {}
            Some(Spot::Clip(c)) => {
                if let Some(l) = layer(p, s, c, t, depth) {
                    items.push(if c.content == Content::Adjustment { Item::Adjust(l) } else { Item::Layer(l) });
                }
            }
            Some(Spot::Between { kind, from, to, a, b }) => {
                let progress = (t - a).0 as f64 / (b - a).0.max(1) as f64;
                let get = |c: Option<&Arc<Clip>>| c.and_then(|c| layer(p, s, c, t, depth));
                items.push(Item::Transition { kind: kind.into(), progress, from: get(from), to: get(to) });
            }
        }
    }
    let list = &s.captions;
    let caption = list
        .items
        .iter()
        .find(|c| !list.hidden && c.start <= t && t < c.end && !c.text.trim().is_empty())
        .map(|c| (c.text.clone(), list.style.clone(), list.bottom));
    Some(Picture { width: s.width, height: s.height, background: s.background.clone(), items, caption })
}

fn layer(p: &Project, s: &Sequence, c: &Arc<Clip>, t: Time, depth: u32) -> Option<Layer> {
    if c.disabled {
        return None;
    }
    let what = match &c.content {
        Content::Media { media } => What::Media { media: *media, t: source_time(s, c, t) },
        Content::Sequence { sequence } => {
            What::Nested(Box::new(build(p, p.sequence(*sequence)?, source_time(s, c, t), None, depth + 1)?))
        }
        Content::Angle { sequence, angle } => {
            What::Nested(Box::new(build(p, p.sequence(*sequence)?, source_time(s, c, t), Some(*angle), depth + 1)?))
        }
        _ => What::Drawn,
    };
    Some(Layer { clip: c.clone(), u: c.local(t), since: t - c.start, what })
}

/// Instant du média montré à `t`. En lecture inversée, l'image couvre ce qui précède, pas ce qui suit.
fn source_time(s: &Sequence, c: &Clip, t: Time) -> Time {
    let t = if c.speed.reversed && !c.speed.frozen { t + s.rate.frame() } else { t };
    (c.source_at(t) + AIM).max(Time::ZERO)
}

/// Médias nécessaires autour d'un instant, avec leur date : de quoi préparer la suite pendant la lecture.
pub fn needs(pic: &Picture, out: &mut Vec<(Id, Time)>) {
    let mut one = |l: &Layer| match &l.what {
        What::Media { media, t } => out.push((*media, *t)),
        What::Nested(p) => needs(p, out),
        What::Drawn => {}
    };
    for i in &pic.items {
        match i {
            Item::Layer(l) => one(l),
            Item::Adjust(_) => {}
            Item::Transition { from, to, .. } => from.iter().chain(to).for_each(&mut one),
        }
    }
}

/// La même image, sans l'étalonnage à gauche et avec à droite.
pub fn compare(p: Picture) -> Picture {
    fn bare(l: &mut Layer) {
        let color = |e: &crate::Effect| crate::effects::is_color(&e.kind);
        if l.clip.effects.iter().any(color) {
            Arc::make_mut(&mut l.clip).effects.retain(|e| !color(e));
        }
        if let What::Nested(p) = &mut l.what {
            strip(p);
        }
    }
    fn strip(p: &mut Picture) {
        for i in &mut p.items {
            match i {
                Item::Layer(l) | Item::Adjust(l) => bare(l),
                Item::Transition { from, to, .. } => from.iter_mut().chain(to).for_each(bare),
            }
        }
    }
    let mut before = p.clone();
    strip(&mut before);
    let (width, height, background) = (p.width, p.height, p.background.clone());
    let side = |p: Picture| {
        Some(Layer {
            clip: Arc::new(Clip::default()),
            u: Time::ZERO,
            since: Time::ZERO,
            what: What::Nested(Box::new(p)),
        })
    };
    let split = Item::Transition { kind: "wipe_left".into(), progress: 0.5, from: side(before), to: side(p) };
    Picture { width, height, background, items: vec![split], caption: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::FrameRate;

    fn clip(id: Id, start: i64, len: i64) -> Clip {
        Clip {
            id,
            start: Time::secs(start),
            duration: Time::secs(len),
            content: Content::Media { media: id },
            ..Clip::default()
        }
    }
    fn project(clips: Vec<Clip>) -> Project {
        let mut p = Project::default();
        let id = p.active;
        let s = p.sequence_mut(id).unwrap();
        s.rate = FrameRate::new(25, 1);
        for c in clips {
            Arc::make_mut(&mut s.video[0]).put(c);
        }
        p
    }

    #[test]
    fn a_transition_straddles_the_cut() {
        let mut b = clip(2, 4, 4);
        b.transition_in = Some(Transition { kind: "dissolve".into(), duration: Time::secs(2) });
        b.transition_out = Some(Transition { kind: "black".into(), duration: Time::secs(1) });
        b.source_in = Time::secs(10);
        let p = project(vec![clip(1, 0, 4), b]);
        let at = |ms| picture(&p, p.active, Time::millis(ms)).unwrap().items;
        assert!(matches!(at(2900)[..], [Item::Layer(_)]));
        match &at(3500)[..] {
            [Item::Transition { progress, from: Some(a), to: Some(b), .. }] => {
                assert!((progress - 0.25).abs() < 1e-9);
                assert_eq!(a.what, What::Media { media: 1, t: Time::millis(3502) });
                assert_eq!(b.what, What::Media { media: 2, t: Time::millis(9502) });
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&at(4500)[..], [Item::Transition { progress, .. }] if (progress - 0.75).abs() < 1e-9));
        assert!(matches!(at(6000)[..], [Item::Layer(_)]));
        assert!(matches!(&at(7500)[..], [Item::Transition { from: Some(_), to: None, kind, .. }] if kind == "black"));
        assert!(at(8000).is_empty());
    }

    #[test]
    fn angles_sit_side_by_side() {
        let mut p = Project::default();
        let mut cam = Sequence { id: 50, multicam: true, ..Sequence::default() };
        cam.video = (0..3)
            .map(|i| {
                let mut t = Track::new(60 + i, "cam");
                t.put(clip(i, 0, 10));
                Arc::new(t)
            })
            .collect();
        p.sequences.push(Arc::new(cam));
        let id = p.active;
        assert!(angles(&p, id, Time::ZERO).is_none());
        let c = Clip { content: Content::Angle { sequence: 50, angle: 2 }, ..clip(9, 0, 5) };
        Arc::make_mut(&mut p.sequence_mut(id).unwrap().video[0]).put(c);
        let a = angles(&p, id, Time::secs(1)).unwrap();
        assert_eq!((a.shown, a.picture.items.len()), (2, 3));
        assert_eq!(a.cells, [[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 0.5, 0.5], [0.0, 0.5, 0.5, 0.5]]);
        assert_eq!(a.picture.items[1..2].len(), 1);
    }

    #[test]
    fn hidden_and_disabled_things_stay_out() {
        let mut p = project(vec![clip(1, 0, 4)]);
        let id = p.active;
        assert_eq!(picture(&p, id, Time::ZERO).unwrap().items.len(), 1);
        Arc::make_mut(&mut p.sequence_mut(id).unwrap().video[0]).muted = true;
        assert_eq!(picture(&p, id, Time::ZERO).unwrap().items.len(), 0);
        let mut c = clip(1, 0, 4);
        c.disabled = true;
        assert!(picture(&project(vec![c]), 1, Time::ZERO).unwrap().items.is_empty());
    }

    #[test]
    fn reversed_clips_start_on_their_last_frame() {
        let mut c = clip(1, 0, 4);
        c.speed.reversed = true;
        let p = project(vec![c]);
        let mut n = vec![];
        needs(&picture(&p, 1, Time::ZERO).unwrap(), &mut n);
        needs(&picture(&p, 1, Time::millis(3960)).unwrap(), &mut n);
        assert_eq!(n, [(1, Time::millis(3962)), (1, Time::millis(2))]);
    }
}
