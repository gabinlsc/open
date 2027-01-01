//! EDL CMX 3600 : une piste d'image, des codes temporels, et c'est tout. Tout le monde sait le lire.

use openvids_core::{FrameRate, Time};

use crate::ExchangeError;
use crate::model::{Cut, File, Lane, Montage};

/// Le montage commence à une heure, comme le veut l'usage.
const HOUR: &str = "01:00:00:00";

fn drops(r: FrameRate) -> bool {
    r.den == 1001 && r.num.div_ceil(r.den) % 30 == 0
}

/// Nombre d'images d'un code temporel.
fn frames(tc: &str, r: FrameRate, drop: bool) -> Option<i64> {
    let mut p = tc.split([':', ';', '.']).map(|x| x.parse::<i64>().ok());
    let (h, m, s, f) = (p.next()??, p.next()??, p.next()??, p.next()??);
    let base = i64::from(r.num.div_ceil(r.den.max(1))).max(1);
    let mut n = ((h * 60 + m) * 60 + s) * base + f;
    if drop {
        let minutes = h * 60 + m;
        n -= base / 15 * (minutes - minutes / 10);
    }
    Some(n)
}

/// L'instant que dit un code temporel de caméra ; `;` ou `.` avant les images : notation « drop ».
pub fn time_of(tc: &str, r: FrameRate) -> Option<Time> {
    Some(r.time_of(frames(tc.trim(), r, drops(r) && tc.contains([';', '.']))?))
}

/// Huit lettres ou chiffres : c'est tout ce que le format accepte comme nom de bobine.
fn reel(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |x| x.0);
    let clean: String = stem.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    if clean.is_empty() { "AX".into() } else { clean.to_ascii_uppercase() }
}

/// Le fondu à l'entrée du clip `i` : sa durée, et ce qui en tombe avant la coupe. Un clip pris dès sa première image
/// n'a rien à montrer avant : le fondu commence alors plus tard, un code temporel négatif n'existe pas.
fn fade(lane: &Lane, i: usize, r: FrameRate) -> Option<(Time, Time)> {
    let c = lane.cuts.get(i)?;
    let before = i.checked_sub(1).and_then(|i| lane.cuts.get(i)).filter(|p| p.end() == c.start && !p.off);
    let d = r.snap(before.and_then(|p| p.fade_out).or(c.fade_in)?);
    if before.is_none() {
        return Some((d, Time::ZERO));
    }
    let half = r.snap(Time(d.0 / 2));
    let spare = if c.frozen { half } else { c.source_in.scale(c.speed.1.max(1), c.speed.0.max(1)).max(Time::ZERO) };
    let early = half.min(r.time_of(r.frame_at(spare)));
    Some((d - half + early, early))
}

/// Combien de fondus seront plus courts que dans le montage.
pub fn shortened(m: &Montage) -> usize {
    let lanes = m.video.iter().take(1).chain(m.audio.iter().take(4));
    let short = |l: &Lane| {
        let whole = |i: usize| l.cuts.get(i).and_then(|c| l.cuts.get(i.checked_sub(1)?)?.fade_out.or(c.fade_in));
        (0..l.cuts.len())
            .filter(|&i| fade(l, i, m.rate).zip(whole(i)).is_some_and(|((d, _), w)| d < m.rate.snap(w)))
            .count()
    };
    lanes.map(short).sum()
}

