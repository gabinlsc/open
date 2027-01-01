//! Le format `.ovid` : du JSON lisible, avec un numéro de version. Un fichier abîmé est réparé autant que possible.

use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::*;
use crate::time::Time;

pub const VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum FileError {
    #[error("Ce fichier n'est pas un projet OpenVids, ou il est abîmé.")]
    NotAProject,
    #[error("Ce projet vient d'une version plus récente d'OpenVids. Mettez Vids à jour pour l'ouvrir.")]
    TooNew,
    #[error("Le projet n'a pas pu être écrit.")]
    Encode,
}

#[derive(Serialize)]
struct Out<'a> {
    app: &'a str,
    version: u32,
    project: &'a Project,
}

#[derive(Deserialize)]
struct Head {
    app: String,
    version: u32,
}

#[derive(Deserialize)]
struct In {
    project: Project,
}

pub fn encode(project: &Project) -> Result<String, FileError> {
    let out = Out { app: "OpenVids", version: VERSION, project };
    serde_json::to_string_pretty(&out).map_err(|_| FileError::Encode)
}

pub fn decode(text: &str) -> Result<Project, FileError> {
    let head: Head = serde_json::from_str(text).map_err(|_| FileError::NotAProject)?;
    if head.app != "OpenVids" {
        return Err(FileError::NotAProject);
    }
    if head.version > VERSION {
        return Err(FileError::TooNew);
    }
    let mut p = serde_json::from_str::<In>(text).map_err(|_| FileError::NotAProject)?.project;
    repair(&mut p);
    Ok(p)
}

/// Remet d'aplomb un projet écrit à la main ou abîmé : identifiants uniques, pistes en ordre, valeurs possibles.
pub fn repair(p: &mut Project) {
    if p.sequences.is_empty() {
        let id = p.new_id();
        let s = Sequence::new(id, "Séquence 1", &mut p.next_id);
        p.sequences.push(Arc::new(s));
    }
    let mut max = p.next_id;
    let mut see = |id: Id| max = max.max(id.saturating_add(1));
    p.media.iter().for_each(|m| see(m.id));
    p.bins.iter().for_each(|b| see(b.id));
    for s in &p.sequences {
        see(s.id);
        s.markers.iter().for_each(|m| see(m.id));
        s.captions.items.iter().for_each(|c| see(c.id));
        for t in s.tracks() {
            see(t.id);
            t.bus.effects.iter().for_each(|e| see(e.id));
            for c in &t.clips {
                [c.id, c.link.unwrap_or(0), c.group.unwrap_or(0)].into_iter().for_each(&mut see);
                c.effects.iter().for_each(|e| see(e.id));
                c.masks.iter().for_each(|m| see(m.id));
            }
        }
        s.master.effects.iter().for_each(|e| see(e.id));
    }
    p.next_id = max;

    let mut seen = HashSet::new();
    p.media.retain(|m| seen.insert(m.id));
    seen.clear();
    p.sequences.retain(|s| seen.insert(s.id));
    let known: HashSet<Id> = p.media.iter().map(|m| m.id).collect();
    let sequences: HashSet<Id> = p.sequences.iter().map(|s| s.id).collect();
    let mut next = p.next_id;
    for s in &mut p.sequences {
        let own = s.id;
        let s = Arc::make_mut(s);
        s.rate = s.rate.sane();
        s.width = s.width.clamp(16, 8192) / 2 * 2;
        s.height = s.height.clamp(16, 8192) / 2 * 2;
        let mut ids = HashSet::new();
        for t in s.tracks_mut() {
            let t = Arc::make_mut(t);
            if !ids.insert(t.id) {
                t.id = next;
                next += 1;
            }
            t.bus.gain.repair();
            t.bus.pan.repair();
            t.clips.retain(|c| {
                c.media().is_none_or(|m| known.contains(&m))
                    && c.nested().is_none_or(|n| n != own && sequences.contains(&n))
            });
            for c in &mut t.clips {
                let c = Arc::make_mut(c);
                if !ids.insert(c.id) {
                    c.id = next;
                    next += 1;
                }
                if c.speed.num <= 0 || c.speed.den <= 0 {
                    (c.speed.num, c.speed.den) = (1, 1);
                }
                c.speed.ramp.retain(|k| k.v.is_finite());
                c.speed.ramp.sort_by_key(|k| k.t);
                c.start = c.start.max(Time::ZERO);
                c.params_mut().into_iter().for_each(|p| p.repair());
            }
            t.repair();
        }
        s.master.gain.repair();
        s.master.pan.repair();
        let rate = s.rate;
        crate::edit::repair_captions(&mut s.captions, rate);
        s.markers.sort_by_key(|m| m.t);
    }
    p.next_id = next;
    // Deux séquences qui se contiennent l'une l'autre tourneraient sans fin.
    let looping: Vec<Id> = p
        .sequences
        .iter()
        .filter(|s| s.clips().filter_map(|c| c.nested()).any(|n| p.nests(n, s.id)))
        .map(|s| s.id)
        .collect();
    for id in looping {
        if let Some(s) = p.sequence_mut(id) {
            for t in s.tracks_mut() {
                Arc::make_mut(t).clips.retain(|c| c.nested().is_none());
            }
        }
    }
    if p.sequence(p.active).is_none() {
        p.active = p.sequences.first().map(|s| s.id).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_survive_a_round_trip() {
        let mut p = Project { name: "Vacances".into(), ..Project::default() };
        p.media.push(Arc::new(Media { id: 40, name: "plage.mp4".into(), ..Media::default() }));
        p.next_id = 41;
        let text = encode(&p).unwrap();
        assert!(text.contains("\"plage.mp4\""));
        assert_eq!(decode(&text).unwrap(), p);
    }

    #[test]
    fn damaged_files_give_a_message_and_odd_ones_are_repaired() {
        assert!(matches!(decode(""), Err(FileError::NotAProject)));
        assert!(matches!(decode("{\"app\":\"OpenPics\",\"version\":1}"), Err(FileError::NotAProject)));
        assert!(matches!(decode("{\"app\":\"OpenVids\",\"version\":99,\"project\":{}}"), Err(FileError::TooNew)));
        // Un projet presque vide, avec deux clips qui se chevauchent et le même identifiant.
        let clip = r##"{"id":5,"start":0,"duration":100,"content":{"kind":"solid","color":"#fff"}}"##;
        let text = format!(
            r#"{{"app":"OpenVids","version":1,"project":{{"nextId":0,"active":77,"sequences":[{{"id":3,"rate":{{"num":0,"den":0}},"width":1,
            "video":[{{"id":4,"clips":[{clip},{clip}]}}]}}]}}}}"#
        );
        let p = decode(&text).unwrap();
        let s = p.active().unwrap();
        assert_eq!((s.id, s.width, s.rate.num), (3, 16, 30));
        assert_eq!(s.video[0].clips[1].start, Time(100));
        assert_ne!(s.video[0].clips[0].id, s.video[0].clips[1].id);
        assert!(p.next_id > 5);
    }
}
