//! XML de Final Cut Pro 7 (`xmeml`) : la langue commune des bancs de montage. Tout s'y compte en images de la séquence.

use std::fmt::Write as _;

use openvids_core::{FrameRate, Time};
use roxmltree::{Document, Node, ParsingOptions};

use crate::ExchangeError;
use crate::model::{Cut, File, Lane, Mark, Montage, fitted};
use crate::url::{from_url, to_url};

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn rate(r: FrameRate) -> String {
    let base = r.num.div_ceil(r.den.max(1));
    format!("<rate><timebase>{base}</timebase><ntsc>{}</ntsc></rate>", if r.den == 1001 { "TRUE" } else { "FALSE" })
}

fn param(id: &str, name: &str, value: impl std::fmt::Display) -> String {
    format!("<parameter><parameterid>{id}</parameterid><name>{name}</name><value>{value}</value></parameter>")
}

fn effect(name: &str, id: &str, kind: &str, media: &str, params: &str) -> String {
    format!(
        "<filter><enabled>TRUE</enabled><effect><name>{name}</name><effectid>{id}</effectid>\
         <effectcategory>{kind}</effectcategory><effecttype>{kind}</effecttype><mediatype>{media}</mediatype>{params}\
         </effect></filter>\n"
    )
}

struct Writer<'a> {
    m: &'a Montage,
    out: String,
    /// Fichiers déjà décrits : ensuite, leur numéro suffit.
    told: Vec<bool>,
}

/// Où se trouve un clip dans le fichier XML : image ou son, piste, rang, et voie d'un son stéréo.
struct Spot<'a> {
    link: Option<u32>,
    id: String,
    video: bool,
    track: usize,
    rank: usize,
    cut: &'a Cut,
    channel: usize,
}

