//! Enveloppes sûres autour des objets de FFmpeg : chacun se libère tout seul, une seule fois.

use std::ffi::{CStr, CString, c_int};
use std::path::Path;
use std::ptr;
use std::sync::Once;

use ffmpeg_sys_next as sys;
use openvids_core::{ColorSpace, Time};

use crate::{MediaError, Result};

/// FFmpeg écrit sur la sortie d'erreur par défaut : on ne garde que les vraies erreurs, en développement.
pub(crate) fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        sys::av_log_set_level(if std::env::var_os("VIDS_FFMPEG_LOG").is_some() {
            sys::AV_LOG_VERBOSE
        } else {
            sys::AV_LOG_QUIET
        });
    });
}

/// Versions liées et licence, pour la fenêtre « À propos ».
pub fn versions() -> String {
    unsafe {
        let v = CStr::from_ptr(sys::av_version_info()).to_string_lossy();
        let l = CStr::from_ptr(sys::avcodec_license()).to_string_lossy();
        format!("FFmpeg {v}, {l}")
    }
}

pub(crate) const EAGAIN: c_int = -libc::EAGAIN;
pub(crate) const ENOMEM: c_int = -libc::ENOMEM;

pub(crate) fn err(code: c_int) -> MediaError {
    if code == -libc::ENOSPC {
        return MediaError::DiskFull;
    }
    if code == -libc::EACCES || code == -libc::EPERM || code == -libc::EROFS {
        return MediaError::Denied;
    }
    if code == -libc::ENOMEM {
        return MediaError::Memory;
    }
    if code == sys::AVERROR_INVALIDDATA {
        return MediaError::Damaged;
    }
    let mut buf = [0 as std::ffi::c_char; 128];
    let text = unsafe {
        sys::av_strerror(code, buf.as_mut_ptr(), buf.len());
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    };
    MediaError::Codec(text)
}

pub(crate) fn check(code: c_int) -> Result<c_int> {
    if code < 0 { Err(err(code)) } else { Ok(code) }
}

pub(crate) fn c_path(path: &Path) -> Result<CString> {
    let text = path.to_str().ok_or_else(|| MediaError::Missing(path.into()))?;
    // `file:` empêche FFmpeg de prendre un nom comme « concat:… » pour un protocole.
    CString::new(format!("file:{text}")).map_err(|_| MediaError::Missing(path.into()))
}

/// Date en base de temps d'un flux → temps exact.
pub(crate) fn to_time(v: i64, tb: sys::AVRational) -> Time {
    let n = i128::from(v) * i128::from(tb.num) * i128::from(openvids_core::TICKS_PER_SECOND);
    let d = i128::from(tb.den.max(1));
    Time((2 * n + d).div_euclid(2 * d).clamp(i64::MIN.into(), i64::MAX.into()) as i64)
}

