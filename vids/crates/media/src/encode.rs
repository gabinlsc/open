//! Écrire un film : image, son, conteneur. Le fichier n'apparaît sous son vrai nom qu'une fois complet.

use std::collections::BTreeMap;
use std::ffi::{CString, c_int};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Mutex;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use ffmpeg_sys_next as sys;
use openvids_core::FrameRate;

use crate::ff::{self, Codec, EAGAIN, Frame, Packet, RawFrame, c_path, check};
use crate::light::TICKS;
use crate::{MediaError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Container {
    Mp4,
    Mov,
    Mkv,
    Webm,
    M4a,
    Mp3,
    Wav,
    Flac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
    Vp9,
    /// ProRes 422 HQ, 10 bits.
    ProRes,
    /// DNxHR HQ, 8 bits.
    DnxHr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioCodec {
    Aac,
    Opus,
    Mp3,
    Flac,
    Pcm16,
    Pcm24,
}

#[derive(Debug, Clone)]
pub struct VideoSettings {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    /// Sans effet pour ProRes et DNxHR, dont le débit est fixé par la norme.
    pub kbps: u32,
    /// Encodeur de la carte graphique à employer, tel que rendu par `hardware_encoders`.
    pub hardware: Option<&'static str>,
    /// Plus vite, un peu moins fin.
    pub fast: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct AudioSettings {
    pub codec: AudioCodec,
    pub rate: u32,
    pub kbps: u32,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub container: Container,
    pub video: Option<VideoSettings>,
    pub audio: Option<AudioSettings>,
}

impl VideoCodec {
    /// Rangement attendu par `Encoder::video` : la couleur sur la moitié des lignes (4:2:0) ou toutes (4:2:2), et des
    /// valeurs sur 8 bits, ou 10 bits rangés en bas de 16.
    pub fn layout(self) -> (bool, bool) {
        match self {
            VideoCodec::ProRes => (false, true),
            VideoCodec::DnxHr => (false, false),
            _ => (true, false),
        }
    }

    fn software(self) -> &'static str {
        match self {
            VideoCodec::H264 => "libx264",
            VideoCodec::H265 => "libx265",
            VideoCodec::Av1 => "libsvtav1",
            VideoCodec::Vp9 => "libvpx-vp9",
            VideoCodec::ProRes => "prores_ks",
            VideoCodec::DnxHr => "dnxhd",
        }
    }

    fn hardware(self) -> &'static [&'static str] {
        match self {
            VideoCodec::H264 => &["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"],
            VideoCodec::H265 => &["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_mf"],
            VideoCodec::Av1 => &["av1_nvenc", "av1_qsv", "av1_amf"],
            _ => &[],
        }
    }
}

/// Plans à encoder : lumière, puis couleur entrelacée (bleu, rouge).
#[derive(Debug, Clone, Copy)]
pub struct Planes<'a> {
    pub y: &'a [u8],
    pub y_stride: usize,
    pub uv: &'a [u8],
    pub uv_stride: usize,
}

struct Output(*mut sys::AVFormatContext);
unsafe impl Send for Output {}
impl Drop for Output {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                if !(*self.0).pb.is_null() {
                    sys::avio_closep(&mut (*self.0).pb);
                }
                sys::avformat_free_context(self.0);
            }
        }
    }
}

struct Swr(*mut sys::SwrContext);
unsafe impl Send for Swr {}
impl Drop for Swr {
    fn drop(&mut self) {
        unsafe { sys::swr_free(&mut self.0) }
    }
}

struct Track {
    codec: Codec,
    stream: c_int,
    /// Prochaine date, en images ou en échantillons.
    next: i64,
}

struct Audio {
    track: Track,
    swr: Swr,
    pending: Vec<f32>,
    size: usize,
}

pub struct Encoder {
    output: Output,
    video: Option<(Track, VideoSettings)>,
    audio: Option<Audio>,
    packet: Packet,
    path: PathBuf,
    temp: PathBuf,
    done: bool,
}

