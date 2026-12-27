//! What the stored points of a snapshot are, for choosing one. New ones cannot be written.

use s2_particle::snapshot::{Column, Snapshot};
use serde::Serialize;

const POSITION: u8 = 0;
const MOST_DOTS: usize = 160;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shape {
    /// The name effects use.
    pub file: String,
    pub points: usize,
    /// The attributes it holds, as the file calls them.
    pub holds: Vec<String>,
    /// How far the points lie apart along each axis.
    pub size: [f32; 3],
    /// Some of the points, seen from where they spread the most: right and down, 0 to 1.
    pub dots: Vec<[f32; 2]>,
}

fn hundredth(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// `None` for a file that the game would not read either.
pub fn shape(path: &str, bytes: &[u8]) -> Option<Shape> {
    let s = Snapshot::read(bytes).ok()?;
    let places: &[[f32; 3]] = match s.column(POSITION) {
        Some(Column::Vector(v)) => v,
        _ => &[],
    };
    let places: Vec<[f32; 3]> = places.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    let end = |a: usize, pick: fn(f32, f32) -> f32| places.iter().map(|p| p[a]).reduce(pick).unwrap_or(0.0);
    let low = [0, 1, 2].map(|a| end(a, f32::min));
    let size = [0, 1, 2].map(|a| end(a, f32::max) - low[a]);
    // Along the thinnest axis; up stays up unless the points lie flat.
    let (across, up) = match (0..3).min_by(|a, b| size[*a].total_cmp(&size[*b])) {
        Some(2) => (1, 0),
        Some(1) => (0, 2),
        _ => (1, 2),
    };
    let most = size[across].max(size[up]).max(f32::MIN_POSITIVE);
    let at = |p: &[f32; 3], a: usize| (p[a] - low[a] - size[a] / 2.0) / most;
    let step = places.len().div_ceil(MOST_DOTS).max(1);
    let dots = places.iter().step_by(step).map(|p| [hundredth(0.5 - at(p, across)), hundredth(0.5 - at(p, up))]).collect();
    Some(Shape {
        file: path.trim_end_matches("_c").to_owned(),
        points: s.count(),
        holds: s.attributes().iter().map(|a| a.name.to_lowercase()).collect(),
        size,
        dots,
    })
}
