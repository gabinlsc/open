//! Image posée : un calque qui garde sa source intacte et la matrice qui la place dans le document. On peut la
//! réduire, la tourner ou la sortir du cadre puis revenir en arrière sans jamais perdre de pixels.

use crate::tile::TileGrid;

/// Matrice affine source → document, ligne par ligne (la dernière vaut toujours `0 0 1`).
pub type Affine = [[f64; 3]; 3];

pub const IDENTITY: Affine = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[derive(Debug, Clone, PartialEq)]
pub struct ImageModel {
    pub pixels: TileGrid,
    pub matrix: Affine,
}

impl ImageModel {
    /// Une matrice illisible, non affine ou plate redevient l'identité : un fichier trafiqué ne fait pas échouer le rendu.
    pub fn sanitized(&self) -> ImageModel {
        let m = &self.matrix;
        let finite = m.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e9);
        let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        let ok = finite && det.abs() > 1e-9;
        let matrix = if ok { [m[0], m[1], [0.0, 0.0, 1.0]] } else { IDENTITY };
        ImageModel { pixels: self.pixels.clone(), matrix }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_matrices_fall_back_to_identity() {
        let px = TileGrid::new(4, 4).unwrap();
        let of = |matrix| ImageModel { pixels: px.clone(), matrix }.sanitized().matrix;
        assert_eq!(of([[f64::NAN, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]), IDENTITY);
        assert_eq!(of([[0.0; 3]; 3]), IDENTITY);
        let good = [[2.0, 0.5, 3.0], [0.0, 2.0, -7.0], [0.3, 0.3, 9.0]];
        assert_eq!(of(good), [good[0], good[1], [0.0, 0.0, 1.0]], "la dernière ligne est toujours 0 0 1");
    }
}
