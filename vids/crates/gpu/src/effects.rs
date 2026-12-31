//! Les effets du registre, traduits en passes.

use std::sync::Arc;

use half::f16;
use openvids_core::{Effect, Id, Mask, MaskKind, Time};

use crate::compose::Compositor;
use crate::device::{Mix, Pass, Tex, WORK};
use crate::source::Images;
use crate::{lut, text};

pub(crate) const COVER: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// Cube de couleurs déjà sur la carte.
pub(crate) struct CubeTex {
    pub tex: Tex,
    pub size: u32,
    pub low: [f32; 3],
    pub high: [f32; 3],
}

impl Compositor {
    /// Une passe qui remplit une nouvelle image de la taille de `like`.
    pub(crate) fn run(
        &mut self,
        shader: &'static str,
        like: &Tex,
        inputs: [Option<&Tex>; 3],
        params: &[f32],
    ) -> Arc<Tex> {
        let to = self.gpu.work(like.width, like.height);
        self.run_into(&to, shader, inputs, params);
        to
    }

    pub(crate) fn run_into(&mut self, to: &Tex, shader: &'static str, inputs: [Option<&Tex>; 3], params: &[f32]) {
        self.gpu.pass(&Pass {
            shader,
            to: &to.view,
            format: WORK,
            clear: true,
            mix: Mix::Replace,
            inputs: inputs.map(|i| i.map(|t| &t.view)),
            cube: None,
            params,
        });
    }

    /// Flou gaussien. `sigma` en pixels de l'image.
    pub(crate) fn blur(&mut self, tex: &Arc<Tex>, sigma: f64) -> Arc<Tex> {
        if sigma < 0.15 {
            return tex.clone();
        }
        let mut t = tex.clone();
        let mut s = sigma;
        // Un grand flou se calcule sur une image réduite : même résultat, cent fois moins de travail.
        while s > 4.0 && t.width > 8 && t.height > 8 {
            let small = self.gpu.work(t.width.div_ceil(2), t.height.div_ceil(2));
            self.run_into(&small, "fs_copy", [Some(&t), None, None], &[]);
            t = small;
            s /= 2.0;
        }
        let n = (s * 3.0).ceil().clamp(1.0, 30.0) as f32;
        let across = self.run("fs_gauss", &t, [Some(&t), None, None], &[1.0 / t.width as f32, 0.0, s as f32, n]);
        let mut out = self.run("fs_gauss", &t, [Some(&across), None, None], &[0.0, 1.0 / t.height as f32, s as f32, n]);
        if out.width != tex.width || out.height != tex.height {
            out = self.run("fs_smooth", tex, [Some(&out), None, None], &[]);
        }
        out
    }

    /// Applique les effets d'image d'un clip, dans l'ordre. `t` : instant du média.
    pub(crate) fn effects(
        &mut self,
        tex: Arc<Tex>,
        list: &[Effect],
        u: Time,
        from: (Id, Time),
        images: &dyn Images,
    ) -> Arc<Tex> {
        let mut now = tex;
        for e in list.iter().filter(|e| !e.disabled) {
            let Some(after) = self.effect(&now, e, u, from, images) else { continue };
            now = match &e.mask {
                None => after,
                Some(m) => {
                    let cover = self.cover(&now, std::slice::from_ref(m), u);
                    self.run("fs_mix", &now, [Some(&now), Some(&after), Some(&cover)], &[1.0])
                }
            };
        }
        now
    }

