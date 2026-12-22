//! The control points an effect reads. The files do not say what the engine's code reads, so this is a guess from field
//! names: only [`of`] knows it, and only for a class in [`CLASSES`] is it sure.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use s2_kv3::NodeRef;
use s2_particle::ParticleFile;

use crate::info::{Origin, PointUse};
use crate::starts::Start;

struct Class {
    name: &'static str,
    /// Fields with the number of a point it reads.
    reads: &'static [&'static str],
    /// The field with the number of the point it puts somewhere, and the number without that field.
    places: Option<(&'static str, i64)>,
}

const fn plain(name: &'static str) -> Class {
    reading(name, &[])
}

const fn reading(name: &'static str, reads: &'static [&'static str]) -> Class {
    Class { name, reads, places: None }
}

/// Classes whose code was read for control points. Inputs that name a point are found in every class.
const CLASSES: &[Class] = &[
    reading("C_OP_ContinuousEmitter", &["m_nSnapshotControlPoint"]),
    reading("C_OP_InstantaneousEmitter", &["m_nSnapshotControlPoint"]),
    plain("C_OP_CurlNoiseForce"),
    reading("C_INIT_CreateSequentialPathV2", &["m_nStartControlPointNumber", "m_nMidControlPointNumber", "m_nEndControlPointNumber"]),
    reading("C_INIT_CreateWithinBox", &["m_nControlPointNumber"]),
    plain("C_INIT_CreateWithinSphereTransform"),
    reading("C_INIT_InheritVelocity", &["m_nControlPointNumber"]),
    plain("C_INIT_InitFloat"),
    plain("C_INIT_InitVec"),
    plain("C_INIT_InitialVelocityNoise"),
    plain("C_INIT_NormalAlignToCP"),
    reading("C_INIT_NormalOffset", &["m_nControlPointNumber"]),
    plain("C_INIT_PositionOffset"),
    reading("C_INIT_PositionWarpScalar", &["m_nScaleControlPointNumber", "m_nControlPointNumber"]),
    plain("C_INIT_RandomColor"),
    plain("C_INIT_RandomSequence"),
    plain("C_INIT_RandomYawFlip"),
    plain("C_INIT_RemapInitialDirectionToTransformToVector"),
    reading("C_INIT_RemapParticleCountToScalar", &["m_nScaleControlPoint"]),
    plain("C_INIT_RemapTransformOrientationToRotations"),
    plain("C_INIT_RingWave"),
    reading("C_INIT_VelocityRandom", &["m_nControlPointNumber"]),
    plain("C_OP_AttractToControlPoint"),
    plain("C_OP_BasicMovement"),
    reading("C_OP_CalculateVectorAttribute", &["m_controlPointNameString"]),
    plain("C_OP_ClampScalar"),
    plain("C_OP_ColorInterpolate"),
    reading("C_OP_DampenToCP", &["m_nControlPointNumber"]),
    plain("C_OP_Decay"),
    plain("C_OP_EndCapTimedDecay"),
    plain("C_OP_FadeAndKill"),
    plain("C_OP_FadeInSimple"),
    plain("C_OP_FadeOut"),
    plain("C_OP_FadeOutSimple"),
    plain("C_OP_InterpolateRadius"),
    plain("C_OP_LerpEndCapScalar"),
    reading("C_OP_MaintainSequentialPath", &["m_nStartControlPointNumber", "m_nMidControlPointNumber", "m_nEndControlPointNumber"]),
    plain("C_OP_MovementRotateParticleAroundAxis"),
    reading("C_OP_NormalLock", &["m_nControlPointNumber"]),
    plain("C_OP_OscillateScalar"),
    plain("C_OP_OscillateVector"),
    plain("C_OP_PositionLock"),
    plain("C_OP_RampScalarLinear"),
    plain("C_OP_RampScalarLinearSimple"),
    plain("C_OP_RemapTransformOrientationToRotations"),
    plain("C_OP_RemapVelocityToVector"),
    reading("C_OP_SetCPOrientationToPointAtCP", &["m_nInputCP", "m_nOutputCP"]),
    plain("C_OP_StopAfterCPDuration"),
    plain("C_OP_SetFloat"),
    plain("C_OP_SetVec"),
    plain("C_OP_Spin"),
    plain("C_OP_SpinUpdate"),
    plain("C_OP_VectorNoise"),
    reading("C_OP_SetControlPointOrientation", &["m_nHeadLocation"]),
    Class { name: "C_OP_SetSingleControlPointPosition", reads: &[], places: Some(("m_nCP1", 1)) },
    reading("C_OP_RenderSprites", &["m_nLightingControlPoint", "m_nHSVShiftControlPoint"]),
];

fn class(name: &str) -> Option<&'static Class> {
    CLASSES.iter().find(|c| c.name == name)
}