pub(crate) fn from_time(t: Time, tb: sys::AVRational) -> i64 {
    let n = i128::from(t.0) * i128::from(tb.den);
    let d = i128::from(tb.num.max(1)) * i128::from(openvids_core::TICKS_PER_SECOND);
    (2 * n + d).div_euclid(2 * d).clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// Fichier ouvert en lecture.
pub(crate) struct Input(pub *mut sys::AVFormatContext);
unsafe impl Send for Input {}

impl Input {
    pub fn open(path: &Path) -> Result<Input> {
        init();
        if !path.exists() {
            return Err(MediaError::Missing(path.into()));
        }
        let name = c_path(path)?;
        let mut ctx = ptr::null_mut();
        unsafe {
            check(sys::avformat_open_input(&mut ctx, name.as_ptr(), ptr::null(), ptr::null_mut())).map_err(
                |e| match e {
                    MediaError::Damaged | MediaError::Codec(_) => MediaError::Unsupported,
                    e => e,
                },
            )?;
            let input = Input(ctx);
            // Une cadence variable se mesure sur plusieurs images.
            (*ctx).fps_probe_size = 40;
            check(sys::avformat_find_stream_info(ctx, ptr::null_mut()))?;
            Ok(input)
        }
    }

    pub fn streams(&self) -> &[*mut sys::AVStream] {
        unsafe {
            let n = (*self.0).nb_streams as usize;
            if n == 0 { &[] } else { std::slice::from_raw_parts((*self.0).streams, n) }
        }
    }

    /// Meilleur flux de ce type. Une pochette d'album n'est pas une vidéo.
    pub fn best(&self, kind: sys::AVMediaType) -> Option<*mut sys::AVStream> {
        unsafe {
            let i = sys::av_find_best_stream(self.0, kind, -1, -1, ptr::null_mut(), 0);
            let s = *self.streams().get(usize::try_from(i).ok()?)?;
            let picture = (*s).disposition & (sys::AV_DISPOSITION_ATTACHED_PIC as c_int) != 0;
            (!picture).then_some(s)
        }
    }

    /// Début du fichier : le zéro du média, commun à l'image et au son.
    pub fn start(&self) -> Time {
        let s = unsafe { (*self.0).start_time };
        if s == sys::AV_NOPTS_VALUE { Time::ZERO } else { to_time(s, sys::AVRational { num: 1, den: 1_000_000 }) }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe { sys::avformat_close_input(&mut self.0) }
    }
}

pub(crate) struct Codec(pub *mut sys::AVCodecContext);
unsafe impl Send for Codec {}
impl Drop for Codec {
    fn drop(&mut self) {
        unsafe { sys::avcodec_free_context(&mut self.0) }
    }
}

pub(crate) struct Packet(pub *mut sys::AVPacket);
unsafe impl Send for Packet {}
impl Packet {
    pub fn new() -> Result<Packet> {
        let p = unsafe { sys::av_packet_alloc() };
        if p.is_null() { Err(MediaError::Memory) } else { Ok(Packet(p)) }
    }
    pub fn clear(&mut self) {
        unsafe { sys::av_packet_unref(self.0) }
    }
}
impl Drop for Packet {
    fn drop(&mut self) {
        unsafe { sys::av_packet_free(&mut self.0) }
    }
}

pub(crate) struct RawFrame(pub *mut sys::AVFrame);
// Une image décodée n'est plus modifiée : on la partage entre fils sans la recopier.
unsafe impl Send for RawFrame {}
unsafe impl Sync for RawFrame {}
impl RawFrame {
    pub fn new() -> Result<RawFrame> {
        let p = unsafe { sys::av_frame_alloc() };
        if p.is_null() { Err(MediaError::Memory) } else { Ok(RawFrame(p)) }
    }
}
impl Drop for RawFrame {
    fn drop(&mut self) {
        unsafe { sys::av_frame_free(&mut self.0) }
    }
}

/// Rangement des pixels, tel que la carte graphique le lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pixels {
    /// Trois plans, 8 bits. `(décalage horizontal, vertical)` de la couleur : (1, 1) pour du 4:2:0.
    Planar8 { cx: u8, cy: u8 },
    /// Trois plans, 16 bits petit-boutistes ; `bits` utiles, rangés en bas.
    Planar16 { cx: u8, cy: u8, bits: u8 },
    /// Un plan de lumière, un plan de couleur entrelacé.
    Nv12,
    /// Comme NV12, 10 bits rangés en haut de 16.
    P010,
    /// Un seul plan RVBA 8 bits, transparence non prémultipliée.
    Rgba8,
    /// Un seul plan RVBA 16 bits.
    Rgba16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Matrix {
    Bt601,
    Bt709,
    Bt2020,
    /// Déjà en RVB.
    Rgb,
}

pub struct Plane<'a> {
    pub data: &'a [u8],
    pub stride: u32,
    /// En pixels du plan.
    pub width: u32,
    pub height: u32,
}

/// Une image décodée. Les octets restent ceux du décodeur : rien n'est recopié avant la carte graphique.
pub struct Frame {
    raw: RawFrame,
    pub t: Time,
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
    pub matrix: Matrix,
    /// Niveaux de 0 à 255 au lieu de 16 à 235.
    pub full: bool,
    pub color: ColorSpace,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({}×{} {:?} à {:?})", self.width, self.height, self.pixels, self.t)
    }
}

impl Frame {
    /// Prend possession d'une image dont le format est déjà l'un de ceux de `Pixels`.
    pub(crate) unsafe fn adopt(raw: RawFrame, t: Time) -> Option<Frame> {
        let f = unsafe { &*raw.0 };
        let pixels = layout(f.format)?;
        let (width, height) = (u32::try_from(f.width).ok()?, u32::try_from(f.height).ok()?);
        let color = color_of(f.color_primaries, f.color_trc, f.colorspace, height);
        let matrix = match pixels {
            Pixels::Rgba8 | Pixels::Rgba16 => Matrix::Rgb,
            _ => match f.colorspace {
                sys::AVColorSpace::AVCOL_SPC_BT709 => Matrix::Bt709,
                sys::AVColorSpace::AVCOL_SPC_BT470BG | sys::AVColorSpace::AVCOL_SPC_SMPTE170M => Matrix::Bt601,
                sys::AVColorSpace::AVCOL_SPC_BT2020_NCL | sys::AVColorSpace::AVCOL_SPC_BT2020_CL => Matrix::Bt2020,
                // Rien d'écrit : la convention est de se fier à la taille.
                _ if height >= 720 || width >= 1280 => Matrix::Bt709,
                _ => Matrix::Bt601,
            },
        };
        let full = f.color_range == sys::AVColorRange::AVCOL_RANGE_JPEG || old_full(f.format);
        // Une hauteur négative de ligne (image à l'envers) n'est jamais produite par nos décodeurs.
        if f.linesize.first().is_none_or(|&l| l <= 0) {
            return None;
        }
        Some(Frame { raw, t, width, height, pixels, matrix, full, color })
    }

