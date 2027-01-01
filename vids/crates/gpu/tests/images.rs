//! L'image composée, pixel par pixel. Sans carte graphique, lavapipe fait le travail.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use openvids_core::effects::{EFFECTS, Family, TITLE_MOVES, TRANSITIONS};
use openvids_core::plan::picture;
use openvids_core::*;
use openvids_gpu::*;
use openvids_media::{Encoder, Still, VideoCodec};

struct Bank(Vec<Source>);
impl Images for Bank {
    fn image(&self, media: Id, _: Time) -> Option<Source> {
        self.0.get(media as usize - 1).cloned()
    }
}

fn still(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Source {
    let rgba: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
    let alpha = rgba.chunks_exact(4).any(|p| p[3] != 255);
    let s = Still { width: w, height: h, full_width: w, full_height: h, rgba, alpha };
    Source { pixels: Pixels::Still(Arc::new(s)), width: w, height: h, turns: 0, color: None }
}
fn plain(c: [u8; 3]) -> Source {
    still(64, 36, move |_, _| [c[0], c[1], c[2], 255])
}
fn clip(id: Id, media: Id) -> Clip {
    Clip { id, duration: Time::secs(4), content: Content::Media { media }, ..Clip::default() }
}
fn drawn(id: Id, content: Content) -> Clip {
    Clip { id, duration: Time::secs(4), content, ..Clip::default() }
}
/// Un projet de 320 × 180, un clip par piste.
fn project(clips: Vec<Clip>) -> Project {
    let mut p = Project::default();
    let id = p.active;
    let s = p.sequence_mut(id).unwrap();
    (s.width, s.height) = (320, 180);
    s.video = clips
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let mut t = Track { id: 100 + i as Id, ..Track::default() };
            t.put(c);
            Arc::new(t)
        })
        .collect();
    p
}
fn compositor() -> Compositor {
    Compositor::headless().unwrap()
}
struct Shot(u32, Vec<u8>);
impl Shot {
    fn at(&self, x: u32, y: u32) -> [i32; 4] {
        let i = ((y * self.0 + x) * 4) as usize;
        [0, 1, 2, 3].map(|k| i32::from(self.1[i + k]))
    }
}
fn shoot(c: &mut Compositor, p: &Project, ms: i64, size: (u32, u32), bank: &[Source]) -> Shot {
    let pic = picture(p, p.active, Time::millis(ms)).unwrap();
    let t = c.picture(&pic, size.0, size.1, &Bank(bank.to_vec())).unwrap();
    Shot(size.0, c.rgba(&t).unwrap())
}
#[track_caller]
fn close(a: [i32; 4], b: [i32; 3], tolerance: i32) {
    assert!((0..3).all(|i| (a[i] - b[i]).abs() <= tolerance), "{a:?} au lieu de {b:?}");
}

#[test]
fn an_image_comes_out_exactly_as_it_went_in() {
    let mut c = compositor();
    let src = still(320, 180, |x, y| [(x % 256) as u8, (y % 256) as u8, ((x * y) % 256) as u8, 255]);
    let s = shoot(&mut c, &project(vec![clip(1, 1)]), 0, (320, 180), &[src]);
    for y in 0..180 {
        for x in 0..320 {
            close(s.at(x, y), [(x % 256) as i32, (y % 256) as i32, ((x * y) % 256) as i32], 0);
        }
    }
}