/// Un pilote peut se figer pour de bon : passé ce délai, on fait sans lui.
const PATIENCE: Duration = Duration::from_secs(10);

/// L'encodeur de la carte graphique qui marche vraiment ici, s'il y en a un : chacun encode quelques images d'essai, une
/// seule fois par lancement. Peut prendre quelques secondes, jamais plus.
pub fn hardware_encoder(codec: VideoCodec) -> Option<&'static str> {
    static KNOWN: Mutex<BTreeMap<&str, bool>> = Mutex::new(BTreeMap::new());
    ff::init();
    codec.hardware().iter().copied().find(|&name| {
        // Gardé pendant l'essai : deux pilotes qui démarrent ensemble se gênent parfois.
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&works) = known.get(name) {
            return works;
        }
        let s = VideoSettings {
            codec,
            width: 1280,
            height: 720,
            rate: FrameRate::new(30, 1),
            kbps: 4000,
            hardware: Some(name),
            fast: true,
        };
        // SAFETY: l'essai ne touche qu'à ce qu'il crée.
        let works = within(PATIENCE, move || unsafe { trial(&s) }.is_ok()).unwrap_or(false);
        known.insert(name, works);
        works
    })
}

/// Le résultat de `f`, s'il arrive à temps. Sinon, son fil est abandonné à son sort.
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = sync_channel(1);
    std::thread::Builder::new()
        .name("openvids-essai".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .ok()?;
    rx.recv_timeout(limit).ok()
}

unsafe fn trial(s: &VideoSettings) -> Result<()> {
    unsafe {
        let codec = open_video(s, false, None)?;
        let frame = blank(&codec)?;
        let packet = Packet::new()?;
        let mut got = false;
        for i in 0..30 {
            (*frame.0).pts = i;
            check(sys::av_frame_make_writable(frame.0))?;
            let code = sys::avcodec_send_frame(codec.0, frame.0);
            if code != EAGAIN {
                check(code)?;
            }
            while sys::avcodec_receive_packet(codec.0, packet.0) >= 0 {
                got = (*packet.0).size > 0;
                sys::av_packet_unref(packet.0);
            }
        }
        check(sys::avcodec_send_frame(codec.0, ptr::null()))?;
        while sys::avcodec_receive_packet(codec.0, packet.0) >= 0 {
            got = true;
            sys::av_packet_unref(packet.0);
        }
        if got { Ok(()) } else { Err(MediaError::NoEncoder) }
    }
}

unsafe fn blank(codec: &Codec) -> Result<RawFrame> {
    unsafe {
        let f = RawFrame::new()?;
        (*f.0).format = (*codec.0).pix_fmt as c_int;
        (*f.0).width = (*codec.0).width;
        (*f.0).height = (*codec.0).height;
        (*f.0).color_range = (*codec.0).color_range;
        (*f.0).colorspace = (*codec.0).colorspace;
        (*f.0).color_primaries = (*codec.0).color_primaries;
        (*f.0).color_trc = (*codec.0).color_trc;
        check(sys::av_frame_get_buffer(f.0, 0))?;
        Ok(f)
    }
}

fn option(ctx: *mut std::ffi::c_void, name: &str, value: &str) {
    // Une option inconnue d'une version à l'autre n'empêche pas d'encoder.
    if let (Ok(n), Ok(v)) = (CString::new(name), CString::new(value)) {
        unsafe { sys::av_opt_set(ctx, n.as_ptr(), v.as_ptr(), 0) };
    }
}