    fn effect(
        &mut self,
        tex: &Arc<Tex>,
        e: &Effect,
        u: Time,
        from: (Id, Time),
        images: &dyn Images,
    ) -> Option<Arc<Tex>> {
        let v = |name: &str| e.value(name, u);
        let pc = |name: &str| (v(name) / 100.0) as f32;
        let (w, h) = (tex.width as f32, tex.height as f32);
        // Les rayons sont en millièmes de la hauteur : l'aperçu réduit ressemble à l'export.
        let px = |r: f64| r / 1000.0 * f64::from(tex.height);
        let one = [Some(&**tex), None, None];
        Some(match e.kind.as_str() {
            "grade" => {
                let (a, b) = (v("temperature") / 100.0, v("tint") / 100.0);
                let g = [2f64.powf(0.55 * a), 2f64.powf(-0.35 * b), 2f64.powf(-0.55 * a)];
                // La balance change la couleur, pas la lumière.
                let y = 0.2126 * g[0] + 0.7152 * g[1] + 0.0722 * g[2];
                let g = g.map(|x| (x / y) as f32);
                let p = [
                    [v("exposure") as f32, pc("contrast"), pc("highlights"), pc("shadows")],
                    [pc("whites"), pc("blacks"), pc("vibrance"), pc("saturation")],
                    [g[0], g[1], g[2], 0.0],
                ];
                if p[0] == [0.0; 4] && p[1] == [0.0; 4] && a == 0.0 && b == 0.0 {
                    return None;
                }
                self.run("fs_grade", tex, one, p.as_flattened())
            }
            "wheels" => {
                let one_wheel = |n: &str| ["x", "y", "l"].map(|c| v(&format!("{n}_{c}")) as f32);
                let p = ["lift", "gamma", "gain"].map(|n| {
                    let [x, y, l] = one_wheel(n);
                    [x, y, l, 0.0]
                });
                self.run("fs_wheels", tex, one, p.as_flattened())
            }
            "curves" => {
                let table = self.curve_table(e);
                self.run("fs_curves", tex, [Some(tex), Some(&table), None], &[pc("amount")])
            }
            "hues" => {
                const BANDS: [(&str, f32); 8] = [
                    ("red", 0.0),
                    ("orange", 30.0),
                    ("yellow", 60.0),
                    ("green", 120.0),
                    ("aqua", 180.0),
                    ("blue", 235.0),
                    ("purple", 270.0),
                    ("magenta", 310.0),
                ];
                let p = BANDS
                    .map(|(n, a)| [pc(&format!("{n}_h")), pc(&format!("{n}_s")), pc(&format!("{n}_l")), a / 360.0]);
                self.run("fs_hues", tex, one, p.as_flattened())
            }
            "lut" => {
                let path = e.data.get("path").filter(|p| !p.is_empty())?.clone();
                let amount = pc("amount");
                self.load_cube(&path);
                let to = self.gpu.work(tex.width, tex.height);
                let Some(Some(c)) = self.cubes.get(&path) else { return None };
                let ([a, b, d], [x, y, z]) = (c.low, c.high);
                self.gpu.pass(&Pass {
                    shader: "fs_lut",
                    to: &to.view,
                    format: WORK,
                    clear: true,
                    mix: Mix::Replace,
                    inputs: [Some(&tex.view), None, None],
                    cube: Some(&c.tex.view),
                    params: &[amount, c.size as f32, 0.0, 0.0, a, b, d, 0.0, x, y, z, 0.0],
                });
                to
            }
            "key" => {
                let [r, g, b, _] = e.data.get("color").and_then(|c| text::color(c)).unwrap_or([0.0, 0.69, 0.25, 1.0]);
                let p = [r, g, b, 0.0, pc("tolerance"), pc("softness"), pc("spill"), 0.0];
                self.run("fs_key", tex, one, &p)
            }
            "stabilize" => {
                let m = images.motion(from.0, e, from.1, u)?;
                let (s, c) = m.angle.sin_cos();
                let k = 1.0 / m.zoom.max(0.01);
                let a = f64::from(w / h);
                // Autour du centre, sans déformer : l'angle se compte en pixels carrés.
                let row = |x: f64, y: f64| [x * k, y * k, 0.5 - (x + y) * k * 0.5];
                let (mut p, mut q) = (row(c, s / a), row(-s * a, c));
                p[2] -= m.x;
                q[2] -= m.y;
                let f =
                    |r: [f64; 3], n: f32| [(r[0] / f64::from(w)) as f32, (r[1] / f64::from(h)) as f32, r[2] as f32, n];
                let v = [f(p, 0.0), f(q, 0.0), [0.0, 0.0, 1.0, 1.0], [w * m.zoom as f32, h * m.zoom as f32, 1.0, 1.0]];
                self.run("fs_place", tex, one, v.as_flattened())
            }
            "blur" => self.blur(tex, px(v("radius")) * 0.5),
            "mosaic" => {
                let side = pc("size").max(0.001) * h;
                self.run("fs_mosaic", tex, one, &[side / w, side / h])
            }
            "sharpen" => {
                let soft = self.blur(tex, (px(v("radius")) * 1.0).max(0.4));
                self.run("fs_sharpen", tex, [Some(tex), Some(&soft), None], &[pc("amount") * 1.5])
            }
            "glow" => {
                let bright = self.run("fs_bright", tex, one, &[pc("threshold")]);
                let soft = self.blur(&bright, px(v("radius")));
                self.run("fs_glow", tex, [Some(tex), Some(&soft), None], &[pc("amount") * 2.0])
            }
            "grain" => {
                let rows = 540.0 / v("size").max(0.1) as f32;
                // Un nouveau grain vingt-quatre fois par seconde, le même à chaque lecture.
                let seed = (u.0.div_euclid(Time::secs(1).0 / 24) as u32).wrapping_mul(2654435761) % 1021;
                self.run("fs_grain", tex, one, &[pc("amount") * 0.35, rows * w / h, rows, seed as f32])
            }
            "vignette" => {
                let size = pc("size");
                self.run("fs_vignette", tex, one, &[pc("amount"), size * 0.9, 0.05 + pc("softness") * 0.9, w / h])
            }
            _ => return None,
        })
    }