impl Writer<'_> {
    fn frames(&self, t: Time) -> i64 {
        self.m.rate.frame_at(self.m.rate.snap(t))
    }

    fn file(&mut self, i: usize) {
        let Some(f) = self.m.files.get(i) else { return };
        let id = i + 1;
        if self.told.get(i).copied().unwrap_or(true) {
            let _ = writeln!(self.out, "<file id=\"file-{id}\"/>");
            return;
        }
        if let Some(t) = self.told.get_mut(i) {
            *t = true;
        }
        let r = f.video.filter(|_| !f.image).map_or(self.m.rate, |v| v.2);
        let long = r.frames_in(f.duration).max(1);
        let _ = write!(
            self.out,
            "<file id=\"file-{id}\"><name>{}</name><pathurl>{}</pathurl>{}<duration>{long}</duration>\
             <timecode>{}<string>{}</string><frame>{}</frame></timecode><media>",
            esc(&f.name),
            esc(&to_url(&f.path)),
            rate(r),
            rate(r),
            r.timecode(f.origin),
            r.frame_at(f.origin),
        );
        if let Some((w, h, _)) = f.video {
            let _ = write!(
                self.out,
                "<video><samplecharacteristics>{}<width>{w}</width><height>{h}</height>\
                 <pixelaspectratio>square</pixelaspectratio></samplecharacteristics></video>",
                rate(r)
            );
        }
        if let Some((hz, ch)) = f.audio {
            let _ = write!(
                self.out,
                "<audio><samplecharacteristics><depth>16</depth><samplerate>{hz}</samplerate></samplecharacteristics>\
                 <channelcount>{ch}</channelcount></audio>"
            );
        }
        self.out.push_str("</media></file>\n");
    }

    fn filters(&mut self, c: &Cut, video: bool) {
        if c.speed.0 != c.speed.1 || c.reversed {
            let k = c.speed.0 as f64 / c.speed.1.max(1) as f64 * 100.0 * if c.reversed { -1.0 } else { 1.0 };
            let p = param("variablespeed", "variablespeed", 0)
                + &param("speed", "speed", k)
                + &param("reverse", "reverse", if c.reversed { "TRUE" } else { "FALSE" })
                + &param("frameblending", "frameblending", "FALSE");
            self.out.push_str(&effect("Time Remap", "timeremap", "motion", "video", &p));
        }
        if !video {
            if c.gain != 0.0 {
                let p = param("level", "Level", 10f64.powf(c.gain / 20.0).min(3.98107));
                self.out.push_str(&effect("Audio Levels", "audiolevels", "audiolevels", "audio", &p));
            }
            return;
        }
        // L'échelle de ce format part de la taille réelle de l'image, pas du cadre.
        let scale = c.scale * self.m.files.get(c.file).map_or(1.0, |f| fitted(f, self.m));
        if (scale - 100.0).abs() > 1e-6 || c.rotation != 0.0 {
            let p = param("scale", "Scale", scale) + &param("rotation", "Rotation", c.rotation);
            self.out.push_str(&effect("Basic Motion", "basic", "motion", "video", &p));
        }
        if c.opacity != 100.0 {
            self.out.push_str(&effect(
                "Opacity",
                "opacity",
                "motion",
                "video",
                &param("opacity", "opacity", c.opacity),
            ));
        }
    }

    fn transition(&mut self, a: Time, b: Time, align: &str, video: bool) {
        let (name, id, media) = if video {
            ("Cross Dissolve", "Cross Dissolve", "video")
        } else {
            ("Cross Fade (+3dB)", "KGAudioTransCrossFade3dB", "audio")
        };
        let _ = writeln!(
            self.out,
            "<transitionitem><start>{}</start><end>{}</end><alignment>{align}</alignment>{}<effect><name>{name}</name>\
             <effectid>{id}</effectid><effecttype>transition</effecttype><mediatype>{media}</mediatype></effect>\
             </transitionitem>",
            self.frames(a),
            self.frames(b),
            rate(self.m.rate),
        );
    }

    fn lane(&mut self, l: &Lane, track: usize, video: bool, channel: usize, spots: &[Spot]) {
        let r = self.m.rate;
        for (i, c) in l.cuts.iter().enumerate() {
            let before = i.checked_sub(1).and_then(|i| l.cuts.get(i)).filter(|p| p.end() == c.start);
            let after = l.cuts.get(i + 1).filter(|n| n.start == c.end());
            let head = before.and_then(|p| p.fade_out).or(c.fade_in).map(|d| r.snap(d));
            let tail = c.fade_out.or(after.and_then(|n| n.fade_in)).map(|d| r.snap(d));
            let half = |d: Time| r.snap(Time(d.0 / 2));
            let (mut start, mut end) = (self.frames(c.start), self.frames(c.end()));
            // Sous une transition, le bord du clip s'écrit −1 et ses images commencent avec elle.
            let mut early = Time::ZERO;
            if let Some(d) = head {
                let a = if before.is_some() { c.start - half(d) } else { c.start };
                early = c.start - a;
                self.transition(a, a + d, if before.is_some() { "center" } else { "start-black" }, video);
                start = -1;
            }
            let mut late = Time::ZERO;
            if let Some(d) = tail {
                if after.is_some() {
                    late = d - half(d);
                }
                end = -1;
            }
            let Some(f) = self.m.files.get(c.file) else { continue };
            let (n, d) = (c.speed.0.max(1), c.speed.1.max(1));
            // Ici, le point d'entrée se compte dans le média déjà ralenti ou accéléré, et depuis la fin s'il est à l'envers.
            let len = c.duration.scale(n, d);
            let from = if c.reversed { (f.duration - c.source_in - len).max(Time::ZERO) } else { c.source_in };
            let from = if c.frozen || f.image { Time::ZERO } else { self.m.rate.snap(from.scale(d, n)) } - early;
            let whole = if f.image || c.frozen { c.duration } else { f.duration.scale(d, n) };
            let id = clip_id(video, track, i, channel);
            let _ = write!(
                self.out,
                "<clipitem id=\"{id}\"{}><name>{}</name><enabled>{}</enabled><duration>{}</duration>{}\
                 <start>{start}</start><end>{end}</end><in>{}</in><out>{}</out>",
                if video { "" } else { " premiereChannelType=\"stereo\"" },
                esc(&c.name),
                if c.off { "FALSE" } else { "TRUE" },
                r.frames_in(whole),
                rate(r),
                self.frames(from),
                self.frames(from + early + c.duration + late),
            );
            if c.frozen {
                let _ = write!(
                    self.out,
                    "<stillframe>TRUE</stillframe><stillframeoffset>{}</stillframeoffset>",
                    self.frames(c.source_in)
                );
            }
            self.file(c.file);
            let _ = writeln!(
                self.out,
                "<sourcetrack><mediatype>{}</mediatype><trackindex>{}</trackindex></sourcetrack>",
                if video { "video" } else { "audio" },
                channel + 1
            );
            self.filters(c, video);
            // Image, voie gauche et voie droite d'une même prise se disent leurs voisins.
            let mine =
                |s: &&Spot| std::ptr::eq(s.cut, c) || (c.link.is_some() && s.link == c.link && s.cut.start == c.start);
            let kin: Vec<&Spot> = spots.iter().filter(mine).collect();
            if kin.len() > 1 {
                for s in kin {
                    let _ = writeln!(
                        self.out,
                        "<link><linkclipref>{}</linkclipref><mediatype>{}</mediatype><trackindex>{}</trackindex>\
                         <clipindex>{}</clipindex></link>",
                        s.id,
                        if s.video { "video" } else { "audio" },
                        s.track,
                        s.rank + 1,
                    );
                }
            }
            self.out.push_str("</clipitem>\n");
            if let Some(d) = tail.filter(|_| after.is_none()) {
                self.transition(c.end() - d, c.end(), "end-black", video);
            }
        }
    }
}

