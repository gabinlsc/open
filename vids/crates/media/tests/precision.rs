//! Chaque image porte son numéro, chaque seconde de son un claquement : on vérifie qu'on relit exactement ce qu'on a
//! demandé, dans tous les conteneurs, dans n'importe quel ordre.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use openvids_core::{ColorSpace, FrameRate, MediaKind, Time};
use openvids_media::*;

const W: usize = 320;
const H: usize = 192;

/// Numéro écrit en 16 barres noires ou blanches.
fn numbered(n: i64) -> (Vec<u8>, Vec<u8>) {
    let mut y = vec![0u8; W * H];
    for (i, p) in y.iter_mut().enumerate() {
        let bar = (i % W) * 16 / W;
        *p = if n >> bar & 1 == 1 { 220 } else { 30 };
    }
    (y, vec![128u8; W * H / 2])
}

fn number_of(f: &Frame) -> i64 {
    let p = &f.planes()[0];
    let deep = matches!(f.pixels, Pixels::Planar16 { .. });
    let at = |x: usize| {
        let row = &p.data[(H / 2) * p.stride as usize..];
        if deep { u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) / 4 } else { row[x].into() }
    };
    (0..16).filter(|b| at((b * W + W / 2) / 16) > 125).fold(0, |n, b| n | 1 << b)
}

fn film(path: &Path, container: Container, codec: VideoCodec, rate: FrameRate, frames: i64, audio: Option<AudioCodec>) {
    let video =
        VideoSettings { codec, width: W as u32, height: H as u32, rate, kbps: 1500, hardware: None, fast: true };
    let sound = audio.map(|codec| AudioSettings { codec, rate: 48000, kbps: 160 });
    let mut e = Encoder::open(path, &Settings { container, video: Some(video), audio: sound }).unwrap();
    let mut done = 0;
    for n in 0..frames {
        let (y, uv) = numbered(n);
        let (y16, uv16);
        let (half, deep) = codec.layout();
        let uv = if half { uv } else { vec![128u8; W * H] };
        if deep {
            y16 = y.iter().flat_map(|&v| (u16::from(v) * 4).to_le_bytes()).collect::<Vec<u8>>();
            uv16 = uv.iter().flat_map(|&v| (u16::from(v) * 4).to_le_bytes()).collect::<Vec<u8>>();
            e.video(Planes { y: &y16, y_stride: W * 2, uv: &uv16, uv_stride: W * 2 }).unwrap();
        } else {
            e.video(Planes { y: &y, y_stride: W, uv: &uv, uv_stride: W }).unwrap();
        }
        // Un claquement de 5 ms au début de chaque seconde.
        let to = rate.time_of(n + 1).samples(48000);
        let s: Vec<f32> = (done..to).flat_map(|i| if i % 48000 < 240 { [0.8, 0.8] } else { [0.0, 0.0] }).collect();
        e.audio(&s).unwrap();
        done = to;
    }
    e.finish().unwrap();
}

fn check(path: &Path, rate: FrameRate, frames: i64) {
    let m = probe(path).unwrap();
    let v = m.video.as_ref().unwrap();
    assert_eq!((v.width, v.height, v.rate, v.variable), (W as u32, H as u32, rate, false), "{path:?}");
    assert!((m.duration - rate.time_of(frames)).abs() < Time::millis(12), "{path:?} {:?}", m.duration.as_secs());
    let mut r = VideoReader::open(path, false).unwrap();
    let mut at = |n: i64| number_of(&r.frame_at(rate.time_of(n) + Time::millis(2), &mut |_, _| {}).unwrap());
    // De suite, à reculons, au hasard, et au-delà des bords.
    for n in (0..40).chain((60..90).rev()).chain([frames - 1, 0, 77, 3, frames - 2, 50, 51, 49]) {
        assert_eq!(at(n), n, "{path:?}");
    }
    assert_eq!(at(-20), 0);
    assert_eq!(at(1), 1);
    assert_eq!(at(frames + 50), frames - 1);
    assert_eq!(at(frames - 5), frames - 5);
    // La première image aussi est annoncée avec sa fin : sinon, le cache la montre jusqu'au bout.
    let mut seen = vec![];
    let mut r = VideoReader::open(path, false).unwrap();
    r.frame_at(Time::ZERO, &mut |f, end| seen.push((number_of(f), end))).unwrap();
    assert!(seen.iter().any(|(n, end)| *n == 0 && (*end - rate.time_of(1)).abs() < Time::millis(12)), "{seen:?}");
}

