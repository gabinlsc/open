//! Composer : ranger, dupliquer, réunir et découper des calques ; copier, coller, poser une image.

use openpics_core::commands::{AddLayer, AddMask, DocState, ReplaceDocState, ReplaceTiles};
use openpics_core::placed::ImageModel;
use openpics_core::{Document, Layer, LayerId, LayerKind, Size, Tile, TileGrid, TileKey};
use openpics_ops::place::{mul, place, scaling, translation};
use openpics_ops::selection::through_selection;

use super::{Session, SessionError};
use crate::dto::DropPlace;

/// Copie interne : un calque entier, avec ses réglages, tant que rien d'autre n'a été copié ailleurs.
pub(super) struct Clip {
    layer: Layer,
}

fn uniform(size: Size, color: [u8; 4]) -> Result<TileGrid, SessionError> {
    let mut g = TileGrid::new(size.width, size.height)?;
    let tile = std::sync::Arc::new(Tile::Uniform(color));
    for ty in 0..g.tiles_y() {
        for tx in 0..g.tiles_x() {
            g.set_tile(TileKey { tx, ty }, Some(tile.clone()));
        }
    }
    Ok(g)
}

/// Pixels obtenus en ne gardant que certains calques.
fn flatten_only(doc: &Document, keep: impl Fn(&Layer) -> bool) -> Result<TileGrid, SessionError> {
    let mut d = doc.render_snapshot();
    d.layers.retain(keep);
    let s = d.size();
    Ok(TileGrid::from_rgba8(s.width, s.height, &d.flatten_rgba8())?)
}

