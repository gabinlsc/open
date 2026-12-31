//! Ce qui rend Pics rapide à prendre en main : retouche au curseur, amélioration automatique, ambiances, vignettes,
//! poids d'un export avant de l'écrire.

use std::sync::Arc;

use openpics_core::adjust::{AdjKind, Adjustment, Extra};
use openpics_core::commands::{AddLayer, SetAdjustment};
use openpics_core::{Document, Layer, LayerId, LayerKind, Size, TileGrid};
use openpics_io::{ExportOptions, Format};
use openpics_ops::place::{thumbnail, visible_bounds};

use super::image::scaled_flat;
use super::{Session, SessionError};
use crate::dto::ExportDto;

/// Préfixe du nom des calques d'ambiance : c'est à lui qu'on en reconnaît une déjà posée.
const LOOK_PREFIX: &str = "Ambiance ";
/// Côté des petites copies sur lesquelles on mesure ou on essaie un rendu.
const SMALL: u32 = 256;

/// Réglage essayé en direct, sans historique. `original` absent : le calque a été ajouté pour l'essai.
pub(super) struct AdjustPreview {
    layer: LayerId,
    original: Option<Adjustment>,
}

/// Calque modifié en direct (texte qu'on tape, opacité qu'on glisse), sans historique tant que le geste dure.
pub(super) struct LayerDraft {
    name: String,
    before: Layer,
}

/// Dernier contenu connu d'un calque, et le numéro de sa vignette.
pub(super) struct Seen {
    pixels: TileGrid,
    mask: Option<TileGrid>,
    version: u64,
}

fn whole(g: &TileGrid) -> (u32, u32, u32, u32) {
    (0, 0, g.width(), g.height())
}

/// Copie réduite du document : mêmes calques, mêmes réglages, assez de pixels pour une vignette. Les ombres et contours
/// sont laissés de côté, invisibles à cette taille.
fn small_doc(doc: &Document, side: u32) -> Result<Document, SessionError> {
    let mut out = doc.render_snapshot();
    let mut size = Size::new(1, 1);
    for l in &mut out.layers {
        l.pixels = thumbnail(&l.pixels, whole(&l.pixels), side, false)?;
        size = Size::new(l.pixels.width(), l.pixels.height());
        l.styles.clear();
        if let Some(m) = &mut l.mask {
            m.pixels = thumbnail(&m.pixels, whole(&m.pixels), side, true)?;
        }
    }
    out.shrink_view(size);
    Ok(out)
}

fn flat(doc: &Document) -> Result<TileGrid, SessionError> {
    let s = doc.size();
    Ok(TileGrid::from_rgba8(s.width, s.height, &doc.flatten_rgba8())?)
}

impl Session {
    // ---- retouche au curseur ----------------------------------------------------------------------------------------

    /// Calque « Retouche » le plus haut du document, s'il y en a un.
    fn retouch_layer(&self) -> Option<LayerId> {
        let doc = &self.entry().ok()?.doc;
        doc.layers.iter().rev().find(|l| l.adjustment().is_some_and(|a| a.kind == AdjKind::Basic)).map(|l| l.id)
    }

    fn new_retouch(&mut self) -> Result<Layer, SessionError> {
        let doc = &mut self.entry_mut()?.doc;
        let (id, s) = (LayerId(doc.alloc_id()), doc.size());
        Ok(Layer::new_adjustment(
            id,
            AdjKind::Basic.label(),
            TileGrid::new(s.width, s.height)?,
            Adjustment::new(AdjKind::Basic),
        ))
    }

    /// Essaie une valeur sur le calque Retouche (créé au besoin), sans l'inscrire dans l'historique.
    pub fn retouch_preview(&mut self, param: &str, value: f32) -> Result<(), SessionError> {
        let id = match self.retouch_layer() {
            Some(id) => id,
            None => {
                self.filter_cancel();
                let layer = self.new_retouch()?;
                let id = layer.id;
                let doc = &mut self.entry_mut()?.doc;
                doc.layers.push(layer);
                self.adjust_preview = Some(AdjustPreview { layer: id, original: None });
                id
            }
        };
        self.adjustment_preview(id.0, param, value)
    }

