//! Les opérations de montage. L'interface n'en invente aucune : elle envoie une `Op`, à blanc pendant un glisser,
//! pour de bon au lâcher. Tout ce qui décide (bornes, raccords, pistes verrouillées) est donc ici, et testé ici.

mod place;
mod props;
mod sequence;
mod timeline;

pub use place::{Ends, Mode, Source};
pub use props::{ClipPatch, EffectPatch, MaskPatch, Part, Target};
pub(crate) use sequence::repair_captions;
pub use sequence::{SequencePatch, TrackPatch, retime};
pub use timeline::{Edge, TrimMode};

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

use crate::model::*;
use crate::param::{Ease, Key};
use crate::time::Time;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    #[error("Cette piste est verrouillée.")]
    Locked,
    #[error("Rien à faire ici.")]
    Nothing,
    #[error("Cet élément n'existe plus.")]
    Missing,
    #[error("Il n'y a pas assez d'images dans la vidéo d'origine.")]
    NoRoom,
    #[error("Une séquence ne peut pas se contenir elle-même.")]
    Loop,
    #[error("Il faut garder au moins une piste.")]
    LastTrack,
    #[error("Il faut garder au moins une séquence.")]
    LastSequence,
    #[error("Ce réglage n'existe pas.")]
    BadValue,
}

type Result<T, E = EditError> = std::result::Result<T, E>;

