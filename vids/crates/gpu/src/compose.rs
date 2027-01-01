//! Assemblage d'une image : chaque clip est converti, traité, masqué, puis posé sur ce qui est déjà là.

use std::collections::HashMap;
use std::sync::Arc;

use openvids_core::effects::TRANSITIONS;
use openvids_core::place::{Placement, fitted};
use openvids_core::plan::{Item, Layer, Picture, What};
use openvids_core::{Blend, Content, Fit, Shape, ShapeKind, Time, Title};

use crate::GpuError;
use crate::device::{Gpu, Mix, Pass, Tex, WORK};
use crate::effects::{CubeTex, polygon};
use crate::source::{Images, Uploads, convert};
use crate::text::{self, Shown, TextImage};

/// Texte déjà dessiné.
struct Written {
    title: Arc<Title>,
    size: (u32, u32),
    shown: Shown,
    /// Réduction du dessin, pour un générique plus haut que ce que la carte accepte.
    scale: f32,
    image: Option<(Arc<Tex>, TextImage)>,
}

pub struct Compositor {
    pub gpu: Gpu,
    pub(crate) uploads: Uploads,
    written: Vec<Written>,
    pub(crate) cubes: HashMap<String, Option<CubeTex>>,
    pub(crate) curves: Vec<([String; 4], Arc<Tex>)>,
    pub(crate) buffers: Vec<wgpu::Buffer>,
}

/// Mouvement d'un titre à un instant.
struct Moves {
    x: f64,
    y: f64,
    scale: f64,
    opacity: f64,
    blur: f64,
    shown: Shown,
}

type Size = (u32, u32);

impl Compositor {
    pub fn headless() -> Result<Compositor, GpuError> {
        Ok(Self::new(Gpu::headless()?))
    }

    pub fn new(gpu: Gpu) -> Compositor {
        Compositor {
            gpu,
            uploads: Uploads::default(),
            written: vec![],
            cubes: HashMap::new(),
            curves: vec![],
            buffers: vec![],
        }
    }

    pub fn lost(&self) -> bool {
        self.gpu.lost()
    }

    /// Fait comme si Windows avait redémarré la carte : pour les essais.
    #[doc(hidden)]
    pub fn lose(&self) {
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        self.gpu.device.destroy();
    }

    /// Rend la mémoire de la carte : projet fermé, ou application en arrière-plan.
    pub fn forget(&mut self) {
        self.uploads.clear();
        self.written.clear();
        self.cubes.clear();
    }

    /// Une LUT modifiée sur le disque sera relue.
    pub fn forget_luts(&mut self) {
        self.cubes.clear();
    }

    /// Compose une image à la taille voulue.
    pub fn picture(&mut self, p: &Picture, width: u32, height: u32, images: &dyn Images) -> Result<Arc<Tex>, GpuError> {
        let acc = self.gpu.work(width, height);
        let bg = text::color(&p.background).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        self.run_into(&acc, "fs_fill", [None; 3], &[bg[0], bg[1], bg[2], 1.0]);
        let out = self.items(acc, p, images);
        let out = match &p.caption {
            Some((words, style, bottom)) => self.caption(out, words, style, *bottom),
            None => out,
        };
        self.gpu.end();
        self.gpu.outcome().map(|()| out)
    }

    /// Une seule image de média, sans montage : moniteur source.
    pub fn plain(&mut self, s: &crate::Source, width: u32) -> Result<Arc<Tex>, GpuError> {
        let t = convert(&mut self.gpu, &mut self.uploads, s, f64::from(width));
        self.gpu.end();
        self.gpu.outcome()?;
        t.ok_or_else(|| GpuError::Device("image vide".into()))
    }

    fn clear(&mut self, (w, h): Size) -> Arc<Tex> {
        let t = self.gpu.work(w, h);
        self.run_into(&t, "fs_fill", [None; 3], &[0.0; 4]);
        t
    }

    fn items(&mut self, mut acc: Arc<Tex>, p: &Picture, images: &dyn Images) -> Arc<Tex> {
        for item in &p.items {
            acc = match item {
                Item::Layer(l) => self.layer(acc, l, p, images),
                Item::Adjust(l) => self.adjust(acc, l, images),
                Item::Transition { kind, progress, from, to } => {
                    self.transition(acc, kind, *progress, from.as_ref(), to.as_ref(), p, images)
                }
            };
        }
        acc
    }

