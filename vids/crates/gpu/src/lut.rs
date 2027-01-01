//! Tables de couleurs `.cube`, et courbes.

use std::path::Path;

use crate::GpuError;

#[derive(Debug, Clone, PartialEq)]
pub struct Cube {
    pub size: u32,
    pub low: [f32; 3],
    pub high: [f32; 3],
    /// Rouge d'abord, puis vert, puis bleu.
    pub rgb: Vec<[f32; 3]>,
}

pub fn read(path: &Path) -> Result<Cube, GpuError> {
    // Un cube de 129 points pèse moins de 100 Mo : au-delà, ce n'est pas une LUT.
    let len = std::fs::metadata(path).map_err(|_| GpuError::Lut("ce fichier LUT est introuvable"))?.len();
    if len > 100 << 20 {
        return Err(GpuError::Lut("ce fichier LUT est trop gros"));
    }
    let bytes = std::fs::read(path).map_err(|_| GpuError::Lut("ce fichier LUT est illisible"))?;
    parse(&String::from_utf8_lossy(&bytes))
}

pub fn parse(text: &str) -> Result<Cube, GpuError> {
    let bad = GpuError::Lut("ce fichier n'est pas une LUT .cube valide");
    let (mut size, mut flat, mut low, mut high) = (0u32, 0u32, [0f32; 3], [1f32; 3]);
    let mut rgb = vec![];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let Some(first) = words.next() else { continue };
        let numbers = |w: std::str::SplitWhitespace<'_>| -> Option<[f32; 3]> {
            let v: Vec<f32> = w.map_while(|x| x.parse().ok()).filter(|x: &f32| x.is_finite()).collect();
            v.try_into().ok()
        };
        match first {
            "LUT_3D_SIZE" => size = words.next().and_then(|w| w.parse().ok()).unwrap_or(0),
            "LUT_1D_SIZE" => flat = words.next().and_then(|w| w.parse().ok()).unwrap_or(0),
            "DOMAIN_MIN" => low = numbers(words).unwrap_or(low),
            "DOMAIN_MAX" => high = numbers(words).unwrap_or(high),
            _ if first.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') => {
                match numbers(line.split_whitespace()) {
                    Some(v) => rgb.push(v),
                    None => return Err(bad),
                }
            }
            _ => {}
        }
    }
    if flat >= 2 && rgb.len() == flat as usize {
        // Table à une dimension : on en fait un cube, assez fin pour qu'on ne voie pas la différence.
        const N: u32 = 65;
        let at = |x: u32, ch: usize| {
            let p = x as f32 / (N - 1) as f32 * (flat - 1) as f32;
            let (i, f) = (p as usize, p.fract());
            let v = |i: usize| rgb.get(i.min(flat as usize - 1)).and_then(|c| c.get(ch)).copied().unwrap_or(0.0);
            v(i) + (v(i + 1) - v(i)) * f
        };
        let mut out = Vec::with_capacity((N * N * N) as usize);
        for b in 0..N {
            for g in 0..N {
                for r in 0..N {
                    out.push([at(r, 0), at(g, 1), at(b, 2)]);
                }
            }
        }
        return Ok(Cube { size: N, low, high, rgb: out });
    }
    if !(2..=256).contains(&size) || rgb.len() != (size as usize).pow(3) {
        return Err(bad);
    }
    Ok(Cube { size, low, high, rgb })
}

/// Points d'une courbe, écrits `[[x, y], …]`. Vide : la diagonale.
fn points(json: Option<&String>) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = json.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    v.retain(|p| p.0.is_finite() && p.1.is_finite());
    v.iter_mut().for_each(|p| *p = (p.0.clamp(0.0, 1.0), p.1.clamp(0.0, 1.0)));
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.dedup_by(|a, b| a.0 - b.0 < 1e-4);
    if v.len() < 2 { vec![(0.0, 0.0), (1.0, 1.0)] } else { v }
}

/// Courbe lisse qui ne dépasse jamais ses points (Fritsch-Carlson).
pub fn curve(json: Option<&String>) -> impl Fn(f64) -> f64 + use<> {
    let p = points(json);
    let slope: Vec<f64> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
    let tangent: Vec<f64> = (0..p.len())
        .map(|i| match (i.checked_sub(1).and_then(|j| slope.get(j)), slope.get(i)) {
            (Some(&a), Some(&b)) if a * b > 0.0 => 2.0 * a * b / (a + b),
            (Some(_), Some(_)) => 0.0,
            (Some(&a), None) => a,
            (None, Some(&b)) => b,
            _ => 1.0,
        })
        .collect();
    move |x| {
        let i = p.partition_point(|q| q.0 <= x);
        let (Some(a), Some(b)) = (i.checked_sub(1).and_then(|j| p.get(j)), p.get(i)) else {
            return if i == 0 { p.first() } else { p.last() }.map_or(x, |q| q.1);
        };
        let h = b.0 - a.0;
        let t = (x - a.0) / h;
        let (m0, m1) = (tangent.get(i - 1).copied().unwrap_or(1.0) * h, tangent.get(i).copied().unwrap_or(1.0) * h);
        let (t2, t3) = (t * t, t * t * t);
        a.1 * (2.0 * t3 - 3.0 * t2 + 1.0) + m0 * (t3 - 2.0 * t2 + t) + b.1 * (3.0 * t2 - 2.0 * t3) + m1 * (t3 - t2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubes_are_read_and_checked() {
        let c = parse("TITLE \"x\"\nLUT_3D_SIZE 2\n# note\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n")
            .unwrap();
        assert_eq!((c.size, c.rgb[1]), (2, [1.0, 0.0, 0.0]));
        assert!(parse("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(parse("LUT_3D_SIZE 99999\n0 0 0\n").is_err());
        assert!(parse("n'importe quoi").is_err());
        let c = parse("LUT_1D_SIZE 3\n0 0 0\n0.25 0.5 0.5\n1 1 1\n").unwrap();
        assert_eq!(c.rgb[32], [0.25, 0.0, 0.0]);
    }

    #[test]
    fn curves_pass_through_their_points() {
        let straight = curve(None);
        assert!((0..=10).all(|i| (straight(f64::from(i) / 10.0) - f64::from(i) / 10.0).abs() < 1e-9));
        let s = curve(Some(&"[[0,0],[0.25,0.1],[0.75,0.9],[1,1]]".to_string()));
        assert!((s(0.25) - 0.1).abs() < 1e-9 && (s(0.75) - 0.9).abs() < 1e-9);
        let v: Vec<f64> = (0..=100).map(|i| s(f64::from(i) / 100.0)).collect();
        assert!(v.windows(2).all(|w| w[1] >= w[0]) && v.iter().all(|x| (0.0..=1.0).contains(x)));
        assert!(curve(Some(&"[[1,".to_string()))(0.5) == 0.5);
    }
}
