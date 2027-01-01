//! La copie légère montre la même image au même instant, y compris quand la cadence varie.
// Fabrique ses films avec le ffmpeg du système, absent des machines Windows de GitHub.
#![cfg(not(windows))]
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;
use std::process::Command;

use openvids_core::{FrameRate, Time};
use openvids_media::*;

/// Une image par niveau de gris, à dates irrégulières.
fn film(path: &Path, filter: &str, extra: &[&str]) {
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", filter, "-fps_mode", "passthrough"])
        .args(extra)
        .arg(path)
        // Celui du système, avec ses propres bibliothèques.
        .env_remove("LD_LIBRARY_PATH")
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

fn level(path: &Path, t: Time) -> u8 {
    let mut r = VideoReader::open(path, false).unwrap();
    let f = r.frame_at(t, &mut |_, _| {}).unwrap();
    let p = f.planes();
    let shift = if matches!(f.pixels, Pixels::Planar16 { .. }) { 2 } else { 0 };
    let y = &p[0];
    if shift == 0 {
        return y.data[y.stride as usize * (y.height / 2) as usize + y.width as usize / 2];
    }
    let i = y.stride as usize * (y.height / 2) as usize + y.width as usize / 2 * 2;
    (u16::from_le_bytes([y.data[i], y.data[i + 1]]) >> 2) as u8
}

#[test]
fn every_frame_keeps_its_date_and_level() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.mkv"), dir.path().join("b.mp4"));
    // Une image sur trois manque par endroits : la cadence d'un téléphone.
    film(
        &a,
        "color=black:s=1920x1080:r=30:d=3,format=yuv420p,geq=lum='16+mod(N*7,200)':cb=128:cr=128,select='gt(mod(n,3),0)+lt(n,30)'",
        &["-c:v", "libx264", "-preset", "ultrafast", "-crf", "12"],
    );
    let m = probe(&a).unwrap();
    light(&a, &b, FrameRate::new(30, 1), m.duration, false, &mut |_| true).unwrap();
    let small = probe(&b).unwrap();
    assert_eq!(small.video.as_ref().unwrap().height, 720);
    for n in 0..85 {
        let t = Time::millis(n * 1000 / 30 + 10);
        let (x, y) = (level(&a, t), level(&b, t));
        assert!(x.abs_diff(y) <= 2, "image {n} : {x} et {y}");
    }
}

#[test]
fn hdr_stays_hdr_and_full_range_stays_full() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
    let tags = [
        "-c:v",
        "libx265",
        "-preset",
        "ultrafast",
        "-x265-params",
        "log-level=none",
        "-color_primaries",
        "bt2020",
        "-color_trc",
        "arib-std-b67",
        "-colorspace",
        "bt2020nc",
    ];
    // Dit deux fois : selon sa version, ffmpeg croit les options ou les images.
    film(
        &a,
        "color=0x808080:s=1920x1080:r=30:d=1,format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc",
        &tags,
    );
    light(&a, &b, FrameRate::new(30, 1), Time::secs(1), false, &mut |_| true).unwrap();
    let f = VideoReader::open(&b, false).unwrap().frame_at(Time::ZERO, &mut |_, _| {}).unwrap();
    assert_eq!((f.color, f.matrix), (openvids_core::ColorSpace::Hlg, Matrix::Bt2020));
    assert!(level(&a, Time::ZERO).abs_diff(level(&b, Time::ZERO)) <= 1);
    film(&a, "color=0x404040:s=1920x1080:r=30:d=1", &["-c:v", "libx264", "-pix_fmt", "yuvj420p"]);
    light(&a, &b, FrameRate::new(30, 1), Time::secs(1), false, &mut |_| true).unwrap();
    let f = VideoReader::open(&b, false).unwrap().frame_at(Time::ZERO, &mut |_, _| {}).unwrap();
    assert!(f.full);
    assert!(level(&a, Time::ZERO).abs_diff(level(&b, Time::ZERO)) <= 1);
}

#[test]
fn a_stopped_copy_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
    film(&a, "testsrc2=s=640x360:r=30:d=1,format=yuv420p", &["-c:v", "libx264"]);
    assert!(light(&a, &b, FrameRate::new(30, 1), Time::secs(1), false, &mut |_| false).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