pub fn write(m: &Montage) -> String {
    let r = m.rate;
    let origin = r.time_of(frames(HOUR, r, drops(r)).unwrap_or_default());
    let tc = |t: Time| r.timecode(r.snap(t));
    let title: String = m.name.chars().filter(|c| !c.is_control()).take(70).collect();
    let mut out = format!("TITLE: {title}\r\nFCM: {}\r\n", if drops(r) { "DROP FRAME" } else { "NON-DROP FRAME" });
    let mut n = 0;
    let lanes = m.video.first().map(|l| ("V", l)).into_iter().chain(["A", "A2", "A3", "A4"].into_iter().zip(&m.audio));
    for (channel, lane) in lanes {
        for (i, c) in lane.cuts.iter().enumerate().filter(|(_, c)| !c.off) {
            let Some(f) = m.files.get(c.file) else { continue };
            n += 1;
            let k = |t: Time| if c.frozen { Time::ZERO } else { t.scale(c.speed.0, c.speed.1.max(1)) };
            let before = i.checked_sub(1).and_then(|i| lane.cuts.get(i)).filter(|p| p.end() == c.start && !p.off);
            let arriving = fade(lane, i, r);
            let after = lane.cuts.get(i + 1).filter(|x| x.start == c.end() && !x.off);
            // Un fondu à cheval sur la coupe commence, dans une EDL, avec le clip qui arrive.
            let early = arriving.map_or(Time::ZERO, |f| f.1);
            let short = after.and_then(|_| fade(lane, i + 1, r)).map_or(Time::ZERO, |f| f.1);
            let (a, b) = (c.start - early, c.end() - short);
            let from = f.origin + c.source_in - k(early);
            let line = |out: &mut String, reel: &str, how: &str, s: (Time, Time), rec: (Time, Time)| {
                out.push_str(&format!(
                    "{n:03}  {reel:<8} {channel:<5} {how:<8} {} {} {} {}\r\n",
                    tc(s.0),
                    tc(s.1),
                    tc(rec.0 + origin),
                    tc(rec.1 + origin)
                ));
            };
            let name = reel(&f.name);
            let rec = (a, b);
            let src = (from, from + k(b - a).max(r.frame()));
            if let Some((d, _)) = arriving {
                let old = before.and_then(|p| Some((p, m.files.get(p.file)?)));
                let (left, t) = old.map_or(("BL".to_owned(), Time::ZERO), |(p, f)| {
                    (reel(&f.name), f.origin + p.source_in + (a - p.start).scale(p.speed.0, p.speed.1.max(1)))
                });
                line(&mut out, &left, "C", (t, t), (a, a));
                line(&mut out, &name, &format!("D    {:03}", r.frames_in(d)), src, rec);
                if let Some((p, _)) = old {
                    out.push_str(&format!("* FROM CLIP NAME: {}\r\n* TO CLIP NAME: {}\r\n", p.name, c.name));
                } else {
                    out.push_str(&format!("* TO CLIP NAME: {}\r\n", c.name));
                }
            } else {
                line(&mut out, &name, "C", src, rec);
                out.push_str(&format!("* FROM CLIP NAME: {}\r\n", c.name));
            }
            if c.speed.0 != c.speed.1 || c.reversed || c.frozen {
                let fps = if c.frozen { 0.0 } else { r.as_f64() * c.speed.0 as f64 / c.speed.1.max(1) as f64 };
                let fps = if c.reversed { -fps } else { fps };
                out.push_str(&format!("M2   {name:<8} {fps:05.1}                {}\r\n", tc(from)));
            }
            out.push_str(&format!("* SOURCE FILE: {}\r\n", f.path));
        }
    }
    out
}

