#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use openvids_core::{FrameRate, Time};

const R: FrameRate = FrameRate::new(30000, 1001);

fn at(n: i64) -> Time {
    R.time_of(n)
}

fn sample() -> Montage {
    let video = |name: &str| File {
        name: format!("{name}.mp4"),
        path: format!("C:\\Mes films\\{name}.mp4"),
        duration: at(900),
        video: Some((3840, 2160, R)),
        audio: Some((48000, 2)),
        ..File::default()
    };
    let c = |file, start, len, from| Cut {
        name: format!("plan {file} & co"),
        file,
        start: at(start),
        duration: at(len),
        source_in: at(from),
        ..Cut::default()
    };
    let joined = |c: Cut, link| Cut { link: Some(link), ..c };
    Montage {
        name: "Été <1>".into(),
        rate: R,
        width: 1920,
        height: 1080,
        files: vec![video("mer"), video("forêt")],
        video: vec![
            Lane {
                name: "V1".into(),
                cuts: vec![
                    joined(c(0, 0, 150, 30), 7),
                    Cut { fade_in: Some(at(20)), ..joined(c(1, 150, 90, 60), 8) },
                    Cut { speed: (2, 1), reversed: true, scale: 50.0, ..c(0, 300, 60, 100) },
                ],
                ..Lane::default()
            },
            Lane {
                name: "V2".into(),
                cuts: vec![Cut { frozen: true, opacity: 40.0, rotation: 12.0, ..c(1, 60, 30, 200) }],
                ..Lane::default()
            },
        ],
        audio: vec![
            Lane {
                name: "A1".into(),
                cuts: vec![joined(c(0, 0, 150, 30), 7), joined(c(1, 150, 90, 60), 8)],
                ..Lane::default()
            },
            Lane {
                name: "Musique".into(),
                muted: true,
                cuts: vec![Cut { gain: -6.0, ..c(1, 0, 360, 0) }],
                ..Lane::default()
            },
        ],
        marks: vec![Mark { t: at(150), name: "Forêt".into() }],
    }
}

/// Place, source et vitesse de chaque clip d'une piste, en images.
fn places(l: &Lane) -> Vec<(i64, i64, i64, bool, bool)> {
    let n = |t| R.frame_at(R.snap(t));
    l.cuts.iter().map(|c| (n(c.start), n(c.duration), n(c.source_in), c.reversed, c.frozen)).collect()
}

