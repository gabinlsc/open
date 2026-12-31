use std::collections::HashMap;

use crate::document::{Axis, Document, Guide, Layer, LayerId, LayerProps, Mask};
use crate::error::CoreError;
use crate::history::Command;
use crate::styles::LayerStyle;
use crate::tile::{TileGrid, TileKey, TileSlot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Pixels,
    Mask,
}

/// Différence de pixels d'un calque (ou de son masque) : n'embarque que les tuiles modifiées, par `Arc`.
pub struct ReplaceTiles {
    name: String,
    layer: LayerId,
    target: Target,
    before: HashMap<TileKey, TileSlot>,
    after: HashMap<TileKey, TileSlot>,
    /// Peindre sur une image posée en fait des pixels : le modèle remplacé attend ici une annulation.
    placed: Option<crate::LayerKind>,
}

impl ReplaceTiles {
    /// Compare `old` (état courant du calque) à `new` (résultat d'une opération). `None` si
    /// l'opération n'a rien changé, pour ne pas polluer l'historique d'états identiques.
    pub fn between(name: impl Into<String>, layer: LayerId, old: &TileGrid, new: &TileGrid) -> Option<Self> {
        Self::build(name, layer, Target::Pixels, old, new)
    }

    /// Idem pour le masque du calque.
    pub fn between_mask(name: impl Into<String>, layer: LayerId, old: &TileGrid, new: &TileGrid) -> Option<Self> {
        Self::build(name, layer, Target::Mask, old, new)
    }

    fn build(name: impl Into<String>, layer: LayerId, target: Target, old: &TileGrid, new: &TileGrid) -> Option<Self> {
        let changed = old.changed_tiles(new);
        if changed.is_empty() {
            return None;
        }
        let mut before = HashMap::with_capacity(changed.len());
        let mut after = HashMap::with_capacity(changed.len());
        for (key, b, a) in changed {
            before.insert(key, b);
            after.insert(key, a);
        }
        Some(Self { name: name.into(), layer, target, before, after, placed: None })
    }

    fn write(&self, doc: &mut Document, tiles: &HashMap<TileKey, TileSlot>) -> Result<(), CoreError> {
        let layer = doc.layer_mut(self.layer)?;
        let grid = match self.target {
            Target::Pixels => &mut layer.pixels,
            Target::Mask => &mut layer.mask.as_mut().ok_or(CoreError::NoMask(self.layer.0))?.pixels,
        };
        for (key, tile) in tiles {
            grid.set_tile(*key, tile.clone());
        }
        Ok(())
    }
}

impl Command for ReplaceTiles {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.write(doc, &self.after)?;
        let layer = doc.layer_mut(self.layer)?;
        if matches!((&self.target, &layer.kind), (Target::Pixels, crate::LayerKind::Image(_))) {
            self.placed = Some(std::mem::replace(&mut layer.kind, crate::LayerKind::Raster));
        }
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.write(doc, &self.before)?;
        if let Some(kind) = self.placed.take() {
            doc.layer_mut(self.layer)?.kind = kind;
        }
        Ok(())
    }
}

pub struct AddGuide {
    axis: Axis,
    position: f64,
    id: Option<u64>,
}

impl AddGuide {
    pub fn new(axis: Axis, position: f64) -> Self {
        Self { axis, position, id: None }
    }
}

impl Command for AddGuide {
    fn name(&self) -> &str {
        "Ajouter un repère"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        // L'id est conservé d'un apply à l'autre pour que le redo restaure le même repère.
        let id = match self.id {
            Some(id) => id,
            None => {
                let id = doc.alloc_id();
                self.id = Some(id);
                id
            }
        };
        doc.guides.push(Guide { id, axis: self.axis, position: self.position });
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let id = self.id.ok_or(CoreError::GuideNotFound(0))?;
        doc.guides.retain(|g| g.id != id);
        Ok(())
    }
}

pub struct MoveGuide {
    id: u64,
    to: f64,
    from: Option<f64>,
}

impl MoveGuide {
    pub fn new(id: u64, to: f64) -> Self {
        Self { id, to, from: None }
    }
}

impl Command for MoveGuide {
    fn name(&self) -> &str {
        "Déplacer un repère"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let g = doc.guides.iter_mut().find(|g| g.id == self.id).ok_or(CoreError::GuideNotFound(self.id))?;
        self.from = Some(g.position);
        g.position = self.to;
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let from = self.from.ok_or(CoreError::GuideNotFound(self.id))?;
        let g = doc.guides.iter_mut().find(|g| g.id == self.id).ok_or(CoreError::GuideNotFound(self.id))?;
        g.position = from;
        Ok(())
    }
}

pub struct RemoveGuide {
    id: u64,
    removed: Option<(usize, Guide)>,
}

impl RemoveGuide {
    pub fn new(id: u64) -> Self {
        Self { id, removed: None }
    }
}

impl Command for RemoveGuide {
    fn name(&self) -> &str {
        "Supprimer un repère"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let idx = doc.guides.iter().position(|g| g.id == self.id).ok_or(CoreError::GuideNotFound(self.id))?;
        self.removed = Some((idx, doc.guides.remove(idx)));
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let (idx, guide) = self.removed.ok_or(CoreError::GuideNotFound(self.id))?;
        doc.guides.insert(idx.min(doc.guides.len()), guide);
        Ok(())
    }
}