    /// Essaie une valeur sur un réglage, sans l'inscrire dans l'historique.
    pub fn adjustment_preview(&mut self, id: u64, param: &str, value: f32) -> Result<(), SessionError> {
        let id = LayerId(id);
        if self.adjust_preview.as_ref().is_some_and(|p| p.layer != id) {
            self.adjust_cancel();
        }
        let mut adj = self.adjustment_of(id.0)?;
        if self.adjust_preview.is_none() {
            self.filter_cancel();
            self.adjust_preview = Some(AdjustPreview { layer: id, original: Some(adj.clone()) });
        }
        if !adj.set(param, value) {
            return Err(SessionError::InvalidArgument(format!("paramètre inconnu : {param}")));
        }
        let doc = &mut self.entry_mut()?.doc;
        doc.layer_mut(id)?.kind = LayerKind::Adjustment(Box::new(adj));
        doc.touch();
        Ok(())
    }

    /// Change un calque sans l'inscrire dans l'historique : `adjust_commit` en fera une seule étape.
    pub(super) fn draft(
        &mut self,
        id: LayerId,
        name: String,
        change: impl FnOnce(&mut Layer),
    ) -> Result<(), SessionError> {
        if self.adjust_preview.is_some() || self.layer_draft.as_ref().is_some_and(|d| d.before.id != id) {
            self.adjust_commit()?;
        }
        self.filter_cancel();
        if self.layer_draft.is_none() {
            let before = self.entry()?.doc.layer(id)?.clone();
            self.layer_draft = Some(LayerDraft { name, before });
        }
        let doc = &mut self.entry_mut()?.doc;
        change(doc.layer_mut(id)?);
        doc.touch();
        Ok(())
    }

    fn draft_commit(&mut self) -> Result<(), SessionError> {
        let Some(d) = self.layer_draft.take() else { return Ok(()) };
        let doc = &mut self.entry_mut()?.doc;
        let after = std::mem::replace(doc.layer_mut(d.before.id)?, d.before);
        doc.execute(Box::new(openpics_core::commands::SetLayers::new(d.name, vec![after])))?;
        Ok(())
    }

    /// Garde ce qui est essayé, en une étape d'historique.
    pub fn adjust_commit(&mut self) -> Result<(), SessionError> {
        self.draft_commit()?;
        let Some(p) = self.adjust_preview.take() else { return Ok(()) };
        let doc = &mut self.entry_mut()?.doc;
        match p.original {
            Some(before) => {
                let after = doc.layer(p.layer)?.adjustment().cloned();
                doc.layer_mut(p.layer)?.kind = LayerKind::Adjustment(Box::new(before.clone()));
                doc.touch();
                if let Some(after) = after.filter(|a| *a != before) {
                    doc.execute(Box::new(SetAdjustment::new(change_name(&before, &after), p.layer, after)))?;
                }
            }
            None => {
                let Some(i) = doc.layers.iter().position(|l| l.id == p.layer) else { return Ok(()) };
                let layer = doc.layers.remove(i);
                doc.touch();
                let rest = Adjustment::new(AdjKind::Basic);
                if let Some(a) = layer.adjustment().filter(|a| **a != rest) {
                    let name = change_name(&rest, a);
                    doc.execute(Box::new(AddLayer::new(i, layer).named(name)))?;
                }
            }
        }
        Ok(())
    }