/// Clip posé dans le presse-papiers, avec sa piste d'origine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Copied {
    pub video: bool,
    pub track: u32,
    pub clip: Clip,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum Op {
    // Médias
    RenameMedia {
        id: Id,
        name: String,
    },
    MediaColor {
        id: Id,
        color: Option<ColorSpace>,
    },
    RemoveMedia {
        ids: Vec<Id>,
    },
    MediaMarks {
        id: Id,
        mark_in: Option<Time>,
        mark_out: Option<Time>,
    },
    AddBin {
        name: String,
    },
    RenameBin {
        id: Id,
        name: String,
    },
    RemoveBin {
        id: Id,
    },
    ToBin {
        ids: Vec<Id>,
        bin: Option<Id>,
    },

    // Poser
    Place {
        sources: Vec<Source>,
        at: Time,
        mode: Mode,
        #[serde(default)]
        video: Option<Id>,
        #[serde(default)]
        audio: Option<Id>,
        #[serde(default)]
        ends: Ends,
    },
    Paste {
        clips: Vec<Copied>,
        at: Time,
        insert: bool,
    },
    PasteLook {
        ids: Vec<Id>,
        from: Box<Clip>,
        parts: Vec<Part>,
    },

    // Déplacer, rogner, couper
    Move {
        ids: Vec<Id>,
        dt: Time,
        #[serde(default)]
        dv: i32,
        #[serde(default)]
        da: i32,
        #[serde(default)]
        insert: bool,
        #[serde(default)]
        copy: bool,
    },
    /// Mode Simple : change l'ordre des plans de la piste principale.
    Reorder {
        id: Id,
        before: Option<Id>,
    },
    Trim {
        ids: Vec<Id>,
        edge: Edge,
        dt: Time,
        mode: TrimMode,
    },
    Slip {
        ids: Vec<Id>,
        dt: Time,
    },
    Slide {
        ids: Vec<Id>,
        dt: Time,
    },
    Stretch {
        ids: Vec<Id>,
        edge: Edge,
        dt: Time,
    },
    /// Sans `ids` : toutes les pistes déverrouillées.
    Split {
        t: Time,
        #[serde(default)]
        ids: Option<Vec<Id>>,
    },
    /// Coupe ces clips, et ce qui leur est lié, à chacun de ces instants : changements de plan.
    Splits {
        times: Vec<Time>,
        ids: Vec<Id>,
    },
    Delete {
        ids: Vec<Id>,
        ripple: bool,
    },
    CloseGap {
        track: Id,
        t: Time,
    },
    /// Retire un intervalle de toutes les pistes déverrouillées, avec ou sans raccord.
    Range {
        a: Time,
        b: Time,
        ripple: bool,
    },
    /// Retire plusieurs intervalles d'un coup, avec raccord : silences.
    Ranges {
        ranges: Vec<(Time, Time)>,
    },
    Link {
        ids: Vec<Id>,
        on: bool,
    },
    Group {
        ids: Vec<Id>,
        on: bool,
    },
    /// Déplace une image du média vers un autre clip : nombre d'images clés, etc. inchangé.
    Relink {
        id: Id,
        media: Id,
    },

    // Réglages
    Patch {
        ids: Vec<Id>,
        patch: ClipPatch,
    },
    /// Change une valeur ; pose une image clé si elle est animée. `t` est un instant de la séquence.
    Set {
        target: Target,
        path: String,
        t: Time,
        v: f64,
    },
    /// Plusieurs valeurs d'un coup (poignées du moniteur, préréglages).
    SetMany {
        target: Target,
        values: Vec<(String, f64)>,
        t: Time,
    },
    Animate {
        target: Target,
        path: String,
        t: Time,
        on: bool,
    },
    SetKey {
        target: Target,
        path: String,
        t: Time,
        v: f64,
        #[serde(default)]
        ease: Option<Ease>,
    },
    MoveKey {
        target: Target,
        path: String,
        from: Time,
        to: Time,
        v: f64,
    },
    RemoveKey {
        target: Target,
        path: String,
        t: Time,
    },
    Speed {
        ids: Vec<Id>,
        #[ts(type = "number")]
        num: i64,
        #[ts(type = "number")]
        den: i64,
        reversed: bool,
        ripple: bool,
    },
    Ramp {
        ids: Vec<Id>,
        keys: Vec<Key>,
    },
    /// Fige l'image à cet instant, pendant cette durée.
    Freeze {
        id: Id,
        t: Time,
        duration: Time,
    },

    // Effets
    AddEffect {
        targets: Vec<Target>,
        kind: String,
        #[serde(default)]
        values: BTreeMap<String, f64>,
        #[serde(default)]
        data: BTreeMap<String, String>,
    },
    PatchEffect {
        target: Target,
        effect: Id,
        patch: EffectPatch,
    },
    MoveEffect {
        target: Target,
        effect: Id,
        index: u32,
    },
    RemoveEffect {
        targets: Vec<Target>,
        #[serde(default)]
        effect: Option<Id>,
        #[serde(default)]
        kind: Option<String>,
    },
    AddMask {
        id: Id,
        #[serde(default)]
        effect: Option<Id>,
        form: MaskKind,
    },
    PatchMask {
        id: Id,
        #[serde(default)]
        effect: Option<Id>,
        mask: Id,
        patch: MaskPatch,
    },
    RemoveMask {
        id: Id,
        #[serde(default)]
        effect: Option<Id>,
        mask: Id,
    },
    SetTransition {
        ids: Vec<Id>,
        edge: Edge,
        transition: Option<Transition>,
    },
    /// Une transition à chaque coupe de la piste principale.
    TransitionsEverywhere {
        transition: Option<Transition>,
    },

    // Pistes
    AddTrack {
        video: bool,
        #[serde(default)]
        above: Option<Id>,
    },
    RemoveTrack {
        id: Id,
    },
    MoveTrack {
        id: Id,
        index: u32,
    },
    PatchTrack {
        id: Id,
        patch: TrackPatch,
    },

    // Séquences
    AddSequence {
        name: String,
    },
    DuplicateSequence {
        id: Id,
    },
    RemoveSequence {
        id: Id,
    },
    OpenSequence {
        id: Id,
    },
    PatchSequence {
        id: Id,
        patch: SequencePatch,
    },
    Nest {
        ids: Vec<Id>,
        name: String,
    },
    AddMulticam {
        name: String,
        angles: Vec<(Id, Time)>,
    },
    /// Change d'angle à partir de `t`, en coupant s'il le faut.
    CutAngle {
        t: Time,
        angle: u32,
    },
    SetAngle {
        ids: Vec<Id>,
        angle: u32,
    },

    // Repères
    AddMarker {
        t: Time,
        #[serde(default)]
        name: String,
        #[serde(default)]
        color: String,
    },
    /// Un marqueur à chacun de ces instants.
    AddMarkers {
        times: Vec<Time>,
    },
    PatchMarker {
        id: Id,
        t: Time,
        name: String,
        color: String,
    },
    RemoveMarkers {
        ids: Vec<Id>,
    },
    Marks {
        mark_in: Option<Time>,
        mark_out: Option<Time>,
    },

    // Sous-titres
    SetCaptions {
        items: Vec<Caption>,
    },
    AddCaption {
        start: Time,
        end: Time,
        text: String,
    },
    PatchCaption {
        id: Id,
        start: Time,
        end: Time,
        text: String,
    },
    RemoveCaptions {
        ids: Vec<Id>,
    },
    SplitCaption {
        id: Id,
        t: Time,
        at: u32,
    },
    MergeCaption {
        id: Id,
    },
    CaptionStyle {
        style: Title,
        bottom: f64,
    },
}

