//! OpenTimelineIO : le format ouvert de l'Academy Software Foundation, en JSON.

use openvids_core::{FrameRate, Time};
use serde_json::{Map, Value, json};

use crate::ExchangeError;
use crate::model::{Cut, File, Lane, Mark, Montage};
use crate::url::{from_url, to_url};

/// Un temps en images : entier quand il tombe juste, ce qui est toujours le cas dans la timeline.
fn rational(t: Time, r: FrameRate) -> Value {
    let n = r.frame_at(t);
    let value = if r.time_of(n) == t { n as f64 } else { t.as_secs() * r.as_f64() };
    json!({ "OTIO_SCHEMA": "RationalTime.1", "rate": r.as_f64(), "value": value })
}

fn range(start: Time, duration: Time, r: FrameRate) -> Value {
    json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": rational(start, r), "duration": rational(duration, r) })
}

fn gap(d: Time, r: FrameRate) -> Value {
    json!({ "OTIO_SCHEMA": "Gap.1", "name": "", "metadata": {}, "source_range": range(Time::ZERO, d, r),
        "effects": [], "markers": [], "enabled": true })
}

fn clip(c: &Cut, f: Option<&File>, video: bool, r: FrameRate) -> Value {
    let reference = f.map_or_else(
        || json!({ "OTIO_SCHEMA": "MissingReference.1", "name": "", "metadata": {}, "available_range": null }),
        |f| {
            let range = (!f.image).then(|| range(f.origin, f.duration, f.video.map_or(r, |v| v.2)));
            json!({ "OTIO_SCHEMA": "ExternalReference.1", "name": f.name, "metadata": {}, "available_range": range,
                "target_url": to_url(&f.path) })
        },
    );
    let mut effects = vec![];
    if c.frozen {
        effects.push(json!({ "OTIO_SCHEMA": "FreezeFrame.1", "name": "", "effect_name": "FreezeFrame",
            "metadata": {}, "time_scalar": 0.0 }));
    } else if c.speed.0 != c.speed.1 || c.reversed {
        let k = c.speed.0 as f64 / c.speed.1.max(1) as f64 * if c.reversed { -1.0 } else { 1.0 };
        effects.push(json!({ "OTIO_SCHEMA": "LinearTimeWarp.1", "name": "", "effect_name": "LinearTimeWarp",
            "metadata": {}, "time_scalar": k }));
    }
    let own = if video {
        json!({ "opacity": c.opacity, "scale": c.scale, "rotation": c.rotation, "link": c.link })
    } else {
        json!({ "gain": c.gain, "link": c.link })
    };
    let from = c.source_in + f.map_or(Time::ZERO, |f| f.origin);
    json!({ "OTIO_SCHEMA": "Clip.2", "name": c.name, "metadata": { "openvids": own },
        "source_range": range(from, c.duration, r), "effects": effects, "markers": [], "enabled": !c.off,
        "active_media_reference_key": "DEFAULT_MEDIA", "media_references": { "DEFAULT_MEDIA": reference } })
}

fn transition(before: Time, after: Time, r: FrameRate) -> Value {
    json!({ "OTIO_SCHEMA": "Transition.1", "name": "", "metadata": {}, "transition_type": "SMPTE_Dissolve",
        "in_offset": rational(before, r), "out_offset": rational(after, r) })
}

fn track(l: &Lane, m: &Montage, video: bool) -> Value {
    let r = m.rate;
    let mut kids = vec![];
    let mut at = Time::ZERO;
    for (i, c) in l.cuts.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| l.cuts.get(i)).filter(|p| p.end() == c.start);
        if c.start > at {
            kids.push(gap(c.start - at, r));
        }
        match (before.and_then(|p| p.fade_out).or(c.fade_in), before) {
            (Some(d), Some(_)) => {
                let half = r.snap(Time(d.0 / 2));
                kids.push(transition(half, r.snap(d) - half, r));
            }
            (Some(d), None) => kids.push(transition(Time::ZERO, r.snap(d), r)),
            _ => {}
        }
        kids.push(clip(c, m.files.get(c.file), video, r));
        at = c.end();
        let joined = l.cuts.get(i + 1).is_some_and(|n| n.start == at);
        if let Some(d) = c.fade_out.filter(|_| !joined) {
            kids.push(transition(r.snap(d), Time::ZERO, r));
        }
    }
    json!({ "OTIO_SCHEMA": "Track.1", "name": l.name, "kind": if video { "Video" } else { "Audio" }, "children": kids,
        "metadata": { "openvids": { "music": l.music } }, "source_range": null, "effects": [], "markers": [],
        "enabled": !l.muted })
}

