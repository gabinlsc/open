//! Décoder l'image qui couvre un instant, à l'image près, quel que soit le fichier.

use std::ffi::c_int;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;

use ffmpeg_sys_next as sys;
use openvids_core::Time;

use crate::ff::{self, Codec, EAGAIN, Frame, Input, Packet, RawFrame, check, from_time, to_time};
use crate::{MediaError, Result, comb, reserve};

/// Au-delà de cet écart vers l'avant, chercher l'image clé la plus proche va plus vite que tout décoder.
const FORWARD: Time = Time::millis(1500);

pub struct VideoReader {
    path: PathBuf,
    input: Input,
    codec: Codec,
    stream: c_int,
    tb: sys::AVRational,
    start: Time,
    /// Durée d'une image, quand le fichier ne la donne pas.
    step: Time,
    packet: Packet,
    scale: Scaler,
    /// Image couvrant l'instant courant, et la suivante, déjà décodée.
    current: Option<Arc<Frame>>,
    next: Option<Arc<Frame>>,
    /// `current` est la toute première image : elle vaut aussi pour ce qui la précède.
    first: bool,
    draining: bool,
    ended: bool,
    hardware: bool,
}

struct Scaler(*mut sys::SwsContext);
unsafe impl Send for Scaler {}
impl Drop for Scaler {
    fn drop(&mut self) {
        unsafe { sys::sws_freeContext(self.0) }
    }
}

/// Choisit le format de la carte graphique s'il est proposé, sinon le premier format logiciel.
unsafe extern "C" fn pick_format(ctx: *mut sys::AVCodecContext, list: *const sys::AVPixelFormat) -> sys::AVPixelFormat {
    unsafe {
        let mut p = list;
        while *p != sys::AVPixelFormat::AV_PIX_FMT_NONE {
            if *p == sys::AVPixelFormat::AV_PIX_FMT_D3D11 {
                return *p;
            }
            p = p.add(1);
        }
        sys::avcodec_default_get_format(ctx, list)
    }
}

impl VideoReader {
    /// `hardware` : essayer le décodeur de la carte graphique. S'il manque ou échoue, le logiciel prend le relais.
    pub fn open(path: &Path, hardware: bool) -> Result<VideoReader> {
        let input = Input::open(path)?;
        let s = input.best(sys::AVMediaType::AVMEDIA_TYPE_VIDEO).ok_or(MediaError::Unsupported)?;
        unsafe {
            for other in input.streams() {
                (**other).discard =
                    if *other == s { sys::AVDiscard::AVDISCARD_DEFAULT } else { sys::AVDiscard::AVDISCARD_ALL };
            }
            let (codec, hardware) = open_codec(s, hardware)?;
            let rate = if (*s).avg_frame_rate.num > 0 { (*s).avg_frame_rate } else { (*s).r_frame_rate };
            let step = if rate.num > 0 && rate.den > 0 {
                Time::ratio(rate.den.into(), rate.num.into())
            } else {
                Time::millis(40)
            };
            Ok(VideoReader {
                path: path.into(),
                start: input.start(),
                stream: (*s).index,
                tb: (*s).time_base,
                input,
                codec,
                step,
                packet: Packet::new()?,
                scale: Scaler(ptr::null_mut()),
                current: None,
                next: None,
                first: false,
                draining: false,
                ended: false,
                hardware,
            })
        }
    }

    /// Lecteur de vignettes : ne décode que les images clés. Dix fois plus rapide, à quelques secondes près.
    pub fn open_keys(path: &Path) -> Result<VideoReader> {
        let r = VideoReader::open(path, false)?;
        unsafe { (*r.codec.0).skip_frame = sys::AVDiscard::AVDISCARD_NONKEY };
        Ok(r)
    }

    pub fn hardware(&self) -> bool {
        self.hardware
    }

    /// Ce que ce lecteur garde en mémoire tant qu'il est ouvert, à peu près : les images de référence, celles que les
    /// fils décodent d'avance, et les deux d'ici.
    pub fn weight(&self) -> usize {
        // SAFETY: le décodeur vit autant que le lecteur.
        let c = unsafe { &*self.codec.0 };
        let depth = if c.bits_per_raw_sample > 8 { 2 } else { 1 };
        let image = c.width.max(0) as usize * c.height.max(0) as usize * 3 / 2 * depth;
        image * (c.refs.max(4) + c.has_b_frames.max(0) + c.thread_count.max(1) + 3) as usize
    }

