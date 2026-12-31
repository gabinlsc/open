//! Outil Déplacer : on attrape un calque, on le bouge, on l'agrandit, on le tourne. Rien n'est perdu : une image
//! réduite ou sortie du cadre garde sa source (voir `openpics_core::placed`).

use std::sync::Arc;

use openpics_core::commands::SetLayers;
use openpics_core::placed::{Affine, IDENTITY, ImageModel};
use openpics_core::{Axis, DocId, EditOverlay, Layer, LayerId, LayerKind, PlacedMask, Size, TileGrid, Vec2};
use openpics_ops::place::{
    Pyramid, about, apply, invert, is_exact, mask_bounds, mul, place_mask, place_shape, place_text, rotation, scaling,
    translation, visible_bounds,
};

use super::tools::Pointer;
use super::{Session, SessionError};
use crate::dto::{AlignTo, FrameDto, Tool};

type Pt = (f64, f64);
/// Quadrilatère : haut-gauche, haut-droite, bas-droite, bas-gauche.
pub(super) type Quad = [Pt; 4];

/// Rayon de prise d'une poignée et distance d'aimantation, en pixels d'interface.
const GRAB_PX: f64 = 10.0;
const SNAP_PX: f64 = 7.0;
/// Distance entre le cadre et la poignée de rotation.
const KNOB_PX: f64 = 30.0;
/// En dessous de ce glissé, c'est un clic : on choisit, on ne déplace pas.
const MIN_DRAG_PX: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Grab {
    Body,
    Corner(usize),
    /// Milieu du haut, de la droite, du bas, de la gauche.
    Side(usize),
    Turn,
}

/// Forme du curseur au-dessus du canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorHint {
    Arrow,
    Hand,
    Cross,
    Move,
    Text,
    /// Double flèche, de l'horizontale en tournant : →, ↘, ↓, ↙.
    Resize(u8),
}

/// Un calque prêt à être transformé autant de fois qu'on veut depuis son état de départ.
pub(super) struct Placer {
    original: Layer,
    image: Option<(Pyramid, Affine)>,
    bounds: Option<(u32, u32, u32, u32)>,
}

impl Placer {
    pub(super) fn new(l: &Layer) -> Self {
        let image = match &l.kind {
            LayerKind::Raster => Some((Pyramid::new(l.pixels.clone()), IDENTITY)),
            LayerKind::Image(i) => Some((Pyramid::new(i.pixels.clone()), i.matrix)),
            _ => None,
        };
        let bounds = if l.is_raster() { visible_bounds(&l.pixels) } else { None };
        Placer { original: l.clone(), image, bounds }
    }

    /// Le calque de départ transformé par `m`, dans un document de taille `size`.
    pub(super) fn apply(&mut self, m: &Affine, size: Size) -> Result<Layer, SessionError> {
        let (w, h) = (size.width, size.height);
        let mut out = self.original.clone();
        let vector = match &self.original.kind {
            LayerKind::Text(t) => match place_text(t, m) {
                Some(t) => {
                    out.pixels = openpics_ops::text::render(&t, w, h).map_err(SessionError::InvalidArgument)?;
                    out.kind = LayerKind::Text(Box::new(t));
                    true
                }
                None => {
                    // Étiré ou retourné, un texte n'est plus un texte : on garde son image.
                    self.image.get_or_insert_with(|| (Pyramid::new(self.original.pixels.clone()), IDENTITY));
                    false
                }
            },
            LayerKind::Shape(v) => {
                let v = place_shape(v, m);
                out.pixels = openpics_ops::vector::render(&v, w, h)?;
                out.kind = LayerKind::Shape(Box::new(v));
                true
            }
            LayerKind::Group { .. } | LayerKind::Adjustment(_) => {
                out.pixels = TileGrid::new(w, h)?;
                true
            }
            LayerKind::Raster | LayerKind::Image(_) => false,
        };
        if let (false, Some((pyramid, matrix))) = (vector, &mut self.image) {
            let matrix = mul(m, matrix);
            out.pixels = pyramid.place(&matrix, w, h)?;
            // Copie exacte et entière : rien à garder de plus que les pixels.
            let whole = self.original.is_raster()
                && is_exact(&matrix)
                && self.bounds.is_none_or(|b| {
                    rect_quad(b)
                        .iter()
                        .map(|p| apply(&matrix, *p))
                        .all(|(x, y)| x >= 0.0 && y >= 0.0 && x <= f64::from(w) && y <= f64::from(h))
                });
            out.kind = if whole {
                LayerKind::Raster
            } else {
                LayerKind::Image(Box::new(ImageModel { pixels: pyramid.source().clone(), matrix }))
            };
        }
        if let (Some(mask), Some(old)) = (&mut out.mask, &self.original.mask) {
            let (source, matrix) = old.source();
            let matrix = mul(m, &matrix);
            mask.pixels = place_mask(source, &matrix, w, h)?;
            mask.placed = Some(Arc::new(PlacedMask { source: source.clone(), matrix, rendered: mask.pixels.clone() }));
        }
        Ok(out)
    }
}

pub(super) struct MoveDrag {
    grab: Grab,
    start: Pt,
    frame: Quad,
    items: Vec<Placer>,
    /// Lignes verticales et horizontales sur lesquelles se caler.
    targets: (Vec<f64>, Vec<f64>),
    matrix: Affine,
    smart: Vec<[Pt; 2]>,
    moved: bool,
}

/// Flèches du clavier : une suite d'appuis ne fait qu'une étape d'historique.
pub(super) struct Nudge {
    doc: DocId,
    revision: u64,
    layer: LayerId,
    total: Pt,
}

fn rect_quad(b: (u32, u32, u32, u32)) -> Quad {
    let (x0, y0, x1, y1) = (f64::from(b.0), f64::from(b.1), f64::from(b.2), f64::from(b.3));
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

pub(super) fn bbox(q: &[Pt]) -> (f64, f64, f64, f64) {
    q.iter()
        .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)))
}