/// Ce qu'une opération laisse derrière elle.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Done {
    /// Nouvelle sélection, s'il y a lieu d'en changer.
    pub select: Option<Vec<Id>>,
    /// Où amener la tête de lecture.
    pub go: Option<Time>,
}

impl Done {
    fn select(ids: Vec<Id>) -> Done {
        Done { select: Some(ids), go: None }
    }
}

impl Op {
    /// Nom de l'étape dans l'historique.
    pub fn label(&self) -> &'static str {
        match self {
            Op::RenameMedia { .. } | Op::RenameBin { .. } => "Renommer",
            Op::MediaColor { .. } => "Couleurs du média",
            Op::RemoveMedia { .. } => "Retirer un média",
            Op::MediaMarks { .. } | Op::Marks { .. } => "Points d'entrée et de sortie",
            Op::AddBin { .. } | Op::RemoveBin { .. } | Op::ToBin { .. } => "Ranger les médias",
            Op::Place { .. } => "Poser",
            Op::Paste { .. } => "Coller",
            Op::PasteLook { .. } => "Coller les réglages",
            Op::Move { copy: true, .. } => "Dupliquer",
            Op::Move { .. } => "Déplacer",
            Op::Reorder { .. } => "Changer l'ordre",
            Op::Trim { .. } => "Rogner",
            Op::Slip { .. } => "Coulisser",
            Op::Slide { .. } => "Déplacer dessous",
            Op::Stretch { .. } | Op::Speed { .. } | Op::Ramp { .. } => "Vitesse",
            Op::Split { .. } => "Couper",
            Op::Splits { .. } => "Séparer les plans",
            Op::Delete { .. } | Op::Range { .. } => "Supprimer",
            Op::CloseGap { .. } => "Fermer l'espace",
            Op::Ranges { .. } => "Retirer les silences",
            Op::Link { on: true, .. } => "Lier",
            Op::Link { .. } => "Délier",
            Op::Group { on: true, .. } => "Grouper",
            Op::Group { .. } => "Dégrouper",
            Op::Relink { .. } => "Remplacer le média",
            Op::Patch { .. } => "Modifier",
            Op::Set { .. } | Op::SetMany { .. } => "Régler",
            Op::Animate { .. } | Op::SetKey { .. } | Op::MoveKey { .. } | Op::RemoveKey { .. } => "Images clés",
            Op::Freeze { .. } => "Figer l'image",
            Op::AddEffect { .. } => "Ajouter un effet",
            Op::PatchEffect { .. } | Op::MoveEffect { .. } => "Régler un effet",
            Op::RemoveEffect { .. } => "Retirer un effet",
            Op::AddMask { .. } | Op::PatchMask { .. } | Op::RemoveMask { .. } => "Masque",
            Op::SetTransition { .. } | Op::TransitionsEverywhere { .. } => "Transition",
            Op::AddTrack { .. } => "Ajouter une piste",
            Op::RemoveTrack { .. } => "Supprimer une piste",
            Op::MoveTrack { .. } | Op::PatchTrack { .. } => "Régler une piste",
            Op::AddSequence { .. } | Op::DuplicateSequence { .. } => "Nouvelle séquence",
            Op::RemoveSequence { .. } => "Supprimer une séquence",
            Op::OpenSequence { .. } => "Ouvrir une séquence",
            Op::PatchSequence { .. } => "Régler la séquence",
            Op::Nest { .. } => "Imbriquer",
            Op::AddMulticam { .. } => "Multicaméra",
            Op::CutAngle { .. } | Op::SetAngle { .. } => "Changer d'angle",
            Op::AddMarker { .. } | Op::AddMarkers { .. } | Op::PatchMarker { .. } | Op::RemoveMarkers { .. } => {
                "Marqueur"
            }
            Op::SetCaptions { .. }
            | Op::AddCaption { .. }
            | Op::PatchCaption { .. }
            | Op::RemoveCaptions { .. }
            | Op::SplitCaption { .. }
            | Op::MergeCaption { .. }
            | Op::CaptionStyle { .. } => "Sous-titres",
        }
    }

    /// Certaines opérations changent la vue, pas le montage : elles ne comptent pas comme une étape à annuler.
    pub fn is_silent(&self) -> bool {
        matches!(self, Op::OpenSequence { .. } | Op::MediaMarks { .. })
    }
}