#[test]
fn fit_position_scale_crop_and_rotation() {
    let mut c = compositor();
    let square = still(100, 100, |x, _| if x < 50 { [200, 0, 0, 255] } else { [0, 200, 0, 255] });
    let one = |c: &mut Compositor, f: &dyn Fn(&mut Look)| {
        let mut k = clip(1, 1);
        f(&mut k.look);
        shoot(c, &project(vec![k]), 0, (320, 180), std::slice::from_ref(&square))
    };
    let s = one(&mut c, &|_| {});
    // Un carré dans un cadre large : bandes noires, bords nets.
    assert_eq!((s.at(69, 90), s.at(71, 90), s.at(249, 90)), ([0, 0, 0, 255], [200, 0, 0, 255], [0, 200, 0, 255]));
    let s = one(&mut c, &|l| l.fit = Fit::Cover);
    close(s.at(0, 0), [200, 0, 0], 0);
    let s = one(&mut c, &|l| l.fit = Fit::Blur);
    assert!(s.at(5, 90)[0] > 80 && s.at(5, 90)[0] < 200 && s.at(100, 90)[0] == 200);
    let s = one(&mut c, &|l| (l.scale, l.x) = (50.0.into(), 25.0.into()));
    close(s.at(160, 90), [0, 0, 0], 0);
    close(s.at(220, 90), [200, 0, 0], 0);
    let s = one(&mut c, &|l| l.rotation = 90.0.into());
    // Un quart de tour à droite : la gauche passe en haut.
    close(s.at(160, 20), [200, 0, 0], 1);
    close(s.at(160, 160), [0, 200, 0], 1);
    let s = one(&mut c, &|l| (l.crop_left, l.flip_h) = (25.0.into(), true));
    close(s.at(100, 90), [0, 200, 0], 0);
    close(s.at(240, 90), [0, 0, 0], 0);
    let s = one(&mut c, &|l| l.opacity = 50.0.into());
    close(s.at(100, 90), [100, 0, 0], 1);
}

#[test]
fn blending_follows_the_usual_formulas() {
    let mut c = compositor();
    let bank = [plain([200, 100, 50]), plain([100, 150, 250])];
    for (blend, want) in [
        (Blend::Normal, [100, 150, 250]),
        (Blend::Multiply, [78, 59, 49]),
        (Blend::Screen, [222, 191, 251]),
        (Blend::Darken, [100, 100, 50]),
        (Blend::Lighten, [200, 150, 250]),
        (Blend::Add, [255, 250, 255]),
        (Blend::Difference, [100, 50, 200]),
        (Blend::Subtract, [100, 0, 0]),
        (Blend::Overlay, [188, 118, 98]),
        (Blend::HardLight, [157, 128, 247]),
    ] {
        let mut top = clip(2, 2);
        top.look.blend = blend;
        let s = shoot(&mut c, &project(vec![clip(1, 1), top]), 0, (320, 180), &bank);
        close(s.at(160, 90), want, 2);
    }
}

#[test]
fn every_effect_and_transition_runs() {
    let mut c = compositor();
    let bank = [still(320, 180, |x, y| [(x % 256) as u8, (y % 256) as u8, 120, 255]), plain([20, 200, 60])];
    let base = shoot(&mut c, &project(vec![clip(1, 1)]), 1000, (320, 180), &bank).1;
    let cube = std::env::temp_dir().join(format!("openvids-{}.cube", std::process::id()));
    std::fs::write(&cube, "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n").unwrap();
    for e in EFFECTS.iter().filter(|e| e.family != Family::Sound && e.id != "stabilize") {
        let mut k = clip(1, 1);
        // Tous les réglages poussés à mi-course.
        let params = e.params.iter().map(|p| (p.id.to_string(), Param::from(p.default + (p.max - p.default) * 0.5)));
        let data = [
            ("path".to_string(), cube.to_string_lossy().into_owned()),
            ("rgb".to_string(), "[[0,0],[0.5,0.7],[1,1]]".to_string()),
            ("color".to_string(), "#10f020".to_string()),
        ];
        k.effects =
            vec![Effect { id: 9, kind: e.id.into(), params: params.collect(), data: data.into(), ..Effect::default() }];
        let out = shoot(&mut c, &project(vec![k.clone()]), 1000, (320, 180), &bank).1;
        assert!(out != base, "{} ne change rien", e.id);
        // Sous un masque, le reste de l'image ne bouge pas.
        k.effects[0].mask =
            Some(Mask { width: 20.0.into(), height: 20.0.into(), feather: 0.0.into(), ..Mask::default() });
        let part = shoot(&mut c, &project(vec![k]), 1000, (320, 180), &bank);
        assert_eq!(part.1[..320 * 4 * 40], base[..320 * 4 * 40], "{}", e.id);
    }
    std::fs::remove_file(cube).unwrap();
    for t in TRANSITIONS {
        let mut b = clip(2, 2);
        b.start = Time::secs(4);
        b.transition_in = Some(Transition { kind: t.id.into(), duration: Time::secs(2) });
        let mut p = project(vec![clip(1, 1)]);
        let id = p.active;
        Arc::make_mut(&mut p.sequence_mut(id).unwrap().video[0]).put(b);
        let first = shoot(&mut c, &p, 3000, (320, 180), &bank);
        let middle = shoot(&mut c, &p, 4000, (320, 180), &bank);
        let last = shoot(&mut c, &p, 4999, (320, 180), &bank);
        let far =
            |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64;
        assert!(far(&first.1, &base) < 1.5, "{} ne part pas de la première image : {}", t.id, far(&first.1, &base));
        assert!(far(&middle.1, &base) > 5.0, "{}", t.id);
        close(last.at(160, 90), [20, 200, 60], 3);
        close(last.at(5, 5), [20, 200, 60], 3);
    }
}

