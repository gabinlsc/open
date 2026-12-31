//! Outil Recadrer : un cadre à ajuster, des proportions prêtes, une image à redresser. Rien n'est coupé avant d'avoir
//! validé, et ce qui sort du cadre reste récupérable en déplaçant l'image.

use openpics_core::commands::{DocState, ReplaceDocState};
use openpics_core::placed::Affine;
use openpics_core::tile::MAX_DIMENSION;
use openpics_core::{Axis, DocId, EditOverlay, Guide, Size};
use openpics_ops::place::{apply, invert, mul, rotation, scaling, translation};

use super::place::{CursorHint, Grab, Placer, Quad, bbox, octant};
use super::{Session, SessionError};
use crate::dto::{CropDto, Tool};

type Pt = (f64, f64);

const GRAB_PX: f64 = 14.0;
/// Côté minimal du cadre, en pixels d'image.
const MIN_SIDE: f64 = 8.0;
pub const MAX_ANGLE: f64 = 45.0;

pub(super) struct Crop {
    doc: DocId,
    of: Size,
    center: Pt,
    /// Taille voulue ; `size` peut être plus petite pour tenir dans l'image une fois redressée.
    want: Pt,
    size: Pt,
    /// Redressement de l'image, en degrés.
    angle: f64,
    ratio: Option<f64>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    /// `None` : on trace un nouveau cadre.
    grab: Option<Grab>,
    start: Pt,
    center: Pt,
    size: Pt,
}

impl Crop {
    fn whole(doc: DocId, size: Size) -> Crop {
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let all = (w, h);
        Crop { doc, of: size, center: (w / 2.0, h / 2.0), want: all, size: all, angle: 0.0, ratio: None, drag: None }
    }

    fn quad(&self) -> Quad {
        quad(self.center, self.size, self.angle)
    }
}

fn quad(c: Pt, s: Pt, angle: f64) -> Quad {
    let m = mul(&translation(c.0, c.1), &rotation(-angle));
    let (x, y) = (s.0 / 2.0, s.1 / 2.0);
    [(-x, -y), (x, -y), (x, y), (-x, y)].map(|p| apply(&m, p))
}

fn fits(c: Pt, s: Pt, angle: f64, doc: Pt) -> bool {
    const E: f64 = 1e-6;
    quad(c, s, angle).iter().all(|p| p.0 >= -E && p.1 >= -E && p.0 <= doc.0 + E && p.1 <= doc.1 + E)
}

/// Plus grand facteur (1 au plus) pour que le cadre tienne dans l'image.
fn fit_factor(c: Pt, s: Pt, angle: f64, doc: Pt) -> f64 {
    let room = |v: f64, c: f64, max: f64| {
        if v > 1e-9 {
            (max - c) / v
        } else if v < -1e-9 {
            -c / v
        } else {
            f64::MAX
        }
    };
    quad((0.0, 0.0), s, angle)
        .iter()
        .map(|v| room(v.0, c.0, doc.0).min(room(v.1, c.1, doc.1)))
        .fold(1.0, f64::min)
        .max(1e-3)
}

/// Plus grand `t` de 0 à 1 qui reste permis, en sachant que 0 l'est.
fn farthest(ok: impl Fn(f64) -> bool) -> f64 {
    if ok(1.0) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..32 {
        let t = (lo + hi) / 2.0;
        if ok(t) { lo = t } else { hi = t }
    }
    lo
}

impl Session {
    fn doc_pt(&self) -> Result<Pt, SessionError> {
        let s = self.entry()?.doc.size();
        Ok((f64::from(s.width), f64::from(s.height)))
    }

    /// Cadre en cours, ou un cadre neuf si l'image a changé de taille depuis (annulation, autre onglet).
    fn crop_state(&mut self) -> Result<&mut Crop, SessionError> {
        let doc = &self.entry()?.doc;
        let (id, size) = (doc.id, doc.size());
        if self.crop.as_ref().is_none_or(|c| c.doc != id || c.of != size) {
            self.crop = Some(Crop::whole(id, size));
        }
        self.crop.as_mut().ok_or(SessionError::NoActiveDocument)
    }

    pub(super) fn crop_begin(&mut self) {
        self.crop = None;
        let _ = self.crop_state();
    }