/// Atelier d'une opération : le projet, lu seulement, la séquence active, modifiable, et le compteur d'identifiants.
struct Bench<'a> {
    project: &'a Project,
    seq: Sequence,
    next: Id,
}

impl Bench<'_> {
    fn new_id(&mut self) -> Id {
        let id = self.next;
        self.next = self.next.saturating_add(1);
        id
    }

    /// Piste (vidéo ou non, rang) et rang d'un clip.
    fn find(&self, id: Id) -> Option<(bool, usize, usize)> {
        let look = |tracks: &[Arc<Track>], video| {
            tracks.iter().enumerate().find_map(|(t, track)| track.index_of(id).map(|i| (video, t, i)))
        };
        look(&self.seq.video, true).or_else(|| look(&self.seq.audio, false))
    }

    fn track(&self, video: bool, i: usize) -> Option<&Arc<Track>> {
        if video { self.seq.video.get(i) } else { self.seq.audio.get(i) }
    }

    fn track_mut(&mut self, video: bool, i: usize) -> Option<&mut Track> {
        if video { self.seq.video.get_mut(i) } else { self.seq.audio.get_mut(i) }.map(Arc::make_mut)
    }

    fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> {
        let (v, t, i) = self.find(id)?;
        self.track_mut(v, t)?.clips.get_mut(i).map(Arc::make_mut)
    }

    /// Les clips demandés, sur des pistes déverrouillées. Erreur si rien n'est modifiable.
    fn usable(&self, ids: &[Id]) -> Result<Vec<Id>> {
        let mut locked = false;
        let mut out = Vec::new();
        for &id in ids {
            let Some((v, t, _)) = self.find(id) else { continue };
            if self.track(v, t).is_some_and(|t| t.locked) {
                locked = true;
            } else if !out.contains(&id) {
                out.push(id);
            }
        }
        match (out.is_empty(), locked) {
            (false, _) => Ok(out),
            (true, true) => Err(EditError::Locked),
            (true, false) => Err(EditError::Missing),
        }
    }

    fn source_len(&self, c: &Clip) -> Option<Time> {
        self.project.source_duration(&c.content)
    }
}

/// Applique une opération. En cas d'erreur, le projet n'a pas bougé.
pub fn apply(project: &mut Project, op: Op) -> Result<Done> {
    let before = project.clone();
    let done = run(project, op);
    if done.is_err() {
        *project = before;
    }
    done
}

