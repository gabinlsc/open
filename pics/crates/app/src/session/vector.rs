//! Texte, formes vectorielles et plume : création, édition, opérations booléennes, chemin → sélection, SVG.
//! Le modèle (texte ou chemins) est la source ; les pixels du calque en sont le rendu, recalculé à chaque édition.

use std::path::Path as FsPath;

use openpics_core::commands::{AddLayer, RemoveLayer, SetLayerContent};
use openpics_core::text::{TextAlign, TextModel};
use openpics_core::vector::{Anchor, FillRule, Path, Stroke, VectorModel};
use openpics_core::{Layer, LayerId, LayerKind, TileGrid};
use openpics_ops::vector::{BooleanOp, boolean, import_svg, render, to_selection};

use super::tools::Pointer;
use super::{Session, SessionError};
use crate::dto::{PaintOptionsDto, ShapeDto, TextAlignDto, TextDto, Tool, parse_hex};

/// En-dessous de cette taille de glissé (px d'écran), une forme n'est pas créée : c'était un simple clic.
const MIN_DRAG_PX: f64 = 3.0;

/// Tracé de la plume en cours de construction.
pub(super) struct PenState {
    anchors: Vec<Anchor>,
    /// Une ancre vient d'être posée, la souris est enfoncée : le glissé en règle les poignées.
    dragging: bool,
}

/// Partie d'un point que l'on déplace avec la Sélection directe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodePart {
    Anchor,
    In,
    Out,
}

/// Glissé en cours avec la Sélection directe : la forme est modifiée en direct, sans historique, puis une seule
/// étape est enregistrée au relâchement (l'état d'origine est gardé pour cela et pour Échap).
pub(super) struct NodeDrag {
    layer: LayerId,
    path: usize,
    anchor: usize,
    part: NodePart,
    original: (LayerKind, TileGrid),
    moved: bool,
}

/// Rayon de prise d'un point ou d'une poignée, en pixels d'écran.
const NODE_HIT_PX: f64 = 7.0;

fn add(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 + b.0, a.1 + b.1)
}

fn has_handle(h: (f64, f64)) -> bool {
    h.0.abs() > 1e-9 || h.1.abs() > 1e-9
}

impl Session {
    fn raster_for(&self, model: &VectorModel) -> Result<TileGrid, SessionError> {
        let size = self.entry()?.doc.size();
        Ok(render(model, size.width, size.height)?)
    }

    pub(super) fn insert_layer(
        &mut self,
        name: String,
        kind: LayerKind,
        pixels: TileGrid,
    ) -> Result<u64, SessionError> {
        let e = self.entry_mut()?;
        let index = e
            .active_layer
            .and_then(|a| e.doc.layers.iter().position(|l| l.id == a))
            .map_or(e.doc.layers.len(), |i| i + 1);
        let parent = index.checked_sub(1).and_then(|i| e.doc.layers.get(i)).and_then(|l| l.group);
        let id = LayerId(e.doc.alloc_id());
        let mut layer = Layer::new(id, name, pixels);
        layer.kind = kind;
        layer.group = parent;
        e.doc.execute(Box::new(AddLayer::new(index, layer)))?;
        e.active_layer = Some(id);
        Ok(id.0)
    }

    // ---- texte ----------------------------------------------------------------------------------------------------

    fn render_text(&self, model: &TextModel) -> Result<TileGrid, SessionError> {
        let size = self.entry()?.doc.size();
        openpics_ops::text::render(model, size.width, size.height).map_err(SessionError::InvalidArgument)
    }

    pub fn text_add(&mut self, x: f64, y: f64) -> Result<u64, SessionError> {
        self.text_add_with(x, y, &TextModel::default().text, self.paint_options().fg())
    }

    /// Nouveau texte centré en (x, y). Trop long pour l'image, il passe à la ligne.
    fn text_add_with(&mut self, x: f64, y: f64, text: &str, color: [u8; 3]) -> Result<u64, SessionError> {
        let doc = self.entry()?.doc.size();
        // Lisible d'emblée, quelle que soit la taille de l'image, et centré sur l'endroit cliqué.
        let size = (doc.width.min(doc.height) as f32 * 0.09).clamp(12.0, 600.0).round();
        let mut model = TextModel { text: text.to_owned(), color, size, ..TextModel::default() }.sanitized();
        let (mut w, mut h) = openpics_ops::text::block(&model);
        if w > doc.width as f32 {
            model.box_width = Some(doc.width as f32 * 0.9);
            (w, h) = openpics_ops::text::block(&model);
        }
        model.origin = (x as f32 - w / 2.0, y as f32 - h / 2.0);
        let pixels = self.render_text(&model)?;
        self.insert_layer("Texte".into(), LayerKind::Text(Box::new(model)), pixels)
    }

    /// Texte prêt à écrire au milieu de l'image. Tant que la couleur n'a pas été choisie, il prend celle, blanche ou
    /// sombre, qui se lit sur ce qu'il y a dessous.
    pub fn text_insert(&mut self, text: &str) -> Result<(), SessionError> {
        self.tool_cancel();
        let size = self.entry()?.doc.size();
        let fg = self.paint_options().fg();
        let untouched = fg == PaintOptionsDto::default().fg();
        let color = if untouched && self.middle_light()? < 0.45 { [255; 3] } else { fg };
        self.text_add_with(f64::from(size.width) / 2.0, f64::from(size.height) / 2.0, text, color)?;
        self.tool = Tool::Move;
        Ok(())
    }

