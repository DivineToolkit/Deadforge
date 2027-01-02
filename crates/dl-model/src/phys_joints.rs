//! One joint at a time: the values Valve's ModelDoc shows in the table of a cloth chain, kept as the user typed
//! them and turned into the numbers its compiler writes. How each number is compiled was measured by compiling
//! small models with Valve's own tools.

use std::collections::{BTreeMap, HashMap};

use s2_kv3::{Path, Value};
use s2_model::FeModel;
use serde::{Deserialize, Serialize};

use crate::phys_add::{fe_value, float, get, int, list, text};

/// What the user set for a joint; what is left out stays as the model has it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JointSetting {
    /// Off = this joint follows the animation exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulate: Option<bool>,
    /// How hard it is pulled to where the animation has it (0 to 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_strength: Option<f64>,
    /// How much of its swing that pull takes away (0 to 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_damping: Option<f64>,
    /// 1 = normal, 0 = floats, -1 = falls up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gravity: Option<f64>,
    /// Times the joint's own mass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    /// Inches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friction: Option<f64>,
    /// How firmly it keeps its distance to the joint above, to the one above that, and to the third.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub torsion: Option<f64>,
    /// The furthest it may be from where the animation has it, in inches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray: Option<f64>,
}

/// The settings of the whole cloth model that can be changed, as the page names them and as the file does.
const PARAMS: [(&str, &str); 11] = [
    ("gravity", "m_flDefaultGravityScale"),
    ("iterations", "m_nExtraIterations"),
    ("goal_iterations", "m_nExtraGoalIterations"),
    ("pressure_iterations", "m_nExtraPressureIterations"),
    ("pressure", "m_flInternalPressure"),
    ("local_force", "m_flLocalForce"),
    ("local_rotation", "m_flLocalRotation"),
    ("windage", "m_flWindage"),
    ("wind_drag", "m_flWindDrag"),
    ("local_drag", "m_flLocalDrag1"),
    ("world_radius", "m_flAddWorldCollisionRadius"),
];

/// The compiled pull and swing loss of a goal strength and damping, as ModelDoc compiles them.
pub fn goal(strength: f64, damping: f64) -> (f64, f64) {
    let force = strength.clamp(0.0, 1.0).powi(3);
    (force, vertex(force, damping.clamp(0.0, 1.0)))
}

fn vertex(force: f64, damping: f64) -> f64 {
    if force < 1e-4 {
        return 0.0;
    }
    if force >= 1.0 {
        return damping;
    }
    let z = damping / (force * (1.0 - force)).sqrt();
    1.0 - (1.0 - force) * ((1.0 + z * z).sqrt() - z).powi(2)
}

/// The goal damping that compiles to `vertex`.
fn damping_of(force: f64, vertex: f64) -> f64 {
    if force < 1e-4 {
        return 0.0;
    }
    if force >= 1.0 {
        return vertex.clamp(0.0, 1.0);
    }
    let t = ((1.0 - vertex).max(0.0) / (1.0 - force)).sqrt().max(1e-6);
    ((1.0 / t - t) / 2.0 * (force * (1.0 - force)).sqrt()).clamp(0.0, 1.0)
}

impl JointSetting {
    /// The pull and the swing loss this joint gets, from what it has.
    pub(crate) fn pull(&self, force: f64, vtx: f64) -> (f64, f64) {
        if self.simulate == Some(false) {
            return (1.0, 1.0);
        }
        if self.goal_strength.is_none() && self.goal_damping.is_none() {
            return (force, vtx);
        }
        let damping = self.goal_damping.unwrap_or_else(|| damping_of(force, vtx));
        match self.goal_strength {
            Some(s) => goal(s, damping),
            None => (force, vertex(force, damping.clamp(0.0, 1.0))),
        }
    }

    /// How firmly it is linked to the joint `steps` above it.
    fn link(&self, steps: usize) -> Option<f64> {
        [self.stretch, self.bend, self.torsion].get(steps.wrapping_sub(1)).copied().flatten()
    }
}

/// The joint a link belongs to (the lower of the two) and how many joints up the other one is, up to three.
fn link_of(parents: &[i64], a: usize, b: usize) -> Option<(usize, usize)> {
    let up = |from: usize, to: usize| {
        let mut at = from;
        (1..=3).find(|_| {
            at = parents.get(at).and_then(|&p| usize::try_from(p).ok()).unwrap_or(usize::MAX);
            at == to
        })
    };
    up(b, a).map(|n| (b, n)).or_else(|| up(a, b).map(|n| (a, n)))
}