fn box_quad(b: (f64, f64, f64, f64)) -> Quad {
    [(b.0, b.1), (b.2, b.1), (b.2, b.3), (b.0, b.3)]
}

fn mid(a: Pt, b: Pt) -> Pt {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

pub(super) fn quad_edges(q: &Quad) -> Vec<[Pt; 2]> {
    (0..4).map(|i| [q[i], q[(i + 1) % 4]]).collect()
}

fn inside(q: &Quad, p: Pt) -> bool {
    let s: Vec<f64> = (0..4)
        .map(|i| {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
        })
        .collect();
    s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
}

fn turned_box(c: Pt, w: f64, h: f64, deg: f64) -> Quad {
    let m = mul(&translation(c.0, c.1), &rotation(deg));
    [(-w / 2.0, -h / 2.0), (w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0)].map(|p| apply(&m, p))
}

/// Matrice qui envoie le repère du cadre (0..1, 0..1) sur le document.
fn basis(q: &Quad) -> Affine {
    let (o, x, y) = (q[0], q[1], q[3]);
    [[x.0 - o.0, y.0 - o.0, o.0], [x.1 - o.1, y.1 - o.1, o.1], [0.0, 0.0, 1.0]]
}

/// Cadre d'un calque : au plus près de ce qui se voit, tourné s'il l'est. `None` s'il n'a rien à montrer.
fn frame_of(l: &Layer) -> Option<Quad> {
    let clip = |b: (u32, u32, u32, u32), m: Option<(u32, u32, u32, u32)>| match m {
        Some(m) => {
            let r = (b.0.max(m.0), b.1.max(m.1), b.2.min(m.2), b.3.min(m.3));
            (r.0 < r.2 && r.1 < r.3).then_some(r)
        }
        None => Some(b),
    };
    let mask = l.mask.as_ref().filter(|m| m.enabled);
    match &l.kind {
        LayerKind::Raster => {
            let b = visible_bounds(&l.pixels)?;
            clip(b, mask.and_then(|m| mask_bounds(&m.pixels))).map(rect_quad)
        }
        LayerKind::Image(i) => {
            let b = visible_bounds(&i.pixels)?;
            let quad = |b| rect_quad(b).map(|p| apply(&i.matrix, p));
            match mask.map(|m| m.source()) {
                // Image et masque ont bougé ensemble : on recoupe avant la matrice, le cadre reste tourné.
                Some((source, matrix)) if matrix == i.matrix => clip(b, mask_bounds(source)).map(quad),
                Some(_) => {
                    let (q, m) = (bbox(&quad(b)), bbox(&rect_quad(mask.and_then(|m| mask_bounds(&m.pixels))?)));
                    let r = (q.0.max(m.0), q.1.max(m.1), q.2.min(m.2), q.3.min(m.3));
                    (r.0 < r.2 && r.1 < r.3).then(|| box_quad(r))
                }
                None => Some(quad(b)),
            }
        }
        LayerKind::Text(t) if t.path.is_none() && !t.text.trim().is_empty() => {
            let (w, h) = openpics_ops::text::block(t);
            let (w, h) = (f64::from(w), f64::from(h));
            let c = (f64::from(t.origin.0) + w / 2.0, f64::from(t.origin.1) + h / 2.0);
            Some(turned_box(c, w, h, f64::from(t.rotation)))
        }
        LayerKind::Text(_) => visible_bounds(&l.pixels).map(rect_quad),
        LayerKind::Shape(v) => {
            let b = v.bounds()?;
            let pad = v.stroke.map_or(0.0, |s| f64::from(s.width) / 2.0);
            Some(box_quad((b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad)))
        }
        LayerKind::Group { .. } | LayerKind::Adjustment(_) => None,
    }
}

impl Session {
    /// Pixels de document pour `px` pixels d'interface, au zoom actuel.
    pub(super) fn reach(&self, px: f64) -> f64 {
        px * self.ui_scale / self.viewport().zoom.max(1e-6)
    }

    pub fn set_ui_scale(&mut self, scale: f64) {
        if scale.is_finite() {
            self.ui_scale = scale.clamp(0.5, 4.0);
        }
    }

    pub fn ui_scale(&self) -> f64 {
        self.ui_scale
    }

    /// Calques qui bougent avec `id` : lui-même, le contenu d'un groupe, ses calques liés.
    fn moving_set(&self, id: LayerId) -> Result<Vec<LayerId>, SessionError> {
        let doc = &self.entry()?.doc;
        let link = doc.layer(id)?.link;
        let roots: Vec<LayerId> =
            doc.layers.iter().filter(|l| l.id == id || (link.is_some() && l.link == link)).map(|l| l.id).collect();
        Ok(doc.layers.iter().map(|l| l.id).filter(|l| roots.iter().any(|r| doc.is_ancestor_or_self(*r, *l))).collect())
    }

    /// Cadre du calque actif (celui de tout son contenu pour un groupe), gardé tant que le document n'a pas changé.
    pub(super) fn active_frame(&self) -> Option<Quad> {
        self.content_frame().filter(|q| !self.is_ground(q))
    }

    /// La photo du fond : elle remplit la toile, tout en bas. Hors du mode Expert, elle ne bouge pas, sinon un geste
    /// de travers découvrirait du vide derrière elle.
    fn is_ground(&self, frame: &Quad) -> bool {
        let Ok(e) = self.entry() else { return false };
        let size = e.doc.size();
        let whole = rect_quad((0, 0, size.width, size.height));
        !self.expert
            && e.doc.layers.first().is_some_and(|l| Some(l.id) == e.active_layer && matches!(l.kind, LayerKind::Raster))
            && frame.iter().zip(&whole).all(|(a, b)| dist(*a, *b) < 0.5)
    }

    fn content_frame(&self) -> Option<Quad> {
        let e = self.entry().ok()?;
        let id = e.active_layer?;
        let key = (e.doc.id, e.doc.revision(), id);
        if let Some((k, q)) = *self.frame_cache.borrow() {
            if k == key {
                return q;
            }
        }
        let layer = e.doc.layer(id).ok()?;
        let q = if layer.is_group() {
            let quads: Vec<Quad> = e
                .doc
                .layers
                .iter()
                .filter(|l| l.visible && l.id != id && e.doc.is_ancestor_or_self(id, l.id))
                .filter_map(frame_of)
                .collect();
            (!quads.is_empty()).then(|| box_quad(bbox(&quads.concat())))
        } else {
            frame_of(layer)
        };
        *self.frame_cache.borrow_mut() = Some((key, q));
        q
    }

    /// Position, taille et rotation du calque actif, telles qu'on les saisit au clavier.
    pub fn frame_dto(&self) -> Option<FrameDto> {
        let q = self
            .move_drag
            .as_ref()
            .map_or_else(|| self.active_frame(), |d| Some(d.frame.map(|p| apply(&d.matrix, p))))?;
        let (w, h) = (dist(q[0], q[1]), dist(q[0], q[3]));
        let c = mid(q[0], q[2]);
        let turn = (q[1].1 - q[0].1).atan2(q[1].0 - q[0].0).to_degrees();
        Some(FrameDto { x: c.0 - w / 2.0, y: c.1 - h / 2.0, width: w, height: h, rotation: turn })
    }

    /// Poignées utiles à la taille actuelle du cadre : trop petites, elles se marcheraient dessus.
    fn handles(&self, q: &Quad) -> Vec<(Grab, Pt)> {
        let small = |a: Pt, b: Pt| dist(a, b) < self.reach(54.0);
        let text = self.active_kind(|l| l.text().is_some());
        let mut out: Vec<(Grab, Pt)> = (0..4).map(|i| (Grab::Corner(i), q[i])).collect();
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            // Un texte s'élargit (ses lignes se replacent) mais ne s'étire pas en hauteur.
            if !small(a, b) && !(text && i % 2 == 0) {
                out.push((Grab::Side(i), mid(a, b)));
            }
        }
        out.push((Grab::Turn, self.knob(q)));
        out
    }

    fn knob(&self, q: &Quad) -> Pt {
        let (top, down) = (mid(q[0], q[1]), mid(q[3], q[2]));
        let len = dist(top, down).max(1e-6);
        let r = self.reach(KNOB_PX);
        (top.0 + (top.0 - down.0) / len * r, top.1 + (top.1 - down.1) / len * r)
    }

    fn active_kind(&self, f: impl Fn(&Layer) -> bool) -> bool {
        self.entry().is_ok_and(|e| e.active_layer.and_then(|a| e.doc.layer(a).ok()).is_some_and(f))
    }

    pub(super) fn move_overlay(&self) -> Option<EditOverlay> {
        if self.tool != Tool::Move || self.filter_preview.is_some() {
            return None;
        }
        let (quad, smart) = match &self.move_drag {
            Some(d) => (d.frame.map(|p| apply(&d.matrix, p)), d.smart.clone()),
            None => (self.active_frame()?, Vec::new()),
        };
        let mut ov = EditOverlay { segments: quad_edges(&quad), smart, ..EditOverlay::default() };
        // Pendant le geste, seul le cadre reste : les poignées cacheraient l'image.
        if self.move_drag.is_none() {
            for (grab, p) in self.handles(&quad) {
                if grab == Grab::Turn {
                    ov.segments.push([mid(quad[0], quad[1]), p]);
                    ov.knobs.push(p);
                } else {
                    ov.anchors.push(p);
                }
            }
        }
        Some(ov)
    }

    fn grab_at(&self, at: Pt) -> Option<Grab> {
        let q = self.active_frame()?;
        let r = self.reach(GRAB_PX);
        self.handles(&q)
            .into_iter()
            .map(|(g, p)| (g, dist(p, at)))
            .filter(|(_, d)| *d <= r)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(g, _)| g)
    }

    /// Calque visible le plus haut qui montre quelque chose à cet endroit.
    pub(super) fn layer_at(&self, at: Pt) -> Option<LayerId> {
        let doc = &self.entry().ok()?.doc;
        let size = doc.size();
        if at.0 < 0.0 || at.1 < 0.0 || at.0 >= f64::from(size.width) || at.1 >= f64::from(size.height) {
            return None;
        }
        let (x, y) = (at.0 as u32, at.1 as u32);
        let shown = |l: &Layer| {
            let mut cur = Some(l.id);
            while let Some(id) = cur {
                let Ok(l) = doc.layer(id) else { return false };
                if !l.visible {
                    return false;
                }
                cur = l.group;
            }
            true
        };
        let hit = |l: &Layer| {
            let masked = l.mask.as_ref().is_some_and(|m| m.enabled && m.pixels.get_pixel(x, y)[0] < 16);
            if !l.has_pixels() || masked || l.locks.blocks_moving() || !shown(l) {
                return false;
            }
            // Entre les lettres d'un texte, on vise quand même le texte.
            l.pixels.get_pixel(x, y)[3] >= 16 || (l.text().is_some() && frame_of(l).is_some_and(|q| inside(&q, at)))
        };
        doc.layers.iter().rev().find(|l| hit(l)).map(|l| l.id)
    }

    pub(super) fn move_down(&mut self, at: Pt) -> Result<(), SessionError> {
        let mut grab = self.grab_at(at);
        if grab.is_none() {
            // Dans un groupe choisi, cliquer sur son contenu déplace le groupe entier.
            let hit = self.layer_at(at);
            let e = self.entry()?;
            let within = |a: LayerId| hit.is_some_and(|h| e.doc.is_ancestor_or_self(a, h));
            if !e.active_layer.is_some_and(within) {
                match hit {
                    Some(id) => self.entry_mut()?.active_layer = Some(id),
                    None if !self.active_frame().is_some_and(|q| inside(&q, at)) => return Ok(()),
                    None => {}
                }
            }
            grab = Some(Grab::Body);
        }
        let (Some(grab), Some(frame)) = (grab, self.active_frame()) else { return Ok(()) };
        let id = self.active_layer_id()?;
        let items = self.placers(id)?;
        let targets = self.snap_targets(id)?;
        self.move_drag = Some(MoveDrag {
            grab,
            start: at,
            frame,
            items,
            targets,
            matrix: IDENTITY,
            smart: Vec::new(),
            moved: false,
        });
        Ok(())
    }

    pub(super) fn active_layer_id(&self) -> Result<LayerId, SessionError> {
        self.entry()?.active_layer.ok_or_else(|| SessionError::InvalidArgument("aucun calque sélectionné".into()))
    }

    /// Prépare les calques qui bougent avec `id`, ou dit pourquoi ils ne peuvent pas.
    fn placers(&self, id: LayerId) -> Result<Vec<Placer>, SessionError> {
        let set = self.moving_set(id)?;
        let doc = &self.entry()?.doc;
        let mut out = Vec::new();
        for id in set {
            let l = doc.layer(id)?;
            if l.locks.blocks_moving() {
                return Err(openpics_core::CoreError::LayerLocked(l.name.clone()).into());
            }
            if l.has_pixels() || l.mask.is_some() {
                out.push(Placer::new(l));
            }
        }
        if out.is_empty() {
            return Err(SessionError::InvalidArgument("ce calque n'a rien à déplacer".into()));
        }
        Ok(out)
    }

    fn snap_targets(&self, moving: LayerId) -> Result<(Vec<f64>, Vec<f64>), SessionError> {
        /// Au-delà, chercher des alignements avec chaque calque coûterait plus qu'il n'aide.
        const MAX_LAYERS: usize = 24;
        let set = self.moving_set(moving)?;
        let doc = &self.entry()?.doc;
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        if !self.settings.snap_enabled {
            return Ok((xs, ys));
        }
        if self.settings.snap_to_bounds {
            let (w, h) = (f64::from(doc.size().width), f64::from(doc.size().height));
            xs.extend([0.0, w / 2.0, w]);
            ys.extend([0.0, h / 2.0, h]);
            for l in doc.layers.iter().rev().filter(|l| l.visible && !set.contains(&l.id)).take(MAX_LAYERS) {
                if let Some(q) = frame_of(l) {
                    let b = bbox(&q);
                    xs.extend([b.0, (b.0 + b.2) / 2.0, b.2]);
                    ys.extend([b.1, (b.1 + b.3) / 2.0, b.3]);
                }
            }
        }
        if self.settings.snap_to_guides && self.settings.show_guides {
            for g in &doc.guides {
                if g.axis == Axis::Vertical { xs.push(g.position) } else { ys.push(g.position) }
            }
        }
        Ok((xs, ys))
    }

    pub(super) fn move_move(&mut self, p: &Pointer, at: Pt) -> Result<(), SessionError> {
        let Some(mut d) = self.move_drag.take() else { return Ok(()) };
        d.moved |= dist(d.start, at) >= self.reach(MIN_DRAG_PX);
        let result = if d.moved { self.drag_to(&mut d, p, at) } else { Ok(()) };
        self.move_drag = Some(d);
        result
    }

    fn drag_to(&mut self, d: &mut MoveDrag, p: &Pointer, at: Pt) -> Result<(), SessionError> {
        d.smart.clear();
        if let (Grab::Side(side), true) = (d.grab, d.items.len() == 1 && d.items[0].original.text().is_some()) {
            return self.widen_text(d, side, at);
        }
        d.matrix = match d.grab {
            Grab::Body => self.slide(d, p.shift, at),
            Grab::Corner(_) | Grab::Side(_) => stretch(d, p, at),
            Grab::Turn => turn(&d.frame, d.start, at, p.shift),
        };
        let size = self.entry()?.doc.size();
        let mut done = Vec::with_capacity(d.items.len());
        for item in &mut d.items {
            done.push(item.apply(&d.matrix, size)?);
        }
        self.show_layers(done)
    }

    /// Montre des calques modifiés sans rien écrire dans l'historique.
    fn show_layers(&mut self, layers: Vec<Layer>) -> Result<(), SessionError> {
        let doc = &mut self.entry_mut()?.doc;
        for l in layers {
            let id = l.id;
            *doc.layer_mut(id)? = l;
        }
        doc.touch();
        Ok(())
    }

    fn slide(&self, d: &mut MoveDrag, straight: bool, at: Pt) -> Affine {
        let (mut dx, mut dy) = ((at.0 - d.start.0).round(), (at.1 - d.start.1).round());
        let lock = |a: f64, b: f64| straight && a.abs() < b.abs();
        let (fix_x, fix_y) = (lock(dx, dy), lock(dy, dx));
        if fix_x {
            dx = 0.0;
        }
        if fix_y {
            dy = 0.0;
        }
        let b = bbox(&d.frame);
        let tol = self.reach(SNAP_PX);
        let snap = |targets: &[f64], edges: [f64; 3], delta: f64| {
            targets
                .iter()
                .flat_map(|t| edges.iter().map(move |e| (t - (e + delta), *t)))
                .filter(|(gap, _)| gap.abs() <= tol)
                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
        };
        let far = 1e6;
        if !fix_x {
            if let Some((gap, line)) = snap(&d.targets.0, [b.0, (b.0 + b.2) / 2.0, b.2], dx) {
                dx += gap;
                d.smart.push([(line, -far), (line, far)]);
            }
        }
        if !fix_y {
            if let Some((gap, line)) = snap(&d.targets.1, [b.1, (b.1 + b.3) / 2.0, b.3], dy) {
                dy += gap;
                d.smart.push([(-far, line), (far, line)]);
            }
        }
        translation(dx, dy)
    }

    /// Élargit le bloc d'un texte : les lignes se replacent, la taille des lettres ne change pas.
    fn widen_text(&mut self, d: &mut MoveDrag, side: usize, at: Pt) -> Result<(), SessionError> {
        let Some(t) = d.items[0].original.text().cloned() else { return Ok(()) };
        let q = d.frame;
        let u = (q[1].0 - q[0].0, q[1].1 - q[0].1);
        let w0 = u.0.hypot(u.1).max(1e-6);
        let along = ((at.0 - d.start.0) * u.0 + (at.1 - d.start.1) * u.1) / w0;
        let w = (w0 + if side == 1 { along } else { -along }).max(f64::from(t.size) * 0.6);
        let mut out = t.clone();
        out.box_width = Some(w as f32);
        let (bw, bh) = openpics_ops::text::block(&out);
        let (bw, bh) = (f64::from(bw), f64::from(bh));
        // Le bord opposé ne bouge pas, même si le bloc est tourné.
        let r = rotation(f64::from(t.rotation));
        let (corner, half) = if side == 1 { (q[0], bw / 2.0) } else { (q[1], -bw / 2.0) };
        let v = apply(&r, (half, bh / 2.0));
        let c = (corner.0 + v.0, corner.1 + v.1);
        out.origin = ((c.0 - bw / 2.0) as f32, (c.1 - bh / 2.0) as f32);
        let out = out.sanitized();
        let size = self.entry()?.doc.size();
        let mut layer = d.items[0].original.clone();
        layer.pixels =
            openpics_ops::text::render(&out, size.width, size.height).map_err(SessionError::InvalidArgument)?;
        layer.kind = LayerKind::Text(Box::new(out));
        d.matrix = mul(&basis(&turned_box(c, bw, bh, f64::from(t.rotation))), &invert(&basis(&q)).unwrap_or(IDENTITY));
        self.show_layers(vec![layer])
    }

    pub(super) fn move_up(&mut self) -> Result<(), SessionError> {
        let Some(d) = self.move_drag.take() else { return Ok(()) };
        if !d.moved {
            return Ok(());
        }
        let name = match d.grab {
            Grab::Body => "Déplacer",
            Grab::Corner(_) | Grab::Side(_) => "Redimensionner",
            Grab::Turn => "Tourner",
        };
        self.commit_shown(name, d.items.into_iter().map(|i| i.original).collect())
    }

    /// Transforme ce qui est montré en une étape d'historique : on remet l'avant, puis on exécute l'après.
    fn commit_shown(&mut self, name: &str, before: Vec<Layer>) -> Result<(), SessionError> {
        let doc = &mut self.entry_mut()?.doc;
        let mut after = Vec::with_capacity(before.len());
        for l in before {
            let id = l.id;
            after.push(std::mem::replace(doc.layer_mut(id)?, l));
        }
        doc.execute(Box::new(SetLayers::new(name, after)))?;
        Ok(())
    }

    pub(super) fn move_cancel(&mut self) {
        if let Some(d) = self.move_drag.take() {
            let _ = self.show_layers(d.items.into_iter().map(|i| i.original).collect());
        }
    }

    /// Applique une matrice au calque actif (et à ce qui bouge avec lui), en une étape.
    pub(super) fn place_active(&mut self, name: &str, m: &Affine) -> Result<(), SessionError> {
        self.filter_cancel();
        self.move_cancel();
        let id = self.active_layer_id()?;
        let size = self.entry()?.doc.size();
        let mut items = self.placers(id)?;
        let after = items.iter_mut().map(|i| i.apply(m, size)).collect::<Result<Vec<_>, _>>()?;
        self.entry_mut()?.doc.execute(Box::new(SetLayers::new(name, after)))?;
        Ok(())
    }

    /// Flèches du clavier.
    pub fn layer_nudge(&mut self, dx: f64, dy: f64) -> Result<(), SessionError> {
        if !(dx.is_finite() && dy.is_finite()) || dx.abs().max(dy.abs()) > 1e4 {
            return Err(SessionError::InvalidArgument("déplacement hors limites".into()));
        }
        let layer = self.active_layer_id()?;
        if self.content_frame().is_some_and(|q| self.is_ground(&q)) {
            return Ok(());
        }
        let mut total = (dx, dy);
        if let Some(n) = self.nudge.take() {
            let doc = &mut self.entry_mut()?.doc;
            if n.doc == doc.id && n.revision == doc.revision() && n.layer == layer {
                doc.undo()?;
                total = (n.total.0 + dx, n.total.1 + dy);
            }
        }
        if total != (0.0, 0.0) {
            self.place_active("Déplacer", &translation(total.0, total.1))?;
        }
        let doc = &self.entry()?.doc;
        self.nudge = (total != (0.0, 0.0)).then_some(Nudge { doc: doc.id, revision: doc.revision(), layer, total });
        Ok(())
    }

    /// Place le calque actif à une position, une taille et une rotation saisies au clavier.
    pub fn layer_set_frame(&mut self, f: &FrameDto) -> Result<(), SessionError> {
        let ok = |v: f64, lo: f64, hi: f64| v.is_finite() && (lo..=hi).contains(&v);
        if !ok(f.x, -1e6, 1e6) || !ok(f.y, -1e6, 1e6) || !ok(f.width, 1.0, 1e6) || !ok(f.height, 1.0, 1e6) {
            return Err(SessionError::InvalidArgument("position ou taille hors limites".into()));
        }
        if !ok(f.rotation, -360.0, 360.0) {
            return Err(SessionError::InvalidArgument("rotation hors limites".into()));
        }
        let q = self.active_frame().ok_or_else(nothing_to_place)?;
        let c = (f.x + f.width / 2.0, f.y + f.height / 2.0);
        let back = invert(&basis(&q)).ok_or_else(nothing_to_place)?;
        let mut m = mul(&basis(&turned_box(c, f.width, f.height, f.rotation)), &back);
        // Un texte grandit sans se déformer : des arrondis de saisie ne doivent pas le figer en image.
        if self.active_kind(|l| l.text().is_some()) {
            let k = dist(turned_box(c, f.width, f.height, 0.0)[0], c) / dist(q[0], mid(q[0], q[2])).max(1e-6);
            let old = mid(q[0], q[2]);
            let turn = f.rotation - self.frame_dto().map_or(0.0, |d| d.rotation);
            m = mul(&translation(c.0, c.1), &mul(&rotation(turn), &mul(&scaling(k, k), &translation(-old.0, -old.1))));
        }
        self.place_active("Placer le calque", &m)
    }

    /// Range le calque actif par rapport à l'image : bords, centre, ou en la remplissant.
    pub fn layer_align(&mut self, to: AlignTo) -> Result<(), SessionError> {
        let q = self.active_frame().ok_or_else(nothing_to_place)?;
        let (x0, y0, x1, y1) = bbox(&q);
        let size = self.entry()?.doc.size();
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let m = match to {
            AlignTo::Left => translation((-x0).round(), 0.0),
            AlignTo::CenterX => translation((w / 2.0 - cx).round(), 0.0),
            AlignTo::Right => translation((w - x1).round(), 0.0),
            AlignTo::Top => translation(0.0, (-y0).round()),
            AlignTo::CenterY => translation(0.0, (h / 2.0 - cy).round()),
            AlignTo::Bottom => translation(0.0, (h - y1).round()),
            AlignTo::Fill | AlignTo::Fit => {
                let (kx, ky) = (w / (x1 - x0).max(1e-6), h / (y1 - y0).max(1e-6));
                let k = if to == AlignTo::Fill { kx.max(ky) } else { kx.min(ky) };
                mul(&translation(w / 2.0 - cx, h / 2.0 - cy), &about(&scaling(k, k), cx, cy))
            }
            AlignTo::FlipH => about(&scaling(-1.0, 1.0), cx, cy),
            AlignTo::FlipV => about(&scaling(1.0, -1.0), cx, cy),
        };
        let name = match to {
            AlignTo::Fill => "Remplir l'image",
            AlignTo::Fit => "Ajuster à l'image",
            AlignTo::FlipH | AlignTo::FlipV => "Retourner le calque",
            _ => "Aligner",
        };
        self.place_active(name, &m)
    }

    /// Curseur à montrer à cet endroit du canvas (pixels d'écran).
    pub fn cursor_hint(&self, at: Vec2) -> CursorHint {
        if self.pan_modifier || self.tool == Tool::Hand {
            return CursorHint::Hand;
        }
        let d = self.viewport().screen_to_doc(at);
        let p = (d.x, d.y);
        match self.tool {
            Tool::Text => CursorHint::Text,
            Tool::Move => {
                let Some(q) = self.active_frame() else { return CursorHint::Arrow };
                match self.grab_at(p) {
                    Some(Grab::Turn) => CursorHint::Hand,
                    Some(g @ (Grab::Corner(_) | Grab::Side(_))) => {
                        let h = match g {
                            Grab::Corner(i) => q[i],
                            Grab::Side(i) => mid(q[i], q[(i + 1) % 4]),
                            _ => p,
                        };
                        CursorHint::Resize(octant(mid(q[0], q[2]), h))
                    }
                    _ if inside(&q, p) || self.layer_at(p).is_some() => CursorHint::Move,
                    _ => CursorHint::Arrow,
                }
            }
            Tool::Crop => self.crop_cursor(p),
            _ => CursorHint::Cross,
        }
    }
}

