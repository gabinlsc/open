//! Affichage réduit : dézoomée, une photo de 24 Mpx se compose à la taille de l'écran, pas à sa taille réelle.
//!
//! Chaque tuile réduite se calcule à partir de quatre tuiles et se garde tant que ces quatre-là n'ont pas changé :
//! un coup de pinceau ne refait que ce qu'il touche.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use crate::document::Document;
use crate::styles::LayerStyle;
use crate::tile::{TILE_SIZE, Tile, TileGrid, TileKey};
use crate::{CoreError, Size};

const TS: usize = TILE_SIZE as usize;

type Four = [Option<Arc<Tile>>; 4];
/// Adresses des quatre sources, et nature de la moyenne (couleur ou masque).
type Ident = ([usize; 4], bool);

struct Entry {
    /// Garde les sources en vie : leur adresse ne peut donc pas être réattribuée à une autre tuile.
    _sources: Four,
    tile: Arc<Tile>,
    used: u64,
}

#[derive(Default)]
pub struct MipCache {
    tiles: HashMap<Ident, Entry>,
    turn: u64,
}

fn ident(four: &Four, mask: bool) -> Ident {
    (four.each_ref().map(|t| t.as_ref().map_or(0, |t| Arc::as_ptr(t) as usize)), mask)
}

/// Une tuile à partir de ses quatre voisines. Couleurs : moyenne pondérée par l'alpha ; masque : moyenne simple de la
/// valeur (son canal rouge).
fn halve(four: &Four, mask: bool) -> Tile {
    if let [Some(a), Some(b), Some(c), Some(d)] = four {
        if let (Tile::Uniform(a), Tile::Uniform(b), Tile::Uniform(c), Tile::Uniform(d)) = (&**a, &**b, &**c, &**d) {
            if a == b && b == c && c == d {
                return Tile::Uniform(*a);
            }
        }
    }
    let mut out = vec![0u8; TS * TS * 4];
    for (q, tile) in four.iter().enumerate() {
        let Some(tile) = tile else { continue };
        let (ox, oy) = ((q % 2) * TS / 2, (q / 2) * TS / 2);
        for y in 0..TS / 2 {
            for x in 0..TS / 2 {
                let o = ((oy + y) * TS + ox + x) * 4;
                let px = &mut out[o..o + 4];
                match &**tile {
                    Tile::Uniform(c) => px.copy_from_slice(c),
                    Tile::Pixels(d) => {
                        let i = (y * 2 * TS + x * 2) * 4;
                        let p = [&d[i..i + 4], &d[i + 4..i + 8], &d[i + TS * 4..], &d[i + TS * 4 + 4..]];
                        if mask {
                            px.fill(((p.iter().map(|p| u32::from(p[0])).sum::<u32>() + 2) / 4) as u8);
                            continue;
                        }
                        let a: u32 = p.iter().map(|p| u32::from(p[3])).sum();
                        if a > 0 {
                            for c in 0..3 {
                                let s: u32 = p.iter().map(|p| u32::from(p[c]) * u32::from(p[3])).sum();
                                px[c] = ((s + a / 2) / a) as u8;
                            }
                            px[3] = ((a + 2) / 4) as u8;
                        }
                    }
                }
            }
        }
    }
    Tile::Pixels(out.into_boxed_slice())
}

impl MipCache {
    fn halve_grid(&mut self, g: &TileGrid, mask: bool) -> Result<TileGrid, CoreError> {
        let mut out = TileGrid::new(g.width().div_ceil(2), g.height().div_ceil(2))?;
        let mut parents: Vec<TileKey> = g.iter().map(|(k, _)| TileKey { tx: k.tx / 2, ty: k.ty / 2 }).collect();
        parents.sort_unstable_by_key(|k| (k.ty, k.tx));
        parents.dedup();
        let turn = self.turn;
        let mut missing = Vec::new();
        for key in parents {
            let four: Four = std::array::from_fn(|q| {
                g.tile(TileKey { tx: key.tx * 2 + (q % 2) as u32, ty: key.ty * 2 + (q / 2) as u32 }).cloned()
            });
            match self.tiles.get_mut(&ident(&four, mask)) {
                Some(e) => {
                    e.used = turn;
                    out.set_tile(key, Some(e.tile.clone()));
                }
                None => missing.push((key, four)),
            }
        }
        let built: Vec<(TileKey, Four, Arc<Tile>)> = missing
            .into_par_iter()
            .map(|(k, four)| {
                let tile = Arc::new(halve(&four, mask));
                (k, four, tile)
            })
            .collect();
        for (key, four, tile) in built {
            out.set_tile(key, Some(tile.clone()));
            self.tiles.insert(ident(&four, mask), Entry { _sources: four, tile, used: turn });
        }
        Ok(out)
    }

