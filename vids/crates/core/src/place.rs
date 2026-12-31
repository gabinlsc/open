//! Où tombe un clip dans l'image : la même géométrie sert au rendu et aux poignées de l'interface.

use crate::model::{Clip, Fit};
use crate::time::Time;

/// Place d'une image dans le cadre, en pixels de la cible.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Taille affichée, échelle comprise.
    pub width: f64,
    pub height: f64,
    /// Point fixe de la rotation dans le cadre, puis dans l'image (0,5 : son milieu).
    pub pivot: (f64, f64),
    pub anchor: (f64, f64),
    /// En radians, dans le sens des aiguilles d'une montre.
    pub angle: f64,
    pub flip: (bool, bool),
}

/// Taille d'une image `source` ajustée au cadre `frame`, à l'échelle 100 %. `full` : taille du cadre en vraie grandeur.
pub fn fitted(fit: Fit, source: (f64, f64), frame: (f64, f64), full: (f64, f64)) -> (f64, f64) {
    let (sw, sh) = (source.0.max(1.0), source.1.max(1.0));
    let (kx, ky) = (frame.0 / sw, frame.1 / sh);
    let k = match fit {
        Fit::Contain | Fit::Blur => kx.min(ky),
        Fit::Cover => kx.max(ky),
        Fit::Actual => frame.0 / full.0.max(1.0),
    };
    // Une vidéo de 1920 × 1088 dans un cadre de 1080 : pas de liseré d'un demi-pixel.
    let snap = |v: f64, to: f64| if (v - to).abs() < 1.0 { to } else { v };
    (snap(sw * k, frame.0), snap(sh * k, frame.1))
}

impl Placement {
    pub fn of(c: &Clip, u: Time, source: (f64, f64), frame: (f64, f64), full: (f64, f64)) -> Placement {
        let l = &c.look;
        let (w, h) = fitted(l.fit, source, frame, full);
        let s = l.scale.at(u).max(0.0) / 100.0;
        let anchor = (l.anchor_x.at(u) / 100.0, l.anchor_y.at(u) / 100.0);
        Placement {
            width: w * s * l.stretch.at(u).max(0.0) / 100.0,
            height: h * s,
            pivot: (
                frame.0 * (0.5 + l.x.at(u) / 100.0) + anchor.0 * w,
                frame.1 * (0.5 + l.y.at(u) / 100.0) + anchor.1 * h,
            ),
            anchor: (0.5 + anchor.0, 0.5 + anchor.1),
            angle: l.rotation.at(u).to_radians(),
            flip: (l.flip_h, l.flip_v),
        }
    }

    /// Du cadre vers l'image : deux lignes d'une matrice affine, à appliquer à `(x, y, 1)`.
    pub fn inverse(&self) -> [[f64; 3]; 2] {
        let (s, c) = self.angle.sin_cos();
        let (w, h) = (self.width.max(1e-6), self.height.max(1e-6));
        let (px, py) = self.pivot;
        let mut a = [c / w, s / w, self.anchor.0 - (c * px + s * py) / w];
        let mut b = [-s / h, c / h, self.anchor.1 - (c * py - s * px) / h];
        if self.flip.0 {
            a = [-a[0], -a[1], 1.0 - a[2]];
        }
        if self.flip.1 {
            b = [-b[0], -b[1], 1.0 - b[2]];
        }
        [a, b]
    }

    /// De l'image (0 à 1) vers le cadre.
    pub fn point(&self, u: f64, v: f64) -> (f64, f64) {
        let u = if self.flip.0 { 1.0 - u } else { u };
        let v = if self.flip.1 { 1.0 - v } else { v };
        let (x, y) = ((u - self.anchor.0) * self.width, (v - self.anchor.1) * self.height);
        let (s, c) = self.angle.sin_cos();
        (self.pivot.0 + x * c - y * s, self.pivot.1 + x * s + y * c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_and_back_agree() {
        let mut c = Clip::default();
        let l = &mut c.look;
        (l.x, l.y, l.scale, l.stretch) = (10.0.into(), (-5.0).into(), 80.0.into(), 120.0.into());
        (l.rotation, l.anchor_x, l.flip_h) = (30.0.into(), 25.0.into(), true);
        let p = Placement::of(&c, Time::ZERO, (640.0, 480.0), (1920.0, 1080.0), (1920.0, 1080.0));
        let m = p.inverse();
        for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.3, 0.9)] {
            let (x, y) = p.point(u, v);
            let back = m.map(|r| r[0] * x + r[1] * y + r[2]);
            assert!((back[0] - u).abs() < 1e-9 && (back[1] - v).abs() < 1e-9);
        }
    }

    #[test]
    fn fits() {
        let f = |fit| fitted(fit, (1080.0, 1920.0), (960.0, 540.0), (1920.0, 1080.0));
        assert_eq!(f(Fit::Contain), (303.75, 540.0));
        assert_eq!(f(Fit::Cover).0, 960.0);
        assert_eq!(f(Fit::Actual), (540.0, 960.0));
        assert_eq!(
            fitted(Fit::Contain, (1920.0, 1088.0), (1920.0, 1080.0), (1920.0, 1080.0)),
            (1905.8823529411766, 1080.0)
        );
        // Changer le pivot ne déplace pas l'image tant qu'on ne tourne pas.
        let mut c = Clip::default();
        c.look.anchor_x = 50.0.into();
        let p = Placement::of(&c, Time::ZERO, (100.0, 100.0), (100.0, 100.0), (100.0, 100.0));
        assert_eq!(p.point(0.0, 0.0), (0.0, 0.0));
    }
}
