//! Les poignées posées sur l'image : ce qu'on attrape, ce que ça change. Pas de fenêtre ici, seulement de la géométrie.

use std::sync::Arc;

use openvids_core::edit::{Op, Target};
use openvids_core::place::Placement;
use openvids_core::{Clip, Content, Id, Project, Sequence, Time, Title};
use openvids_gpu::{Stroke, View, text};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Ce que l'interface demande de montrer sur l'image du montage.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Overlay {
    pub tool: HandleTool,
    /// Clip réglé : le dernier choisi.
    pub clip: Option<Id>,
    /// Masque en cours, et l'effet auquel il appartient.
    pub mask: Option<Id>,
    pub effect: Option<Id>,
    /// Marges de sécurité et repères de cadrage.
    pub guides: bool,
    /// Avant l'étalonnage à gauche, après à droite.
    pub compare: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HandleTool {
    /// Rien à attraper : un clic choisit le clip.
    #[default]
    None,
    Transform,
    Crop,
    Mask,
    /// Prélever une couleur.
    Pick,
    /// Clic sur un angle du multicaméra.
    Angles,
}

type P = (f64, f64);

/// Rectangle utile d'un clip dans son image, de 0 à 1 : gauche, haut, droite, bas.
type Part = [f64; 4];

pub struct Boxed {
    pub place: Placement,
    pub part: Part,
}

impl Boxed {
    fn corners(&self) -> [P; 4] {
        let [l, t, r, b] = self.part;
        [(l, t), (r, t), (r, b), (l, b)].map(|(u, v)| self.place.point(u, v))
    }
    fn contains(&self, p: P) -> bool {
        let [a, b] = self.place.inverse();
        let (u, v) = (a[0] * p.0 + a[1] * p.1 + a[2], b[0] * p.0 + b[1] * p.1 + b[2]);
        let [l, t, r, d] = self.part;
        u >= l && u <= r && v >= t && v <= d
    }
}

/// Mesurer un texte coûte cher : on garde la dernière mesure.
#[derive(Default)]
pub struct Measured(Option<(Arc<Title>, (u32, u32), Part)>);

/// Où tombe un clip dans le cadre de la séquence, à l'instant `t`.
pub fn boxed(p: &Project, s: &Sequence, c: &Clip, t: Time, measured: &mut Measured) -> Option<Boxed> {
    let frame = (f64::from(s.width), f64::from(s.height));
    let whole = [0.0, 0.0, 1.0, 1.0];
    let (source, part) = match &c.content {
        Content::Media { media } => {
            let v = p.media(*media)?.video.as_ref()?;
            ((f64::from(v.width), f64::from(v.height)), whole)
        }
        Content::Sequence { sequence } | Content::Angle { sequence, .. } => {
            let n = p.sequence(*sequence)?;
            ((f64::from(n.width), f64::from(n.height)), whole)
        }
        Content::Title { title } => {
            let size = (s.width, s.height);
            let part = match &measured.0 {
                Some((t, z, part)) if Arc::ptr_eq(t, title) && *z == size => *part,
                _ => {
                    let i = text::draw(title, frame.0 as f32, frame.1 as f32, text::Shown::All)?;
                    let left = (frame.0 - f64::from(i.block.0)) / 2.0 + f64::from(i.left);
                    let top = (frame.1 - f64::from(i.block.1)) / 2.0 + f64::from(i.top);
                    let part = [
                        left / frame.0,
                        top / frame.1,
                        (left + f64::from(i.width)) / frame.0,
                        (top + f64::from(i.height)) / frame.1,
                    ];
                    measured.0 = Some((title.clone(), size, part));
                    part
                }
            };
            (frame, part)
        }
        Content::Shape { shape } => {
            let (w, h) = (shape.width / 200.0 * frame.1 / frame.0, shape.height / 200.0);
            (frame, [0.5 - w, 0.5 - h, 0.5 + w, 0.5 + h])
        }
        Content::Solid { .. } => (frame, whole),
        Content::Adjustment => return None,
    };
    Some(Boxed { place: Placement::of(c, c.local(t), source, frame, frame), part })
}

fn clip_at(s: &Sequence, id: Id, t: Time) -> Option<&Arc<Clip>> {
    s.video.iter().filter(|k| s.visible(k) && !k.locked).flat_map(|k| &k.clips).find(|c| c.id == id && c.contains(t))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
    Body,
    /// Coin : haut gauche, puis dans le sens des aiguilles d'une montre.
    Corner(usize),
    Spin,
    /// Côté : gauche, haut, droite, bas.
    Side(usize),
    /// Point d'un masque libre.
    Point(usize),
    /// Milieu d'un segment : ajoute un point.
    Middle(usize),
}

/// Geste en cours.
struct Drag {
    grip: Grip,
    /// Point de départ, dans le cadre.
    from: P,
    /// Valeurs de départ.
    clip: Arc<Clip>,
    place: Placement,
    part: Part,
    t: Time,
    moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    Arrow,
    Hand,
    Move,
    Cross,
    Spin,
    /// Par huitièmes de tour : horizontal, diagonale, vertical, autre diagonale.
    Resize(u8),
}

/// Ce que le geste demande.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    None,
    Select(Option<Id>),
    Preview(Op),
    Commit(Op),
    /// Clic sans mouvement : on oublie l'essai.
    Cancel,
}