/// Efface tous les repères en un seul état d'historique.
#[derive(Default)]
pub struct ClearGuides {
    removed: Vec<Guide>,
}

impl ClearGuides {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Command for ClearGuides {
    fn name(&self) -> &str {
        "Effacer les repères"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.removed = std::mem::take(&mut doc.guides);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        doc.guides = std::mem::take(&mut self.removed);
        Ok(())
    }
}

/// Modifie les propriétés d'un calque (nom, visibilité, opacité, fusion, verrous, liaison, écrêtage).
pub struct SetLayerProps {
    name: String,
    layer: LayerId,
    after: LayerProps,
    before: Option<LayerProps>,
}

impl SetLayerProps {
    pub fn new(name: impl Into<String>, layer: LayerId, after: LayerProps) -> Self {
        Self { name: name.into(), layer, after, before: None }
    }
}

impl Command for SetLayerProps {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let layer = doc.layer_mut(self.layer)?;
        self.before = Some(layer.props());
        layer.set_props(&self.after);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let before = self.before.clone().ok_or(CoreError::LayerNotFound(self.layer.0))?;
        doc.layer_mut(self.layer)?.set_props(&before);
        Ok(())
    }
}

fn check_index(index: usize, len: usize) -> Result<(), CoreError> {
    if index > len { Err(CoreError::LayerIndex { index, len }) } else { Ok(()) }
}

/// Insère un calque à `index` (0 = tout en bas).
pub struct AddLayer {
    index: usize,
    layer: Option<Layer>,
    id: LayerId,
    name: String,
}

impl AddLayer {
    /// L'étape d'historique dit ce qui arrive : un texte, une forme, un réglage…
    pub fn new(index: usize, layer: Layer) -> Self {
        let name = match &layer.kind {
            crate::LayerKind::Raster => "Nouveau calque".to_owned(),
            crate::LayerKind::Image(_) => "Ajouter une image".to_owned(),
            crate::LayerKind::Text(_) => "Ajouter un texte".to_owned(),
            crate::LayerKind::Shape(_) => "Ajouter une forme".to_owned(),
            crate::LayerKind::Group { .. } => "Nouveau groupe".to_owned(),
            crate::LayerKind::Adjustment(_) => layer.name.clone(),
        };
        Self { index, id: layer.id, layer: Some(layer), name }
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
}

impl Command for AddLayer {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        check_index(self.index, doc.layers.len())?;
        let layer = self.layer.take().ok_or(CoreError::LayerNotFound(self.id.0))?;
        doc.layers.insert(self.index, layer);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let idx = doc.layers.iter().position(|l| l.id == self.id).ok_or(CoreError::LayerNotFound(self.id.0))?;
        self.layer = Some(doc.layers.remove(idx));
        Ok(())
    }
}

/// Supprime un calque ; pour un groupe, tout son contenu part avec lui (et revient à l'annulation).
pub struct RemoveLayer {
    id: LayerId,
    removed: Vec<(usize, Layer)>,
}

impl RemoveLayer {
    pub fn new(id: LayerId) -> Self {
        Self { id, removed: Vec::new() }
    }
}

impl Command for RemoveLayer {
    fn name(&self) -> &str {
        "Supprimer le calque"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        if !doc.layers.iter().any(|l| l.id == self.id) {
            return Err(CoreError::LayerNotFound(self.id.0));
        }
        let doomed: Vec<usize> = doc
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| doc.is_ancestor_or_self(self.id, l.id))
            .map(|(i, _)| i)
            .collect();
        self.removed.clear();
        // De la fin vers le début pour que les index restent valides pendant la suppression.
        for &i in doomed.iter().rev() {
            self.removed.push((i, doc.layers.remove(i)));
        }
        self.removed.reverse();
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        if self.removed.is_empty() {
            return Err(CoreError::LayerNotFound(self.id.0));
        }
        // Dans l'ordre croissant des index d'origine : chaque insertion retrouve sa place.
        for (idx, layer) in self.removed.drain(..) {
            doc.layers.insert(idx.min(doc.layers.len()), layer);
        }
        Ok(())
    }
}

/// Place un calque dans un groupe (ou à la racine avec `None`).
pub struct SetLayerGroup {
    layer: LayerId,
    group: Option<LayerId>,
    before: Option<Option<LayerId>>,
}

impl SetLayerGroup {
    pub fn new(layer: LayerId, group: Option<LayerId>) -> Self {
        Self { layer, group, before: None }
    }
}

impl Command for SetLayerGroup {
    fn name(&self) -> &str {
        "Changer de groupe"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        if let Some(g) = self.group {
            if !doc.layer(g)?.is_group() {
                return Err(CoreError::NotAGroup(g.0));
            }
            if doc.is_ancestor_or_self(self.layer, g) {
                return Err(CoreError::GroupCycle);
            }
        }
        let layer = doc.layer_mut(self.layer)?;
        self.before = Some(layer.group);
        layer.group = self.group;
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let before = self.before.ok_or(CoreError::LayerNotFound(self.layer.0))?;
        doc.layer_mut(self.layer)?.group = before;
        Ok(())
    }
}

/// Déplace un calque vers l'index `to` (index final dans la pile, 0 = tout en bas).
pub struct MoveLayer {
    id: LayerId,
    to: usize,
    from: Option<usize>,
}

