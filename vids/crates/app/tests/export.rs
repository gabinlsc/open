//! Du montage au fichier : on relit ce qui a été exporté, image par image et échantillon par échantillon.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use openvids_app::engine::export::*;
use openvids_app::engine::files;
use openvids_app::engine::steady::Steady;
use openvids_core::edit::{Ends, Mode, Source};
use openvids_core::*;
use openvids_media::*;

const W: usize = 640;
const H: usize = 368;

/// Un film dont chaque image porte son numéro en 16 barres, avec un claquement au début de chaque seconde.
fn film(path: &Path, rate: FrameRate, frames: i64, base: i64) {
    let video = VideoSettings {
        codec: VideoCodec::H264,
        width: W as u32,
        height: H as u32,
        rate,
        kbps: 1500,
        hardware: None,
        fast: true,
    };
    let audio = AudioSettings { codec: AudioCodec::Aac, rate: 48000, kbps: 160 };
    let mut e =
        Encoder::open(path, &Settings { container: Container::Mp4, video: Some(video), audio: Some(audio) }).unwrap();
    let mut done = 0;
    for n in 0..frames {
        let k = n + base;
        let y: Vec<u8> = (0..W * H).map(|i| if k >> ((i % W) * 16 / W) & 1 == 1 { 220 } else { 30 }).collect();
        let uv = vec![128u8; W * H / 2];
        e.video(Planes { y: &y, y_stride: W, uv: &uv, uv_stride: W }).unwrap();
        let to = rate.time_of(n + 1).samples(48000);
        let s: Vec<f32> = (done..to).flat_map(|i| if i % 48000 < 240 { [0.8, 0.8] } else { [0.0, 0.0] }).collect();
        e.audio(&s).unwrap();
        done = to;
    }
    e.finish().unwrap();
}

fn import(p: &mut Project, path: &Path) -> Id {
    let mut m = probe(path).unwrap();
    m.id = p.new_id();
    let id = m.id;
    p.media.push(Arc::new(m));
    id
}

fn place(p: &mut Project, media: Id, a: Option<Time>, b: Option<Time>) {
    let s = Source {
        content: Content::Media { media },
        name: None,
        from: a,
        to: b,
        duration: None,
        no_video: false,
        no_audio: false,
    };
    edit::apply(
        p,
        Op::Place {
            sources: vec![s],
            at: Time::ZERO,
            mode: Mode::Append,
            video: None,
            audio: None,
            ends: Ends::default(),
        },
    )
    .unwrap();
}

/// Numéro lu dans l'image exportée.
fn number(f: &Frame) -> i64 {
    let p = &f.planes()[0];
    let row = &p.data[(p.height / 2 * p.stride) as usize..];
    let w = f.width as usize;
    (0..16).filter(|b| row[(b * w + w / 2) / 16] > 125).fold(0, |n, b| n | 1 << b)
}

fn numbers(path: &Path, rate: FrameRate, count: i64) -> Vec<i64> {
    let mut r = VideoReader::open(path, false).unwrap();
    (0..count).map(|n| number(&r.frame_at(rate.time_of(n) + Time::millis(2), &mut |_, _| {}).unwrap())).collect()
}

fn clicks(path: &Path, secs: i64) -> Vec<i64> {
    let mut r = AudioReader::open(path).unwrap();
    let n = secs * 48000 / CHUNK as i64 + 1;
    let all: Vec<f32> = (0..n).flat_map(|k| r.chunk(k).unwrap()).step_by(2).collect();
    let mut out: Vec<i64> = vec![];
    for (i, v) in all.iter().enumerate() {
        if *v > 0.4 && out.last().is_none_or(|l| i as i64 - l > 12000) {
            out.push(i as i64);
        }
    }
    out
}

fn export(p: &Project, set: &ExportSettings) -> Result<std::path::PathBuf, ExportError> {
    let p = Arc::new(p.clone());
    run(&p, p.active, &files(&p, &|_| None), &Steady::default(), set, &mut |_| true)
}