fn nothing_to_place() -> SessionError {
    SessionError::InvalidArgument("ce calque n'a rien à déplacer".into())
}

/// Direction de `c` vers `p`, au huitième de tour près et sans distinguer les deux sens.
pub(super) fn octant(c: Pt, p: Pt) -> u8 {
    let a = (p.1 - c.1).atan2(p.0 - c.0).to_degrees();
    ((a / 45.0).round() as i32).rem_euclid(4) as u8
}

/// Agrandit depuis une poignée. Un coin garde les proportions (Maj les libère) ; Alt part du centre.
fn stretch(d: &MoveDrag, p: &Pointer, at: Pt) -> Affine {
    let q = &d.frame;
    let to = basis(q);
    let Some(from) = invert(&to) else { return IDENTITY };
    // Dans le repère du cadre : la poignée prise, le point fixe, et où le pointeur l'emmène.
    let handle: Pt = match d.grab {
        Grab::Corner(i) => [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)][i],
        Grab::Side(i) => [(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)][i],
        _ => return IDENTITY,
    };
    let fixed = if p.alt { (0.5, 0.5) } else { (1.0 - handle.0, 1.0 - handle.1) };
    let (a, b) = (apply(&from, d.start), apply(&from, at));
    let moved = (handle.0 + b.0 - a.0, handle.1 + b.1 - a.1);
    let (w, h) = (dist(q[0], q[1]).max(1e-6), dist(q[0], q[3]).max(1e-6));
    // Jamais plus petit que 4 pixels : au-delà, on ne pourrait plus rattraper le calque.
    let (min_x, min_y) = ((4.0 / w).min(1.0), (4.0 / h).min(1.0));
    let ratio = |m: f64, h: f64, f: f64| if (h - f).abs() < 1e-9 { 1.0 } else { (m - f) / (h - f) };
    let (mut sx, mut sy) = (ratio(moved.0, handle.0, fixed.0), ratio(moved.1, handle.1, fixed.1));
    if matches!(d.grab, Grab::Corner(_)) {
        let text = d.items.iter().any(|i| i.original.text().is_some());
        if !p.shift || text {
            // Projection sur la diagonale : le coin suit le pointeur au plus près sans déformer.
            let (vx, vy) = ((handle.0 - fixed.0) * w, (handle.1 - fixed.1) * h);
            let k = (sx * vx * vx + sy * vy * vy) / (vx * vx + vy * vy);
            (sx, sy) = (k.max(min_x.max(min_y)), k.max(min_x.max(min_y)));
        }
    }
    let s = about(&scaling(sx.max(min_x), sy.max(min_y)), fixed.0, fixed.1);
    mul(&to, &mul(&s, &from))
}

