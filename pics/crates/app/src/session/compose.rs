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
            let set: Vec<Layer> = layers.iter().filter(|l| doc.is_ancestor_or_self(id, l.id)).cloned().collect();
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
            return Err(SessionError::InvalidArgument(
                "le calque du dessous est un réglage : il n'a pas de pixels".into(),
            ));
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
        let kind = if k == 1.0 { LayerKind::Raster } else { LayerKind::Image(Box::new(ImageModel { pixels, matrix })) };
        self.insert_layer(name.to_owned(), kind, shown)?;
        Ok(())
    }

    /// Colle un texte venu d'ailleurs comme calque de texte, au centre.
    pub fn text_paste(&mut self, text: &str) -> Result<(), SessionError> {
        const MAX_CHARS: usize = 5_000;
        let size = self.entry()?.doc.size();
        let text: String = text.trim().replace("\r\n", "\n").chars().take(MAX_CHARS).collect();
        self.text_add_with(f64::from(size.width) / 2.0, f64::from(size.height) / 2.0, &text)?;
        Ok(())
    }
}

/// Lit une image à poser sur le document : son nom et ses pixels. Ne demande pas la session, le décodage est long.
pub fn read_placeable(path: &std::path::Path) -> Result<(String, TileGrid), SessionError> {
    const SVG_SIDE: u32 = 4096;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Image").to_owned();
    let svg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    let pixels = if svg {
        let data = std::fs::read(path).map_err(openpics_io::IoError::from)?;
        openpics_ops::vector::import_svg(&data, SVG_SIDE).map_err(SessionError::InvalidArgument)?
    } else {
        openpics_io::read_image(path)?
    };
    Ok((name, pixels))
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

#[cfg(test)]
mod tests {
    use super::*;
    use openpics_core::ViewSettings;
    use openpics_core::shortcuts::Keymap;

    fn session() -> Session {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        s.new_document(None, 100, 100).unwrap();
        s
    }

    fn block(s: &mut Session, name: &str, x0: u32, color: [u8; 4]) -> u64 {
        let mut g = TileGrid::new(100, 100).unwrap();
        for y in 20..60 {
            for x in x0..x0 + 20 {
                g.put_pixel(x, y, color);
            }
        }
        s.insert_layer(name.into(), LayerKind::Raster, g).unwrap()
    }

    fn names(s: &Session) -> Vec<String> {
        s.snapshot().layers.iter().map(|l| l.name.clone()).collect()
    }

    fn image(s: &Session) -> Vec<u8> {
        s.render_state().document.unwrap().flatten_rgba8()
    }

    fn select(s: &mut Session, a: (f64, f64), b: (f64, f64)) {
        let m = openpics_ops::selection::rect(100, 100, a, b).unwrap();
        s.commit_selection("Test", m).unwrap();
    }

    #[test]
    fn layers_drop_above_below_and_into_groups_but_never_into_themselves() {
        let mut s = session();
        let a = block(&mut s, "A", 0, [255, 0, 0, 255]);
        let b = block(&mut s, "B", 10, [0, 255, 0, 255]);
        let g = s.group_add().unwrap();
        s.layer_drop(a, b, DropPlace::Above).unwrap();
        assert_eq!(names(&s), ["Groupe 1", "A", "B", "Arrière-plan"]);
        s.layer_drop(a, b, DropPlace::Below).unwrap();
        assert_eq!(names(&s), ["Groupe 1", "B", "A", "Arrière-plan"]);
        s.layer_drop(b, g, DropPlace::Into).unwrap();
        assert_eq!(s.snapshot().layers[1].depth, 1);
        s.layer_drop(g, b, DropPlace::Above).unwrap();
        assert_eq!(names(&s), ["Groupe 1", "B", "A", "Arrière-plan"], "un groupe n'entre pas dans son contenu");
        assert!(s.layer_drop(a, b, DropPlace::Into).is_err());
        s.undo().unwrap();
        assert_eq!(s.snapshot().layers[1].depth, 0);
    }

    #[test]
    fn duplicating_a_group_copies_its_content_and_merging_keeps_the_look() {
        let mut s = session();
        let a = block(&mut s, "A", 0, [255, 0, 0, 255]);
        let g = s.group_add().unwrap();
        s.layer_drop(a, g, DropPlace::Into).unwrap();
        s.layer_duplicate(g).unwrap();
        assert_eq!(names(&s), ["Groupe 1 copie", "A", "Groupe 1", "A", "Arrière-plan"]);
        let before = image(&s);
        let top = s.snapshot().layers[0].id;
        s.layer_merge_down(top).unwrap();
        s.layer_merge_down(s.snapshot().active_layer_id.unwrap()).unwrap();
        assert_eq!((names(&s), image(&s) == before), (vec!["Arrière-plan".to_owned()], true));
        assert!(s.layer_merge_down(s.snapshot().active_layer_id.unwrap()).is_err());
        s.undo().unwrap();
        s.flatten_all().unwrap();
        assert!(s.snapshot().layers.len() == 1 && image(&s) == before);
    }

    #[test]
    fn selections_become_layers_get_erased_filled_or_masked() {
        let mut s = session();
        block(&mut s, "A", 0, [255, 0, 0, 255]);
        assert!(s.selection_to_layer(false).is_err(), "pas de sélection");
        select(&mut s, (0.0, 20.0), (10.0, 60.0));
        let before = image(&s);
        s.selection_to_layer(true).unwrap();
        assert_eq!((names(&s).len(), image(&s) == before), (3, true), "couper ne change rien à l'image");
        s.layer_nudge(50.0, 0.0).unwrap();
        assert_eq!(&image(&s)[(30 * 100 + 5) * 4..][..4], [255; 4], "le trou montre le fond");
        s.selection_fill([0, 0, 255, 0]).unwrap();
        assert_eq!(&image(&s)[(30 * 100 + 5) * 4..][..4], [0, 0, 255, 255]);
        s.selection_clear().unwrap();
        assert_eq!(&image(&s)[(30 * 100 + 5) * 4..][..4], [255; 4]);
        s.undo().unwrap();
        s.selection_to_mask().unwrap();
        assert!(!s.snapshot().has_selection && s.snapshot().layers[0].has_mask);
    }

    #[test]
    fn copy_paste_keeps_texts_editable_even_in_another_document() {
        let mut s = session();
        assert!(!s.paste().unwrap());
        s.text_add(50.0, 50.0).unwrap();
        let (w, h, px) = s.copy().unwrap();
        assert!(w > 4 && h > 4 && px.len() == (w * h * 4) as usize);
        s.paste().unwrap();
        s.paste().unwrap();
        assert_eq!(s.snapshot().layers.iter().filter(|l| l.text.is_some()).count(), 3);
        s.new_document(None, 60, 80).unwrap();
        s.paste().unwrap();
        assert!(s.snapshot().layers[0].text.is_some());
        s.cut().unwrap();
        assert_eq!(s.snapshot().layers.len(), 1);
        let empty = s.layer_add().unwrap();
        s.layer_select(empty).unwrap();
        assert!(s.copy().is_err(), "rien à copier");
    }

    #[test]
    fn a_big_picture_is_placed_whole_and_keeps_its_full_size_source() {
        let mut s = session();
        let big = TileGrid::from_rgba8(400, 200, &[9, 8, 7, 255].repeat(80_000)).unwrap();
        s.place_image("Grande", big.clone()).unwrap();
        let f = s.snapshot().frame.unwrap();
        assert_eq!((f.x, f.y, f.width, f.height), (0.0, 25.0, 100.0, 50.0));
        assert!(s.snapshot().layers[0].placed && s.snapshot().layers[0].paintable);
        let id = s.snapshot().active_id.unwrap();
        s.close(id).unwrap();
        s.place_image("Seule", big).unwrap();
        assert_eq!((s.snapshot().docs[0].width, s.snapshot().docs[0].name.as_str()), (400, "Seule"));
    }

    #[test]
    fn pictures_and_drawings_are_read_with_their_name() {
        let d = tempfile::tempdir().unwrap();
        let svg = d.path().join("Rond.svg");
        std::fs::write(
            &svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10"/></svg>"#,
        )
        .unwrap();
        let (name, px) = read_placeable(&svg).unwrap();
        assert_eq!((name.as_str(), px.width(), px.height()), ("Rond", 20, 10));
        assert!(read_placeable(&d.path().join("absent.png")).is_err());
        let mut s = session();
        s.text_paste("Une phrase bien trop longue pour tenir sur une image de cent pixels").unwrap();
        assert!(s.snapshot().frame.unwrap().width <= 100.0, "le texte passe à la ligne");
    }

    #[test]
    fn a_background_goes_to_the_bottom_and_changes_colour_in_place() {
        let mut s = session();
        s.background_add([255, 201, 60, 255]).unwrap();
        s.background_add([1, 2, 3, 0]).unwrap();
        assert_eq!(names(&s), ["Arrière-plan", "Fond"]);
        assert_eq!(copy_name("Photo copie 4"), "Photo copie 5");
        assert_eq!(copy_name(&copy_name("Photo")), "Photo copie 2");
    }
}
