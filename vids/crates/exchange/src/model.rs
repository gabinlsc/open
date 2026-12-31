use std::collections::BTreeMap;

use openvids_core::{Clip, Content, FrameRate, Id, MediaKind, Project, Role, Sequence, Time};

/// Un fichier dont le montage se sert.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct File {
    pub name: String,
    pub path: String,
    pub duration: Time,
    pub image: bool,
    /// Taille et cadence, si on les connaît.
    pub video: Option<(u32, u32, FrameRate)>,
    /// Fréquence et nombre de voies.
    pub audio: Option<(u32, u32)>,
    /// Code temporel de la première image, posé par la caméra.
    pub origin: Time,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub name: String,
    pub file: usize,
    pub start: Time,
    pub duration: Time,
    /// Depuis le début du fichier.
    pub source_in: Time,
    /// Fraction ; 2/1 va deux fois plus vite.
    pub speed: (i64, i64),
    pub reversed: bool,
    pub frozen: bool,
    pub off: bool,
    /// Fondu au début, à cheval sur la coupe si un autre clip la touche ; à la fin, seulement si aucun ne suit.
    pub fade_in: Option<Time>,
    pub fade_out: Option<Time>,
    /// En décibels.
    pub gain: f64,
    /// En pour cent.
    pub opacity: f64,
    /// En pour cent de la taille ajustée au cadre.
    pub scale: f64,
    /// En degrés.
    pub rotation: f64,
    /// Les clips au même numéro bougent ensemble.
    pub link: Option<u32>,
}

impl Default for Cut {
    fn default() -> Self {
        Cut {
            name: String::new(),
            file: 0,
            start: Time::ZERO,
            duration: Time::ZERO,
            source_in: Time::ZERO,
            speed: (1, 1),
            reversed: false,
            frozen: false,
            off: false,
            fade_in: None,
            fade_out: None,
            gain: 0.0,
            opacity: 100.0,
            scale: 100.0,
            rotation: 0.0,
            link: None,
        }
    }
}

