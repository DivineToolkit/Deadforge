//! What a creator sets for one joint of a cloth chain, and the numbers the game's compiler makes of it.

use std::collections::{BTreeMap, HashMap, HashSet};

use s2_model::FeModel;
use serde::{Deserialize, Serialize};

/// What is left out stays as the model has it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JointSetting {
    /// Off = this joint follows the animation exactly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulate: Option<bool>,
    /// How hard it is pulled to where the animation has it (0 to 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_strength: Option<f64>,
    /// How much of its swing that pull takes away (0 to 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_damping: Option<f64>,
    /// 1 = normal, 0 = floats, -1 = falls up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gravity: Option<f64>,
    /// Times the joint's own mass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    /// Inches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friction: Option<f64>,
    /// How firmly it keeps its distance to the joint above, to the second above and to the third.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stretch: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bend: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torsion: Option<f64>,
    /// The furthest it may be from where the animation has it, in inches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stray: Option<f64>,
}

/// Gravity of 1, in inches/s².
pub(crate) const GRAVITY: f64 = 360.0;

/// The pull and the swing loss a goal strength and damping compile to.
pub(crate) fn goal(strength: f64, damping: f64) -> (f64, f64) {
    let force = strength.clamp(0.0, 1.0).powi(3);
    (force, swing_loss(force, damping.clamp(0.0, 1.0)))
}

fn swing_loss(force: f64, damping: f64) -> f64 {
    if force < 1e-4 {
        return 0.0;
    }
    if force >= 1.0 {
        return damping;
    }
    let z = damping / (force * (1.0 - force)).sqrt();
    1.0 - (1.0 - force) * ((1.0 + z * z).sqrt() - z).powi(2)
}

/// The goal damping that compiles to `loss`.
fn damping_of(force: f64, loss: f64) -> f64 {
    if force < 1e-4 {
        return 0.0;
    }
    if force >= 1.0 {
        return loss.clamp(0.0, 1.0);
    }
    let t = ((1.0 - loss).max(0.0) / (1.0 - force)).sqrt().max(1e-6);
    ((1.0 / t - t) / 2.0 * (force * (1.0 - force)).sqrt()).clamp(0.0, 1.0)
}

impl JointSetting {
    /// The pull and the swing loss of a joint that moves, from those it has.
    pub(crate) fn pull(&self, force: f64, loss: f64) -> (f64, f64) {
        if self.goal_strength.is_none() && self.goal_damping.is_none() {
            return (force, loss);
        }
        let damping = self.goal_damping.unwrap_or_else(|| damping_of(force, loss)).clamp(0.0, 1.0);
        match self.goal_strength {
            Some(s) => goal(s, damping),
            None => (force, swing_loss(force, damping)),
        }
    }

    /// This, and what it leaves out from `below`.
    fn over(&self, below: &JointSetting) -> JointSetting {
        JointSetting {
            simulate: self.simulate.or(below.simulate),
            goal_strength: self.goal_strength.or(below.goal_strength),
            goal_damping: self.goal_damping.or(below.goal_damping),
            gravity: self.gravity.or(below.gravity),
            mass: self.mass.or(below.mass),
            radius: self.radius.or(below.radius),
            friction: self.friction.or(below.friction),
            stretch: self.stretch.or(below.stretch),
            bend: self.bend.or(below.bend),
            torsion: self.torsion.or(below.torsion),
            stray: self.stray.or(below.stray),
        }
    }
}

/// The bone a wide chain's side node `$cc<bone>_<k>` was made for.
pub(crate) fn side_of(name: &str) -> Option<&str> {
    let (bone, k) = name.strip_prefix("$cc")?.rsplit_once('_')?;
    (!k.is_empty() && k.bytes().all(|c| c.is_ascii_digit())).then_some(bone)
}

/// Which setting a rod takes: that of its lower joint for the joint above it, the second above or the third.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Link {
    Stretch,
    Bend,
    Torsion,
}

impl Link {
    const ALL: [Link; 3] = [Link::Stretch, Link::Bend, Link::Torsion];

    fn of(self, s: &JointSetting) -> Option<f64> {
        match self {
            Link::Stretch => s.stretch,
            Link::Bend => s.bend,
            Link::Torsion => s.torsion,
        }
    }
}

/// The joints of a cloth model: a bone's node with the side nodes made for it is one.
pub(crate) struct Joints<'a> {
    fe: &'a FeModel,
    joint: Vec<usize>,
    /// Joints with three or more side nodes. The compiler stiffens those with rods that look like the others.
    tubes: HashSet<usize>,
}

pub(crate) const NO_LINK: &str = "this joint is not tied to another one that way";
pub(crate) const TUBE: &str = "the links of a joint with three or more side points cannot be changed yet";

