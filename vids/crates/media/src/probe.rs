//! Que contient ce fichier ?

use std::ffi::{CStr, c_int};
use std::path::Path;

use ffmpeg_sys_next as sys;
use openvids_core::{AudioInfo, FrameRate, Media, MediaKind, Time, VideoInfo};

use crate::ff::{self, Input, to_time};
use crate::{MediaError, Result};

/// Images fixes, lues par OpenPics. Un GIF est une vidéo.
const STILLS: [&str; 11] = ["png", "jpg", "jpeg", "jfif", "webp", "tif", "tiff", "bmp", "heic", "heif", "ocv"];

pub fn is_still(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    STILLS.contains(&ext.as_str())
}

/// Analyse un fichier. L'identifiant reste à donner.
pub fn probe(path: &Path) -> Result<Media> {
    let meta = std::fs::metadata(path).map_err(|_| MediaError::Missing(path.into()))?;
    let mut m = Media {
        name: path.file_name().and_then(|n| n.to_str()).unwrap_or("média").to_owned(),
        path: path.to_string_lossy().into_owned(),
        bytes: meta.len(),
        ..Media::default()
    };
    if is_still(path) {
        let s = crate::read_still(path)?;
        m.kind = MediaKind::Image;
        m.video = Some(VideoInfo {
            width: s.full_width,
            height: s.full_height,
            codec: "image".into(),
            alpha: s.alpha,
            ..VideoInfo::default()
        });
        return Ok(m);
    }
    let input = Input::open(path)?;
    let video = input.best(sys::AVMediaType::AVMEDIA_TYPE_VIDEO);
    let audio = input.best(sys::AVMediaType::AVMEDIA_TYPE_AUDIO);
    let whole = unsafe {
        let d = (*input.0).duration;
        if d == sys::AV_NOPTS_VALUE { Time::ZERO } else { to_time(d, sys::AVRational { num: 1, den: 1_000_000 }) }
    };
    let mut length = Time::ZERO;
    if let Some(s) = video {
        let info = unsafe { video_info(&input, s) };
        if info.width == 0 || info.height == 0 {
            return Err(MediaError::Damaged);
        }
        length = unsafe { stream_end(&input, s) }.unwrap_or(whole);
        m.video = Some(info);
        m.kind = MediaKind::Video;
    } else if audio.is_some() {
        m.kind = MediaKind::Audio;
    } else {
        return Err(MediaError::Unsupported);
    }
    if let Some(s) = audio {
        let par = unsafe { &*(*s).codecpar };
        if par.sample_rate > 0 && par.ch_layout.nb_channels > 0 {
            m.audio = Some(AudioInfo {
                rate: par.sample_rate as u32,
                channels: par.ch_layout.nb_channels as u32,
                codec: codec_name(par.codec_id),
            });
        }
        // La vidéo commande : un son qui dépasse de quelques millisecondes ne rallonge pas le plan.
        if video.is_none() {
            length = unsafe { stream_end(&input, s) }.unwrap_or(whole);
        }
    }
    if m.audio.is_none() && m.video.is_none() {
        return Err(MediaError::Unsupported);
    }
    m.duration = length;
    // Certains MKV et WebM enregistrés en direct n'écrivent pas leur durée : on va voir le dernier paquet.
    if m.duration <= Time::ZERO {
        m.duration = scan_end(input, video.or(audio))?;
    }
    if m.duration <= Time::ZERO {
        return Err(MediaError::Damaged);
    }
    Ok(m)
}

/// Code temporel écrit par la caméra dans le fichier, s'il y en a un.
pub fn timecode(path: &Path) -> Option<String> {
    let input = Input::open(path).ok()?;
    let read = |d: *mut sys::AVDictionary| {
        let e = unsafe { sys::av_dict_get(d, c"timecode".as_ptr(), std::ptr::null(), 0) };
        (!e.is_null()).then(|| unsafe { CStr::from_ptr((*e).value) }.to_string_lossy().into_owned())
    };
    let whole = read(unsafe { (*input.0).metadata });
    whole.or_else(|| read(unsafe { (*input.best(sys::AVMediaType::AVMEDIA_TYPE_VIDEO)?).metadata }))
}

fn codec_name(id: sys::AVCodecID) -> String {
    unsafe { CStr::from_ptr(sys::avcodec_get_name(id)) }.to_string_lossy().into_owned()
}