fn clip_id(video: bool, track: usize, rank: usize, channel: usize) -> String {
    format!("clip-{}{}-{}{}", if video { "v" } else { "a" }, track + 1, rank + 1, if channel > 0 { "-d" } else { "" })
}

pub fn write(m: &Montage) -> String {
    let mut spots: Vec<Spot> = vec![];
    for (t, l) in m.video.iter().enumerate() {
        for (i, c) in l.cuts.iter().enumerate() {
            let id = clip_id(true, t, i, 0);
            spots.push(Spot { link: c.link, id, video: true, track: t + 1, rank: i, cut: c, channel: 0 });
        }
    }
    for (t, l) in m.audio.iter().enumerate() {
        for channel in 0..2 {
            for (i, c) in l.cuts.iter().enumerate() {
                let id = clip_id(false, t, i, channel);
                let track = t * 2 + channel + 1;
                spots.push(Spot { link: c.link, id, video: false, track, rank: i, cut: c, channel });
            }
        }
    }
    debug_assert!(spots.iter().all(|s| s.channel < 2));
    let end = m.video.iter().chain(&m.audio).flat_map(|l| &l.cuts).map(Cut::end).max().unwrap_or_default();
    let mut w = Writer { m, out: String::new(), told: vec![false; m.files.len()] };
    let long = w.frames(end);
    let _ = write!(
        w.out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\">\n<sequence id=\"sequence-1\">\
         <name>{}</name><duration>{long}</duration>{}<timecode>{}<string>{}</string><frame>0</frame><displayformat>{}\
         </displayformat></timecode>\n<media>\n<video><format><samplecharacteristics>{}<width>{}</width>\
         <height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>\n",
        esc(&m.name),
        rate(m.rate),
        rate(m.rate),
        m.rate.timecode(Time::ZERO),
        if m.rate.timecode(Time::ZERO).contains(';') { "DF" } else { "NDF" },
        rate(m.rate),
        m.width,
        m.height,
    );
    for (t, l) in m.video.iter().enumerate() {
        w.out.push_str("<track>\n");
        w.lane(l, t, true, 0, &spots);
        let _ = writeln!(
            w.out,
            "<enabled>{}</enabled><locked>FALSE</locked></track>",
            if l.muted { "FALSE" } else { "TRUE" }
        );
    }
    w.out.push_str(
        "</video>\n<audio><numOutputChannels>2</numOutputChannels><format><samplecharacteristics><depth>16</depth>\
         <samplerate>48000</samplerate></samplecharacteristics></format>\n",
    );
    for (t, l) in m.audio.iter().enumerate() {
        for channel in 0..2 {
            let _ = writeln!(
                w.out,
                "<track currentExplodedTrackIndex=\"{channel}\" totalExplodedTrackCount=\"2\" premiereTrackType=\"Stereo\">"
            );
            w.lane(l, t, false, channel, &spots);
            let _ = writeln!(
                w.out,
                "<enabled>{}</enabled><locked>FALSE</locked><outputchannelindex>{}</outputchannelindex></track>",
                if l.muted { "FALSE" } else { "TRUE" },
                channel + 1
            );
        }
    }
    w.out.push_str("</audio>\n</media>\n");
    for k in &m.marks {
        let _ = writeln!(
            w.out,
            "<marker><name>{}</name><comment></comment><in>{}</in><out>-1</out></marker>",
            esc(&k.name),
            w.m.rate.frame_at(k.t)
        );
    }
    w.out.push_str("</sequence>\n</xmeml>\n");
    w.out
}

// ─── Lecture ────────────────────────────────────────────────────────────────

fn kid<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    kid(n, name)?.text().map(str::trim)
}

fn num(n: Node, name: &str) -> Option<i64> {
    let v = text(n, name)?;
    v.parse().ok().or_else(|| v.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v as i64))
}

fn yes(n: Node, name: &str) -> Option<bool> {
    text(n, name).map(|v| v.eq_ignore_ascii_case("true"))
}