    fn adjust(&mut self, acc: Arc<Tex>, l: &Layer, images: &dyn Images) -> Arc<Tex> {
        let after = self.effects(acc.clone(), &l.clip.effects, l.u, (0, l.since), images);
        let k = (l.clip.look.opacity.at(l.u) / 100.0).clamp(0.0, 1.0) as f32;
        if l.clip.masks.is_empty() && k >= 1.0 {
            return after;
        }
        let cover = if l.clip.masks.is_empty() { self.gpu.white() } else { self.cover(&acc, &l.clip.masks, l.u) };
        self.run("fs_mix", &acc, [Some(&acc), Some(&after), Some(&cover)], &[k])
    }

    fn transition(
        &mut self,
        acc: Arc<Tex>,
        kind: &str,
        progress: f64,
        from: Option<&Layer>,
        to: Option<&Layer>,
        p: &Picture,
        images: &dyn Images,
    ) -> Arc<Tex> {
        let size = (acc.width, acc.height);
        let mut side = |l: Option<&Layer>| {
            let l = l?;
            let t = match (&l.clip.content, l.clip.content == Content::Adjustment) {
                (_, true) => {
                    // Un calque de réglage apparaît en fondu : on mélange l'image traitée et l'image d'origine.
                    self.adjust(acc.clone(), l, images)
                }
                _ => {
                    let empty = self.clear(size);
                    self.layer(empty, l, p, images)
                }
            };
            Some(t)
        };
        let (mut a, mut b) = (side(from), side(to));
        let adjusting = [from, to].iter().flatten().any(|l| l.clip.content == Content::Adjustment);
        if adjusting {
            a = a.or_else(|| Some(acc.clone()));
            b = b.or_else(|| Some(acc.clone()));
        }
        let mut id = TRANSITIONS.iter().position(|t| t.id == kind).unwrap_or(0);
        if adjusting {
            id = 0;
        }
        if kind == "blur" {
            let s = (progress * std::f64::consts::PI).sin().max(0.0) * 0.05 * f64::from(size.1);
            a = a.map(|t| self.blur(&t, s));
            b = b.map(|t| self.blur(&t, s));
            id = 0;
        }
        let has = |t: &Option<Arc<Tex>>| f32::from(u8::from(t.is_some()));
        let v = [id as f32, progress as f32, has(&a), has(&b), size.0 as f32 / size.1 as f32, size.1 as f32];
        let mixed = self.run("fs_transition", &acc, [a.as_deref(), b.as_deref(), None], &v);
        let blend = to.or(from).map(|l| l.clip.look.blend).unwrap_or_default();
        self.stack(acc, &mixed, if adjusting { Blend::Normal } else { blend })
    }

    /// Pose une image de la taille du cadre sur le fond.
    fn stack(&mut self, acc: Arc<Tex>, layer: &Tex, blend: Blend) -> Arc<Tex> {
        if blend == Blend::Normal {
            self.gpu.pass(&Pass {
                shader: "fs_copy",
                to: &acc.view,
                format: WORK,
                clear: false,
                mix: Mix::Over,
                inputs: [Some(&layer.view), None, None],
                cube: None,
                params: &[],
            });
            return acc;
        }
        let mode = Blend::ALL.iter().position(|b| b.0 == blend).unwrap_or(0);
        self.run("fs_blend", &acc, [Some(&acc), Some(layer), None], &[mode as f32])
    }