#[test]
fn every_container_gives_back_the_exact_frame() {
    let dir = tempfile::tempdir().unwrap();
    let ntsc = |n: u32| FrameRate::new(n * 1000, 1001);
    let cases = [
        ("a.mp4", Container::Mp4, VideoCodec::H264, ntsc(24), Some(AudioCodec::Aac)),
        ("b.mp4", Container::Mp4, VideoCodec::H264, ntsc(60), None),
        ("c.mkv", Container::Mkv, VideoCodec::H264, ntsc(30), Some(AudioCodec::Aac)),
        ("d.mp4", Container::Mp4, VideoCodec::H265, FrameRate::new(25, 1), Some(AudioCodec::Aac)),
        ("e.webm", Container::Webm, VideoCodec::Vp9, FrameRate::new(30, 1), Some(AudioCodec::Opus)),
        ("f.mp4", Container::Mp4, VideoCodec::Av1, FrameRate::new(30, 1), Some(AudioCodec::Aac)),
        ("g.mov", Container::Mov, VideoCodec::ProRes, FrameRate::new(25, 1), Some(AudioCodec::Pcm16)),
        ("h.mov", Container::Mov, VideoCodec::DnxHr, ntsc(24), Some(AudioCodec::Pcm24)),
    ];
    std::thread::scope(|s| {
        for (name, container, codec, rate, audio) in cases {
            let path = dir.path().join(name);
            s.spawn(move || {
                film(&path, container, codec, rate, 150, audio);
                check(&path, rate, 150);
            });
        }
    });
}

/// Position des claquements, en échantillons.
fn clicks(path: &Path, seconds: i64) -> Vec<i64> {
    let mut r = AudioReader::open(path).unwrap();
    let n = seconds * i64::from(r.rate) / CHUNK as i64 + 1;
    let all: Vec<f32> = (0..n).flat_map(|k| r.chunk(k).unwrap()).step_by(2).collect();
    let mut out: Vec<i64> = Vec::new();
    for (i, v) in all.iter().enumerate() {
        if *v > 0.4 && out.last().is_none_or(|l| i as i64 - l > 24000) {
            out.push(i as i64);
        }
    }
    // Les mêmes blocs, à l'envers : même son.
    for k in (0..n).rev() {
        let again: Vec<f32> = r.chunk(k).unwrap().into_iter().step_by(2).collect();
        for (i, v) in again.iter().enumerate() {
            let first = all[k as usize * CHUNK + i];
            assert!((v - first).abs() < 0.05, "{path:?} bloc {k} échantillon {i} : {v} au lieu de {first}");
        }
    }
    out
}

#[test]
fn sound_stays_in_step_to_the_sample() {
    let dir = tempfile::tempdir().unwrap();
    let rate = FrameRate::new(25, 1);
    std::thread::scope(|s| {
        for (name, container, codec) in [
            ("a.mp4", Container::Mp4, AudioCodec::Aac),
            ("b.mov", Container::Mov, AudioCodec::Pcm16),
            ("c.webm", Container::Webm, AudioCodec::Opus),
            ("d.mkv", Container::Mkv, AudioCodec::Flac),
        ] {
            let path = dir.path().join(name);
            s.spawn(move || {
                let video = if container == Container::Webm { VideoCodec::Vp9 } else { VideoCodec::H264 };
                film(&path, container, video, rate, 200, Some(codec));
                let found = clicks(&path, 8);
                assert_eq!(found.len(), 8, "{path:?}");
                for (i, at) in found.iter().enumerate() {
                    // Moins d'une milliseconde.
                    assert!((at - i as i64 * 48000).abs() < 48, "{path:?} : {at} au lieu de {}", i * 48000);
                }
            });
        }
    });
}