fn read_rate(n: Node) -> Option<FrameRate> {
    let r = kid(n, "rate")?;
    let base = u32::try_from(num(r, "timebase")?).ok().filter(|b| (1..=1000).contains(b))?;
    Some(if yes(r, "ntsc") == Some(true) { FrameRate::new(base * 1000, 1001) } else { FrameRate::new(base, 1) })
}

struct Reader<'a> {
    files: Vec<File>,
    ids: Vec<&'a str>,
    /// Tous les clips qui portent un numéro, et le groupe auquel ils appartiennent.
    links: Vec<(&'a str, u32)>,
    size: (u32, u32),
    rate: FrameRate,
}

impl<'a> Reader<'a> {
    fn file(&mut self, clip: Node<'a, 'a>) -> Option<usize> {
        let f = kid(clip, "file")?;
        let id = f.attribute("id").unwrap_or_default();
        if let Some(i) = self.ids.iter().position(|x| !id.is_empty() && *x == id) {
            return Some(i);
        }
        let path = from_url(text(f, "pathurl")?);
        let r = read_rate(f).unwrap_or(self.rate);
        let media = kid(f, "media");
        let video = media.and_then(|m| kid(m, "video")).map(|v| {
            let s = kid(v, "samplecharacteristics");
            let n = |k| s.and_then(|s| num(s, k)).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            (n("width"), n("height"), r)
        });
        self.files.push(File {
            name: text(f, "name").map(str::to_owned).unwrap_or_default(),
            path,
            duration: r.time_of(num(f, "duration").unwrap_or(0).max(0)),
            video,
            ..File::default()
        });
        self.ids.push(id);
        Some(self.files.len() - 1)
    }

    fn cut(&mut self, n: Node<'a, 'a>, video: bool) -> Option<Cut> {
        let r = read_rate(n).unwrap_or(self.rate);
        let seq = self.rate;
        let file = self.file(n)?;
        let (mut start, mut end) = (num(n, "start")?, num(n, "end")?);
        let (from, to) = (num(n, "in").unwrap_or(0), num(n, "out").unwrap_or(0));
        // La transition voisine dit où tombe la coupe.
        let near = |next: bool| {
            let t = if next { n.next_sibling_element() } else { n.prev_sibling_element() };
            let t = t.filter(|t| t.has_tag_name("transitionitem"))?;
            let (a, b) = (num(t, "start")?, num(t, "end")?);
            let cut = match text(t, "alignment").unwrap_or("center") {
                "start" | "start-black" => a,
                "end" | "end-black" => b,
                _ => a + (b - a) / 2,
            };
            Some((a, b, cut))
        };
        let (head, tail) = (near(false), near(true));
        let mut early = 0;
        if start < 0 {
            let (a, _, cut) = head?;
            (start, early) = (cut, cut - a);
        }
        if end < 0 {
            end = tail.map(|t| t.2).unwrap_or(start + (to - from) - early);
        }
        let mut c = Cut {
            name: text(n, "name").unwrap_or_default().to_owned(),
            file,
            start: seq.time_of(start),
            duration: seq.time_of(end) - seq.time_of(start),
            source_in: r.time_of(from + early),
            off: yes(n, "enabled") == Some(false),
            fade_in: head.map(|(a, b, _)| seq.time_of(b - a)),
            fade_out: tail.map(|(a, b, _)| seq.time_of(b - a)),
            ..Cut::default()
        };
        for e in n.children().filter(|f| f.has_tag_name("filter") && yes(*f, "enabled") != Some(false)) {
            let Some(e) = kid(e, "effect") else { continue };
            let param = |id: &str| {
                let p = e.children().find(|p| p.has_tag_name("parameter") && text(*p, "parameterid") == Some(id))?;
                text(p, "value")
            };
            let value = |id: &str| param(id)?.parse::<f64>().ok().filter(|v| v.is_finite());
            match text(e, "effectid").unwrap_or_default() {
                "timeremap" => {
                    let k = value("speed").unwrap_or(100.0);
                    c.reversed = k < 0.0 || param("reverse").is_some_and(|v| v.eq_ignore_ascii_case("true"));
                    c.frozen = k == 0.0;
                    if k != 0.0 {
                        c.speed = ((k.abs() * 100.0).round().clamp(1.0, 1e8) as i64, 10000);
                    }
                }
                "basic" if video => {
                    c.scale = value("scale").unwrap_or(100.0);
                    c.rotation = value("rotation").unwrap_or(0.0);
                }
                "opacity" if video => c.opacity = value("opacity").unwrap_or(100.0),
                "audiolevels" if !video => c.gain = 20.0 * value("level").unwrap_or(1.0).max(1e-5).log10(),
                _ => {}
            }
        }
        if let Some(f) = self.files.get(file) {
            let (num, den) = c.speed;
            c.source_in = c.source_in.scale(num, den);
            if c.reversed && f.duration > Time::ZERO {
                c.source_in = (f.duration - c.source_in - c.duration.scale(num, den)).max(Time::ZERO);
            }
        }
        if yes(n, "stillframe") == Some(true) {
            c.frozen = true;
            c.source_in = r.time_of(num(n, "stillframeoffset").unwrap_or(0));
        }
        let id = n.attribute("id").unwrap_or_default();
        c.link = self.links.iter().find(|(x, _)| *x == id).map(|(_, g)| *g);
        Some(c)
    }

