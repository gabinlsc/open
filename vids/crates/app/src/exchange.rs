//! Montages venus d'ailleurs, ou qui y partent : le projet d'un côté, un fichier d'échange de l'autre.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use openvids_core::{
    AudioInfo, Clip, Content, FrameRate, Marker, Media, MediaKind, Project, Role, Sequence, Speed, Time, Track,
    Transition, VideoInfo,
};
use openvids_exchange::{Cut, Kind, Lane, Left, Montage, read, shortened, time_of, write};
use openvids_media::{probe, timecode};

use crate::error::ApiError;
use crate::session::Session;

pub fn kind_of(path: &Path) -> Option<Kind> {
    Kind::from_extension(path.extension()?.to_str()?)
}

/// Le texte à écrire, et ce qui n'y tient pas.
pub fn export(p: &Project, kind: Kind) -> Option<(String, Left)> {
    let (mut m, mut left) = Montage::from_project(p, p.active()?);
    if kind == Kind::Edl {
        let more = m.video.iter().skip(1).map(|l| l.cuts.len()).sum::<usize>();
        if more > 0 {
            left.insert("clips des pistes d'image du dessus", more);
        }
        let more = m.audio.iter().skip(4).map(|l| l.cuts.len()).sum::<usize>();
        if more > 0 {
            left.insert("sons au-delà de la quatrième piste", more);
        }
        let more = shortened(&m);
        if more > 0 {
            left.insert("fondus raccourcis : le plan qui arrive commence à sa première image", more);
        }
    }
    for f in m.files.iter_mut().filter(|f| !f.image) {
        f.origin = origin(Path::new(&f.path), f.video.map_or(m.rate, |v| v.2)).unwrap_or_default();
    }
    Some((write(&m, kind), left))
}

/// Code temporel posé par la caméra sur la première image.
fn origin(path: &Path, r: FrameRate) -> Option<Time> {
    time_of(&timecode(path)?, r)
}

/// Le fichier là où il est dit, sinon à côté du montage.
fn find(path: &str, name: &str, dir: Option<&Path>) -> Option<PathBuf> {
    let told = PathBuf::from(path);
    if told.is_file() {
        return Some(told);
    }
    let own = path.rsplit(['/', '\\']).next().unwrap_or_default();
    [own, name]
        .into_iter()
        .filter(|n| !n.is_empty())
        .map(|n| dir.unwrap_or(Path::new("")).join(n))
        .find(|p| p.is_file())
}

pub struct Read {
    montage: Montage,
    media: Vec<Media>,
}