impl MoveLayer {
    pub fn new(id: LayerId, to: usize) -> Self {
        Self { id, to, from: None }
    }
}

impl Command for MoveLayer {
    fn name(&self) -> &str {
        "Réorganiser les calques"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let len = doc.layers.len();
        if self.to >= len {
            return Err(CoreError::LayerIndex { index: self.to, len });
        }
        let from = doc.layers.iter().position(|l| l.id == self.id).ok_or(CoreError::LayerNotFound(self.id.0))?;
        let layer = doc.layers.remove(from);
        doc.layers.insert(self.to, layer);
        self.from = Some(from);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let from = self.from.ok_or(CoreError::LayerNotFound(self.id.0))?;
        let now = doc.layers.iter().position(|l| l.id == self.id).ok_or(CoreError::LayerNotFound(self.id.0))?;
        let layer = doc.layers.remove(now);
        doc.layers.insert(from.min(doc.layers.len()), layer);
        Ok(())
    }
}

/// Crée un masque : `reveal` = tout visible (blanc), sinon tout caché (noir).
pub struct AddMask {
    layer: LayerId,
    reveal: bool,
    /// Masque tout fait, et le nom de l'action qui l'a produit.
    ready: Option<(String, TileGrid)>,
}

impl AddMask {
    pub fn new(layer: LayerId, reveal: bool) -> Self {
        Self { layer, reveal, ready: None }
    }

    /// Ajoute un masque déjà dessiné (détourage) en une seule étape d'historique.
    pub fn with(name: impl Into<String>, layer: LayerId, pixels: TileGrid) -> Self {
        Self { layer, reveal: false, ready: Some((name.into(), pixels)) }
    }
}

impl Command for AddMask {
    fn name(&self) -> &str {
        if let Some((name, _)) = &self.ready {
            return name;
        }
        if self.reveal { "Masque : tout révéler" } else { "Masque : tout masquer" }
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let reveal = self.reveal;
        let layer = doc.layer_mut(self.layer)?;
        if layer.mask.is_some() {
            return Err(CoreError::HasMask(self.layer.0));
        }
        if let Some((_, pixels)) = &self.ready {
            layer.mask = Some(Mask::new(pixels.clone()));
            return Ok(());
        }
        let mut grid = TileGrid::new(layer.pixels.width(), layer.pixels.height())?;
        if reveal {
            let white = std::sync::Arc::new(crate::tile::Tile::Uniform([255; 4]));
            for ty in 0..grid.tiles_y() {
                for tx in 0..grid.tiles_x() {
                    grid.set_tile(TileKey { tx, ty }, Some(white.clone()));
                }
            }
        }
        layer.mask = Some(Mask::new(grid));
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        doc.layer_mut(self.layer)?.mask = None;
        Ok(())
    }
}

pub struct RemoveMask {
    layer: LayerId,
    removed: Option<Mask>,
}

impl RemoveMask {
    pub fn new(layer: LayerId) -> Self {
        Self { layer, removed: None }
    }
}

impl Command for RemoveMask {
    fn name(&self) -> &str {
        "Supprimer le masque"
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.removed = Some(doc.layer_mut(self.layer)?.mask.take().ok_or(CoreError::NoMask(self.layer.0))?);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        doc.layer_mut(self.layer)?.mask = self.removed.take();
        Ok(())
    }
}

pub struct SetMaskEnabled {
    layer: LayerId,
    enabled: bool,
    before: Option<bool>,
}

impl SetMaskEnabled {
    pub fn new(layer: LayerId, enabled: bool) -> Self {
        Self { layer, enabled, before: None }
    }
}

impl Command for SetMaskEnabled {
    fn name(&self) -> &str {
        if self.enabled { "Activer le masque" } else { "Désactiver le masque" }
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let mask = doc.layer_mut(self.layer)?.mask.as_mut().ok_or(CoreError::NoMask(self.layer.0))?;
        self.before = Some(mask.enabled);
        mask.enabled = self.enabled;
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let before = self.before.ok_or(CoreError::NoMask(self.layer.0))?;
        doc.layer_mut(self.layer)?.mask.as_mut().ok_or(CoreError::NoMask(self.layer.0))?.enabled = before;
        Ok(())
    }
}

/// Remplace la liste de styles d'un calque (valeurs bornées à l'application).
pub struct SetLayerStyles {
    name: String,
    layer: LayerId,
    after: Vec<LayerStyle>,
    before: Option<Vec<LayerStyle>>,
}

impl SetLayerStyles {
    pub fn new(name: impl Into<String>, layer: LayerId, styles: Vec<LayerStyle>) -> Self {
        Self { name: name.into(), layer, after: styles.iter().map(LayerStyle::sanitized).collect(), before: None }
    }
}

impl Command for SetLayerStyles {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let layer = doc.layer_mut(self.layer)?;
        self.before = Some(std::mem::replace(&mut layer.styles, self.after.clone()));
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let before = self.before.take().ok_or(CoreError::LayerNotFound(self.layer.0))?;
        doc.layer_mut(self.layer)?.styles = before;
        Ok(())
    }
}

/// Remplace la sélection (ou la supprime avec `None`). Les grilles sont partagées par `Arc` de tuiles :
/// garder l'ancienne et la nouvelle coûte presque rien.
pub struct SetSelection {
    name: String,
    after: Option<TileGrid>,
    before: Option<Option<TileGrid>>,
}