impl<'a> Joints<'a> {
    pub(crate) fn of(fe: &'a FeModel) -> Joints<'a> {
        let at: HashMap<&str, usize> = fe.ctrl_name.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        let joint: Vec<usize> = fe.ctrl_name.iter().enumerate().map(|(i, n)| side_of(n).and_then(|b| at.get(b)).copied().unwrap_or(i)).collect();
        let mut sides: HashMap<usize, usize> = HashMap::new();
        for (_, &j) in joint.iter().enumerate().filter(|(i, j)| i != *j) {
            *sides.entry(j).or_default() += 1;
        }
        let tubes = sides.into_iter().filter(|(_, n)| *n >= 3).map(|(j, _)| j).collect();
        Joints { fe, joint, tubes }
    }

    #[cfg(test)]
    pub(crate) fn has_tubes(&self) -> bool {
        !self.tubes.is_empty()
    }

    fn steps_up(&self, from: usize, to: usize) -> Option<Link> {
        let mut at = from;
        Link::ALL.into_iter().find(|_| {
            at = self.fe.skel_parents.get(at).and_then(|&p| usize::try_from(p).ok()).unwrap_or(usize::MAX);
            at == to
        })
    }

    /// The end of a rod whose setting it takes, and which one.
    fn link(&self, [a, b]: [usize; 2]) -> Option<(usize, Link)> {
        let (ja, jb) = (*self.joint.get(a)?, *self.joint.get(b)?);
        if ja == jb {
            return Some((b, Link::Stretch));
        }
        self.steps_up(jb, ja).map(|l| (b, l)).or_else(|| self.steps_up(ja, jb).map(|l| (a, l)))
    }

    /// How firm `set` makes each of `rods`, where it says so, and why some of it cannot be.
    pub(crate) fn firmness(&self, rods: &[[usize; 2]], set: &HashMap<usize, JointSetting>) -> (Vec<Option<f64>>, Vec<&'static str>) {
        let mut asked: HashSet<(usize, Link)> = HashSet::new();
        for (i, s) in set {
            asked.extend(Link::ALL.into_iter().filter(|l| l.of(s).is_some()).map(|l| (self.joint[*i], l)));
        }
        if asked.is_empty() {
            return (vec![None; rods.len()], Vec::new());
        }
        let mut left = Vec::new();
        let mut firm = vec![None; rods.len()];
        for (out, ends) in firm.iter_mut().zip(rods) {
            let Some((lower, link)) = self.link(*ends) else { continue };
            // Between two side nodes of one joint, either can name it.
            let mut of = ends.iter().rev().filter(|e| self.joint[**e] == self.joint[lower]);
            let Some(v) = of.find_map(|e| link.of(set.get(e)?)) else { continue };
            let tube = ends.iter().any(|e| self.tubes.contains(&self.joint[*e]));
            if asked.remove(&(self.joint[lower], link)) && tube {
                left.push(TUBE);
            }
            if !tube {
                *out = Some(v.clamp(0.0, 1.0));
            }
        }
        left.extend(asked.iter().map(|_| NO_LINK));
        (firm, left)
    }
}

/// Node -> what was set for it. Side nodes take what their bone has, as when a chain is compiled.
pub(crate) fn by_node(fe: &FeModel, joints: &BTreeMap<String, JointSetting>) -> HashMap<usize, JointSetting> {
    if joints.is_empty() {
        return HashMap::new();
    }
    let of = |(i, n): (usize, &String)| {
        let bone = side_of(n).and_then(|b| joints.get(b));
        Some((
            i,
            match (joints.get(n), bone) {
                (Some(own), Some(bone)) => own.over(bone),
                (own, bone) => own.or(bone)?.clone(),
            },
        ))
    };
    fe.ctrl_name.iter().enumerate().filter_map(of).collect()
}

/// The first end's share of the correction of a rod, after the masses of its ends were multiplied by `a` and `b`.
/// The compiler makes it wa / (wa + wb) with w = 1 / mass.
pub(crate) fn rod_share(was: f64, a: f64, b: f64) -> f64 {
    let (to_a, to_b) = (was * b, (1.0 - was) * a);
    if to_a + to_b > 0.0 {
        to_a / (to_a + to_b)
    } else {
        was
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goal strength, goal damping, and what the game's compiler made of them.
    const COMPILED: [(f64, f64, f64, f64); 12] = [
        (0.021, 0.0, 9e-6, 0.0),
        (0.046, 0.0, 9.7e-5, 0.0),
        (0.047, 0.1, 0.000104, 0.997418),
        (0.3, 0.05, 0.027, 0.470038),
        (0.97, 0.0, 0.912673, 0.912673),
        (0.98, 0.1, 0.941192, 0.974264),
        (0.995, 0.0, 0.985075, 0.985075),
        (0.997, 0.1, 0.991027, 0.998585),
        (0.9995, 0.1, 0.998501, 0.999948),
        (1.0, 2.0, 1.0, 1.0),
        (1.5, 2.0, 1.0, 1.0),
        (-0.5, 2.0, 0.0, 0.0),
    ];

    #[test]
    fn a_goal_compiles_as_the_games_compiler_does_it() {
        for (s, d, force, loss) in COMPILED {
            let (f, l) = goal(s, d);
            assert!((f - force).abs() < 1e-6 && (l - loss).abs() < 2e-6, "{s} {d}: {f} {l}");
        }
    }

    #[test]
    fn only_what_was_set_changes_the_pull() {
        let (f, l) = goal(0.3, 0.05);
        assert_eq!(JointSetting::default().pull(f, l), (f, l));
        let (f2, l2) = JointSetting { goal_strength: Some(0.98), ..Default::default() }.pull(f, l);
        let wanted = goal(0.98, 0.05);
        assert!((f2 - wanted.0).abs() < 1e-9 && (l2 - wanted.1).abs() < 1e-9, "the damping stays");
        assert_eq!(JointSetting { goal_damping: Some(0.2), ..Default::default() }.pull(f, l).0, f, "the strength stays");
    }

    #[test]
    fn rods_share_by_mass_as_the_games_compiler_does_it() {
        // One joint of a chain at 3 times and at half the mass: the rod above it and the one below.
        for (mass, above, below) in [(3.0, 0.75, 0.25), (0.5, 0.333333, 0.666667)] {
            assert!((rod_share(0.5, 1.0, mass) - above).abs() < 1e-6 && (rod_share(0.5, mass, 1.0) - below).abs() < 1e-6, "{mass}");
        }
        assert_eq!((rod_share(0.5, 3.0, 3.0), rod_share(0.0, 1.0, 3.0), rod_share(1.0, 3.0, 1.0)), (0.5, 0.0, 1.0), "all alike, and a fixed end");
    }

    #[test]
    fn a_rod_takes_the_setting_of_its_lower_joint() {
        // A chain of four, one more bone under its top, and a wide chain of two under that.
        let mut fe = FeModel::default();
        fe.ctrl_name = ["a", "b", "c", "d", "e", "w1", "$ccw1_0", "$ccw1_1", "w2", "$ccw2_0", "$ccw2_1"].map(String::from).into();
        fe.skel_parents = vec![-1, 0, 1, 2, 0, 4, 5, 5, 5, 8, 8];
        let j = Joints::of(&fe);
        let links = [[0, 1], [3, 1], [0, 3], [1, 4], [6, 9], [6, 7], [4, 7], [4, 10]].map(|r| j.link(r));
        let (s, b, t) = (Link::Stretch, Link::Bend, Link::Torsion);
        assert_eq!(links, [Some((1, s)), Some((3, b)), Some((3, t)), None, Some((9, s)), Some((7, s)), Some((7, s)), Some((10, b))]);
        let set = [("c", 0.25), ("w2", 0.5), ("d", 2.0)].map(|(n, v)| (n.to_string(), JointSetting { bend: Some(v), ..Default::default() }));
        let (firm, left) = j.firmness(&[[0, 1], [0, 2], [4, 9], [4, 10], [1, 3]], &by_node(&fe, &set.into()));
        assert_eq!((firm, left), (vec![None, Some(0.25), Some(0.5), Some(0.5), Some(1.0)], vec![]));
        let (firm, left) = j.firmness(&[[0, 1]], &by_node(&fe, &[("b".to_string(), JointSetting { bend: Some(0.5), ..Default::default() })].into()));
        assert_eq!((firm, left), (vec![None], vec![NO_LINK]));
    }

    #[test]
    fn a_tube_keeps_its_links() {
        let mut fe = FeModel::default();
        fe.ctrl_name = ["a", "b", "$ccb_0", "$ccb_1", "$ccb_2"].map(String::from).into();
        fe.skel_parents = vec![-1, 0, 1, 1, 1];
        let set = by_node(&fe, &[("b".to_string(), JointSetting { stretch: Some(0.5), ..Default::default() })].into());
        assert_eq!(Joints::of(&fe).firmness(&[[0, 2], [2, 3]], &set), (vec![None, None], vec![TUBE]));
    }

    #[test]
    fn side_nodes_name_their_bone() {
        assert_eq!(["$ccscarf_2_0", "$ccscarf_10_11", "$cloth_1", "scarf_2", "$ccx_y"].map(side_of), [Some("scarf_2"), Some("scarf_10"), None, None, None]);
    }
}
