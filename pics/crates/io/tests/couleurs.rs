//! La même mire de 8 aplats, enregistrée de plusieurs façons. Les valeurs attendues viennent de LittleCMS, et les
//! fichiers HEIC ont été écrits par libheif : deux programmes indépendants de Pics.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use openpics_io::{ExportOptions, Format, decode_image, encode, export, open, read_image};

type Rgb = [u8; 3];

const PLAIN: [Rgb; 8] = [
    [230, 60, 50],
    [40, 200, 70],
    [50, 70, 220],
    [250, 210, 40],
    [128, 128, 128],
    [20, 20, 20],
    [240, 240, 240],
    [200, 120, 160],
];
const FROM_P3: [Rgb; 8] = [
    [250, 31, 34],
    [0, 204, 40],
    [44, 71, 229],
    [255, 208, 0],
    [128, 128, 128],
    [20, 20, 20],
    [240, 240, 240],
    [213, 115, 162],
];
const FROM_ADOBE: [Rgb; 8] = [
    [255, 57, 46],
    [0, 201, 53],
    [34, 68, 225],
    [255, 211, 0],
    [129, 129, 129],
    [12, 12, 12],
    [240, 240, 241],
    [224, 121, 163],
];

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fichiers").join(name)
}

/// Couleur au centre de chaque aplat.
fn patches(path: &Path) -> Vec<Rgb> {
    let px = read_image(path).unwrap();
    assert_eq!((px.width(), px.height()), (128, 64), "{}", path.display());
    (0..8)
        .map(|k| {
            let [r, g, b, a] = px.get_pixel(k % 4 * 32 + 16, k / 4 * 32 + 16);
            assert_eq!(a, 255);
            [r, g, b]
        })
        .collect()
}

fn close(got: &[Rgb], want: &[Rgb], tolerance: u8, what: &str) {
    for (g, w) in got.iter().zip(want) {
        assert!(g.iter().zip(w).all(|(a, b)| a.abs_diff(*b) <= tolerance), "{what} : {g:?} au lieu de {w:?}");
    }
}

#[test]
fn wide_gamut_photos_keep_their_colours() {
    close(&patches(&file("mire-p3.png")), &FROM_P3, 2, "Display P3");
    close(&patches(&file("mire-adobe.jpg")), &FROM_ADOBE, 4, "Adobe RGB");
    let gray = [129, 155, 100, 213, 146, 26, 243, 165].map(|v| [v; 3]);
    close(&patches(&file("mire-gris.png")), &gray, 1, "gris");
}

#[test]
fn iphone_photos_open_with_their_colours() {
    close(&patches(&file("mire-p3.heic")), &FROM_P3, 5, "HEIC");
    close(&patches(&file("mire-10bits.heic")), &FROM_P3, 5, "HEIC 10 bits");
}

#[test]
fn a_portrait_photo_opens_upright() {
    let px = read_image(&file("mire-debout.heic")).unwrap();
    assert_eq!((px.width(), px.height()), (64, 128));
    // Tournée d'un quart de tour vers la droite : le premier aplat passe en haut à droite.
    let [r, g, b, _] = px.get_pixel(48, 16);
    close(&[[r, g, b]], &FROM_P3[..1], 5, "coin");
}

#[test]
fn an_hdr_photo_is_brought_back_to_a_normal_screen() {
    let p = patches(&file("mire-hdr.heic"));
    let spread = |c: Rgb| c.iter().max().unwrap() - c.iter().min().unwrap();
    assert!(spread(p[4]) <= 3 && spread(p[5]) <= 3 && spread(p[6]) <= 3, "les gris restent gris : {p:?}");
    assert!(p[5][0] < 20 && (150..210).contains(&p[4][0]) && p[6][0] > 245, "{p:?}");
    assert!(p[0][0] > 200 && p[0][0] > p[0][1] + 60, "le rouge reste rouge : {p:?}");
}

#[test]
fn the_content_decides_not_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let renamed = dir.path().join("IMG_0001.jpg");
    std::fs::copy(file("mire-p3.heic"), &renamed).unwrap();
    close(&patches(&renamed), &FROM_P3, 5, "HEIC nommé .jpg");
    let doc = open(&file("mire-p3.heic"), openpics_core::DocId(1)).unwrap();
    assert_eq!((doc.name.as_str(), doc.path.is_none()), ("mire-p3", true));
}

#[test]
fn a_damaged_heic_is_refused_calmly() {
    let bytes = std::fs::read(file("mire-p3.heic")).unwrap();
    for n in (12..bytes.len()).step_by(7) {
        let _ = decode_image(&bytes[..n]);
        let mut wrong = bytes.clone();
        wrong[n] ^= 0xFF;
        let _ = decode_image(&wrong);
    }
    let err = decode_image(&bytes[..300]).unwrap_err().to_string();
    assert!(err.starts_with("cette image est abîmée"), "{err}");
}

#[test]
fn ordinary_images_are_untouched_and_exports_say_srgb() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc =
        openpics_core::Document::new(openpics_core::DocId(1), "m", openpics_core::Size::new(128, 64)).unwrap();
    for y in 0..64 {
        for x in 0..128 {
            let [r, g, b] = PLAIN[(y / 32 * 4 + x / 32) as usize];
            doc.layers[0].pixels.put_pixel(x, y, [r, g, b, 255]);
        }
    }
    for ext in ["png", "webp", "jpg"] {
        let p = dir.path().join(format!("a.{ext}"));
        export(&doc, &p, &ExportOptions { jpeg_quality: 100, ..ExportOptions::default() }).unwrap();
        // Rouvert avec son profil sRGB, le fichier rend exactement les mêmes couleurs.
        close(&patches(&p), &PLAIN, if ext == "jpg" { 2 } else { 0 }, ext);
    }
    let jpeg = encode(&doc, Format::Jpeg, &ExportOptions::default()).unwrap();
    assert!(jpeg.windows(11).any(|w| w == b"ICC_PROFILE"));
    assert!(encode(&doc, Format::Heic, &ExportOptions::default()).is_err());
}