impl Session {
    /// Réécrit la pile de calques en une seule étape d'historique.
    fn restructure(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut Document, &mut Vec<Layer>) -> Result<Option<LayerId>, SessionError>,
    ) -> Result<(), SessionError> {
        self.filter_cancel();
        let e = self.entry_mut()?;
        let mut layers = e.doc.layers.clone();
        let active = f(&mut e.doc, &mut layers)?;
        let state = DocState {
            size: e.doc.size(),
            layers,
            guides: e.doc.guides.clone(),
            artboards: e.doc.artboards.clone(),
            selection: e.doc.selection.clone(),
        };
        e.doc.execute(Box::new(ReplaceDocState::new(name, state)))?;
        e.active_layer = active.or(e.active_layer);
        Ok(())
    }

    /// Dépose un calque au-dessus, en dessous ou dans un autre.
    pub fn layer_drop(&mut self, id: u64, target: u64, at: DropPlace) -> Result<(), SessionError> {
        let (id, target) = (LayerId(id), LayerId(target));
        let doc = &self.entry()?.doc;
        let parent = match at {
            DropPlace::Into if doc.layer(target)?.is_group() => Some(target),
            DropPlace::Into => return Err(SessionError::InvalidArgument("ce calque n'est pas un groupe".into())),
            _ => doc.layer(target)?.group,
        };
        if id == target || parent.is_some_and(|p| doc.is_ancestor_or_self(id, p)) {
            return Ok(());
        }
        let old = doc.layers.iter().position(|l| l.id == id).ok_or(openpics_core::CoreError::LayerNotFound(id.0))?;
        self.restructure("Ranger les calques", |_, layers| {
            let mut l = layers.remove(old);
            l.group = parent;
            let t = layers.iter().position(|l| l.id == target).unwrap_or(layers.len());
            let to = match at {
                DropPlace::Above => (t + 1).min(layers.len()),
                DropPlace::Below => t,
                DropPlace::Into => layers.len(),
            };
            layers.insert(to, l);
            Ok(Some(id))
        })
    }

    /// Copie un calque (et tout le contenu d'un groupe) juste au-dessus de lui.
    pub fn layer_duplicate(&mut self, id: u64) -> Result<(), SessionError> {
        let id = LayerId(id);
        self.entry()?.doc.layer(id)?;
        self.restructure("Dupliquer le calque", |doc, layers| {
            let set: Vec<Layer> =
                layers.iter().filter(|l| doc.is_ancestor_or_self(id, l.id)).cloned().collect();
            let ids: Vec<(LayerId, LayerId)> = set.iter().map(|l| (l.id, LayerId(doc.alloc_id()))).collect();
            let of = |old: LayerId| ids.iter().find(|(a, _)| *a == old).map(|(_, b)| *b);
            let at = layers.iter().position(|l| l.id == id).map_or(layers.len(), |i| i + 1);
            let copies = set.into_iter().map(|mut l| {
                if l.id == id {
                    l.name = copy_name(&l.name);
                } else {
                    l.group = l.group.and_then(of);
                }
                l.id = of(l.id).unwrap_or(l.id);
                l
            });
            layers.splice(at..at, copies);
            Ok(of(id))
        })
    }

    /// Réunit un calque et celui d'en dessous en un seul calque de pixels.
    pub fn layer_merge_down(&mut self, id: u64) -> Result<(), SessionError> {
        let id = LayerId(id);
        let doc = &self.entry()?.doc;
        let i = doc.layers.iter().position(|l| l.id == id).ok_or(openpics_core::CoreError::LayerNotFound(id.0))?;
        let parent = doc.layers[i].group;
        let below = doc.layers[..i]
            .iter()
            .rev()
            .find(|l| l.group == parent)
            .ok_or_else(|| SessionError::InvalidArgument("aucun calque en dessous".into()))?;
        if below.adjustment().is_some() {
            return Err(SessionError::InvalidArgument("le calque du dessous est un réglage : il n'a pas de pixels".into()));
        }
        let base = below.id;
        let blend = below.blend;
        let mut view = doc.render_snapshot();
        for l in &mut view.layers {
            if l.id == base {
                l.blend = openpics_core::BlendMode::Normal;
            }
            if l.id == base || l.id == id {
                l.group = None;
            }
        }
        let member = |l: &Layer| doc.is_ancestor_or_self(id, l.id) || doc.is_ancestor_or_self(base, l.id);
        let pixels = flatten_only(&view, member)?;
        let gone: Vec<LayerId> = doc.layers.iter().filter(|l| member(l) && l.id != base).map(|l| l.id).collect();
        self.restructure("Fusionner vers le bas", |_, layers| {
            layers.retain(|l| !gone.contains(&l.id));
            if let Some(l) = layers.iter_mut().find(|l| l.id == base) {
                let mut flat = Layer::new(base, l.name.clone(), pixels);
                (flat.group, flat.blend, flat.clip_to_below) = (l.group, blend, l.clip_to_below);
                *l = flat;
            }
            Ok(Some(base))
        })
    }

    /// Réduit tout le document à un seul calque.
    pub fn flatten_all(&mut self) -> Result<(), SessionError> {
        if self.entry()?.doc.layers.len() == 1 && self.entry()?.doc.layers[0].is_raster() {
            return Ok(());
        }
        let pixels = flatten_only(&self.entry()?.doc, |_| true)?;
        self.restructure("Aplatir l'image", |doc, layers| {
            let id = LayerId(doc.alloc_id());
            *layers = vec![Layer::new(id, "Image", pixels)];
            Ok(Some(id))
        })
    }

    /// Fond de couleur unie, tout en bas de la pile.
    pub fn background_add(&mut self, color: [u8; 4]) -> Result<(), SessionError> {
        let e = self.entry_mut()?;
        let id = LayerId(e.doc.alloc_id());
        let layer = Layer::new(id, "Fond", uniform(e.doc.size(), [color[0], color[1], color[2], 255])?);
        // Un fond déjà posé change de couleur au lieu de s'empiler.
        if let Some(old) = e.doc.layers.first().filter(|l| l.name == "Fond" && l.is_raster() && l.group.is_none()) {
            if let Some(cmd) = ReplaceTiles::between("Couleur du fond", old.id, &old.pixels, &layer.pixels) {
                e.doc.execute(Box::new(cmd))?;
            }
            return Ok(());
        }
        e.doc.execute(Box::new(AddLayer::new(0, layer)))?;
        Ok(())
    }

    // ---- sélection --------------------------------------------------------------------------------------------------

    /// Pixels du calque actif, ou tout ce qui se voit s'il n'a pas de pixels.
    fn copy_source(&self) -> Result<TileGrid, SessionError> {
        let e = self.entry()?;
        match e.active_layer.and_then(|a| e.doc.layer(a).ok()) {
            Some(l) if l.has_pixels() => flatten_only(&alone(&e.doc, l.id), |_| true),
            _ => flatten_only(&e.doc, |_| true),
        }
    }

    /// Met la sélection du calque actif sur un nouveau calque ; `cut` la retire de l'ancien.
    pub fn selection_to_layer(&mut self, cut: bool) -> Result<(), SessionError> {
        let selection = self.selection_required()?;
        let pixels = self.copy_source()?;
        let empty = TileGrid::new(pixels.width(), pixels.height())?;
        let part = through_selection(&empty, &pixels, &selection)?;
        if openpics_ops::place::visible_bounds(&part).is_none() {
            return Err(SessionError::InvalidArgument("la sélection est vide sur ce calque".into()));
        }
        if cut {
            self.selection_clear()?;
        }
        self.insert_layer("Sélection".into(), LayerKind::Raster, part)?;
        Ok(())
    }

    /// Efface les pixels sélectionnés du calque actif.
    pub fn selection_clear(&mut self) -> Result<(), SessionError> {
        self.selection_paint("Effacer la sélection", None)
    }

    pub fn selection_fill(&mut self, color: [u8; 4]) -> Result<(), SessionError> {
        self.selection_paint("Remplir la sélection", Some([color[0], color[1], color[2], 255]))
    }

    fn selection_paint(&mut self, name: &str, color: Option<[u8; 4]>) -> Result<(), SessionError> {
        self.filter_cancel();
        let selection = self.selection_required()?;
        let id = self.paintable_layer()?;
        let doc = &self.entry()?.doc;
        let old = doc.layer(id)?.pixels.clone();
        let new = match color {
            Some(c) => uniform(doc.size(), c)?,
            None => TileGrid::new(old.width(), old.height())?,
        };
        let result = through_selection(&old, &new, &selection)?;
        if let Some(cmd) = ReplaceTiles::between(name, id, &old, &result) {
            self.entry_mut()?.doc.execute(Box::new(cmd))?;
        }
        Ok(())
    }

    /// Ne montre du calque actif que ce qui est sélectionné.
    pub fn selection_to_mask(&mut self) -> Result<(), SessionError> {
        let selection = self.selection_required()?;
        let id = self.active_layer_id()?;
        self.entry_mut()?.doc.execute(Box::new(AddMask::with("Masquer hors sélection", id, selection)))?;
        self.deselect()
    }

    // ---- copier, coller, poser --------------------------------------------------------------------------------------

    /// Copie le calque actif, ou sa partie sélectionnée. Renvoie aussi l'image à mettre dans le presse-papiers du
    /// système : largeur, hauteur, pixels.
    pub fn copy(&mut self) -> Result<(u32, u32, Vec<u8>), SessionError> {
        let selection = self.entry()?.doc.selection.clone();
        let whole = self.copy_source()?;
        let layer = match &selection {
            Some(sel) => {
                let empty = TileGrid::new(whole.width(), whole.height())?;
                Layer::new(LayerId(0), "Copie", through_selection(&empty, &whole, sel)?)
            }
            None => {
                let e = self.entry()?;
                match e.active_layer.and_then(|a| e.doc.layer(a).ok()) {
                    Some(l) if !l.is_group() => l.clone(),
                    _ => Layer::new(LayerId(0), "Copie", whole.clone()),
                }
            }
        };
        let seen = if selection.is_some() { &layer.pixels } else { &whole };
        let b = openpics_ops::place::visible_bounds(seen)
            .ok_or_else(|| SessionError::InvalidArgument("il n'y a rien à copier ici".into()))?;
        let (w, h) = (b.2 - b.0, b.3 - b.1);
        let part = place(seen, &translation(-f64::from(b.0), -f64::from(b.1)), w, h)?;
        self.clip = Some(Clip { layer });
        Ok((w, h, part.to_rgba8()))
    }

    pub fn cut(&mut self) -> Result<(u32, u32, Vec<u8>), SessionError> {
        let out = self.copy()?;
        if self.entry()?.doc.selection.is_some() {
            self.selection_clear()?;
        } else {
            let id = self.active_layer_id()?;
            self.layer_remove(id.0)?;
        }
        Ok(out)
    }

    /// Colle le dernier calque copié ici. `false` s'il n'y en a pas.
    pub fn paste(&mut self) -> Result<bool, SessionError> {
        let Some(clip) = &self.clip else { return Ok(false) };
        let mut layer = clip.layer.clone();
        let Ok(e) = self.entry_mut() else { return Ok(false) };
        let size = e.doc.size();
        if (layer.pixels.width(), layer.pixels.height()) != (size.width, size.height) {
            // D'un autre document : le calque prend sa place dans celui-ci, au centre s'il en sort.
            layer = super::place::Placer::new(&layer).apply(&openpics_core::placed::IDENTITY, size)?;
        }
        let id = LayerId(e.doc.alloc_id());
        layer.id = id;
        layer.link = None;
        layer.clip_to_below = false;
        layer.name = copy_name(&layer.name);
        let at = e.active_layer.and_then(|a| e.doc.layers.iter().position(|l| l.id == a));
        layer.group = at.and_then(|i| e.doc.layers[i].group);
        e.doc.execute(Box::new(AddLayer::new(at.map_or(e.doc.layers.len(), |i| i + 1), layer)))?;
        e.active_layer = Some(id);
        Ok(true)
    }

    /// Pose une image au centre : entière si elle tient, réduite sinon (sans rien perdre de sa taille d'origine).
    pub fn place_image(&mut self, name: &str, pixels: TileGrid) -> Result<(), SessionError> {
        if !self.has_document() {
            let id = self.alloc_doc_id();
            let mut doc = Document::new(id, name, Size::new(pixels.width(), pixels.height()))?;
            doc.layers[0].pixels = pixels;
            self.insert(doc);
            return Ok(());
        }
        let size = self.entry()?.doc.size();
        let (w, h) = (f64::from(pixels.width()), f64::from(pixels.height()));
        let k = (f64::from(size.width) / w).min(f64::from(size.height) / h).min(1.0);
        let x = ((f64::from(size.width) - w * k) / 2.0).round();
        let y = ((f64::from(size.height) - h * k) / 2.0).round();
        let matrix = mul(&translation(x, y), &scaling(k, k));
        let shown = place(&pixels, &matrix, size.width, size.height)?;
        let kind =
            if k == 1.0 { LayerKind::Raster } else { LayerKind::Image(Box::new(ImageModel { pixels, matrix })) };
        self.insert_layer(name.to_owned(), kind, shown)?;
        Ok(())
    }

    pub fn place_file(&mut self, path: &std::path::Path) -> Result<(), SessionError> {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Image").to_owned();
        let svg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        let pixels = if svg {
            let data = std::fs::read(path)
                .map_err(|e| SessionError::InvalidArgument(format!("{} : {e}", path.display())))?;
            openpics_ops::vector::import_svg(&data, 4096).map_err(SessionError::InvalidArgument)?
        } else {
            openpics_io::read_image(path)?
        };
        self.place_image(&name, pixels)
    }
}

/// Le document réduit à un calque, tel qu'il se voit seul.
fn alone(doc: &Document, id: LayerId) -> Document {
    let mut d = doc.render_snapshot();
    d.layers.retain(|l| l.id == id);
    for l in &mut d.layers {
        (l.group, l.visible, l.clip_to_below, l.opacity) = (None, true, false, 1.0);
        l.blend = openpics_core::BlendMode::Normal;
    }
    d
}

/// « Photo » devient « Photo copie », puis « Photo copie 2 ».
fn copy_name(name: &str) -> String {
    match name.rsplit_once(" copie") {
        Some((base, "")) => format!("{base} copie 2"),
        Some((base, n)) if n.trim().parse::<u32>().is_ok() => {
            format!("{base} copie {}", n.trim().parse::<u32>().map_or(2, |n| n.saturating_add(1)))
        }
        _ => format!("{name} copie"),
    }
}