    fn layer(&mut self, acc: Arc<Tex>, l: &Layer, p: &Picture, images: &dyn Images) -> Arc<Tex> {
        let c = &l.clip;
        let frame = (f64::from(acc.width), f64::from(acc.height));
        let full = (f64::from(p.width), f64::from(p.height));
        let m = moves(l);
        let zoom = c.look.scale.at(l.u).max(0.0) / 100.0;
        let opacity = (c.look.opacity.at(l.u) / 100.0).clamp(0.0, 1.0) * m.opacity;
        if opacity <= 0.0 || zoom <= 0.0 {
            return acc;
        }
        // Taille de l'image d'origine, et l'image elle-même.
        let mut at = (0, Time::ZERO);
        let (size, tex) = match &l.what {
            What::Media { media, t } => {
                at = (*media, *t);
                let Some(s) = images.image(*media, *t) else { return acc };
                let size = (f64::from(s.width), f64::from(s.height));
                let need = fitted(c.look.fit, size, frame, full).0 * zoom;
                let Some(t) = convert(&mut self.gpu, &mut self.uploads, &s, need) else { return acc };
                (size, t)
            }
            What::Nested(inner) => {
                let size = (f64::from(inner.width), f64::from(inner.height));
                let need = fitted(c.look.fit, size, frame, full);
                let k = (need.0 * zoom / size.0).clamp(0.01, 1.0);
                let (w, h) = ((size.0 * k).round().max(1.0) as u32, (size.1 * k).round().max(1.0) as u32);
                let empty = self.clear((w, h));
                (size, self.items(empty, inner, images))
            }
            What::Drawn => {
                // Un titre agrandi se dessine plus finement, plutôt que de s'étirer.
                let k = ((zoom * m.scale * 2.0).ceil() / 2.0).clamp(1.0, 2.0);
                let max = f64::from(self.gpu.max_side());
                let k = k.min(max / frame.0).min(max / frame.1);
                let (w, h) = ((frame.0 * k) as u32, (frame.1 * k) as u32);
                let Some(t) = self.drawn(l, (w, h), m.shown) else { return acc };
                (frame, t)
            }
        };
        let mut tex = self.effects(tex, &c.effects, l.u, at, images);
        if m.blur > 0.0 {
            tex = self.blur(&tex, m.blur * f64::from(tex.height));
        }
        if !c.masks.is_empty() {
            let cover = self.cover(&tex, &c.masks, l.u);
            tex = self.run("fs_masked", &tex, [Some(&tex), Some(&cover), None], &[]);
        }
        let mut place = Placement::of(c, l.u, size, frame, full);
        place.width *= m.scale;
        place.height *= m.scale;
        place.pivot.0 += m.x * frame.0;
        place.pivot.1 += m.y * frame.1;
        let crop = [&c.look.crop_left, &c.look.crop_top, &c.look.crop_right, &c.look.crop_bottom]
            .map(|p| (p.at(l.u) / 100.0).clamp(0.0, 1.0));

        let direct = c.look.blend == Blend::Normal;
        let to = if direct { acc.clone() } else { self.clear((acc.width, acc.height)) };
        if c.look.fit == Fit::Blur && (place.width < frame.0 - 0.5 || place.height < frame.1 - 0.5) {
            // Les bandes se remplissent de la même image, floue et un peu assombrie.
            let k = (tex.height / 135).max(1);
            let small = self.gpu.work((tex.width / k).max(1), (tex.height / k).max(1));
            self.run_into(&small, "fs_copy", [Some(&tex), None, None], &[]);
            let soft = self.blur(&small, f64::from(small.height) * 0.05);
            let (w, h) = fitted(Fit::Cover, size, frame, full);
            let behind = Placement {
                width: w * 1.1,
                height: h * 1.1,
                pivot: (frame.0 / 2.0, frame.1 / 2.0),
                anchor: (0.5, 0.5),
                angle: 0.0,
                flip: place.flip,
            };
            self.put(&to, &soft, &behind, [0.0; 4], opacity);
            // Assombri : un voile noir à 30 %.
            let veil = self.gpu.work(1, 1);
            self.run_into(&veil, "fs_fill", [None; 3], &[0.0, 0.0, 0.0, (0.3 * opacity) as f32]);
            self.stack(to.clone(), &veil, Blend::Normal);
        }
        self.put(&to, &tex, &place, crop, opacity);
        if direct { acc } else { self.stack(acc, &to, c.look.blend) }
    }

    /// Pose `tex` dans `to` selon sa place.
    fn put(&mut self, to: &Tex, tex: &Tex, place: &Placement, crop: [f64; 4], opacity: f64) {
        let [a, b] = place.inverse().map(|r| r.map(|v| v as f32));
        let ratio = f64::from(tex.width) / place.width.max(1e-6);
        // Pixel pour pixel, on recopie ; sinon on agrandit net, ou on réduit en moyennant.
        let whole = |v: f64| (v - v.round()).abs() < 1e-3;
        let corner = place.point(0.0, 0.0);
        let exact = (ratio - 1.0).abs() < 1e-6
            && (f64::from(tex.height) - place.height).abs() < 1e-3
            && place.angle == 0.0
            && whole(corner.0)
            && whole(corner.1);
        let filter = if exact {
            0.0
        } else if ratio > 1.02 {
            2.0
        } else {
            1.0
        };
        let v = [
            [a[0], a[1], a[2], 0.0],
            [b[0], b[1], b[2], 0.0],
            [crop[0] as f32, crop[1] as f32, (1.0 - crop[2]) as f32, (1.0 - crop[3]) as f32],
            [place.width as f32, place.height as f32, opacity as f32, filter],
        ];
        self.gpu.pass(&Pass {
            shader: "fs_place",
            to: &to.view,
            format: WORK,
            clear: false,
            mix: Mix::Over,
            inputs: [Some(&tex.view), None, None],
            cube: None,
            params: v.as_flattened(),
        });
    }