    /// Cette image s'obtient-elle sans chercher ailleurs dans le fichier ?
    pub fn near(&self, t: Time) -> bool {
        self.current.as_ref().is_some_and(|c| c.t <= t && t < c.t + FORWARD)
    }

    /// L'image affichée à l'instant `t`. Avant le début : la première ; après la fin : la dernière. `seen` reçoit
    /// chaque image décodée en chemin avec la date de la suivante : le cache en profite.
    pub fn frame_at(&mut self, t: Time, seen: &mut dyn FnMut(&Arc<Frame>, Time)) -> Result<Arc<Frame>> {
        match self.try_frame_at(t, seen) {
            Err(e) if self.hardware => {
                // Pilote capricieux : on recommence en logiciel, une fois pour toutes.
                let mut soft = VideoReader::open(&self.path, false).map_err(|_| e)?;
                let f = soft.try_frame_at(t, seen);
                *self = soft;
                f
            }
            other => other,
        }
    }

    /// Toutes les images, dans l'ordre, depuis le début.
    pub(crate) fn each(&mut self, f: &mut dyn FnMut(&Arc<Frame>) -> Result<()>) -> Result<()> {
        self.try_frame_at(Time::ZERO, &mut |_, _| {})?;
        loop {
            if let Some(c) = &self.current {
                f(c)?;
            }
            if self.next.is_none() && self.ended {
                return Ok(());
            }
            self.advance(&mut |_, _| {})?;
        }
    }

    fn try_frame_at(&mut self, t: Time, seen: &mut dyn FnMut(&Arc<Frame>, Time)) -> Result<Arc<Frame>> {
        let forward = match &self.current {
            Some(c) => (t >= c.t || self.first) && (t < c.t + FORWARD || self.ended),
            None => false,
        };
        if !forward {
            self.seek_before(t)?;
        }
        loop {
            match (&self.current, &self.next) {
                (Some(c), Some(n)) if t < n.t => {
                    // Une image trouvée sans rien décoder de plus n'a pas encore été annoncée : sans sa fin, le cache
                    // la croirait valable jusqu'au bout du film.
                    seen(c, n.t);
                    return Ok(c.clone());
                }
                (Some(c), None) if self.ended => return Ok(c.clone()),
                _ => {}
            }
            self.advance(seen)?;
            if self.ended && self.current.is_none() && self.next.is_none() {
                return Err(MediaError::Damaged);
            }
        }
    }

    /// Passe à l'image suivante.
    fn advance(&mut self, seen: &mut dyn FnMut(&Arc<Frame>, Time)) -> Result<()> {
        if let Some(n) = self.next.take() {
            self.current = Some(n);
            self.first = false;
        }
        self.next = self.decode()?;
        if let Some(c) = &self.current {
            let end = self.next.as_ref().map_or(c.t + self.step, |n| n.t);
            seen(c, end);
        }
        Ok(())
    }

    /// Se place sur une image qui précède `t`. Certains fichiers ont un index imprécis : on recule jusqu'à en trouver une.
    fn seek_before(&mut self, t: Time) -> Result<()> {
        for back in [0, 2, 8, 30] {
            let to = t - Time::secs(back);
            if to <= Time::ZERO {
                break;
            }
            self.jump(from_time(to + self.start, self.tb), sys::AVSEEK_FLAG_BACKWARD as c_int)?;
            self.next = match self.decode() {
                Ok(f) => f,
                Err(_) if back < 30 => continue,
                Err(e) => return Err(e),
            };
            if self.next.as_ref().is_some_and(|n| n.t <= t) {
                return Ok(());
            }
        }
        // Depuis le tout début.
        if self.jump(i64::MIN / 2, 0).is_err() {
            // Fichier où l'on ne peut pas chercher : on le rouvre.
            let hw = self.hardware;
            *self = VideoReader::open(&self.path, hw)?;
        }
        self.current = self.decode()?;
        self.next = self.decode()?;
        self.first = true;
        Ok(())
    }

