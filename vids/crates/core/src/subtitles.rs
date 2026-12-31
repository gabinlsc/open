//! Sous-titres : lire et écrire SRT et VTT, et mettre en lignes des mots entendus.

use crate::{Caption, Time};

/// Un mot et le moment où il est dit.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub start: Time,
    pub end: Time,
    pub text: String,
}

/// `12:34,567`, `1:02:03.4`… Virgule ou point, heures facultatives.
fn stamp(s: &str) -> Option<Time> {
    let s = s.trim().replace(',', ".");
    let (whole, part) = s.split_once('.').unwrap_or((&s, "0"));
    let mut secs = 0i64;
    let list: Vec<&str> = whole.split(':').collect();
    if !(2..=3).contains(&list.len()) {
        return None;
    }
    for x in list {
        secs = secs.checked_mul(60)?.checked_add(x.trim().parse::<u32>().ok()?.into())?;
    }
    let digits: String = part.chars().take(3).collect();
    let ms = digits.parse::<i64>().ok()? * 10i64.pow(3 - digits.len() as u32);
    (secs < 360_000).then(|| Time::secs(secs) + Time::millis(ms))
}

fn span(line: &str) -> Option<(Time, Time)> {
    let (a, b) = line.split_once("-->")?;
    // Après l'heure de fin, VTT peut donner une position : on ne garde que l'heure.
    Some((stamp(a)?, stamp(b.split_whitespace().next()?)?))
}

/// Retire les balises (`<i>`, `<c.jaune>`, `{\an8}`) et rend les caractères protégés.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let close = match c {
            '<' if rest[1..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '/') => Some('>'),
            '{' if rest[1..].starts_with('\\') => Some('}'),
            _ => None,
        };
        if let Some(end) = close.and_then(|z| rest.find(z)) {
            rest = &rest[end + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", "\u{a0}"), ("&lrm;", ""), ("&rlm;", ""), ("&amp;", "&")] {
        out = out.replace(a, b);
    }
    out.trim().to_owned()
}

/// Texte d'un fichier, quel que soit son codage : UTF-8, UTF-16, ou l'ancien codage de Windows.
pub fn decode(raw: &[u8]) -> String {
    let wide = |b: &[u8], big: bool| {
        let v: Vec<u16> = b
            .chunks_exact(2)
            .map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&v)
    };
    match raw {
        [0xff, 0xfe, rest @ ..] => return wide(rest, false),
        [0xfe, 0xff, rest @ ..] => return wide(rest, true),
        _ => {}
    }
    match std::str::from_utf8(raw) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_owned(),
        // Windows-1252 : le latin, plus quelques signes à la place des codes de commande.
        Err(_) => raw
            .iter()
            .map(|&b| match b {
                0x80 => '€',
                0x85 => '…',
                0x8c => 'Œ',
                0x91 => '‘',
                0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x96 => '–',
                0x97 => '—',
                0x9c => 'œ',
                _ => char::from(b),
            })
            .collect(),
    }
}

/// Lit un fichier SRT ou VTT. Ce qui est illisible est sauté ; les numéros sont ignorés.
pub fn parse(text: &str) -> Vec<Caption> {
    let mut out: Vec<Caption> = vec![];
    let mut lines = text.lines().map(str::trim_end).peekable();
    while let Some(l) = lines.next() {
        let Some((start, end)) = span(l) else { continue };
        let mut body = vec![];
        while let Some(l) = lines.peek() {
            if l.trim().is_empty() || l.contains("-->") {
                break;
            }
            body.push(plain(l));
            lines.next();
        }
        // Un numéro collé à l'heure suivante, faute de ligne vide.
        if lines.peek().is_some_and(|l| l.contains("-->")) && body.last().is_some_and(|l| l.parse::<u32>().is_ok()) {
            body.pop();
        }
        body.retain(|l| !l.is_empty());
        if end > start && !body.is_empty() {
            out.push(Caption { id: 0, start, end, text: body.join("\n") });
        }
    }
    out.sort_by_key(|c| c.start);
    out
}