#[derive(Default)]
pub struct Handles {
    pub overlay: Overlay,
    drag: Option<Drag>,
    /// Lignes d'aimantation du moment, dans le cadre.
    guides: Vec<(P, P)>,
    measured: Measured,
}

/// Couleurs des poignées : le soleil, bordé de sombre pour rester visible partout.
const SUN: [f32; 4] = [1.0, 0.788, 0.235, 1.0];
const DARK: [f32; 4] = [0.0, 0.0, 0.0, 0.55];
const SNAP: f64 = 7.0;
const REACH: f64 = 11.0;

pub struct Scene<'a> {
    pub project: &'a Project,
    pub sequence: &'a Sequence,
    pub t: Time,
    pub view: View,
    /// Pixels physiques par pixel d'interface.
    pub dpr: f64,
}

impl Scene<'_> {
    fn k(&self) -> f64 {
        self.view.width / f64::from(self.sequence.width.max(1))
    }
    fn to_frame(&self, p: P) -> P {
        ((p.0 - self.view.x) / self.k(), (p.1 - self.view.y) / self.k())
    }
    fn to_window(&self, p: P) -> P {
        (p.0 * self.k() + self.view.x, p.1 * self.k() + self.view.y)
    }
    fn near(&self, a: P, b: P) -> bool {
        let (a, b) = (self.to_window(a), self.to_window(b));
        (a.0 - b.0).hypot(a.1 - b.1) <= REACH * self.dpr
    }
}