    fn jump(&mut self, ts: i64, flags: c_int) -> Result<()> {
        self.current = None;
        self.next = None;
        self.first = false;
        self.draining = false;
        self.ended = false;
        unsafe {
            let code = if ts <= i64::MIN / 4 {
                sys::avformat_seek_file(self.input.0, self.stream, i64::MIN, 0, i64::MAX, flags)
            } else {
                sys::av_seek_frame(self.input.0, self.stream, ts, flags)
            };
            check(code)?;
            sys::avcodec_flush_buffers(self.codec.0);
        }
        Ok(())
    }

    /// Image suivante dans l'ordre d'affichage, ou rien à la fin.
    fn decode(&mut self) -> Result<Option<Arc<Frame>>> {
        // Quelques paquets abîmés ne condamnent pas le fichier ; des centaines, si.
        let mut bad = 0;
        loop {
            let raw = RawFrame::new()?;
            let code = unsafe { sys::avcodec_receive_frame(self.codec.0, raw.0) };
            if code >= 0 {
                if let Some(f) = self.finish(raw)? {
                    return Ok(Some(Arc::new(f)));
                }
                continue;
            }
            if code == sys::AVERROR_EOF {
                self.ended = true;
                return Ok(None);
            }
            if code != EAGAIN {
                bad += 1;
                if bad > 200 {
                    return Err(ff::err(code));
                }
            }
            if self.draining {
                self.ended = true;
                return Ok(None);
            }
            unsafe {
                let read = sys::av_read_frame(self.input.0, self.packet.0);
                if read < 0 {
                    // Fin du fichier, ou fichier tronqué : on sort ce qui reste dans le décodeur.
                    self.draining = true;
                    sys::avcodec_send_packet(self.codec.0, ptr::null());
                    continue;
                }
                if (*self.packet.0).stream_index == self.stream {
                    let sent = sys::avcodec_send_packet(self.codec.0, self.packet.0);
                    if sent < 0 && sent != EAGAIN {
                        bad += 1;
                        if bad > 200 || self.hardware {
                            self.packet.clear();
                            return Err(ff::err(sent));
                        }
                    }
                }
                self.packet.clear();
            }
        }
    }

    /// Ramène l'image en mémoire, dans un format que la carte graphique sait lire, avec sa date.
    fn finish(&mut self, mut raw: RawFrame) -> Result<Option<Frame>> {
        unsafe {
            let pts = {
                let f = &*raw.0;
                if f.best_effort_timestamp != sys::AV_NOPTS_VALUE { f.best_effort_timestamp } else { f.pts }
            };
            let t = if pts == sys::AV_NOPTS_VALUE {
                self.next.as_ref().or(self.current.as_ref()).map_or(Time::ZERO, |f| f.t + self.step)
            } else {
                to_time(pts, self.tb) - self.start
            };
            let on_card = !(*raw.0).hw_frames_ctx.is_null();
            if on_card {
                let soft = RawFrame::new()?;
                check(sys::av_hwframe_transfer_data(soft.0, raw.0, 0))?;
                check(sys::av_frame_copy_props(soft.0, raw.0))?;
                raw = soft;
            }
            if ff::layout((*raw.0).format).is_none() {
                raw = self.convert(raw)?;
            } else if !on_card && (!reserve::direct((*self.codec.0).codec) || comb::interlaced(&raw)) {
                raw = reserve::own(self.codec.0, raw)?;
            }
            if comb::interlaced(&raw) {
                comb::smooth(&raw);
            }
            Ok(Frame::adopt(raw, t))
        }
    }

