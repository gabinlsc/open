//! Copies légères : la même vidéo, plus petite et facile à décoder. Chaque image garde sa date exacte, et les couleurs
//! gardent leur codage : l'aperçu ne change ni d'instant ni de teinte.

use std::ffi::c_int;
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use ffmpeg_sys_next as sys;
use openvids_core::{FrameRate, Time};

use crate::encode::{Container, Encoder, Settings, VideoCodec, VideoSettings};
use crate::ff::{Frame, Pixels, RawFrame, check};
use crate::video::VideoReader;
use crate::{MediaError, Result};

/// Dates des copies : assez fines pour toutes les cadences.
pub(crate) const TICKS: i64 = 90_000;

/// Petit côté des copies.
const SIDE: u32 = 720;

struct Scale(*mut sys::SwsContext);
impl Drop for Scale {
    fn drop(&mut self) {
        unsafe { sys::sws_freeContext(self.0) }
    }
}

/// Écrit la copie légère. `go` reçoit l'avancement et répond faux pour arrêter.
pub fn light(
    from: &Path,
    to: &Path,
    rate: FrameRate,
    length: Time,
    hardware: bool,
    go: &mut dyn FnMut(f64) -> bool,
) -> Result<()> {
    let mut reader = VideoReader::open(from, hardware)?;
    let mut out: Option<(Encoder, Scale, u32, u32)> = None;
    let mut last = -1i64;
    reader.each(&mut |f: &Arc<Frame>| {
        // Une vidéo transparente perdrait sa transparence.
        if matches!(f.pixels, Pixels::Rgba8 | Pixels::Rgba16) {
            return Err(MediaError::Unsupported);
        }
        if out.is_none() {
            let k = (f64::from(SIDE) / f64::from(f.width.min(f.height).max(1))).min(1.0);
            let dim = |v: u32| ((f64::from(v) * k / 2.0).round() as u32 * 2).max(16);
            let (width, height) = (dim(f.width), dim(f.height));
            let video = VideoSettings {
                codec: VideoCodec::H264,
                width,
                height,
                rate,
                kbps: 0,
                hardware: None,
                fast: true,
            };
            let set = Settings { container: Container::Mp4, video: Some(video), audio: None };
            out = Some((Encoder::open_like(to, &set, f)?, Scale(ptr::null_mut()), width, height));
        }
        let Some((enc, scale, w, h)) = &mut out else { return Err(MediaError::Write) };
        // La première image vaut aussi pour ce qui la précède.
        let at = if last < 0 { 0 } else { f.t.0 / (openvids_core::TICKS_PER_SECOND / TICKS) }.max(last + 1);
        enc.raw(convert(f, scale, *w, *h)?, at)?;
        last = at;
        if go((f.t.as_secs() / length.as_secs().max(0.001)).clamp(0.0, 1.0)) {
            Ok(())
        } else {
            Err(MediaError::Codec("arrêté".into()))
        }
    })?;
    match out {
        Some((enc, ..)) => enc.finish().map(|_| ()),
        None => Err(MediaError::Damaged),
    }
}

fn convert(f: &Frame, scale: &mut Scale, w: u32, h: u32) -> Result<RawFrame> {
    use sys::AVPixelFormat::*;
    unsafe {
        let src = &*f.raw().0;
        // Les anciens formats « J » ne disent que la plage de niveaux, que l'on garde telle quelle.
        let plain = |format: c_int| {
            [
                (AV_PIX_FMT_YUVJ420P, AV_PIX_FMT_YUV420P),
                (AV_PIX_FMT_YUVJ422P, AV_PIX_FMT_YUV422P),
                (AV_PIX_FMT_YUVJ444P, AV_PIX_FMT_YUV444P),
            ]
            .iter()
            .find(|(j, _)| *j as c_int == format)
            .map_or(format, |(_, p)| *p as c_int)
        };
        // SAFETY: valeur rendue par un décodeur, donc l'une de celles de l'énumération.
        let format: sys::AVPixelFormat = std::mem::transmute(plain(src.format));
        scale.0 = sys::sws_getCachedContext(
            scale.0,
            src.width,
            src.height,
            format,
            w as c_int,
            h as c_int,
            AV_PIX_FMT_YUV420P,
            sys::SwsFlags::SWS_AREA as c_int,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        if scale.0.is_null() {
            return Err(MediaError::Memory);
        }
        // Même matrice et mêmes niveaux des deux côtés : seule la taille change.
        let table = sys::sws_getCoefficients(sys::SWS_CS_ITU709 as c_int);
        sys::sws_setColorspaceDetails(scale.0, table, 1, table, 1, 0, 1 << 16, 1 << 16);
        let out = RawFrame::new()?;
        (*out.0).format = AV_PIX_FMT_YUV420P as c_int;
        (*out.0).width = w as c_int;
        (*out.0).height = h as c_int;
        (*out.0).color_range =
            if f.full { sys::AVColorRange::AVCOL_RANGE_JPEG } else { sys::AVColorRange::AVCOL_RANGE_MPEG };
        (*out.0).colorspace = src.colorspace;
        (*out.0).color_primaries = src.color_primaries;
        (*out.0).color_trc = src.color_trc;
        check(sys::av_frame_get_buffer(out.0, 0))?;
        check(sys::sws_scale(
            scale.0,
            src.data.as_ptr() as *const *const u8,
            src.linesize.as_ptr(),
            0,
            src.height,
            (*out.0).data.as_ptr(),
            (*out.0).linesize.as_ptr(),
        ))?;
        Ok(out)
    }
}