    /// Suit l'image affichée tant que l'outil est en main.
    pub(super) fn crop_sync(&mut self) {
        if self.tool == Tool::Crop {
            let _ = self.crop_state();
        } else {
            self.crop = None;
        }
    }

    fn crop_live(&self) -> Option<&Crop> {
        let doc = &self.entry().ok()?.doc;
        self.crop.as_ref().filter(|c| self.tool == Tool::Crop && c.doc == doc.id && c.of == doc.size())
    }

    pub fn crop_dto(&self) -> Option<CropDto> {
        let c = self.crop_live()?;
        Some(CropDto {
            width: c.size.0.round().max(1.0) as u32,
            height: c.size.1.round().max(1.0) as u32,
            angle: c.angle,
            ratio: c.ratio,
        })
    }

    /// Change les proportions (`None` = libres) et le redressement.
    pub fn crop_set(&mut self, ratio: Option<f64>, angle: f64) -> Result<(), SessionError> {
        if !angle.is_finite() || ratio.is_some_and(|r| !r.is_finite() || !(0.02..=50.0).contains(&r)) {
            return Err(SessionError::InvalidArgument("proportions ou angle hors limites".into()));
        }
        let doc = self.doc_pt()?;
        let c = self.crop_state()?;
        if ratio != c.ratio {
            c.ratio = ratio;
            if let Some(r) = ratio {
                // Le plus grand cadre de ces proportions, au centre de l'image.
                c.center = (doc.0 / 2.0, doc.1 / 2.0);
                c.want = if doc.0 / doc.1 > r { (doc.1 * r, doc.1) } else { (doc.0, doc.0 / r) };
            }
        }
        c.angle = angle.clamp(-MAX_ANGLE, MAX_ANGLE);
        let k = fit_factor(c.center, c.want, c.angle, doc);
        c.size = (c.want.0 * k, c.want.1 * k);
        Ok(())
    }

    fn crop_grab(&self, at: Pt) -> Option<Grab> {
        let c = self.crop_live()?;
        let q = c.quad();
        let r = self.reach(GRAB_PX);
        let d = |p: Pt| (p.0 - at.0).hypot(p.1 - at.1);
        if let Some(i) = (0..4).filter(|i| d(q[*i]) <= r).min_by(|a, b| d(q[*a]).total_cmp(&d(q[*b]))) {
            return Some(Grab::Corner(i));
        }
        // Un côté s'attrape sur toute sa longueur.
        let p = apply(&mul(&rotation(c.angle), &translation(-c.center.0, -c.center.1)), at);
        let (x, y) = (c.size.0 / 2.0, c.size.1 / 2.0);
        let gaps = [(p.1 + y).abs(), (p.0 - x).abs(), (p.1 - y).abs(), (p.0 + x).abs()];
        let within = [p.0.abs() <= x, p.1.abs() <= y, p.0.abs() <= x, p.1.abs() <= y];
        if let Some(i) = (0..4).filter(|i| within[*i] && gaps[*i] <= r).min_by(|a, b| gaps[*a].total_cmp(&gaps[*b])) {
            return Some(Grab::Side(i));
        }
        (p.0.abs() <= x && p.1.abs() <= y).then_some(Grab::Body)
    }

