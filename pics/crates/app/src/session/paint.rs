//! Outils de peinture et de retouche : un trait modifie le calque en direct (sans historique) puis, au
//! relâchement, devient un seul état d'historique (différence de tuiles entre avant et après).

use openpics_core::commands::{AddLayer, AddMask, ReplaceTiles};
use openpics_core::{Layer, LayerId, Tile, TileGrid, TileKey};
use openpics_ops::brush::{PaintKind, PaintStroke};
use openpics_ops::fill::{Bucket, GradientKind, bucket_fill, gradient};
use openpics_ops::liquify::{Liquify, LiquifyMode};
use openpics_ops::retouch::{RetouchKind, RetouchStroke, TonalRange, patch, spot_heal};
use openpics_ops::selection::through_selection;

use super::tools::Pointer;
use super::{Session, SessionError};
use crate::dto::{GradientKindDto, PaintOptionsDto, TonalRangeDto, Tool};

pub(super) enum StrokeKind {
    Paint(PaintStroke),
    Retouch(RetouchStroke),
    /// Dégradé ou pièce : le geste se joue entre deux points, appliqué au relâchement.
    TwoPoint {
        start: (f64, f64),
        base: TileGrid,
    },
    /// Fluidité : le champ de déplacement vit dans `Liquify`, `last` est le point précédent.
    Liquify {
        state: Box<Liquify>,
        base: TileGrid,
        last: (f64, f64),
    },
}

/// Ce que le trait modifie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Pixels,
    /// Calque ajouté pour ce trait : un texte ou un réglage ne se peignent pas.
    NewLayer,
    /// Le masque du calque ; `created` s'il n'existait pas avant ce trait.
    Mask {
        created: bool,
    },
}

pub(super) struct ActiveStroke {
    layer: LayerId,
    target: Target,
    tool: Tool,
    kind: StrokeKind,
}

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Brush => "Pinceau",
        Tool::Pencil => "Crayon",
        Tool::Eraser => "Gomme",
        Tool::Bucket => "Pot de peinture",
        Tool::Gradient => "Dégradé",
        Tool::CloneStamp => "Tampon de duplication",
        Tool::Heal => "Correcteur",
        Tool::SpotHeal => "Correcteur localisé",
        Tool::Patch => "Pièce",
        Tool::Blur => "Goutte d'eau (flou)",
        Tool::Sharpen => "Netteté",
        Tool::Smudge => "Doigt",
        Tool::Dodge => "Densité −",
        Tool::Burn => "Densité +",
        Tool::Sponge => "Éponge",
        Tool::Liquify => "Fluidité",
        Tool::MaskHide => "Cacher au pinceau",
        Tool::MaskReveal => "Faire revenir au pinceau",
        _ => "Peinture",
    }
}

impl Session {
    pub fn paint_options(&self) -> &PaintOptionsDto {
        &self.paint
    }

    pub fn set_paint_options(&mut self, options: &PaintOptionsDto) {
        self.paint = options.sanitized(&self.paint);
    }

    /// Calque actif modifiable : raster, déverrouillé.
    pub(super) fn paintable_layer(&self) -> Result<LayerId, SessionError> {
        let e = self.entry()?;
        let id = e.active_layer.ok_or_else(|| SessionError::InvalidArgument("aucun calque sélectionné".into()))?;
        let layer = e.doc.layer(id)?;
        if !layer.is_paintable() {
            return Err(openpics_core::CoreError::NotRaster(layer.name.clone()).into());
        }
        if layer.locks.blocks_painting() {
            return Err(openpics_core::CoreError::LayerLocked(layer.name.clone()).into());
        }
        Ok(id)
    }

    fn set_layer_pixels(&mut self, id: LayerId, pixels: TileGrid) -> Result<(), SessionError> {
        let e = self.entry_mut()?;
        e.doc.layer_mut(id)?.pixels = pixels;
        e.doc.touch();
        Ok(())
    }

    /// Pinceau et crayon sur un texte, une forme, un groupe ou un réglage : on peint sur un calque neuf, au-dessus.
    fn layer_to_paint(&mut self, tool: Tool) -> Result<(LayerId, Target), SessionError> {
        let creates = matches!(tool, Tool::Brush | Tool::Pencil | Tool::Bucket | Tool::Gradient);
        let e = self.entry()?;
        let active = e.active_layer.and_then(|a| e.doc.layer(a).ok());
        if !creates || active.is_some_and(|l| l.is_paintable()) {
            return Ok((self.paintable_layer()?, Target::Pixels));
        }
        let size = e.doc.size();
        let (index, parent) = active
            .and_then(|l| e.doc.layers.iter().position(|o| o.id == l.id).map(|i| (i + 1, l.group)))
            .unwrap_or((e.doc.layers.len(), None));
        let doc = &mut self.entry_mut()?.doc;
        let id = LayerId(doc.alloc_id());
        let mut layer = Layer::new(id, "Peinture", TileGrid::new(size.width, size.height)?);
        layer.group = parent;
        doc.layers.insert(index, layer);
        doc.touch();
        Ok((id, Target::NewLayer))
    }