    pub fn adjust_cancel(&mut self) {
        if let Some(d) = self.layer_draft.take() {
            if let Ok(e) = self.entry_mut() {
                if let Ok(l) = e.doc.layer_mut(d.before.id) {
                    *l = d.before;
                }
                e.doc.touch();
            }
        }
        let Some(p) = self.adjust_preview.take() else { return };
        let Ok(e) = self.entry_mut() else { return };
        match p.original {
            Some(before) => {
                if let Ok(l) = e.doc.layer_mut(p.layer) {
                    l.kind = LayerKind::Adjustment(Box::new(before));
                }
            }
            None => e.doc.layers.retain(|l| l.id != p.layer),
        }
        e.doc.touch();
    }

    /// Règle la retouche d'après l'image : lumière, contraste et couleurs, sans rien brûler.
    pub fn retouch_auto(&mut self) -> Result<(), SessionError> {
        self.adjust_cancel();
        self.filter_cancel();
        let existing = self.retouch_layer();
        // On mesure l'image sans la retouche déjà en place, sinon « Auto » s'éloignerait à chaque clic.
        let mut doc = small_doc(&self.entry()?.doc, SMALL)?;
        doc.layers.retain(|l| Some(l.id) != existing);
        let mut adj = Adjustment::new(AdjKind::Basic);
        auto_adjust(&mut adj, &doc.flatten_rgba8());
        match existing {
            Some(id) => self.adjustment_commit(id.0, "Retouche automatique".into(), adj),
            None => {
                let mut layer = self.new_retouch()?;
                layer.kind = LayerKind::Adjustment(Box::new(adj));
                let doc = &mut self.entry_mut()?.doc;
                let top = doc.layers.len();
                doc.execute(Box::new(AddLayer::new(top, layer).named("Retouche automatique")))?;
                Ok(())
            }
        }
    }

    /// Valeurs actuelles de la retouche (neutres tant qu'on n'y a pas touché).
    pub fn retouch_dto(&self) -> crate::dto::AdjustmentDto {
        let current = self.retouch_layer().and_then(|id| self.adjustment_of(id.0).ok());
        crate::dto::AdjustmentDto::from(&current.unwrap_or_else(|| Adjustment::new(AdjKind::Basic)))
    }

    /// Retire la retouche.
    pub fn retouch_reset(&mut self) -> Result<(), SessionError> {
        self.adjust_cancel();
        match self.retouch_layer() {
            Some(id) => self.adjustment_commit(id.0, "Retouche remise à zéro".into(), Adjustment::new(AdjKind::Basic)),
            None => Ok(()),
        }
    }

    // ---- ambiances --------------------------------------------------------------------------------------------------

    fn look_layer(&self) -> Option<LayerId> {
        let doc = &self.entry().ok()?.doc;
        let is_look =
            |l: &&Layer| l.name.starts_with(LOOK_PREFIX) && l.adjustment().is_some_and(|a| a.kind == AdjKind::Lut3D);
        doc.layers.iter().rev().find(is_look).map(|l| l.id)
    }

    /// Pose une ambiance (elle remplace la précédente) ; `None` la retire.
    pub fn look_set(&mut self, id: Option<&str>) -> Result<(), SessionError> {
        self.adjust_cancel();
        self.filter_cancel();
        let existing = self.look_layer();
        let Some(id) = id else {
            return existing.map_or(Ok(()), |l| self.layer_remove(l.0));
        };
        let look = openpics_ops::looks::find(id)
            .ok_or_else(|| SessionError::InvalidArgument(format!("ambiance inconnue : {id}")))?;
        let mut adj = Adjustment::new(AdjKind::Lut3D);
        adj.extra = Extra::Lut(Arc::new(look.lut()));
        let name = format!("{LOOK_PREFIX}{}", look.label);
        let doc = &mut self.entry_mut()?.doc;
        let s = doc.size();
        let mut layer = match existing {
            Some(old) => doc.layer(old)?.clone(),
            None => {
                let id = LayerId(doc.alloc_id());
                Layer::new_adjustment(id, "", TileGrid::new(s.width, s.height)?, Adjustment::new(AdjKind::Lut3D))
            }
        };
        layer.name.clone_from(&name);
        layer.kind = LayerKind::Adjustment(Box::new(adj));
        if existing.is_some() {
            doc.execute(Box::new(openpics_core::commands::SetLayers::new(name, vec![layer])))?;
        } else {
            let top = doc.layers.len();
            doc.execute(Box::new(AddLayer::new(top, layer)))?;
        }
        Ok(())
    }