/// `like` : copie légère d'un film, avec ses couleurs et ses dates.
unsafe fn open_video(s: &VideoSettings, global: bool, like: Option<&Frame>) -> Result<Codec> {
    use sys::AVPixelFormat::*;
    let name = s.hardware.unwrap_or(s.codec.software());
    let cname = CString::new(name).map_err(|_| MediaError::NoEncoder)?;
    unsafe {
        let enc = sys::avcodec_find_encoder_by_name(cname.as_ptr());
        if enc.is_null() {
            return Err(MediaError::NoEncoder);
        }
        let codec = Codec(sys::avcodec_alloc_context3(enc));
        if codec.0.is_null() {
            return Err(MediaError::Memory);
        }
        let c = &mut *codec.0;
        c.width = s.width as c_int;
        c.height = s.height as c_int;
        c.framerate = sys::AVRational { num: s.rate.num as c_int, den: s.rate.den as c_int };
        c.time_base = sys::AVRational { num: s.rate.den as c_int, den: s.rate.num as c_int };
        c.sample_aspect_ratio = sys::AVRational { num: 1, den: 1 };
        c.color_range = sys::AVColorRange::AVCOL_RANGE_MPEG;
        c.colorspace = sys::AVColorSpace::AVCOL_SPC_BT709;
        c.color_primaries = sys::AVColorPrimaries::AVCOL_PRI_BT709;
        c.color_trc = sys::AVColorTransferCharacteristic::AVCOL_TRC_BT709;
        c.chroma_sample_location = sys::AVChromaLocation::AVCHROMA_LOC_LEFT;
        c.thread_count = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16) as c_int;
        c.pix_fmt = match (s.codec, s.hardware) {
            (_, Some(_)) => AV_PIX_FMT_NV12,
            (VideoCodec::ProRes, _) => AV_PIX_FMT_YUV422P10LE,
            (VideoCodec::DnxHr, _) => AV_PIX_FMT_YUV422P,
            _ => AV_PIX_FMT_YUV420P,
        };
        // Une image clé toutes les deux secondes : les plateformes le demandent, et le fichier se parcourt bien.
        let gop = (s.rate.as_f64() * 2.0).round().max(1.0) as c_int;
        if !matches!(s.codec, VideoCodec::ProRes | VideoCodec::DnxHr) {
            c.gop_size = gop;
            let bits = i64::from(s.kbps.max(100)) * 1000;
            c.bit_rate = bits;
            if s.codec != VideoCodec::Av1 {
                c.rc_max_rate = bits * 3 / 2;
                c.rc_buffer_size = (bits * 2).min(i64::from(c_int::MAX)) as c_int;
            }
        }
        if global {
            c.flags |= sys::AV_CODEC_FLAG_GLOBAL_HEADER as c_int;
        }
        let o = c.priv_data;
        match name {
            "libx264" => {
                option(o, "preset", if s.fast { "veryfast" } else { "medium" });
                option(o, "profile", "high");
                c.max_b_frames = 2;
            }
            "libx265" => {
                option(o, "preset", if s.fast { "superfast" } else { "fast" });
                option(o, "x265-params", "log-level=none");
                // L'étiquette que les appareils Apple attendent.
                c.codec_tag = u32::from_le_bytes(*b"hvc1");
            }
            "libsvtav1" => option(o, "preset", if s.fast { "10" } else { "8" }),
            "libvpx-vp9" => {
                option(o, "deadline", "good");
                option(o, "cpu-used", if s.fast { "6" } else { "4" });
                option(o, "row-mt", "1");
                c.qmin = 4;
                c.qmax = 56;
            }
            "prores_ks" => {
                option(o, "profile", "hq");
                option(o, "vendor", "apl0");
            }
            "dnxhd" => option(o, "profile", "dnxhr_hq"),
            n if n.ends_with("_nvenc") => {
                option(o, "preset", if s.fast { "p3" } else { "p5" });
                option(o, "tune", "hq");
                option(o, "rc", "vbr");
                c.max_b_frames = if s.codec == VideoCodec::Av1 { 0 } else { 2 };
            }
            n if n.ends_with("_amf") => {
                option(o, "quality", if s.fast { "speed" } else { "quality" });
                option(o, "rc", "vbr_peak");
            }
            n if n.ends_with("_qsv") => {
                option(o, "preset", if s.fast { "veryfast" } else { "medium" });
                c.max_b_frames = 2;
            }
            n if n.ends_with("_mf") => option(o, "hw_encoding", "1"),
            _ => {}
        }
        if let Some(f) = like {
            let src = &*f.raw().0;
            c.time_base = sys::AVRational { num: 1, den: TICKS as c_int };
            c.color_range = if f.full { sys::AVColorRange::AVCOL_RANGE_JPEG } else { c.color_range };
            c.colorspace = src.colorspace;
            c.color_primaries = src.color_primaries;
            c.color_trc = src.color_trc;
            c.chroma_sample_location = src.chroma_location;
            // Une image clé tous les quarts de seconde : on s'y déplace sans attendre.
            c.gop_size = (s.rate.as_f64() / 4.0).round().clamp(4.0, 15.0) as c_int;
            c.max_b_frames = 0;
            (c.bit_rate, c.rc_max_rate, c.rc_buffer_size) = (0, 0, 0);
            option(o, "crf", "23");
            option(o, "tune", "fastdecode");
            // De la puissance reste pour le montage pendant que la copie se fait.
            c.thread_count = (c.thread_count / 2).max(1);
        }
        if s.hardware.is_some() && s.codec == VideoCodec::H265 {
            c.codec_tag = u32::from_le_bytes(*b"hvc1");
        }
        check(sys::avcodec_open2(codec.0, enc, ptr::null_mut()))
            .map_err(|e| if s.hardware.is_some() { MediaError::NoEncoder } else { e })?;
        Ok(codec)
    }
}