fn clock(t: Time, dot: char) -> String {
    let ms = (t.as_secs() * 1000.0).round().max(0.0) as i64;
    format!("{:02}:{:02}:{:02}{dot}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn srt(items: &[Caption]) -> String {
    // Une ligne vide au milieu d'un texte couperait le sous-titre en deux.
    let body = |t: &str| t.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\r\n");
    let kept = items.iter().filter(|c| !c.text.trim().is_empty());
    kept.enumerate()
        .map(|(i, c)| {
            format!("{}\r\n{} --> {}\r\n{}\r\n\r\n", i + 1, clock(c.start, ','), clock(c.end, ','), body(&c.text))
        })
        .collect()
}

pub fn vtt(items: &[Caption]) -> String {
    let body = |t: &str| {
        let t = t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        t.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\n")
    };
    let mut out = String::from("WEBVTT\n\n");
    for c in items.iter().filter(|c| !c.text.trim().is_empty()) {
        out += &format!("{} --> {}\n{}\n\n", clock(c.start, '.'), clock(c.end, '.'), body(&c.text));
    }
    out
}

/// Lettres par ligne, lignes, et durées : ce qu'on lit sans effort.
const WIDE: usize = 40;
const LONG: Time = Time::secs(6);
const SHORT: Time = Time::millis(1000);
const PAUSE: Time = Time::millis(700);

/// Coupe un texte en deux lignes équilibrées s'il est trop long pour une seule.
fn wrap(words: &[&str]) -> String {
    let len = |w: &[&str]| w.iter().map(|x| x.chars().count() + 1).sum::<usize>().saturating_sub(1);
    if len(words) <= WIDE || words.len() < 2 {
        return words.join(" ");
    }
    let cut = (1..words.len()).min_by_key(|&i| len(&words[..i]).max(len(&words[i..]))).unwrap_or(1);
    format!("{}\n{}", words[..cut].join(" "), words[cut..].join(" "))
}

/// Coupe une phrase trop longue là où elle respire, en parts à peu près égales : pas de mot seul à la fin.
fn split<'a>(words: &'a [Word], out: &mut Vec<&'a [Word]>) {
    let letters = |w: &[Word]| w.iter().map(|x| x.text.chars().count() + 1).sum::<usize>().saturating_sub(1);
    let (Some(first), Some(last)) = (words.first(), words.last()) else { return };
    if words.len() < 2 || (letters(words) <= WIDE * 2 && last.end - first.start <= LONG) {
        return out.push(words);
    }
    let cost = |i: &usize| {
        let (a, b) = words.split_at(*i);
        let uneven = letters(a).abs_diff(letters(b)) as f64;
        let breath = b.first().zip(a.last()).map_or(0.0, |(n, p)| (n.start - p.end).as_secs().clamp(0.0, 1.0));
        let comma = a.last().is_some_and(|w| w.text.ends_with([',', ';', ':']));
        // « couper une vidéo en » : un petit mot appartient à la suite.
        let small = !comma && a.last().is_some_and(|w| w.text.chars().count() <= 3);
        uneven + if small { 18.0 } else { 0.0 } - if comma { 30.0 } else { 0.0 } - breath * 40.0
    };
    let at = (1..words.len()).min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap_or(1);
    let (a, b) = words.split_at(at);
    split(a, out);
    split(b, out);
}