pub fn write(m: &Montage) -> String {
    let marks: Vec<Value> = m
        .marks
        .iter()
        .map(|k| {
            json!({ "OTIO_SCHEMA": "Marker.2", "name": k.name, "metadata": {}, "color": "YELLOW",
                "marked_range": range(k.t, Time::ZERO, m.rate) })
        })
        .collect();
    let tracks: Vec<Value> =
        m.video.iter().map(|l| track(l, m, true)).chain(m.audio.iter().map(|l| track(l, m, false))).collect();
    let doc = json!({ "OTIO_SCHEMA": "Timeline.1", "name": m.name, "global_start_time": null,
        "metadata": { "openvids": { "width": m.width, "height": m.height, "rate": [m.rate.num, m.rate.den] } },
        "tracks": { "OTIO_SCHEMA": "Stack.1", "name": "tracks", "metadata": {}, "source_range": null, "effects": [],
            "markers": marks, "enabled": true, "children": tracks } });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

// ─── Lecture ────────────────────────────────────────────────────────────────

/// « Clip.2 » et « Clip.1 » se lisent pareil.
fn schema(v: &Value) -> &str {
    v.get("OTIO_SCHEMA").and_then(Value::as_str).and_then(|s| s.split('.').next()).unwrap_or_default()
}

fn cadence(rate: f64) -> FrameRate {
    FrameRate::new((rate * 1000.0).round().clamp(1.0, 1e9) as u32, 1000).normalized()
}

fn time(v: Option<&Value>) -> Option<Time> {
    let v = v?;
    let (value, rate) = (v.get("value")?.as_f64()?, v.get("rate")?.as_f64()?);
    if !(rate > 0.0 && value.is_finite()) {
        return None;
    }
    // Un nombre entier d'images reste exact, même en 29,97.
    let r = cadence(rate);
    let whole = value.fract() == 0.0 && value.abs() < 1e12 && rate <= 240.0;
    Some(if whole { r.time_of(value as i64) } else { Time::from_secs_lossy(value / rate) })
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

fn own<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get("metadata")?.get("openvids")?.get(key)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

struct Reader {
    files: Vec<File>,
}

impl Reader {
    fn file(&mut self, clip: &Value) -> Option<usize> {
        let key = clip.get("active_media_reference_key").and_then(Value::as_str).unwrap_or("DEFAULT_MEDIA");
        let r = clip.get("media_references").and_then(|m| m.get(key)).or_else(|| clip.get("media_reference"))?;
        let path = match schema(r) {
            "ExternalReference" => from_url(r.get("target_url")?.as_str()?),
            _ => return None,
        };
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            return Some(i);
        }
        let available = r.get("available_range");
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
        self.files.push(File {
            name,
            path,
            duration: time(available.and_then(|a| a.get("duration"))).unwrap_or_default(),
            origin: time(available.and_then(|a| a.get("start_time"))).unwrap_or_default(),
            ..File::default()
        });
        Some(self.files.len() - 1)
    }

    fn lane(&mut self, track: &Value, video: bool) -> Lane {
        let mut lane = Lane {
            name: text(track, "name"),
            muted: track.get("enabled").and_then(Value::as_bool) == Some(false),
            music: own(track, "music").and_then(Value::as_bool).unwrap_or(false),
            cuts: vec![],
        };
        let mut at = Time::ZERO;
        // Fondu lu, en attente du clip qui suit : sa durée, et s'il suivait déjà un clip.
        let mut fade: Option<(Time, bool)> = None;
        for v in list(track, "children") {
            if schema(v) == "Transition" {
                let d = time(v.get("in_offset")).unwrap_or_default() + time(v.get("out_offset")).unwrap_or_default();
                let after = lane.cuts.last_mut().filter(|c| c.end() == at);
                fade = Some((d, after.is_some()));
                if let Some(c) = after {
                    c.fade_out = Some(d);
                }
                continue;
            }
            let span = v.get("source_range").filter(|r| !r.is_null());
            let media = v
                .get("media_references")
                .and_then(|m| m.get("DEFAULT_MEDIA"))
                .or_else(|| v.get("media_reference"))
                .and_then(|r| r.get("available_range"));
            let whole = span.or(media);
            let duration = time(whole.and_then(|r| r.get("duration"))).unwrap_or_default();
            if schema(v) == "Clip" {
                if let Some(file) = self.file(v) {
                    let origin = self.files.get(file).map_or(Time::ZERO, |f| f.origin);
                    let mut c = Cut {
                        name: text(v, "name"),
                        file,
                        start: at,
                        duration,
                        source_in: time(whole.and_then(|r| r.get("start_time"))).unwrap_or_default() - origin,
                        off: v.get("enabled").and_then(Value::as_bool) == Some(false),
                        fade_in: fade.filter(|(_, joined)| !joined).map(|(d, _)| d),
                        ..Cut::default()
                    };
                    for e in list(v, "effects") {
                        let k = e.get("time_scalar").and_then(Value::as_f64).unwrap_or(1.0);
                        match schema(e) {
                            "FreezeFrame" => c.frozen = true,
                            "LinearTimeWarp" if k == 0.0 => c.frozen = true,
                            "LinearTimeWarp" => {
                                c.reversed = k < 0.0;
                                c.speed = ((k.abs() * 10000.0).round().clamp(1.0, 1e8) as i64, 10000);
                            }
                            _ => {}
                        }
                    }
                    let n = |key: &str, rest: f64| own(v, key).and_then(Value::as_f64).unwrap_or(rest);
                    if video {
                        (c.opacity, c.scale, c.rotation) = (n("opacity", 100.0), n("scale", 100.0), n("rotation", 0.0));
                    } else {
                        c.gain = n("gain", 0.0);
                    }
                    c.link = own(v, "link").and_then(Value::as_u64).and_then(|l| u32::try_from(l).ok());
                    lane.cuts.push(c);
                }
            }
            at += duration;
            fade = None;
        }
        lane
    }
}

pub fn read(text_in: &str) -> Result<Montage, ExchangeError> {
    let doc: Value = serde_json::from_str(text_in).map_err(|_| ExchangeError::Damaged)?;
    // Une collection contient des timelines : on prend la première.
    let doc = match schema(&doc) {
        "Timeline" => &doc,
        "SerializableCollection" => {
            list(&doc, "children").find(|c| schema(c) == "Timeline").ok_or(ExchangeError::Unknown)?
        }
        _ => return Err(ExchangeError::Unknown),
    };
    let stack = doc.get("tracks").ok_or(ExchangeError::Damaged)?;
    let n = |key: &str| own(doc, key).and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
    // La cadence n'est écrite nulle part : c'est celle des durées de la timeline.
    let ours = own(doc, "rate").and_then(Value::as_array).and_then(|r| {
        let at = |i: usize| r.get(i).and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok());
        Some(FrameRate::new(at(0)?, at(1)?).sane())
    });
    let rate = ours.or_else(|| {
        let mut votes: Map<String, Value> = Map::new();
        for v in list(stack, "children").filter(|t| t.get("kind").and_then(Value::as_str) != Some("Audio")) {
            for c in list(v, "children") {
                let r = c.get("source_range").and_then(|r| r.get("duration")).and_then(|d| d.get("rate"));
                if let Some(r) = r.and_then(Value::as_f64).filter(|r| (1.0..=240.0).contains(r)) {
                    let n = votes.get(&r.to_string()).and_then(Value::as_u64).unwrap_or(0);
                    votes.insert(r.to_string(), json!(n + 1));
                }
            }
        }
        let best = votes.iter().max_by_key(|(_, n)| n.as_u64())?.0.parse().ok()?;
        Some(cadence(best))
    });
    let mut reader = Reader { files: vec![] };
    let (mut video, mut audio) = (vec![], vec![]);
    for t in list(stack, "children").filter(|t| schema(t) == "Track") {
        if t.get("kind").and_then(Value::as_str) == Some("Audio") {
            audio.push(reader.lane(t, false));
        } else {
            video.push(reader.lane(t, true));
        }
    }
    let marks = list(stack, "markers")
        .filter_map(|k| {
            let t = time(k.get("marked_range").and_then(|r| r.get("start_time")))?;
            Some(Mark { t, name: text(k, "name") })
        })
        .collect();
    Ok(Montage {
        name: text(doc, "name"),
        rate: rate.unwrap_or_default(),
        width: n("width"),
        height: n("height"),
        files: reader.files,
        video,
        audio,
        marks,
    }
    .tidy())
}