impl SetSelection {
    pub fn new(name: impl Into<String>, selection: Option<TileGrid>) -> Self {
        Self { name: name.into(), after: selection, before: None }
    }
}

impl Command for SetSelection {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.before = Some(std::mem::replace(&mut doc.selection, self.after.clone()));
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        doc.selection = self.before.take().ok_or(CoreError::NoSelection)?;
        Ok(())
    }
}

/// Remplace les paramètres d'un calque de réglage (valeurs bornées à l'application).
pub struct SetAdjustment {
    name: String,
    layer: LayerId,
    after: crate::adjust::Adjustment,
    before: Option<crate::adjust::Adjustment>,
}

impl SetAdjustment {
    pub fn new(name: impl Into<String>, layer: LayerId, adjustment: crate::adjust::Adjustment) -> Self {
        Self { name: name.into(), layer, after: adjustment.sanitized(), before: None }
    }
}

impl Command for SetAdjustment {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let layer = doc.layer_mut(self.layer)?;
        let name = layer.name.clone();
        let crate::LayerKind::Adjustment(adj) = &mut layer.kind else { return Err(CoreError::NotAdjustment(name)) };
        self.before = Some(std::mem::replace(&mut **adj, self.after.clone()));
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let before = self.before.take().ok_or(CoreError::LayerNotFound(self.layer.0))?;
        let layer = doc.layer_mut(self.layer)?;
        let name = layer.name.clone();
        let crate::LayerKind::Adjustment(adj) = &mut layer.kind else { return Err(CoreError::NotAdjustment(name)) };
        **adj = before;
        Ok(())
    }
}

/// Change la nature et les pixels d'un calque en un seul état d'historique : édition d'un texte ou d'une forme
/// (modèle + rendu), ou rastérisation (retour à un calque de pixels).
pub struct SetLayerContent {
    name: String,
    layer: LayerId,
    after: (crate::LayerKind, TileGrid),
    before: Option<(crate::LayerKind, TileGrid)>,
}

impl SetLayerContent {
    pub fn new(name: impl Into<String>, layer: LayerId, kind: crate::LayerKind, pixels: TileGrid) -> Self {
        let kind = match kind {
            crate::LayerKind::Text(t) => crate::LayerKind::Text(Box::new(t.sanitized())),
            crate::LayerKind::Shape(v) => crate::LayerKind::Shape(Box::new(v.sanitized())),
            crate::LayerKind::Adjustment(a) => crate::LayerKind::Adjustment(Box::new(a.sanitized())),
            crate::LayerKind::Image(i) => crate::LayerKind::Image(Box::new(i.sanitized())),
            other => other,
        };
        Self { name: name.into(), layer, after: (kind, pixels), before: None }
    }
}

impl Command for SetLayerContent {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let layer = doc.layer_mut(self.layer)?;
        let old = (
            std::mem::replace(&mut layer.kind, self.after.0.clone()),
            std::mem::replace(&mut layer.pixels, self.after.1.clone()),
        );
        self.before = Some(old);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let (kind, pixels) = self.before.take().ok_or(CoreError::LayerNotFound(self.layer.0))?;
        let layer = doc.layer_mut(self.layer)?;
        layer.kind = kind;
        layer.pixels = pixels;
        Ok(())
    }
}

/// Remplace plusieurs calques d'un coup, chacun par sa nouvelle version (même identifiant) : un déplacement de groupe
/// ou une transformation ne fait qu'une étape d'historique.
pub struct SetLayers {
    name: String,
    layers: Vec<Layer>,
}

impl SetLayers {
    pub fn new(name: impl Into<String>, layers: Vec<Layer>) -> Self {
        Self { name: name.into(), layers }
    }

    fn swap(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        // Tout vérifier avant de toucher à quoi que ce soit : jamais d'échange à moitié fait.
        for l in &self.layers {
            doc.layer(l.id)?;
        }
        for l in &mut self.layers {
            std::mem::swap(doc.layer_mut(l.id)?, l);
        }
        Ok(())
    }
}

impl Command for SetLayers {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.swap(doc)
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.swap(doc)
    }
}

/// Contenu du document qui change quand on le redimensionne.
pub struct DocState {
    pub size: crate::Size,
    pub layers: Vec<crate::Layer>,
    pub guides: Vec<crate::Guide>,
    pub artboards: Vec<crate::Artboard>,
    pub selection: Option<TileGrid>,
}

/// Remplace d'un bloc taille, calques, repères et sélection (redimensionnement de l'image). Annuler restitue l'état
/// d'avant ; les tuiles non touchées sont partagées (`Arc`), l'historique ne copie donc pas tout deux fois.
pub struct ReplaceDocState {
    name: String,
    state: Option<DocState>,
}

impl ReplaceDocState {
    pub fn new(name: impl Into<String>, state: DocState) -> Self {
        Self { name: name.into(), state: Some(state) }
    }

    fn swap(&mut self, doc: &mut Document) {
        if let Some(s) = self.state.take() {
            let old = DocState {
                size: doc.size(),
                layers: std::mem::replace(&mut doc.layers, s.layers),
                guides: std::mem::replace(&mut doc.guides, s.guides),
                artboards: std::mem::replace(&mut doc.artboards, s.artboards),
                selection: std::mem::replace(&mut doc.selection, s.selection),
            };
            doc.set_size(s.size);
            self.state = Some(old);
        }
    }
}