    /// Titre, forme ou couleur, dans une image de la taille du cadre.
    fn drawn(&mut self, l: &Layer, size: Size, shown: Shown) -> Option<Arc<Tex>> {
        match &l.clip.content {
            Content::Solid { color } => {
                let [r, g, b, a] = text::color(color).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let t = self.gpu.work(size.0, size.1);
                self.run_into(&t, "fs_fill", [None; 3], &[r * a, g * a, b * a, a]);
                Some(t)
            }
            Content::Shape { shape } => {
                let t = self.gpu.work(size.0, size.1);
                self.run_into(&t, "fs_shape", [None; 3], shape_params(shape, size).as_flattened());
                Some(t)
            }
            Content::Title { title } => {
                let to = self.clear(size);
                let i = self.write(title, size, shown);
                let w = self.written.get(i)?;
                let (tex, img) = w.image.as_ref()?;
                let k = f64::from(w.scale);
                let (fw, fh) = (f64::from(size.0), f64::from(size.1));
                let (bw, bh) = (f64::from(img.block.0) / k, f64::from(img.block.1) / k);
                let top = if title.roll {
                    let len = (l.clip.duration.0 as f64).max(1.0);
                    fh - (fh + bh) * (l.since.0 as f64 / len).clamp(0.0, 1.0)
                } else {
                    (fh - bh) / 2.0
                };
                // Au pixel près tant que rien ne bouge : les lettres restent nettes.
                let x = ((fw - bw) / 2.0 + f64::from(img.left) / k).round();
                let y = top + f64::from(img.top) / k;
                let y = if title.roll { y } else { y.round() };
                let place = at(x, y, f64::from(img.width) / k, f64::from(img.height) / k);
                let tex = tex.clone();
                self.put(&to, &tex, &place, [0.0; 4], 1.0);
                Some(to)
            }
            _ => None,
        }
    }

    /// Rang du texte dans la réserve, dessiné si besoin.
    fn write(&mut self, title: &Arc<Title>, size: Size, shown: Shown) -> usize {
        let same =
            |w: &Written| w.size == size && w.shown == shown && (Arc::ptr_eq(&w.title, title) || *w.title == **title);
        if let Some(i) = self.written.iter().position(same) {
            // Le plus récent à la fin : le début s'oublie d'abord.
            let w = self.written.remove(i);
            self.written.push(w);
            return self.written.len() - 1;
        }
        let max = self.gpu.max_side() as f32;
        let mut scale = 1.0;
        let (w, h) = (size.0 as f32, size.1 as f32);
        let mut img = text::draw(title, w, h, shown);
        if let Some(i) = &img {
            let over = (i.width.max(i.height)) as f32 / max;
            if over >= 1.0 {
                scale = 0.95 / over;
                img = text::draw(title, w * scale, h * scale, shown);
            }
        }
        let image = img.map(|mut i| {
            let data = std::mem::take(&mut i.rgba);
            (self.gpu.upload(i.width, i.height, wgpu::TextureFormat::Rgba8Unorm, &data, i.width * 4), i)
        });
        if self.written.len() >= 24 {
            self.written.remove(0);
        }
        self.written.push(Written { title: title.clone(), size, shown, scale, image });
        self.written.len() - 1
    }

    fn caption(&mut self, acc: Arc<Tex>, words: &str, style: &Arc<Title>, bottom: f64) -> Arc<Tex> {
        let title = Arc::new(Title { text: words.into(), ..(**style).clone() });
        let size = (acc.width, acc.height);
        let i = self.write(&title, size, Shown::All);
        let Some((tex, img)) = self.written.get(i).and_then(|w| w.image.as_ref()) else { return acc };
        let x = (f64::from(size.0) - f64::from(img.block.0)) / 2.0 + f64::from(img.left);
        let y = f64::from(size.1) * (1.0 - bottom / 100.0) - f64::from(img.block.1) + f64::from(img.top);
        let place = at(x.round(), y.round(), f64::from(img.width), f64::from(img.height));
        let tex = tex.clone();
        self.put(&acc, &tex, &place, [0.0; 4], 1.0);
        acc
    }
}

fn at(x: f64, y: f64, width: f64, height: f64) -> Placement {
    Placement { width, height, pivot: (x, y), anchor: (0.0, 0.0), angle: 0.0, flip: (false, false) }
}