#[test]
fn green_screen_removes_green_only() {
    let mut c = compositor();
    let shot = still(320, 180, |x, _| {
        if x < 100 {
            [30, 180, 70, 255]
        } else if x < 200 {
            [200, 150, 120, 255]
        } else {
            [20, 110, 45, 255]
        }
    });
    let mut k = clip(2, 2);
    let data = [("color".to_string(), "#1eb446".to_string())];
    k.effects = vec![Effect { id: 9, kind: "key".into(), data: data.into(), ..Effect::default() }];
    let s = shoot(&mut c, &project(vec![clip(1, 1), k]), 0, (320, 180), &[plain([0, 0, 255]), shot]);
    close(s.at(50, 90), [0, 0, 255], 4);
    close(s.at(150, 90), [200, 150, 120], 3);
    // Le même vert, dans l'ombre.
    close(s.at(280, 90), [0, 0, 255], 25);
}

#[test]
fn an_adjustment_layer_changes_what_is_below() {
    let mut c = compositor();
    let mut a = drawn(2, Content::Adjustment);
    let params = [("saturation".to_string(), Param::from(-100.0))];
    a.effects = vec![Effect { id: 9, kind: "grade".into(), params: params.into(), ..Effect::default() }];
    a.masks = vec![Mask {
        kind: MaskKind::Rect,
        x: 25.0.into(),
        height: 100.0.into(),
        feather: 0.0.into(),
        ..Mask::default()
    }];
    let s = shoot(&mut c, &project(vec![clip(1, 1), a]), 0, (320, 180), &[plain([200, 100, 50])]);
    close(s.at(20, 90), [200, 100, 50], 0);
    let g = s.at(300, 90);
    assert!(g[0] == g[1] && g[1] == g[2] && (g[0] - 118).abs() < 3, "{g:?}");
}

#[test]
fn titles_shapes_and_captions() {
    let mut c = compositor();
    let title = |t: Title| drawn(1, Content::Title { title: Arc::new(t) });
    let ink = |s: &Shot| s.1.chunks_exact(4).filter(|p| p[0] > 128).count();
    let t = Title { text: "Vidéo".into(), size: 30.0, ..Title::default() };
    let full = ink(&shoot(&mut c, &project(vec![title(t.clone())]), 2000, (320, 180), &[]));
    assert!(full > 1000, "{full}");
    for m in TITLE_MOVES {
        let t = Title { enter: m.id.into(), leave: m.id.into(), ..t.clone() };
        let p = project(vec![title(t)]);
        let start = ink(&shoot(&mut c, &p, 60, (320, 180), &[]));
        assert!(start < full, "{} {start}", m.id);
        assert_eq!(ink(&shoot(&mut c, &p, 2000, (320, 180), &[])), full, "{}", m.id);
        assert!(ink(&shoot(&mut c, &p, 3980, (320, 180), &[])) < full, "{}", m.id);
    }
    // Un générique entre par le bas et sort par le haut.
    let lines = (0..60).map(|i| format!("Ligne {i}")).collect::<Vec<_>>().join("\n");
    let p = project(vec![title(Title { text: lines, roll: true, ..Title::default() })]);
    assert_eq!(ink(&shoot(&mut c, &p, 0, (320, 180), &[])), 0);
    assert!(ink(&shoot(&mut c, &p, 2000, (320, 180), &[])) > 300);
    for form in
        [ShapeKind::Rect, ShapeKind::Ellipse, ShapeKind::Triangle, ShapeKind::Star, ShapeKind::Arrow, ShapeKind::Line]
    {
        let s = Shape { form, radius: 10.0, stroke: "#ff0000".into(), ..Shape::default() };
        let s = shoot(&mut c, &project(vec![drawn(1, Content::Shape { shape: s })]), 0, (320, 180), &[]);
        close(s.at(160, 90), [255, 255, 255], 0);
        close(s.at(4, 4), [0, 0, 0], 0);
    }
    let mut p = project(vec![]);
    let id = p.active;
    let cap = Caption { id: 5, start: Time::ZERO, end: Time::secs(2), text: "Bonjour".into() };
    p.sequence_mut(id).unwrap().captions.items = vec![cap];
    let s = shoot(&mut c, &p, 1000, (320, 180), &[]);
    let rows: Vec<u32> = (0..180).filter(|&y| (0..320).any(|x| s.at(x, y)[0] > 128)).collect();
    assert!(rows[0] > 140 && *rows.last().unwrap() < 170, "{rows:?}");
}