    /// Ambiance posée, sous la forme de son identifiant.
    pub fn look_current(&self) -> Option<String> {
        let doc = &self.entry().ok()?.doc;
        let name = &doc.layer(self.look_layer()?).ok()?.name;
        let label = name.strip_prefix(LOOK_PREFIX)?;
        openpics_ops::looks::LOOKS.iter().find(|l| l.label == label).map(|l| l.id.to_owned())
    }

    // ---- vignettes --------------------------------------------------------------------------------------------------

    /// Numéro qui change quand l'aspect du calque change : l'interface sait ainsi quelle vignette redemander.
    pub(super) fn thumb_version(&self, doc: &Document, l: &Layer) -> u64 {
        // La vignette d'un groupe montre son contenu : elle suit chaque changement du document.
        if l.is_group() {
            return doc.revision();
        }
        let doc = doc.id.0;
        let mask = l.mask.as_ref().filter(|m| m.enabled).map(|m| &m.pixels);
        let mut seen = self.seen.borrow_mut();
        let next = seen.len() as u64 + seen.values().map(|s| s.version).max().unwrap_or(0) + 1;
        let same = |s: &Seen| {
            s.pixels.shares_tiles(&l.pixels)
                && match (&s.mask, mask) {
                    (Some(a), Some(b)) => a.shares_tiles(b),
                    (None, None) => true,
                    _ => false,
                }
        };
        match seen.get(&(doc, l.id.0)) {
            Some(s) if same(s) => s.version,
            _ => {
                seen.insert((doc, l.id.0), Seen { pixels: l.pixels.clone(), mask: mask.cloned(), version: next });
                next
            }
        }
    }

    /// Oublie les calques des documents fermés.
    pub(super) fn forget_thumbs(&mut self, doc: u64) {
        self.seen.borrow_mut().retain(|(d, _), _| *d != doc);
    }

    /// Vignette d'un calque, cadrée sur ce qu'il montre.
    pub fn layer_thumb(&self, id: u64, side: u32) -> Result<TileGrid, SessionError> {
        let side = side.clamp(8, 512);
        let doc = &self.entry()?.doc;
        let l = doc.layer(LayerId(id))?;
        if l.is_group() {
            let mut small = small_doc(doc, side)?;
            small.layers.retain(|c| doc.is_ancestor_or_self(l.id, c.id));
            return flat(&small);
        }
        let Some(b) = visible_bounds(&l.pixels) else { return Ok(TileGrid::new(1, 1)?) };
        let mut out = thumbnail(&l.pixels, b, side, false)?;
        if let Some(m) = l.mask.as_ref().filter(|m| m.enabled) {
            let mask = thumbnail(&m.pixels, b, side, true)?;
            let mut px = out.to_rgba8();
            for (p, m) in px.chunks_exact_mut(4).zip(mask.to_rgba8().chunks_exact(4)) {
                p[3] = ((u32::from(p[3]) * u32::from(m[0]) + 127) / 255) as u8;
            }
            out = TileGrid::from_rgba8(out.width(), out.height(), &px)?;
        }
        Ok(out)
    }

    /// Vignette du document entier.
    pub fn doc_thumb(&self, side: u32) -> Result<TileGrid, SessionError> {
        flat(&small_doc(&self.entry()?.doc, side.clamp(8, 1024))?)
    }

