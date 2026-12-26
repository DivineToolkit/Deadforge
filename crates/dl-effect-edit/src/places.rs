//! Fixed starting places: one for each new particle, by its number.

use s2_particle::typed::{ObjectRef, Value};
use s2_particle::List;
use serde::{Deserialize, Serialize};

use crate::field::{Choice, Curve, Field, FloatIn, Key, Map, Source, VecIn};
use crate::op::{is_on, At, Change, On, Op, Original, PartData, Step};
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
const PLACERS: [&str; 24] = [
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
    "C_INIT_PositionWarpScalar",
    "C_INIT_RingWave",
];
/// Classes that later put particles somewhere of their own.
const MOVERS: [&str; 14] = [
    "C_OP_LockPoints",
    "C_OP_LockToPointList",
    "C_OP_LockToSavedSequentialPath",
    "C_OP_LockToSavedSequentialPathV2",
    "C_OP_MaintainSequentialPath",
    "C_OP_MovementMaintainOffset",
    "C_OP_MovementMoveAlongSkinnedCPSnapshot",
    "C_OP_MovementPlaceOnGround",
    "C_OP_MovementRigidAttachToCP",
    "C_OP_MovementRotateParticleAroundAxis",
    "C_OP_MovementSkinnedPositionFromCPSnapshot",
    "C_OP_MoveToHitbox",
    "C_OP_PinParticleToCP",
    "C_OP_SetToCP",
];
/// These write the place only to carry particles along with their point or bone.
const CARRIERS: [&str; 2] = ["C_OP_LockToBone", "C_OP_PositionLock"];
/// Below behavior version 6: initializers before this position are skipped when what they write is set already; all of
/// them when it is negative or not there.
const LIMIT: &str = "m_nFirstMultipleOverride_BackwardCompat";
const LIMITED: i64 = 6;
/// The look of a status effect: fixed places do nothing useful there.
const LOOK: &str = "C_INIT_StatusEffectCitadel";
const AT_ONCE: &str = "m_nInitialParticles";
const MOST: &str = "m_nMaxParticles";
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
    /// Another number of places also sets how many particles come.
    pub is_counted: bool,
    /// The file had them when it was opened, so what was there before is not known.
    pub is_from_file: bool,
    /// It makes the look of a status effect, where places may do nothing.
    pub is_look: bool,
    /// Particles that are there before the first is emitted: they get the first places too.
    pub at_once: i64,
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

/// What was done since the places were put in.
struct Since<'a> {
    changes: Vec<&'a Change>,
    /// The initializers turned off since then, where they are now.
    off: Vec<usize>,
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

fn at(on: On, field: &str) -> At {
    At { on, path: vec![Step::Field(field.into())] }
}

fn set(on: On, field: &str, value: Field) -> Op {
    Op::Set { at: at(on, field), value }
}

/// Gives a setting what it had before the first of `changes` to it.
fn back(changes: &[&Change], to: &At, is_it: impl Fn(&At) -> bool) -> Option<Op> {
    let was = changes.iter().find_map(|c| match &c.op {
        Op::Set { at, .. } if is_it(at) => c.was.as_ref(),
        _ => None,
    })?;
    match was {
        Original::Unset => Some(Op::Reset { at: to.clone() }),
        Original::Stored { value } => Some(Op::Set { at: to.clone(), value: (**value).clone() }),
        Original::Unreadable => None,
    }
}