#[test]
fn the_exported_film_has_every_frame_and_the_sound_in_step() {
    let dir = tempfile::tempdir().unwrap();
    let rate = FrameRate::new(30000, 1001);
    let (a, b) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
    film(&a, rate, 240, 0);
    film(&b, rate, 240, 1000);
    let mut p = Project::default();
    let (a, b) = (import(&mut p, &a), import(&mut p, &b));
    // Deux secondes du premier à partir de l'image 60, puis tout le second à partir de l'image 30.
    place(&mut p, a, Some(rate.time_of(60)), Some(rate.time_of(120)));
    place(&mut p, b, Some(rate.time_of(30)), Some(rate.time_of(150)));
    let s = p.active().unwrap();
    assert_eq!((s.width, s.height, s.rate, s.duration()), (W as u32, H as u32, rate, rate.time_of(180)));
    let set = |name: &str, format| ExportSettings {
        path: dir.path().join(name).to_string_lossy().into(),
        format,
        width: W as u32,
        height: H as u32,
        rate,
        video_kbps: 4000,
        ..ExportSettings::default()
    };
    let want: Vec<i64> = (60..120).chain(1030..1150).collect();
    // Claquements : l'image 60 tombe à 2,002 s, l'image 30 à 1,001 s.
    let at = |n: i64| rate.time_of(n).samples(48000);
    let heard: Vec<i64> = vec![
        3 * 48000 - at(60),
        at(60) + 2 * 48000 - at(30),
        at(60) + 3 * 48000 - at(30),
        at(60) + 4 * 48000 - at(30),
        at(60) + 5 * 48000 - at(30),
    ];
    for (name, format) in [("x.mp4", Format::H264), ("y.mov", Format::Prores), ("z.webm", Format::Webm)] {
        let set = set(name, format);
        let out = export(&p, &set).unwrap();
        let m = probe(&out).unwrap();
        let v = m.video.as_ref().unwrap();
        assert_eq!((v.width, v.height, v.rate, v.color), (W as u32, H as u32, rate, ColorSpace::Rec709), "{name}");
        assert!((m.duration - rate.time_of(180)).abs() < Time::millis(25), "{name} {}", m.duration.as_secs());
        if format != Format::Prores {
            assert_eq!(numbers(&out, rate, 180), want, "{name}");
        }
        let c = clicks(&out, 6);
        // Aux coupes, le claquement de l'image zéro a été rogné : seuls les entiers restent.
        for h in &heard {
            assert!(c.iter().any(|x| (x - h).abs() <= 96), "{name} : pas de claquement à {h} dans {c:?}");
        }
        // La taille annoncée est un plafond : des barres unies pèsent peu.
        if format == Format::Prores {
            let (real, said) = (std::fs::metadata(&out).unwrap().len() as f64, set.estimate(m.duration) as f64);
            assert!(real < said * 1.6, "{real} {said}");
        }
    }
    // En son seul.
    let out = export(&p, &set("s.wav", Format::Wav)).unwrap();
    assert!((probe(&out).unwrap().duration - rate.time_of(180)).abs() < Time::millis(1));
}

#[test]
fn another_shape_another_rate_and_a_part_only() {
    let dir = tempfile::tempdir().unwrap();
    let rate = FrameRate::new(25, 1);
    let a = dir.path().join("a.mp4");
    film(&a, rate, 100, 0);
    let mut p = Project::default();
    let a = import(&mut p, &a);
    place(&mut p, a, None, None);
    let set = ExportSettings {
        path: dir.path().join("v.mp4").to_string_lossy().into(),
        width: 360,
        height: 640,
        rate: FrameRate::new(50, 1),
        video_kbps: 3000,
        range: Some((Time::secs(1), Time::secs(3))),
        reframe: Fit::Contain,
        ..ExportSettings::default()
    };
    let out = export(&p, &set).unwrap();
    let m = probe(&out).unwrap();
    let v = m.video.unwrap();
    assert_eq!((v.width, v.height, v.rate), (360, 640, FrameRate::new(50, 1)));
    // Chaque image de l'original est vue deux fois.
    let n = numbers(&out, v.rate, 100);
    assert_eq!(n, (0..100).map(|i| 25 + i / 2).collect::<Vec<_>>());
}

#[test]
fn a_card_that_restarts_does_not_spoil_the_film() {
    let dir = tempfile::tempdir().unwrap();
    let rate = FrameRate::new(25, 1);
    let (from, to) = (dir.path().join("a.mp4"), dir.path().join("b.mov"));
    film(&from, rate, 50, 0);
    let mut p = Project::default();
    let id = import(&mut p, &from);
    place(&mut p, id, None, None);
    let p = Arc::new(p);
    let card = openvids_gpu::Compositor::headless().unwrap();
    card.lose();
    assert!(card.lost());
    let all = (Time::ZERO, rate.time_of(50));
    piece(&p, p.active, &files(&p, &|_| None), &Steady::default(), &to, all, &mut Some(card), &mut |_| true).unwrap();
    assert_eq!(numbers(&to, rate, 50), (0..50).collect::<Vec<_>>());
}

#[test]
fn exports_that_cannot_work_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let rate = FrameRate::new(25, 1);
    let a = dir.path().join("a.mp4");
    film(&a, rate, 50, 0);
    let mut p = Project::default();
    let id = import(&mut p, &a);
    let set = |name: &str| ExportSettings {
        path: dir.path().join(name).to_string_lossy().into(),
        width: 320,
        height: 180,
        rate,
        ..ExportSettings::default()
    };
    assert_eq!(export(&p, &set("x.mp4")), Err(ExportError::Empty));
    place(&mut p, id, None, None);
    assert_eq!(export(&p, &set("a.mp4")), Err(ExportError::Busy));
    let q = Arc::new(p.clone());
    let stop = run(&q, q.active, &files(&q, &|_| None), &Steady::default(), &set("x.mp4"), &mut |s| s.done < 0.3);
    assert_eq!(stop, Err(ExportError::Cancelled));
    assert!(export(&p, &set("absent/x.mp4")).is_err());
    std::fs::remove_file(&a).unwrap();
    assert!(matches!(export(&p, &set("x.mp4")), Err(ExportError::Unreadable(_))));
    // Rien ne traîne.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