impl Encoder {
    pub fn open(path: &Path, settings: &Settings) -> Result<Encoder> {
        Encoder::start(path, settings, None)
    }

    pub(crate) fn open_like(path: &Path, settings: &Settings, like: &Frame) -> Result<Encoder> {
        Encoder::start(path, settings, Some(like))
    }

    fn start(path: &Path, settings: &Settings, like: Option<&Frame>) -> Result<Encoder> {
        ff::init();
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".openvids-tmp");
        let temp = path.with_file_name(name);
        let format = match settings.container {
            Container::Mp4 => c"mp4",
            Container::Mov => c"mov",
            Container::Mkv => c"matroska",
            Container::Webm => c"webm",
            Container::M4a => c"ipod",
            Container::Mp3 => c"mp3",
            Container::Wav => c"wav",
            Container::Flac => c"flac",
        };
        unsafe {
            let mut ctx = ptr::null_mut();
            let file = c_path(&temp)?;
            check(sys::avformat_alloc_output_context2(&mut ctx, ptr::null(), format.as_ptr(), file.as_ptr()))?;
            let output = Output(ctx);
            let global = (*(*ctx).oformat).flags & (sys::AVFMT_GLOBALHEADER as c_int) != 0;
            let mut video = None;
            if let Some(v) = &settings.video {
                let codec = open_video(v, global, like)?;
                let stream = add_stream(ctx, &codec)?;
                video = Some((Track { codec, stream, next: 0 }, v.clone()));
            }
            let mut audio = None;
            if let Some(a) = settings.audio {
                audio = Some(open_audio(ctx, a, global)?);
            }
            check(sys::avio_open(&mut (*ctx).pb, file.as_ptr(), sys::AVIO_FLAG_WRITE as c_int)).map_err(
                |e| match e {
                    MediaError::Codec(_) => MediaError::Write,
                    e => e,
                },
            )?;
            let mut enc =
                Encoder { output, video, audio, packet: Packet::new()?, path: path.into(), temp, done: false };
            let mut opts = ptr::null_mut();
            if matches!(settings.container, Container::Mp4 | Container::Mov | Container::M4a) {
                // L'index au début : la lecture commence sans attendre la fin du téléchargement.
                sys::av_dict_set(&mut opts, c"movflags".as_ptr(), c"+faststart".as_ptr(), 0);
            }
            let code = sys::avformat_write_header(enc.output.0, &mut opts);
            sys::av_dict_free(&mut opts);
            enc.checked(code)?;
            Ok(enc)
        }
    }

    /// Une erreur d'écriture se cache parfois dans le fichier plutôt que dans le code rendu.
    fn checked(&mut self, code: c_int) -> Result<()> {
        unsafe {
            let pb = (*self.output.0).pb;
            if !pb.is_null() && (*pb).error < 0 {
                return Err(match ff::err((*pb).error) {
                    MediaError::Codec(_) => MediaError::Write,
                    e => e,
                });
            }
        }
        check(code).map(|_| ())
    }

    pub fn video(&mut self, p: Planes<'_>) -> Result<()> {
        let Some((track, s)) = &mut self.video else { return Ok(()) };
        unsafe {
            let f = blank(&track.codec)?;
            fill(&f, s, p)?;
            (*f.0).pts = track.next;
            track.next += 1;
            let code = sys::avcodec_send_frame(track.codec.0, f.0);
            self.checked(code)?;
        }
        self.drain(true)
    }

    /// Une image déjà au format de l'encodeur, à sa date.
    pub(crate) fn raw(&mut self, f: RawFrame, at: i64) -> Result<()> {
        let Some((track, _)) = &mut self.video else { return Ok(()) };
        unsafe {
            (*f.0).pts = at;
            let code = sys::avcodec_send_frame(track.codec.0, f.0);
            self.checked(code)?;
        }
        self.drain(true)
    }

    /// Son en stéréo entrelacée, à la fréquence demandée.
    pub fn audio(&mut self, samples: &[f32]) -> Result<()> {
        let Some(a) = &mut self.audio else { return Ok(()) };
        a.pending.extend_from_slice(samples);
        let size = a.size;
        while self.audio.as_ref().is_some_and(|a| a.pending.len() >= size * 2) {
            self.send_audio(size)?;
        }
        Ok(())
    }

    fn send_audio(&mut self, n: usize) -> Result<()> {
        let Some(a) = &mut self.audio else { return Ok(()) };
        unsafe {
            let c = a.track.codec.0;
            let f = RawFrame::new()?;
            (*f.0).format = (*c).sample_fmt as c_int;
            (*f.0).nb_samples = n as c_int;
            (*f.0).sample_rate = (*c).sample_rate;
            check(sys::av_channel_layout_copy(&mut (*f.0).ch_layout, &(*c).ch_layout))?;
            check(sys::av_frame_get_buffer(f.0, 0))?;
            let src = [a.pending.as_ptr() as *const u8];
            check(sys::swr_convert(a.swr.0, (*f.0).extended_data, n as c_int, src.as_ptr(), n as c_int))?;
            (*f.0).pts = a.track.next;
            a.track.next += n as i64;
            a.pending.drain(..(n * 2).min(a.pending.len()));
            let code = sys::avcodec_send_frame(c, f.0);
            self.checked(code)?;
        }
        self.drain(false)
    }

    /// Écrit ce que l'encodeur a de prêt.
    fn drain(&mut self, video: bool) -> Result<()> {
        loop {
            let track = if video { self.video.as_ref().map(|v| &v.0) } else { self.audio.as_ref().map(|a| &a.track) };
            let Some(track) = track else { return Ok(()) };
            unsafe {
                let code = sys::avcodec_receive_packet(track.codec.0, self.packet.0);
                if code == EAGAIN || code == sys::AVERROR_EOF {
                    return Ok(());
                }
                check(code)?;
                let Some(&stream) =
                    std::slice::from_raw_parts((*self.output.0).streams, (*self.output.0).nb_streams as usize)
                        .get(track.stream as usize)
                else {
                    return Err(MediaError::Write);
                };
                (*self.packet.0).stream_index = track.stream;
                if video && (*self.packet.0).duration == 0 {
                    (*self.packet.0).duration = 1;
                }
                sys::av_packet_rescale_ts(self.packet.0, (*track.codec.0).time_base, (*stream).time_base);
                let code = sys::av_interleaved_write_frame(self.output.0, self.packet.0);
                self.checked(code)?;
            }
        }
    }

    pub fn finish(mut self) -> Result<PathBuf> {
        if let Some((t, _)) = &self.video {
            check(unsafe { sys::avcodec_send_frame(t.codec.0, ptr::null()) })?;
            self.drain(true)?;
        }
        if self.audio.is_some() {
            let left = self.audio.as_ref().map_or(0, |a| a.pending.len() / 2);
            if left > 0 {
                let small = self.audio.as_ref().is_some_and(|a| unsafe {
                    (*(*a.track.codec.0).codec).capabilities
                        & (sys::AV_CODEC_CAP_SMALL_LAST_FRAME | sys::AV_CODEC_CAP_VARIABLE_FRAME_SIZE) as c_int
                        != 0
                });
                if let (false, Some(a)) = (small, &mut self.audio) {
                    a.pending.resize(a.size * 2, 0.0);
                }
                let n = self.audio.as_ref().map_or(0, |a| a.pending.len() / 2);
                self.send_audio(n)?;
            }
            if let Some(a) = &self.audio {
                check(unsafe { sys::avcodec_send_frame(a.track.codec.0, ptr::null()) })?;
            }
            self.drain(false)?;
        }
        unsafe {
            let code = sys::av_write_trailer(self.output.0);
            self.checked(code)?;
            let code = sys::avio_closep(&mut (*self.output.0).pb);
            check(code)?;
        }
        std::fs::rename(&self.temp, &self.path).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => MediaError::Denied,
            _ => MediaError::Write,
        })?;
        self.done = true;
        Ok(self.path.clone())
    }
}