    /// Commence à peindre dans le masque du calque actif, créé au besoin.
    fn mask_down(&mut self, p: &Pointer, at: (f64, f64), tool: Tool) -> Result<(), SessionError> {
        let id = self.active_layer_id()?;
        let hide = tool == Tool::MaskHide;
        let e = self.entry()?;
        let layer = e.doc.layer(id)?;
        if layer.locks.blocks_painting() {
            return Err(openpics_core::CoreError::LayerLocked(layer.name.clone()).into());
        }
        let (base, created) = match &layer.mask {
            Some(m) => (opaque_mask(&m.pixels)?, false),
            None if hide => {
                let s = e.doc.size();
                (opaque_mask(&openpics_core::selection::select_all(s.width, s.height)?)?, true)
            }
            None => return Err(SessionError::InvalidArgument("rien n'est caché sur ce calque".into())),
        };
        let brush = self.paint.brush(if hide { [0; 3] } else { [255; 3] });
        let selection = e.doc.selection.clone();
        if created {
            let doc = &mut self.entry_mut()?.doc;
            doc.layer_mut(id)?.mask = Some(openpics_core::Mask::new(base.clone()));
        }
        let kind = StrokeKind::Paint(PaintStroke::new(base, PaintKind::Brush, brush, selection));
        self.stroke = Some(ActiveStroke { layer: id, target: Target::Mask { created }, tool, kind });
        self.paint_move(p, at)
    }

    /// Cercle du pinceau sous la souris, à sa vraie taille.
    pub(super) fn brush_overlay(&self) -> Option<openpics_core::EditOverlay> {
        let round = matches!(
            self.tool,
            Tool::Brush
                | Tool::Pencil
                | Tool::Eraser
                | Tool::CloneStamp
                | Tool::Heal
                | Tool::SpotHeal
                | Tool::Blur
                | Tool::Sharpen
                | Tool::Smudge
                | Tool::Dodge
                | Tool::Burn
                | Tool::Sponge
                | Tool::Liquify
                | Tool::MaskHide
                | Tool::MaskReveal
        );
        if !round || self.pan_modifier || self.filter_preview.is_some() {
            return None;
        }
        let at = self.hover?;
        let mut rings = vec![(at, f64::from(self.paint.size) / 2.0)];
        // Tampon et correcteur : un second cercle montre d'où vient la copie.
        if matches!(self.tool, Tool::CloneStamp | Tool::Heal) {
            if let (Some(_), Some((dx, dy))) = (&self.stroke, self.clone_offset) {
                rings.push(((at.0 + f64::from(dx), at.1 + f64::from(dy)), rings[0].1));
            } else if let Some(src) = self.clone_source {
                rings.push((src, rings[0].1));
            }
        }
        Some(openpics_core::EditOverlay { rings, ..openpics_core::EditOverlay::default() })
    }

