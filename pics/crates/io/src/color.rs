//! Couleurs : tout ce qui s'ouvre est converti en sRGB, l'espace dans lequel Pics travaille et exporte. Sans cela, une
//! photo d'iPhone (Display P3) ou d'appareil réglé en Adobe RGB s'ouvre terne.

use std::sync::OnceLock;

use image::{DynamicImage, RgbaImage};
use moxcms::{
    CicpColorPrimaries, CicpProfile, ColorProfile, DataColorSpace, Layout, MatrixCoefficients, RenderingIntent,
    TransferCharacteristics, TransformExecutor, TransformOptions,
};
use rayon::prelude::*;

/// Comment lire les nombres d'une image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorSource {
    Srgb,
    /// Profil ICC fourni avec l'image.
    Icc(Vec<u8>),
    /// Codes de la norme H.273, comme dans les vidéos.
    Coded {
        primaries: u16,
        transfer: u16,
    },
}

const PQ: u16 = 16;
const HLG: u16 = 18;
/// Pixels convertis d'un coup par un thread.
const CHUNK: usize = 1 << 16;

fn options() -> TransformOptions {
    TransformOptions { rendering_intent: RenderingIntent::RelativeColorimetric, ..TransformOptions::default() }
}

/// Le profil sRGB à joindre aux exports.
pub fn srgb_profile() -> Option<Vec<u8>> {
    static PROFILE: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    PROFILE.get_or_init(|| ColorProfile::new_srgb().encode().ok()).clone()
}

/// Un profil abîmé ou inconnu laisse les couleurs telles quelles : mieux vaut une image un peu terne que pas d'image.
pub fn to_srgb(img: DynamicImage, source: &ColorSource) -> RgbaImage {
    let profile = match source {
        ColorSource::Srgb => None,
        ColorSource::Icc(bytes) => ColorProfile::new_from_slice(bytes).ok(),
        ColorSource::Coded { primaries, transfer: transfer @ (PQ | HLG) } => {
            return tone_map(img, *primaries, *transfer);
        }
        ColorSource::Coded { primaries, .. } => coded_profile(*primaries),
    };
    let Some(profile) = profile else { return img.into_rgba8() };
    let gray = matches!(
        img,
        DynamicImage::ImageLuma8(_)
            | DynamicImage::ImageLumaA8(_)
            | DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
    );
    match profile.color_space {
        DataColorSpace::Rgb => from_rgb(img, &profile),
        DataColorSpace::Gray if gray => from_gray(img, &profile),
        // CMJN : le décodeur JPEG a déjà fait la conversion en RVB, le profil ne décrit plus ces nombres.
        _ => img.into_rgba8(),
    }
}

fn from_rgb(img: DynamicImage, profile: &ColorProfile) -> RgbaImage {
    let srgb = ColorProfile::new_srgb();
    let deep = matches!(
        img,
        DynamicImage::ImageRgb16(_)
            | DynamicImage::ImageRgba16(_)
            | DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
    );
    let Ok(t8) = profile.create_transform_8bit(Layout::Rgba, &srgb, Layout::Rgba, options()) else {
        return img.into_rgba8();
    };
    // Déjà du sRGB, au bruit d'arrondi près : on garde les pixels exacts, et on gagne du temps.
    if changes_nothing(&*t8) {
        return img.into_rgba8();
    }
    if deep {
        if let Ok(t16) = profile.create_transform_16bit(Layout::Rgba, &srgb, Layout::Rgba, options()) {
            let mut deep = img.into_rgba16();
            convert(&*t16, &mut deep);
            return DynamicImage::ImageRgba16(deep).into_rgba8();
        }
    }
    let mut rgba = img.into_rgba8();
    convert(&*t8, &mut rgba);
    rgba
}

fn from_gray(img: DynamicImage, profile: &ColorProfile) -> RgbaImage {
    let srgb = ColorProfile::new_srgb();
    let Ok(t) = profile.create_transform_16bit(Layout::Gray, &srgb, Layout::Rgb, options()) else {
        return img.into_rgba8();
    };
    // Une seule courbe pour tous les pixels : on la calcule une fois.
    let levels: Vec<u16> = (0..=u16::MAX).collect();
    let mut curve = vec![0; levels.len() * 3];
    if t.transform(&levels, &mut curve).is_err() {
        return img.into_rgba8();
    }
    let mut deep = img.into_rgba16();
    deep.par_chunks_mut(CHUNK * 4).for_each(|part| {
        for p in part.chunks_exact_mut(4) {
            let i = usize::from(p[0]) * 3;
            p[..3].copy_from_slice(&curve[i..i + 3]);
        }
    });
    DynamicImage::ImageRgba16(deep).into_rgba8()
}