impl Command for ReplaceDocState {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.swap(doc);
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        self.swap(doc);
        Ok(())
    }
}

/// Remplace la liste des plans de travail (ajout, modification, suppression : une seule étape d'historique).
pub struct SetArtboards {
    name: String,
    after: Vec<crate::Artboard>,
    before: Option<Vec<crate::Artboard>>,
}

impl SetArtboards {
    pub fn new(name: impl Into<String>, artboards: Vec<crate::Artboard>) -> Self {
        Self { name: name.into(), after: artboards, before: None }
    }
}

impl Command for SetArtboards {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        let size = doc.size();
        let next: Vec<_> =
            self.after.iter().cloned().filter_map(|a| a.clamped(size)).take(crate::document::MAX_ARTBOARDS).collect();
        self.before = Some(std::mem::replace(&mut doc.artboards, next));
        Ok(())
    }

    fn revert(&mut self, doc: &mut Document) -> Result<(), CoreError> {
        if let Some(b) = self.before.take() {
            doc.artboards = b;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artboards_are_clamped_to_the_document_and_undoable() {
        let mut d = Document::new(crate::DocId(1), "t", crate::Size::new(100, 80)).unwrap();
        let ab = |id, x, y, w, h| crate::Artboard { id, name: format!("A{id}"), x, y, w, h };
        d.execute(Box::new(SetArtboards::new(
            "Plans",
            vec![ab(1, 10, 10, 50, 50), ab(2, 90, 70, 50, 50), ab(3, 200, 0, 5, 5)],
        )))
        .unwrap();
        assert_eq!(d.artboards.len(), 2, "le plan entièrement hors du document est retiré");
        assert_eq!((d.artboards[1].w, d.artboards[1].h), (10, 10), "le plan qui déborde est rogné");
        d.undo().unwrap();
        assert!(d.artboards.is_empty());
        d.redo().unwrap();
        assert_eq!(d.artboards.len(), 2);
        let mut named = ab(4, 0, 0, 1, 1);
        named.name = "\u{7}".into();
        assert_eq!(
            named.clamped(d.size()).unwrap().name,
            "Plan de travail",
            "un nom vide ou de contrôle reçoit un nom par défaut"
        );
    }
    use crate::document::DocId;
    use crate::geom::Size;

    fn doc() -> Document {
        Document::new(DocId(1), "t", Size::new(600, 600)).unwrap()
    }

    #[test]
    fn replace_tiles_undo_redo_restores_pixels() {
        let mut d = doc();
        let layer = d.layers[0].id;
        let old = d.layers[0].pixels.clone();
        let mut new = old.clone();
        new.put_pixel(300, 10, [1, 2, 3, 255]);
        let cmd = ReplaceTiles::between("test", layer, &old, &new).unwrap();
        d.execute(Box::new(cmd)).unwrap();
        assert_eq!(d.layers[0].pixels.get_pixel(300, 10), [1, 2, 3, 255]);
        d.undo().unwrap();
        assert_eq!(d.layers[0].pixels.get_pixel(300, 10), [0; 4]);
        assert_eq!(d.layers[0].pixels.tile_count(), 0);
        d.redo().unwrap();
        assert_eq!(d.layers[0].pixels.get_pixel(300, 10), [1, 2, 3, 255]);
    }

    #[test]
    fn identical_result_yields_no_command() {
        let d = doc();
        let same = d.layers[0].pixels.clone();
        assert!(ReplaceTiles::between("x", d.layers[0].id, &d.layers[0].pixels, &same).is_none());
    }

    #[test]
    fn only_changed_tiles_are_retained() {
        let d = doc();
        let mut old = d.layers[0].pixels.clone();
        old.put_pixel(0, 0, [9, 9, 9, 255]);
        old.put_pixel(599, 599, [9, 9, 9, 255]);
        let mut new = old.clone();
        new.put_pixel(599, 599, [1, 1, 1, 255]);
        let cmd = ReplaceTiles::between("x", d.layers[0].id, &old, &new).unwrap();
        assert_eq!(cmd.after.len(), 1);
    }

    #[test]
    fn guide_commands_roundtrip_through_history() {
        let mut d = doc();
        d.execute(Box::new(AddGuide::new(Axis::Horizontal, 10.0))).unwrap();
        let id = d.guides[0].id;
        d.execute(Box::new(MoveGuide::new(id, 50.0))).unwrap();
        d.execute(Box::new(RemoveGuide::new(id))).unwrap();
        assert!(d.guides.is_empty());
        d.undo().unwrap();
        assert_eq!(d.guides[0].position, 50.0);
        d.undo().unwrap();
        assert_eq!(d.guides[0].position, 10.0);
        d.undo().unwrap();
        assert!(d.guides.is_empty());
        d.redo().unwrap();
        assert_eq!(d.guides[0].id, id);
    }

    #[test]
    fn clear_guides_is_one_undoable_step() {
        let mut d = doc();
        d.execute(Box::new(AddGuide::new(Axis::Vertical, 1.0))).unwrap();
        d.execute(Box::new(AddGuide::new(Axis::Horizontal, 2.0))).unwrap();
        d.execute(Box::new(ClearGuides::new())).unwrap();
        assert!(d.guides.is_empty());
        d.undo().unwrap();
        assert_eq!(d.guides.len(), 2);
        d.redo().unwrap();
        assert!(d.guides.is_empty());
    }

    #[test]
    fn history_entries_report_position() {
        let mut d = doc();
        d.execute(Box::new(AddGuide::new(Axis::Vertical, 1.0))).unwrap();
        d.execute(Box::new(AddGuide::new(Axis::Vertical, 2.0))).unwrap();
        d.undo().unwrap();
        let (names, pos) = d.history().entries();
        assert_eq!(names.len(), 2);
        assert_eq!(pos, 1);
    }

    #[test]
    fn move_unknown_guide_is_an_error() {
        let mut d = doc();
        assert_eq!(d.execute(Box::new(MoveGuide::new(99, 1.0))), Err(CoreError::GuideNotFound(99)));
        assert!(!d.history().can_undo());
    }

    fn two_layer_doc() -> (Document, LayerId, LayerId) {
        let mut d = doc();
        let bottom = d.layers[0].id;
        let top = d.add_layer("Haut", TileGrid::new(600, 600).unwrap());
        (d, bottom, top)
    }

    #[test]
    fn layer_props_roundtrip_through_history() {
        let (mut d, _, top) = two_layer_doc();
        let mut p = d.layer(top).unwrap().props();
        p.opacity = 0.4;
        p.blend = crate::BlendMode::Multiply;
        p.clip_to_below = true;
        d.execute(Box::new(SetLayerProps::new("Propriétés", top, p))).unwrap();
        assert_eq!(d.layer(top).unwrap().opacity, 0.4);
        d.undo().unwrap();
        let l = d.layer(top).unwrap();
        assert_eq!((l.opacity, l.blend, l.clip_to_below), (1.0, crate::BlendMode::Normal, false));
        d.redo().unwrap();
        assert!(d.layer(top).unwrap().clip_to_below);
    }

    #[test]
    fn out_of_range_opacity_is_clamped_never_invalid() {
        let (mut d, _, top) = two_layer_doc();
        let mut p = d.layer(top).unwrap().props();
        p.opacity = 7.0;
        p.fill = f32::NAN;
        d.execute(Box::new(SetLayerProps::new("x", top, p))).unwrap();
        let l = d.layer(top).unwrap();
        assert_eq!(l.opacity, 1.0);
        assert_eq!(l.fill, 1.0);
    }

    #[test]
    fn add_remove_move_layers_are_undoable() {
        let (mut d, bottom, top) = two_layer_doc();
        let extra = Layer::new(LayerId(d.alloc_id()), "Milieu", TileGrid::new(600, 600).unwrap());
        let extra_id = extra.id;
        d.execute(Box::new(AddLayer::new(1, extra))).unwrap();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![bottom, extra_id, top]);
        d.execute(Box::new(MoveLayer::new(extra_id, 2))).unwrap();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![bottom, top, extra_id]);
        d.execute(Box::new(RemoveLayer::new(top))).unwrap();
        assert_eq!(d.layers.len(), 2);
        d.undo().unwrap();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![bottom, top, extra_id]);
        d.undo().unwrap();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![bottom, extra_id, top]);
        d.undo().unwrap();
        assert_eq!(d.layers.len(), 2);
        d.redo().unwrap();
        assert_eq!(d.layers.len(), 3);
    }

    #[test]
    fn invalid_layer_indices_are_rejected_without_touching_history() {
        let (mut d, bottom, _) = two_layer_doc();
        assert!(matches!(d.execute(Box::new(MoveLayer::new(bottom, 5))), Err(CoreError::LayerIndex { .. })));
        let l = Layer::new(LayerId(99), "x", TileGrid::new(600, 600).unwrap());
        assert!(matches!(d.execute(Box::new(AddLayer::new(9, l))), Err(CoreError::LayerIndex { .. })));
        assert!(matches!(d.execute(Box::new(RemoveLayer::new(LayerId(404)))), Err(CoreError::LayerNotFound(404))));
        assert!(!d.history().can_undo());
    }

    #[test]
    fn removing_every_layer_keeps_the_canvas_size() {
        let (mut d, bottom, top) = two_layer_doc();
        d.execute(Box::new(RemoveLayer::new(top))).unwrap();
        d.execute(Box::new(RemoveLayer::new(bottom))).unwrap();
        assert_eq!(d.size(), crate::Size::new(600, 600));
        assert!(d.flatten_rgba8().iter().all(|&b| b == 0));
    }

    #[test]
    fn masks_reveal_hide_toggle_and_edit_with_history() {
        let (mut d, _, top) = two_layer_doc();
        d.layer_mut(top).unwrap().pixels.put_pixel(5, 5, [255, 0, 0, 255]);
        d.execute(Box::new(AddMask::new(top, false))).unwrap();
        assert!(d.flatten_rgba8()[(5 * 600 + 5) * 4 + 3] == 0, "masque noir : calque invisible");
        assert!(matches!(d.execute(Box::new(AddMask::new(top, true))), Err(CoreError::HasMask(_))));
        // Peindre le masque en blanc sur un pixel (via le même mécanisme de tuiles que les pixels).
        let old = d.layer(top).unwrap().mask.as_ref().unwrap().pixels.clone();
        let mut new = old.clone();
        new.put_pixel(5, 5, [255, 255, 255, 255]);
        d.execute(Box::new(ReplaceTiles::between_mask("Peindre le masque", top, &old, &new).unwrap())).unwrap();
        assert_eq!(d.flatten_rgba8()[(5 * 600 + 5) * 4 + 3], 255);
        d.undo().unwrap();
        assert_eq!(d.flatten_rgba8()[(5 * 600 + 5) * 4 + 3], 0);
        d.execute(Box::new(SetMaskEnabled::new(top, false))).unwrap();
        assert_eq!(d.flatten_rgba8()[(5 * 600 + 5) * 4 + 3], 255);
        d.undo().unwrap();
        d.execute(Box::new(RemoveMask::new(top))).unwrap();
        assert!(d.layer(top).unwrap().mask.is_none());
        d.undo().unwrap();
        assert!(d.layer(top).unwrap().mask.is_some());
        assert!(matches!(d.execute(Box::new(RemoveMask::new(LayerId(1)))), Err(CoreError::NoMask(1))));
    }

    #[test]
    fn reveal_all_mask_changes_nothing_visually() {
        let (mut d, _, top) = two_layer_doc();
        d.layer_mut(top).unwrap().pixels.put_pixel(7, 7, [10, 20, 30, 255]);
        let before = d.flatten_rgba8();
        d.execute(Box::new(AddMask::new(top, true))).unwrap();
        assert_eq!(d.flatten_rgba8(), before);
    }

    #[test]
    fn layer_styles_are_sanitized_and_undoable() {
        let (mut d, _, top) = two_layer_doc();
        let wild = LayerStyle::OuterGlow { color: [1, 2, 3], opacity: 5.0, size: 1e9 };
        d.execute(Box::new(SetLayerStyles::new("Styles de calque", top, vec![wild]))).unwrap();
        match &d.layer(top).unwrap().styles[0] {
            LayerStyle::OuterGlow { opacity, size, .. } => {
                assert_eq!((*opacity, *size), (1.0, crate::styles::MAX_SIZE))
            }
            other => panic!("{other:?}"),
        }
        d.undo().unwrap();
        assert!(d.layer(top).unwrap().styles.is_empty());
        d.redo().unwrap();
        assert_eq!(d.layer(top).unwrap().styles.len(), 1);
    }

    #[test]
    fn grouping_rejects_cycles_non_groups_and_is_undoable() {
        let (mut d, bottom, top) = two_layer_doc();
        let g = LayerId(d.alloc_id());
        d.execute(Box::new(AddLayer::new(2, Layer::new_group(g, "G", TileGrid::new(600, 600).unwrap())))).unwrap();
        d.execute(Box::new(SetLayerGroup::new(top, Some(g)))).unwrap();
        assert_eq!(d.layer(top).unwrap().group, Some(g));
        assert!(matches!(d.execute(Box::new(SetLayerGroup::new(bottom, Some(top)))), Err(CoreError::NotAGroup(_))));
        let inner = LayerId(d.alloc_id());
        d.execute(Box::new(AddLayer::new(3, Layer::new_group(inner, "I", TileGrid::new(600, 600).unwrap())))).unwrap();
        d.execute(Box::new(SetLayerGroup::new(inner, Some(g)))).unwrap();
        assert!(matches!(d.execute(Box::new(SetLayerGroup::new(g, Some(inner)))), Err(CoreError::GroupCycle)));
        assert!(matches!(d.execute(Box::new(SetLayerGroup::new(g, Some(g)))), Err(CoreError::GroupCycle)));
        d.undo().unwrap();
        d.undo().unwrap();
        assert_eq!(d.layer(top).unwrap().group, Some(g));
    }

    #[test]
    fn removing_a_group_removes_and_restores_its_whole_subtree_in_place() {
        let (mut d, bottom, top) = two_layer_doc();
        let g = LayerId(d.alloc_id());
        d.execute(Box::new(AddLayer::new(1, Layer::new_group(g, "G", TileGrid::new(600, 600).unwrap())))).unwrap();
        d.execute(Box::new(SetLayerGroup::new(top, Some(g)))).unwrap();
        let order: Vec<_> = d.layers.iter().map(|l| l.id).collect();
        d.execute(Box::new(RemoveLayer::new(g))).unwrap();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![bottom]);
        d.undo().unwrap();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), order);
        assert_eq!(d.layer(top).unwrap().group, Some(g));
    }

    #[test]
    fn selection_commands_roundtrip() {
        let mut d = doc();
        let mut m = TileGrid::new(600, 600).unwrap();
        m.put_pixel(5, 5, [255; 4]);
        d.execute(Box::new(SetSelection::new("Sélection", Some(m)))).unwrap();
        assert_eq!(crate::selection::value(d.selection.as_ref().unwrap(), 5, 5), 255);
        d.execute(Box::new(SetSelection::new("Désélectionner", None))).unwrap();
        assert!(d.selection.is_none());
        d.undo().unwrap();
        assert!(d.selection.is_some());
        d.undo().unwrap();
        assert!(d.selection.is_none());
    }

    #[test]
    fn adjustment_parameters_are_sanitized_and_undoable_and_only_for_adjustment_layers() {
        use crate::adjust::{AdjKind, Adjustment};
        let (mut d, bottom, _) = two_layer_doc();
        let id = LayerId(d.alloc_id());
        d.execute(Box::new(AddLayer::new(
            2,
            Layer::new_adjustment(id, "Expo", TileGrid::new(600, 600).unwrap(), Adjustment::new(AdjKind::Exposure)),
        )))
        .unwrap();
        let mut a = Adjustment::new(AdjKind::Exposure);
        a.values = vec![99.0, f32::NAN, 1.0];
        d.execute(Box::new(SetAdjustment::new("Exposition", id, a))).unwrap();
        assert_eq!(d.layer(id).unwrap().adjustment().unwrap().values, vec![5.0, 0.0, 1.0]);
        d.undo().unwrap();
        assert_eq!(d.layer(id).unwrap().adjustment().unwrap().values, vec![0.0, 0.0, 1.0]);
        d.redo().unwrap();
        assert!(matches!(
            d.execute(Box::new(SetAdjustment::new("x", bottom, Adjustment::new(AdjKind::Invert)))),
            Err(CoreError::NotAdjustment(_))
        ));
    }

    #[test]
    fn layer_content_changes_are_one_undoable_step_and_sanitized() {
        use crate::text::TextModel;
        let (mut d, bottom, _) = two_layer_doc();
        let mut px = TileGrid::new(600, 600).unwrap();
        px.put_pixel(3, 3, [9, 9, 9, 255]);
        let wild = TextModel { size: f32::NAN, ..TextModel::default() };
        d.execute(Box::new(SetLayerContent::new("Texte", bottom, crate::LayerKind::Text(Box::new(wild)), px))).unwrap();
        let l = d.layer(bottom).unwrap();
        assert_eq!(l.text().map(|t| t.size), Some(32.0));
        assert!(l.has_pixels() && !l.is_raster());
        assert_eq!(l.pixels.get_pixel(3, 3), [9, 9, 9, 255]);
        d.undo().unwrap();
        let l = d.layer(bottom).unwrap();
        assert!(l.is_raster() && l.pixels.get_pixel(3, 3) == [0; 4]);
        d.redo().unwrap();
        assert!(d.layer(bottom).unwrap().text().is_some());
    }

    #[test]
    fn painting_a_placed_image_turns_it_into_pixels_and_undo_brings_it_back() {
        let mut d = Document::new(DocId(1), "t", Size::new(40, 40)).unwrap();
        let id = d.layers[0].id;
        let source = TileGrid::from_rgba8(80, 80, &[7; 80 * 80 * 4]).unwrap();
        let image = crate::placed::ImageModel { pixels: source, matrix: crate::placed::IDENTITY };
        d.layers[0].kind = crate::LayerKind::Image(Box::new(image));
        let mut after = d.layers[0].pixels.clone();
        after.put_pixel(3, 3, [1, 2, 3, 255]);
        let cmd = ReplaceTiles::between("Pinceau", id, &d.layers[0].pixels, &after).unwrap();
        d.execute(Box::new(cmd)).unwrap();
        assert!(d.layers[0].is_raster());
        d.undo().unwrap();
        assert_eq!(d.layers[0].image().unwrap().pixels.width(), 80);
        d.redo().unwrap();
        assert!(d.layers[0].is_raster());
    }

    #[test]
    fn several_layers_change_in_one_step() {
        let mut d = Document::new(DocId(1), "t", Size::new(20, 20)).unwrap();
        let b = d.add_layer("B", TileGrid::new(20, 20).unwrap());
        let mut next = d.layers.clone();
        next.iter_mut().for_each(|l| l.pixels.put_pixel(1, 1, [5; 4]));
        d.execute(Box::new(SetLayers::new("Déplacer", next))).unwrap();
        assert!(d.layers.iter().all(|l| l.pixels.get_pixel(1, 1) == [5; 4]));
        d.undo().unwrap();
        assert!(d.layers.iter().all(|l| l.pixels.get_pixel(1, 1) == [0; 4]));
        let ghost = Layer::new(LayerId(999), "?", TileGrid::new(20, 20).unwrap());
        let mut ok = d.layer(b).unwrap().clone();
        ok.name = "autre".into();
        assert!(d.execute(Box::new(SetLayers::new("x", vec![ok, ghost]))).is_err());
        assert_eq!(d.layer(b).unwrap().name, "B", "rien n'est changé si un calque manque");
    }

    #[test]
    fn a_moved_mask_remembers_its_origin_until_painted() {
        let source = TileGrid::from_rgba8(30, 30, &[255; 30 * 30 * 4]).unwrap();
        let rendered = TileGrid::from_rgba8(20, 20, &[255; 20 * 20 * 4]).unwrap();
        let matrix = [[1.0, 0.0, -5.0], [0.0, 1.0, -5.0], [0.0, 0.0, 1.0]];
        let placed = std::sync::Arc::new(crate::document::PlacedMask { source, matrix, rendered: rendered.clone() });
        let mut m = Mask { pixels: rendered, enabled: true, placed: Some(placed) };
        assert_eq!((m.source().0.width(), m.source().1), (30, matrix));
        m.pixels.put_pixel(2, 2, [0; 4]);
        assert_eq!((m.source().0.width(), m.source().1), (20, crate::placed::IDENTITY));
    }
}