    pub(super) fn paint_down(&mut self, p: &Pointer, at: (f64, f64)) -> Result<(), SessionError> {
        // Stylet retourné : la gomme, ou l'inverse du pinceau de détourage.
        let tool = match self.tool {
            Tool::Brush | Tool::Pencil if p.eraser => Tool::Eraser,
            Tool::MaskHide if p.eraser => Tool::MaskReveal,
            Tool::MaskReveal if p.eraser => Tool::MaskHide,
            tool => tool,
        };
        if matches!(tool, Tool::MaskHide | Tool::MaskReveal) {
            return self.mask_down(p, at, tool);
        }
        // Alt + clic définit la source du tampon et du correcteur (et ne peint pas).
        if matches!(tool, Tool::CloneStamp | Tool::Heal) && p.alt {
            self.clone_source = Some(at);
            self.clone_offset = None;
            return Ok(());
        }
        if matches!(tool, Tool::CloneStamp | Tool::Heal) && self.clone_source.is_none() {
            return Err(SessionError::InvalidArgument("Alt + clic pour choisir d'abord l'endroit à copier".into()));
        }
        let size = self.entry()?.doc.size();
        let on_image = at.0 >= 0.0 && at.1 >= 0.0 && at.0 < f64::from(size.width) && at.1 < f64::from(size.height);
        if tool == Tool::Bucket && !on_image {
            return Ok(());
        }
        let (layer, target) = self.layer_to_paint(tool)?;
        let base = self.entry()?.doc.layer(layer)?.pixels.clone();
        let selection = self.entry()?.doc.selection.clone();
        let opts = self.paint.clone();
        let brush = opts.brush(opts.fg());
        let (w, h) = (base.width(), base.height());
        let inside = at.0 >= 0.0 && at.1 >= 0.0 && at.0 < f64::from(w) && at.1 < f64::from(h);
        let kind = match tool {
            Tool::Brush | Tool::Pencil | Tool::Eraser => {
                let kind = match tool {
                    Tool::Pencil => PaintKind::Pencil,
                    Tool::Eraser => PaintKind::Eraser,
                    _ => PaintKind::Brush,
                };
                StrokeKind::Paint(PaintStroke::new(base, kind, brush, selection))
            }
            Tool::Blur
            | Tool::Sharpen
            | Tool::Smudge
            | Tool::Dodge
            | Tool::Burn
            | Tool::Sponge
            | Tool::CloneStamp
            | Tool::Heal => {
                let rk = match tool {
                    Tool::Blur => RetouchKind::Blur,
                    Tool::Sharpen => RetouchKind::Sharpen,
                    Tool::Smudge => RetouchKind::Smudge,
                    Tool::Dodge => RetouchKind::Dodge,
                    Tool::Burn => RetouchKind::Burn,
                    Tool::Sponge if opts.saturate => RetouchKind::Saturate,
                    Tool::Sponge => RetouchKind::Desaturate,
                    Tool::CloneStamp => RetouchKind::Clone,
                    _ => RetouchKind::Heal,
                };
                // Mode « aligné » : le décalage source − destination est fixé au premier trait.
                if matches!(tool, Tool::CloneStamp | Tool::Heal) {
                    let Some(src) = self.clone_source else { return Ok(()) };
                    if self.clone_offset.is_none() {
                        self.clone_offset = Some(((src.0 - at.0) as f32, (src.1 - at.1) as f32));
                    }
                }
                let range = match opts.tonal_range {
                    TonalRangeDto::Shadows => TonalRange::Shadows,
                    TonalRangeDto::Midtones => TonalRange::Midtones,
                    TonalRangeDto::Highlights => TonalRange::Highlights,
                };
                StrokeKind::Retouch(RetouchStroke::new(base, rk, brush, range, self.clone_offset, selection))
            }
            Tool::Bucket => {
                let reference = if self.tool_options.sample_all_layers || target == Target::NewLayer {
                    let size = self.entry()?.doc.size();
                    TileGrid::from_rgba8(size.width, size.height, &self.entry()?.doc.flatten_rgba8())?
                } else {
                    base.clone()
                };
                let tolerance = self.tool_options.tolerance;
                let filled = bucket_fill(
                    &base,
                    &reference,
                    Bucket {
                        x: at.0 as u32,
                        y: at.1 as u32,
                        tolerance,
                        contiguous: self.tool_options.contiguous,
                        color: opts.fg(),
                        opacity: opts.opacity,
                    },
                )?;
                return self.commit_pixels(layer, target, tool, &base, filled);
            }
            Tool::SpotHeal => {
                if !inside {
                    return Ok(());
                }
                let healed = spot_heal(&base, at.0 as f32, at.1 as f32, opts.size, selection)?;
                return self.commit_pixels(layer, target, tool, &base, healed);
            }
            Tool::Gradient | Tool::Patch => StrokeKind::TwoPoint { start: at, base },
            Tool::Liquify => StrokeKind::Liquify { state: Box::new(Liquify::new(&base, selection)), base, last: at },
            _ => return Ok(()),
        };
        self.stroke = Some(ActiveStroke { layer, target, tool, kind });
        if inside || !matches!(tool, Tool::Gradient | Tool::Patch) {
            self.paint_move(p, at)?;
        }
        Ok(())
    }

