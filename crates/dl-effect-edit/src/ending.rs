//! Giving a copy an end: found by playing it, made by the engine's own part for that.

use std::sync::{Arc, LazyLock};

use s2_particle::typed::{FloatInput, Value, ValueError};
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{ControlPoint, Effect, Options, Origin, Tables};
use serde::{Deserialize, Serialize};

use crate::op::{Op, PartData};

pub(crate) const ENDS: &str = "C_OP_StopAfterCPDuration";
/// How long an effect is played to see whether it ends, in seconds.
const PATIENCE: f32 = 20.0;
const FRAME: f32 = 1.0 / 30.0;
/// Particles moved, all frames together, before a heavy effect counts as one without an end.
const MOST_WORK: usize = 3_000_000;
pub(crate) const SHORTEST: f64 = 0.05;
const LONGEST: f64 = 600.0;

/// How a copy ends when its time is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// No more particles come, what lives plays out and the end part begins, as abilities end what lasts.
    Fade,
    /// Its particles go at once; the end part still begins.
    Clear,
    /// All of it is gone at once.
    Cut,
}

/// The end a copy is given.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct End {
    /// After its own start.
    pub seconds: f64,
    pub way: Way,
}

impl End {
    fn put(&self, file: &mut ParticleFile) -> Result<(), ValueError> {
        let last = file.system().functions(List::PreEmission).len();
        let seconds = if self.seconds.is_finite() { self.seconds.clamp(SHORTEST, LONGEST) } else { SHORTEST };
        let mut o = file.insert_function(List::PreEmission, last, ENDS)?;
        o.set("m_flDuration", &Value::FloatInput(FloatInput::literal(seconds)))?;
        o.set("m_bDestroyImmediately", &Value::Bool(self.way != Way::Fade))?;
        o.set("m_bPlayEndCap", &Value::Bool(self.way != Way::Cut))
    }

    /// The change that gives an effect this end.
    pub fn op(&self) -> Result<Op, String> {
        let mut file = ParticleFile::new().map_err(|e| e.to_string())?;
        self.put(&mut file).map_err(|e| e.to_string())?;
        let system = file.system();
        let made = system.functions(List::PreEmission);
        let part = made.first().and_then(|f| f.function()).ok_or("the part was not added")?.part();
        Ok(Op::Insert { list: List::PreEmission, index: usize::MAX, part: PartData(part.map_err(|e| e.to_string())?) })
    }
}

/// When an effect played from the start values of its file is over; `None` when it is not after `within` seconds.
pub(crate) fn ends_after(effect: &Effect, within: f32) -> Option<f32> {
    played(effect, within).0
}

/// The same, and whether it showed anything until then.
fn played(effect: &Effect, within: f32) -> (Option<f32>, bool) {
    static TABLES: LazyLock<Arc<Tables>> = LazyLock::new(|| Arc::new(Tables::substitute()));
    let Ok(mut sim) = effect.play(TABLES.clone(), Options::default()) else { return (None, false) };
    let here = ControlPoint::at([0.0; 3]);
    for p in effect.start(None).points.iter().filter(|p| p.origin != Origin::Unknown) {
        sim.set_point(p.point, p.at(&here));
    }
    let (mut time, mut work, mut shown) = (0.0, 0, false);
    while time < within && work < MOST_WORK {
        sim.step(FRAME);
        time += FRAME;
        let systems = sim.systems();
        shown = shown || systems.iter().any(|s| s.count() > 0 && s.program().renderers().next().is_some());
        if sim.is_finished() {
            return (Some(time), shown);
        }
        work += systems.iter().map(|s| s.count()).sum::<usize>();
    }
    (None, shown)
}

/// When an effect is over by itself, `Some(None)` for never. `None` when it shows nothing here, which tells nothing.
pub(crate) fn host_ends(host: &Effect) -> Option<Option<f64>> {
    let (over, shown) = played(host, PATIENCE);
    shown.then(|| over.map(rounded))
}

/// When a copy is over; `None` when it still plays so long after `host` seconds that it is not meant to end.
pub(crate) fn ends_by(copy: &Effect, host: f64) -> Option<f64> {
    ends_after(copy, host as f32 + PATIENCE).map(rounded)
}

fn rounded(seconds: f32) -> f64 {
    (f64::from(seconds) * 100.0).round() / 100.0
}

/// The gentlest way that ends a copy; `load` reads it as a whole with its first file changed.
pub(crate) fn way(first: &ParticleFile, seconds: f64, load: impl Fn(&ParticleFile) -> Option<Effect>) -> Option<Way> {
    [Way::Fade, Way::Clear, Way::Cut].into_iter().find(|way| {
        let mut file = first.clone();
        End { seconds, way: *way }.put(&mut file).is_ok() && load(&file).is_some_and(|e| ends_after(&e, seconds as f32 + PATIENCE).is_some())
    })
}
