//! Fixed starting places: one for each new particle, by its number.

use s2_particle::typed::{ObjectRef, Value};
use s2_particle::List;
use serde::{Deserialize, Serialize};

use crate::field::{Choice, Curve, Field, FloatIn, Key, Map, Source, VecIn};
use crate::op::{is_on, At, On, Op, PartData, Step};
use crate::parts::blank;
use crate::refusal::{Refusal, Why};
use crate::Session;

const LIST: List = List::Initializers;
/// Puts all of them on the control point, for the offset to start from.
const BASE: &str = "C_INIT_CreateWithinSphereTransform";
const OFFSET: &str = "C_INIT_PositionOffset";
const ENDS: [&str; 2] = ["m_OffsetMin", "m_OffsetMax"];
const POINT: &str = "m_TransformInput";
const CLAMPED: &str = "PF_INPUT_MODE_CLAMPED";
const LOOPED: &str = "PF_INPUT_MODE_LOOPED";
const LINEAR: &str = "CURVE_TANGENT_LINEAR";
const POSITION: i64 = 0;
/// Curves of the game itself have up to 31 keys.
pub const MOST_PLACES: usize = 30;

/// Classes that place new particles and do not name the attribute they write.
const PLACERS: [&str; 23] = [
    "C_INIT_ChaoticAttractor",
    "C_INIT_CreateAlongPath",
    "C_INIT_CreateFromCPs",
    "C_INIT_CreateFromParentParticles",
    "C_INIT_CreateFromPlaneCache",
    "C_INIT_CreateInEpitrochoid",
    "C_INIT_CreateOnGrid",
    "C_INIT_CreateOnModel",
    "C_INIT_CreateOnModelAtHeight",
    "C_INIT_CreatePhyllotaxis",
    "C_INIT_CreateSequentialPath",
    "C_INIT_CreateSequentialPathV2",
    "C_INIT_CreateSpiralSphere",
    "C_INIT_CreateWithinBox",
    "C_INIT_CreateWithinCone",
    "C_INIT_InitFromVectorFieldSnapshot",
    "C_INIT_InitSkinnedPositionFromCPSnapshot",
    "C_INIT_MoveBetweenPoints",
    "C_INIT_NormalOffset",
    OFFSET,
    "C_INIT_PositionOffsetToCP",
    "C_INIT_PositionWarp",
    "C_INIT_RingWave",
];
/// Classes that later put particles somewhere of their own.
const MOVERS: [&str; 9] = [
    "C_OP_LockPoints",
    "C_OP_LockToPointList",
    "C_OP_LockToSavedSequentialPath",
    "C_OP_LockToSavedSequentialPathV2",
    "C_OP_MaintainSequentialPath",
    "C_OP_MovementMoveAlongSkinnedCPSnapshot",
    "C_OP_MovementPlaceOnGround",
    "C_OP_MovementSkinnedPositionFromCPSnapshot",
    "C_OP_MoveToHitbox",
];
/// Fields of the placers that also set particles going.
const SPEEDS: [&str; 15] = [
    "m_fSpeedMin",
    "m_fSpeedMax",
    "m_LocalCoordinateSystemSpeedMin",
    "m_LocalCoordinateSystemSpeedMax",
    "m_flInitialSpeedMin",
    "m_flInitialSpeedMax",
    "m_flSpeed",
    "m_flSpeedMin",
    "m_flSpeedMax",
    "m_flVelocityScale",
    "m_flBoneVelocity",
    "m_flBoneVelocityMax",
    "m_flHitboxVelocityScale",
    "m_flMinNormalVelocity",
    "m_flMaxNormalVelocity",
];
/// Fields that name the attribute a part writes.
pub(crate) const WRITES: [&str; 4] = ["m_nFieldOutput", "m_nOutputField", "m_nAttributeToWrite", "m_nAttribute"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Places {
    /// Forward, left and up from the control point.
    pub at: Vec<[f64; 3]>,
    pub point: i64,
    /// Particles after the last place start over at the first; else they all get the last one.
    pub again: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlacesView {
    pub fixed: Option<Places>,
    /// The control point the particles start at now.
    pub point: i64,
    /// Other parts that place new particles, by position: fixed places turn them off.
    pub others: Vec<usize>,
    /// Operators that move the particles off their places later, by position.
    pub movers: Vec<usize>,
    /// Of `others` and of those that were turned off for the places, the ones that also give speed.
    pub fast: Vec<usize>,
}

/// One part that is on.
struct Placer {
    index: usize,
    class: String,
    point: Option<i64>,
    fixed: Option<Places>,
    /// It only puts them on its control point.
    is_bare: bool,
}

/// Whether it writes the place, for a class that names no attribute by `known`.
fn places(o: ObjectRef<'_>, known: &[&str]) -> bool {
    let int = |f: &&str| match o.effective(f).ok()?.value()? {
        Value::Int(i) => Some(*i),
        _ => None,
    };
    match WRITES.iter().find_map(int) {
        Some(attribute) => attribute == POSITION,
        None => known.contains(&o.class().name),
    }
}

fn field(o: ObjectRef<'_>, name: &str) -> Option<Field> {
    Field::of(o.effective(name).ok()?.value()?)
}

/// Whether the particles it places also start with a speed.
fn gives_speed(o: ObjectRef<'_>) -> bool {
    let is_zero = |f: &Field| match f {
        Field::Int { value } => *value == 0,
        Field::Float { value } => *value == 0.0,
        Field::FloatInput(f) => axis(f).is_some_and(|(v, _)| v.iter().all(|v| *v == 0.0)),
        Field::VecInput { input: VecIn::Literal { value } } => value.iter().all(|v| *v == 0.0),
        Field::VecInput { input: VecIn::Components { parts } } => parts.iter().all(|p| axis(p).is_some_and(|(v, _)| v.iter().all(|v| *v == 0.0))),
        _ => false,
    };
    SPEEDS.iter().filter_map(|f| field(o, f)).any(|f| !is_zero(&f))
}

fn point_of(o: ObjectRef<'_>) -> Option<i64> {
    match field(o, POINT)? {
        Field::Transform { kind: Choice::Name(k), point, .. } if k == "PT_TYPE_CONTROL_POINT" => Some(point),
        _ => None,
    }
}

/// The value of an axis at each place, and whether they start over; one value alone holds for all.
fn axis(f: &FloatIn) -> Option<(Vec<f64>, Option<bool>)> {
    match (&f.source, &f.map) {
        (Source::Literal { value }, Map::Direct) => Some((vec![*value], None)),
        (Source::ParticleNumber { reverse: false }, Map::Curve { curve, mode: Choice::Name(mode) }) => {
            let n = curve.keys.len();
            let again = mode == LOOPED;
            let fits = (again || mode == CLAMPED) && curve.keys.iter().enumerate().all(|(i, k)| k.x == i as f64) && (!again || curve.max[0] == n as f64);
            (n > 0 && fits).then(|| (curve.keys.iter().map(|k| k.y).collect(), Some(again)))
        }
        _ => None,
    }
}

/// The places an offset stands for; `None` for one that does something else.
fn fixed(o: ObjectRef<'_>) -> Option<Places> {
    let on = |f| matches!(field(o, f), Some(Field::Bool { on: true }));
    let [min, max] = ENDS.map(|e| field(o, e));
    if min != max || !on("m_bLocalCoords") || on("m_bProportional") {
        return None;
    }
    let axes = match min? {
        Field::VecInput { input: VecIn::Components { parts } } => [axis(&parts[0])?, axis(&parts[1])?, axis(&parts[2])?],
        Field::VecInput { input: VecIn::Literal { value } } => value.map(|v| (vec![v], None)),
        _ => return None,
    };
    let mut curves = axes.iter().filter_map(|(v, again)| Some((v.len(), (*again)?)));
    let (n, again) = curves.next().unwrap_or((1, false));
    if curves.any(|c| c != (n, again)) {
        return None;
    }
    let at = (0..n).map(|i| [0, 1, 2].map(|a| *axes[a].0.get(i).unwrap_or(&axes[a].0[0]))).collect();
    Some(Places { at, point: point_of(o)?, again })
}

fn curve(ys: &[f64], again: bool) -> FloatIn {
    let slope = |i: usize| ys.get(i + 1).map_or(0.0, |n| n - ys[i]);
    let key = |(i, y): (usize, &f64)| Key { x: i as f64, y: *y, slope_in: if i == 0 { 0.0 } else { slope(i - 1) }, slope_out: slope(i) };
    let low = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let high = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // A looped curve starts over at its end.
    let end = if again { ys.len() } else { ys.len() - 1 };
    let curve = Curve {
        keys: ys.iter().enumerate().map(key).collect(),
        tangents: vec![(LINEAR.into(), LINEAR.into()); ys.len()],
        min: [0.0, low],
        max: [end as f64, high],
    };
    FloatIn { source: Source::ParticleNumber { reverse: false }, map: Map::Curve { curve, mode: Choice::Name(if again { LOOPED } else { CLAMPED }.into()) } }
}

fn offset(p: &Places) -> Field {
    let axes = [0, 1, 2].map(|a| p.at.iter().map(|v| v[a]).collect::<Vec<_>>());
    let is_same = |ys: &Vec<f64>| ys.iter().all(|y| *y == ys[0]);
    // One curve is kept to tell how many there are.
    let all_same = p.at.len() > 1 && axes.iter().all(is_same);
    let part = |a: usize| if is_same(&axes[a]) && !(all_same && a == 0) { FloatIn::literal(axes[a][0]) } else { curve(&axes[a], p.again) };
    Field::VecInput { input: VecIn::Components { parts: Box::new([part(0), part(1), part(2)]) } }
}

fn part(index: usize, class: &str) -> On {
    On::Part { list: LIST, index, class: class.into() }
}

fn set(on: On, field: &str, value: Field) -> Op {
    Op::Set { at: At { on, path: vec![Step::Field(field.into())] }, value }
}

impl Session {
    /// The parts that place new particles and are on.
    fn placers(&self) -> Vec<Placer> {
        let of = |f: s2_particle::Function<'_>| {
            let o = f.typed().ok()?;
            if !is_on(o.get("m_bDisableOperator").ok()?) || !places(o, &PLACERS) {
                return None;
            }
            let stored = |(k, _): (&str, _)| ["_class", "m_bDisableOperator", POINT].contains(&k);
            let is_bare = f.class() == BASE && f.fields().all(stored);
            let fixed = (f.class() == OFFSET).then(|| fixed(o)).flatten();
            Some(Placer { index: f.index, class: f.class().to_owned(), point: point_of(o), fixed, is_bare })
        };
        self.file().system().functions(LIST).into_iter().filter_map(|e| e.function()).filter_map(of).collect()
    }

    /// The offset that gives fixed places, with its base when it has one; and the others.
    fn placed(&self) -> (Option<(Option<Placer>, Placer)>, Vec<Placer>) {
        let mut all = self.placers();
        let base = |i: usize| i.checked_sub(1).filter(|b| all[*b].is_bare && all[*b].point == all[i].point);
        // One offset for all of them is a place only when nothing else spreads them.
        let is_it = |i: &usize| all[*i].fixed.as_ref().is_some_and(|p| p.at.len() > 1 || base(*i).is_some());
        let Some(i) = (0..all.len()).rev().find(is_it) else { return (None, all) };
        let b = base(i);
        let offset = all.remove(i);
        let b = b.map(|b| all.remove(b));
        (Some((b, offset)), all)
    }

    fn movers(&self) -> Vec<usize> {
        let moves = |f: &s2_particle::Function<'_>| f.typed().is_ok_and(|o| is_on(o.get("m_bDisableOperator").ok().flatten()) && places(o, &MOVERS));
        self.file().system().functions(List::Operators).into_iter().filter_map(|e| e.function()).filter(moves).map(|f| f.index).collect()
    }

    pub(crate) fn places(&self) -> PlacesView {
        let (own, others) = self.placed();
        let mut fast: Vec<usize> = others.iter().map(|p| p.index).collect();
        // Without the first file nobody knows which ones were on.
        fast.extend(own.as_ref().and_then(|o| self.turned_off(o).ok()).into_iter().flatten().map(|(i, _)| i));
        let system = self.file().system();
        let functions = system.functions(LIST);
        let with_speed = |i: &usize| functions.iter().filter_map(|e| e.function()).any(|f| f.index == *i && f.typed().is_ok_and(gives_speed));
        fast.retain(with_speed);
        fast.sort_unstable();
        let fixed = own.and_then(|(_, o)| o.fixed);
        let point = fixed.as_ref().map(|p| p.point).or_else(|| others.iter().find_map(|p| p.point)).unwrap_or(0);
        PlacesView { fixed, point, others: others.iter().map(|p| p.index).collect(), movers: self.movers(), fast }
    }

    /// The changes that make new particles start at `to` and nowhere else. Another number of places also sets how many come.
    pub fn place(&self, to: &Places) -> Result<Vec<Op>, Refusal> {
        let not = |why: String| Err(Why::plain(&why).refuse("The places were not changed."));
        if to.at.is_empty() || to.at.len() > MOST_PLACES {
            return not(format!("There can be 1 to {MOST_PLACES} of them."));
        }
        if !to.at.iter().flatten().all(|v| (*v as f32).is_finite()) {
            return not("The game cannot hold such a large number.".into());
        }
        let (own, others) = self.placed();
        let mut ops: Vec<Op> = others.iter().map(|p| Op::Turn { target: part(p.index, &p.class), enabled: false }).collect();
        let insert = |index, class| {
            let part = blank(class).ok_or_else(|| Why::stale("no such part").refuse("The places were not changed."))?;
            Ok::<Op, Refusal>(Op::Insert { list: LIST, index, part: PartData(part) })
        };
        let was = own.as_ref().and_then(|(_, o)| o.fixed.clone());
        let (base, offset_at) = match &own {
            Some((Some(b), o)) => (b.index, o.index),
            Some((None, o)) => {
                ops.push(insert(o.index, BASE)?);
                (o.index, o.index + 1)
            }
            None => {
                // Where the first one was: what comes after may read the place.
                let first = others.first().map_or(0, |p| p.index);
                ops.extend([insert(first, BASE)?, insert(first + 1, OFFSET)?]);
                ops.push(set(part(first + 1, OFFSET), "m_bLocalCoords", Field::Bool { on: true }));
                (first, first + 1)
            }
        };
        if was.as_ref().map_or(0, |w| w.point) != to.point || matches!(own, Some((None, _))) {
            let transform = Field::Transform {
                kind: Choice::Name("PT_TYPE_CONTROL_POINT".into()),
                point: to.point,
                use_orientation: true,
                range_max: 0,
                growth_time: 0.0,
                name: String::new(),
            };
            ops.extend([(base, BASE), (offset_at, OFFSET)].map(|(i, c)| set(part(i, c), POINT, transform.clone())));
        }
        ops.extend(ENDS.map(|e| set(part(offset_at, OFFSET), e, offset(to))));
        if was.is_none_or(|w| w.at.len() != to.at.len()) {
            ops.extend(self.amount(to.at.len()));
        }
        Ok(ops)
    }

    /// As many particles as places, where one emitter alone says how many.
    fn amount(&self, n: usize) -> Vec<Op> {
        let system = self.file().system();
        let on = |f: &s2_particle::Function<'_>| f.typed().ok().is_none_or(|o| is_on(o.get("m_bDisableOperator").ok().flatten()));
        let emitters: Vec<_> = system.functions(List::Emitters).into_iter().filter_map(|e| e.function()).filter(on).collect();
        let mut ops = Vec::new();
        if let [f] = emitters.as_slice() {
            let field_of = match f.class() {
                "C_OP_InstantaneousEmitter" => Some("m_nParticlesToEmit"),
                "C_OP_MaintainEmitter" => Some("m_nParticlesToMaintain"),
                _ => None,
            };
            if let Some(name) = field_of {
                let is_int = matches!(f.typed().ok().and_then(|o| field(o, name)), Some(Field::Int { .. }));
                let value = if is_int { Field::Int { value: n as i64 } } else { Field::FloatInput(FloatIn::literal(n as f64)) };
                ops.push(set(On::Part { list: List::Emitters, index: f.index, class: f.class().into() }, name, value));
            }
        }
        let most = system.typed().ok().and_then(|o| field(o, "m_nMaxParticles"));
        if matches!(most, Some(Field::Int { value }) if value < n as i64) {
            ops.push(set(On::System, "m_nMaxParticles", Field::Int { value: n as i64 }));
        }
        ops
    }

    /// The parts that placed the particles in the first file and are off now.
    fn turned_off(&self, (base, offset): &(Option<Placer>, Placer)) -> Result<Vec<(usize, String)>, Why> {
        let start = crate::session::read(self.start())?;
        let is_off = |f: &s2_particle::Function<'_>| f.typed().ok().is_some_and(|o| !is_on(o.get("m_bDisableOperator").ok().flatten()));
        let all = |f: &s2_particle::ParticleFile| -> Vec<(usize, String, bool, bool)> {
            let parts = f.system().functions(LIST).into_iter().filter_map(|e| e.function());
            parts.map(|f| (f.index, f.class().to_owned(), is_off(&f), f.typed().is_ok_and(|o| places(o, &PLACERS)))).collect()
        };
        let own = [base.as_ref().map(|b| b.index), Some(offset.index)];
        let now: Vec<_> = all(self.file()).into_iter().filter(|p| !own.contains(&Some(p.0))).collect();
        let was = all(&start);
        let of = |all: &[(usize, String, bool, bool)], class: &str| all.iter().filter(|p| p.1 == class).cloned().collect::<Vec<_>>();
        let was_on = |p: &(usize, String, bool, bool)| {
            let (mine, theirs) = (of(&now, &p.1), of(&was, &p.1));
            mine.len() == theirs.len() && mine.iter().position(|m| m.0 == p.0).is_some_and(|i| !theirs[i].2)
        };
        Ok(now.iter().filter(|p| p.2 && p.3 && was_on(p)).map(|p| (p.0, p.1.clone())).collect())
    }

    /// The changes that take fixed places away again: the parts that were turned off for them come back.
    pub fn unplace(&self) -> Result<Vec<Op>, Refusal> {
        let not = |why: Why| why.refuse("The places were not taken away.");
        let (Some(own), _) = self.placed() else { return Err(not(Why::stale("no fixed places"))) };
        let back = self.turned_off(&own).map_err(not)?;
        let (base, offset) = own;
        let mut ops: Vec<Op> = back.iter().map(|(i, class)| Op::Turn { target: part(*i, class), enabled: true }).collect();
        let keeps_base = ops.is_empty();
        ops.push(Op::Remove { target: part(offset.index, OFFSET) });
        // Without another one they would all start at the middle of the map.
        ops.extend(base.filter(|_| !keeps_base).map(|b| Op::Remove { target: part(b.index, BASE) }));
        Ok(ops)
    }
}