    pub(super) fn paint_move(&mut self, p: &Pointer, at: (f64, f64)) -> Result<(), SessionError> {
        let Some(mut stroke) = self.stroke.take() else { return Ok(()) };
        let result = match &mut stroke.kind {
            StrokeKind::Paint(s) => {
                s.add_point(at.0 as f32, at.1 as f32, p.pressure)?;
                Some(s.result().clone())
            }
            StrokeKind::Retouch(s) => {
                s.add_point(at.0 as f32, at.1 as f32, p.pressure)?;
                Some(s.result().clone())
            }
            // Aperçu du dégradé en direct, seulement tant que le calque reste petit.
            StrokeKind::TwoPoint { start, base }
                if stroke.tool == Tool::Gradient && u64::from(base.width()) * u64::from(base.height()) <= 4_000_000 =>
            {
                Some(self.gradient_result(base, *start, at)?)
            }
            StrokeKind::TwoPoint { .. } => None,
            StrokeKind::Liquify { state, last, .. } => {
                let o = &self.paint;
                let mode = match o.liquify_mode {
                    crate::dto::LiquifyModeDto::Push => LiquifyMode::Push,
                    crate::dto::LiquifyModeDto::Bloat => LiquifyMode::Bloat,
                    crate::dto::LiquifyModeDto::Pucker => LiquifyMode::Pucker,
                    crate::dto::LiquifyModeDto::Twirl => LiquifyMode::Twirl,
                    crate::dto::LiquifyModeDto::Reconstruct => LiquifyMode::Reconstruct,
                };
                state.brush(
                    mode,
                    (last.0 as f32, last.1 as f32),
                    (at.0 as f32, at.1 as f32),
                    o.size / 2.0,
                    o.opacity * o.flow,
                )?;
                *last = at;
                Some(state.result().clone())
            }
        };
        let (layer, target) = (stroke.layer, stroke.target);
        self.stroke = Some(stroke);
        match (result, target) {
            (Some(pixels), Target::Mask { .. }) => {
                let doc = &mut self.entry_mut()?.doc;
                if let Some(m) = &mut doc.layer_mut(layer)?.mask {
                    m.pixels = pixels;
                }
                doc.touch();
            }
            (Some(pixels), _) => self.set_layer_pixels(layer, pixels)?,
            (None, _) => {}
        }
        Ok(())
    }

    fn gradient_result(&self, base: &TileGrid, start: (f64, f64), end: (f64, f64)) -> Result<TileGrid, SessionError> {
        let o = &self.paint;
        let (fg, bg) = (o.fg(), o.bg());
        let stops = [
            (0.0, [fg[0], fg[1], fg[2], 255]),
            (1.0, if o.gradient_to_transparent { [fg[0], fg[1], fg[2], 0] } else { [bg[0], bg[1], bg[2], 255] }),
        ];
        let kind = match o.gradient {
            GradientKindDto::Linear => GradientKind::Linear,
            GradientKindDto::Radial => GradientKind::Radial,
            GradientKindDto::Angular => GradientKind::Angular,
            GradientKindDto::Reflected => GradientKind::Reflected,
            GradientKindDto::Diamond => GradientKind::Diamond,
        };
        let painted = gradient(base, kind, start, end, &stops, o.opacity)?;
        Ok(match &self.entry()?.doc.selection {
            Some(sel) => through_selection(base, &painted, sel)?,
            None => painted,
        })
    }

    pub(super) fn paint_up(&mut self, _p: &Pointer, at: (f64, f64)) -> Result<(), SessionError> {
        let Some(stroke) = self.stroke.take() else { return Ok(()) };
        let (layer, target, tool) = (stroke.layer, stroke.target, stroke.tool);
        match stroke.kind {
            StrokeKind::Paint(s) => self.commit_pixels(layer, target, tool, s.base(), s.result().clone()),
            StrokeKind::Retouch(s) => self.commit_pixels(layer, target, tool, s.base(), s.result().clone()),
            StrokeKind::Liquify { state, base, .. } => {
                self.commit_pixels(layer, target, tool, &base, state.result().clone())
            }
            StrokeKind::TwoPoint { start, base } if tool == Tool::Gradient => {
                let result = self.gradient_result(&base, start, at)?;
                self.commit_pixels(layer, target, tool, &base, result)
            }
            StrokeKind::TwoPoint { start, base } => {
                // Pièce : la sélection glissée de `start` vers `at` est remplacée par ce qui s'y trouve.
                let Some(selection) = self.entry()?.doc.selection.clone() else {
                    return Err(SessionError::InvalidArgument("la pièce a besoin d'une sélection".into()));
                };
                let offset = ((at.0 - start.0).round() as i32, (at.1 - start.1).round() as i32);
                let result = patch(&base, &selection, offset, true)?;
                self.commit_pixels(layer, target, tool, &base, result)
            }
        }
    }

    /// Abandonne un trait en cours en restituant le calque d'avant.
    pub(super) fn paint_cancel(&mut self) {
        if let Some(stroke) = self.stroke.take() {
            match stroke.target {
                Target::Pixels => {}
                Target::NewLayer => {
                    if let Ok(e) = self.entry_mut() {
                        e.doc.layers.retain(|l| l.id != stroke.layer);
                        e.doc.touch();
                    }
                    return;
                }
                Target::Mask { created } => {
                    let StrokeKind::Paint(s) = stroke.kind else { return };
                    let _ = self.restore_mask(stroke.layer, created, s.base().clone());
                    return;
                }
            }
            let base = match stroke.kind {
                StrokeKind::Paint(s) => s.base().clone(),
                StrokeKind::Retouch(s) => s.base().clone(),
                StrokeKind::TwoPoint { base, .. } | StrokeKind::Liquify { base, .. } => base,
            };
            let _ = self.set_layer_pixels(stroke.layer, base);
        }
    }