    pub(crate) fn raw(&self) -> &RawFrame {
        &self.raw
    }

    pub fn planes(&self) -> Vec<Plane<'_>> {
        let (w, h) = (self.width, self.height);
        let shape: Vec<(u32, u32, u32)> = match self.pixels {
            Pixels::Planar8 { cx, cy } => {
                let c = (w.div_ceil(1 << cx), h.div_ceil(1 << cy), 1);
                vec![(w, h, 1), c, c]
            }
            Pixels::Planar16 { cx, cy, .. } => {
                let c = (w.div_ceil(1 << cx), h.div_ceil(1 << cy), 2);
                vec![(w, h, 2), c, c]
            }
            Pixels::Nv12 => vec![(w, h, 1), (w.div_ceil(2), h.div_ceil(2), 2)],
            Pixels::P010 => vec![(w, h, 2), (w.div_ceil(2), h.div_ceil(2), 4)],
            Pixels::Rgba8 => vec![(w, h, 4)],
            Pixels::Rgba16 => vec![(w, h, 8)],
        };
        let f = unsafe { &*self.raw.0 };
        shape
            .iter()
            .zip(f.data.iter().zip(&f.linesize))
            .filter(|(_, (p, l))| !p.is_null() && **l > 0)
            .map(|(&(width, height, bytes), (&p, &stride))| {
                let stride = stride as u32;
                // La dernière ligne peut ne pas aller jusqu'au bout du pas.
                let len = stride as usize * (height.max(1) as usize - 1) + (width * bytes) as usize;
                Plane { data: unsafe { std::slice::from_raw_parts(p, len) }, stride, width, height }
            })
            .collect()
    }

    /// Place occupée en mémoire.
    pub fn bytes(&self) -> usize {
        self.planes().iter().map(|p| p.stride as usize * p.height as usize).sum()
    }
}

fn old_full(format: c_int) -> bool {
    use sys::AVPixelFormat::*;
    [AV_PIX_FMT_YUVJ420P, AV_PIX_FMT_YUVJ422P, AV_PIX_FMT_YUVJ444P].iter().any(|&f| f as c_int == format)
}

pub(crate) fn layout(format: c_int) -> Option<Pixels> {
    use sys::AVPixelFormat::*;
    let p8 = |cx, cy| Pixels::Planar8 { cx, cy };
    let p16 = |cx, cy, bits| Pixels::Planar16 { cx, cy, bits };
    let table = [
        (AV_PIX_FMT_YUV420P, p8(1, 1)),
        (AV_PIX_FMT_YUVJ420P, p8(1, 1)),
        (AV_PIX_FMT_YUV422P, p8(1, 0)),
        (AV_PIX_FMT_YUVJ422P, p8(1, 0)),
        (AV_PIX_FMT_YUV444P, p8(0, 0)),
        (AV_PIX_FMT_YUVJ444P, p8(0, 0)),
        (AV_PIX_FMT_YUV420P10LE, p16(1, 1, 10)),
        (AV_PIX_FMT_YUV422P10LE, p16(1, 0, 10)),
        (AV_PIX_FMT_YUV444P10LE, p16(0, 0, 10)),
        (AV_PIX_FMT_YUV420P12LE, p16(1, 1, 12)),
        (AV_PIX_FMT_YUV422P12LE, p16(1, 0, 12)),
        (AV_PIX_FMT_YUV444P12LE, p16(0, 0, 12)),
        (AV_PIX_FMT_NV12, Pixels::Nv12),
        (AV_PIX_FMT_P010LE, Pixels::P010),
        (AV_PIX_FMT_RGBA, Pixels::Rgba8),
        (AV_PIX_FMT_RGBA64LE, Pixels::Rgba16),
    ];
    table.iter().find(|(f, _)| *f as c_int == format).map(|(_, p)| *p)
}

pub(crate) fn color_of(
    primaries: sys::AVColorPrimaries,
    transfer: sys::AVColorTransferCharacteristic,
    space: sys::AVColorSpace,
    height: u32,
) -> ColorSpace {
    use sys::AVColorPrimaries::*;
    use sys::AVColorTransferCharacteristic::*;
    match transfer {
        AVCOL_TRC_ARIB_STD_B67 => return ColorSpace::Hlg,
        AVCOL_TRC_SMPTE2084 => return ColorSpace::Pq,
        _ => {}
    }
    match primaries {
        AVCOL_PRI_BT2020 => ColorSpace::Rec2020,
        AVCOL_PRI_BT470BG | AVCOL_PRI_SMPTE170M => ColorSpace::Rec601,
        AVCOL_PRI_UNSPECIFIED if space == sys::AVColorSpace::AVCOL_SPC_SMPTE170M && height < 720 => ColorSpace::Rec601,
        _ => ColorSpace::Rec709,
    }
}