    /// Masque (ou sélection) réduit `2^level` fois.
    pub fn reduce_mask(&mut self, mask: &TileGrid, level: u32) -> Result<TileGrid, CoreError> {
        self.turn += 1;
        let mut out = mask.clone();
        for _ in 0..level {
            out = self.halve_grid(&out, true)?;
        }
        let turn = self.turn;
        self.tiles.retain(|_, e| e.used == turn);
        Ok(out)
    }

    /// Copie du document réduite `2^level` fois, qui se compose exactement comme l'original.
    pub fn reduce(&mut self, doc: &Document, level: u32) -> Result<Document, CoreError> {
        self.turn += 1;
        let mut out = doc.render_snapshot();
        for _ in 0..level {
            let size = out.size();
            for l in &mut out.layers {
                l.pixels = self.halve_grid(&l.pixels, false)?;
                if let Some(m) = &mut l.mask {
                    m.pixels = self.halve_grid(&m.pixels, true)?;
                }
                for s in &mut l.styles {
                    halve_style(s);
                }
            }
            out.set_size(Size::new(size.width.div_ceil(2), size.height.div_ceil(2)));
        }
        let turn = self.turn;
        self.tiles.retain(|_, e| e.used == turn);
        Ok(out)
    }
}

fn halve_style(s: &mut LayerStyle) {
    match s {
        LayerStyle::DropShadow { distance, size, .. } => {
            *distance /= 2.0;
            *size /= 2.0;
        }
        LayerStyle::OuterGlow { size, .. } | LayerStyle::Stroke { size, .. } => *size /= 2.0,
        LayerStyle::ColorOverlay { .. } | LayerStyle::GradientOverlay { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DocId;

    fn doc() -> Document {
        let (w, h) = (1000u32, 700u32);
        let rgba: Vec<u8> =
            (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x / 4) as u8, (y / 4) as u8, 90, 255])).collect();
        let mut d = Document::new(DocId(1), "t", Size::new(w, h)).unwrap();
        d.layers[0].pixels = TileGrid::from_rgba8(w, h, &rgba).unwrap();
        d
    }

    #[test]
    fn a_reduced_document_looks_like_the_original() {
        let d = doc();
        let mut c = MipCache::default();
        let r = c.reduce(&d, 2).unwrap();
        assert_eq!(r.size(), Size::new(250, 175));
        for (x, y) in [(3, 3), (100, 90), (240, 170)] {
            let (a, b) = (r.layers[0].pixels.get_pixel(x, y), d.layers[0].pixels.get_pixel(x * 4 + 2, y * 4 + 2));
            assert!((0..4).all(|i| a[i].abs_diff(b[i]) <= 2), "({x},{y}) {a:?} {b:?}");
        }
    }

    #[test]
    fn only_touched_tiles_are_recomputed() {
        let mut d = doc();
        let mut c = MipCache::default();
        let before = c.reduce(&d, 1).unwrap();
        d.layers[0].pixels.put_pixel(900, 600, [1, 2, 3, 255]);
        let after = c.reduce(&d, 1).unwrap();
        let changed = before.layers[0]
            .pixels
            .iter()
            .filter(|(k, t)| !after.layers[0].pixels.tile(**k).is_some_and(|u| Arc::ptr_eq(t, u)))
            .count();
        assert_eq!(changed, 1);
        let again = c.reduce(&d, 1).unwrap();
        assert!(again.layers[0].pixels.iter().all(|(k, t)| Arc::ptr_eq(t, after.layers[0].pixels.tile(*k).unwrap())));
    }

    #[test]
    fn transparent_neighbours_do_not_darken_colours() {
        let mut g = TileGrid::new(4, 4).unwrap();
        g.put_pixel(0, 0, [200, 100, 50, 255]);
        let r = MipCache::default().halve_grid(&g, false).unwrap();
        assert_eq!(r.get_pixel(0, 0), [200, 100, 50, 64]);
        let mut m = TileGrid::new(4, 4).unwrap();
        m.put_pixel(0, 0, [255; 4]);
        assert_eq!(MipCache::default().halve_grid(&m, true).unwrap().get_pixel(0, 0)[0], 64, "masque : moyenne");
    }
}