    /// Remet le masque d'avant le trait.
    fn restore_mask(&mut self, layer: LayerId, created: bool, base: TileGrid) -> Result<(), SessionError> {
        let doc = &mut self.entry_mut()?.doc;
        let l = doc.layer_mut(layer)?;
        if created {
            l.mask = None;
        } else if let Some(m) = &mut l.mask {
            m.pixels = base;
        }
        doc.touch();
        Ok(())
    }

    /// Enregistre « avant → après » d'un calque en un seul état d'historique.
    fn commit_pixels(
        &mut self,
        layer: LayerId,
        target: Target,
        tool: Tool,
        before: &TileGrid,
        after: TileGrid,
    ) -> Result<(), SessionError> {
        match target {
            Target::Pixels => {}
            Target::NewLayer => {
                let e = self.entry_mut()?;
                let Some(i) = e.doc.layers.iter().position(|l| l.id == layer) else { return Ok(()) };
                let mut fresh = e.doc.layers.remove(i);
                e.doc.touch();
                if openpics_ops::place::visible_bounds(&after).is_some() {
                    fresh.pixels = after;
                    e.doc.execute(Box::new(AddLayer::new(i, fresh)))?;
                    e.active_layer = Some(layer);
                }
                return Ok(());
            }
            Target::Mask { created } => {
                self.restore_mask(layer, created, before.clone())?;
                let doc = &mut self.entry_mut()?.doc;
                if created {
                    doc.execute(Box::new(AddMask::with(tool_name(tool), layer, after)))?;
                } else if let Some(cmd) = ReplaceTiles::between_mask(tool_name(tool), layer, before, &after) {
                    doc.execute(Box::new(cmd))?;
                }
                return Ok(());
            }
        }
        let Some(cmd) = ReplaceTiles::between(tool_name(tool), layer, before, &after) else {
            return self.set_layer_pixels(layer, before.clone());
        };
        // L'`apply` écrit l'état « après » ; le `revert` restitue « avant ».
        self.entry_mut()?.doc.execute(Box::new(cmd))?;
        Ok(())
    }
}