/// Lit un montage et analyse ses fichiers. Ne touche pas au projet.
pub fn load(path: &Path, p: &Project) -> Result<Read, ApiError> {
    let kind = kind_of(path).ok_or_else(|| wrong(openvids_exchange::ExchangeError::Unknown))?;
    // Un montage d'une heure pèse quelques dizaines de Mo au plus.
    if std::fs::metadata(path)?.len() > 512 << 20 {
        return Err(wrong(openvids_exchange::ExchangeError::Unknown));
    }
    let text = openvids_core::subtitles::decode(&std::fs::read(path)?);
    let dir = path.parent();
    let current = p.active().filter(|s| !s.is_empty()).map(|s| s.rate);
    let mut montage = read(&text, kind, current.unwrap_or(FrameRate::new(25, 1))).map_err(wrong)?;
    let look = |m: &Montage| -> Vec<Option<Media>> {
        m.files
            .iter()
            .map(|f| {
                let near = find(&f.path, &f.name, dir).and_then(|p| probe(&p).ok());
                near.or_else(|| {
                    p.media.iter().find(|x| !f.name.is_empty() && x.name == f.name).map(|x| Media::clone(x))
                })
            })
            .collect()
    };
    let mut found = look(&montage);
    // Une EDL ne dit pas sa cadence : c'est celle de ses vidéos.
    if kind == Kind::Edl && current.is_none() {
        let known = found.iter().flatten().filter(|m| m.kind == MediaKind::Video).find_map(|m| m.video.as_ref());
        let guess =
            known.map(|v| v.rate.normalized()).or(text.contains("\nFCM: DROP").then_some(FrameRate::new(30000, 1001)));
        if let Some(r) = guess.filter(|r| *r != montage.rate) {
            montage = read(&text, kind, r).map_err(wrong)?;
            found = look(&montage);
        }
    }
    let mut media = vec![];
    for (i, m) in found.into_iter().enumerate() {
        let Some(f) = montage.files.get(i).cloned() else { continue };
        let cuts = |lanes: &[Lane]| -> Vec<Cut> {
            lanes.iter().flat_map(|l| &l.cuts).filter(|c| c.file == i).cloned().collect()
        };
        let (seen, heard) = (cuts(&montage.video), cuts(&montage.audio));
        let end = seen.iter().chain(&heard).map(|c| c.source_in + c.duration.scale(c.speed.0, c.speed.1)).max();
        media.push(match m {
            Some(m) => {
                // La caméra a commencé à compter plus tôt que la première image utilisée.
                let real = Some(f.origin)
                    .filter(|o| *o > Time::ZERO)
                    .and_then(|_| origin(Path::new(&m.path), m.video.as_ref().map_or(montage.rate, |v| v.rate)));
                let late = f.origin - real.unwrap_or(f.origin);
                if late > Time::ZERO && end.unwrap_or_default() + late <= m.duration + montage.rate.frame() {
                    let all = montage.video.iter_mut().chain(&mut montage.audio).flat_map(|l| &mut l.cuts);
                    all.filter(|c| c.file == i).for_each(|c| c.source_in += late);
                }
                m
            }
            // Introuvable : il garde sa place, et l'appli propose de le chercher.
            None => {
                let still =
                    openvids_media::is_still(Path::new(&f.name)) || openvids_media::is_still(Path::new(&f.path));
                let (w, h, rate) = f.video.unwrap_or_default();
                let sound = || AudioInfo { rate: 48000, channels: 2, codec: String::new() };
                Media {
                    name: if f.name.is_empty() { "?".into() } else { f.name.clone() },
                    path: if f.path.is_empty() { f.name.clone() } else { f.path.clone() },
                    kind: match (seen.is_empty(), still) {
                        (_, true) => MediaKind::Image,
                        (true, _) => MediaKind::Audio,
                        _ => MediaKind::Video,
                    },
                    duration: if still { Time::ZERO } else { f.duration.max(end.unwrap_or_default()) },
                    video: (!seen.is_empty()).then(|| VideoInfo { width: w, height: h, rate, ..VideoInfo::default() }),
                    audio: (!heard.is_empty()).then(sound),
                    ..Media::default()
                }
            }
        });
    }
    if kind == Kind::Edl {
        settle(&mut montage, &media);
    }
    Ok(Read { montage, media })
}

/// Une EDL dit où commence un fondu, jamais où tombe la coupe : on la suppose au milieu. Si le plan qui s'en va n'a
/// plus d'image jusque-là, elle tombe à sa dernière.
fn settle(m: &mut Montage, media: &[Media]) {
    let r = m.rate;
    for lane in m.video.iter_mut().chain(&mut m.audio) {
        for i in 1..lane.cuts.len() {
            let Some([p, c]) = lane.cuts.get_mut(i - 1..=i) else { continue };
            let Some(x) = media.get(p.file).filter(|x| x.kind != MediaKind::Image) else { continue };
            if p.end() != c.start || p.fade_out.or(c.fade_in).is_none() || p.frozen || p.reversed || c.reversed {
                continue;
            }
            let over = p.source_in + p.duration.scale(p.speed.0, p.speed.1.max(1)) - x.duration;
            let back = r.time_of(r.frames_in(over.scale(p.speed.1, p.speed.0.max(1)).max(Time::ZERO)));
            let spent = if c.frozen { Time::ZERO } else { back.scale(c.speed.0, c.speed.1.max(1)) };
            if back > Time::ZERO && back < p.duration && spent <= c.source_in {
                p.duration -= back;
                (c.start, c.duration, c.source_in) = (c.start - back, c.duration + back, c.source_in - spent);
            }
        }
    }
}

fn wrong(e: openvids_exchange::ExchangeError) -> ApiError {
    ApiError::new("exchange", e)
}