    /// Lumière moyenne (0..1) du tiers central de l'image, là où un nouveau texte arrive.
    fn middle_light(&self) -> Result<f32, SessionError> {
        let small = self.doc_thumb(48)?;
        let (w, h) = (small.width(), small.height());
        let (mut sum, mut n) = (0.0, 0.0f32);
        for y in h / 3..(2 * h).div_ceil(3) {
            for x in w / 4..(3 * w).div_ceil(4) {
                let p = small.get_pixel(x, y);
                sum += (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0;
                n += 1.0;
            }
        }
        Ok(if n > 0.0 { sum / n } else { 1.0 })
    }

    /// Forme prête à déplacer, au milieu de l'image.
    pub fn shape_insert(&mut self, tool: Tool) -> Result<(), SessionError> {
        self.tool_cancel();
        let size = self.entry()?.doc.size();
        let (cx, cy) = (f64::from(size.width) / 2.0, f64::from(size.height) / 2.0);
        let r = f64::from(size.width.min(size.height)) * 0.2;
        let (name, path) = match tool {
            Tool::ShapeLine => ("Ligne", Path::line((cx - r * 1.5, cy), (cx + r * 1.5, cy))),
            Tool::ShapeEllipse => ("Ellipse", Path::ellipse(cx, cy, r, r)),
            Tool::ShapeRoundedRect => {
                ("Rectangle arrondi", Path::rounded_rect(cx - r * 1.5, cy - r, r * 3.0, r * 2.0, r * 0.5))
            }
            _ => ("Rectangle", Path::rect(cx - r * 1.5, cy - r, r * 3.0, r * 2.0)),
        };
        let mut model = self.shape_model(path);
        if self.paint_options().foreground == PaintOptionsDto::default().foreground {
            const SUN: [u8; 4] = [255, 201, 60, 255];
            model.fill = model.fill.map(|_| SUN);
            model.stroke = model.stroke.map(|s| Stroke { color: SUN, ..s });
        }
        // Un trait de trois pixels disparaît sur une grande photo.
        model.stroke = model.stroke.map(|s| Stroke { width: (r as f32 * 0.06).max(3.0), ..s });
        let model = model.sanitized();
        let pixels = self.raster_for(&model)?;
        self.insert_layer(name.to_owned(), LayerKind::Shape(Box::new(model)), pixels)?;
        self.tool = Tool::Move;
        Ok(())
    }

    /// Texte demandé et son rendu ; `None` si rien ne change.
    fn text_wanted(&self, id: u64, dto: &TextDto) -> Result<Option<(LayerKind, TileGrid)>, SessionError> {
        let current = self
            .entry()?
            .doc
            .layer(LayerId(id))?
            .text()
            .cloned()
            .ok_or_else(|| SessionError::InvalidArgument("ce calque n'est pas un calque de texte".into()))?;
        let color = parse_hex(&dto.color)
            .ok_or_else(|| SessionError::InvalidArgument(format!("couleur invalide : {}", dto.color)))?;
        let model = TextModel {
            text: dto.text.clone(),
            font: dto.font.clone(),
            size: dto.size,
            color,
            bold: dto.bold,
            italic: dto.italic,
            align: match dto.align {
                TextAlignDto::Left => TextAlign::Left,
                TextAlignDto::Center => TextAlign::Center,
                TextAlignDto::Right => TextAlign::Right,
                TextAlignDto::Justify => TextAlign::Justify,
            },
            line_height: dto.line_height,
            box_width: dto.box_width,
            origin: (dto.origin_x, dto.origin_y),
            rotation: current.rotation,
            // Le tracé du texte se règle séparément (`text_set_path`) : on le conserve.
            path: current.path.clone(),
        }
        .sanitized();
        if model == current {
            return Ok(None);
        }
        let pixels = self.render_text(&model)?;
        Ok(Some((LayerKind::Text(Box::new(model)), pixels)))
    }

    pub fn text_set(&mut self, id: u64, dto: &TextDto) -> Result<(), SessionError> {
        if let Some((kind, pixels)) = self.text_wanted(id, dto)? {
            let change = SetLayerContent::new("Texte", LayerId(id), kind, pixels);
            self.entry_mut()?.doc.execute(Box::new(change))?;
        }
        Ok(())
    }

    /// Texte en train d'être écrit ou réglé : visible tout de suite, une seule étape d'historique à la fin.
    pub fn text_preview(&mut self, id: u64, dto: &TextDto) -> Result<(), SessionError> {
        if let Some((kind, pixels)) = self.text_wanted(id, dto)? {
            self.draft(LayerId(id), "Texte".into(), |l| {
                l.kind = kind;
                l.pixels = pixels;
            })?;
        }
        Ok(())
    }

    /// Fait suivre au texte le chemin d'un calque de forme (`None` = retour au texte droit).
    pub fn text_set_path(&mut self, id: u64, from_shape: Option<u64>) -> Result<(), SessionError> {
        let mut model = self
            .entry()?
            .doc
            .layer(LayerId(id))?
            .text()
            .cloned()
            .ok_or_else(|| SessionError::InvalidArgument("ce calque n'est pas un calque de texte".into()))?;
        model.path =
            match from_shape {
                Some(s) => {
                    let shape =
                        self.entry()?.doc.layer(LayerId(s))?.shape().cloned().ok_or_else(|| {
                            SessionError::InvalidArgument("le calque choisi n'est pas une forme".into())
                        })?;
                    Some(
                        shape
                            .paths
                            .into_iter()
                            .next()
                            .ok_or_else(|| SessionError::InvalidArgument("la forme n'a pas de chemin".into()))?,
                    )
                }
                None => None,
            };
        let pixels = self.render_text(&model)?;
        self.entry_mut()?.doc.execute(Box::new(SetLayerContent::new(
            "Texte sur tracé",
            LayerId(id),
            LayerKind::Text(Box::new(model)),
            pixels,
        )))?;
        Ok(())
    }

    // ---- formes ---------------------------------------------------------------------------------------------------

    fn shape_model(&self, path: Path) -> VectorModel {
        let fg = self.paint_options().fg();
        let open = !path.closed;
        VectorModel {
            paths: vec![path],
            fill: if open { None } else { Some([fg[0], fg[1], fg[2], 255]) },
            // Un chemin ouvert n'a rien à remplir : il reçoit un contour de la couleur de premier plan.
            stroke: open.then_some(Stroke { color: [fg[0], fg[1], fg[2], 255], width: 3.0, round_caps: true }),
            fill_rule: FillRule::NonZero,
        }
    }

    fn create_shape(&mut self, name: &str, path: Path) -> Result<u64, SessionError> {
        let model = self.shape_model(path).sanitized();
        let pixels = self.raster_for(&model)?;
        self.insert_layer(name.to_owned(), LayerKind::Shape(Box::new(model)), pixels)
    }

    pub fn shape_set_style(&mut self, id: u64, dto: &ShapeDto) -> Result<(), SessionError> {
        let current = self
            .entry()?
            .doc
            .layer(LayerId(id))?
            .shape()
            .cloned()
            .ok_or_else(|| SessionError::InvalidArgument("ce calque n'est pas une forme".into()))?;
        let bad = |c: &str| SessionError::InvalidArgument(format!("couleur invalide : {c}"));
        let fill = match &dto.fill {
            Some(f) => {
                let c = parse_hex(&f.color).ok_or_else(|| bad(&f.color))?;
                Some([c[0], c[1], c[2], (f.opacity.clamp(0.0, 1.0) * 255.0).round() as u8])
            }
            None => None,
        };
        let stroke = match &dto.stroke {
            Some(s) => {
                let c = parse_hex(&s.color).ok_or_else(|| bad(&s.color))?;
                Some(Stroke {
                    color: [c[0], c[1], c[2], (s.opacity.clamp(0.0, 1.0) * 255.0).round() as u8],
                    width: s.width,
                    round_caps: s.round_caps,
                })
            }
            None => None,
        };
        let model = VectorModel {
            fill,
            stroke,
            fill_rule: if dto.even_odd { FillRule::EvenOdd } else { FillRule::NonZero },
            paths: current.paths.clone(),
        }
        .sanitized();
        if model == current {
            return Ok(());
        }
        let pixels = self.raster_for(&model)?;
        self.entry_mut()?.doc.execute(Box::new(SetLayerContent::new(
            "Style de forme",
            LayerId(id),
            LayerKind::Shape(Box::new(model)),
            pixels,
        )))?;
        Ok(())
    }

    /// Fusionne la forme `b` dans la forme `a` (le calque `b` disparaît), avec l'opération booléenne demandée.
    pub fn shape_boolean(&mut self, a: u64, b: u64, op: BooleanOp) -> Result<(), SessionError> {
        if a == b {
            return Err(SessionError::InvalidArgument("choisissez deux formes différentes".into()));
        }
        let get = |s: &Session, id: u64| -> Result<VectorModel, SessionError> {
            s.entry()?
                .doc
                .layer(LayerId(id))?
                .shape()
                .cloned()
                .ok_or_else(|| SessionError::InvalidArgument("le calque n'est pas une forme".into()))
        };
        let (ma, mb) = (get(self, a)?, get(self, b)?);
        let result = boolean(&ma, &mb, op);
        let pixels = self.raster_for(&result)?;
        let e = self.entry_mut()?;
        e.doc.execute(Box::new(SetLayerContent::new(
            "Opération booléenne",
            LayerId(a),
            LayerKind::Shape(Box::new(result)),
            pixels,
        )))?;
        e.doc.execute(Box::new(RemoveLayer::new(LayerId(b))))?;
        e.active_layer = Some(LayerId(a));
        Ok(())
    }

    pub fn shape_to_selection(&mut self, id: u64) -> Result<(), SessionError> {
        let model = self
            .entry()?
            .doc
            .layer(LayerId(id))?
            .shape()
            .cloned()
            .ok_or_else(|| SessionError::InvalidArgument("ce calque n'est pas une forme".into()))?;
        let size = self.entry()?.doc.size();
        let mask = to_selection(&model, size.width, size.height)?;
        self.commit_selection("Tracé en sélection", mask)
    }

    pub fn shape_export_svg(&self, id: u64, path: &FsPath) -> Result<(), SessionError> {
        let e = self.entry()?;
        let model = e
            .doc
            .layer(LayerId(id))?
            .shape()
            .ok_or_else(|| SessionError::InvalidArgument("ce calque n'est pas une forme".into()))?;
        let size = e.doc.size();
        std::fs::write(path, model.to_svg(size.width, size.height))
            .map_err(|err| SessionError::InvalidArgument(format!("{} : {err}", path.display())))
    }

    /// Retour à un calque de pixels (le texte ou la forme n'est plus modifiable ensuite).
    pub fn layer_rasterize(&mut self, id: u64) -> Result<(), SessionError> {
        let l = self.entry()?.doc.layer(LayerId(id))?;
        if l.is_raster() || !l.has_pixels() {
            return Err(SessionError::InvalidArgument("ce calque n'a rien à rastériser".into()));
        }
        let pixels = l.pixels.clone();
        self.entry_mut()?.doc.execute(Box::new(SetLayerContent::new(
            "Rastériser le calque",
            LayerId(id),
            LayerKind::Raster,
            pixels,
        )))?;
        Ok(())
    }

    /// Importe un SVG comme nouveau calque raster, à l'échelle 1 depuis le coin haut-gauche du document.
    pub fn svg_import(&mut self, path: &FsPath) -> Result<u64, SessionError> {
        let data =
            std::fs::read(path).map_err(|e| SessionError::InvalidArgument(format!("{} : {e}", path.display())))?;
        let size = self.entry()?.doc.size();
        let image = import_svg(&data, size.width.max(size.height)).map_err(SessionError::InvalidArgument)?;
        let mut canvas = TileGrid::new(size.width, size.height)?;
        for y in 0..image.height().min(size.height) {
            for x in 0..image.width().min(size.width) {
                let p = image.get_pixel(x, y);
                if p[3] > 0 {
                    canvas.put_pixel(x, y, p);
                }
            }
        }
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("SVG").to_owned();
        self.insert_layer(name, LayerKind::Raster, canvas)
    }

    // ---- outils à la souris ---------------------------------------------------------------------------------------

    pub(super) fn vector_down(&mut self, p: &Pointer, at: (f64, f64)) -> Result<(), SessionError> {
        match self.tool {
            Tool::Text => {
                // Cliquer sur un texte le reprend au lieu d'en empiler un autre.
                let existing = self
                    .layer_at(at)
                    .filter(|id| self.entry().is_ok_and(|e| e.doc.layer(*id).is_ok_and(|l| l.text().is_some())));
                match existing {
                    Some(id) => self.entry_mut()?.active_layer = Some(id),
                    None => {
                        self.text_add(at.0, at.1)?;
                    }
                }
                self.tool_used();
            }
            Tool::ShapeRect | Tool::ShapeRoundedRect | Tool::ShapeEllipse | Tool::ShapeLine => {
                self.shape_drag = Some((at, p.shift));
            }
            Tool::Pen => {
                let zoom = self.viewport().zoom;
                let pen = self.pen.get_or_insert(PenState { anchors: Vec::new(), dragging: false });
                // Cliquer près du premier point ferme le tracé.
                let close = pen.anchors.len() >= 3 && {
                    let f = pen.anchors[0].pos;
                    (f.0 - at.0).hypot(f.1 - at.1) * zoom <= 8.0
                };
                if close {
                    return self.pen_finish(true);
                }
                pen.anchors.push(Anchor::corner(at.0, at.1));
                pen.dragging = true;
                self.pen_preview()?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn vector_move(&mut self, at: (f64, f64)) -> Result<(), SessionError> {
        if let Some((start, square)) = self.shape_drag {
            self.selection_preview = self.shape_outline(start, at, square)?;
            return Ok(());
        }
        if let Some(pen) = &mut self.pen {
            if pen.dragging {
                if let Some(a) = pen.anchors.last_mut() {
                    // Glisser depuis un point règle des poignées symétriques (courbe lisse).
                    let h = (at.0 - a.pos.0, at.1 - a.pos.1);
                    a.h_out = h;
                    a.h_in = (-h.0, -h.1);
                }
            }
        }
        Ok(())
    }

    pub(super) fn vector_up(&mut self, at: (f64, f64)) -> Result<(), SessionError> {
        if let Some(pen) = &mut self.pen {
            pen.dragging = false;
        }
        let Some((start, square)) = self.shape_drag.take() else { return Ok(()) };
        self.selection_preview = None;
        if (start.0 - at.0).hypot(start.1 - at.1) * self.viewport().zoom < MIN_DRAG_PX {
            return Ok(());
        }
        let (mut x1, mut y1) = at;
        if square {
            let s = (x1 - start.0).abs().max((y1 - start.1).abs());
            x1 = start.0 + s * (x1 - start.0).signum();
            y1 = start.1 + s * (y1 - start.1).signum();
        }
        let (x0, y0, w, h) = (start.0.min(x1), start.1.min(y1), (x1 - start.0).abs(), (y1 - start.1).abs());
        let (name, path) = match self.tool {
            Tool::ShapeRect => ("Rectangle", Path::rect(x0, y0, w, h)),
            Tool::ShapeRoundedRect => ("Rectangle arrondi", Path::rounded_rect(x0, y0, w, h, w.min(h) * 0.2)),
            Tool::ShapeEllipse => ("Ellipse", Path::ellipse(x0 + w / 2.0, y0 + h / 2.0, w / 2.0, h / 2.0)),
            Tool::ShapeLine => ("Ligne", Path::line(start, (x1, y1))),
            _ => return Ok(()),
        };
        self.create_shape(name, path)?;
        self.tool_used();
        Ok(())
    }

    /// En mode Simple, un objet à peine créé se déplace et s'agrandit aussitôt.
    pub(super) fn tool_used(&mut self) {
        if !self.expert {
            self.tool = Tool::Move;
        }
    }

    /// Retire le dernier point du tracé en cours (plume ou lasso polygonal). `false` s'il n'y en a pas.
    pub(super) fn undo_point(&mut self) -> Result<bool, SessionError> {
        if let Some(pen) = &mut self.pen {
            pen.anchors.pop();
            pen.dragging = false;
            if pen.anchors.is_empty() {
                self.pen = None;
                self.selection_preview = None;
            } else {
                self.pen_preview()?;
            }
            return Ok(true);
        }
        self.undo_polygon_point()
    }

    fn shape_outline(&self, start: (f64, f64), at: (f64, f64), square: bool) -> Result<Option<TileGrid>, SessionError> {
        let size = self.entry()?.doc.size();
        let (mut x1, mut y1) = at;
        if square {
            let s = (x1 - start.0).abs().max((y1 - start.1).abs());
            x1 = start.0 + s * (x1 - start.0).signum();
            y1 = start.1 + s * (y1 - start.1).signum();
        }
        Ok(Some(match self.tool {
            Tool::ShapeEllipse => openpics_ops::selection::ellipse(size.width, size.height, start, (x1, y1))?,
            Tool::ShapeLine => {
                openpics_ops::selection::polygon(size.width, size.height, &[start, (x1, y1), (x1 + 0.01, y1 + 0.01)])?
            }
            _ => openpics_ops::selection::rect(size.width, size.height, start, (x1, y1))?,
        }))
    }

    /// Aperçu du tracé de la plume : le polygone des ancres est montré comme contour.
    fn pen_preview(&mut self) -> Result<(), SessionError> {
        let size = self.entry()?.doc.size();
        let Some(pen) = &self.pen else { return Ok(()) };
        let pts: Vec<_> = pen.anchors.iter().map(|a| a.pos).collect();
        self.selection_preview =
            if pts.len() >= 3 { Some(openpics_ops::selection::polygon(size.width, size.height, &pts)?) } else { None };
        Ok(())
    }

    /// Termine le tracé de la plume : crée une forme (fermée = remplie, ouverte = contour).
    pub(super) fn pen_finish(&mut self, closed: bool) -> Result<(), SessionError> {
        let Some(pen) = self.pen.take() else { return Ok(()) };
        self.selection_preview = None;
        if pen.anchors.len() < 2 {
            return Ok(());
        }
        self.create_shape("Tracé", Path { anchors: pen.anchors, closed })?;
        self.tool_used();
        Ok(())
    }

    pub(super) fn vector_cancel(&mut self) {
        self.shape_drag = None;
        self.pen = None;
        // Échap pendant un glissé de point : la forme revient à son état d'avant le geste.
        if let Some(d) = self.node_drag.take() {
            if let Ok(e) = self.entry_mut() {
                if let Ok(l) = e.doc.layer_mut(d.layer) {
                    l.kind = d.original.0;
                    l.pixels = d.original.1;
                }
                e.doc.touch();
            }
        }
    }

    // ---- sélection directe (édition des nœuds) --------------------------------------------------------------------

    /// Forme du calque actif, s'il en est une.
    fn active_shape(&self) -> Option<(LayerId, VectorModel)> {
        let e = self.entry().ok()?;
        let id = e.active_layer?;
        let model = e.doc.layer(id).ok()?.shape()?.clone();
        Some((id, model))
    }

    /// Clic avec la Sélection directe : prend la poignée ou le point le plus proche de la forme active.
    /// Alt + clic sur un point le rend anguleux (poignées supprimées).
    pub(super) fn node_down(&mut self, p: &Pointer, at: (f64, f64)) -> Result<(), SessionError> {
        let Some((layer, model)) = self.active_shape() else { return Ok(()) };
        let zoom = self.viewport().zoom;
        let near = |q: (f64, f64)| (q.0 - at.0).hypot(q.1 - at.1) * zoom <= NODE_HIT_PX;
        let mut hit = None;
        // Poignées d'abord : elles sont souvent posées tout près de leur point.
        'search: for (pi, path) in model.paths.iter().enumerate() {
            for (ai, a) in path.anchors.iter().enumerate() {
                if has_handle(a.h_in) && near(add(a.pos, a.h_in)) {
                    hit = Some((pi, ai, NodePart::In));
                    break 'search;
                }
                if has_handle(a.h_out) && near(add(a.pos, a.h_out)) {
                    hit = Some((pi, ai, NodePart::Out));
                    break 'search;
                }
            }
        }
        if hit.is_none() {
            'anchors: for (pi, path) in model.paths.iter().enumerate() {
                for (ai, a) in path.anchors.iter().enumerate() {
                    if near(a.pos) {
                        hit = Some((pi, ai, NodePart::Anchor));
                        break 'anchors;
                    }
                }
            }
        }
        let Some((path, anchor, part)) = hit else {
            self.node_selected = None;
            // Clic sur le tracé lui-même : on y ajoute un point, sans changer la forme.
            let best = model
                .paths
                .iter()
                .enumerate()
                .filter_map(|(pi, path)| path.nearest(at).map(|(seg, t, d)| (pi, seg, t, d)))
                .min_by(|a, b| a.3.total_cmp(&b.3));
            if let Some((pi, seg, t, d)) = best {
                if d * zoom <= NODE_HIT_PX {
                    let mut m = model;
                    if let Some(idx) = m.paths[pi].insert_at(seg, t) {
                        let pixels = self.raster_for(&m)?;
                        self.entry_mut()?.doc.execute(Box::new(SetLayerContent::new(
                            "Ajouter un point",
                            layer,
                            LayerKind::Shape(Box::new(m)),
                            pixels,
                        )))?;
                        self.node_selected = Some((layer, pi, idx));
                    }
                }
            }
            return Ok(());
        };
        if part == NodePart::Anchor {
            self.node_selected = Some((layer, path, anchor));
        }
        if p.alt && part == NodePart::Anchor {
            let mut m = model;
            let a = &mut m.paths[path].anchors[anchor];
            if !has_handle(a.h_in) && !has_handle(a.h_out) {
                return Ok(());
            }
            a.h_in = (0.0, 0.0);
            a.h_out = (0.0, 0.0);
            let pixels = self.raster_for(&m)?;
            self.entry_mut()?.doc.execute(Box::new(SetLayerContent::new(
                "Point anguleux",
                layer,
                LayerKind::Shape(Box::new(m)),
                pixels,
            )))?;
            return Ok(());
        }
        let l = self.entry()?.doc.layer(layer)?;
        let original = (l.kind.clone(), l.pixels.clone());
        self.node_drag = Some(NodeDrag { layer, path, anchor, part, original, moved: false });
        Ok(())
    }

    /// Déplacement en direct. Une poignée garde son opposée symétrique (courbe lisse), sauf avec Alt.
    pub(super) fn node_move(&mut self, p: &Pointer, at: (f64, f64)) -> Result<(), SessionError> {
        let Some(d) = &self.node_drag else { return Ok(()) };
        let LayerKind::Shape(base) = &d.original.0 else { return Ok(()) };
        let mut m = (**base).clone();
        let a = &mut m.paths[d.path].anchors[d.anchor];
        match d.part {
            NodePart::Anchor => a.pos = at,
            NodePart::In => {
                a.h_in = (at.0 - a.pos.0, at.1 - a.pos.1);
                if !p.alt {
                    a.h_out = (-a.h_in.0, -a.h_in.1);
                }
            }
            NodePart::Out => {
                a.h_out = (at.0 - a.pos.0, at.1 - a.pos.1);
                if !p.alt {
                    a.h_in = (-a.h_out.0, -a.h_out.1);
                }
            }
        }
        let m = m.sanitized();
        let pixels = self.raster_for(&m)?;
        let layer = d.layer;
        let e = self.entry_mut()?;
        let l = e.doc.layer_mut(layer)?;
        l.kind = LayerKind::Shape(Box::new(m));
        l.pixels = pixels;
        e.doc.touch();
        if let Some(d) = &mut self.node_drag {
            d.moved = true;
        }
        Ok(())
    }

    /// Relâchement : une seule étape d'historique pour tout le glissé.
    pub(super) fn node_up(&mut self) -> Result<(), SessionError> {
        let Some(d) = self.node_drag.take() else { return Ok(()) };
        if !d.moved {
            return Ok(());
        }
        let e = self.entry_mut()?;
        let l = e.doc.layer_mut(d.layer)?;
        let kind = std::mem::replace(&mut l.kind, d.original.0);
        let pixels = std::mem::replace(&mut l.pixels, d.original.1);
        e.doc.execute(Box::new(SetLayerContent::new("Modifier les nœuds", d.layer, kind, pixels)))?;
        Ok(())
    }

    /// Supprime le point sélectionné (Suppr). Un chemin garde au moins 2 points (3 s'il est fermé).
    pub fn node_delete(&mut self) -> Result<bool, SessionError> {
        let Some((layer, pi, ai)) = self.node_selected else { return Ok(false) };
        let Some((active, mut m)) = self.active_shape() else { return Ok(false) };
        if active != layer || self.tool != Tool::DirectSelect {
            self.node_selected = None;
            return Ok(false);
        }
        let Some(path) = m.paths.get_mut(pi).filter(|p| ai < p.anchors.len()) else {
            self.node_selected = None;
            return Ok(false);
        };
        if path.anchors.len() <= path.min_anchors() {
            return Err(SessionError::InvalidArgument(format!(
                "un tracé {} garde au moins {} points",
                if path.closed { "fermé" } else { "ouvert" },
                path.min_anchors()
            )));
        }
        path.anchors.remove(ai);
        let pixels = self.raster_for(&m)?;
        self.entry_mut()?.doc.execute(Box::new(SetLayerContent::new(
            "Supprimer un point",
            layer,
            LayerKind::Shape(Box::new(m)),
            pixels,
        )))?;
        self.node_selected = None;
        Ok(true)
    }

    /// Repères à dessiner : tracé de la forme active, bras des poignées, points ; seulement avec la Sélection directe.
    pub(super) fn node_overlay(&self) -> Option<openpics_core::EditOverlay> {
        if self.tool != Tool::DirectSelect {
            return None;
        }
        let (_, model) = self.active_shape()?;
        let zoom = self.viewport().zoom.max(1e-6);
        let mut ov = openpics_core::EditOverlay::default();
        for path in &model.paths {
            let pts = path.flatten(0.5 / zoom);
            for w in pts.windows(2) {
                ov.segments.push([w[0], w[1]]);
            }
            if path.closed && pts.len() > 2 {
                ov.segments.push([pts[pts.len() - 1], pts[0]]);
            }
            for a in &path.anchors {
                for h in [a.h_in, a.h_out] {
                    if has_handle(h) {
                        let end = add(a.pos, h);
                        ov.segments.push([a.pos, end]);
                        ov.handles.push(end);
                    }
                }
                ov.anchors.push(a.pos);
            }
        }
        if let Some(d) = &self.node_drag {
            if let Some(a) = model.paths.get(d.path).and_then(|p| p.anchors.get(d.anchor)) {
                ov.selected = Some(match d.part {
                    NodePart::Anchor => a.pos,
                    NodePart::In => add(a.pos, a.h_in),
                    NodePart::Out => add(a.pos, a.h_out),
                });
            }
        } else if let Some((layer, pi, ai)) = self.node_selected {
            if Some(layer) == self.entry().ok().and_then(|e| e.active_layer) {
                ov.selected = model.paths.get(pi).and_then(|p| p.anchors.get(ai)).map(|a| a.pos);
            }
        }
        Some(ov)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpics_core::ViewSettings;
    use openpics_core::shortcuts::Keymap;

    fn session() -> Session {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        s.new_document(None, 200, 100).unwrap();
        s
    }

    fn fonts_ok() -> bool {
        let ok = !openpics_ops::text::families().is_empty();
        if !ok {
            assert!(std::env::var_os("OPENPICS_REQUIRE_FONTS").is_none());
            eprintln!("test texte ignoré : aucune police système");
        }
        ok
    }

    fn at(x: f64, y: f64) -> Pointer {
        Pointer { x: 300.0 + x, y: 250.0 + y, pressure: 1.0, ..Pointer::default() }
    }

    fn drag(s: &mut Session, a: (f64, f64), b: (f64, f64)) {
        s.pointer_down(&at(a.0, a.1)).unwrap();
        s.pointer_move(&at(b.0, b.1)).unwrap();
        s.pointer_up(&at(b.0, b.1)).unwrap();
    }

    fn layer_px(s: &Session, id: u64, x: u32, y: u32) -> [u8; 4] {
        s.render_state().document.unwrap().layer(LayerId(id)).unwrap().pixels.get_pixel(x, y)
    }

    fn anchors_of(s: &Session, id: u64) -> Vec<Anchor> {
        s.render_state().document.unwrap().layer(LayerId(id)).unwrap().shape().unwrap().paths[0].anchors.clone()
    }

    #[test]
    fn direct_selection_moves_a_point_live_then_records_one_undoable_step() {
        let mut s = session();
        s.set_tool(Tool::ShapeRect);
        drag(&mut s, (20.0, 20.0), (80.0, 60.0));
        let id = s.snapshot().active_layer_id.unwrap();
        assert!(s.render_state().overlay.is_none(), "pas de repères hors de la Sélection directe");
        s.set_tool(Tool::DirectSelect);
        let ov = s.render_state().overlay.unwrap();
        assert_eq!(ov.anchors.len(), 4);
        assert!(ov.segments.len() >= 4, "le tracé est dessiné");
        let n = s.snapshot().history.names.len();
        s.pointer_down(&at(80.0, 60.0)).unwrap();
        s.pointer_move(&at(100.0, 75.0)).unwrap();
        assert_eq!(s.snapshot().history.names.len(), n, "rien dans l'historique pendant le glissé");
        assert_eq!(s.render_state().overlay.unwrap().selected, Some((100.0, 75.0)));
        s.pointer_move(&at(120.0, 90.0)).unwrap();
        s.pointer_up(&at(120.0, 90.0)).unwrap();
        assert_eq!(anchors_of(&s, id)[2].pos, (120.0, 90.0));
        assert_eq!(layer_px(&s, id, 110, 80)[3], 255, "la forme suit le point déplacé");
        let names = s.snapshot().history.names;
        assert_eq!((names.len(), names.last().unwrap().as_str()), (n + 1, "Modifier les nœuds"));
        s.undo().unwrap();
        assert_eq!(anchors_of(&s, id)[2].pos, (80.0, 60.0));
        assert_eq!(layer_px(&s, id, 110, 80)[3], 0);
        // Un clic loin de tout point ne fait rien ; Échap pendant un glissé rend la forme d'origine.
        drag(&mut s, (150.0, 10.0), (160.0, 20.0));
        assert_eq!(s.snapshot().history.position, n, "aucune étape ajoutée");
        assert!(s.snapshot().can_redo, "l'étape annulée reste rétablissable");
        s.pointer_down(&at(20.0, 20.0)).unwrap();
        s.pointer_move(&at(5.0, 5.0)).unwrap();
        s.tool_cancel();
        assert_eq!(anchors_of(&s, id)[0].pos, (20.0, 20.0));
        assert_eq!(s.snapshot().history.position, n);
    }

    #[test]
    fn clicking_the_path_adds_a_point_and_delete_removes_the_selected_one() {
        let mut s = session();
        s.set_tool(Tool::ShapeRect);
        drag(&mut s, (20.0, 20.0), (80.0, 60.0));
        let id = s.snapshot().active_layer_id.unwrap();
        s.set_tool(Tool::DirectSelect);
        assert!(!s.node_delete().unwrap(), "rien de sélectionné : rien à supprimer");
        // Clic sur le bord haut, entre deux coins : un point est ajouté, la forme ne change pas.
        let px_before = layer_px(&s, id, 50, 40);
        s.pointer_down(&at(50.0, 20.0)).unwrap();
        s.pointer_up(&at(50.0, 20.0)).unwrap();
        let a = anchors_of(&s, id);
        assert_eq!(a.len(), 5);
        assert!((a[1].pos.0 - 50.0).abs() < 1e-6 && (a[1].pos.1 - 20.0).abs() < 1e-6, "{:?}", a[1].pos);
        assert_eq!(layer_px(&s, id, 50, 40), px_before);
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Ajouter un point");
        assert!(s.render_state().overlay.unwrap().selected.is_some(), "le nouveau point est sélectionné");
        // Le nouveau point se déplace comme les autres, puis Suppr le retire.
        drag(&mut s, (50.0, 20.0), (50.0, 5.0));
        assert_eq!(anchors_of(&s, id)[1].pos, (50.0, 5.0));
        assert!(s.node_delete().unwrap());
        assert_eq!(anchors_of(&s, id).len(), 4);
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Supprimer un point");
        // Un rectangle (fermé) garde au moins 3 points.
        s.pointer_down(&at(20.0, 20.0)).unwrap();
        s.pointer_up(&at(20.0, 20.0)).unwrap();
        assert!(s.node_delete().unwrap());
        s.pointer_down(&at(80.0, 20.0)).unwrap();
        s.pointer_up(&at(80.0, 20.0)).unwrap();
        let err = s.node_delete().unwrap_err().to_string();
        assert!(err.contains("au moins 3"), "{err}");
        // Un clic dans le vide désélectionne.
        s.pointer_down(&at(150.0, 90.0)).unwrap();
        s.pointer_up(&at(150.0, 90.0)).unwrap();
        assert!(s.render_state().overlay.unwrap().selected.is_none());
    }

    #[test]
    fn handles_stay_symmetric_unless_alt_and_alt_click_makes_a_corner() {
        let mut s = session();
        s.set_tool(Tool::ShapeEllipse);
        drag(&mut s, (20.0, 20.0), (100.0, 80.0));
        let id = s.snapshot().active_layer_id.unwrap();
        let first = anchors_of(&s, id)[0];
        assert_eq!(first.pos, (100.0, 50.0));
        let handle = (first.pos.0 + first.h_out.0, first.pos.1 + first.h_out.1);
        s.set_tool(Tool::DirectSelect);
        drag(&mut s, handle, (120.0, 70.0));
        let a = anchors_of(&s, id)[0];
        assert_eq!((a.h_out, a.h_in), ((20.0, 20.0), (-20.0, -20.0)), "poignées symétriques : courbe lisse");
        let alt = |x: f64, y: f64| Pointer { alt: true, ..at(x, y) };
        s.pointer_down(&alt(120.0, 70.0)).unwrap();
        s.pointer_move(&alt(110.0, 80.0)).unwrap();
        s.pointer_up(&alt(110.0, 80.0)).unwrap();
        let a = anchors_of(&s, id)[0];
        assert_eq!((a.h_out, a.h_in), ((10.0, 30.0), (-20.0, -20.0)), "Alt casse la symétrie");
        s.pointer_down(&alt(100.0, 50.0)).unwrap();
        s.pointer_up(&alt(100.0, 50.0)).unwrap();
        let a = anchors_of(&s, id)[0];
        assert_eq!((a.h_in, a.h_out), ((0.0, 0.0), (0.0, 0.0)), "Alt + clic : point anguleux");
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Point anguleux");
    }

    #[test]
    fn typing_shows_at_once_and_counts_as_one_step() {
        let mut s = session();
        s.text_insert("Votre texte").unwrap();
        let id = s.snapshot().active_layer_id.unwrap();
        let before = s.snapshot().history.position;
        for word in ["B", "Bo", "Bon"] {
            let mut dto = s.snapshot().layers[0].text.clone().unwrap();
            dto.text = word.into();
            s.text_preview(id, &dto).unwrap();
            assert_eq!(s.snapshot().layers[0].text.as_ref().unwrap().text, word);
            assert_eq!(s.snapshot().history.position, before);
        }
        s.adjust_commit().unwrap();
        assert_eq!(s.snapshot().history.position, before + 1);
        let json = r#"{"name":"Texte","visible":true,"opacity":0.5,"fill":1,"blend":"normal","clipToBelow":false,"isolated":false,"locks":{"pixels":false,"position":false,"all":false}}"#;
        let props: crate::dto::LayerPropsDto = serde_json::from_str(json).unwrap();
        s.layer_preview_props(id, &props).unwrap();
        assert_eq!(s.snapshot().layers[0].opacity, 0.5);
        s.adjust_cancel();
        assert_eq!(s.snapshot().layers[0].opacity, 1.0);
        s.undo().unwrap();
        assert_eq!(s.snapshot().layers[0].text.as_ref().unwrap().text, "Votre texte");
    }

    #[test]
    fn one_click_adds_a_readable_text_and_a_centred_shape() {
        let mut s = session();
        s.text_insert("Bonjour").unwrap();
        let l = &s.snapshot().layers[0];
        assert_eq!(l.text.as_ref().unwrap().color, "#000000", "sombre sur fond blanc");
        assert_eq!(s.tool, Tool::Move);
        let size = s.entry().unwrap().doc.size();
        s.shape_insert(Tool::ShapeRect).unwrap();
        let f = s.snapshot().frame.unwrap();
        assert!((f.x + f.width / 2.0 - f64::from(size.width) / 2.0).abs() < 1.0, "au milieu : {f:?}");
        for l in s.snapshot().layers.iter().filter(|l| l.text.is_some() || l.shape.is_some()) {
            s.layer_remove(l.id).unwrap();
        }
        let top = s.snapshot().layers[0].id;
        s.layer_select(top).unwrap();
        s.select_all().unwrap();
        s.selection_fill([10, 10, 30, 255]).unwrap();
        s.text_insert("Nuit").unwrap();
        assert_eq!(s.snapshot().layers[0].text.as_ref().unwrap().color, "#ffffff", "clair sur fond sombre");
        let n = s.snapshot().history.position;
        s.undo().unwrap();
        assert_eq!(s.snapshot().history.position, n - 1, "une seule étape");
    }

    #[test]
    fn shape_tools_create_editable_shape_layers_with_one_history_entry() {
        let mut s = session();
        let mut o = s.paint_options().clone();
        o.foreground = "#ff0000".into();
        s.set_paint_options(&o);
        s.set_tool(Tool::ShapeRect);
        let n = s.snapshot().history.names.len();
        s.pointer_down(&at(20.0, 20.0)).unwrap();
        s.pointer_move(&at(60.0, 50.0)).unwrap();
        assert!(s.render_state().selection.is_some(), "contour d'aperçu pendant le glissé");
        s.pointer_up(&at(60.0, 50.0)).unwrap();
        assert!(s.render_state().selection.is_none());
        let snap = s.snapshot();
        assert_eq!(snap.history.names.len(), n + 1);
        let id = snap.active_layer_id.unwrap();
        assert!(snap.layers[0].shape.is_some() && snap.layers[0].name == "Rectangle");
        assert_eq!(layer_px(&s, id, 30, 30), [255, 0, 0, 255]);
        assert_eq!(layer_px(&s, id, 10, 10)[3], 0);
        // Un simple clic ne crée rien.
        s.pointer_down(&at(80.0, 80.0)).unwrap();
        s.pointer_up(&at(80.0, 80.0)).unwrap();
        assert_eq!(s.snapshot().layers.len(), 2);
        // Le style est éditable : remplissage bleu + contour.
        let dto = ShapeDto {
            fill: Some(crate::dto::ColorOpacityDto { color: "#0000ff".into(), opacity: 1.0 }),
            stroke: Some(crate::dto::StrokeDto {
                color: "#00ff00".into(),
                opacity: 1.0,
                width: 4.0,
                round_caps: false,
            }),
            even_odd: false,
            path_count: 1,
        };
        s.shape_set_style(id, &dto).unwrap();
        assert_eq!(layer_px(&s, id, 40, 35), [0, 0, 255, 255]);
        assert_eq!(layer_px(&s, id, 20, 35), [0, 255, 0, 255], "contour");
        s.undo().unwrap();
        assert_eq!(layer_px(&s, id, 40, 35), [255, 0, 0, 255]);
        assert!(
            s.shape_set_style(
                id,
                &ShapeDto { fill: Some(crate::dto::ColorOpacityDto { color: "x".into(), opacity: 1.0 }), ..dto }
            )
            .is_err()
        );
    }

    #[test]
    fn ellipse_line_and_pen_tools() {
        let mut s = session();
        s.set_tool(Tool::ShapeEllipse);
        drag(&mut s, (20.0, 20.0), (80.0, 60.0));
        let e = s.snapshot().active_layer_id.unwrap();
        assert_eq!(layer_px(&s, e, 50, 40)[3], 255);
        assert_eq!(layer_px(&s, e, 21, 21)[3], 0, "le coin du rectangle englobant est hors de l'ellipse");
        s.set_tool(Tool::ShapeLine);
        drag(&mut s, (10.0, 90.0), (190.0, 90.0));
        let l = s.snapshot().active_layer_id.unwrap();
        assert!(layer_px(&s, l, 100, 90)[3] > 200, "la ligne a un contour (3 px)");
        assert!(s.snapshot().layers[0].shape.as_ref().unwrap().stroke.is_some());
        // Plume : trois points puis Entrée = chemin ouvert ; refermer sur le premier = forme remplie.
        s.set_tool(Tool::Pen);
        for p in [(100.0, 10.0), (150.0, 10.0), (150.0, 40.0)] {
            s.pointer_down(&at(p.0, p.1)).unwrap();
            s.pointer_up(&at(p.0, p.1)).unwrap();
        }
        assert!(s.render_state().selection.is_some(), "aperçu du tracé");
        s.tool_finish().unwrap();
        let open = s.snapshot();
        assert!(
            open.layers[0].shape.as_ref().unwrap().stroke.is_some()
                && open.layers[0].shape.as_ref().unwrap().fill.is_none()
        );
        for p in [(100.0, 50.0), (140.0, 50.0), (140.0, 80.0), (100.0, 80.0), (100.0, 50.0)] {
            s.pointer_down(&at(p.0, p.1)).unwrap();
            s.pointer_up(&at(p.0, p.1)).unwrap();
        }
        let closed = s.snapshot();
        assert!(closed.layers[0].shape.as_ref().unwrap().fill.is_some(), "refermé : rempli");
        // Poignées : un glissé règle une courbe lisse.
        s.pointer_down(&at(10.0, 10.0)).unwrap();
        s.pointer_move(&at(30.0, 10.0)).unwrap();
        s.pointer_up(&at(30.0, 10.0)).unwrap();
        s.pointer_down(&at(60.0, 10.0)).unwrap();
        s.pointer_up(&at(60.0, 10.0)).unwrap();
        s.tool_finish().unwrap();
        let id = s.snapshot().active_layer_id.unwrap();
        let first = s.render_state().document.unwrap().layer(LayerId(id)).unwrap().shape().unwrap().paths[0].anchors[0];
        assert_eq!((first.h_out, first.h_in), ((20.0, 0.0), (-20.0, 0.0)));
    }

    #[test]
    fn booleans_selection_svg_rasterize_and_import() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = session();
        s.set_tool(Tool::ShapeRect);
        drag(&mut s, (10.0, 10.0), (60.0, 60.0));
        let a = s.snapshot().active_layer_id.unwrap();
        drag(&mut s, (40.0, 40.0), (90.0, 90.0));
        let b = s.snapshot().active_layer_id.unwrap();
        s.shape_to_selection(a).unwrap();
        assert!(s.snapshot().has_selection);
        let svg = dir.path().join("a.svg");
        s.shape_export_svg(a, &svg).unwrap();
        assert!(std::fs::read_to_string(&svg).unwrap().contains("<path"));
        assert!(s.shape_boolean(a, a, BooleanOp::Union).is_err());
        s.shape_boolean(a, b, BooleanOp::Intersect).unwrap();
        let snap = s.snapshot();
        assert_eq!(snap.layers.len(), 2, "la forme B a été fusionnée");
        assert_eq!(
            (layer_px(&s, a, 50, 50)[3], layer_px(&s, a, 20, 20)[3]),
            (255, 0),
            "intersection : seul le carré commun reste"
        );
        s.layer_rasterize(a).unwrap();
        assert!(s.snapshot().layers[0].shape.is_none());
        assert!(s.layer_rasterize(a).is_err());
        let file = dir.path().join("rond.svg");
        std::fs::write(&file, r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><circle cx="20" cy="20" r="15" fill="#00ff00"/></svg>"##).unwrap();
        let imported = s.svg_import(&file).unwrap();
        assert_eq!(layer_px(&s, imported, 20, 20), [0, 255, 0, 255]);
        assert_eq!(s.snapshot().layers[0].name, "rond");
        std::fs::write(&file, "pas un svg").unwrap();
        assert!(s.svg_import(&file).is_err());
    }

    #[test]
    fn text_layers_render_edit_follow_a_path_and_rasterize() {
        if !fonts_ok() {
            return;
        }
        let mut s = session();
        s.set_tool(Tool::Text);
        s.pointer_down(&at(10.0, 10.0)).unwrap();
        s.pointer_up(&at(10.0, 10.0)).unwrap();
        let snap = s.snapshot();
        let id = snap.active_layer_id.unwrap();
        let t = snap.layers[0].text.clone().unwrap();
        assert_eq!((t.text.as_str(), snap.layers[0].name.as_str()), ("Texte", "Texte"));
        let ink = |s: &Session| {
            (0..200)
                .flat_map(|x| (0..100).map(move |y| (x, y)))
                .filter(|&(x, y)| layer_px(s, id, x, y)[3] > 100)
                .count()
        };
        let before = ink(&s);
        assert!(before > 30);
        s.text_set(
            id,
            &TextDto { text: "Texte plus long".into(), size: 20.0, font: "DejaVu Sans".into(), ..t.clone() },
        )
        .unwrap();
        assert_ne!(ink(&s), before);
        let n = s.snapshot().history.names.len();
        s.text_set(
            id,
            &TextDto { text: "Texte plus long".into(), size: 20.0, font: "DejaVu Sans".into(), ..t.clone() },
        )
        .unwrap();
        assert_eq!(s.snapshot().history.names.len(), n, "sans changement : pas d'état");
        assert!(s.text_set(id, &TextDto { color: "rouge".into(), ..t.clone() }).is_err());
        s.text_set_path(id, None).unwrap();
        s.undo().unwrap();
        s.set_tool(Tool::ShapeLine);
        drag(&mut s, (10.0, 80.0), (190.0, 80.0));
        let line = s.snapshot().active_layer_id.unwrap();
        s.text_set_path(id, Some(line)).unwrap();
        assert!(s.snapshot().layers.iter().find(|l| l.id == id).unwrap().text.as_ref().unwrap().has_path);
        assert!(s.text_set_path(id, Some(id)).is_err(), "un texte n'est pas une forme");
        s.layer_rasterize(id).unwrap();
        assert!(s.snapshot().layers.iter().find(|l| l.id == id).unwrap().text.is_none());
        let some_shape = s.snapshot().layers[0].id;
        assert!(s.text_set(some_shape, &t).is_err(), "pas un calque de texte");
    }
}