/// Every number to write for the links of `joints`: each link is in the file twice, alone and in a group of four.
pub(crate) fn link_plan(bytes: &[u8], joints: &BTreeMap<String, JointSetting>) -> Vec<(Path, f64)> {
    if joints.values().all(|j| (1..=3).all(|n| j.link(n).is_none())) {
        return vec![];
    }
    let Some(fe) = fe_value(bytes) else { return vec![] };
    let names: Vec<&str> = list(&fe, "m_CtrlName").iter().map(text).collect();
    let set: HashMap<usize, &JointSetting> = names.iter().enumerate().filter_map(|(i, n)| Some((i, joints.get(*n)?))).collect();
    let parents: Vec<i64> = list(&fe, "m_SkelParents").iter().map(|p| int(p).unwrap_or(-1)).collect();
    let want = |a: Option<i64>, b: Option<i64>, now: f64| -> Option<f64> {
        let (joint, steps) = link_of(&parents, usize::try_from(a?).ok()?, usize::try_from(b?).ok()?)?;
        let v = set.get(&joint)?.link(steps)?.clamp(0.0, 1.0);
        ((v - now).abs() > 1e-7).then_some(v)
    };
    let start = |k: &str| Path::root().key("m_pFeModel").key(k);
    let mut out = Vec::new();
    for (i, rod) in list(&fe, "m_Rods").iter().enumerate() {
        let ends = list(rod, "nNode");
        let now = get(rod, "flRelaxationFactor").map_or(1.0, float);
        if let Some(v) = want(ends.first().and_then(int), ends.get(1).and_then(int), now) {
            out.push((start("m_Rods").index(i).key("flRelaxationFactor"), v));
        }
    }
    for (i, four) in list(&fe, "m_SimdRods").iter().enumerate() {
        let [Some(Value::Array(a)), Some(Value::Array(b))] = [0, 1].map(|k| list(four, "nNode").get(k)) else { continue };
        for (k, now) in list(four, "f4RelaxationFactor").iter().enumerate() {
            if let Some(v) = want(a.get(k).and_then(int), b.get(k).and_then(int), float(now)) {
                out.push((start("m_SimdRods").index(i).key("f4RelaxationFactor").index(k), v));
            }
        }
    }
    out
}

/// The settings of the whole cloth model this file has, by the page's names.
pub(crate) fn params(bytes: &[u8]) -> BTreeMap<String, f64> {
    let Some(fe) = fe_value(bytes) else { return BTreeMap::new() };
    PARAMS.iter().filter_map(|(name, key)| Some((name.to_string(), float(get(&fe, key)?)))).collect()
}

/// Every number to write for `set`, the settings of the whole cloth model. Whole numbers in the file stay whole.
pub(crate) fn param_plan(bytes: &[u8], set: &BTreeMap<String, f64>) -> Vec<(Path, f64)> {
    if set.is_empty() {
        return vec![];
    }
    let now = params(bytes);
    let of = |(name, key): &(&str, &str)| {
        let v = *set.get(*name)?;
        let v = if key.starts_with("m_n") { v.round().max(0.0) } else { v };
        ((v - now.get(*name)?).abs() > 1e-7).then(|| (Path::root().key("m_pFeModel").key(*key), v))
    };
    PARAMS.iter().filter_map(of).collect()
}

/// What `s` asks of joint `i`.
pub(crate) fn of<'a>(fe: &FeModel, s: &'a BTreeMap<String, JointSetting>, i: usize) -> Option<&'a JointSetting> {
    s.get(fe.ctrl_name.get(i)?.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_strength_and_damping_compile_as_measured_and_read_back() {
        for (s, d) in [(0.8, 0.005), (0.5, 0.0), (0.3, 0.1), (1.0, 0.25), (0.65, 0.4)] {
            let (force, vertex) = goal(s, d);
            assert!((force.cbrt() - s).abs() < 1e-9 && (damping_of(force, vertex) - d).abs() < 1e-6, "{s} {d}: {force} {vertex}");
        }
        assert_eq!((goal(0.0, 0.0), goal(1.0, 0.2)), ((0.0, 0.0), (1.0, 0.2)));
    }

    #[test]
    fn only_what_was_set_changes_the_pull() {
        let (f, v) = goal(0.6, 0.05);
        assert_eq!(JointSetting::default().pull(f, v), (f, v));
        assert_eq!(JointSetting { simulate: Some(false), ..Default::default() }.pull(f, v), (1.0, 1.0));
        let (f2, v2) = JointSetting { goal_strength: Some(0.3), ..Default::default() }.pull(f, v);
        assert!((damping_of(f2, v2) - 0.05).abs() < 1e-6, "the damping stays");
        assert_eq!(JointSetting { goal_damping: Some(0.2), ..Default::default() }.pull(f, v).0, f, "the strength stays");
    }

    #[test]
    fn a_link_belongs_to_its_lower_joint() {
        // A root with a chain of four under it, and one more under the root.
        let parents = [-1, 0, 1, 2, 3, 0];
        assert_eq!(link_of(&parents, 0, 1), Some((1, 1)));
        assert_eq!(link_of(&parents, 3, 1), Some((3, 2)));
        assert_eq!(link_of(&parents, 1, 4), Some((4, 3)));
        assert_eq!((link_of(&parents, 0, 4), link_of(&parents, 1, 5)), (None, None));
    }
}
