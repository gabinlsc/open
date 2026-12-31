//! Cœur d'OpenPics : tout ce qui décrit un document et son édition, sans GPU ni fichier.
//!
//! Cette séparation permet de tester l'historique, les tuiles et la vue de façon
//! déterministe, et d'éviter qu'une dépendance lourde (wgpu, codecs) n'entre ici.

pub mod adjust;
pub mod blend;
pub mod commands;
pub mod composite;
pub mod document;
pub mod error;
pub mod geom;
pub mod history;
pub mod mip;
pub mod placed;
pub mod selection;
pub mod shortcuts;
pub mod snap;
pub mod styles;
pub mod text;
pub mod tile;
pub mod vector;
pub mod view;

pub use blend::BlendMode;
pub use document::{
    Artboard, Axis, DocId, Document, Guide, Layer, LayerId, LayerKind, LayerProps, Locks, Mask, PlacedMask,
};
pub use error::CoreError;
pub use geom::{IRect, Size, Vec2};
pub use styles::LayerStyle;
pub use tile::{TILE_SIZE, Tile, TileGrid, TileKey};
pub use view::{EditOverlay, ViewSettings, Viewport};