/// Pose le montage dans une nouvelle séquence, qui devient la séquence ouverte.
pub fn place(p: &mut Project, r: Read, name: &str) {
    let Read { montage: m, media } = r;
    let big = media.iter().filter(|x| x.kind == MediaKind::Video).find_map(|x| x.video.as_ref());
    let told = (m.width, m.height);
    let (width, height) =
        if told.0 >= 16 && told.1 >= 16 { told } else { big.map_or((1920, 1080), |v| (v.width, v.height)) };
    let ids = Session::add_media(p, media);
    let known: Vec<Option<Arc<Media>>> = ids.iter().map(|id| p.media(*id).cloned()).collect();
    let mut links = std::collections::BTreeMap::new();
    let mut lanes = |p: &mut Project, list: &[Lane], video: bool| -> Vec<Arc<Track>> {
        let blank = [Lane::default()];
        let list = if list.is_empty() { &blank } else { list };
        list.iter()
            .enumerate()
            .map(|(i, l)| {
                let told = if l.name.is_empty() {
                    format!("{}{}", if video { "V" } else { "A" }, i + 1)
                } else {
                    l.name.clone()
                };
                let mut t = Track::new(p.new_id(), &told);
                t.muted = l.muted;
                if l.music && !video {
                    t.role = Role::Music;
                }
                for (i, c) in l.cuts.iter().enumerate() {
                    let Some(Some(x)) = known.get(c.file) else { continue };
                    if video && x.video.is_none() || !video && x.audio.is_none() {
                        continue;
                    }
                    let joined = i.checked_sub(1).and_then(|i| l.cuts.get(i)).is_some_and(|b| b.end() == c.start);
                    t.clips.push(Arc::new(clip(p, c, x, video, joined, &mut links)));
                }
                Arc::new(t)
            })
            .collect()
    };
    let (video, audio) = (lanes(p, &m.video, true), lanes(p, &m.audio, false));
    let markers = m
        .marks
        .iter()
        .map(|k| Marker { id: p.new_id(), t: k.t.max(Time::ZERO), name: k.name.clone(), ..Marker::default() })
        .collect();
    let id = p.new_id();
    let name = if m.name.trim().is_empty() { name.to_owned() } else { m.name };
    let s = Sequence { id, name, width, height, rate: m.rate, video, audio, markers, ..Sequence::default() };
    // La séquence vide d'un projet neuf ne sert plus à rien.
    p.sequences.retain(|s| !s.is_empty() || !s.markers.is_empty() || !s.captions.items.is_empty());
    p.sequences.push(Arc::new(s));
    p.active = id;
    openvids_core::file::repair(p);
}

fn clip(
    p: &mut Project,
    c: &Cut,
    m: &Media,
    video: bool,
    joined: bool,
    links: &mut std::collections::BTreeMap<u32, u32>,
) -> Clip {
    let mut out = Clip {
        id: p.new_id(),
        name: if c.name.is_empty() { m.name.clone() } else { c.name.clone() },
        start: c.start,
        duration: c.duration,
        content: Content::Media { media: m.id },
        source_in: if m.kind == MediaKind::Image { Time::ZERO } else { c.source_in.max(Time::ZERO) },
        disabled: c.off,
        link: c.link.map(|l| *links.entry(l).or_insert_with(|| p.new_id())),
        speed: Speed {
            num: c.speed.0.max(1),
            den: c.speed.1.max(1),
            reversed: c.reversed,
            frozen: c.frozen,
            ramp: vec![],
        },
        ..Clip::default()
    };
    // Une fraction de seconde de trop après l'arrondi d'un autre logiciel : on montre ce qui existe.
    let (len, over) = (out.source_len(), out.source_in + out.source_len() - m.duration);
    if m.kind != MediaKind::Image && !c.frozen && over > Time::ZERO {
        out.source_in = (out.source_in - over).max(Time::ZERO);
        if len > m.duration {
            out.duration = m.duration.scale(out.speed.den, out.speed.num);
        }
    }
    let kind = if video { "dissolve" } else { "constant" };
    let fade =
        |d: Option<Time>| d.filter(|d| *d > Time::ZERO).map(|duration| Transition { kind: kind.into(), duration });
    if video || joined {
        out.transition_in = fade(c.fade_in);
    } else {
        out.sound.fade_in = c.fade_in.unwrap_or_default();
    }
    if video {
        out.transition_out = fade(c.fade_out);
        (out.look.opacity.v, out.look.scale.v, out.look.rotation.v) = (c.opacity, c.scale, c.rotation);
    } else {
        out.sound.fade_out = c.fade_out.unwrap_or_default();
        out.sound.gain.v = c.gain;
    }
    out
}