impl Session {
    /// The parts that place new particles, are on and are not skipped.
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
        let limit = self.limit();
        let mut all: Vec<Placer> = Vec::new();
        for p in self.file().system().functions(LIST).into_iter().filter_map(|e| e.function()).filter_map(of) {
            let is_set = all.iter().any(|a| a.class == BASE || PLACERS.contains(&a.class.as_str()));
            if !(p.class == OFFSET && is_set && limit.is_some_and(|l| p.index < l)) {
                all.push(p);
            }
        }
        all
    }

    /// The position before which the game skips initializers that set nothing new; `None` in effects of today.
    fn limit(&self) -> Option<usize> {
        let system = self.file().system();
        let limit = system.get(LIMIT).and_then(|n| n.as_i64()).and_then(|l| usize::try_from(l).ok());
        (system.behavior_version() < LIMITED).then(|| limit.unwrap_or(usize::MAX))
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
        let all = self.file().system().functions(List::Operators).into_iter().filter_map(|e| e.function());
        all.filter(|f| !CARRIERS.contains(&f.class())).filter(moves).map(|f| f.index).collect()
    }

    pub(crate) fn places(&self) -> PlacesView {
        let (own, others) = self.placed();
        let since = own.as_ref().and_then(|(_, o)| self.since(o.index));
        let mut fast: Vec<usize> = others.iter().map(|p| p.index).collect();
        fast.extend(since.iter().flat_map(|s| &s.off));
        let system = self.file().system();
        let functions = system.functions(LIST);
        let with_speed = |i: &usize| functions.iter().filter_map(|e| e.function()).any(|f| f.index == *i && f.typed().is_ok_and(gives_speed));
        fast.retain(with_speed);
        fast.sort_unstable();
        let is_from_file = own.is_some() && since.is_none();
        let fixed = own.and_then(|(_, o)| o.fixed);
        let point = fixed.as_ref().map(|p| p.point).or_else(|| others.iter().find_map(|p| p.point)).unwrap_or(0);
        let others = others.iter().map(|p| p.index).collect();
        let is_look = functions
            .iter()
            .filter_map(|e| e.function())
            .any(|f| f.class() == LOOK && f.typed().is_ok_and(|o| is_on(o.get("m_bDisableOperator").ok().flatten())));
        let at_once = self.whole(AT_ONCE).unwrap_or(0);
        PlacesView { fixed, point, others, movers: self.movers(), fast, is_counted: self.counted().is_some(), is_from_file, is_look, at_once }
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
        let (own, mut others) = self.placed();
        let limit = self.limit();
        // Between others the game would skip a base or an offset put in now, so an old effect gets both anew.
        let own = match own {
            Some((None, o)) if limit.is_some() => {
                others.push(o);
                others.sort_by_key(|p| p.index);
                None
            }
            own => own,
        };
        let insert = |index, class| {
            let part = blank(class).ok_or_else(|| Why::stale("no such part").refuse("The places were not changed."))?;
            Ok::<Op, Refusal>(Op::Insert { list: LIST, index, part: PartData(part) })
        };
        let was = own.as_ref().and_then(|(_, o)| o.fixed.clone());
        // What is put in comes first in a step: `since` finds its beginning by that.
        let mut ops = Vec::new();
        let mut put = Vec::new();
        let (base, offset_at) = match &own {
            Some((Some(b), o)) => (b.index, o.index),
            Some((None, o)) => {
                ops.push(insert(o.index, BASE)?);
                put.push(o.index);
                (o.index, o.index + 1)
            }
            None => {
                // Where the first one was: what comes after may read the place.
                let first = others.first().map_or(0, |p| p.index);
                let count = self.file().system().functions(LIST).len();
                // Last in an old effect: from there on the game skips nothing, and all others stay as they were.
                let last = if limit.is_some() { count + 1 } else { first + 1 };
                ops.extend([insert(first, BASE)?, insert(last, OFFSET)?]);
                put.extend([first, last]);
                if limit.is_some_and(|l| l > count) {
                    ops.push(set(On::System, LIMIT, Field::Int { value: last as i64 }));
                }
                ops.push(set(part(last, OFFSET), "m_bLocalCoords", Field::Bool { on: true }));
                (first, last)
            }
        };
        let moved = |i: usize| put.iter().fold(i, |i, p| if i >= *p { i + 1 } else { i });
        ops.extend(others.iter().map(|p| Op::Turn { target: part(moved(p.index), &p.class), enabled: false }));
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

    /// The setting that says how many particles come, where one emitter alone does, and what it is now.
    fn counted(&self) -> Option<(At, Option<Field>)> {
        let system = self.file().system();
        let on = |f: &s2_particle::Function<'_>| f.typed().ok().is_none_or(|o| is_on(o.get("m_bDisableOperator").ok().flatten()));
        let emitters: Vec<_> = system.functions(List::Emitters).into_iter().filter_map(|e| e.function()).filter(on).collect();
        let [f] = emitters.as_slice() else { return None };
        let name = match f.class() {
            "C_OP_InstantaneousEmitter" => "m_nParticlesToEmit",
            "C_OP_MaintainEmitter" => "m_nParticlesToMaintain",
            _ => return None,
        };
        let now = f.typed().ok().and_then(|o| field(o, name));
        Some((at(On::Part { list: List::Emitters, index: f.index, class: f.class().into() }, name), now))
    }

    fn most(&self) -> Option<i64> {
        self.whole(MOST)
    }

    /// A whole number of the effect itself.
    fn whole(&self, name: &str) -> Option<i64> {
        match self.file().system().typed().ok().and_then(|o| field(o, name)) {
            Some(Field::Int { value }) => Some(value),
            _ => None,
        }
    }

    /// As many particles as places.
    fn amount(&self, n: usize) -> Vec<Op> {
        let mut ops = Vec::new();
        if let Some((at, now)) = self.counted() {
            ops.push(Op::Set { at, value: amount_of(n, now.as_ref()) });
        }
        if self.most().is_some_and(|m| m < n as i64) {
            ops.push(set(On::System, MOST, Field::Int { value: n as i64 }));
        }
        ops
    }

    /// What was done since the offset now at `offset` was put in with its base; `None` when the file came with it.
    fn since(&self, offset: usize) -> Option<Since<'_>> {
        let changes = self.done();
        let mine = |on: &On| match on {
            On::Part { list: LIST, index, .. } => Some(*index),
            _ => None,
        };
        // How long the list was at the start, and then who stands where.
        let grown = changes.iter().map(|c| match &c.op {
            Op::Insert { list: LIST, .. } => 1,
            Op::Duplicate { target } if mine(target).is_some() => 1,
            Op::Remove { target } if mine(target).is_some() => -1,
            _ => 0,
        });
        let count = self.file().system().functions(LIST).len() as i64 - grown.sum::<i64>();
        let mut ids: Vec<usize> = (0..usize::try_from(count).ok()?).collect();
        let mut next = ids.len();
        let mut began = None;
        let mut off = Vec::new();
        let mut last_put = None;
        for (i, c) in changes.iter().enumerate() {
            let put = last_put.take();
            match &c.op {
                Op::Insert { list: LIST, index, .. } => {
                    ids.insert((*index).min(ids.len()), next);
                    let class = c.part_class.as_deref();
                    if put == Some(BASE) && class == Some(OFFSET) {
                        began = Some((i - 1, next));
                        off.clear();
                    }
                    last_put = (class == Some(BASE)).then_some(BASE);
                    next += 1;
                }
                Op::Duplicate { target } => {
                    if let Some(at) = mine(target) {
                        ids.insert((at + 1).min(ids.len()), next);
                        next += 1;
                    }
                }
                Op::Remove { target } => {
                    if let Some(at) = mine(target).filter(|at| *at < ids.len()) {
                        ids.remove(at);
                    }
                }
                Op::Move { target, to } => {
                    if let Some(at) = mine(target).filter(|at| *at < ids.len()) {
                        let id = ids.remove(at);
                        ids.insert((*to).min(ids.len()), id);
                    }
                }
                Op::Turn { target, enabled } => {
                    if let Some(id) = mine(target).and_then(|at| ids.get(at)) {
                        off.retain(|o| o != id);
                        let was_off = matches!(&c.was, Some(Original::Stored { value }) if **value == Field::Bool { on: true });
                        if !enabled && !was_off {
                            off.push(*id);
                        }
                    }
                }
                _ => {}
            }
        }
        let (from, id) = began?;
        if ids.get(offset) != Some(&id) {
            return None;
        }
        let is_placer = |i: &usize| {
            let all = self.file().system().functions(LIST);
            let part = all.get(*i).and_then(|e| e.function());
            part.is_some_and(|f| f.typed().is_ok_and(|o| places(o, &PLACERS)))
        };
        let mut off: Vec<usize> = off.iter().filter_map(|id| ids.iter().position(|i| i == id)).filter(is_placer).collect();
        off.sort_unstable();
        Some(Since { changes: changes[from..].to_vec(), off })
    }

    /// The changes that take fixed places away again. What was turned off for them comes back, and so does the number of
    /// particles, unless it was changed since.
    pub fn unplace(&self) -> Result<Vec<Op>, Refusal> {
        let (Some((base, offset)), _) = self.placed() else {
            return Err(Why::stale("no fixed places").refuse("The places were not taken away."));
        };
        let mut ops = Vec::new();
        let mut keeps_base = true;
        if let Some(since) = self.since(offset.index) {
            let all = self.file().system().functions(LIST);
            let class = |i: usize| all.get(i).and_then(|e| e.function()).map(|f| f.class().to_owned());
            ops.extend(since.off.iter().filter_map(|i| Some(Op::Turn { target: part(*i, &class(*i)?), enabled: true })));
            keeps_base = ops.is_empty();
            let n = offset.fixed.as_ref().map_or(0, |p| p.at.len());
            let of_system = |name: &'static str| move |at: &At| *at == self::at(On::System, name);
            if let Some((to, _)) = self.counted().filter(|(_, now)| *now == Some(amount_of(n, now.as_ref()))) {
                // The emitter may stand elsewhere by now.
                let same = |a: &At| {
                    a.path == to.path
                        && matches!((&a.on, &to.on), (On::Part { list: l, class: c, .. }, On::Part { list, class, .. }) if (l, c) == (list, class))
                };
                ops.extend(back(&since.changes, &to, same));
            }
            if self.most() == Some(n as i64) {
                ops.extend(back(&since.changes, &at(On::System, MOST), of_system(MOST)));
            }
            ops.extend(back(&since.changes, &at(On::System, LIMIT), of_system(LIMIT)));
        }
        ops.push(Op::Remove { target: part(offset.index, OFFSET) });
        // Without another one they would all start at the middle of the map.
        ops.extend(base.filter(|_| !keeps_base).map(|b| Op::Remove { target: part(b.index, BASE) }));
        Ok(ops)
    }
}

/// `n` in the kind of number that is there now.
fn amount_of(n: usize, now: Option<&Field>) -> Field {
    if matches!(now, Some(Field::Int { .. })) {
        Field::Int { value: n as i64 }
    } else {
        Field::FloatInput(FloatIn::literal(n as f64))
    }
}