fn run(p: &mut Project, op: Op) -> Result<Done> {
    match op {
        Op::RenameMedia { id, name } => sequence::media(p, id, |m| m.name = name),
        Op::MediaColor { id, color } => sequence::media(p, id, |m| m.color = color),
        Op::MediaMarks { id, mark_in, mark_out } => sequence::media(p, id, |m| {
            (m.mark_in, m.mark_out) = sequence::ordered(mark_in, mark_out);
        }),
        Op::RemoveMedia { ids } => sequence::remove_media(p, &ids),
        Op::AddBin { name } => {
            let id = p.new_id();
            p.bins.push(Bin { id, name });
            Ok(Done::default())
        }
        Op::RenameBin { id, name } => {
            p.bins.iter_mut().find(|b| b.id == id).ok_or(EditError::Missing)?.name = name;
            Ok(Done::default())
        }
        Op::RemoveBin { id } => {
            p.bins.retain(|b| b.id != id);
            for m in &mut p.media {
                if m.bin == Some(id) {
                    Arc::make_mut(m).bin = None;
                }
            }
            Ok(Done::default())
        }
        Op::ToBin { ids, bin } => {
            for m in &mut p.media {
                if ids.contains(&m.id) {
                    Arc::make_mut(m).bin = bin;
                }
            }
            Ok(Done::default())
        }
        Op::AddSequence { name } => sequence::add(p, &name),
        Op::DuplicateSequence { id } => sequence::duplicate(p, id),
        Op::RemoveSequence { id } => sequence::remove(p, id),
        Op::OpenSequence { id } => {
            p.sequence(id).ok_or(EditError::Missing)?;
            p.active = id;
            Ok(Done::default())
        }
        Op::PatchSequence { id, patch } => sequence::patch(p, id, patch),
        Op::Nest { ids, name } => sequence::nest(p, &ids, &name),
        Op::AddMulticam { name, angles } => sequence::multicam(p, &name, &angles),
        op => {
            let seq = Sequence::clone(p.active().ok_or(EditError::Missing)?);
            let mut b = Bench { project: p, seq, next: p.next_id };
            let done = on_sequence(&mut b, op)?;
            let Bench { mut seq, next, .. } = b;
            tidy(&mut seq);
            let id = seq.id;
            p.next_id = next;
            if let Some(slot) = p.sequences.iter_mut().find(|s| s.id == id) {
                *slot = Arc::new(seq);
            }
            Ok(done)
        }
    }
}

/// Un clip lié à plus personne n'est plus lié.
fn tidy(seq: &mut Sequence) {
    let mut links: BTreeMap<Id, u32> = BTreeMap::new();
    let mut groups: BTreeMap<Id, u32> = BTreeMap::new();
    for c in seq.clips() {
        if let Some(l) = c.link {
            *links.entry(l).or_default() += 1;
        }
        if let Some(g) = c.group {
            *groups.entry(g).or_default() += 1;
        }
    }
    let alone = |m: &BTreeMap<Id, u32>, id: Option<Id>| id.is_some_and(|id| m.get(&id) == Some(&1));
    for t in seq.tracks_mut() {
        if t.clips.iter().any(|c| alone(&links, c.link) || alone(&groups, c.group)) {
            for c in &mut Arc::make_mut(t).clips {
                if alone(&links, c.link) {
                    Arc::make_mut(c).link = None;
                }
                if alone(&groups, c.group) {
                    Arc::make_mut(c).group = None;
                }
            }
        }
    }
}

