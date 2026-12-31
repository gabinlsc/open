//! Photos d'iPhone (HEIC) : lecture, sans rien demander à Windows, qui fait payer ce format sur certains PC.
//!
//! `zune-heic` rend les mêmes pixels que libheif, la référence, mais seulement en 8 bits. `heic-decoder` prend le relais
//! pour le 10 bits (certains Samsung, Sony, Canon).

use image::{DynamicImage, ImageBuffer, RgbImage, RgbaImage};
use openpics_core::tile::MAX_DIMENSION;
use zune_heic::HeifDecoder;
use zune_heic::zune_core::bytestream::ZCursor;
use zune_heic::zune_core::options::DecoderOptions;

use crate::color::ColorSource;
use crate::error::IoError;

/// Au-delà, on refuse avant de réserver la mémoire. Les plus grands capteurs de téléphone font 200 Mpx.
const MAX_PIXELS: usize = 1 << 28;

/// Reconnaît un HEIC à ses 12 premiers octets.
pub fn is_heic(head: &[u8; 12]) -> bool {
    &head[4..8] == b"ftyp"
        && matches!(&head[8..12], b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1")
}

/// L'orientation est déjà appliquée : elle fait partie du format.
pub fn decode(bytes: &[u8]) -> Result<(DynamicImage, ColorSource), IoError> {
    let meta = heic_decoder::read_metadata(bytes).ok();
    let mut source = match meta {
        Some(m) if m.icc_profile.is_some() => ColorSource::Icc(m.icc_profile.unwrap_or_default()),
        Some(m) => m.color_info.map_or(ColorSource::Srgb, |c| coded(&c)),
        None => ColorSource::Srgb,
    };
    if let Ok(info) = heic_decoder::probe(bytes) {
        check_size(info.width, info.height)?;
        if info.bit_depth_luma > 8 || info.bit_depth_chroma > 8 {
            let image = heic_decoder::decode(bytes).map_err(unreadable)?;
            if let (ColorSource::Srgb, Some(c)) = (&source, image.color_info) {
                source = coded(&c);
            }
            let rgba = image.to_rgba16().map_err(unreadable)?;
            let (w, h) = check_size(rgba.width, rgba.height)?;
            let buffer = ImageBuffer::from_raw(w, h, rgba.data).ok_or(IoError::Unreadable)?;
            return Ok((DynamicImage::ImageRgba16(buffer), source));
        }
    }
    let options =
        DecoderOptions::default().set_max_width(MAX_DIMENSION as usize).set_max_height(MAX_DIMENSION as usize);
    let mut decoder = HeifDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().map_err(unreadable)?;
    let (w, h) = decoder.width().zip(decoder.height()).ok_or(IoError::Unreadable)?;
    let (w, h) = check_size(w, h)?;
    let pixels = decoder.decode().map_err(unreadable)?;
    let channels = decoder.colorspace().map_or(0, |c| c.num_components());
    let image = match channels {
        1 => image::GrayImage::from_raw(w, h, pixels).map(DynamicImage::ImageLuma8),
        2 => image::GrayAlphaImage::from_raw(w, h, pixels).map(DynamicImage::ImageLumaA8),
        3 => RgbImage::from_raw(w, h, pixels).map(DynamicImage::ImageRgb8),
        4 => RgbaImage::from_raw(w, h, pixels).map(DynamicImage::ImageRgba8),
        _ => None,
    };
    Ok((image.ok_or(IoError::Unreadable)?, source))
}

fn coded(c: &heic_decoder::ColorInfo) -> ColorSource {
    ColorSource::Coded { primaries: c.color_primaries, transfer: c.transfer_characteristics }
}

fn unreadable<E>(_: E) -> IoError {
    IoError::Unreadable
}

fn check_size(w: usize, h: usize) -> Result<(u32, u32), IoError> {
    let side = |v: usize| u32::try_from(v).ok().filter(|v| *v <= MAX_DIMENSION).ok_or(IoError::TooLarge);
    if w.saturating_mul(h) > MAX_PIXELS {
        return Err(IoError::TooLarge);
    }
    Ok((side(w)?, side(h)?))
}