/// Range des mots en sous-titres : on coupe aux phrases, aux silences, et avant que ce soit trop long à lire.
pub fn lay_out(words: &[Word]) -> Vec<Caption> {
    let mut groups: Vec<&[Word]> = vec![];
    let ends = |w: &Word| w.text.ends_with(['.', '!', '?', '…']);
    for phrase in words.chunk_by(|a, b| !ends(a) && b.start - a.end <= PAUSE) {
        split(phrase, &mut groups);
    }
    let mut out: Vec<Caption> = groups
        .iter()
        .filter_map(|g| {
            let text = wrap(&g.iter().map(|w| w.text.as_str()).collect::<Vec<_>>());
            Some(Caption { id: 0, start: g.first()?.start, end: g.last()?.end, text })
        })
        .collect();
    // Assez longtemps pour être lu, sans mordre sur le suivant ; et pas de clignotement entre deux.
    for i in 0..out.len() {
        let next = out.get(i + 1).map(|c| c.start);
        if let Some(c) = out.get_mut(i) {
            c.end = c.end.max(c.start + SHORT);
            if let Some(n) = next {
                if c.end > n || n - c.end < Time::millis(250) {
                    c.end = n;
                }
            }
        }
    }
    out.retain(|c| c.end > c.start);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn srt_and_vtt_go_there_and_back() {
        let items = parse(
            "1\n00:00:01,000 --> 00:00:02,500\nBonjour <i>vous</i>\nà tous\n\n2\n01:00:03,040 --> 01:00:04,000\n1 < 2 & 3\n",
        );
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "Bonjour vous\nà tous");
        assert_eq!((items[1].start, items[1].end), (Time::millis(3_603_040), Time::secs(3604)));
        for text in [srt(&items), vtt(&items)] {
            assert_eq!(parse(&text), items, "{text}");
        }
        assert!(vtt(&items).starts_with("WEBVTT\n\n00:00:01.000 --> 00:00:02.500\n"));
    }

    #[test]
    fn odd_files_are_read_anyway() {
        // Sans heures, avec une position, sans ligne vide entre deux, et du bruit.
        let t = "WEBVTT - essai\n\nNOTE rien\n\nintro\n00:01.5 --> 00:03.000 line:0 align:start\n{\\an8}Un\n2\n00:00:04.000 --> 00:00:05.000\nDeux\n\nxx --> yy\nnon\n\n00:09.000 --> 00:08.000\nà l'envers\n";
        let items = parse(t);
        assert_eq!(items.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Un", "Deux"]);
        assert_eq!(items[0].start, Time::millis(1500));
        assert_eq!(parse(""), []);
        assert_eq!(decode(b"\xff\xfeA\x00\xe9\x00"), "Aé");
        assert_eq!(decode(b"d\xe9j\xe0 l\x92"), "déjà l’");
        assert_eq!(decode("\u{feff}é".as_bytes()), "é");
    }

    #[test]
    fn words_become_readable_lines() {
        let mut t = 0;
        let mut say = |text: &str, gap: i64| {
            t += gap;
            let w = Word { start: Time::millis(t), end: Time::millis(t + 300), text: text.into() };
            t += 300;
            w
        };
        let mut words = vec![];
        for w in "Bonjour à tous, et bienvenue dans ce petit film.".split(' ') {
            words.push(say(w, 0));
        }
        for w in
            "On va voir comment couper un plan sans se tromper, puis comment ajouter une musique qui reste discrète"
                .split(' ')
        {
            words.push(say(w, 20));
        }
        words.push(say("Voilà.", 3000));
        let c = lay_out(&words);
        assert_eq!(c[0].text, "Bonjour à tous, et bienvenue\ndans ce petit film.");
        assert_eq!(c.last().unwrap().text, "Voilà.");
        assert!(c.last().unwrap().end - c.last().unwrap().start >= SHORT);
        for x in &c {
            assert!(
                x.text.lines().count() <= 2 && x.text.lines().all(|l| l.chars().count() <= WIDE + 8),
                "{:?}",
                x.text
            );
            assert!(x.end - x.start <= LONG + PAUSE);
        }
        assert!(c.windows(2).all(|w| w[0].end <= w[1].start));
        let all: Vec<String> =
            c.iter().flat_map(|c| c.text.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).collect();
        assert_eq!(all, words.iter().map(|w| w.text.clone()).collect::<Vec<_>>());
    }
}