fn on_sequence(b: &mut Bench, op: Op) -> Result<Done> {
    match op {
        Op::Place { sources, at, mode, video, audio, ends } => place::place(b, sources, at, mode, video, audio, ends),
        Op::Paste { clips, at, insert } => place::paste(b, clips, at, insert),
        Op::PasteLook { ids, from, parts } => props::paste_look(b, &ids, &from, &parts),
        Op::Move { ids, dt, dv, da, insert, copy } => timeline::shift(b, &ids, dt, dv, da, insert, copy),
        Op::Reorder { id, before } => timeline::reorder(b, id, before),
        Op::Trim { ids, edge, dt, mode } => timeline::trim(b, &ids, edge, dt, mode),
        Op::Slip { ids, dt } => timeline::slip(b, &ids, dt),
        Op::Slide { ids, dt } => timeline::slide(b, &ids, dt),
        Op::Stretch { ids, edge, dt } => timeline::stretch(b, &ids, edge, dt),
        Op::Split { t, ids } => timeline::split_at(b, t, ids.as_deref()),
        Op::Splits { times, ids } => timeline::split_all(b, times, ids),
        Op::Delete { ids, ripple } => timeline::delete(b, &ids, ripple),
        Op::CloseGap { track, t } => timeline::close_gap(b, track, t),
        Op::Range { a, b: end, ripple } => timeline::remove_range(b, a, end, ripple),
        Op::Ranges { ranges } => timeline::remove_ranges(b, &ranges),
        Op::Link { ids, on } => timeline::tie(b, &ids, on, false),
        Op::Group { ids, on } => timeline::tie(b, &ids, on, true),
        Op::Relink { id, media } => props::replace_media(b, id, media),
        Op::Patch { ids, patch } => props::patch_clips(b, &ids, patch),
        Op::Set { target, path, t, v } => props::set(b, target, &path, t, v),
        Op::SetMany { target, values, t } => {
            for (path, v) in values {
                props::set(b, target, &path, t, v)?;
            }
            Ok(Done::default())
        }
        Op::Animate { target, path, t, on } => props::animate(b, target, &path, t, on),
        Op::SetKey { target, path, t, v, ease } => {
            props::key(b, target, &path, |p, local| p.set_key(local(t), v, ease))
        }
        Op::MoveKey { target, path, from, to, v } => props::key(b, target, &path, |p, local| {
            let ease = p.keys.iter().find(|k| k.t == local(from)).map(|k| k.ease);
            if from != to && p.keys.len() > 1 {
                p.remove_key(local(from));
            } else if from != to {
                p.keys.clear();
            }
            p.set_key(local(to), v, ease);
        }),
        Op::RemoveKey { target, path, t } => props::key(b, target, &path, |p, local| p.remove_key(local(t))),
        Op::Speed { ids, num, den, reversed, ripple } => timeline::speed(b, &ids, num, den, reversed, ripple),
        Op::Ramp { ids, keys } => timeline::ramp(b, &ids, keys),
        Op::Freeze { id, t, duration } => timeline::freeze(b, id, t, duration),
        Op::AddEffect { targets, kind, values, data } => props::add_effect(b, &targets, &kind, &values, &data),
        Op::PatchEffect { target, effect, patch } => props::patch_effect(b, target, effect, patch),
        Op::MoveEffect { target, effect, index } => props::move_effect(b, target, effect, index),
        Op::RemoveEffect { targets, effect, kind } => props::remove_effect(b, &targets, effect, kind.as_deref()),
        Op::AddMask { id, effect, form } => props::add_mask(b, id, effect, form),
        Op::PatchMask { id, effect, mask, patch } => props::patch_mask(b, id, effect, mask, patch),
        Op::RemoveMask { id, effect, mask } => props::remove_mask(b, id, effect, mask),
        Op::SetTransition { ids, edge, transition } => props::set_transition(b, &ids, edge, transition),
        Op::TransitionsEverywhere { transition } => props::transitions_everywhere(b, transition),
        Op::AddTrack { video, above } => sequence::add_track(b, video, above),
        Op::RemoveTrack { id } => sequence::remove_track(b, id),
        Op::MoveTrack { id, index } => sequence::move_track(b, id, index),
        Op::PatchTrack { id, patch } => sequence::patch_track(b, id, patch),
        Op::CutAngle { t, angle } => sequence::cut_angle(b, t, angle),
        Op::SetAngle { ids, angle } => sequence::set_angle(b, &ids, angle),
        Op::AddMarker { t, name, color } => {
            let id = b.new_id();
            b.seq.markers.push(Marker { id, t, name, color });
            b.seq.markers.sort_by_key(|m| m.t);
            Ok(Done::default())
        }
        Op::AddMarkers { times } => {
            for t in times {
                let id = b.new_id();
                b.seq.markers.push(Marker { id, t, name: String::new(), color: String::new() });
            }
            b.seq.markers.sort_by_key(|m| m.t);
            Ok(Done::default())
        }
        Op::PatchMarker { id, t, name, color } => {
            let m = b.seq.markers.iter_mut().find(|m| m.id == id).ok_or(EditError::Missing)?;
            *m = Marker { id, t: t.max(Time::ZERO), name, color };
            b.seq.markers.sort_by_key(|m| m.t);
            Ok(Done::default())
        }
        Op::RemoveMarkers { ids } => {
            b.seq.markers.retain(|m| !ids.contains(&m.id));
            Ok(Done::default())
        }
        Op::Marks { mark_in, mark_out } => {
            (b.seq.mark_in, b.seq.mark_out) = sequence::ordered(mark_in, mark_out);
            Ok(Done::default())
        }
        Op::SetCaptions { .. }
        | Op::AddCaption { .. }
        | Op::PatchCaption { .. }
        | Op::RemoveCaptions { .. }
        | Op::SplitCaption { .. }
        | Op::MergeCaption { .. }
        | Op::CaptionStyle { .. } => sequence::captions(b, op),
        // Traitées par `run`.
        _ => Err(EditError::BadValue),
    }
}

#[cfg(test)]
mod tests;