#[test]
fn sound_only_files() {
    let dir = tempfile::tempdir().unwrap();
    for (name, container, codec) in [
        ("a.mp3", Container::Mp3, AudioCodec::Mp3),
        ("b.wav", Container::Wav, AudioCodec::Pcm16),
        ("c.flac", Container::Flac, AudioCodec::Flac),
        ("d.m4a", Container::M4a, AudioCodec::Aac),
    ] {
        let path = dir.path().join(name);
        let audio = Some(AudioSettings { codec, rate: 44100, kbps: 192 });
        let mut e = Encoder::open(&path, &Settings { container, video: None, audio }).unwrap();
        for i in 0..44100 * 3 {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / 44100.0).sin() * 0.5;
            e.audio(&[v, -v]).unwrap();
        }
        e.finish().unwrap();
        let m = probe(&path).unwrap();
        assert_eq!((m.kind, m.audio.as_ref().unwrap().rate), (MediaKind::Audio, 44100));
        assert!((m.duration.as_secs() - 3.0).abs() < 0.06, "{name} {}", m.duration.as_secs());
        let p = peaks(&path, m.duration, &|_| true).unwrap();
        let middle: Vec<i8> = p.data[200..400].to_vec();
        assert!(middle.iter().all(|v| (55..=72).contains(&v.unsigned_abs())), "{name} {middle:?}");
    }
}

#[test]
fn problems_give_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("rien.mp4");
    assert_eq!(probe(&missing).unwrap_err(), MediaError::Missing(missing.clone()));
    let text = dir.path().join("texte.mp4");
    std::fs::write(&text, "ceci n'est pas une vidéo".repeat(50)).unwrap();
    assert_eq!(probe(&text).unwrap_err(), MediaError::Unsupported);
    std::fs::write(&text, "").unwrap();
    assert_eq!(probe(&text).unwrap_err(), MediaError::Unsupported);
    // Un fichier tronqué se lit jusqu'où il va.
    let whole = dir.path().join("a.mkv");
    film(&whole, Container::Mkv, VideoCodec::H264, FrameRate::new(25, 1), 150, Some(AudioCodec::Aac));
    let bytes = std::fs::read(&whole).unwrap();
    let cut = dir.path().join("coupe.mkv");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let mut r = VideoReader::open(&cut, false).unwrap();
    assert_eq!(number_of(&r.frame_at(Time::secs(1), &mut |_, _| {}).unwrap()), 25);
    assert!(number_of(&r.frame_at(Time::secs(5), &mut |_, _| {}).unwrap()) > 40);
    // Un dossier interdit.
    let s = Settings {
        container: Container::Wav,
        video: None,
        audio: Some(AudioSettings { codec: AudioCodec::Pcm16, rate: 48000, kbps: 0 }),
    };
    assert!(Encoder::open(&dir.path().join("absent/x.wav"), &s).is_err());
    // Un export abandonné ne laisse rien.
    let e = Encoder::open(&dir.path().join("x.wav"), &s).unwrap();
    drop(e);
    assert!(
        !std::fs::read_dir(dir.path()).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("x.wav"))
    );
}

#[test]
fn colours_are_tagged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    film(&path, Container::Mp4, VideoCodec::H264, FrameRate::new(25, 1), 10, None);
    let mut r = VideoReader::open(&path, false).unwrap();
    let f = r.frame_at(Time::ZERO, &mut |_, _| {}).unwrap();
    assert_eq!(
        (f.matrix, f.full, f.color, f.pixels),
        (Matrix::Bt709, false, ColorSpace::Rec709, Pixels::Planar8 { cx: 1, cy: 1 })
    );
}