    pub(super) fn crop_cursor(&self, at: Pt) -> CursorHint {
        let Some(c) = self.crop_live() else { return CursorHint::Arrow };
        let q = c.quad();
        match self.crop_grab(at) {
            Some(Grab::Corner(i)) => CursorHint::Resize(octant(c.center, q[i])),
            Some(Grab::Side(i)) => {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                CursorHint::Resize(octant(c.center, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)))
            }
            Some(_) => CursorHint::Move,
            None => CursorHint::Cross,
        }
    }

    pub(super) fn crop_down(&mut self, at: Pt) -> Result<(), SessionError> {
        self.crop_state()?;
        let grab = self.crop_grab(at);
        let doc = self.doc_pt()?;
        let c = self.crop_state()?;
        let start = if grab.is_some() { at } else { (at.0.clamp(0.0, doc.0), at.1.clamp(0.0, doc.1)) };
        c.drag = Some(Drag { grab, start, center: c.center, size: c.size });
        Ok(())
    }

    pub(super) fn crop_dragging(&self) -> bool {
        self.crop.as_ref().is_some_and(|c| c.drag.is_some())
    }

    pub(super) fn crop_move(&mut self, at: Pt) -> Result<(), SessionError> {
        let doc = self.doc_pt()?;
        let c = self.crop_state()?;
        let Some(d) = c.drag else { return Ok(()) };
        let angle = c.angle;
        let turn = rotation(angle);
        let v = apply(&turn, (at.0 - d.start.0, at.1 - d.start.1));
        match d.grab {
            Some(Grab::Body) => {
                let (dx, dy) = (at.0 - d.start.0, at.1 - d.start.1);
                let tx = farthest(|t| fits((d.center.0 + dx * t, d.center.1), d.size, angle, doc));
                let x = d.center.0 + dx * tx;
                let ty = farthest(|t| fits((x, d.center.1 + dy * t), d.size, angle, doc));
                c.center = (x, d.center.1 + dy * ty);
            }
            grab => {
                // Bords du cadre dans son propre repère : gauche, haut, droite, bas.
                let (x, y) = (d.size.0 / 2.0, d.size.1 / 2.0);
                let (from, mut to, left, top, base) = match grab {
                    Some(g) => {
                        let (left, top) = match g {
                            Grab::Corner(i) => (Some(i == 0 || i == 3), Some(i < 2)),
                            Grab::Side(i) => {
                                if i % 2 == 0 {
                                    (None, Some(i == 0))
                                } else {
                                    (Some(i == 3), None)
                                }
                            }
                            _ => (None, None),
                        };
                        ([-x, -y, x, y], [-x, -y, x, y], left, top, d.center)
                    }
                    // Nouveau cadre : il part du point cliqué.
                    None => ([0.0; 4], [0.0; 4], Some(v.0 < 0.0), Some(v.1 < 0.0), d.start),
                };
                let min = MIN_SIDE.min(doc.0).min(doc.1);
                match left {
                    Some(true) => to[0] = (from[0] + v.0).min(to[2] - min),
                    Some(false) => to[2] = (from[2] + v.0).max(to[0] + min),
                    None => {}
                }
                match top {
                    Some(true) => to[1] = (from[1] + v.1).min(to[3] - min),
                    Some(false) => to[3] = (from[3] + v.1).max(to[1] + min),
                    None => {}
                }
                if let Some(r) = c.ratio {
                    let (w, h) = (to[2] - to[0], to[3] - to[1]);
                    let w = match (left, top) {
                        (Some(_), Some(_)) => w.max(h * r),
                        (Some(_), None) => w,
                        _ => h * r,
                    };
                    let h = w / r;
                    let grow = |side: Option<bool>, lo: f64, hi: f64, len: f64| match side {
                        Some(true) => (hi - len, hi),
                        Some(false) => (lo, lo + len),
                        None => ((lo + hi - len) / 2.0, (lo + hi + len) / 2.0),
                    };
                    (to[0], to[2]) = grow(left, from[0], from[2], w);
                    (to[1], to[3]) = grow(top, from[1], from[3], h);
                }
                let back = rotation(-angle);
                let place = |e: &[f64; 4]| {
                    let mid = apply(&back, ((e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0));
                    ((base.0 + mid.0, base.1 + mid.1), (e[2] - e[0], e[3] - e[1]))
                };
                let mix = |a: &[f64; 4], b: &[f64; 4], t: f64| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
                let ok = |e: &[f64; 4]| {
                    let (c, s) = place(e);
                    fits(c, s, angle, doc)
                };
                let mut now = from;
                if c.ratio.is_some() {
                    now = mix(&from, &to, farthest(|t| ok(&mix(&from, &to, t))));
                } else {
                    // Un axe après l'autre : bloqué d'un côté, le cadre glisse encore de l'autre.
                    for goal in [[to[0], now[1], to[2], now[3]], [f64::NAN; 4]] {
                        let goal = if goal[0].is_nan() { [now[0], to[1], now[2], to[3]] } else { goal };
                        let start = now;
                        now = mix(&start, &goal, farthest(|t| ok(&mix(&start, &goal, t))));
                    }
                }
                let (center, size) = place(&now);
                if size.0 >= 1.0 && size.1 >= 1.0 {
                    (c.center, c.size, c.want) = (center, size, size);
                }
            }
        }
        Ok(())
    }

    pub(super) fn crop_up(&mut self) {
        if let Some(c) = &mut self.crop {
            c.drag = None;
        }
    }

    pub(super) fn crop_overlay(&self) -> Option<EditOverlay> {
        let q = self.crop_live()?.quad();
        let on = |a: Pt, b: Pt, t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        let thirds = [1.0 / 3.0, 2.0 / 3.0]
            .iter()
            .flat_map(|&t| [[on(q[0], q[1], t), on(q[3], q[2], t)], [on(q[0], q[3], t), on(q[1], q[2], t)]])
            .collect();
        Some(EditOverlay { keep: Some(q), thirds, ..EditOverlay::default() })
    }

    pub fn crop_apply(&mut self) -> Result<(), SessionError> {
        let doc = self.entry()?.doc.size();
        let c = self.crop_state()?;
        let (w, h) = ((c.size.0.round() as u32).max(1), (c.size.1.round() as u32).max(1));
        let m = if c.angle == 0.0 {
            // Sans redressement, le cadre tombe sur des pixels entiers : l'image reste identique, au pixel près.
            let (w, h) = (w.min(doc.width), h.min(doc.height));
            let x = (c.center.0 - f64::from(w) / 2.0).round().clamp(0.0, f64::from(doc.width - w));
            let y = (c.center.1 - f64::from(h) / 2.0).round().clamp(0.0, f64::from(doc.height - h));
            if (w, h) == (doc.width, doc.height) {
                return Ok(());
            }
            translation(-x, -y)
        } else {
            let k = scaling(f64::from(w) / c.size.0, f64::from(h) / c.size.1);
            let to = mul(&translation(f64::from(w) / 2.0, f64::from(h) / 2.0), &k);
            mul(&to, &mul(&rotation(c.angle), &translation(-c.center.0, -c.center.1)))
        };
        self.remap("Recadrer", &m, Size::new(w, h))?;
        self.crop_begin();
        Ok(())
    }

    /// Recadre au plus près de la sélection.
    pub fn crop_to_selection(&mut self) -> Result<(), SessionError> {
        let b = openpics_core::selection::bounds(&self.selection_required()?)
            .ok_or_else(|| SessionError::InvalidArgument("aucune sélection".into()))?;
        let m = translation(-f64::from(b.0), -f64::from(b.1));
        self.remap("Recadrer sur la sélection", &m, Size::new(b.2 - b.0, b.3 - b.1))
    }

    /// Quart de tour de toute l'image.
    pub fn image_rotate(&mut self, clockwise: bool) -> Result<(), SessionError> {
        let s = self.entry()?.doc.size();
        let (w, h) = (f64::from(s.width), f64::from(s.height));
        let m = if clockwise {
            mul(&translation(h, 0.0), &rotation(90.0))
        } else {
            mul(&translation(0.0, w), &rotation(-90.0))
        };
        self.remap("Faire pivoter l'image", &m, Size::new(s.height, s.width))
    }

    /// Miroir de toute l'image.
    pub fn image_flip(&mut self, horizontal: bool) -> Result<(), SessionError> {
        let s = self.entry()?.doc.size();
        let m = if horizontal {
            mul(&translation(f64::from(s.width), 0.0), &scaling(-1.0, 1.0))
        } else {
            mul(&translation(0.0, f64::from(s.height)), &scaling(1.0, -1.0))
        };
        self.remap("Retourner l'image", &m, s)
    }

    /// Change la taille du cadre sans toucher à l'image. `anchor` : 0 à 8, du coin haut-gauche au coin bas-droit.
    pub fn canvas_resize(&mut self, width: u32, height: u32, anchor: u8) -> Result<(), SessionError> {
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION || anchor > 8 {
            return Err(SessionError::InvalidArgument(format!("dimensions invalides : {width}×{height}")));
        }
        let s = self.entry()?.doc.size();
        let shift = |new: u32, old: u32, k: u8| ((f64::from(new) - f64::from(old)) * f64::from(k) / 2.0).round();
        let m = translation(shift(width, s.width, anchor % 3), shift(height, s.height, anchor / 3));
        self.remap("Taille du cadre", &m, Size::new(width, height))
    }

    /// Transforme tout le document : calques, masques, repères et plans de travail, en une étape.
    fn remap(&mut self, name: &str, m: &Affine, size: Size) -> Result<(), SessionError> {
        self.filter_cancel();
        self.move_cancel();
        let doc = &self.entry()?.doc;
        let old = doc.size();
        let layers = doc.layers.iter().map(|l| Placer::new(l).apply(m, size)).collect::<Result<Vec<_>, _>>()?;
        // Repères et plans de travail n'existent que droits : une image redressée d'un angle quelconque les perd.
        let square = (m[0][1] == 0.0 && m[1][0] == 0.0) || (m[0][0] == 0.0 && m[1][1] == 0.0);
        let guide = |g: &Guide| {
            let vertical = g.axis == Axis::Vertical;
            let p = apply(m, if vertical { (g.position, 0.0) } else { (0.0, g.position) });
            let turned = m[0][0] == 0.0;
            let axis = if vertical != turned { Axis::Vertical } else { Axis::Horizontal };
            let (position, max) = if axis == Axis::Vertical { (p.0, size.width) } else { (p.1, size.height) };
            (square && position >= 0.0 && position <= f64::from(max)).then_some(Guide { axis, position, ..*g })
        };
        let guides = doc.guides.iter().filter_map(guide).collect();
        let artboards = doc
            .artboards
            .iter()
            .filter(|_| square)
            .filter_map(|a| {
                let (x, y) = (f64::from(a.x), f64::from(a.y));
                let b = bbox(&[apply(m, (x, y)), apply(m, (x + f64::from(a.w), y + f64::from(a.h)))]);
                let (x0, y0) = (b.0.round().max(0.0), b.1.round().max(0.0));
                let (x1, y1) = (b.2.round().min(f64::from(size.width)), b.3.round().min(f64::from(size.height)));
                (x1 > x0 && y1 > y0).then(|| openpics_core::Artboard {
                    x: x0 as u32,
                    y: y0 as u32,
                    w: (x1 - x0) as u32,
                    h: (y1 - y0) as u32,
                    ..a.clone()
                })
            })
            .collect();
        // Seul un miroir garde la même place à la sélection ; ailleurs elle n'aurait plus de sens.
        let selection = match &doc.selection {
            Some(s) if size == old && square && invert(m).is_some() => {
                Some(openpics_ops::place::place_mask(s, m, size.width, size.height)?)
            }
            _ => None,
        };
        let state = DocState { size, layers, guides, artboards, selection };
        self.entry_mut()?.doc.execute(Box::new(ReplaceDocState::new(name, state)))?;
        if size != old {
            self.entry_mut()?.fitted = false;
            self.ensure_fitted();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Pointer;
    use super::*;
    use openpics_core::shortcuts::Keymap;
    use openpics_core::{TileGrid, ViewSettings};

    /// Photo 200×100 (rouge = x, vert = y) ; 1 pixel = 1 pixel d'écran, coin en (300, 250).
    fn session() -> Session {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        let px: Vec<u8> = (0..100u32).flat_map(|y| (0..200u32).flat_map(move |x| [x as u8, y as u8, 0, 255])).collect();
        s.place_image("Photo", TileGrid::from_rgba8(200, 100, &px).unwrap()).unwrap();
        s.set_tool(Tool::Crop);
        s
    }

    fn drag(s: &mut Session, a: Pt, b: Pt) {
        let p = |q: Pt| Pointer { x: 300.0 + q.0, y: 250.0 + q.1, pressure: 1.0, ..Pointer::default() };
        s.pointer_down(&p(a)).unwrap();
        s.pointer_move(&p(b)).unwrap();
        s.pointer_up(&p(b)).unwrap();
    }

    fn size(s: &Session) -> (u32, u32) {
        let c = s.snapshot().crop.unwrap();
        (c.width, c.height)
    }

    fn pixel(s: &Session, x: u32, y: u32) -> [u8; 4] {
        let doc = s.render_state().document.unwrap();
        let i = ((y * doc.size().width + x) * 4) as usize;
        doc.flatten_rgba8()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn handles_shape_the_frame_and_enter_crops_to_the_exact_pixels() {
        let mut s = session();
        assert_eq!(size(&s), (200, 100));
        drag(&mut s, (0.0, 0.0), (50.0, 20.0));
        drag(&mut s, (200.0, 60.0), (150.0, 60.0));
        assert_eq!(size(&s), (100, 80));
        drag(&mut s, (100.0, 60.0), (90.0, -400.0));
        assert_eq!(size(&s), (100, 80), "le cadre reste dans l'image");
        s.tool_finish().unwrap();
        let d = &s.snapshot().docs[0];
        assert_eq!((d.width, d.height), (100, 80));
        assert_eq!((pixel(&s, 0, 0), pixel(&s, 99, 79)), ([40, 0, 0, 255], [139, 79, 0, 255]));
        assert_eq!(size(&s), (100, 80), "prêt pour un autre recadrage");
        s.undo().unwrap();
        assert_eq!((s.snapshot().docs[0].width, pixel(&s, 199, 99)), (200, [199, 99, 0, 255]));
    }

    #[test]
    fn what_was_cropped_out_can_still_be_brought_back() {
        let mut s = session();
        drag(&mut s, (0.0, 0.0), (50.0, 20.0));
        s.tool_finish().unwrap();
        s.set_tool(Tool::Move);
        s.layer_nudge(50.0, 20.0).unwrap();
        assert_eq!(pixel(&s, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn ratios_hold_while_dragging_and_a_drag_outside_starts_a_new_frame() {
        let mut s = session();
        s.crop_set(Some(1.0), 0.0).unwrap();
        assert_eq!(size(&s), (100, 100));
        drag(&mut s, (150.0, 100.0), (130.0, 60.0));
        let (w, h) = size(&s);
        assert!(w == h && (75..=85).contains(&w), "{w}×{h}");
        s.crop_set(None, 0.0).unwrap();
        drag(&mut s, (10.0, 10.0), (40.0, 30.0));
        assert_eq!(size(&s), (30, 20));
        assert!(s.crop_set(Some(f64::NAN), 0.0).is_err());
    }

    #[test]
    fn straightening_never_shows_an_empty_corner() {
        let mut s = session();
        s.crop_set(None, 10.0).unwrap();
        let (w, h) = size(&s);
        assert!(w < 200 && h < 100 && w > 120, "{w}×{h}");
        s.tool_finish().unwrap();
        assert!(s.render_state().document.unwrap().flatten_rgba8().chunks_exact(4).all(|p| p[3] > 250));
        s.undo().unwrap();
        s.crop_set(None, 10.0).unwrap();
        s.crop_set(None, 0.0).unwrap();
        assert_eq!(size(&s), (200, 100), "remettre l'angle à zéro rend toute l'image");
    }

    #[test]
    fn whole_image_turns_flips_and_canvas_size() {
        let mut s = session();
        s.image_rotate(true).unwrap();
        assert_eq!((s.snapshot().docs[0].width, s.snapshot().docs[0].height), (100, 200));
        assert_eq!(pixel(&s, 99, 0), [0, 0, 0, 255], "le coin haut-gauche passe en haut à droite");
        s.image_rotate(false).unwrap();
        s.image_flip(true).unwrap();
        assert_eq!(pixel(&s, 0, 0), [199, 0, 0, 255]);
        s.image_flip(true).unwrap();
        s.canvas_resize(300, 200, 4).unwrap();
        assert_eq!((pixel(&s, 0, 0)[3], pixel(&s, 50, 50)), (0, [0, 0, 0, 255]));
        assert!(s.canvas_resize(0, 10, 0).is_err());
        s.history_goto(0).unwrap();
        assert_eq!((s.snapshot().docs[0].width, pixel(&s, 199, 99)), (200, [199, 99, 0, 255]));
        s.history_goto(5).unwrap();
        assert_eq!(s.snapshot().docs[0].width, 300);
    }

    #[test]
    fn guides_and_artboards_follow_the_image() {
        let mut s = session();
        s.settings.snap_enabled = false;
        s.guide_commit(Axis::Vertical, 60.0).unwrap();
        s.guide_commit(Axis::Horizontal, 5.0).unwrap();
        s.artboard_add(50, 20, 40, 30, None).unwrap();
        drag(&mut s, (0.0, 0.0), (50.0, 20.0));
        s.tool_finish().unwrap();
        let snap = s.snapshot();
        assert_eq!((snap.guides.len(), snap.guides[0].position), (1, 10.0));
        assert_eq!((snap.artboards[0].x, snap.artboards[0].y, snap.artboards[0].w), (0, 0, 40));
        s.image_rotate(true).unwrap();
        assert_eq!(s.snapshot().guides[0].axis, crate::dto::AxisDto::Horizontal);
    }
}