#[test]
fn the_reduced_preview_looks_like_the_export() {
    let mut c = compositor();
    let src = still(640, 360, |x, y| {
        [((x / 40 + y / 40) % 2 * 200) as u8, (x * 255 / 640) as u8, (y * 255 / 360) as u8, 255]
    });
    let mut k = clip(1, 1);
    k.look.rotation = 12.0.into();
    k.effects = ["blur", "vignette", "glow"].map(|e| Effect { id: 9, kind: e.into(), ..Effect::default() }).into();
    let t = Title { text: "Aperçu".into(), size: 20.0, ..Title::default() };
    let p = project(vec![k, drawn(2, Content::Title { title: Arc::new(t) })]);
    let big = shoot(&mut c, &p, 1000, (640, 360), std::slice::from_ref(&src));
    let small = shoot(&mut c, &p, 1000, (320, 180), &[src]);
    let mut sum = 0f64;
    for y in 0..180 {
        for x in 0..320 {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| big.at(x * 2 + i, y * 2 + j));
            sum += (0..3)
                .map(|k| f64::from((four.iter().map(|p| p[k]).sum::<i32>() / 4 - small.at(x, y)[k]).abs()))
                .sum::<f64>();
        }
    }
    let mean = sum / (320.0 * 180.0 * 3.0);
    assert!(mean < 2.5, "{mean}");
}

#[test]
fn encoder_planes_carry_the_right_levels() {
    let mut c = compositor();
    for (rgb, want) in [
        ([255, 255, 255], [235, 128, 128]),
        ([0, 0, 0], [16, 128, 128]),
        ([255, 0, 0], [63, 102, 240]),
        ([0, 0, 255], [32, 240, 118]),
    ] {
        let p = project(vec![clip(1, 1)]);
        let pic = picture(&p, p.active, Time::ZERO).unwrap();
        let t = c.picture(&pic, 320, 180, &Bank(vec![plain(rgb)])).unwrap();
        for (half, deep) in [(true, false), (false, true)] {
            let r = c.read_planes(&t, half, deep);
            let d = c.finish_planes(r).unwrap();
            assert_eq!(d.uv.len(), 320 * if half { 90 } else { 180 } * if deep { 2 } else { 1 });
            let v = |b: &[u8], i: usize| {
                if deep { f64::from(u16::from_le_bytes([b[i * 2], b[i * 2 + 1]])) / 4.0 } else { f64::from(b[i]) }
            };
            for (got, want) in [(v(&d.y, 5000), want[0]), (v(&d.uv, 5000), want[1]), (v(&d.uv, 5001), want[2])] {
                assert!((got - f64::from(want)).abs() <= 1.0, "{rgb:?} {got} {want}");
            }
        }
    }
}