fn shape_params(s: &Shape, size: Size) -> Vec<[f32; 4]> {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let k = h / 100.0;
    let half = (s.width as f32 * k / 2.0, s.height as f32 * k / 2.0);
    let paint = |c: &str| text::color(c).map_or([0.0; 4], |[r, g, b, a]| [r * a, g * a, b * a, a]);
    let line = if s.stroke.is_empty() { 0.0 } else { s.stroke_width.max(0.0) as f32 * k };
    let star = |n: usize| {
        (0..n * 2).map(move |i| {
            let r = if i % 2 == 0 { 1.0 } else { 0.42 };
            let a = std::f32::consts::PI * (i as f32 / n as f32 - 0.5);
            (a.cos() * r, a.sin() * r)
        })
    };
    let (kind, points): (f32, Vec<(f32, f32)>) = match s.form {
        ShapeKind::Rect | ShapeKind::Line => (0.0, vec![]),
        ShapeKind::Ellipse => (1.0, vec![]),
        ShapeKind::Triangle => (2.0, vec![(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]),
        ShapeKind::Star => (2.0, star(5).collect()),
        ShapeKind::Arrow => {
            // La pointe garde ses proportions quand la flèche s'allonge.
            let head = 1.0 - (half.1 * 1.6 / half.0.max(1.0)).min(1.4);
            (2.0, vec![(-1.0, -0.36), (head, -0.36), (head, -1.0), (1.0, 0.0), (head, 1.0), (head, 0.36), (-1.0, 0.36)])
        }
    };
    let mut radius = (s.radius as f32 / 100.0 * half.0.min(half.1) * 2.0).max(0.0);
    let mut shrink = 0.0;
    if kind == 2.0 {
        // Pour un polygone, le rayon arrondit vers l'extérieur : on rentre d'autant.
        radius = radius.min(half.0.min(half.1) * 0.5);
        shrink = radius;
    }
    let n = points.len();
    let mut p = vec![
        [w, h, w / 2.0, h / 2.0],
        [half.0, half.1, 0.0, 0.0],
        [kind, radius, line, n as f32],
        if s.fill.is_empty() { [0.0; 4] } else { paint(&s.fill) },
        paint(&s.stroke),
    ];
    p.resize(8, [0.0; 4]);
    p.extend(polygon(points.into_iter().map(|q| (q.0 * (half.0 - shrink), q.1 * (half.1 - shrink)))));
    p
}

fn moves(l: &Layer) -> Moves {
    let mut m = Moves { x: 0.0, y: 0.0, scale: 1.0, opacity: 1.0, blur: 0.0, shown: Shown::All };
    let Content::Title { title } = &l.clip.content else { return m };
    let part = |t: Time, len: Time| if len <= Time::ZERO { 1.0 } else { (t.0 as f64 / len.0 as f64).clamp(0.0, 1.0) };
    let left = l.clip.duration - l.since;
    for (kind, k, out) in [
        (title.enter.as_str(), part(l.since, title.enter_time), false),
        (title.leave.as_str(), part(left, title.leave_time), true),
    ] {
        if k >= 1.0 || kind.is_empty() {
            continue;
        }
        let ease = 1.0 - (1.0 - k).powi(3);
        let far = 1.0 - ease;
        // Au départ, on continue dans le même sens au lieu de rebrousser chemin.
        let side = if out { -1.0 } else { 1.0 };
        let fade = (k * 1.6).min(1.0);
        match kind {
            "rise" => (m.y, m.opacity) = (m.y + far * 0.07 * side, m.opacity * fade),
            "fall" => (m.y, m.opacity) = (m.y - far * 0.07 * side, m.opacity * fade),
            "left" => (m.x, m.opacity) = (m.x - far * 0.12 * side, m.opacity * fade),
            "right" => (m.x, m.opacity) = (m.x + far * 0.12 * side, m.opacity * fade),
            "pop" => {
                // Dépasse un peu, puis se pose.
                let x = k - 1.0;
                let back = 1.0 + 2.7 * x.powi(3) + 1.7 * x.powi(2);
                (m.scale, m.opacity) = (m.scale * (0.6 + 0.4 * back), m.opacity * fade);
            }
            "zoom" => (m.scale, m.opacity) = (m.scale * (1.0 + far * 0.35 * side), m.opacity * fade),
            "blur" => (m.blur, m.opacity) = (m.blur.max(far * 0.03), m.opacity * fade),
            "type" | "words" => {
                let words = kind == "words";
                let n = (text::count(&title.text, words) as f64 * k).floor() as usize;
                m.shown = if words { Shown::Words(n) } else { Shown::Letters(n) };
            }
            _ => m.opacity *= k,
        }
    }
    m
}
