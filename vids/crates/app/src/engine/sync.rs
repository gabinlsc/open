//! Caler des prises entre elles par leur son.

use std::path::Path;

use openvids_core::Time;
use openvids_media::{AudioReader, CHUNK, MediaError};
use openvids_sound::sync::{ONSETS, Onsets, SURE, offset, refine};

/// Fréquence du calage fin.
const FINE: i64 = 8000;
/// Marge du calage fin, de chaque côté : deux pas du premier calage.
const REACH: i64 = FINE / 50;
const SAMPLE: i64 = FINE * 3;

struct Take {
    reader: AudioReader,
    onsets: Vec<f32>,
}

fn listen(path: &Path, length: Time, go: &dyn Fn(f64) -> bool) -> Result<Take, MediaError> {
    let mut reader = AudioReader::open(path)?;
    let mut o = Onsets::new(reader.rate);
    let total = length.samples(reader.rate) / CHUNK as i64 + 1;
    for k in 0..total {
        if !go(k as f64 / total as f64) {
            return Err(MediaError::Codec("arrêté".into()));
        }
        o.push(&reader.chunk(k)?);
    }
    Ok(Take { reader, onsets: o.list })
}

/// Un extrait en mono à 8 kHz, à partir de l'échantillon `from` (à 8 kHz).
fn extract(r: &mut AudioReader, from: i64, len: i64) -> Result<Vec<f32>, MediaError> {
    let rate = i64::from(r.rate);
    let step = rate as f64 / FINE as f64;
    let (a, b) = ((from as f64 * step).floor() as i64, ((from + len) as f64 * step).ceil() as i64 + 1);
    let size = CHUNK as i64;
    let mut mono = Vec::with_capacity((b - a) as usize);
    for k in a.div_euclid(size)..=b.div_euclid(size) {
        for (i, s) in r.chunk(k)?.chunks_exact(2).enumerate() {
            let at = k * size + i as i64;
            if (a..b).contains(&at) {
                mono.push(s.iter().sum::<f32>());
            }
        }
    }
    Ok((0..len)
        .map(|i| {
            let x = ((from + i) as f64 * step - a as f64).max(0.0) as usize;
            // Moyenne sur le pas : assez pour ne pas replier les aigus.
            let part = mono.get(x..(x + step as usize).min(mono.len())).unwrap_or_default();
            part.iter().sum::<f32>() / part.len().max(1) as f32
        })
        .collect())
}

/// Début de chaque prise par rapport à la première ; rien pour celles dont le son ne ressemble pas.
pub fn align(takes: &[(&Path, Time)], go: &dyn Fn(f64) -> bool) -> Result<Vec<Option<Time>>, MediaError> {
    let n = takes.len().max(1) as f64;
    let mut first: Option<Take> = None;
    let mut out = vec![];
    for (i, (path, length)) in takes.iter().enumerate() {
        let take = listen(path, *length, &|p| go((i as f64 + p) / n));
        let Some(a) = &mut first else {
            first = Some(take?);
            out.push(Some(Time::ZERO));
            continue;
        };
        let mut b = match take {
            Ok(b) => b,
            // Une prise muette ne se cale pas, les autres si.
            Err(MediaError::Unsupported) => {
                out.push(None);
                continue;
            }
            Err(e) => return Err(e),
        };
        let Some((lag, _)) = offset(&a.onsets, &b.onsets).filter(|r| r.1 >= SURE) else {
            out.push(None);
            continue;
        };
        // Le moment le plus vivant de la partie commune sert au calage fin.
        let (from, to) = (0.max(-lag), (b.onsets.len() as i64).min(a.onsets.len() as i64 - lag));
        let window = SAMPLE * i64::from(ONSETS) / FINE;
        let busy = |k: i64| -> f32 { b.onsets.get(k as usize..(k + window) as usize).map_or(0.0, |w| w.iter().sum()) };
        let at = (from..(to - window).max(from + 1))
            .step_by(25)
            .max_by(|x, y| busy(*x).total_cmp(&busy(*y)))
            .unwrap_or(from);
        let k = FINE / i64::from(ONSETS);
        let coarse = lag * k;
        let x = extract(&mut a.reader, coarse + at * k - REACH, SAMPLE + REACH * 2)?;
        let y = extract(&mut b.reader, at * k, SAMPLE)?;
        out.push(Some(Time::ratio(coarse + refine(&x, &y, REACH as usize), FINE)));
    }
    Ok(out)
}