impl Cut {
    pub fn end(&self) -> Time {
        self.start + self.duration
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lane {
    pub name: String,
    pub muted: bool,
    pub music: bool,
    pub cuts: Vec<Cut>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mark {
    pub t: Time,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Montage {
    pub name: String,
    pub rate: FrameRate,
    /// Zéro si le format ne le dit pas.
    pub width: u32,
    pub height: u32,
    pub files: Vec<File>,
    /// De bas en haut.
    pub video: Vec<Lane>,
    pub audio: Vec<Lane>,
    pub marks: Vec<Mark>,
}

/// Ce que les autres logiciels ne recevront pas, et combien de fois.
pub type Left = BTreeMap<&'static str, usize>;

/// Taille d'une image ajustée au cadre, par rapport à sa taille réelle.
pub fn fitted(file: &File, m: &Montage) -> f64 {
    match file.video {
        Some((w, h, _)) if w > 0 && h > 0 && m.width > 0 && m.height > 0 => {
            (f64::from(m.width) / f64::from(w)).min(f64::from(m.height) / f64::from(h))
        }
        _ => 1.0,
    }
}

impl Montage {
    pub fn from_project(p: &Project, s: &Sequence) -> (Montage, Left) {
        let mut left = Left::new();
        let mut files: Vec<File> = vec![];
        // Ici, la musique s'arrête avec le film. Ailleurs, elle le rallongerait : on la coupe où on l'entend finir.
        let end = s.duration();
        let mut known: BTreeMap<Id, usize> = BTreeMap::new();
        let mut lanes = |list: &[std::sync::Arc<openvids_core::Track>], video: bool| -> Vec<Lane> {
            let mut out: Vec<Lane> = list
                .iter()
                .map(|t| Lane {
                    name: t.name.clone(),
                    muted: t.muted,
                    music: t.role == Role::Music,
                    cuts: t
                        .clips
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| {
                            let Some(m) = c.media().and_then(|id| p.media(id)) else {
                                let what = match c.content {
                                    Content::Title { .. } => "titres",
                                    Content::Sequence { .. } | Content::Angle { .. } => "séquences imbriquées",
                                    Content::Adjustment => "calques de réglage",
                                    _ => "formes et fonds",
                                };
                                *left.entry(what).or_default() += 1;
                                return None;
                            };
                            let file = *known.entry(m.id).or_insert_with(|| {
                                files.push(File {
                                    name: m.name.clone(),
                                    path: m.path.clone(),
                                    duration: m.duration,
                                    image: m.kind == MediaKind::Image,
                                    video: m.video.as_ref().map(|v| (v.width, v.height, v.rate)),
                                    audio: m.audio.as_ref().map(|a| (a.rate, a.channels)),
                                    origin: Time::ZERO,
                                });
                                files.len() - 1
                            });
                            let mut x = cut(c, file, video, &mut left);
                            if t.role == Role::Music && x.end() > end {
                                x.duration = end - x.start;
                                x.fade_out = None;
                            }
                            // Un son qui monte ou descend tout seul : les autres y voient un fondu, tant que rien ne le touche.
                            let before =
                                i.checked_sub(1).and_then(|i| t.clips.get(i)).is_some_and(|p| p.end() == c.start);
                            let after = t.clips.get(i + 1).is_some_and(|n| n.start == c.end());
                            let some = |d: Time| (!video && d > Time::ZERO).then_some(d);
                            x.fade_in = x.fade_in.or(some(c.sound.fade_in).filter(|_| !before));
                            x.fade_out = x.fade_out.or(some(c.sound.fade_out).filter(|_| !after));
                            Some(x)
                        })
                        .collect(),
                })
                .collect();
            out.iter_mut().for_each(|l| l.cuts.retain(|c| c.duration > Time::ZERO));
            // Les pistes vides du dessus n'apprennent rien à personne.
            while out.len() > 1 && out.last().is_some_and(|l| l.cuts.is_empty()) {
                out.pop();
            }
            out
        };
        let (video, audio) = (lanes(&s.video, true), lanes(&s.audio, false));
        if !s.captions.items.is_empty() {
            left.insert("sous-titres", s.captions.items.len());
        }
        let marks = s.markers.iter().map(|m| Mark { t: m.t, name: m.name.clone() }).collect();
        let name = if p.name.is_empty() { s.name.clone() } else { p.name.clone() };
        (Montage { name, rate: s.rate, width: s.width, height: s.height, files, video, audio, marks }, left)
    }

    /// Un montage lu ailleurs peut contenir n'importe quoi : trous, chevauchements, durées nulles.
    pub fn tidy(mut self) -> Montage {
        for l in self.video.iter_mut().chain(self.audio.iter_mut()) {
            l.cuts.retain(|c| c.duration > Time::ZERO && c.end() > Time::ZERO);
            l.cuts.sort_by_key(|c| c.start);
            let mut end = Time::ZERO;
            for c in &mut l.cuts {
                let late = end - c.start;
                if late > Time::ZERO {
                    c.start = end;
                    c.duration -= late;
                    c.source_in += late.scale(c.speed.0, c.speed.1);
                }
                end = end.max(c.end());
            }
            l.cuts.retain(|c| c.duration > Time::ZERO);
            // Entre deux clips qui se touchent, le fondu n'appartient qu'à celui qui arrive.
            for i in 1..l.cuts.len() {
                let (a, b) = l.cuts.split_at_mut(i);
                if let (Some(a), Some(b)) = (a.last_mut(), b.first_mut())
                    && a.end() == b.start
                {
                    b.fade_in = a.fade_out.take().or(b.fade_in);
                }
            }
        }
        self
    }
}

fn cut(c: &Clip, file: usize, video: bool, left: &mut Left) -> Cut {
    let mut miss = |what: &'static str, on: bool| {
        if on {
            *left.entry(what).or_default() += 1;
        }
    };
    miss("effets et étalonnages", c.effects.iter().any(|e| !e.disabled));
    miss("vitesses variables", !c.speed.ramp.is_empty());
    let l = &c.look;
    if video {
        let moved = l.x.v != 0.0 || l.y.v != 0.0 || !l.x.keys.is_empty() || !l.y.keys.is_empty();
        let cropped = [&l.crop_left, &l.crop_top, &l.crop_right, &l.crop_bottom].iter().any(|p| p.v != 0.0);
        miss("positions et recadrages", moved || cropped);
        miss("animations", [&l.scale, &l.rotation, &l.opacity].iter().any(|p| !p.keys.is_empty()));
        miss("masques", !c.masks.is_empty());
    } else {
        miss("animations", !c.sound.gain.keys.is_empty());
    }
    let fade = |t: &Option<openvids_core::Transition>| t.as_ref().map(|t| t.duration);
    miss(
        "transitions, remplacées par un fondu",
        [&c.transition_in, &c.transition_out].into_iter().flatten().any(|t| video && t.kind != "dissolve"),
    );
    // Une vitesse variable devient sa moyenne : le plan garde sa place et sa durée.
    let speed = if c.speed.ramp.is_empty() {
        (c.speed.num, c.speed.den)
    } else {
        ((c.source_len().as_secs() / c.duration.as_secs().max(1e-6) * 10000.0).round().max(1.0) as i64, 10000)
    };
    let at = c.lead;
    Cut {
        name: c.name.clone(),
        file,
        start: c.start,
        duration: c.duration,
        source_in: c.source_in,
        speed,
        reversed: c.speed.reversed,
        frozen: c.speed.frozen,
        off: c.disabled,
        fade_in: fade(&c.transition_in),
        fade_out: fade(&c.transition_out),
        gain: if video { 0.0 } else { c.sound.gain.at(at) },
        opacity: if video { l.opacity.at(at) } else { 100.0 },
        scale: if video { l.scale.at(at) } else { 100.0 },
        rotation: if video { l.rotation.at(at) } else { 0.0 },
        link: c.link,
    }
}