pub fn read(text: &str, rate: FrameRate) -> Result<Montage, ExchangeError> {
    let mut m = Montage { rate, video: vec![Lane::default()], ..Montage::default() };
    let mut drop = drops(rate);
    let mut hour: Option<Time> = None;
    // Dernier événement lu : sa piste et sa place, pour les commentaires qui suivent.
    let mut last: Option<(bool, usize, usize)> = None;
    let mut seen = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(t) = line.strip_prefix("TITLE:") {
            (m.name, seen) = (t.trim().to_owned(), true);
            continue;
        }
        if let Some(t) = line.strip_prefix("FCM:") {
            drop = t.trim() == "DROP FRAME" && rate.num.div_ceil(rate.den.max(1)) % 30 == 0;
            seen = true;
            continue;
        }
        let comment = line.trim_start_matches('*').trim_start();
        let after = |key: &str| comment.strip_prefix(key).map(|v| v.trim().to_owned());
        if let Some((video, l, i)) = last {
            let lanes = if video { &m.video } else { &m.audio };
            let fade = lanes.get(l).and_then(|l| l.cuts.get(i)).is_some_and(|c| c.fade_in.is_some());
            let name = after("TO CLIP NAME:").or_else(|| after("FROM CLIP NAME:").filter(|_| !fade));
            let path = after("SOURCE FILE:");
            let file = lanes.get(l).and_then(|l| l.cuts.get(i)).map(|c| c.file);
            if let (Some(path), Some(f)) = (path, file.and_then(|f| m.files.get_mut(f))) {
                f.name = path.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
                f.path = path;
                continue;
            }
            let lanes = if video { &mut m.video } else { &mut m.audio };
            let Some(c) = lanes.get_mut(l).and_then(|l| l.cuts.get_mut(i)) else { continue };
            if let Some(name) = name {
                if let Some(f) = m.files.get_mut(c.file).filter(|f| f.path.is_empty()) {
                    f.name = name.clone();
                }
                c.name = name;
                continue;
            }
            if let Some(speed) = line.strip_prefix("M2").and_then(|r| r.split_whitespace().nth(1)?.parse::<f64>().ok())
            {
                let k = speed / rate.as_f64();
                c.frozen = speed == 0.0;
                c.reversed = speed < 0.0;
                if speed != 0.0 {
                    c.speed = ((k.abs() * 1000.0).round().max(1.0) as i64, 1000);
                }
                continue;
            }
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let [num, reel, channel, how, rest @ ..] = words.as_slice() else { continue };
        if num.parse::<u32>().is_err() || rest.len() < 4 {
            continue;
        }
        let codes: Vec<Time> = rest
            .iter()
            .rev()
            .take(4)
            .rev()
            .filter_map(|t| Some(rate.time_of(frames(t, rate, drop || t.contains(';'))?)))
            .collect();
        let [src_in, _, rec_in, rec_out] = codes[..] else { return Err(ExchangeError::Damaged) };
        seen = true;
        if rec_in == rec_out {
            // Moitié sortante d'un fondu : le clip d'avant est déjà là.
            continue;
        }
        let whole = *hour.get_or_insert_with(|| {
            let h = rate.time_of(frames(HOUR, rate, drop).unwrap_or_default());
            if rec_in >= h { h.scale(rec_in.0 / h.0.max(1), 1) } else { Time::ZERO }
        });
        let fade = how.starts_with(['D', 'W']).then(|| rest.first()?.parse::<i64>().ok()).flatten();
        let file = m.files.iter().position(|f| f.name == **reel).unwrap_or_else(|| {
            m.files.push(File { name: (*reel).to_owned(), ..File::default() });
            m.files.len() - 1
        });
        let mut c = Cut {
            name: (*reel).to_owned(),
            file,
            start: rec_in - whole,
            duration: rec_out - rec_in,
            source_in: src_in,
            ..Cut::default()
        };
        // « B » : image et son ; « AA/V » aussi.
        let up = channel.to_ascii_uppercase();
        let (image, sound) = (up == "B" || up.contains('V'), up == "B" || up.contains('A'));
        let mut put = |video: bool, l: usize, c: Cut| {
            let lanes = if video { &mut m.video } else { &mut m.audio };
            while lanes.len() <= l {
                lanes.push(Lane::default());
            }
            let Some(lane) = lanes.get_mut(l) else { return };
            let mut c = c;
            if let Some(n) = fade {
                let d = rate.time_of(n);
                if let Some(p) = lane.cuts.last_mut().filter(|p| p.end() == c.start) {
                    // Le fondu se pose à cheval sur la coupe : chacun en prend la moitié.
                    let half = rate.snap(Time(d.0 / 2));
                    p.duration += half;
                    p.fade_out = Some(d);
                    (c.start, c.duration, c.source_in) = (c.start + half, c.duration - half, c.source_in + half);
                } else {
                    c.fade_in = Some(d);
                }
            }
            lane.cuts.push(c);
            last = Some((video, l, lane.cuts.len() - 1));
        };
        if sound {
            let l = up.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<usize>().unwrap_or(1).clamp(1, 32) - 1;
            let mut s = c.clone();
            s.link = image.then_some(m_link(&words));
            put(false, l, s);
        }
        if image {
            c.link = sound.then_some(m_link(&words));
            put(true, 0, c);
        }
    }
    if !seen {
        return Err(ExchangeError::Unknown);
    }
    // Deux bobines du même fichier n'en font qu'une.
    for i in 0..m.files.len() {
        let same = m.files.iter().position(|f| !f.path.is_empty() && m.files.get(i).is_some_and(|x| x.path == f.path));
        if let Some(j) = same.filter(|j| *j < i) {
            m.video
                .iter_mut()
                .chain(&mut m.audio)
                .flat_map(|l| &mut l.cuts)
                .filter(|c| c.file == i)
                .for_each(|c| c.file = j);
        }
    }
    // Au-delà d'une heure, c'est l'heure de la caméra, pas une place dans le fichier. L'origine exacte est dans le
    // fichier, qu'on ne lit pas ici : la plus petite connue s'en approche, et l'appli la remplace si elle la trouve.
    for (i, f) in m.files.iter_mut().enumerate() {
        let mut cuts: Vec<&mut Cut> =
            m.video.iter_mut().chain(&mut m.audio).flat_map(|l| &mut l.cuts).filter(|c| c.file == i).collect();
        let first = cuts.iter().map(|c| c.source_in).min().unwrap_or_default();
        if first >= Time::secs(3600) {
            f.origin = first;
            cuts.iter_mut().for_each(|c| c.source_in -= first);
        }
    }
    Ok(m.tidy())
}

/// Image et son d'une même ligne vont ensemble : le numéro de l'événement sert de lien.
fn m_link(words: &[&str]) -> u32 {
    words.first().and_then(|n| n.parse().ok()).unwrap_or(0)
}