    fn lanes(&mut self, media: Node<'a, 'a>, kind: &str) -> Vec<Lane> {
        let video = kind == "video";
        let mut out: Vec<Lane> = vec![];
        for t in kid(media, kind).into_iter().flat_map(|m| m.children()).filter(|t| t.has_tag_name("track")) {
            // Voie droite d'un son stéréo : la gauche a déjà tout dit.
            if t.attribute("currentExplodedTrackIndex").is_some_and(|i| i != "0") {
                continue;
            }
            let lane = Lane {
                muted: yes(t, "enabled") == Some(false),
                cuts: t.children().filter(|c| c.has_tag_name("clipitem")).filter_map(|c| self.cut(c, video)).collect(),
                ..Lane::default()
            };
            let place =
                |l: &Lane| l.cuts.iter().map(|c| (c.file, c.start, c.duration, c.source_in)).collect::<Vec<_>>();
            let right = |t: Node| {
                let mut s = t.descendants().filter(|n| n.has_tag_name("sourcetrack")).peekable();
                s.peek().is_some() && s.all(|s| num(s, "trackindex") == Some(2))
            };
            if !video && right(t) && out.last().is_some_and(|l| place(l) == place(&lane)) {
                continue;
            }
            out.push(lane);
        }
        out
    }
}

pub fn read(input: &str) -> Result<Montage, ExchangeError> {
    let options = ParsingOptions { allow_dtd: true, nodes_limit: 4_000_000, ..ParsingOptions::default() };
    let doc = Document::parse_with_options(input, options).map_err(|_| ExchangeError::Damaged)?;
    let root = doc.root_element();
    if !root.has_tag_name("xmeml") {
        return Err(ExchangeError::Unknown);
    }
    let find = |n: &Node| n.has_tag_name("sequence") && kid(*n, "media").is_some();
    let seq = root.descendants().find(find).ok_or(ExchangeError::Empty)?;
    let media = kid(seq, "media").ok_or(ExchangeError::Damaged)?;
    let rate = read_rate(seq).ok_or(ExchangeError::Damaged)?;
    let size = kid(media, "video").and_then(|v| kid(v, "format")).and_then(|f| kid(f, "samplecharacteristics"));
    let n = |k| size.and_then(|s| num(s, k)).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
    let mut links: Vec<(&str, u32)> = vec![];
    for c in media.descendants().filter(|c| c.has_tag_name("clipitem")) {
        let refs: Vec<&str> =
            c.children().filter(|l| l.has_tag_name("link")).filter_map(|l| text(l, "linkclipref")).collect();
        if refs.len() < 2 || refs.iter().any(|r| links.iter().any(|(x, _)| x == r)) {
            continue;
        }
        let group = links.last().map_or(1, |l| l.1 + 1);
        links.extend(refs.into_iter().map(|r| (r, group)));
    }
    let mut r = Reader { files: vec![], ids: vec![], links, size: (n("width"), n("height")), rate };
    let (video, audio) = (r.lanes(media, "video"), r.lanes(media, "audio"));
    let marks = seq
        .children()
        .filter(|k| k.has_tag_name("marker"))
        .filter_map(|k| Some(Mark { t: rate.time_of(num(k, "in")?), name: text(k, "name").unwrap_or_default().into() }))
        .collect();
    let mut m = Montage {
        name: text(seq, "name").unwrap_or_default().to_owned(),
        rate,
        width: r.size.0,
        height: r.size.1,
        files: r.files,
        video,
        audio,
        marks,
    };
    // L'échelle revient au cadre, quand la taille du fichier est connue.
    let fits: Vec<f64> = m.files.iter().map(|f| fitted(f, &m)).collect();
    for c in m.video.iter_mut().flat_map(|l| &mut l.cuts) {
        c.scale /= fits.get(c.file).copied().filter(|f| *f > 0.0).unwrap_or(1.0);
    }
    Ok(m.tidy())
}
