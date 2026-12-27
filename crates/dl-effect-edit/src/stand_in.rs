//! What an effect finds in the place of another one: the control points the game gives that, and how long it lasts.

use std::collections::BTreeMap;

use s2_particle::ParticleFile;
use s2_particle_sim::{Effect, EffectLimits};
use serde::Serialize;

use crate::copy::{load, Branch};
use crate::ending::{end_for, ends_by, host_ends, told, End, SHORTEST};
use crate::refusal::{Refusal, Why};
use crate::session::read;
use crate::{compiled, Files};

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
    /// It goes on until it is told to end, and the old one shows nothing here that would tell when it ends.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StandIn {
    pub points: Vec<StandInPoint>,
    pub lasts: Lasts,
    /// The end it can be given where it lasts longer: when the old one is over. `None` when nothing ends it.
    pub end: Option<End>,
    /// Why no end could even be tried.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_fault: Option<Refusal>,
}

/// How the effect at `new` does in the place of the one at `old`. `sets`: points that the game's code writes there.
pub fn stand_in(new: &str, old: &str, sets: &[i64], files: &dyn Files) -> Result<StandIn, Refusal> {
    const LEAD: &str = "What the ability gives it cannot be told.";
    Branch::read(new, files, LEAD)?;
    Branch::read(old, files, LEAD)?;
    let (ours, theirs) = (load(new, files), load(old, files));
    // What the old one reads tells most. A point its file starts, or one the code writes, may be either.
    let mut there: BTreeMap<usize, Option<bool>> = sets.iter().filter_map(|p| Some((usize::try_from(*p).ok()?, None))).collect();
    if let Some(e) = &theirs {
        let starts = e.systems().first().into_iter().flat_map(|s| s.program.configurations().to_vec());
        there.extend(starts.flat_map(|c| c.drivers).map(|d| (d.point, None)));
        there.extend(e.needs().iter().filter(|n| n.is_open()).map(|n| (n.point, Some(n.is_value()))));
    }
    there.insert(0, Some(false));
    let needs = ours.as_ref().map_or(Vec::new(), |e| e.needs());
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
    let over = theirs.as_ref().and_then(host_ends);
    let goes_on = ours.as_ref().map(|e| ends_by(e, over.flatten().unwrap_or_default()).is_none());
    let lasts = match (goes_on, over) {
        (Some(true), Some(Some(_))) => Lasts::Longer,
        (Some(false), Some(None)) => Lasts::Shorter,
        (Some(true), None) => Lasts::Unknown,
        _ => Lasts::Alike,
    };
    let (end, end_fault) = match over.flatten() {
        Some(s) if lasts == Lasts::Longer => told(end_of(new, s.max(SHORTEST), files)),
        _ => (None, None),
    };
    Ok(StandIn { points, lasts, end, end_fault })
}

fn end_of(path: &str, seconds: f64, files: &dyn Files) -> Result<Option<End>, Why> {
    // Read in the current format, or no part goes in.
    let gone = || Why::detailed("Neither the game nor your mod has it.", path);
    let first = read(&files.read(path).ok_or_else(gone)?)?;
    let whole = |first: &ParticleFile| {
        let one = |n: &str| if compiled(n) == path { Some(first.clone()) } else { ParticleFile::read(&files.read(&compiled(n))?).ok() };
        Effect::load(path.trim_end_matches("_c"), one, EffectLimits::default())
    };
    end_for(&first, seconds, whole)
}