/// Whether it is known which control points a class reads.
pub(crate) fn is_known(name: &str) -> bool {
    class(name).is_some()
}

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

/// What `file` reads and places.
pub(crate) fn of(file: &ParticleFile) -> Points {
    let mut out = Points::default();
    for f in file.system().all_functions() {
        if f.get("m_bDisableOperator").and_then(|n| n.as_bool()) == Some(true) {
            continue;
        }
        f.fields().for_each(|(k, n)| field(k, n, f.class(), &mut out));
        if let Some((key, default)) = class(f.class()).and_then(|c| c.places) {
            out.places.insert(f.get(key).and_then(|n| n.as_i64()).unwrap_or(default));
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

fn field(key: &str, n: NodeRef<'_>, owner: &str, out: &mut Points) {
    let known = class(owner).is_some_and(|c| c.reads.contains(&key));
    let named = key.starts_with("m_n") && (key == "m_nHeadLocation" || key.contains("ControlPoint")) && !key.ends_with("Axis") && !key.ends_with("Field");
    if let Some(point) = n.as_i64().filter(|_| known || named) {
        let is_place = !key.starts_with("m_nScaleControlPoint");
        out.add(point, is_place, if is_place { ahead(point) } else { [1.0; 3] }, owner);
    }
    walk(key, n, owner, out);
}

fn walk(key: &str, n: NodeRef<'_>, owner: &str, out: &mut Points) {
    let Some(kind) = member(n, "m_nType") else {
        n.members().for_each(|(k, n)| field(k, n, owner, out));
        n.items().for_each(|n| walk(key, n, owner, out));
        return;
    };
    // An input keeps the number of a point it does not use.
    if let Some(kind) = kind.as_str().filter(|k| k.contains("_CONTROL_POINT") || k.contains("_CP_")) {
        let number = |key| member(n, key).and_then(|p| p.as_i64());
        let is_place = !kind.ends_with("_COMPONENT") && !kind.ends_with("_CP_VALUE");
        let at = |point| if is_place { ahead(point) } else { [value(key, n); 3] };
        let first = number("m_nControlPoint").unwrap_or(0);
        out.add(first, is_place, at(first), owner);
        if let Some(other) = number("m_nDeltaControlPoint").filter(|_| kind.contains("DELTA")) {
            out.add(other, is_place, at(other), owner);
        }
        if let Some(last) = number("m_nControlPointRangeMax").filter(|_| kind.contains("RANGE")) {
            (first + 1..=last.min(63)).for_each(|p| out.add(p, is_place, at(p), owner));
        }
    }
    n.members().for_each(|(k, n)| walk(k, n, owner, out));
}

/// A number that shows something: the upper end of what the input maps from, else 100 for a radius and 1 for the rest.
fn value(key: &str, input: NodeRef<'_>) -> f32 {
    let maps = member(input, "m_nMapType").and_then(|m| m.as_str().map(|m| m.contains("REMAP"))).unwrap_or(false);
    let top = member(input, "m_flInput1").and_then(|v| v.as_f64()).filter(|v| maps && *v != 0.0);
    top.map_or(if key.contains("Radius") { 100.0 } else { 1.0 }, |v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_class_named_here_is_one_the_toolkit_runs() {
        let runs = |c: &Class| s2_particle_sim::REGISTRY.iter().any(|d| d.name == c.name);
        assert_eq!(CLASSES.iter().filter(|c| !runs(c)).map(|c| c.name).collect::<Vec<_>>(), Vec::<&str>::new());
        assert!(!is_known("C_OP_SomethingNew"));
    }
}