impl Drop for Encoder {
    /// Export arrêté ou en échec : il ne reste rien derrière.
    fn drop(&mut self) {
        if !self.done {
            unsafe {
                if !(*self.output.0).pb.is_null() {
                    sys::avio_closep(&mut (*self.output.0).pb);
                }
            }
            let _ = std::fs::remove_file(&self.temp);
        }
    }
}

unsafe fn add_stream(ctx: *mut sys::AVFormatContext, codec: &Codec) -> Result<c_int> {
    unsafe {
        let s = sys::avformat_new_stream(ctx, ptr::null());
        if s.is_null() {
            return Err(MediaError::Memory);
        }
        check(sys::avcodec_parameters_from_context((*s).codecpar, codec.0))?;
        (*s).time_base = (*codec.0).time_base;
        (*s).avg_frame_rate = (*codec.0).framerate;
        Ok((*s).index)
    }
}

unsafe fn open_audio(ctx: *mut sys::AVFormatContext, s: AudioSettings, global: bool) -> Result<Audio> {
    use sys::AVSampleFormat::*;
    let (name, format) = match s.codec {
        AudioCodec::Aac => (c"aac", AV_SAMPLE_FMT_FLTP),
        AudioCodec::Opus => (c"libopus", AV_SAMPLE_FMT_FLT),
        AudioCodec::Mp3 => (c"libmp3lame", AV_SAMPLE_FMT_FLTP),
        AudioCodec::Flac => (c"flac", AV_SAMPLE_FMT_S32),
        AudioCodec::Pcm16 => (c"pcm_s16le", AV_SAMPLE_FMT_S16),
        AudioCodec::Pcm24 => (c"pcm_s24le", AV_SAMPLE_FMT_S32),
    };
    unsafe {
        let enc = sys::avcodec_find_encoder_by_name(name.as_ptr());
        if enc.is_null() {
            return Err(MediaError::NoEncoder);
        }
        let codec = Codec(sys::avcodec_alloc_context3(enc));
        if codec.0.is_null() {
            return Err(MediaError::Memory);
        }
        let c = &mut *codec.0;
        c.sample_rate = s.rate as c_int;
        c.sample_fmt = format;
        c.time_base = sys::AVRational { num: 1, den: s.rate as c_int };
        sys::av_channel_layout_default(&mut c.ch_layout, 2);
        if matches!(s.codec, AudioCodec::Aac | AudioCodec::Opus | AudioCodec::Mp3) {
            c.bit_rate = i64::from(s.kbps.clamp(32, 510)) * 1000;
        }
        if s.codec == AudioCodec::Flac {
            c.bits_per_raw_sample = 24;
        }
        if global {
            c.flags |= sys::AV_CODEC_FLAG_GLOBAL_HEADER as c_int;
        }
        check(sys::avcodec_open2(codec.0, enc, ptr::null_mut()))?;
        let stream = add_stream(ctx, &codec)?;
        let mut swr = Swr(ptr::null_mut());
        check(sys::swr_alloc_set_opts2(
            &mut swr.0,
            &(*codec.0).ch_layout,
            format,
            s.rate as c_int,
            &(*codec.0).ch_layout,
            AV_SAMPLE_FMT_FLT,
            s.rate as c_int,
            0,
            ptr::null_mut(),
        ))?;
        check(sys::swr_init(swr.0))?;
        let size = if (*codec.0).frame_size > 0 { (*codec.0).frame_size as usize } else { 1024 };
        Ok(Audio { track: Track { codec, stream, next: 0 }, swr, pending: Vec::new(), size })
    }
}