    fn curve_table(&mut self, e: &Effect) -> Arc<Tex> {
        let key = ["rgb", "r", "g", "b"].map(|k| e.data.get(k).cloned().unwrap_or_default());
        if let Some((_, t)) = self.curves.iter().find(|(k, _)| *k == key) {
            return t.clone();
        }
        let all = lut::curve(e.data.get("rgb"));
        let own = ["r", "g", "b"].map(|k| lut::curve(e.data.get(k)));
        let mut data: Vec<f16> = Vec::with_capacity(4096);
        for i in 0..1024 {
            let x = all(f64::from(i) / 1023.0);
            data.extend(own.iter().map(|c| f16::from_f64(c(x))));
            data.push(f16::ONE);
        }
        let t = self.gpu.upload(1024, 1, WORK, bytemuck::cast_slice(&data), 8192);
        if self.curves.len() >= 32 {
            self.curves.remove(0);
        }
        self.curves.push((key, t.clone()));
        t
    }

    fn load_cube(&mut self, path: &str) {
        if self.cubes.contains_key(path) {
            return;
        }
        if self.cubes.len() >= 16 {
            self.cubes.clear();
        }
        let cube = lut::read(std::path::Path::new(path)).ok().map(|c| {
            let data: Vec<f16> = c.rgb.iter().flat_map(|v| [v[0], v[1], v[2], 1.0].map(f16::from_f32)).collect();
            CubeTex { tex: self.gpu.upload_cube(c.size, &data), size: c.size, low: c.low, high: c.high }
        });
        self.cubes.insert(path.into(), cube);
    }

    /// Couverture des masques : les pleins s'ajoutent, les inversés creusent.
    pub(crate) fn cover(&mut self, like: &Tex, masks: &[Mask], u: Time) -> Arc<Tex> {
        let to = self.gpu.texture(like.width, like.height, COVER);
        let solid = masks.iter().any(|m| !m.inverted);
        let mut fill = |params: &[f32], shader: &'static str, clear: bool, mix: Mix| {
            self.gpu.pass(&Pass {
                shader,
                to: &to.view,
                format: COVER,
                clear,
                mix,
                inputs: [None; 3],
                cube: None,
                params,
            });
        };
        fill(&[if solid { 0.0 } else { 1.0 }; 4], "fs_fill", true, Mix::Replace);
        let (w, h) = (like.width as f32, like.height as f32);
        for inverted in [false, true] {
            for m in masks.iter().filter(|m| m.inverted == inverted) {
                let at = |p: &openvids_core::Param| (p.at(u) / 100.0) as f32;
                let half = [at(&m.width).max(0.0) * w / 2.0, at(&m.height).max(0.0) * h / 2.0];
                let (kind, n) = match m.kind {
                    MaskKind::Rect => (0.0, 0),
                    MaskKind::Ellipse => (1.0, 0),
                    MaskKind::Path => (2.0, m.points.len().min(112)),
                };
                if m.kind == MaskKind::Path && n < 3 {
                    continue;
                }
                let mut p = vec![
                    [w, h, (0.5 + at(&m.x)) * w, (0.5 + at(&m.y)) * h],
                    [half[0], half[1], m.rotation.at(u).to_radians() as f32, at(&m.feather).max(0.0) * h],
                    [kind, at(&m.opacity).clamp(0.0, 1.0), f32::from(u8::from(m.inverted)), n as f32],
                ];
                p.resize(8, [0.0; 4]);
                p.extend(polygon(
                    m.points.iter().take(n).map(|q| ((q.0 / 50.0) as f32 * half[0], (q.1 / 50.0) as f32 * half[1])),
                ));
                fill(p.as_flattened(), "fs_mask", false, if inverted { Mix::Multiply } else { Mix::Max });
            }
        }
        to
    }
}

/// Points rangés deux par vecteur.
pub(crate) fn polygon(points: impl Iterator<Item = (f32, f32)>) -> Vec<[f32; 4]> {
    let flat: Vec<(f32, f32)> = points.collect();
    flat.chunks(2)
        .map(|c| {
            let a = c.first().copied().unwrap_or_default();
            let b = c.get(1).copied().unwrap_or_default();
            [a.0, a.1, b.0, b.1]
        })
        .collect()
}
