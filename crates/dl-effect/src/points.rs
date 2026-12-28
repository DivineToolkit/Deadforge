//! The control points an effect needs from outside, by the toolkit's report, and where the preview begins them.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use s2_kv3::NodeRef;
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{FunctionReport, PointKind, Reason, State};

use crate::body::Body;
use crate::driving::Use;
use crate::info::{Code, Origin, PointUse};
use crate::sim::{Program, Start};

/// Whose points are those the system itself names.
const SYSTEM: &str = "CParticleSystemDefinition";

/// Two metres: where a target may stand when nothing says where it is.
const AHEAD: f32 = 78.74;

/// Which parts of points are meant, by point: a bit for each number of its place, for the way it is turned, and for what
/// it carries.
pub(crate) type Parts = BTreeMap<i64, u8>;
const PLACE: u8 = 0b111;
const TURN: u8 = 0b1000;
const CARRIED: u8 = 0b1_0000;
/// A model that the effect draws itself.
const DRAWN: u8 = 0b10_0000;
/// Stored points, which no hero has.
const SNAPSHOT: u8 = 0b100_0000;

/// What a use reads or sets of a point.
pub(crate) fn part(component: Option<usize>, kind: PointKind, sets: bool) -> u8 {
    match (component, kind) {
        (Some(c), _) => 1 << c.min(2),
        (None, PointKind::Model) if sets => PLACE | TURN | CARRIED | DRAWN | SNAPSHOT,
        (None, PointKind::Model) => CARRIED,
        // Whoever sets one gives what is asked of a model there too.
        (None, PointKind::Snapshot) if sets => CARRIED | SNAPSHOT,
        (None, PointKind::Snapshot) => SNAPSHOT,
        (None, PointKind::Orientation) => TURN,
        (None, PointKind::Placement) if sets => PLACE | TURN,
        _ => PLACE,
    }
}