    /// L'effet d'un filtre sur le calque actif, en petit. Les rayons sont réduits comme l'image.
    pub fn filter_thumb(&self, id: &str, side: u32) -> Result<TileGrid, SessionError> {
        let side = side.clamp(8, 512);
        let def = openpics_ops::filters::find(id)
            .ok_or_else(|| SessionError::InvalidArgument(format!("filtre inconnu : {id}")))?;
        let e = self.entry()?;
        let l = e.doc.layer(self.active_layer_id()?)?;
        // Pendant un essai, la vignette part de l'image d'avant l'essai.
        let base = self.filter_base().filter(|(layer, _)| *layer == l.id).map_or(&l.pixels, |(_, g)| g);
        let small = thumbnail(base, whole(base), side, false)?;
        // Un effet à l'échelle exacte serait invisible à cette taille : on le grossit un peu.
        let k = (f64::from(small.width()) / f64::from(base.width()) * 2.0).min(1.0) as f32;
        Ok(def.apply(&small, &def.scaled_values(&def.defaults(), k))?)
    }

    /// L'image entière avec une ambiance (`None` : sans aucune), en petit.
    pub fn look_thumb(&self, id: Option<&str>, side: u32) -> Result<TileGrid, SessionError> {
        let mut small = small_doc(&self.entry()?.doc, side.clamp(8, 512))?;
        let current = self.look_layer();
        small.layers.retain(|l| Some(l.id) != current);
        let base = flat(&small)?;
        let Some(id) = id else { return Ok(base) };
        let look = openpics_ops::looks::find(id)
            .ok_or_else(|| SessionError::InvalidArgument(format!("ambiance inconnue : {id}")))?;
        let lut = look.lut();
        let mut px = base.to_rgba8();
        for p in px.chunks_exact_mut(4) {
            let c = lut.sample([p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0));
            for i in 0..3 {
                p[i] = (c[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        Ok(TileGrid::from_rgba8(base.width(), base.height(), &px)?)
    }

    /// Répartition des tons de l'image : 64 niveaux pour le rouge, le vert et le bleu, de 0 à 1.
    pub fn histogram(&self) -> Result<Vec<f32>, SessionError> {
        let px = small_doc(&self.entry()?.doc, SMALL)?.flatten_rgba8();
        let mut bins = vec![0f32; 64 * 3];
        for p in px.chunks_exact(4).filter(|p| p[3] > 0) {
            for c in 0..3 {
                bins[c * 64 + usize::from(p[c]) / 4] += 1.0;
            }
        }
        // Une couleur unie ne doit pas aplatir tout le reste : l'échelle ignore les plus hautes barres.
        let mut sorted = bins.clone();
        sorted.sort_by(f32::total_cmp);
        let top = sorted[bins.len() - 5].max(1.0);
        Ok(bins.iter().map(|v| (v / top).min(1.0).sqrt()).collect())
    }

    // ---- export -----------------------------------------------------------------------------------------------------

    fn export_doc(&self, o: &ExportDto) -> Result<(Document, ExportOptions), SessionError> {
        let doc = &self.entry()?.doc;
        let w = doc.size().width;
        let width = o.width.unwrap_or(w);
        if width == 0 || width > openpics_core::tile::MAX_DIMENSION {
            return Err(SessionError::InvalidArgument("largeur d'export hors limites".into()));
        }
        let out = if width == w { doc.render_snapshot() } else { scaled_flat(doc, f64::from(width) / f64::from(w))? };
        Ok((out, ExportOptions { jpeg_quality: o.quality.clamp(1, 100), ..ExportOptions::default() }))
    }

    /// Document et réglages prêts à être encodés hors du verrou : l'interface reste libre pendant l'écriture.
    pub fn export_prepare(&self, o: &ExportDto) -> Result<ExportJob, SessionError> {
        let format = Format::from_path(std::path::Path::new(&format!("x.{}", o.format)))?;
        if format == Format::Ocv {
            return Err(SessionError::InvalidArgument("utilisez « Enregistrer » pour le format .ocv".into()));
        }
        let (doc, options) = self.export_doc(o)?;
        Ok(ExportJob { doc, format, options })
    }

    /// Vrai si l'image a des zones transparentes : un JPEG les remplirait de blanc.
    pub fn has_transparency(&self) -> Result<bool, SessionError> {
        let px = small_doc(&self.entry()?.doc, SMALL)?.flatten_rgba8();
        Ok(px.chunks_exact(4).any(|p| p[3] < 250))
    }
}

pub struct ExportJob {
    doc: Document,
    format: Format,
    options: ExportOptions,
}

impl ExportJob {
    pub fn encode(&self) -> Result<Vec<u8>, SessionError> {
        Ok(openpics_io::encode(&self.doc, self.format, &self.options)?)
    }

    pub fn write(&self, path: &std::path::Path) -> Result<u64, SessionError> {
        let bytes = self.encode()?;
        openpics_io::write_bytes(path, &bytes)?;
        Ok(bytes.len() as u64)
    }
}

fn change_name(a: &Adjustment, b: &Adjustment) -> String {
    let changed = a.kind.specs().iter().zip(a.values.iter().zip(&b.values)).find(|(_, (x, y))| x != y);
    match changed {
        Some((s, _)) if a.kind == AdjKind::Basic => s.label.to_owned(),
        Some((s, _)) => format!("{} : {}", a.kind.label(), s.label),
        None => a.kind.label().to_owned(),
    }
}

/// Valeurs de retouche déduites de la répartition des tons. Volontairement mesurées : « Auto » doit aider, pas surprendre.
fn auto_adjust(adj: &mut Adjustment, rgba: &[u8]) {
    let mut hist = [0u32; 256];
    let (mut sums, mut chroma, mut n) = ([0f64; 3], 0f64, 0u32);
    for p in rgba.chunks_exact(4).filter(|p| p[3] > 128) {
        let l = 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
        hist[l as usize] += 1;
        for c in 0..3 {
            sums[c] += f64::from(p[c]);
        }
        chroma += f64::from(p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]));
        n += 1;
    }
    if n == 0 {
        return;
    }
    let at = |q: f32| {
        let mut left = (n as f32 * q) as u32;
        hist.iter()
            .position(|v| {
                let hit = *v > left;
                left = left.saturating_sub(*v);
                hit
            })
            .unwrap_or(255) as f32
            / 255.0
    };
    let (lo, mid, hi) = (at(0.02), at(0.5), at(0.98));
    let spread = (hi - lo).max(0.05);
    let mean = sums.map(|s| (s / f64::from(n) / 255.0) as f32);
    // Un gris moyen trop bleu ou trop orangé trahit la lumière ambiante : on en corrige une partie seulement.
    let cast = (mean[0] - mean[2]) / (mean[0] + mean[2]).max(0.05);
    let chroma = (chroma / f64::from(n) / 255.0) as f32;
    // De 0 (photo normale) à 1 (photo voilée : tous les tons tassés au même endroit). Là, il faut y aller franchement.
    let veil = ((0.62 - spread) / 0.25).clamp(0.0, 1.0);
    for (id, v) in [
        ("contrast", ((0.92 - spread) * 0.8).clamp(0.0, 0.5 + 0.35 * veil)),
        ("highlights", if hi > 0.97 && mid > 0.5 { -0.2 } else { 0.0 }),
        ("shadows", ((0.3 - at(0.25)) * 0.8).clamp(0.0, 0.3)),
        ("color", ((0.3 - chroma) * (0.8 + 1.8 * veil)).clamp(0.0, 0.25 + 0.4 * veil)),
        ("warmth", if cast.abs() < 0.08 { 0.0 } else { (-cast * 0.5).clamp(-0.2, 0.25) }),
    ] {
        adj.set(id, v);
    }
    // La lumière se règle en dernier, sur le résultat des autres curseurs : on se rapproche d'un ton
    // moyen équilibré, de loin. Une scène de nuit reste une scène de nuit, et une photo claire (neige, ciel, portrait au
    // soleil) n'est assombrie que si elle est vraiment trop claire.
    let target = if mid < 0.48 { mid + (0.48 - mid) * 0.35 } else { mid - (mid - 0.6).max(0.0) * 0.3 };
    // Sous un voile, le ton moyen reprend la place qu'il aurait si les tons allaient du noir au blanc.
    let unveiled = (0.06 + (mid - lo) / spread * 0.86).clamp(0.3, 0.82);
    let target = target + (unveiled - target) * 0.75 * veil;
    let sample: Vec<[f32; 3]> = rgba
        .chunks_exact(4)
        .filter(|p| p[3] > 128)
        .step_by((n as usize / 4096).max(1))
        .map(|p| [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0))
        .collect();
    let (mut low, mut high) = (-0.25f32, 0.6f32);
    for _ in 0..7 {
        let v = (low + high) / 2.0;
        adj.set("light", v);
        let map = adj.prepare();
        let mut l: Vec<f32> =
            sample.iter().map(|c| map.apply(*c)).map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).collect();
        let m = l.len() / 2;
        if *l.select_nth_unstable_by(m, f32::total_cmp).1 < target {
            low = v;
        } else {
            high = v;
        }
    }
    adj.set("light", (low + high) / 2.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpics_core::ViewSettings;
    use openpics_core::shortcuts::Keymap;

    /// Photo terne : gris de 60 à 120, un peu bleutée.
    fn session() -> Session {
        let mut s = Session::new(ViewSettings::default(), Keymap::default());
        s.set_canvas(800, 600);
        let px: Vec<u8> = (0..300u32)
            .flat_map(|y| {
                (0..400u32).flat_map(move |x| {
                    let v = 60 + ((x + y) * 60 / 700) as u8;
                    [v - 10, v, v + 14, 255]
                })
            })
            .collect();
        s.place_image("Photo", TileGrid::from_rgba8(400, 300, &px).unwrap()).unwrap();
        s
    }

    fn image(s: &Session) -> Vec<u8> {
        s.render_state().document.unwrap().flatten_rgba8()
    }

    fn value(s: &Session, id: &str) -> f32 {
        s.snapshot().retouch.params.iter().find(|p| p.id == id).unwrap().value
    }

    #[test]
    fn sliders_preview_live_and_leave_one_step() {
        let mut s = session();
        let (before, n) = (image(&s), s.snapshot().history.names.len());
        for i in 1..=5 {
            s.retouch_preview("light", i as f32 / 10.0).unwrap();
        }
        assert!(image(&s) != before && s.snapshot().history.names.len() == n);
        s.adjust_commit().unwrap();
        assert_eq!((s.snapshot().history.names.len(), value(&s, "light")), (n + 1, 0.5));
        s.retouch_preview("color", 0.4).unwrap();
        s.adjust_cancel();
        assert_eq!((value(&s, "color"), value(&s, "light")), (0.0, 0.5));
        s.retouch_preview("color", 0.4).unwrap();
        s.adjust_commit().unwrap();
        assert_eq!(s.snapshot().layers.len(), 2, "toujours le même calque de retouche");
        s.undo().unwrap();
        s.undo().unwrap();
        assert!(image(&s) == before && s.snapshot().layers.len() == 1);
        s.retouch_preview("light", 0.3).unwrap();
        s.adjust_cancel();
        assert!(image(&s) == before && s.snapshot().layers.len() == 1);
        assert!(s.retouch_preview("inconnu", 1.0).is_err());
        s.adjust_cancel();
        assert_eq!(s.snapshot().layers.len(), 1);
    }

    #[test]
    fn auto_brightens_a_dull_photo_and_is_stable() {
        let mut s = session();
        let mean = |v: &[u8]| v.chunks_exact(4).map(|p| u64::from(p[1])).sum::<u64>() / (v.len() as u64 / 4);
        let before = mean(&image(&s));
        s.retouch_auto().unwrap();
        let once = image(&s);
        assert!(mean(&once) > before + 8, "{} → {}", before, mean(&once));
        s.retouch_auto().unwrap();
        assert!(image(&s) == once, "un second clic ne va pas plus loin");
        s.retouch_reset().unwrap();
        assert_eq!(mean(&image(&s)), before);
    }

    #[test]
    fn looks_replace_each_other_and_can_be_removed() {
        let mut s = session();
        let before = image(&s);
        s.look_set(Some("noir")).unwrap();
        assert!(image(&s).chunks_exact(4).all(|p| p[0].abs_diff(p[2]) <= 2));
        s.look_set(Some("dore")).unwrap();
        assert_eq!((s.snapshot().layers.len(), s.snapshot().look.as_deref()), (2, Some("dore")));
        s.look_set(None).unwrap();
        assert!(image(&s) == before && s.snapshot().look.is_none());
        s.look_set(None).unwrap();
        assert!(s.look_set(Some("inconnue")).is_err());
    }

    #[test]
    fn thumbnails_follow_what_changes_only() {
        let mut s = session();
        let top = s.layer_add().unwrap();
        let v = |s: &Session| s.snapshot().layers.iter().map(|l| (l.id, l.thumb)).collect::<Vec<_>>();
        let a = v(&s);
        assert_eq!(a, v(&s), "rien n'a changé");
        s.background_add([255, 0, 0, 255]).unwrap();
        let b = v(&s);
        assert_eq!(b[..2], a[..], "les autres calques gardent leur vignette");
        let t = s.layer_thumb(a[1].0, 48).unwrap();
        assert_eq!((t.width(), t.height()), (48, 36));
        assert_eq!(s.layer_thumb(top, 48).unwrap().width(), 1, "un calque vide n'a rien à montrer");
        let d = s.doc_thumb(100).unwrap();
        assert_eq!((d.width(), d.height()), (100, 75));
    }

    #[test]
    fn filter_and_look_thumbnails_never_touch_the_document() {
        let mut s = session();
        let before = s.entry().unwrap().doc.revision();
        for f in openpics_ops::filters::REGISTRY {
            assert_eq!(s.filter_thumb(f.id, 64).unwrap().width(), 64, "{}", f.id);
        }
        let plain = s.look_thumb(None, 64).unwrap();
        for l in openpics_ops::looks::LOOKS {
            assert!(s.look_thumb(Some(l.id), 64).unwrap().to_rgba8() != plain.to_rgba8(), "{}", l.id);
        }
        assert_eq!(s.entry().unwrap().doc.revision(), before);
        assert_eq!(s.histogram().unwrap().len(), 192);
        s.look_set(Some("noir")).unwrap();
        assert!(s.look_thumb(None, 64).unwrap().to_rgba8() == plain.to_rgba8(), "« aucune » montre l'originale");
    }

    #[test]
    fn an_export_is_sized_and_weighed_before_being_written() {
        let s = session();
        let o = |format: &str, width, quality| ExportDto { format: format.into(), width, quality };
        let small = s.export_prepare(&o("jpg", Some(100), 60)).unwrap().encode().unwrap();
        let big = s.export_prepare(&o("jpg", None, 95)).unwrap().encode().unwrap();
        assert!(small.len() * 3 < big.len());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.jpg");
        let n = s.export_prepare(&o("jpg", Some(100), 60)).unwrap().write(&path).unwrap();
        assert_eq!(n, small.len() as u64);
        let back = openpics_io::read_image(&path).unwrap();
        assert_eq!((back.width(), back.height()), (100, 75));
        assert!(s.export_prepare(&o("ocv", None, 90)).is_err() && s.export_prepare(&o("jpg", Some(0), 90)).is_err());
        assert!(!s.has_transparency().unwrap());
    }
}