fn same(a: &Montage, b: &Montage) {
    assert_eq!((&a.name, a.rate, a.width, a.height), (&b.name, b.rate, b.width, b.height));
    assert_eq!(
        a.files.iter().map(|f| &f.path).collect::<Vec<_>>(),
        b.files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    assert_eq!(a.marks, b.marks);
    assert_eq!((a.video.len(), a.audio.len()), (b.video.len(), b.audio.len()));
    for (x, y) in a.video.iter().chain(&a.audio).zip(b.video.iter().chain(&b.audio)) {
        assert_eq!(places(x), places(y));
        assert_eq!(x.muted, y.muted);
        for (c, d) in x.cuts.iter().zip(&y.cuts) {
            assert_eq!(c.name, d.name);
            assert_eq!(c.speed.0 * d.speed.1, c.speed.1 * d.speed.0);
            for (p, q) in [(c.gain, d.gain), (c.scale, d.scale), (c.opacity, d.opacity), (c.rotation, d.rotation)] {
                assert!((p - q).abs() < 1e-3, "{p} {q}");
            }
            assert_eq!((c.fade_in, c.fade_out), (d.fade_in, d.fade_out));
        }
    }
    let link = |m: &Montage, v: bool, i: usize| if v { m.video[0].cuts[i].link } else { m.audio[0].cuts[i].link };
    assert!(
        link(b, true, 0).is_some() && link(b, true, 0) == link(b, false, 0) && link(b, true, 1) == link(b, false, 1)
    );
    assert_ne!(link(b, true, 0), link(b, true, 1));
}

#[test]
fn otio_and_final_cut_come_back_whole() {
    let m = sample();
    same(&m, &read(&write(&m, Kind::Otio), Kind::Otio, R).unwrap());
    same(&m, &read(&write(&m, Kind::Fcp), Kind::Fcp, R).unwrap());
}

#[test]
fn an_edl_keeps_the_first_picture_track_and_the_sounds() {
    let m = sample();
    let text = write(&m, Kind::Edl);
    assert!(text.contains("FCM: DROP FRAME") && text.contains("D    020"), "{text}");
    let back = read(&text, Kind::Edl, R).unwrap();
    assert_eq!(back.video.len(), 1);
    assert_eq!(places(&back.video[0]), places(&m.video[0]));
    assert_eq!(places(&back.audio[0]), places(&m.audio[0]));
    assert_eq!(back.video[0].cuts[1].fade_in, Some(at(20)));
    assert_eq!(
        back.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>()[..2],
        ["C:\\Mes films\\mer.mp4", "C:\\Mes films\\forêt.mp4"]
    );
}

#[test]
fn an_edl_never_asks_for_a_frame_before_the_first() {
    let mut m = sample();
    m.video[0].cuts[1].source_in = at(4);
    let text = write(&m, Kind::Edl);
    assert!(!text.contains(" -00:"), "{text}");
    assert!(text.contains("D    014"), "{text}");
    // Les deux pistes de son et d'image : un seul fondu touché.
    assert_eq!(shortened(&m), 1);
    assert_eq!(shortened(&sample()), 0);
    // Les mêmes images aux mêmes instants, même si la coupe a glissé dans le fondu.
    let back = read(&text, Kind::Edl, R).unwrap();
    let (a, b) = (&m.video[0].cuts[1], &back.video[0].cuts[1]);
    assert_eq!((a.start - a.source_in, a.end()), (b.start - b.source_in, b.end()));
}

#[test]
fn other_people_s_files_are_understood() {
    // Un EDL d'un autre logiciel : image et son ensemble, sans chemin, à 25 images par seconde.
    let edl = "TITLE: Bout à bout\nFCM: NON-DROP FRAME\n\n001  A001C003 B     C        10:00:01:00 10:00:03:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: A001C003.MOV\n002  A001C004 V     C        10:05:00:00 10:05:01:12 01:00:02:00 01:00:03:12\n";
    let r = FrameRate::new(25, 1);
    let m = read(edl, Kind::Edl, r).unwrap();
    assert_eq!((m.video[0].cuts.len(), m.audio[0].cuts.len()), (2, 1));
    assert_eq!(m.video[0].cuts[1].start, Time::secs(2));
    assert_eq!(m.video[0].cuts[1].duration, r.time_of(37));
    assert_eq!(m.files[0].name, "A001C003.MOV");
    assert!(m.video[0].cuts[0].link.is_some() && m.video[0].cuts[0].link == m.audio[0].cuts[0].link);
    // Le code temporel de la caméra n'est pas une position dans le fichier : il est mis de côté.
    assert_eq!(m.files[0].origin, Time::secs(36_001));
    assert_eq!(m.video[0].cuts[0].source_in, Time::ZERO);
}

#[test]
fn damaged_files_say_so() {
    let m = sample();
    for k in [Kind::Otio, Kind::Fcp, Kind::Edl] {
        let text = write(&m, k);
        for cut in (0..text.len()).step_by(97) {
            if let Some(t) = text.get(..cut) {
                let _ = read(t, k, R);
            }
        }
        assert!(read("n'importe quoi", k, R).is_err());
        assert!(read("", k, R).is_err());
    }
    assert_eq!(read("{\"OTIO_SCHEMA\":\"Clip.2\"}", Kind::Otio, R), Err(ExchangeError::Unknown));
    assert_eq!(read("<fcpxml version=\"1.9\"/>", Kind::Fcp, R), Err(ExchangeError::Unknown));
}