fn mid(a: P, b: P) -> P {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

impl Handles {
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    fn picked(&mut self, s: &Scene) -> Option<(Arc<Clip>, Boxed)> {
        let c = clip_at(s.sequence, self.overlay.clip?, s.t)?.clone();
        let mut b = boxed(s.project, s.sequence, &c, s.t, &mut self.measured)?;
        let u = c.local(s.t);
        match self.overlay.tool {
            HandleTool::Crop => {
                let l = &c.look;
                b.part = [
                    l.crop_left.at(u) / 100.0,
                    l.crop_top.at(u) / 100.0,
                    1.0 - l.crop_right.at(u) / 100.0,
                    1.0 - l.crop_bottom.at(u) / 100.0,
                ];
            }
            HandleTool::Mask => {
                let m = self.mask(&c)?;
                b.part = [0.0, 0.0, 1.0, 1.0];
                if m.points.is_empty() {
                    b.place = mask_place(&b.place, &m.value(u));
                }
            }
            _ => {}
        }
        Some((c, b))
    }

    fn mask(&self, c: &Clip) -> Option<MaskView> {
        let id = self.overlay.mask?;
        let m = match self.overlay.effect {
            Some(e) => c.effects.iter().find(|x| x.id == e)?.mask.as_ref()?,
            None => c.masks.iter().find(|m| m.id == id)?,
        };
        Some(MaskView { mask: m.clone(), points: m.points.clone() })
    }

    /// Point de la rotation, au-dessus du milieu haut ; en dedans s'il sortirait de la fenêtre.
    fn spin(s: &Scene, b: &Boxed) -> P {
        let [a, c, d, e] = b.corners();
        let (top, low) = (mid(a, c), mid(d, e));
        let len = (top.0 - low.0).hypot(top.1 - low.1).max(1e-6);
        let k = 26.0 * s.dpr / s.k() / len;
        let at = |k: f64| (top.0 + (top.0 - low.0) * k, top.1 + (top.1 - low.1) * k);
        let out = at(k);
        if s.view.y + out.1 * s.k() < 6.0 * s.dpr { at(-k) } else { out }
    }

    fn grip(&mut self, s: &Scene, p: P) -> Option<(Grip, Arc<Clip>, Boxed)> {
        let (c, b) = self.picked(s)?;
        let q = b.corners();
        let tool = self.overlay.tool;
        let free = tool == HandleTool::Mask && self.mask(&c).is_some_and(|m| !m.points.is_empty());
        if free {
            let pts: Vec<P> =
                self.mask(&c)?.points.iter().map(|&(x, y)| b.place.point(0.5 + x / 100.0, 0.5 + y / 100.0)).collect();
            if let Some(i) = pts.iter().position(|q| s.near(*q, p)) {
                return Some((Grip::Point(i), c, b));
            }
            let n = pts.len();
            if let Some(i) = (0..n).find(|&i| s.near(mid(pts[i], pts[(i + 1) % n]), p)) {
                return Some((Grip::Middle(i), c, b));
            }
            return inside(&pts, p).then_some((Grip::Body, c, b));
        }
        if matches!(tool, HandleTool::Transform | HandleTool::Crop | HandleTool::Mask) {
            if let Some(i) = q.iter().position(|q| s.near(*q, p)) {
                return Some((Grip::Corner(i), c, b));
            }
            if tool != HandleTool::Crop && s.near(Self::spin(s, &b), p) {
                return Some((Grip::Spin, c, b));
            }
            let sides = [mid(q[0], q[3]), mid(q[0], q[1]), mid(q[1], q[2]), mid(q[2], q[3])];
            let used = |i: usize| tool != HandleTool::Transform || i % 2 == 0;
            if let Some(i) = (0..4).find(|&i| used(i) && s.near(sides[i], p)) {
                return Some((Grip::Side(i), c, b));
            }
        }
        b.contains(p).then_some((Grip::Body, c, b))
    }

    /// Clip visible sous ce point, le plus haut d'abord.
    pub fn under(&mut self, s: &Scene, p: P) -> Option<Id> {
        let p = s.to_frame(p);
        for k in s.sequence.video.iter().rev().filter(|k| s.sequence.visible(k) && !k.locked) {
            let Some(c) = k.at(s.t).filter(|c| !c.disabled) else { continue };
            if boxed(s.project, s.sequence, c, s.t, &mut self.measured).is_some_and(|b| b.contains(p)) {
                return Some(c.id);
            }
        }
        None
    }

    pub fn hint(&mut self, s: &Scene, at: P) -> Hint {
        match self.overlay.tool {
            HandleTool::Pick => return Hint::Cross,
            HandleTool::Angles => return Hint::Hand,
            _ => {}
        }
        let grip = match &self.drag {
            Some(d) => Some((d.grip, d.place)),
            None => self.grip(s, s.to_frame(at)).map(|(g, _, b)| (g, b.place)),
        };
        let turn = |k: f64, a: f64| ((k + a / std::f64::consts::FRAC_PI_4).round() as i64).rem_euclid(4) as u8;
        match grip {
            None => Hint::Arrow,
            Some((Grip::Body | Grip::Point(_), _)) if self.overlay.tool != HandleTool::None => Hint::Move,
            Some((Grip::Body | Grip::Point(_), _)) => Hint::Arrow,
            Some((Grip::Middle(_), _)) => Hint::Cross,
            Some((Grip::Spin, _)) => Hint::Spin,
            Some((Grip::Corner(i), b)) => Hint::Resize(turn(if i % 2 == 0 { 1.0 } else { 3.0 }, b.angle)),
            Some((Grip::Side(i), b)) => Hint::Resize(turn(if i % 2 == 0 { 0.0 } else { 2.0 }, b.angle)),
        }
    }

    pub fn down(&mut self, s: &Scene, at: P) -> Act {
        let p = s.to_frame(at);
        let start = |(grip, clip, b): (Grip, Arc<Clip>, Boxed)| Drag {
            grip,
            from: p,
            clip,
            place: b.place,
            part: b.part,
            t: s.t,
            moved: false,
        };
        if let Some(g) = self.grip(s, p) {
            // Un clic au milieu d'un grand plan ne doit pas empêcher d'attraper le titre posé dessus.
            let above =
                (g.0 == Grip::Body && self.overlay.tool == HandleTool::Transform).then(|| self.under(s, at)).flatten();
            if above.is_none_or(|id| id == g.1.id) {
                self.drag = Some(start(g));
                return Act::None;
            }
        }
        if !matches!(self.overlay.tool, HandleTool::None | HandleTool::Transform) {
            return Act::None;
        }
        let hit = self.under(s, at);
        if hit != self.overlay.clip {
            self.overlay.clip = hit;
        }
        if self.overlay.tool == HandleTool::Transform {
            self.drag = self.grip(s, p).map(start);
        }
        Act::Select(hit)
    }

    pub fn moved(&mut self, s: &Scene, at: P, shift: bool, alt: bool) -> Act {
        let Some(d) = &mut self.drag else { return Act::None };
        let p = s.to_frame(at);
        let far = (p.0 - d.from.0).hypot(p.1 - d.from.1) * s.k();
        if !d.moved && far < 3.0 * s.dpr {
            return Act::None;
        }
        d.moved = true;
        match self.op(s, p, shift, alt) {
            Some(op) => Act::Preview(op),
            None => Act::None,
        }
    }

    pub fn up(&mut self, s: &Scene, at: P, shift: bool, alt: bool) -> Act {
        let moved = self.drag.as_ref().is_some_and(|d| d.moved);
        let op = moved.then(|| self.op(s, s.to_frame(at), shift, alt)).flatten();
        self.lost();
        op.map_or(Act::Cancel, Act::Commit)
    }

    /// Le geste est interrompu.
    pub fn lost(&mut self) {
        self.drag = None;
        self.guides.clear();
    }

    fn op(&mut self, s: &Scene, p: P, shift: bool, alt: bool) -> Option<Op> {
        let tool = self.overlay.tool;
        self.guides.clear();
        let frame = (f64::from(s.sequence.width), f64::from(s.sequence.height));
        let d = self.drag.as_ref()?;
        let c = &d.clip;
        let u = c.local(d.t);
        let (mut dx, mut dy) = (p.0 - d.from.0, p.1 - d.from.1);
        let set = |values: Vec<(String, f64)>| Some(Op::SetMany { target: Target::Clip { id: c.id }, values, t: d.t });
        let l = &c.look;
        let whole = Boxed { place: d.place, part: d.part };
        if tool == HandleTool::Mask {
            return self.mask_op(s, p, shift);
        }
        // Mouvement dans les axes de l'image.
        let (sin, cos) = d.place.angle.sin_cos();
        let inner = |x: f64, y: f64| (x * cos + y * sin, -x * sin + y * cos);
        match (tool, d.grip) {
            (HandleTool::Transform, Grip::Body) => {
                if shift {
                    if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
                }
                if !alt {
                    let q = whole.corners();
                    let xs = q.map(|q| q.0 + dx);
                    let ys = q.map(|q| q.1 + dy);
                    let span = |v: [f64; 4]| {
                        (v.iter().copied().fold(f64::MAX, f64::min), v.iter().copied().fold(f64::MIN, f64::max))
                    };
                    let reach = SNAP * s.dpr / s.k();
                    let pull = |(a, b): (f64, f64), size: f64| {
                        let mut best: Option<(f64, f64)> = None;
                        for (from, to) in [((a + b) / 2.0, size / 2.0), (a, 0.0), (b, size)] {
                            let e = to - from;
                            if e.abs() <= reach && best.is_none_or(|x| e.abs() < x.0.abs()) {
                                best = Some((e, to));
                            }
                        }
                        best
                    };
                    let mut guides = vec![];
                    if let Some((e, x)) = pull(span(xs), frame.0).filter(|_| !(shift && dx == 0.0)) {
                        dx += e;
                        guides.push(((x, 0.0), (x, frame.1)));
                    }
                    if let Some((e, y)) = pull(span(ys), frame.1).filter(|_| !(shift && dy == 0.0)) {
                        dy += e;
                        guides.push(((0.0, y), (frame.0, y)));
                    }
                    let op = set(vec![
                        ("look.x".into(), round(l.x.at(u) + dx / frame.0 * 100.0)),
                        ("look.y".into(), round(l.y.at(u) + dy / frame.1 * 100.0)),
                    ]);
                    self.guides = guides;
                    return op;
                }
                set(vec![
                    ("look.x".into(), round(l.x.at(u) + dx / frame.0 * 100.0)),
                    ("look.y".into(), round(l.y.at(u) + dy / frame.1 * 100.0)),
                ])
            }
            (HandleTool::Transform, Grip::Corner(_)) => {
                let o = d.place.pivot;
                let (a, b) = ((d.from.0 - o.0).hypot(d.from.1 - o.1), (p.0 - o.0).hypot(p.1 - o.1));
                let k = (b / a.max(1.0)).max(0.01);
                set(vec![("look.scale".into(), round((l.scale.at(u) * k).clamp(1.0, 2000.0)))])
            }
            (HandleTool::Transform, Grip::Side(_)) => {
                let o = d.place.pivot;
                let (a, b) = (inner(d.from.0 - o.0, d.from.1 - o.1).0, inner(p.0 - o.0, p.1 - o.1).0);
                let k = if a.abs() < 1.0 { 1.0 } else { (b / a).max(0.01) };
                set(vec![("look.stretch".into(), round((l.stretch.at(u) * k).clamp(1.0, 1000.0)))])
            }
            (HandleTool::Transform, Grip::Spin) => {
                set(vec![("look.rotation".into(), turn(l.rotation.at(u), d.place.pivot, d.from, p, shift))])
            }
            (HandleTool::Crop, g) => {
                let (ix, iy) = inner(dx, dy);
                let (mut ex, mut ey) = (ix / d.place.width.max(1.0) * 100.0, iy / d.place.height.max(1.0) * 100.0);
                if d.place.flip.0 {
                    ex = -ex;
                }
                if d.place.flip.1 {
                    ey = -ey;
                }
                let now = [l.crop_left.at(u), l.crop_top.at(u), l.crop_right.at(u), l.crop_bottom.at(u)];
                let names = ["look.cropLeft", "look.cropTop", "look.cropRight", "look.cropBottom"];
                let mut out = vec![];
                let mut push = |i: usize| {
                    let e = [ex, ey, -ex, -ey][i];
                    let other = now[(i + 2) % 4];
                    out.push((names[i].to_owned(), round((now[i] + e).clamp(0.0, 99.0 - other))));
                };
                match g {
                    Grip::Side(i) => push(i),
                    Grip::Corner(i) => {
                        push(if i == 0 || i == 3 { 0 } else { 2 });
                        push(if i < 2 { 1 } else { 3 });
                    }
                    Grip::Body => {
                        // Glisser l'intérieur : la fenêtre se déplace sans changer de taille.
                        let (ex, ey) = (ex.clamp(-now[0], now[2]), ey.clamp(-now[1], now[3]));
                        for (i, e) in [ex, ey, -ex, -ey].into_iter().enumerate() {
                            out.push((names[i].to_owned(), round(now[i] + e)));
                        }
                    }
                    _ => return None,
                }
                set(out)
            }
            _ => None,
        }
    }

    fn mask_op(&self, s: &Scene, p: P, shift: bool) -> Option<Op> {
        use openvids_core::edit::MaskPatch;
        let d = self.drag.as_ref()?;
        let c = &d.clip;
        let u = c.local(d.t);
        let m = self.mask(c)?;
        let v = m.value(u);
        let base = boxed(s.project, s.sequence, c, d.t, &mut Measured::default())?.place;
        // Dans l'image du clip, en pour cent depuis son milieu.
        let inv = base.inverse();
        let local = |p: P| {
            let f = |r: [f64; 3]| (r[0] * p.0 + r[1] * p.1 + r[2] - 0.5) * 100.0;
            (f(inv[0]), f(inv[1]))
        };
        let (a, b) = (local(d.from), local(p));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let prefix = match self.overlay.effect {
            Some(e) => format!("effect.{e}.mask."),
            None => format!("mask.{}.", m.mask.id),
        };
        let set = |values: Vec<(&str, f64)>| {
            let values = values.into_iter().map(|(n, v)| (format!("{prefix}{n}"), round(v))).collect();
            Some(Op::SetMany { target: Target::Clip { id: c.id }, values, t: d.t })
        };
        if !m.points.is_empty() {
            let mut pts = m.points.clone();
            match d.grip {
                Grip::Point(i) => {
                    let q = pts.get_mut(i)?;
                    *q = (round(q.0 + dx), round(q.1 + dy));
                }
                Grip::Middle(i) => pts.insert(i + 1, (round(b.0), round(b.1))),
                _ => pts.iter_mut().for_each(|q| *q = (round(q.0 + dx), round(q.1 + dy))),
            }
            let patch = MaskPatch { points: Some(pts), ..MaskPatch::default() };
            return Some(Op::PatchMask { id: c.id, effect: self.overlay.effect, mask: m.mask.id, patch });
        }
        match d.grip {
            Grip::Body => set(vec![("x", v.x + dx), ("y", v.y + dy)]),
            Grip::Spin => set(vec![("rotation", turn(v.rotation, d.place.pivot, d.from, p, shift))]),
            Grip::Corner(_) | Grip::Side(_) => {
                let o = d.place.pivot;
                let (sin, cos) = d.place.angle.sin_cos();
                let half = |q: P| {
                    let (x, y) = (q.0 - o.0, q.1 - o.1);
                    ((x * cos + y * sin).abs(), (-x * sin + y * cos).abs())
                };
                let (a, b) = (half(d.from), half(p));
                let (mut kx, mut ky) = (b.0 / a.0.max(1.0), b.1 / a.1.max(1.0));
                if matches!(d.grip, Grip::Corner(_)) && shift {
                    kx = kx.max(ky);
                    ky = kx;
                }
                let (w, h) = ((v.width * kx).clamp(1.0, 400.0), (v.height * ky).clamp(1.0, 400.0));
                match d.grip {
                    Grip::Side(i) if i % 2 == 0 => set(vec![("width", w)]),
                    Grip::Side(_) => set(vec![("height", h)]),
                    _ => set(vec![("width", w), ("height", h)]),
                }
            }
            _ => None,
        }
    }

    /// Traits à dessiner, en pixels de la fenêtre.
    pub fn strokes(&mut self, s: &Scene) -> Vec<Stroke> {
        let mut out = vec![];
        let px = s.dpr;
        let mut line = |a: P, b: P, w: f64, color: [f32; 4]| {
            out.push(Stroke { a: s.to_window(a), b: s.to_window(b), width: w * px, color });
        };
        let (w, h) = (f64::from(s.sequence.width), f64::from(s.sequence.height));
        if self.overlay.guides {
            let soft = [1.0, 1.0, 1.0, 0.45];
            for m in [0.05, 0.1] {
                let q =
                    [(w * m, h * m), (w * (1.0 - m), h * m), (w * (1.0 - m), h * (1.0 - m)), (w * m, h * (1.0 - m))];
                for i in 0..4 {
                    line(q[i], q[(i + 1) % 4], 1.0, soft);
                }
            }
            for i in 1..3 {
                let (x, y) = (w * f64::from(i) / 3.0, h * f64::from(i) / 3.0);
                line((x, 0.0), (x, h), 1.0, [1.0, 1.0, 1.0, 0.2]);
                line((0.0, y), (w, y), 1.0, [1.0, 1.0, 1.0, 0.2]);
            }
        }
        for &(a, b) in &self.guides {
            line(a, b, 1.5, [1.0, 0.56, 0.64, 1.0]);
        }
        let tool = self.overlay.tool;
        if tool == HandleTool::Angles {
            if let Some(a) = openvids_core::plan::angles(s.project, s.sequence.id, s.t) {
                if let Some(&[x, y, cw, ch]) = a.cells.get(a.shown as usize) {
                    let (x, y, cw, ch) = (x * w, y * h, cw * w, ch * h);
                    let q = [(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch)];
                    for i in 0..4 {
                        line(q[i], q[(i + 1) % 4], 4.0, SUN);
                    }
                }
            }
            return out;
        }
        if !matches!(tool, HandleTool::Transform | HandleTool::Crop | HandleTool::Mask) {
            return out;
        }
        let Some((c, b)) = self.picked(s) else { return out };
        let points =
            if tool == HandleTool::Mask { self.mask(&c).map(|m| m.points).unwrap_or_default() } else { vec![] };
        let mut line = |a: P, b: P, w: f64, color: [f32; 4]| {
            out.push(Stroke { a: s.to_window(a), b: s.to_window(b), width: w * px, color });
        };
        let mut knobs: Vec<P> = vec![];
        if !points.is_empty() {
            let q: Vec<P> = points.iter().map(|&(x, y)| b.place.point(0.5 + x / 100.0, 0.5 + y / 100.0)).collect();
            for (width, color) in [(3.5, DARK), (1.5, SUN)] {
                for i in 0..q.len() {
                    line(q[i], q[(i + 1) % q.len()], width, color);
                }
            }
            knobs = q;
        } else {
            let q = b.corners();
            let round = tool == HandleTool::Mask
                && self.mask(&c).is_some_and(|m| m.mask.kind == openvids_core::MaskKind::Ellipse);
            let shape: Vec<P> = if round {
                (0..48)
                    .map(|i| {
                        let a = f64::from(i) / 48.0 * std::f64::consts::TAU;
                        b.place.point(0.5 + a.cos() / 2.0, 0.5 + a.sin() / 2.0)
                    })
                    .collect()
            } else {
                q.to_vec()
            };
            for (width, color) in [(3.5, DARK), (1.5, SUN)] {
                for i in 0..shape.len() {
                    line(shape[i], shape[(i + 1) % shape.len()], width, color);
                }
            }
            knobs.extend(q);
            let sides = [mid(q[0], q[3]), mid(q[0], q[1]), mid(q[1], q[2]), mid(q[2], q[3])];
            knobs.extend((0..4).filter(|i| tool != HandleTool::Transform || i % 2 == 0).map(|i| sides[i]));
            if tool != HandleTool::Crop {
                let spin = Self::spin(s, &b);
                line(sides[1], spin, 1.5, SUN);
                knobs.push(spin);
            }
        }
        for k in knobs {
            line(k, k, 12.0, DARK);
            line(k, k, 9.0, SUN);
        }
        out
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Angle suivi par la main, au quart de degré ; par pas de 15° avec Maj, et une petite aimantation sur les angles droits.
fn turn(now: f64, o: P, from: P, to: P, shift: bool) -> f64 {
    let a = |p: P| (p.1 - o.1).atan2(p.0 - o.0).to_degrees();
    let mut v = now + (a(to) - a(from) + 540.0).rem_euclid(360.0) - 180.0;
    if shift {
        v = (v / 15.0).round() * 15.0;
    }
    let right = (v / 90.0).round() * 90.0;
    if (v - right).abs() < 1.5 { right } else { (v * 4.0).round() / 4.0 }
}

fn inside(q: &[P], p: P) -> bool {
    let mut yes = false;
    for i in 0..q.len() {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            yes = !yes;
        }
    }
    yes
}

struct MaskView {
    mask: openvids_core::Mask,
    points: Vec<P>,
}

struct MaskValue {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rotation: f64,
}

impl MaskView {
    fn value(&self, u: Time) -> MaskValue {
        let m = &self.mask;
        MaskValue {
            x: m.x.at(u),
            y: m.y.at(u),
            width: m.width.at(u),
            height: m.height.at(u),
            rotation: m.rotation.at(u),
        }
    }
}

/// Place d'un masque dans le cadre : il suit le clip.
fn mask_place(b: &Placement, m: &MaskValue) -> Placement {
    Placement {
        width: b.width * m.width / 100.0,
        height: b.height * m.height / 100.0,
        pivot: b.point(0.5 + m.x / 100.0, 0.5 + m.y / 100.0),
        anchor: (0.5, 0.5),
        angle: b.angle + m.rotation.to_radians(),
        flip: b.flip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openvids_core::{History, Track};

    fn scene() -> (Project, Id) {
        let mut p = Project::default();
        let id = p.active;
        let s = p.sequence_mut(id).unwrap();
        (s.width, s.height) = (1000, 500);
        while s.video.len() < 2 {
            s.video.push(Arc::new(Track::default()));
        }
        let solid = Clip {
            id: 900,
            duration: Time::secs(4),
            content: Content::Solid { color: "#ff0000".into() },
            ..Clip::default()
        };
        let mut small = Clip { id: 901, ..solid.clone() };
        small.look.scale = 40.0.into();
        Arc::make_mut(&mut s.video[0]).put(solid);
        Arc::make_mut(&mut s.video[1]).put(small);
        p.next_id = 1000;
        (p, id)
    }

    fn on<'a>(p: &'a Project, s: &'a Sequence) -> Scene<'a> {
        // Fenêtre deux fois plus petite que l'image, décalée de 10.
        let view = View { x: 10.0, y: 10.0, width: 500.0, height: 250.0, around: [0.0; 3] };
        Scene { project: p, sequence: s, t: Time::secs(1), view, dpr: 1.0 }
    }

    fn drag(h: &mut Handles, p: &Project, id: Id, a: P, b: P, shift: bool) -> (Act, Project) {
        let q = p.sequence(id).unwrap().clone();
        let s = on(p, &q);
        let first = h.down(&s, a);
        h.moved(&s, b, shift, true);
        let act = h.up(&s, b, shift, true);
        let mut out = History::new(p.clone(), true);
        if let Act::Commit(op) = act {
            out.apply(op).unwrap();
        }
        (first, Project::clone(out.project()))
    }

    #[test]
    fn a_click_selects_the_top_clip_and_a_drag_moves_it() {
        let (p, id) = scene();
        let mut h = Handles::default();
        h.overlay.tool = HandleTool::Transform;
        // Le petit, au milieu ; puis le grand, dans un coin.
        let (act, q) = drag(&mut h, &p, id, (260.0, 135.0), (310.0, 160.0), false);
        assert_eq!(act, Act::Select(Some(901)));
        let look = |p: &Project, c: Id| p.sequence(id).unwrap().clip(c).unwrap().look.clone();
        assert_eq!((look(&q, 901).x.v, look(&q, 901).y.v), (10.0, 10.0));
        let s = p.sequence(id).unwrap().clone();
        assert_eq!(h.down(&on(&p, &s), (15.0, 15.0)), Act::Select(Some(900)));
        assert_eq!(h.up(&on(&p, &s), (15.0, 15.0), false, false), Act::Cancel);
        assert_eq!(h.down(&on(&p, &s), (2.0, 2.0)), Act::Select(None));
    }

    #[test]
    fn corners_scale_the_knob_turns_and_sides_crop() {
        let (p, id) = scene();
        let mut h = Handles {
            overlay: Overlay { tool: HandleTool::Transform, clip: Some(901), ..Overlay::default() },
            ..Handles::default()
        };
        // Coin bas droit du petit : (700, 350) dans le cadre, (360, 185) dans la fenêtre. Deux fois plus loin du centre.
        let (_, q) = drag(&mut h, &p, id, (360.0, 185.0), (460.0, 235.0), false);
        assert_eq!(q.sequence(id).unwrap().clip(901).unwrap().look.scale.v, 80.0);
        // Rotation d'un quart de tour, au-dessus : (260, 85 - 26).
        let (_, q) = drag(&mut h, &p, id, (260.0, 59.0), (340.0, 135.0), false);
        assert_eq!(q.sequence(id).unwrap().clip(901).unwrap().look.rotation.v, 90.0);
        h.overlay = Overlay { tool: HandleTool::Crop, clip: Some(900), ..Overlay::default() };
        // Côté gauche, un cinquième vers l'intérieur.
        let (_, q) = drag(&mut h, &p, id, (10.0, 135.0), (110.0, 135.0), false);
        assert_eq!(q.sequence(id).unwrap().clip(900).unwrap().look.crop_left.v, 20.0);
        assert!(!h.strokes(&on(&p, &p.sequence(id).unwrap().clone())).is_empty());
    }

    #[test]
    fn dragging_near_the_middle_sticks_to_it() {
        let (p, id) = scene();
        let mut h = Handles {
            overlay: Overlay { tool: HandleTool::Transform, clip: Some(901), ..Overlay::default() },
            ..Handles::default()
        };
        let q = p.sequence(id).unwrap().clone();
        let s = on(&p, &q);
        h.down(&s, (260.0, 135.0));
        let Act::Preview(Op::SetMany { values, .. }) = h.moved(&s, (264.0, 170.0), false, false) else { panic!() };
        assert_eq!((values[0].1, values[1].1), (0.0, 14.0));
        assert_eq!(h.guides.len(), 1);
    }

    #[test]
    fn masks_follow_the_clip() {
        let (p, id) = scene();
        let mut hist = History::new(p, true);
        hist.apply(Op::AddMask { id: 901, effect: None, form: openvids_core::MaskKind::Rect }).unwrap();
        let p = Project::clone(hist.project());
        let mask = p.sequence(id).unwrap().clip(901).unwrap().masks[0].id;
        let mut h = Handles {
            overlay: Overlay { tool: HandleTool::Mask, clip: Some(901), mask: Some(mask), ..Overlay::default() },
            ..Handles::default()
        };
        // Un masque de moitié au milieu du petit clip (400 × 200 dans le cadre) : on le déplace d'un quart.
        let (_, q) = drag(&mut h, &p, id, (260.0, 135.0), (310.0, 135.0), false);
        let m = &q.sequence(id).unwrap().clip(901).unwrap().masks[0];
        assert_eq!((m.x.v, m.y.v), (25.0, 0.0));
    }
}