/// Tourne autour du centre. Maj : par pas de 15° ; sinon on accroche en douceur les angles droits.
fn turn(q: &Quad, start: Pt, at: Pt, steps: bool) -> Affine {
    let c = mid(q[0], q[2]);
    let angle = |p: Pt| (p.1 - c.1).atan2(p.0 - c.0).to_degrees();
    let now = (q[1].1 - q[0].1).atan2(q[1].0 - q[0].0).to_degrees();
    let mut to = now + angle(at) - angle(start);
    if steps {
        to = (to / 15.0).round() * 15.0;
    } else if (to - (to / 90.0).round() * 90.0).abs() < 2.0 {
        to = (to / 90.0).round() * 90.0;
    }
    about(&rotation(to - now), c.0, c.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpics_core::ViewSettings;
    use openpics_core::shortcuts::Keymap;

    /// Image 200×200 blanche avec un carré rouge 40×40 en (20, 20) sur son propre calque ; 1 pixel = 1 pixel d'écran.
    fn session() -> (Session, u64) {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        s.new_document(None, 200, 200).unwrap();
        let mut g = TileGrid::new(200, 200).unwrap();
        for y in 20..60 {
            for x in 20..60 {
                g.put_pixel(x, y, [255, 0, 0, 255]);
            }
        }
        let id = s.insert_layer("Carré".into(), LayerKind::Raster, g).unwrap();
        s.set_tool(Tool::Move);
        (s, id)
    }

    fn at(x: f64, y: f64) -> Pointer {
        Pointer { x: 300.0 + x, y: 200.0 + y, pressure: 1.0, ..Pointer::default() }
    }

    fn drag_with(s: &mut Session, a: Pt, b: Pt, shift: bool, alt: bool) {
        let p = |q: Pt| Pointer { shift, alt, ..at(q.0, q.1) };
        s.pointer_down(&p(a)).unwrap();
        s.pointer_move(&p(mid(a, b))).unwrap();
        s.pointer_move(&p(b)).unwrap();
        s.pointer_up(&p(b)).unwrap();
    }

    fn drag(s: &mut Session, a: Pt, b: Pt) {
        drag_with(s, a, b, false, false);
    }

    fn frame(s: &Session) -> [i64; 5] {
        let f = s.snapshot().frame.unwrap();
        [f.x, f.y, f.width, f.height, f.rotation].map(|v| v.round() as i64)
    }

    fn free(s: &mut Session) {
        s.settings.snap_enabled = false;
    }

    #[test]
    fn the_photo_underneath_stays_put_unless_expert() {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        s.expert = false;
        s.new_document(None, 200, 200).unwrap();
        s.set_tool(Tool::Move);
        free(&mut s);
        assert!(s.snapshot().frame.is_none());
        let n = s.snapshot().history.names.len();
        drag(&mut s, (40.0, 40.0), (71.0, 52.0));
        s.layer_nudge(3.0, 0.0).unwrap();
        assert_eq!(s.snapshot().history.names.len(), n);
        s.expert = true;
        drag(&mut s, (40.0, 40.0), (71.0, 52.0));
        assert_eq!(s.snapshot().history.names[n..], ["Déplacer"]);
    }

    #[test]
    fn dragging_moves_in_one_step_and_undo_puts_it_back() {
        let (mut s, id) = session();
        free(&mut s);
        assert_eq!(frame(&s), [20, 20, 40, 40, 0]);
        let n = s.snapshot().history.names.len();
        drag(&mut s, (40.0, 40.0), (71.0, 52.0));
        assert_eq!(frame(&s), [51, 32, 40, 40, 0]);
        assert_eq!(s.snapshot().history.names[n..], ["Déplacer"]);
        s.undo().unwrap();
        assert_eq!(frame(&s), [20, 20, 40, 40, 0]);
        drag(&mut s, (40.0, 40.0), (41.0, 40.0));
        assert_eq!(s.snapshot().history.position, n, "un clic tremblé ne déplace rien");
        assert_eq!(s.snapshot().active_layer_id, Some(id));
    }

    #[test]
    fn a_layer_dragged_out_of_the_image_comes_back_whole() {
        let (mut s, id) = session();
        free(&mut s);
        drag(&mut s, (40.0, 40.0), (-20.0, 40.0));
        assert_eq!(frame(&s), [-40, 20, 40, 40, 0]);
        drag(&mut s, (-20.0, 40.0), (40.0, 40.0));
        let doc = s.render_state().document.unwrap();
        let l = doc.layer(LayerId(id)).unwrap();
        assert_eq!((l.pixels.get_pixel(20, 20), l.pixels.get_pixel(59, 59)), ([255, 0, 0, 255], [255, 0, 0, 255]));
        assert_eq!(l.pixels.get_pixel(19, 20)[3], 0);
    }

    #[test]
    fn clicking_picks_the_layer_under_the_mouse_and_escape_cancels_a_drag() {
        let (mut s, id) = session();
        free(&mut s);
        let bg = s.snapshot().layers[1].id;
        s.pointer_down(&at(150.0, 150.0)).unwrap();
        s.pointer_up(&at(150.0, 150.0)).unwrap();
        assert_eq!(s.snapshot().active_layer_id, Some(bg));
        s.pointer_down(&at(40.0, 40.0)).unwrap();
        assert_eq!(s.snapshot().active_layer_id, Some(id));
        s.pointer_move(&at(90.0, 90.0)).unwrap();
        s.tool_cancel();
        assert_eq!(frame(&s), [20, 20, 40, 40, 0]);
        s.pointer_up(&at(90.0, 90.0)).unwrap();
        assert_eq!(frame(&s), [20, 20, 40, 40, 0]);
    }

    #[test]
    fn corners_keep_proportions_and_scaling_down_loses_nothing() {
        let (mut s, id) = session();
        free(&mut s);
        drag(&mut s, (60.0, 60.0), (100.0, 100.0));
        assert_eq!(frame(&s), [20, 20, 80, 80, 0]);
        drag(&mut s, (100.0, 100.0), (30.0, 30.0));
        assert_eq!(frame(&s), [20, 20, 10, 10, 0]);
        s.layer_set_frame(&FrameDto { x: 20.0, y: 20.0, width: 40.0, height: 40.0, rotation: 0.0 }).unwrap();
        let doc = s.render_state().document.unwrap();
        let l = doc.layer(LayerId(id)).unwrap();
        assert_eq!((l.pixels.get_pixel(20, 20), l.pixels.get_pixel(19, 19)[3]), ([255, 0, 0, 255], 0), "bord net");
        drag_with(&mut s, (60.0, 60.0), (80.0, 100.0), true, false);
        assert_eq!(frame(&s), [20, 20, 60, 80, 0], "Maj libère les proportions");
        drag(&mut s, (80.0, 60.0), (100.0, 63.0));
        assert_eq!(frame(&s), [20, 20, 80, 80, 0], "un côté n'étire que dans son sens");
    }

    #[test]
    fn turning_snaps_to_right_angles_and_keeps_the_centre() {
        let (mut s, _) = session();
        free(&mut s);
        // Poignée à 30 px au-dessus du cadre ; un quart de tour à droite l'amène à droite du centre.
        drag(&mut s, (40.0, -10.0), (90.0, 41.0));
        assert_eq!(s.snapshot().history.names.last().unwrap(), "Tourner");
        assert_eq!(frame(&s), [20, 20, 40, 40, 0], "un quart de tour exact redonne un cadre droit");
        drag(&mut s, (40.0, -10.0), (75.0, 5.0));
        assert_eq!(frame(&s), [20, 20, 40, 40, 45]);
    }

    #[test]
    fn edges_stick_to_the_centre_and_show_a_line() {
        let (mut s, _) = session();
        s.pointer_down(&at(40.0, 40.0)).unwrap();
        s.pointer_move(&at(97.0, 150.0)).unwrap();
        assert_eq!(s.render_state().overlay.unwrap().smart.len(), 1);
        s.pointer_up(&at(97.0, 150.0)).unwrap();
        assert_eq!(frame(&s), [80, 130, 40, 40, 0], "centré à 3 pixels près");
    }

    #[test]
    fn arrows_merge_into_one_step() {
        let (mut s, _) = session();
        let n = s.snapshot().history.names.len();
        for _ in 0..5 {
            s.layer_nudge(1.0, 0.0).unwrap();
        }
        s.layer_nudge(0.0, 10.0).unwrap();
        assert_eq!((frame(&s), s.snapshot().history.names.len()), ([25, 30, 40, 40, 0], n + 1));
        s.undo().unwrap();
        assert_eq!(frame(&s), [20, 20, 40, 40, 0]);
    }

    #[test]
    fn aligning_and_filling() {
        let (mut s, _) = session();
        s.layer_align(AlignTo::Right).unwrap();
        s.layer_align(AlignTo::CenterY).unwrap();
        assert_eq!(frame(&s), [160, 80, 40, 40, 0]);
        s.layer_align(AlignTo::Fill).unwrap();
        assert_eq!(frame(&s), [0, 0, 200, 200, 0]);
    }

    #[test]
    fn texts_and_shapes_stay_editable_and_groups_move_together() {
        let (mut s, id) = session();
        free(&mut s);
        let t = s.text_add(120.0, 120.0).unwrap();
        let before = s.snapshot().layers[0].text.clone().unwrap();
        s.place_active("Test", &about(&mul(&rotation(30.0), &scaling(2.0, 2.0)), 120.0, 120.0)).unwrap();
        let after = s.snapshot().layers[0].text.clone().unwrap();
        assert!(
            (after.size - before.size * 2.0).abs() < 0.01 && (s.snapshot().frame.unwrap().rotation - 30.0).abs() < 0.01
        );
        let g = s.group_add().unwrap();
        s.layer_set_group(t, Some(g)).unwrap();
        s.layer_set_group(id, Some(g)).unwrap();
        s.layer_select(g).unwrap();
        s.layer_nudge(10.0, 0.0).unwrap();
        s.layer_select(id).unwrap();
        assert_eq!(frame(&s), [30, 20, 40, 40, 0]);
    }

    #[test]
    fn a_locked_layer_refuses_and_handles_set_the_cursor() {
        let (mut s, id) = session();
        let v = |x: f64, y: f64| Vec2::new(300.0 + x, 200.0 + y);
        assert_eq!(s.cursor_hint(v(60.0, 60.0)), CursorHint::Resize(1));
        assert_eq!(s.cursor_hint(v(40.0, 40.0)), CursorHint::Move);
        assert_eq!(s.cursor_hint(v(40.0, -10.0)), CursorHint::Hand);
        let doc = &mut s.entry_mut().unwrap().doc;
        doc.layer_mut(LayerId(id)).unwrap().locks.position = true;
        doc.touch();
        assert!(s.layer_nudge(1.0, 0.0).unwrap_err().to_string().contains("verrouillé"));
    }

    #[test]
    fn a_mask_follows_its_layer_and_comes_back_intact() {
        let (mut s, id) = session();
        s.mask_add(id, true).unwrap();
        let mask = |s: &Session, x, y| {
            s.entry().unwrap().doc.layer(LayerId(id)).unwrap().mask.as_ref().unwrap().pixels.get_pixel(x, y)[0]
        };
        let sel = openpics_ops::selection::rect(200, 200, (20.0, 20.0), (40.0, 60.0)).unwrap();
        s.entry_mut().unwrap().doc.layer_mut(LayerId(id)).unwrap().mask = Some(openpics_core::Mask::new(sel));
        s.entry_mut().unwrap().doc.touch();
        assert_eq!(frame(&s), [20, 20, 20, 40, 0], "le cadre serre ce qui se voit");
        s.layer_nudge(-100.0, 0.0).unwrap();
        s.layer_select(id).unwrap();
        s.layer_nudge(100.0, 0.0).unwrap();
        assert_eq!((mask(&s, 25, 30), mask(&s, 45, 30)), (255, 0));
        assert_eq!(frame(&s), [20, 20, 20, 40, 0]);
    }
}