fn convert<T: Copy + Default + Send + Sync>(t: &(dyn TransformExecutor<T> + Send + Sync), pixels: &mut [T]) {
    pixels.par_chunks_mut(CHUNK * 4).for_each_init(Vec::new, |src, part| {
        src.clear();
        src.extend_from_slice(part);
        // Les deux tampons ont la même taille, un multiple de 4 : il n'y a pas d'autre cause d'échec.
        let _ = t.transform(src, part);
    });
}

fn changes_nothing(t: &(dyn TransformExecutor<u8> + Send + Sync)) -> bool {
    let steps = || (0..=16u16).map(|v| (v * 16).min(255) as u8);
    let src: Vec<u8> =
        steps().flat_map(|r| steps().flat_map(move |g| steps().flat_map(move |b| [r, g, b, 255]))).collect();
    let mut dst = vec![0; src.len()];
    t.transform(&src, &mut dst).is_ok() && src.iter().zip(&dst).all(|(a, b)| a.abs_diff(*b) <= 2)
}

/// Les courbes de la vidéo ordinaire se lisent comme du sRGB, à l'usage de tous les navigateurs ; seules comptent les
/// primaires.
fn coded_profile(primaries: u16) -> Option<ColorProfile> {
    // 1 : celles du sRGB ; 2 : non précisé.
    if matches!(primaries, 1 | 2) {
        return None;
    }
    Some(ColorProfile::new_from_cicp(CicpProfile {
        color_primaries: CicpColorPrimaries::try_from(u8::try_from(primaries).ok()?).ok()?,
        transfer_characteristics: TransferCharacteristics::Srgb,
        matrix_coefficients: MatrixCoefficients::Identity,
        full_range: true,
    }))
}

/// Photo HDR : ses hautes lumières dépassent ce qu'une image ordinaire sait montrer. On garde les tons moyens et on
/// tasse le haut, sans changer les teintes.
fn tone_map(img: DynamicImage, primaries: u16, transfer: u16) -> RgbaImage {
    /// Blanc du papier (ITU-R BT.2408).
    const WHITE: f32 = 203.0;
    /// Lumière au-delà de laquelle tout est blanc.
    const PEAK: f32 = 1000.0 / WHITE;
    let to_709 = match primaries {
        9 => [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]],
        12 => [[1.2249, -0.2247, 0.0], [-0.0420, 1.0419, 0.0], [-0.0197, -0.0786, 1.0979]],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0f32]],
    };
    // Lumière linéaire, 1 = blanc du papier.
    let linear: Vec<f32> = (0..=u16::MAX)
        .map(|v| {
            let e = f32::from(v) / 65535.0;
            if transfer == PQ {
                let p = e.powf(1.0 / 78.84375);
                let y = ((p - 0.835_937_5).max(0.0) / (18.851_563 - 18.6875 * p)).powf(1.0 / 0.159_301_76);
                y * 10_000.0 / WHITE
            } else {
                let scene = if e <= 0.5 {
                    e * e / 3.0
                } else {
                    (((e - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.0
                };
                scene.powf(1.2) * PEAK
            }
        })
        .collect();
    let mut deep = img.into_rgba16();
    deep.par_chunks_mut(CHUNK * 4).for_each(|part| {
        for p in part.chunks_exact_mut(4) {
            let src = [0, 1, 2].map(|i| linear[usize::from(p[i])]);
            let rgb = to_709.map(|row| (row[0] * src[0] + row[1] * src[1] + row[2] * src[2]).max(0.0));
            let top = rgb[0].max(rgb[1]).max(rgb[2]);
            // Reinhard étendu, seulement au-dessus de la moitié du blanc : en dessous, rien ne change.
            let knee = 0.5;
            let shown = if top <= knee {
                top
            } else {
                let (x, max) = ((top - knee) / (1.0 - knee), (PEAK - knee) / (1.0 - knee));
                (knee + (1.0 - knee) * (x * (1.0 + x / (max * max)) / (1.0 + x))).min(1.0)
            };
            let scale = if top > 0.0 { shown / top } else { 0.0 };
            for (out, v) in p.iter_mut().zip(rgb) {
                let v = v * scale;
                let e = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                *out = (e.clamp(0.0, 1.0) * 65535.0).round() as u16;
            }
        }
    });
    DynamicImage::ImageRgba16(deep).into_rgba8()
}