/// Recopie les plans dans l'image de l'encodeur, en séparant les couleurs s'il les veut séparées.
unsafe fn fill(f: &RawFrame, s: &VideoSettings, p: Planes<'_>) -> Result<()> {
    let (w, h) = (s.width as usize, s.height as usize);
    let (half, deep) = s.codec.layout();
    let size = if deep { 2 } else { 1 };
    let (cw, ch) = (w / 2, if half { h / 2 } else { h });
    if p.y.len() < p.y_stride * (h - 1) + w * size || p.uv.len() < p.uv_stride * (ch - 1) + cw * 2 * size {
        return Err(MediaError::Write);
    }
    unsafe {
        let frame = &*f.0;
        let row = |plane: usize, y: usize, len: usize| -> &mut [u8] {
            let (Some(&d), Some(&l)) = (frame.data.get(plane), frame.linesize.get(plane)) else { return &mut [] };
            std::slice::from_raw_parts_mut(d.add(y * l as usize), len)
        };
        for y in 0..h {
            if let Some(src) = p.y.get(y * p.y_stride..y * p.y_stride + w * size) {
                row(0, y, w * size).copy_from_slice(src);
            }
        }
        for y in 0..ch {
            let Some(src) = p.uv.get(y * p.uv_stride..y * p.uv_stride + cw * 2 * size) else { continue };
            if s.hardware.is_some() {
                row(1, y, cw * 2).copy_from_slice(src);
                continue;
            }
            let (u, v) = (row(1, y, cw * size), row(2, y, cw * size));
            for ((px, u), v) in src.chunks_exact(size * 2).zip(u.chunks_exact_mut(size)).zip(v.chunks_exact_mut(size)) {
                let (a, b) = px.split_at(size);
                u.copy_from_slice(a);
                v.copy_from_slice(b);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_driver_is_left_behind() {
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
        let since = std::time::Instant::now();
        assert_eq!(within(Duration::from_millis(50), || std::thread::sleep(Duration::from_secs(60))), None);
        assert_eq!(within(Duration::from_secs(5), || panic!("pilote")), None::<()>);
        assert!(since.elapsed() < Duration::from_secs(5));
    }
}