pub(crate) fn add_parts(to: &mut Parts, more: impl IntoIterator<Item = (i64, u8)>) {
    more.into_iter().for_each(|(p, parts)| *to.entry(p).or_default() |= parts);
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Points {
    pub reads: BTreeMap<i64, PointUse>,
    needs: Parts,
    /// What it sets of points itself.
    pub places: Parts,
}

impl Points {
    /// The points it needs from outside.
    pub fn needed(&self) -> Vec<PointUse> {
        self.beyond(&self.places)
    }

    /// The points of which it reads a part that nobody has set, with those parts.
    pub fn beyond(&self, set: &Parts) -> Vec<PointUse> {
        let left = |p: &i64| self.needs.get(p).copied().unwrap_or(0) & !set.get(p).copied().unwrap_or(0);
        self.reads.values().map(|p| PointUse { needs: left(&p.point), ..p.clone() }).filter(|p| p.needs != 0).collect()
    }

    /// Puts the points it reads where a file says.
    pub fn begin(mut self, starts: &[Start], from: Origin) -> Points {
        for s in starts.iter().filter(|s| s.filed) {
            if let Some(p) = self.reads.get_mut(&(s.point as i64)) {
                p.from = from;
                (p.start, p.hint) = if from == Origin::File { (s.at(), None) } else { ([0.0; 3], Some(s.at())) };
                p.attach = s.attach.clone().filter(|_| from == Origin::File);
                p.follows = s.follows && p.attach.is_some();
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
        if p.from == Origin::Open && (new.from != Origin::Open || new.is_place && !p.is_place) {
            (p.start, p.from, p.hint) = (new.start, new.from, new.hint);
        }
        (p.is_place, p.is_value) = (p.is_place || new.is_place, p.is_value || new.is_value);
        p.needs |= new.needs;
        for c in new.classes {
            if !p.classes.contains(&c) {
                p.classes.push(c);
            }
        }
    }

    fn add(&mut self, point: i64, is_place: bool, hint: [f32; 3], class: &str) {
        // Point 0 is where the effect stands.
        if !(1..64).contains(&point) {
            return;
        }
        let new = || PointUse {
            point,
            is_place,
            is_value: !is_place,
            classes: Vec::new(),
            start: [0.0; 3],
            from: Origin::Open,
            filed: None,
            code: None,
            hint: Some(hint),
            attach: None,
            follows: false,
            needs: 0,
        };
        let p = self.reads.entry(point).or_insert_with(new);
        if is_place && !p.is_place {
            p.hint = Some(hint);
        }
        p.is_place |= is_place;
        p.is_value |= !is_place;
        if !p.classes.iter().any(|c| c == class) {
            p.classes.push(class.to_owned());
        }
    }
}

/// Classes that look at point 0 while particles live, so that the effect looks otherwise when it moves.
pub(crate) fn followers(program: &Program) -> Vec<String> {
    let functions = || program.report().functions.iter().filter(runs);
    let of = |f: &FunctionReport, l: List| f.path.to_string().starts_with(&format!("{}[", l.key()));
    let lasts = functions().any(|f| of(f, List::Emitters) && f.class != "C_OP_InstantaneousEmitter");
    let later = |f: &&FunctionReport| match () {
        () if of(f, List::Emitters) => false,
        () if of(f, List::Initializers) => lasts || f.class == "C_INIT_InheritVelocity",
        () => true,
    };
    let reads = |f: &&FunctionReport| f.points.iter().any(|u| u.point == 0 && u.reads && !u.of_children);
    let mut out: Vec<String> = Vec::new();
    for f in functions().filter(reads).filter(later) {
        if !out.contains(&f.class) {
            out.push(f.class.clone());
        }
    }
    out
}

/// What keeps particles where the hero is.
const HOLDS: [&str; 16] = [
    "C_OP_PositionLock",
    "C_OP_LockToBone",
    "C_OP_LockPoints",
    "C_OP_LockToPointList",
    "C_OP_LockToSavedSequentialPath",
    "C_OP_LockToSavedSequentialPathV2",
    "C_OP_MaintainSequentialPath",
    "C_OP_ConstrainDistanceToPath",
    "C_OP_InheritFromParentParticlesV2",
    "C_OP_MovementRigidAttachToCP",
    "C_OP_MovementSkinnedPositionFromCPSnapshot",
    "C_OP_MovementMoveAlongSkinnedCPSnapshot",
    "C_OP_PinParticleToCP",
    "C_OP_SetToCP",
    "C_OP_SnapshotRigidSkinToBones",
    "C_OP_SnapshotSkinToBones",
];
/// These write a place when they say no other field, or this one.
const WRITES: [&str; 2] = ["C_OP_SetVec", "C_OP_SetVectorAttributeToVectorExpression"];

/// The points at which it goes on making particles that then stay behind; none when something holds them.
pub(crate) fn leaves(file: &ParticleFile, program: &Program) -> Vec<i64> {
    let functions = || program.report().functions.iter().filter(runs);
    let of = |f: &FunctionReport, l: List| f.path.to_string().starts_with(&format!("{}[", l.key()));
    let number = |f: &FunctionReport, key: &str| file.document().get(&f.path).and_then(|n| member(n, key)?.as_f64());
    let holds = |f: &FunctionReport| match f.class.as_str() {
        // It lets go of them early.
        "C_OP_PositionLock" => [("m_flStartTime_min", 1.0), ("m_flEndTime_min", 0.5)].iter().any(|(key, most)| number(f, key).unwrap_or(1.0) >= *most),
        c if WRITES.contains(&c) => number(f, "m_nOutputField") == Some(0.0),
        c => HOLDS.contains(&c),
    };
    let goes_on = functions().any(|f| of(f, List::Emitters) && f.class != "C_OP_InstantaneousEmitter");
    if !goes_on || !functions().any(|f| of(f, List::Renderers)) || functions().any(holds) {
        return Vec::new();
    }
    let begin = functions().filter(|f| of(f, List::Initializers)).flat_map(|f| &f.points);
    begin.filter(|u| u.reads && !u.of_children).map(|u| u.point as i64).collect()
}

/// The points whose hero its running functions look at. `set` are those that something in the effect sets.
pub(crate) fn heroes<'a>(program: &'a Program, set: &'a Parts) -> impl Iterator<Item = usize> + 'a {
    let uses = program.report().functions.iter().filter(runs).flat_map(|f| &f.points);
    let drawn = |p: usize| set.get(&(p as i64)).is_some_and(|s| s & DRAWN != 0);
    uses.filter(move |u| u.reads && !u.of_children && u.kind == PointKind::Model && !drawn(u.point)).map(|u| u.point)
}

pub(crate) fn runs(f: &&FunctionReport) -> bool {
    !f.disabled && f.state != State::Missing(Reason::Dropped)
}

/// Point 0, where the effect stands. `classes` are its [`followers`].
pub(crate) fn stand(starts: &[Start], classes: Vec<String>) -> PointUse {
    let start = starts.iter().find(|s| s.point == 0);
    PointUse {
        point: 0,
        is_place: true,
        is_value: false,
        classes,
        start: start.map_or([0.0; 3], Start::at),
        from: if start.is_some_and(|s| s.filed) { Origin::File } else { Origin::Open },
        filed: None,
        code: None,
        hint: None,
        attach: start.and_then(|s| s.attach.clone()),
        follows: start.is_some_and(|s| s.follows),
        needs: 0,
    }
}

/// Puts the points where the code of an ability does.
pub(crate) fn drive<'a>(points: impl Iterator<Item = &'a mut PointUse>, begins: &mut Vec<Start>, by: &Use, on: Option<&Body>) {
    for p in points {
        let Some(set) = by.sets.iter().find(|s| s.point == p.point) else {
            if by.whole && p.point > 0 && matches!(p.from, Origin::Open | Origin::Child) {
                (p.start, p.from, p.code) =
                    ([0.0; 3], Origin::Code, Some(Code { what: String::new(), sure: by.like.is_none(), known: true, enough: true, chosen: false }));
            }
            continue;
        };
        let filed = p.from == Origin::File;
        // The habit of a kind does not count over what the file says of a hero.
        if filed && p.point > 0 && !set.written && (!set.over || p.attach.is_some()) {
            continue;
        }
        let known = set.at.iter().all(Option::is_some);
        // Which way it is turned is not told by numbers.
        let by_numbers = p.needs & PLACE != 0 && p.needs & (TURN | CARRIED | SNAPSHOT) == 0;
        let is_turned = p.needs & TURN != 0 && set.loose;
        let enough =
            known && !is_turned && p.needs & SNAPSHOT == 0 || by_numbers && set.at.iter().enumerate().all(|(i, n)| p.needs & 1 << i == 0 || n.is_some());
        p.code = Some(Code { what: set.what.clone(), sure: set.sure, known, enough, chosen: set.chosen });
        if set.at.iter().all(Option::is_none) {
            continue;
        }
        let start = usize::try_from(p.point).map(|n| match &set.on {
            Some(name) => Start::attached(n, name, on),
            None => Start::new(n, [0, 1, 2].map(|i| set.at[i].unwrap_or(p.start[i]))),
        });
        let Ok(start) = start else { continue };
        p.filed = filed.then_some(p.start).filter(|f| *f != start.at());
        (p.start, p.from, p.hint, p.attach, p.follows) = (start.at(), Origin::Code, None, start.attach.clone(), start.follows);
        begins.retain(|s| s.point as i64 != p.point);
        begins.push(start);
    }
}

/// What `file`, from which `program` was built, reads and places. What it places for its children only is not looked at.
pub(crate) fn of(file: &ParticleFile, program: &Program) -> Points {
    let mut out = Points::default();
    let report = program.report();
    let own = report.points.iter().map(|p| (SYSTEM, None, p));
    let parts = report.functions.iter().filter(runs).flat_map(|f| f.points.iter().map(move |p| (f.class.as_str(), Some(f), p)));
    for (class, f, u) in own.chain(parts).filter(|(.., u)| !u.of_children) {
        let point = u.point as i64;
        if u.reads {
            let is_place = u.kind.is_place() || matches!(u.kind, PointKind::Model | PointKind::Snapshot);
            let hint = match u.kind {
                _ if is_place => ahead(point),
                PointKind::Value => [f.map_or(1.0, |f| value(&u.field, file.document().get(&f.path))); 3],
                kind => kind.usual(),
            };
            out.add(point, is_place, hint, class);
            add_parts(&mut out.needs, [(point, part(u.component, u.kind, false))]);
        } else if u.sets && !f.is_some_and(|f| matches!(f.state, State::Missing(_))) {
            add_parts(&mut out.places, [(point, part(u.component, u.kind, true))]);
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