unsafe fn stream_end(input: &Input, s: *mut sys::AVStream) -> Option<Time> {
    let s = unsafe { &*s };
    if s.duration == sys::AV_NOPTS_VALUE || s.duration <= 0 {
        // MKV et WebM : durée du flux dans une étiquette, « 00:01:02.345000000 ».
        let e = unsafe { sys::av_dict_get(s.metadata, c"DURATION".as_ptr(), std::ptr::null(), 0) };
        if e.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr((*e).value) }.to_string_lossy().into_owned();
        let secs = text.split(':').try_fold(0.0, |sum, p| Some(sum * 60.0 + p.trim().parse::<f64>().ok()?))?;
        return Some(Time::from_secs_lossy(secs)).filter(|t| *t > Time::ZERO);
    }
    let start = if s.start_time == sys::AV_NOPTS_VALUE { 0 } else { s.start_time };
    Some(to_time(start.saturating_add(s.duration), s.time_base) - input.start())
}

fn scan_end(input: Input, stream: Option<*mut sys::AVStream>) -> Result<Time> {
    let Some(s) = stream else { return Ok(Time::ZERO) };
    let mut p = ff::Packet::new()?;
    let (index, tb) = unsafe { ((*s).index, (*s).time_base) };
    let mut end = Time::ZERO;
    unsafe {
        while sys::av_read_frame(input.0, p.0) >= 0 {
            let k = &*p.0;
            if k.stream_index == index && k.pts != sys::AV_NOPTS_VALUE {
                end = end.max(to_time(k.pts.saturating_add(k.duration.max(0)), tb) - input.start());
            }
            p.clear();
        }
    }
    Ok(end)
}

unsafe fn video_info(input: &Input, s: *mut sys::AVStream) -> VideoInfo {
    let st = unsafe { &*s };
    let par = unsafe { &*st.codecpar };
    let turns = unsafe { quarter_turns(par) };
    let (mut w, mut h) = (par.width.max(0) as u32, par.height.max(0) as u32);
    // Pixels non carrés (DVD, HDV) : on élargit, on ne rétrécit pas.
    let sar = if st.sample_aspect_ratio.num > 0 { st.sample_aspect_ratio } else { par.sample_aspect_ratio };
    if sar.num > 0 && sar.den > 0 && sar.num != sar.den {
        if sar.num > sar.den {
            w = (u64::from(w) * sar.num as u64 / sar.den as u64).min(16384) as u32;
        } else {
            h = (u64::from(h) * sar.den as u64 / sar.num as u64).min(16384) as u32;
        }
    }
    if turns % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    let q =
        |r: sys::AVRational| (r.num > 0 && r.den > 0).then(|| FrameRate::new(r.num as u32, r.den as u32).normalized());
    let guess = q(unsafe { sys::av_guess_frame_rate(input.0, s, std::ptr::null_mut()) });
    let (avg, real) = (q(st.avg_frame_rate), q(st.r_frame_rate));
    let rate = avg.or(guess).or(real).unwrap_or_default();
    // Cadence moyenne et cadence de base qui divergent : téléphone, capture d'écran.
    let variable = match (avg, real) {
        (Some(a), Some(r)) => (a.as_f64() - r.as_f64()).abs() / r.as_f64() > 0.002,
        _ => false,
    };
    let alpha = unsafe {
        let d = sys::av_pix_fmt_desc_get(std::mem::transmute::<c_int, sys::AVPixelFormat>(par.format.max(-1)));
        !d.is_null() && (*d).flags & (sys::AV_PIX_FMT_FLAG_ALPHA as u64) != 0
    };
    VideoInfo {
        width: w,
        height: h,
        turns,
        rate,
        variable,
        codec: codec_name(par.codec_id),
        color: ff::color_of(par.color_primaries, par.color_trc, par.color_space, h),
        alpha,
    }
}

/// Rotation écrite par le téléphone, en quarts de tour horaires.
unsafe fn quarter_turns(par: &sys::AVCodecParameters) -> u8 {
    unsafe {
        let side = sys::av_packet_side_data_get(
            par.coded_side_data,
            par.nb_coded_side_data,
            sys::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
        );
        if side.is_null() || (*side).size < 36 {
            return 0;
        }
        let angle = sys::av_display_rotation_get((*side).data as *const i32);
        if !angle.is_finite() {
            return 0;
        }
        // FFmpeg compte dans le sens inverse des aiguilles d'une montre.
        ((-angle / 90.0).round() as i64).rem_euclid(4) as u8
    }
}