/// Du pixel au fichier, puis du fichier au pixel : les couleurs reviennent.
#[test]
fn colours_survive_a_trip_through_a_file() {
    use openvids_media::{VideoReader, probe};
    let mut c = compositor();
    let colors = [
        [200, 40, 40],
        [40, 180, 60],
        [50, 60, 200],
        [230, 230, 230],
        [90, 90, 90],
        [240, 200, 30],
        [120, 40, 160],
        [10, 10, 10],
    ];
    let chart = still(640, 360, move |x, _| {
        let k = colors[(x / 80) as usize];
        [k[0], k[1], k[2], 255]
    });
    let p = project(vec![clip(1, 1)]);
    let pic = picture(&p, p.active, Time::ZERO).unwrap();
    let t = c.picture(&pic, 640, 360, &Bank(vec![chart])).unwrap();
    let dir = std::env::temp_dir().join(format!("openvids-gpu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for codec in [VideoCodec::H264, VideoCodec::ProRes, VideoCodec::DnxHr] {
        let (half, deep) = codec.layout();
        let size = if codec == VideoCodec::DnxHr { (1280, 720) } else { (640, 360) };
        let t = if size.0 == 640 {
            t.clone()
        } else {
            c.picture(
                &pic,
                1280,
                720,
                &Bank(vec![still(640, 360, move |x, _| {
                    let k = colors[(x / 80) as usize];
                    [k[0], k[1], k[2], 255]
                })]),
            )
            .unwrap()
        };
        let r = c.read_planes(&t, half, deep);
        let d = c.finish_planes(r).unwrap();
        let path = dir.join(if codec == VideoCodec::H264 { "a.mp4" } else { "a.mov" });
        encode(&path, codec, size, &d);
        let m = probe(&path).unwrap();
        let mut reader = VideoReader::open(&path, false).unwrap();
        let f = reader.frame_at(Time::millis(100), &mut |_, _| {}).unwrap();
        let v = m.video.unwrap();
        let s = Source {
            pixels: openvids_gpu::Pixels::Frame(f),
            width: v.width,
            height: v.height,
            turns: v.turns,
            color: None,
        };
        let out = shoot(&mut c, &p, 0, (640, 360), &[s]);
        for (i, k) in colors.iter().enumerate() {
            close(out.at(i as u32 * 80 + 40, 180), k.map(i32::from), 3);
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

fn encode(path: &Path, codec: VideoCodec, size: (u32, u32), d: &PlanesData) {
    use openvids_media::{Container, Planes, Settings, VideoSettings};
    let container = if codec == VideoCodec::H264 { Container::Mp4 } else { Container::Mov };
    let rate = FrameRate::new(25, 1);
    let video = VideoSettings { codec, width: size.0, height: size.1, rate, kbps: 6000, hardware: None, fast: true };
    let mut e = Encoder::open(path, &Settings { container, video: Some(video), audio: None }).unwrap();
    for _ in 0..10 {
        e.video(Planes { y: &d.y, y_stride: d.y_stride, uv: &d.uv, uv_stride: d.uv_stride }).unwrap();
    }
    e.finish().unwrap();
}

#[test]
fn the_view_and_its_handles() {
    let mut c = compositor();
    let p = project(vec![clip(1, 1)]);
    let pic = picture(&p, p.active, Time::ZERO).unwrap();
    let t = c.picture(&pic, 320, 180, &Bank(vec![plain([200, 100, 50])])).unwrap();
    let v = View::fit((400, 400), (320, 180), 20.0, [0.2; 3]);
    let line = Stroke { a: (100.0, 200.0), b: (300.0, 200.0), width: 6.0, color: [1.0, 0.8, 0.0, 1.0] };
    let s = Shot(400, c.show_offscreen((400, 400), Some(&t), &v, &[line]).unwrap());
    close(s.at(200, 10), [51, 51, 51], 1);
    close(s.at(50, 200), [200, 100, 50], 1);
    close(s.at(200, 200), [255, 204, 0], 1);
    close(s.at(200, 206), [200, 100, 50], 1);
    assert!(c.gpu.held() > 0);
}

#[test]
fn a_restarted_card_is_told_apart_from_a_refusal() {
    let (mut c, p) = (compositor(), project(vec![clip(1, 1)]));
    let picture = picture(&p, p.active, Time::ZERO).unwrap();
    let bank = Bank(vec![plain([200, 30, 30])]);
    assert!(c.picture(&picture, 320, 180, &bank).is_ok() && !c.lost());
    c.lose();
    assert_eq!(c.picture(&picture, 320, 180, &bank).err(), Some(GpuError::Lost));
    assert!(compositor().picture(&picture, 320, 180, &bank).is_ok());
}