/// Masque dont chaque pixel est opaque : on peut alors y peindre en noir et blanc comme sur une image.
fn opaque_mask(mask: &TileGrid) -> Result<TileGrid, SessionError> {
    let mut out = mask.clone();
    for ty in 0..mask.tiles_y() {
        for tx in 0..mask.tiles_x() {
            let key = TileKey { tx, ty };
            let tile = match mask.tile(key).map(|t| t.as_ref()) {
                None => Tile::Uniform([0, 0, 0, 255]),
                Some(Tile::Uniform(c)) => Tile::Uniform([c[0], c[0], c[0], 255]),
                Some(Tile::Pixels(px)) if px.chunks_exact(4).all(|p| p[3] == 255) => continue,
                Some(Tile::Pixels(px)) => {
                    Tile::from_pixels(px.chunks_exact(4).flat_map(|p| [p[0], p[0], p[0], 255]).collect())?
                }
            };
            out.set_tile(key, Some(std::sync::Arc::new(tile)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpics_core::ViewSettings;
    use openpics_core::shortcuts::Keymap;

    /// Document 100×100 blanc ; coordonnées de document = pixels du canvas − (350, 250).
    fn session() -> Session {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        s.new_document(None, 100, 100).unwrap();
        s
    }

    fn at(x: f64, y: f64) -> Pointer {
        Pointer { x: 350.0 + x, y: 250.0 + y, pressure: 1.0, ..Pointer::default() }
    }

    fn drag(s: &mut Session, pts: &[(f64, f64)]) {
        s.pointer_down(&at(pts[0].0, pts[0].1)).unwrap();
        for p in &pts[1..] {
            s.pointer_move(&at(p.0, p.1)).unwrap();
        }
        let last = pts[pts.len() - 1];
        s.pointer_up(&at(last.0, last.1)).unwrap();
    }

    fn px(s: &Session, x: u32, y: u32) -> [u8; 4] {
        s.render_state().document.unwrap().layers[0].pixels.get_pixel(x, y)
    }

    fn options(s: &mut Session, f: impl FnOnce(&mut PaintOptionsDto)) {
        let mut o = s.paint_options().clone();
        f(&mut o);
        s.set_paint_options(&o);
    }

    #[test]
    fn a_brush_stroke_is_one_undoable_history_entry() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "#ff0000".into();
            o.size = 10.0;
            o.hardness = 1.0;
            o.size_from_pressure = false;
        });
        s.set_tool(Tool::Brush);
        let before = s.snapshot().history.names.len();
        s.pointer_down(&at(20.0, 50.0)).unwrap();
        assert_eq!(px(&s, 20, 50), [255, 0, 0, 255], "le trait apparaît en direct");
        assert_eq!(s.snapshot().history.names.len(), before, "pas encore d'état d'historique");
        s.pointer_move(&at(60.0, 50.0)).unwrap();
        s.pointer_up(&at(60.0, 50.0)).unwrap();
        assert_eq!(px(&s, 40, 50), [255, 0, 0, 255]);
        let names = s.snapshot().history.names;
        assert_eq!(names.len(), before + 1);
        assert_eq!(names.last().unwrap(), "Pinceau");
        s.undo().unwrap();
        assert_eq!(px(&s, 40, 50), [255, 255, 255, 255]);
        s.redo().unwrap();
        assert_eq!(px(&s, 40, 50), [255, 0, 0, 255]);
    }

    #[test]
    fn a_pen_draws_with_its_pressure_and_erases_when_turned_over() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "#ff0000".into();
            o.size = 20.0;
            o.hardness = 1.0;
        });
        s.set_tool(Tool::Brush);
        let pen = |x: f64, y: f64, pressure: f32, eraser: bool| Pointer { pressure, eraser, ..at(x, y) };
        let mut stroke = |y: f64, pressure: f32, eraser: bool| {
            s.pointer_down(&pen(20.0, y, pressure, eraser)).unwrap();
            s.pointer_move(&pen(60.0, y, pressure, eraser)).unwrap();
            s.pointer_up(&pen(60.0, y, pressure, eraser)).unwrap();
            (0..100).filter(|&row| px(&s, 40, row) == [255, 0, 0, 255]).count()
        };
        let light = stroke(20.0, 0.25, false);
        assert!((3..=6).contains(&light), "{light}");
        let both = stroke(60.0, 1.0, false);
        assert!((17..=21).contains(&(both - light)), "{both}");
        assert_eq!(stroke(60.0, 1.0, true), light, "la gomme a retiré le gros trait");
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Gomme");
        assert_eq!(s.tool, Tool::Brush, "l'outil choisi ne change pas");
    }

    #[test]
    fn eraser_pencil_and_selection_confinement() {
        let mut s = session();
        options(&mut s, |o| {
            o.size = 20.0;
            o.hardness = 1.0;
            o.size_from_pressure = false;
        });
        s.set_tool(Tool::Eraser);
        drag(&mut s, &[(30.0, 30.0), (60.0, 30.0)]);
        assert_eq!(px(&s, 45, 30)[3], 0, "la gomme efface jusqu'à la transparence");
        s.undo().unwrap();
        s.set_tool(Tool::RectSelect);
        drag(&mut s, &[(0.0, 0.0), (50.0, 100.0)]);
        s.set_tool(Tool::Eraser);
        drag(&mut s, &[(30.0, 50.0), (80.0, 50.0)]);
        assert_eq!((px(&s, 40, 50)[3], px(&s, 70, 50)[3]), (0, 255), "le trait ne sort pas de la sélection");
    }

    #[test]
    fn locked_and_group_layers_refuse_painting_with_a_clear_message() {
        let mut s = session();
        s.set_tool(Tool::Brush);
        let id = s.snapshot().layers[0].id;
        let mut p = crate::dto::LayerPropsDto {
            name: "Arrière-plan".into(),
            visible: true,
            opacity: 1.0,
            fill: 1.0,
            blend: "normal".into(),
            locks: crate::dto::LocksDto { pixels: true, position: false, all: false },
            clip_to_below: false,
            isolated: true,
        };
        s.layer_set_props(id, &p).unwrap();
        assert!(s.pointer_down(&at(10.0, 10.0)).unwrap_err().to_string().contains("verrouillé"));
        p.locks.pixels = false;
        s.layer_set_props(id, &p).unwrap();
        let g = s.group_add().unwrap();
        s.layer_select(g).unwrap();
        s.set_tool(Tool::Eraser);
        assert!(s.pointer_down(&at(10.0, 10.0)).unwrap_err().to_string().contains("pixels"));
    }

    #[test]
    fn painting_over_a_text_adds_one_layer_and_escape_leaves_nothing() {
        let mut s = session();
        options(&mut s, |o| o.foreground = "#ff0000".into());
        s.text_add(50.0, 50.0).unwrap();
        let (n, h) = (s.snapshot().layers.len(), s.snapshot().history.names.len());
        s.set_tool(Tool::Brush);
        s.pointer_down(&at(10.0, 10.0)).unwrap();
        s.tool_cancel();
        assert_eq!((s.snapshot().layers.len(), s.snapshot().history.names.len()), (n, h));
        drag(&mut s, &[(10.0, 10.0), (20.0, 10.0)]);
        let snap = s.snapshot();
        assert_eq!((snap.layers.len(), snap.history.names.len()), (n + 1, h + 1), "une seule étape");
        assert_eq!(snap.active_layer_id, Some(snap.layers[0].id));
        drag(&mut s, &[(10.0, 30.0), (20.0, 30.0)]);
        assert_eq!(s.snapshot().layers.len(), n + 1, "le trait suivant reste sur le même calque");
        s.undo().unwrap();
        s.undo().unwrap();
        assert_eq!(s.snapshot().layers.len(), n);
    }

    #[test]
    fn mask_brushes_hide_and_bring_back_without_touching_pixels() {
        let mut s = session();
        options(&mut s, |o| {
            o.size = 20.0;
            o.hardness = 1.0;
            o.size_from_pressure = false;
        });
        s.set_tool(Tool::MaskReveal);
        assert!(s.pointer_down(&at(50.0, 50.0)).is_err(), "rien n'est encore caché");
        s.set_tool(Tool::MaskHide);
        s.pointer_down(&at(50.0, 50.0)).unwrap();
        s.tool_cancel();
        assert!(!s.snapshot().layers[0].has_mask, "Échap retire le masque créé par le trait");
        let shown =
            |s: &Session, x: usize, y: usize| s.render_state().document.unwrap().flatten_rgba8()[(y * 100 + x) * 4 + 3];
        drag(&mut s, &[(50.0, 50.0), (51.0, 50.0)]);
        assert_eq!((shown(&s, 50, 50), shown(&s, 90, 90)), (0, 255));
        assert_eq!(px(&s, 50, 50), [255; 4], "les pixels sont intacts");
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Cacher au pinceau");
        s.set_tool(Tool::MaskReveal);
        drag(&mut s, &[(50.0, 50.0), (51.0, 50.0)]);
        assert_eq!(shown(&s, 50, 50), 255);
        s.undo().unwrap();
        assert_eq!(shown(&s, 50, 50), 0);
        s.undo().unwrap();
        assert!(!s.snapshot().layers[0].has_mask);
    }

    #[test]
    fn alt_click_picks_a_colour_and_the_ring_follows_the_mouse() {
        let mut s = session();
        options(&mut s, |o| o.foreground = "#ff0000".into());
        s.set_tool(Tool::Brush);
        let n = s.snapshot().history.names.len();
        let p = Pointer { alt: true, ..at(50.0, 50.0) };
        s.pointer_down(&p).unwrap();
        s.pointer_up(&p).unwrap();
        assert_eq!(s.paint_options().foreground, "#ffffff");
        assert_eq!(s.snapshot().history.names.len(), n);
        s.pointer_move(&at(30.0, 40.0)).unwrap();
        let ring = s.render_state().overlay.unwrap().rings[0];
        assert_eq!(ring, ((30.0, 40.0), 10.0));
        s.pointer_leave();
        assert!(s.render_state().overlay.is_none());
    }

    #[test]
    fn cancelling_mid_stroke_restores_the_layer() {
        let mut s = session();
        options(&mut s, |o| o.foreground = "#00ff00".into());
        s.set_tool(Tool::Brush);
        s.pointer_down(&at(20.0, 20.0)).unwrap();
        s.pointer_move(&at(40.0, 20.0)).unwrap();
        assert_eq!(px(&s, 30, 20)[1], 255);
        let n = s.snapshot().history.names.len();
        s.tool_cancel();
        assert_eq!(px(&s, 30, 20), [255; 4]);
        assert_eq!(s.snapshot().history.names.len(), n);
        s.pointer_up(&at(40.0, 20.0)).unwrap(); // un relâchement tardif ne fait rien
        assert_eq!(px(&s, 30, 20), [255; 4]);
    }

    #[test]
    fn bucket_and_gradient_tools() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "#ff0000".into();
            o.background = "#0000ff".into();
            o.opacity = 1.0;
        });
        s.set_tool(Tool::Bucket);
        s.pointer_down(&at(10.0, 10.0)).unwrap();
        s.pointer_up(&at(10.0, 10.0)).unwrap();
        assert_eq!(px(&s, 90, 90), [255, 0, 0, 255]);
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Pot de peinture");
        s.set_tool(Tool::Gradient);
        drag(&mut s, &[(0.0, 50.0), (50.0, 50.0), (99.0, 50.0)]);
        let (left, right) = (px(&s, 2, 50), px(&s, 97, 50));
        assert!(left[0] > 240 && right[2] > 240, "rouge à gauche, bleu à droite : {left:?} {right:?}");
        s.undo().unwrap();
        assert_eq!(px(&s, 97, 50), [255, 0, 0, 255]);
        options(&mut s, |o| o.gradient_to_transparent = true);
        drag(&mut s, &[(0.0, 50.0), (99.0, 50.0)]);
        assert!(px(&s, 97, 50)[0] > 240, "vers la transparence : le fond rouge réapparaît à droite");
    }

    #[test]
    fn clone_needs_a_source_and_then_copies_with_a_fixed_offset() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "#ff0000".into();
            o.size = 10.0;
            o.hardness = 1.0;
            o.size_from_pressure = false;
        });
        s.set_tool(Tool::Brush);
        drag(&mut s, &[(20.0, 20.0), (22.0, 20.0)]);
        s.set_tool(Tool::CloneStamp);
        assert!(s.pointer_down(&at(70.0, 70.0)).unwrap_err().to_string().contains("Alt + clic"));
        s.pointer_down(&Pointer { alt: true, ..at(20.0, 20.0) }).unwrap(); // source
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Pinceau", "Alt + clic ne peint pas");
        drag(&mut s, &[(70.0, 70.0), (71.0, 70.0)]);
        assert_eq!(px(&s, 70, 70), [255, 0, 0, 255], "copié depuis (20, 20)");
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Tampon de duplication");
    }

    #[test]
    fn blur_spot_heal_and_patch() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "#000000".into();
            o.size = 12.0;
            o.hardness = 1.0;
            o.size_from_pressure = false;
        });
        s.set_tool(Tool::Brush);
        drag(&mut s, &[(50.0, 50.0), (51.0, 50.0)]);
        assert_eq!(px(&s, 50, 50), [0, 0, 0, 255]);
        s.set_tool(Tool::SpotHeal);
        s.pointer_down(&at(50.0, 50.0)).unwrap();
        s.pointer_up(&at(50.0, 50.0)).unwrap();
        assert!(px(&s, 50, 50)[0] > 200, "la tache est corrigée : {:?}", px(&s, 50, 50));
        s.set_tool(Tool::Patch);
        s.pointer_down(&at(10.0, 10.0)).unwrap();
        assert!(s.pointer_up(&at(30.0, 30.0)).unwrap_err().to_string().contains("sélection"));
        s.set_tool(Tool::Blur);
        let n = s.snapshot().history.names.len();
        drag(&mut s, &[(10.0, 10.0), (20.0, 10.0)]);
        assert_eq!(
            s.snapshot().history.names.len(),
            n,
            "flouter un aplat blanc ne change rien : pas d'état d'historique"
        );
    }

    #[test]
    fn liquify_pushes_pixels_as_one_undoable_stroke() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "#ff0000".into();
            o.size = 30.0;
            o.hardness = 1.0;
            o.size_from_pressure = false;
        });
        s.set_tool(Tool::Brush);
        drag(&mut s, &[(40.0, 50.0), (45.0, 50.0)]);
        options(&mut s, |o| {
            o.size = 50.0;
            o.opacity = 1.0;
            o.liquify_mode = crate::dto::LiquifyModeDto::Push;
        });
        s.set_tool(Tool::Liquify);
        assert_eq!(px(&s, 66, 50)[1], 255, "avant : le trait rouge s'arrête vers x = 60 (fond blanc)");
        let n = s.snapshot().history.names.len();
        drag(&mut s, &[(40.0, 50.0), (50.0, 50.0), (60.0, 50.0), (70.0, 50.0)]);
        assert!(px(&s, 66, 50)[1] < 150, "la matière rouge a été poussée vers la droite : {:?}", px(&s, 66, 50));
        let names = s.snapshot().history.names;
        assert_eq!((names.len(), names.last().unwrap().as_str()), (n + 1, "Fluidité"));
        s.undo().unwrap();
        assert_eq!(px(&s, 66, 50)[1], 255);
    }

    #[test]
    fn hostile_options_are_bounded() {
        let mut s = session();
        options(&mut s, |o| {
            o.foreground = "pas une couleur".into();
            o.size = f32::NAN;
            o.opacity = 7.0;
            o.flow = 0.0;
        });
        let o = s.paint_options();
        assert_eq!((o.foreground.as_str(), o.size, o.opacity, o.flow), ("#000000", 20.0, 1.0, 0.01));
    }
}
