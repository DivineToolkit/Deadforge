//! What an effect finds in the place of another one: the control points the game gives that, and how long it lasts.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::copy::{load, Branch};
use crate::refusal::Refusal;
use crate::Files;

/// What the game puts at a point, as far as the old effect and the game's data say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GivenAs {
    /// What the new effect reads there.
    Fits,
    /// Numbers where it reads a place, or a place where it reads numbers.
    Other,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StandInPoint {
    pub point: usize,
    /// Read for numbers, such as a radius or a color, not as a place.
    pub is_value: bool,
    pub given: GivenAs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lasts {
    Alike,
    /// It goes on until it is told to end, and the old one ends by itself.
    Longer,
    /// It ends by itself, and the old one goes on until it is told to.
    Shorter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StandIn {
    pub points: Vec<StandInPoint>,
    pub lasts: Lasts,
}

/// How the effect at `new` does in the place of the one at `old`. `sets`: points that the game's code writes there.
pub fn stand_in(new: &str, old: &str, sets: &[i64], files: &dyn Files) -> Result<StandIn, Refusal> {
    const LEAD: &str = "What the ability gives it cannot be told.";
    let (ours, theirs) = (Branch::read(new, files, LEAD)?, Branch::read(old, files, LEAD)?);
    // What the old one reads tells most. A point its file starts, or one the code writes, may be either.
    let mut there: BTreeMap<usize, Option<bool>> = sets.iter().filter_map(|p| Some((usize::try_from(*p).ok()?, None))).collect();
    if let Some(e) = load(old, files) {
        let starts = e.systems().first().into_iter().flat_map(|s| s.program.configurations().to_vec());
        there.extend(starts.flat_map(|c| c.drivers).map(|d| (d.point, None)));
        there.extend(e.needs().iter().filter(|n| n.is_open()).map(|n| (n.point, Some(n.is_value()))));
    }
    there.insert(0, Some(false));
    let needs = load(new, files).map_or(Vec::new(), |e| e.needs());
    let point = |n: &s2_particle_sim::Need| {
        let given = match there.get(&n.point) {
            None => GivenAs::Nothing,
            Some(v) if v.is_none_or(|v| v == n.is_value()) => GivenAs::Fits,
            Some(_) => GivenAs::Other,
        };
        StandInPoint { point: n.point, is_value: n.is_value(), given }
    };
    let mut points: Vec<StandInPoint> = needs.iter().filter(|n| n.is_open() && (n.point != 0 || n.is_value())).map(point).collect();
    points.sort_by_key(|p| p.point);
    let lasts = match (ours.is_endless(), theirs.is_endless()) {
        (true, false) => Lasts::Longer,
        (false, true) => Lasts::Shorter,
        _ => Lasts::Alike,
    };
    Ok(StandIn { points, lasts })
}