    unsafe fn convert(&mut self, raw: RawFrame) -> Result<RawFrame> {
        use sys::AVPixelFormat::*;
        unsafe {
            let f = &*raw.0;
            let format = std::mem::transmute::<c_int, sys::AVPixelFormat>(f.format);
            let desc = sys::av_pix_fmt_desc_get(format);
            if desc.is_null() {
                return Err(MediaError::Unsupported);
            }
            let deep = (*desc).comp[0].depth > 8;
            let rgb = (*desc).flags & (sys::AV_PIX_FMT_FLAG_RGB as u64) != 0;
            let alpha = (*desc).flags & (sys::AV_PIX_FMT_FLAG_ALPHA as u64) != 0;
            let to = match (rgb || alpha, deep) {
                (true, true) => AV_PIX_FMT_RGBA64LE,
                (true, false) => AV_PIX_FMT_RGBA,
                (false, true) => AV_PIX_FMT_YUV444P10LE,
                (false, false) => AV_PIX_FMT_YUV444P,
            };
            self.scale.0 = sys::sws_getCachedContext(
                self.scale.0,
                f.width,
                f.height,
                format,
                f.width,
                f.height,
                to,
                sys::SwsFlags::SWS_BILINEAR as c_int
                    | sys::SwsFlags::SWS_ACCURATE_RND as c_int
                    | sys::SwsFlags::SWS_FULL_CHR_H_INT as c_int,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            if self.scale.0.is_null() {
                return Err(MediaError::Unsupported);
            }
            if alpha && !rgb {
                // La conversion en RVB doit suivre la matrice du fichier.
                let m = match f.colorspace {
                    sys::AVColorSpace::AVCOL_SPC_BT2020_NCL => sys::SWS_CS_BT2020,
                    sys::AVColorSpace::AVCOL_SPC_SMPTE170M | sys::AVColorSpace::AVCOL_SPC_BT470BG => sys::SWS_CS_ITU601,
                    _ if f.height < 720 && f.colorspace == sys::AVColorSpace::AVCOL_SPC_UNSPECIFIED => {
                        sys::SWS_CS_ITU601
                    }
                    _ => sys::SWS_CS_ITU709,
                };
                let table = sys::sws_getCoefficients(m as c_int);
                let full = c_int::from(f.color_range == sys::AVColorRange::AVCOL_RANGE_JPEG);
                sys::sws_setColorspaceDetails(self.scale.0, table, full, table, 1, 0, 1 << 16, 1 << 16);
            }
            let out = RawFrame::new()?;
            (*out.0).width = f.width;
            (*out.0).height = f.height;
            (*out.0).format = to as c_int;
            check(sys::av_frame_get_buffer(out.0, 0))?;
            check(sys::sws_scale(
                self.scale.0,
                f.data.as_ptr() as *const *const u8,
                f.linesize.as_ptr(),
                0,
                f.height,
                (*out.0).data.as_ptr(),
                (*out.0).linesize.as_ptr(),
            ))?;
            check(sys::av_frame_copy_props(out.0, raw.0))?;
            Ok(out)
        }
    }
}

unsafe fn open_codec(s: *mut sys::AVStream, hardware: bool) -> Result<(Codec, bool)> {
    unsafe {
        let par = (*s).codecpar;
        // dav1d est bien plus rapide que le décodeur AV1 de FFmpeg, qui exige du matériel.
        let named = if (*par).codec_id == sys::AVCodecID::AV_CODEC_ID_AV1 && !hardware {
            sys::avcodec_find_decoder_by_name(c"libdav1d".as_ptr())
        } else {
            ptr::null()
        };
        let dec = if named.is_null() { sys::avcodec_find_decoder((*par).codec_id) } else { named };
        if dec.is_null() {
            return Err(MediaError::Unsupported);
        }
        let codec = Codec(sys::avcodec_alloc_context3(dec));
        if codec.0.is_null() {
            return Err(MediaError::Memory);
        }
        check(sys::avcodec_parameters_to_context(codec.0, par))?;
        let ctx = &mut *codec.0;
        ctx.pkt_timebase = (*s).time_base;
        ctx.get_buffer2 = Some(reserve::buffer);
        ctx.thread_count = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8) as c_int;
        let mut on = false;
        if hardware {
            let mut device = ptr::null_mut();
            let kind = sys::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA;
            if supports(dec, kind)
                && sys::av_hwdevice_ctx_create(&mut device, kind, ptr::null(), ptr::null_mut(), 0) >= 0
            {
                ctx.hw_device_ctx = device;
                ctx.get_format = Some(pick_format);
                on = true;
            }
        }
        let code = sys::avcodec_open2(codec.0, dec, ptr::null_mut());
        if code < 0 && hardware {
            return open_codec(s, false);
        }
        check(code)?;
        Ok((codec, on))
    }
}

unsafe fn supports(dec: *const sys::AVCodec, kind: sys::AVHWDeviceType) -> bool {
    unsafe {
        (0..32).map(|i| sys::avcodec_get_hw_config(dec, i)).take_while(|c| !c.is_null()).any(|c| {
            (*c).device_type == kind && (*c).methods & (sys::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as c_int) != 0
        })
    }
}
