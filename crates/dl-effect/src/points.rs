//! The control points an effect needs from outside, by the toolkit's report, and where the preview begins them.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use s2_kv3::NodeRef;
use s2_particle::ParticleFile;
use s2_particle_sim::{FunctionReport, PointKind, Reason, State};

use crate::info::{Origin, PointUse};
use crate::sim::Program;
use crate::starts::Start;

/// Whose points are those the system itself names.
const SYSTEM: &str = "CParticleSystemDefinition";

/// Two metres: where a target stands when nothing says where it is.
const AHEAD: f32 = 78.74;

#[derive(Debug, Clone, Default)]
pub(crate) struct Points {
    pub reads: BTreeMap<i64, PointUse>,
    /// Points it puts somewhere itself.
    pub places: BTreeSet<i64>,
}

impl Points {
    /// The points it needs from outside.
    pub fn needed(&self) -> Vec<PointUse> {
        self.reads.values().filter(|p| !self.places.contains(&p.point)).cloned().collect()
    }

    /// Puts the points it reads where a file says.
    pub fn begin(mut self, starts: &[Start], from: Origin) -> Points {
        for s in starts {
            if let Some(p) = self.reads.get_mut(&(s.point as i64)) {
                (p.start, p.from) = (s.at, from);
                p.attach = s.attach.clone().filter(|_| from == Origin::File);
            }
        }
        self
    }

    /// Adds what another system reads.
    pub fn merge(&mut self, new: PointUse) {
        let p = match self.reads.entry(new.point) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                e.insert(new);
                return;
            }
        };
        if p.from == Origin::Guess && (new.from != Origin::Guess || new.is_place && !p.is_place) {
            (p.start, p.from) = (new.start, new.from);
        }
        (p.is_place, p.is_value) = (p.is_place || new.is_place, p.is_value || new.is_value);
        for c in new.classes {
            if !p.classes.contains(&c) {
                p.classes.push(c);
            }
        }
    }

    fn add(&mut self, point: i64, is_place: bool, start: [f32; 3], class: &str) {
        // Point 0 is where the effect stands.
        if !(1..64).contains(&point) {
            return;
        }
        let new = || PointUse { point, is_place, is_value: !is_place, classes: Vec::new(), start, from: Origin::Guess, attach: None };
        let p = self.reads.entry(point).or_insert_with(new);
        if is_place && !p.is_place {
            p.start = start;
        }
        p.is_place |= is_place;
        p.is_value |= !is_place;
        if !p.classes.iter().any(|c| c == class) {
            p.classes.push(class.to_owned());
        }
    }
}

/// Point 0, where the effect stands.
pub(crate) fn stand(starts: &[Start]) -> PointUse {
    let start = starts.iter().find(|s| s.point == 0);
    PointUse {
        point: 0,
        is_place: true,
        is_value: false,
        classes: Vec::new(),
        start: start.map_or([0.0; 3], |s| s.at),
        from: if start.is_some() { Origin::File } else { Origin::Guess },
        attach: start.and_then(|s| s.attach.clone()),
    }
}

/// What `file`, from which `program` was built, reads and places. What it places for its children only is not looked at, so
/// a child then still asks for it.
pub(crate) fn of(file: &ParticleFile, program: &Program) -> Points {
    let mut out = Points::default();
    let report = program.report();
    let runs = |f: &&FunctionReport| !f.disabled && f.state != State::Missing(Reason::Dropped);
    let own = report.points.iter().map(|p| (SYSTEM, None, p));
    let parts = report.functions.iter().filter(runs).flat_map(|f| f.points.iter().map(move |p| (f.class.as_str(), Some(f), p)));
    for (class, f, u) in own.chain(parts).filter(|(.., u)| !u.of_children) {
        let point = u.point as i64;
        if u.reads {
            let is_place = u.kind.is_place() || matches!(u.kind, PointKind::Model | PointKind::Snapshot);
            let start = match u.kind {
                _ if is_place => ahead(point),
                PointKind::Value => [f.map_or(1.0, |f| value(&u.field, file.document().get(&f.path))); 3],
                kind => kind.usual(),
            };
            out.add(point, is_place, start, class);
        } else if u.sets && !f.is_some_and(|f| matches!(f.state, State::Missing(_))) {
            out.places.insert(point);
        }
    }
    out
}

fn member<'a>(n: NodeRef<'a>, key: &str) -> Option<NodeRef<'a>> {
    n.members().find(|(k, _)| *k == key).map(|(_, n)| n)
}

fn ahead(point: i64) -> [f32; 3] {
    [AHEAD, (point - 1) as f32 * 20.0, 0.0]
}

/// A number that shows something: the upper end of what the input maps from, else 100 for a radius and 1 for the rest.
fn value(field: &str, function: Option<NodeRef<'_>>) -> f32 {
    let input = function.and_then(|f| field.split('.').try_fold(f, member));
    let maps = input.and_then(|i| member(i, "m_nMapType")?.as_str().map(|m| m.contains("REMAP"))).unwrap_or(false);
    let top = input.and_then(|i| member(i, "m_flInput1")?.as_f64()).filter(|v| maps && *v != 0.0);
    top.map_or(if field.contains("Radius") { 100.0 } else { 1.0 }, |v| v as f32)
}
