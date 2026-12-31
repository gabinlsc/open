//! Images de la vidéo de présentation, rendues par le vrai moteur : document seul, à 100 %.
//!
//! Usage : `showcase <dossier de sortie>`. Sans GPU, le moteur logiciel (lavapipe) est utilisé.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // outil de développement, pas de l'application

use std::path::{Path, PathBuf};

use openpics_app::dto::{ShapeDto, TextAlignDto, TextDto, Tool};
use openpics_app::session::{Pointer, Session};
use openpics_core::shortcuts::Keymap;
use openpics_core::{Vec2, ViewSettings};
use openpics_gpu::{FrameParams, Renderer, Theme};

struct Ctx {
    out: PathBuf,
    renderer: Renderer,
}

fn orange(s: &mut Session) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/orange.png");
    s.open_path(&path).expect("ouvrir l'illustration");
}

/// Rendu seul du document (sans interface), à la taille du canvas de la session : sert à la vidéo.
fn art(ctx: &mut Ctx, name: &str, s: &Session) {
    let state = s.render_state();
    let size = s.canvas_size();
    let frame = FrameParams {
        document: state.document.as_ref(),
        viewport: state.viewport,
        settings: state.settings,
        theme: Theme::Light,
        preview_guide: None,
        selection: state.selection.as_ref(),
        overlay: state.overlay.as_ref(),
        scale: 1.0,
    };
    let rgba = ctx.renderer.render_to_rgba8(&frame, (size.width, size.height)).expect("rendu");
    image::save_buffer(ctx.out.join(format!("{name}.png")), &rgba, size.width, size.height, image::ColorType::Rgba8)
        .unwrap();
    println!("art {name}");
}

/// Session dont le canvas a exactement la taille du document, affiché à 100 % : le rendu est le document seul.
fn art_session(w: u32, h: u32) -> Session {
    let mut s = Session::new(
        ViewSettings { show_rulers: false, show_grid: false, show_guides: false, ..ViewSettings::default() },
        Keymap::default(),
    );
    s.set_canvas(w, h);
    s
}

fn drag(s: &mut Session, a: (f64, f64), b: (f64, f64)) {
    let p = |(x, y): (f64, f64)| {
        let v = s.viewport().doc_to_screen(Vec2::new(x, y));
        Pointer { x: v.x, y: v.y, pressure: 1.0, ..Default::default() }
    };
    let (pa, pb) = (p(a), p(b));
    s.pointer_down(&pa).unwrap();
    s.pointer_move(&Pointer { x: (pa.x + pb.x) / 2.0, y: (pa.y + pb.y) / 2.0, ..pb }).unwrap();
    s.pointer_move(&pb).unwrap();
    s.pointer_up(&pb).unwrap();
}

fn shape_style(s: &mut Session, fill: Option<(&str, f32)>, stroke: Option<(&str, f32)>) {
    let id = s.snapshot().active_layer_id.unwrap();
    let dto = ShapeDto {
        fill: fill.map(|(c, o)| openpics_app::dto::ColorOpacityDto { color: c.into(), opacity: o }),
        stroke: stroke.map(|(c, w)| openpics_app::dto::StrokeDto {
            color: c.into(),
            opacity: 1.0,
            width: w,
            round_caps: true,
        }),
        even_odd: false,
        path_count: 0,
    };
    s.shape_set_style(id, &dto).unwrap();
}

fn text(s: &mut Session, at: (f64, f64), content: &str, size: f32, color: &str, bold: bool) {
    let id = s.text_add(at.0, at.1).unwrap();
    let dto = TextDto {
        text: content.into(),
        font: "Onest".into(), // police de la marque ; sans elle, le moteur prend la police par défaut
        size,
        color: color.into(),
        bold,
        italic: false,
        align: TextAlignDto::Left,
        line_height: 1.2,
        box_width: None,
        origin_x: at.0 as f32,
        origin_y: at.1 as f32,
        has_path: false,
    };
    s.text_set(id, &dto).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, out] = args.as_slice() else { panic!("usage : showcase <sortie>") };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let renderer = Renderer::new_headless().expect("rendu logiciel ou GPU");
    let mut ctx = Ctx { out, renderer };

    let mut a = art_session(1600, 1067);
    orange(&mut a);
    a.actual_size().unwrap();
    art(&mut ctx, "orange-original", &a);
    let v = a.adjustment_add("vibrance").unwrap();
    a.adjustment_set_param(v, "vibrance", 0.28).unwrap();
    let hs = a.adjustment_add("hue_saturation").unwrap();
    a.adjustment_set_param(hs, "saturation", 0.05).unwrap();
    let bc = a.adjustment_add("brightness_contrast").unwrap();
    a.adjustment_set_param(bc, "contrast", 0.1).unwrap();
    art(&mut ctx, "orange-retouche", &a);

    let mut a = art_session(1600, 1067);
    orange(&mut a);
    a.actual_size().unwrap();
    a.ai_select_subject_with(0.12, None).unwrap();
    art(&mut ctx, "orange-selection", &a);
    a.deselect().unwrap();
    a.ai_remove_background_with(0.12, None).unwrap();
    art(&mut ctx, "orange-sans-fond", &a);

    for (i, cell) in [3.0f32, 6.0, 10.0, 16.0, 24.0, 36.0].into_iter().enumerate() {
        let mut a = art_session(1600, 1067);
        orange(&mut a);
        a.actual_size().unwrap();
        a.filter_preview("crystallize", &[cell, 3.0]).unwrap();
        art(&mut ctx, &format!("cristal-{i}"), &a);
    }

    // L'affiche, construite pas à pas : chaque étape est un vrai rendu du moteur.
    let mut a = art_session(1600, 1000);
    a.new_document(Some("Affiche".into()), 1600, 1000).unwrap();
    a.actual_size().unwrap();
    a.set_tool(Tool::ShapeRect);
    drag(&mut a, (0.0, 0.0), (1600.0, 1000.0));
    shape_style(&mut a, Some(("#5e2370", 1.0)), None);
    art(&mut ctx, "affiche-0", &a);
    a.set_tool(Tool::ShapeEllipse);
    drag(&mut a, (1070.0, 110.0), (1470.0, 510.0));
    shape_style(&mut a, Some(("#ffc93c", 1.0)), None);
    drag(&mut a, (1190.0, 580.0), (1450.0, 840.0));
    shape_style(&mut a, None, Some(("#ffffff", 8.0)));
    art(&mut ctx, "affiche-1", &a);
    a.set_tool(Tool::ShapeRoundedRect);
    drag(&mut a, (120.0, 690.0), (530.0, 784.0));
    shape_style(&mut a, Some(("#ffffff", 1.0)), None);
    text(&mut a, (160.0, 708.0), "Libre et gratuit", 44.0, "#5e2370", true);
    art(&mut ctx, "affiche-2", &a);
    text(&mut a, (120.0, 250.0), "OpenPics", 190.0, "#ffffff", true);
    art(&mut ctx, "affiche-3", &a);
    text(&mut a, (126.0, 470.0), "L'éditeur d'images libre et local.", 46.0, "#ecdcf2", false);
    art(&mut ctx, "affiche-4", &a);

    println!("terminé : {}", ctx.out.display());
}
