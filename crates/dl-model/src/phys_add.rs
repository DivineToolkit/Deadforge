//! Add physics to bones that have none, the way Valve's ModelDoc (CSDK, CS2 Workshop Tools)
//! compiles it: a `ClothChain` / `JiggleBone` becomes nodes, rods, ropes and a collision tree in
//! the model's `m_pFeModel` (PHYS block), and the simulated bones get cloth flags in the skeleton.
//!
//! The layout rules were read off Valve's own compiler by compiling small models and comparing.
//! Physics the model already has is kept: the new nodes are merged in and every index renumbered.

use std::collections::{BTreeMap, HashMap, HashSet};

use s2_kv3::{Compression, Document, Node, Path, Val, Value};
use s2_model::{BonePose, BufferAt, BufferList, Limits, Model, Vertices};
use serde::{Deserialize, Serialize};

use crate::Error;

/// Bones to make move. Two or more: a chain, its first bone is held by the body and turns with
/// the swing. One: a jiggle bone.
#[derive(Clone, Serialize, Deserialize)]
pub struct AddChain {
    /// Top of the chain first, each the child of the one before.
    pub bones: Vec<String>,
    /// How hard the chain is pulled to its animated shape (0 to 1), at the top and at the tip.
    #[serde(default = "d_top")]
    pub stiff_top: f64,
    #[serde(default = "d_tip")]
    pub stiff_tip: f64,
    #[serde(default = "d_one")]
    pub gravity: f64,
    #[serde(default = "collision_on")]
    pub collision: bool,
    /// Thickness in inches when it hits the body.
    #[serde(default = "d_one")]
    pub radius: f64,
    /// The same at the tip (none = the same all along).
    #[serde(default)]
    pub radius_tip: Option<f64>,
    /// How much the chain resists folding (0 to 1).
    #[serde(default = "d_bend")]
    pub bend: f64,
    /// How much it resists twisting: a rod to the third bone above (0 = none).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub torsion: f64,
    #[serde(default)]
    pub friction: f64,
    /// Jiggle only: springiness, how fast it settles, and how far it may turn (degrees).
    #[serde(default = "d_spring")]
    pub spring: f64,
    #[serde(default = "d_damp")]
    pub damping: f64,
    #[serde(default = "d_angle")]
    pub angle: f64,
    /// Jiggle only: the same springs across the other way (none = the same), how much it sags
    /// (inches/s²), and a bounce of the whole bone in
    /// place (spring, 0 = none; settling; furthest, inches).
    #[serde(default)]
    pub spring2: Option<f64>,
    #[serde(default)]
    pub damping2: Option<f64>,
    #[serde(default)]
    pub sag: f64,
    #[serde(default)]
    pub bounce: f64,
    #[serde(default = "d_bounce_damp")]
    pub bounce_damping: f64,
    #[serde(default = "d_one")]
    pub bounce_max: f64,
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn d_bounce_damp() -> f64 {
    5.0
}
fn collision_on() -> bool {
    true
}
fn d_top() -> f64 {
    0.35
}
fn d_tip() -> f64 {
    0.1
}
fn d_one() -> f64 {
    1.0
}
fn d_bend() -> f64 {
    0.05
}
fn d_spring() -> f64 {
    100.0
}
fn d_damp() -> f64 {
    2.0
}
fn d_angle() -> f64 {
    30.0
}

/// Length of the spring arm of a jiggle bone, along the bone's X like ModelDoc's default.
pub const JIGGLE_LEN: f64 = 10.0;

/// A bone as the "Add physics" list shows it.
#[derive(Serialize)]
pub struct AddBone {
    name: String,
    parent: i32,
    /// Source space (inches, Z up).
    pos: [f32; 3],
    /// Already in the model's physics: "moving", "fixed" or none.
    cloth: Option<&'static str>,
    /// Carries the body (ragdoll), a weapon or the camera: cannot be simulated.
    body: bool,
    /// Some of the mesh moves with it (moving a bone that carries none shows nothing).
    skinned: bool,
    /// Why the list does not offer it by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<&'static str>,
}

/// A body shape (from the model's own ragdoll) that cloth can be made to hit.
#[derive(Serialize)]
pub struct AddBody {
    bone: String,
    /// Already used by the model's physics.
    used: bool,
}

#[derive(Serialize)]
pub struct AddInfo {
    bones: Vec<AddBone>,
    body: Vec<AddBody>,
}

type R<T> = Result<T, String>;

/// How rebuilt blocks are compressed: as the model has them, or not at all for a preview that is never saved.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Kept,
    Preview,
}

impl Output {
    fn compression(self) -> Option<Compression> {
        (self == Output::Preview).then_some(Compression::None)
    }
}

// ---- KV3 value helpers ----

fn get<'a>(o: &'a Value, k: &str) -> Option<&'a Value> {
    o.get(k)
}
fn slot<'a>(o: &'a mut Value, k: &str) -> R<&'a mut Value> {
    match o {
        Value::Object(m) => {
            let i = match m.iter().position(|(q, _)| q == k) {
                Some(i) => i,
                None => {
                    m.push((k.to_string(), Value::Null));
                    m.len() - 1
                }
            };
            Ok(&mut m[i].1)
        }
        _ => Err(format!("physics data: {k} has no parent object")),
    }
}
/// The array `k` of `o` (made when missing).
fn arr<'a>(o: &'a mut Value, k: &str) -> R<&'a mut Vec<Value>> {
    let s = slot(o, k)?;
    if !matches!(s, Value::Array(_)) {
        *s = Value::Array(vec![]);
    }
    match s {
        Value::Array(a) => Ok(a),
        _ => unreachable!(),
    }
}
fn list<'a>(o: &'a Value, k: &str) -> &'a [Value] {
    match get(o, k) {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}
fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::UInt(u) => i64::try_from(*u).ok(),
        _ => None,
    }
}
fn num(o: &Value, k: &str) -> usize {
    get(o, k).and_then(int).unwrap_or(0).max(0) as usize
}
fn u(i: usize) -> Value {
    Value::UInt(i as u64)
}
/// Floats are stored as 32 bit: only exact f32 values keep the file's own number format.
fn f(x: f64) -> Value {
    Value::Double(x as f32 as f64)
}
fn fs(x: &[f64]) -> Value {
    Value::Array(x.iter().map(|&v| f(v)).collect())
}
fn us(x: &[usize]) -> Value {
    Value::Array(x.iter().map(|&v| u(v)).collect())
}
fn obj(m: Vec<(&str, Value)>) -> Value {
    Value::Object(m.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
fn text(v: &Value) -> &str {
    match v {
        Value::String(s) => s,
        _ => "",
    }
}
fn float(v: &Value) -> f64 {
    match v {
        Value::Double(d) => *d,
        v => int(v).unwrap_or(0) as f64,
    }
}

/// Bone names are hashed the way Valve's string tokens are.
fn name_hash(n: &str) -> u64 {
    u64::from(s2_material::expr::murmur2(n.to_lowercase().as_bytes(), s2_material::expr::NAME_SEED))
}

/// Arrays whose entries name nodes by index under these keys.
const NODE_LISTS: &[&str] = &[
    "m_NodeBases",
    "m_SimdNodeBases",
    "m_Quads",
    "m_SimdQuads",
    "m_Tris",
    "m_SimdTris",
    "m_SimdRods",
    "m_SimdRodsAnim",
    "m_Rods",
    "m_Twists",
    "m_HingeLimits",
    "m_AxialEdges",
    "m_CtrlOffsets",
    "m_CollisionPlanes",
    "m_TaperedCapsuleRigids",
    "m_SphereRigids",
    "m_BoxRigids",
    "m_FitMatrices",
    "m_FitWeights",
    "m_ReverseOffsets",
    "m_AnimStrayRadii",
    "m_SimdAnimStrayRadii",
    "m_KelagerBends",
    "m_CtrlSoftOffsets",
    "m_JiggleBones",
    "m_LockToParent",
    "m_SpringIntegrator",
    "m_SimdSpringIntegrator",
];
const NODE_KEYS: &[&str] = &[
    "nNode",
    "nNodeX0",
    "nNodeX1",
    "nNodeY0",
    "nNodeY1",
    "nCtrlParent",
    "nCtrlChild",
    "nChildNode",
    "nBoneCtrl",
    "nTargetNode",
    "nNodeOrient",
    "nNodeEnd",
    "m_nNode",
];
/// Plain arrays of node indices.
const NODE_INDEX: &[&str] = &["m_FreeNodes", "m_WorldCollisionNodes", "m_LockToGoal"];
/// One entry per node / per simulated node.
const PER_NODE: &[&str] =
    &["m_CtrlHash", "m_CtrlName", "m_InitPose", "m_NodeIntegrator", "m_NodeInvMasses", "m_SkelParents", "m_LocalRotation", "m_LocalForce"];
const PER_DYN: &[&str] = &["m_NodeCollisionRadii", "m_DynNodeFriction", "m_DynNodeVertexSet", "m_DynNodeWindBases"];
/// Handled one by one, or without node numbers in them.
const OTHER: &[&str] = &[
    "m_Ropes",
    "m_TreeParents",
    "m_TreeCollisionMasks",
    "m_TreeChildren",
    "m_SourceElems",
    "m_VertexSetNames",
    "m_VertexMaps",
    "m_VertexMapValues",
    "m_Effects",
    "m_RigidColliderPriorities",
    "m_WorldCollisionParams",
];

fn remap(v: &mut Value, map: &[usize]) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| remap(x, map)),
        Value::Int(_) | Value::UInt(_) => {
            if let Some(n) = int(v).and_then(|i| usize::try_from(i).ok()).and_then(|i| map.get(i)) {
                *v = u(*n);
            }
        }
        _ => {}
    }
}
fn remap_keys(v: &mut Value, map: &[usize]) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| remap_keys(x, map)),
        Value::Object(m) => {
            for (k, x) in m {
                if NODE_KEYS.contains(&k.as_str()) {
                    remap(x, map);
                }
            }
        }
        _ => {}
    }
}

// ---- the physics model ----

/// Renumber `fe` so node `i` becomes `map[i]` of `n` nodes (`s` static); per-node arrays keep
/// holes as Null for the caller to fill.
fn renumber(fe: &mut Value, map: &[usize], old_s: usize, n: usize, s: usize) -> R<()> {
    let Value::Object(m) = fe else { return Err("bad physics data".into()) };
    let (old_n, shift) = (map.len(), (n - s) - (map.len() - old_s));
    for (k, v) in m.iter_mut() {
        let key = k.as_str();
        let Value::Array(a) = v else { continue };
        if a.is_empty() {
            continue;
        }
        if PER_NODE.contains(&key) {
            if a.len() != old_n {
                return Err(format!("this model's physics is laid out in a way I can't extend ({key})"));
            }
            let mut out = vec![Value::Null; n];
            for (i, x) in std::mem::take(a).into_iter().enumerate() {
                out[map[i]] = x;
            }
            if key == "m_SkelParents" {
                for x in &mut out {
                    if let Some(p) = int(x).filter(|p| *p >= 0) {
                        *x = Value::Int(map.get(p as usize).map_or(p, |x| *x as i64));
                    }
                }
            }
            *a = out;
        } else if PER_DYN.contains(&key) {
            if a.len() != old_n - old_s {
                return Err(format!("this model's physics is laid out in a way I can't extend ({key})"));
            }
            if key == "m_DynNodeWindBases" {
                a.iter_mut().for_each(|x| remap_keys(x, map));
            }
            let mut out = vec![Value::Null; shift];
            out.append(a);
            *a = out;
        } else if NODE_LISTS.contains(&key) {
            a.iter_mut().for_each(|x| remap_keys(x, map));
        } else if NODE_INDEX.contains(&key) {
            a.iter_mut().for_each(|x| remap(x, map));
        } else if key == "m_SourceElems" {
            // Counts of edges, triangles and quads, then their corners.
            let c: Vec<usize> = a.iter().take(4).map(|x| int(x).unwrap_or(0) as usize).collect();
            if c.len() == 4 && a.len() == 4 + 2 * c[1] + 3 * c[2] + 4 * c[3] {
                a[4..].iter_mut().for_each(|x| remap(x, map));
            }
        } else if key == "m_VertexMaps" {
            for x in a.iter_mut() {
                let (base, count) = (num(x, "nVertexBase"), num(x, "nVertexCount"));
                if base < old_s && count > 0 {
                    return Err("this model's cloth is painted in a way I can't extend yet".into());
                }
                let nb = map.get(base).copied().unwrap_or(base + n - old_n);
                *slot(x, "nVertexBase")? = u(nb);
                if let Some(sc) = get(x, "nScaleSourceNode").and_then(int).filter(|i| *i >= 0) {
                    *slot(x, "nScaleSourceNode")? = Value::Int(map.get(sc as usize).map_or(sc, |x| *x as i64));
                }
            }
        } else if !OTHER.contains(&key) {
            return Err(format!("this model uses a kind of physics I can't extend yet ({key})"));
        }
    }
    Ok(())
}

/// Grow the collision tree: `masks.len()` new simulated nodes go in front of the `old` ones.
fn grow_tree(fe: &mut Value, old: usize, masks: &[usize]) -> R<()> {
    let add = masks.len();
    let d = old + add;
    if add == 0 {
        return Ok(());
    }
    let old_masks: Vec<usize> = list(fe, "m_TreeCollisionMasks").iter().map(|x| int(x).unwrap_or(15) as usize).collect();
    let old_kids: Vec<Value> = list(fe, "m_TreeChildren").to_vec();
    if old > 1 && (old_masks.len() != 2 * old - 1 || old_kids.len() != old - 1) {
        return Err("this model's collision tree is laid out in a way I can't extend".into());
    }
    // Children of every inner node, children first; leaves are 0..d, inner node k is d + k.
    let mut kids: Vec<[usize; 2]> = Vec::new();
    let mut mask = vec![15usize; 2 * d - 1];
    mask[..add].copy_from_slice(masks);
    for (i, m) in old_masks.into_iter().enumerate().take(2 * old.max(1) - 1) {
        if i < old {
            mask[add + i] = m;
        } else if old > 0 {
            mask[d + i - old] = m;
        }
    }
    for c in &old_kids {
        let p: Vec<usize> = list(c, "nChild").iter().map(|v| int(v).unwrap_or(0) as usize).map(|i| if i < old { add + i } else { d + (i - old) }).collect();
        let [a, b] = p[..] else { return Err("bad collision tree".into()) };
        kids.push([a, b]);
    }
    let old_root = if old == 1 { add } else { d + old_kids.len().saturating_sub(1) };
    // New leaves pair up level by level, then join the model's own tree.
    let mut level: Vec<usize> = (0..add).collect();
    while level.len() > 1 {
        let mut next = Vec::new();
        for p in level.chunks(2) {
            if let [a, b] = *p {
                kids.push([b, a]);
                next.push(d + kids.len() - 1);
            } else {
                next.push(p[0]);
            }
        }
        level = next;
    }
    if old > 0 {
        kids.push([level[0], old_root]);
    }
    let total = 2 * d - 1;
    let mut parents = vec![if d == 1 { 0 } else { 65535 }; total];
    let mut depth = vec![0usize; total];
    for (k, c) in kids.iter().enumerate() {
        for &x in c {
            parents[x] = d + k;
        }
        depth[d + k] = 1 + depth[c[0]].max(depth[c[1]]);
    }
    *slot(fe, "m_nTreeDepth")? = u(depth[total - 1]);
    *slot(fe, "m_TreeParents")? = us(&parents);
    *slot(fe, "m_TreeCollisionMasks")? = us(&mask);
    *slot(fe, "m_TreeChildren")? = Value::Array(kids.iter().map(|c| obj(vec![("nChild", us(c))])).collect());
    Ok(())
}

/// Goal attraction at the chain default damping.
fn goal(strength: f64) -> (f64, f64) {
    crate::phys_joints::goal(strength, 0.001)
}

struct NewNode {
    name: String,
    parent: Option<String>,
    strength: f64,
    gravity: f64,
    radius: f64,
    friction: f64,
    mask: usize,
}

/// Bones that must never be simulated: the camera, what aims, weapons and IK helpers.
fn off_limits(b: &str) -> bool {
    let b = b.to_lowercase();
    b.starts_with("cam_")
        || b.ends_with("_cam")
        || b == "cam"
        || b.starts_with("root")
        || b.starts_with("ik_")
        || ["camera", "aim", "eye_target", "iktarget", "_offset", "weapon", "muzzle", "attach"].iter().any(|x| b.contains(x))
}

/// The model's skeleton: each bone's name, parent and bind pose in model space.
pub(crate) struct Skel {
    pub(crate) names: Vec<String>,
    pub(crate) parents: Vec<Option<usize>>,
    pub(crate) poses: Vec<BonePose>,
}

impl Skel {
    pub(crate) fn read(m: &Model) -> R<Skel> {
        let bad = |e: s2_model::Error| format!("this model's skeleton does not read: {e}");
        let bones = m.skeleton().map_err(bad)?;
        // Refuses a parent past the skeleton or a loop, so walking up `parents` always ends.
        let poses = m.bind_pose().map_err(bad)?;
        let parents = bones.iter().map(|b| usize::try_from(b.parent).ok()).collect();
        Ok(Skel { names: bones.into_iter().map(|b| b.name).collect(), parents, poses })
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// The bone of this name, else the only one whose name differs in case alone.
    fn find(&self, name: &str) -> Option<usize> {
        self.position(name).or_else(|| {
            let mut folded = self.names.iter().enumerate().filter(|(_, n)| n.eq_ignore_ascii_case(name));
            match (folded.next(), folded.next()) {
                (Some((i, _)), None) => Some(i),
                _ => None,
            }
        })
    }
}

/// Per bone: it, or any bone below it, is a body part (`parts`) or off limits. Those never move,
/// so physics can only ever change loose decoration, not the body, the aim or the camera.
fn locked_bones(sk: &Skel, parts: &HashSet<String>) -> Vec<bool> {
    let mut out: Vec<bool> = sk.names.iter().map(|b| parts.contains(b) || off_limits(b)).collect();
    for i in 0..out.len() {
        if !out[i] {
            continue;
        }
        // Bounded: a skeleton that read has no loop, but the walk never trusts that.
        let mut p = sk.parents[i];
        for _ in 0..out.len() {
            let Some(k) = p.filter(|&k| k < out.len()) else { break };
            out[k] = true;
            p = sk.parents[k];
        }
    }
    out
}

/// The chains fit the skeleton, each other and what already moves.
fn check(chains: &[AddChain], sk: &Skel, fe: &Value, parts: &HashSet<String>) -> R<()> {
    let s = num(fe, "m_nStaticNodes");
    let nodes: HashMap<&str, usize> = list(fe, "m_CtrlName").iter().enumerate().map(|(i, n)| (text(n), i)).collect();
    let (mut loose, mut tops): (HashSet<&str>, HashSet<&str>) = Default::default();
    let locked = locked_bones(sk, parts);
    for c in chains {
        if c.bones.is_empty() {
            return Err("pick at least one bone".into());
        }
        for (k, b) in c.bones.iter().enumerate() {
            let i = sk.position(b).ok_or_else(|| format!("this model has no bone named {b}"))?;
            if locked[i] {
                return Err(format!("{b} carries the body, a weapon or the camera, so it can't be made loose"));
            }
            let held = k == 0 && c.bones.len() > 1;
            if k > 0 && sk.parents[i].and_then(|p| sk.names.get(p)) != Some(&c.bones[k - 1]) {
                return Err(format!("{b} is not the next bone after {}", c.bones[k - 1]));
            }
            match nodes.get(b.as_str()) {
                Some(&n) if n >= s => return Err(format!("{b} already has physics")),
                Some(_) if !held => return Err(format!("{b} already holds other physics in place, so it can't move itself")),
                _ => {}
            }
            // Several chains may hang from one bone; a loose bone belongs to one chain only.
            if held {
                tops.insert(b);
            } else if !loose.insert(b) {
                return Err(format!("{b} is in two added parts"));
            }
        }
    }
    if let Some(b) = tops.intersection(&loose).next() {
        return Err(format!("{b} is in two added parts"));
    }
    // What holds a chain (or jiggles) follows the body, so it can't hang from a loose bone.
    for c in chains {
        let mut i = sk.position(&c.bones[0]);
        while let Some(p) = i.and_then(|i| sk.parents[i]).filter(|&p| p < sk.names.len()) {
            let n = &sk.names[p];
            if loose.contains(n.as_str()) || nodes.get(n.as_str()).is_some_and(|&n| n >= s) {
                return Err(format!("{} already moves along with {n}", c.bones[0]));
            }
            i = Some(p);
        }
    }
    Ok(())
}

fn pose(sk: &Skel, bone: &str) -> R<([f64; 3], [f64; 4])> {
    let p = sk.position(bone).map(|i| &sk.poses[i]).ok_or_else(|| format!("no bone {bone}"))?;
    // The quaternion of the rotation matrix, in the sign the game's own node rest poses mostly have.
    let m = BonePose { scale: 1.0, ..*p }.matrix().map(f64::from);
    let a: [[f64; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| m[4 * c + r]));
    let t = a[0][0] + a[1][1] + a[2][2];
    let q = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        [(a[1][2] - a[2][1]) / s, (a[2][0] - a[0][2]) / s, (a[0][1] - a[1][0]) / s, 0.25 * s]
    } else if a[0][0] > a[1][1] && a[0][0] > a[2][2] {
        let s = (1.0 + a[0][0] - a[1][1] - a[2][2]).sqrt() * 2.0;
        [0.25 * s, (a[0][1] + a[1][0]) / s, (a[0][2] + a[2][0]) / s, (a[1][2] - a[2][1]) / s]
    } else if a[1][1] > a[2][2] {
        let s = (1.0 + a[1][1] - a[0][0] - a[2][2]).sqrt() * 2.0;
        [(a[0][1] + a[1][0]) / s, 0.25 * s, (a[1][2] + a[2][1]) / s, (a[2][0] - a[0][2]) / s]
    } else {
        let s = (1.0 + a[2][2] - a[0][0] - a[1][1]).sqrt() * 2.0;
        [(a[0][2] + a[2][0]) / s, (a[1][2] + a[2][1]) / s, 0.25 * s, (a[0][1] - a[1][0]) / s]
    };
    Ok((p.position.map(f64::from), q))
}

/// Bone name -> its ragdoll shapes: a capsule is two `[x, y, z, r]`, a sphere one.
fn body_shapes(phys: &Value) -> BTreeMap<String, Vec<Vec<[f64; 4]>>> {
    let mut out: BTreeMap<String, Vec<Vec<[f64; 4]>>> = BTreeMap::new();
    let p3 = |v: &Value, r: f64| -> Option<[f64; 4]> {
        match v {
            Value::Array(a) if a.len() == 3 => Some([float(&a[0]), float(&a[1]), float(&a[2]), r]),
            _ => None,
        }
    };
    for (name, part) in list(phys, "m_boneNames").iter().zip(list(phys, "m_parts")) {
        let Some(shape) = get(part, "m_rnShape") else { continue };
        let e = out.entry(text(name).to_string()).or_default();
        for c in list(shape, "m_capsules") {
            let Some(c) = get(c, "m_Capsule") else { continue };
            let r = get(c, "m_flRadius").map_or(0.0, float);
            if let [a, b] = list(c, "m_vCenter") {
                if let (Some(a), Some(b)) = (p3(a, r), p3(b, r)) {
                    e.push(vec![b, a]);
                }
            }
        }
        for s in list(shape, "m_spheres") {
            let Some(s) = get(s, "m_Sphere") else { continue };
            let r = get(s, "m_flRadius").map_or(0.0, float);
            if let Some(a) = get(s, "m_vCenter").and_then(|v| p3(v, r)) {
                e.push(vec![a]);
            }
        }
    }
    out.retain(|_, v| !v.is_empty());
    out
}

/// `v` turned by the quaternion `q` (x, y, z, w).
fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|x| 2.0 * x);
    let c = cross(u, t);
    [0, 1, 2].map(|i| v[i] + q[3] * t[i] + c[i])
}

/// Distance from `p` to the segment `a`-`b`.
fn to_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [0, 1, 2].map(|i| b[i] - a[i]);
    let w = [0, 1, 2].map(|i| p[i] - a[i]);
    let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let l = dot(d, d);
    let t = if l > 0.0 { (dot(w, d) / l).clamp(0.0, 1.0) } else { 0.0 };
    let r = [0, 1, 2].map(|i| w[i] - d[i] * t);
    dot(r, r).sqrt()
}

const RIGIDS: [&str; 3] = ["m_TaperedCapsuleRigids", "m_SphereRigids", "m_BoxRigids"];

/// Merge `chains` and `body` colliders into the physics model `fe`. Returns the bones whose
/// skeleton flags must change (name, may turn).
fn merge(fe: &mut Value, phys: &Value, sk: &Skel, chains: &[AddChain], body: &[String]) -> R<Vec<(String, bool)>> {
    let parts: HashSet<String> = list(phys, "m_boneNames").iter().map(|n| text(n).to_string()).collect();
    check(chains, sk, fe, &parts)?;
    let (n0, s0, r0) = (num(fe, "m_nNodeCount"), num(fe, "m_nStaticNodes"), num(fe, "m_nRotLockStaticNodes"));
    if n0 < s0 || s0 < r0 || list(fe, "m_CtrlName").len() != n0 {
        return Err("this model's physics is laid out in a way I can't extend".into());
    }
    let old: HashMap<String, usize> = list(fe, "m_CtrlName").iter().enumerate().map(|(i, n)| (text(n).to_string(), i)).collect();
    let shapes = body_shapes(phys);

    // Bones that hold a chain: new fixed nodes that may turn, or a fixed node promoted to it.
    let mut tops: Vec<&AddChain> = Vec::new();
    for c in chains.iter().filter(|c| c.bones.len() > 1) {
        if !tops.iter().any(|t| t.bones[0] == c.bones[0]) {
            tops.push(c);
        }
    }
    let promoted: Vec<usize> = tops.iter().filter_map(|c| old.get(&c.bones[0]).copied()).filter(|&i| i < r0).collect();
    let new_tops: Vec<&AddChain> = tops.iter().copied().filter(|c| !old.contains_key(&c.bones[0])).collect();
    let top_names: HashSet<&str> = tops.iter().map(|c| c.bones[0].as_str()).collect();
    // Body shapes: fixed nodes that never turn (unless the bone is a node already).
    let used: HashSet<usize> = RIGIDS.iter().flat_map(|k| list(fe, k)).map(|c| num(c, "nNode")).collect();
    let body: Vec<&String> = body.iter().filter(|b| shapes.contains_key(*b) && !old.get(*b).is_some_and(|i| used.contains(i))).collect();
    let new_body: Vec<&String> = body.iter().copied().filter(|b| !old.contains_key(*b) && !top_names.contains(b.as_str())).collect();

    // New simulated nodes.
    let mut dynamic: Vec<NewNode> = Vec::new();
    for c in chains {
        let m = c.bones.len();
        if m == 1 {
            dynamic.push(NewNode { name: c.bones[0].clone(), parent: None, strength: 0.0, gravity: 1.0, radius: 0.0, friction: 0.0, mask: 0 });
        }
        for k in 1..m {
            let t = if m > 2 { (k - 1) as f64 / (m - 2) as f64 } else { 0.0 };
            dynamic.push(NewNode {
                name: c.bones[k].clone(),
                parent: Some(c.bones[k - 1].clone()),
                strength: c.stiff_top + (c.stiff_tip - c.stiff_top) * t,
                gravity: c.gravity,
                radius: (c.radius + (c.radius_tip.unwrap_or(c.radius) - c.radius) * t).max(0.0),
                friction: c.friction.clamp(0.0, 1.0),
                mask: if c.collision { 15 } else { 0 },
            });
        }
    }
    // Nothing may be pushed out of its resting shape: a bone that rests close to an added body
    // shape gets thinner, and one that rests inside it ignores the body.
    for d in dynamic.iter_mut().filter(|d| d.parent.is_some()) {
        let p = pose(sk, &d.name)?.0;
        let mut room = f64::INFINITY;
        for b in &body {
            let (o, q) = pose(sk, b)?;
            for s in &shapes[*b] {
                let ends: Vec<[f64; 3]> = s.iter().map(|e| rotate(q, [e[0], e[1], e[2]])).map(|r| [r[0] + o[0], r[1] + o[1], r[2] + o[2]]).collect();
                room = room.min(to_segment(p, ends[0], ends[ends.len() - 1]) - s[0][3]);
            }
        }
        if room < -1.0 {
            d.mask = 0;
        }
        d.radius = d.radius.min(room.max(0.0));
    }

    // New order: fixed nodes that never turn, fixed nodes that may, new simulated, old simulated.
    let k = dynamic.len();
    let r1 = r0 - promoted.len() + new_body.len();
    let s1 = s0 + new_body.len() + new_tops.len();
    let n1 = n0 + new_body.len() + new_tops.len() + k;
    let mut map = vec![0; n0];
    let mut place: HashMap<String, usize> = HashMap::new();
    let mut at = 0;
    let mut next = || {
        at += 1;
        at - 1
    };
    for i in (0..r0).filter(|i| !promoted.contains(i)) {
        map[i] = next();
    }
    for b in &new_body {
        place.insert((*b).clone(), next());
    }
    for i in (r0..s0).chain(promoted.iter().copied()) {
        map[i] = next();
    }
    for c in &new_tops {
        place.insert(c.bones[0].clone(), next());
    }
    for d in &dynamic {
        place.insert(d.name.clone(), next());
    }
    for m in map.iter_mut().skip(s0) {
        *m = next();
    }
    renumber(fe, &map, s0, n1, s1)?;
    for (n, i) in &old {
        place.insert(n.clone(), map[*i]);
    }

    let fpd = num(fe, "m_nFirstPositionDrivenNode");
    *slot(fe, "m_nFirstPositionDrivenNode")? = u(if fpd >= n0 { n1 } else { fpd + (n1 - n0) });
    *slot(fe, "m_nNodeCount")? = u(n1);
    *slot(fe, "m_nStaticNodes")? = u(s1);
    *slot(fe, "m_nRotLockStaticNodes")? = u(r1);

    // Per-node data.
    for key in &PER_NODE[..6] {
        arr(fe, key)?.resize(n1, Value::Null);
    }
    let put = |fe: &mut Value, name: &str, parent: i64, gravity: f64, (force, vertex): (f64, f64)| -> R<()> {
        let i = place[name];
        let (p, q) = pose(sk, name)?;
        arr(fe, "m_CtrlName")?[i] = Value::String(name.to_string());
        arr(fe, "m_CtrlHash")?[i] = Value::UInt(name_hash(name));
        arr(fe, "m_InitPose")?[i] = fs(&[p[0], p[1], p[2], 1.0, q[0], q[1], q[2], q[3]]);
        arr(fe, "m_SkelParents")?[i] = Value::Int(parent);
        arr(fe, "m_NodeInvMasses")?[i] = f(0.0);
        arr(fe, "m_NodeIntegrator")?[i] = obj(vec![
            ("flPointDamping", f(0.0)),
            ("flAnimationForceAttraction", f(force)),
            ("flAnimationVertexAttraction", f(vertex)),
            ("flGravity", f(360.0 * gravity)),
        ]);
        Ok(())
    };
    for b in &new_body {
        put(fe, b, -1, 1.0, (0.0, 0.0))?;
    }
    for c in &new_tops {
        put(fe, &c.bones[0], -1, c.gravity, goal(c.stiff_top))?;
    }
    for d in &dynamic {
        put(fe, &d.name, d.parent.as_ref().map_or(-1, |p| place[p] as i64), d.gravity, goal(d.strength))?;
    }

    // Rods: each bone keeps its distance to the one above, and (softly) to the one above that.
    struct Rod {
        a: usize,
        b: usize,
        len: f64,
        relax: f64,
    }
    let mut rods: Vec<Rod> = Vec::new();
    for c in chains.iter().filter(|c| c.bones.len() > 1) {
        let pos: Vec<[f64; 3]> = c.bones.iter().map(|b| pose(sk, b).map(|p| p.0)).collect::<R<_>>()?;
        let mut rod = |i: usize, j: usize, relax: f64| -> R<()> {
            let len = (0..3).map(|x| (pos[i][x] - pos[j][x]).powi(2)).sum::<f64>().sqrt();
            if len < 0.01 {
                return Err(format!("{} sits on top of {}, so it can't swing from it", c.bones[j], c.bones[i]));
            }
            rods.push(Rod { a: place[&c.bones[i]], b: place[&c.bones[j]], len, relax });
            Ok(())
        };
        for i in 1..c.bones.len() {
            rod(i - 1, i, 1.0)?;
            if i > 1 && c.bend > 0.0 {
                rod(i - 2, i, c.bend.min(1.0))?;
            }
            if i > 2 && c.torsion > 0.0 {
                rod(i - 3, i, c.torsion.min(1.0))?;
            }
        }
    }
    for d in &dynamic {
        let i = place[&d.name];
        let sum: f64 = rods.iter().filter(|r| r.a == i || r.b == i).map(|r| r.len).sum();
        arr(fe, "m_NodeInvMasses")?[i] = f(if sum > 0.0 { 1.0 / (8.0 * sum) } else { 1.0 });
    }
    let w0 = |r: &Rod| if r.a < s1 { 0.0 } else { 0.5 };
    for r in &rods {
        arr(fe, "m_Rods")?.push(obj(vec![
            ("nNode", us(&[r.a, r.b])),
            ("flMaxDist", f(r.len)),
            ("flMinDist", f(r.len)),
            ("flWeight0", f(w0(r))),
            ("flRelaxationFactor", f(r.relax)),
        ]));
    }
    // Bare chains use ordered swing/twist pairs. The shared top is fixed in
    // position but can turn toward the average of its branches.
    let mut branches = HashMap::<usize, usize>::new();
    for c in chains.iter().filter(|c| c.bones.len() > 1) {
        let hair = c.bones.iter().any(|b| {
            let name = b.to_ascii_lowercase();
            ["hair", "braid", "bang", "pony", "fringe"].iter().any(|part| name.contains(part))
        });
        let relax = if hair { 0.18 } else { 1.0 };
        let twists = arr(fe, "m_Twists")?;
        for (i, pair) in c.bones.windows(2).enumerate() {
            let (a, b) = (place[&pair[0]], place[&pair[1]]);
            let count = branches.entry(a).or_insert(usize::from(i > 0));
            *count += 1;
            let make = |o, e, twist, swing| obj(vec![("nNodeOrient", u(o)), ("nNodeEnd", u(e)), ("flTwistRelax", f(twist)), ("flSwingRelax", f(swing))]);
            twists.push(make(a, b, if i == 0 { 0.0 } else { 0.382 * relax }, 1.0 / *count as f64));
            twists.push(make(b, a, 0.618 * relax, if i + 2 == c.bones.len() { 1.0 } else { 0.0 }));
        }
    }
    // The same rods four at a time; the four in a group never move the same node.
    let mut left: Vec<&Rod> = rods.iter().collect();
    while !left.is_empty() {
        let mut g: Vec<&Rod> = Vec::new();
        let mut busy: HashSet<usize> = HashSet::new();
        left.retain(|r| {
            let mine = [r.a, r.b].into_iter().filter(|&x| x >= s1);
            if g.len() < 4 && mine.clone().all(|x| !busy.contains(&x)) {
                busy.extend(mine);
                g.push(r);
                return false;
            }
            true
        });
        while g.len() < 4 {
            g.push(g[g.len() - 1]);
        }
        let col = |v: &dyn Fn(&Rod) -> f64| fs(&g.iter().map(|r| v(r)).collect::<Vec<_>>());
        let ends = |v: &dyn Fn(&Rod) -> usize| us(&g.iter().map(|r| v(r)).collect::<Vec<_>>());
        let group = obj(vec![
            ("nNode", Value::Array(vec![ends(&|r| r.a), ends(&|r| r.b)])),
            ("f4MaxDist", col(&|r| r.len)),
            ("f4MinDist", col(&|r| r.len)),
            ("f4Weight0", col(&|r| w0(r))),
            ("f4RelaxationFactor", col(&|r| r.relax)),
        ]);
        arr(fe, "m_SimdRods")?.push(group);
    }

    // Ropes turn each bone toward the next: the end of every rope, then their nodes.
    let count = num(fe, "m_nRopeCount");
    let flat: Vec<usize> = list(fe, "m_Ropes").iter().map(|x| int(x).unwrap_or(0) as usize).collect();
    let mut ropes: Vec<Vec<usize>> = Vec::new();
    let mut start = count;
    for e in 0..count {
        let end = flat.get(e).copied().unwrap_or(0);
        let r = flat.get(start..end).ok_or("this model's chains are laid out in a way I can't extend")?;
        ropes.push(r.iter().map(|&i| map.get(i).copied().unwrap_or(i)).collect());
        start = end;
    }
    for c in chains.iter().filter(|c| c.bones.len() > 1) {
        ropes.push(c.bones.iter().map(|b| place[b]).collect());
    }
    let mut out = Vec::new();
    let mut end = ropes.len();
    for r in &ropes {
        end += r.len();
        out.push(end);
    }
    out.extend(ropes.iter().flatten());
    *slot(fe, "m_nRopeCount")? = u(ropes.len());
    *slot(fe, "m_Ropes")? = us(&out);

    // Per simulated node.
    let d1 = n1 - s1;
    let fill = |fe: &mut Value, key: &str, vals: &[f64]| -> R<()> {
        let a = arr(fe, key)?;
        if a.is_empty() && vals.iter().all(|v| *v == 0.0) {
            return Ok(());
        }
        a.resize(d1, f(0.0));
        for (x, v) in a.iter_mut().zip(vals) {
            *x = f(*v);
        }
        Ok(())
    };
    fill(fe, "m_NodeCollisionRadii", &dynamic.iter().map(|d| d.radius).collect::<Vec<_>>())?;
    fill(fe, "m_DynNodeFriction", &dynamic.iter().map(|d| d.friction).collect::<Vec<_>>())?;
    for x in arr(fe, "m_DynNodeVertexSet")?.iter_mut().take(k) {
        *x = u(1);
    }
    let w = arr(fe, "m_DynNodeWindBases")?;
    w.resize(d1, Value::Null);
    for (i, d) in dynamic.iter().enumerate() {
        let me = s1 + i;
        let below = dynamic.iter().position(|x| x.parent.as_ref() == Some(&d.name)).map(|j| s1 + j);
        let [x0, x1, y] = match &d.parent {
            Some(p) => [below.unwrap_or(me), place[p], below.unwrap_or(0)],
            None => [0, 0, 0],
        };
        w[i] = obj(vec![("nNodeX0", u(x0)), ("nNodeX1", u(x1)), ("nNodeY0", u(y)), ("nNodeY1", u(y))]);
    }
    grow_tree(fe, n0 - s0, &dynamic.iter().map(|d| d.mask).collect::<Vec<_>>())?;

    // Jiggle bones.
    for c in chains.iter().filter(|c| c.bones.len() == 1) {
        // Flexible and angle limit; fixed length; the whole bone on a spring.
        let flags = 1 | 16 | 32 | if c.bounce > 0.0 { 64 } else { 0 };
        let far = if c.bounce > 0.0 { c.bounce_max.clamp(0.0, 6.0) } else { 0.0 };
        let mut j: Vec<(&str, Value)> = vec![
            ("m_nFlags", u(flags)),
            ("m_flLength", f(JIGGLE_LEN)),
            ("m_flTipMass", f(c.sag.clamp(0.0, 2000.0))),
            ("m_flYawStiffness", f(c.spring)),
            ("m_flYawDamping", f(c.damping)),
            ("m_flPitchStiffness", f(c.spring2.unwrap_or(c.spring))),
            ("m_flPitchDamping", f(c.damping2.unwrap_or(c.damping))),
            ("m_flAlongStiffness", f(100.0)),
            ("m_flAlongDamping", f(0.0)),
            ("m_flAngleLimit", f(c.angle.clamp(1.0, 120.0).to_radians())),
            ("m_flBaseStiffness", f(c.bounce.max(0.0))),
            ("m_flBaseDamping", f(if c.bounce > 0.0 { c.bounce_damping.max(0.0) } else { 0.0 })),
        ];
        for k in ["m_flBaseMinLeft", "m_flBaseMinUp", "m_flBaseMinForward"] {
            j.push((k, f(-far)));
        }
        for k in ["m_flBaseMaxLeft", "m_flBaseMaxUp", "m_flBaseMaxForward"] {
            j.push((k, f(far)));
        }
        for z in [
            "m_flMinYaw",
            "m_flMaxYaw",
            "m_flYawFriction",
            "m_flYawBounce",
            "m_flMinPitch",
            "m_flMaxPitch",
            "m_flPitchFriction",
            "m_flPitchBounce",
            "m_flBaseMass",
            "m_flBaseLeftFriction",
            "m_flBaseUpFriction",
            "m_flBaseForwardFriction",
        ] {
            j.push((z, f(0.0)));
        }
        j.extend([
            ("m_flRadius0", f(1.0)),
            ("m_flRadius1", f(1.0)),
            ("m_vPoint0", fs(&[0.0, 0.0, 0.0])),
            ("m_vPoint1", fs(&[JIGGLE_LEN, 0.0, 0.0])),
            ("m_nCollisionMask", u(0)),
        ]);
        arr(fe, "m_JiggleBones")?.push(obj(vec![("m_nNode", u(place[&c.bones[0]])), ("m_nJiggleParent", Value::UInt(0xFFFF_FFFF)), ("m_jiggleBone", obj(j))]));
    }

    // Body shapes.
    let totals = |fe: &Value| (list(fe, RIGIDS[0]).len(), list(fe, RIGIDS[1]).len());
    let before = totals(fe);
    for b in &body {
        for s in &shapes[*b] {
            let (key, sphere) = if s.len() == 2 { (RIGIDS[0], Value::Array(s.iter().map(|p| fs(p)).collect())) } else { (RIGIDS[1], fs(&s[0])) };
            arr(fe, key)?.push(obj(vec![
                ("vSphere", sphere),
                ("nNode", u(place[b.as_str()])),
                ("nCollisionMask", u(15)),
                ("nVertexMapIndex", u(65535)),
                ("nFlags", u(0)),
            ]));
        }
    }
    let after = totals(fe);
    if let Some(last) = arr(fe, "m_RigidColliderPriorities")?.last_mut() {
        if (num(last, "m_nTaperedCapsuleRigidIndex"), num(last, "m_nSphereRigidIndex")) == before {
            *slot(last, "m_nTaperedCapsuleRigidIndex")? = u(after.0);
            *slot(last, "m_nSphereRigidIndex")? = u(after.1);
        }
    }

    let mut bits = 0;
    let chained = || chains.iter().filter(|c| c.bones.len() > 1);
    if chained().any(|c| c.stiff_top > 0.0 || c.stiff_tip > 0.0) {
        bits |= 128; // follows its animation
    }
    if chained().any(|c| (c.gravity - 1.0).abs() > 1e-6) {
        bits |= 2048; // its own gravity
    }
    let st = num(fe, "m_nStaticNodeFlags") | bits;
    let dy = num(fe, "m_nDynamicNodeFlags") | bits | 8192;
    *slot(fe, "m_nStaticNodeFlags")? = u(st);
    *slot(fe, "m_nDynamicNodeFlags")? = u(dy);

    for key in PER_NODE.iter().chain(PER_DYN) {
        if list(fe, key).iter().any(|x| matches!(x, Value::Null)) {
            return Err(format!("this model's physics is laid out in a way I can't extend ({key})"));
        }
    }
    let mut flags: Vec<(String, bool)> = body.iter().map(|b| ((*b).clone(), false)).collect();
    flags.extend(top_names.iter().map(|b| (b.to_string(), true)));
    flags.extend(dynamic.iter().map(|d| (d.name.clone(), true)));
    Ok(flags)
}

/// An empty physics model with every field of `like` (one of the game's own).
fn blank(like: &Value) -> R<Value> {
    let Value::Object(m) = like else { return Err("no physics to model this on".into()) };
    Ok(Value::Object(
        m.iter()
            .map(|(k, v)| {
                let v = match (k.as_str(), v) {
                    ("m_SourceElems", _) => us(&[0, 0, 0, 0]),
                    ("m_VertexSetNames", v) => v.clone(),
                    ("m_nDynamicNodeFlags", _) => u(8192),
                    (_, Value::Array(_)) => Value::Array(vec![]),
                    (_, Value::Int(_) | Value::UInt(_)) => u(0),
                    ("m_flLocalForce" | "m_flDefaultGravityScale", _) => f(1.0),
                    ("m_flAddWorldCollisionRadius", _) => f(2.0),
                    (_, Value::Double(_)) => f(0.0),
                    (_, v) => v.clone(),
                };
                (k.clone(), v)
            })
            .collect(),
    ))
}

fn member<'a>(n: &'a Node, k: &str) -> Option<&'a Node> {
    match &n.value {
        Val::Object(m) => m.iter().find(|(q, _)| q == k).map(|(_, n)| n),
        _ => None,
    }
}
pub(crate) fn node_mut<'a>(n: &'a mut Node, k: &str) -> Option<&'a mut Node> {
    match &mut n.value {
        Val::Object(m) => m.iter_mut().find(|(q, _)| q == k).map(|(_, n)| n),
        _ => None,
    }
}
fn empty_list(n: &Node) -> bool {
    match &n.value {
        Val::Array(a) => a.is_empty(),
        Val::Typed(t) => t.items.is_empty(),
        _ => false,
    }
}

/// Number formats to write the new data in: the model's own, and for lists it has none of, the
/// ones the game's other models use.
fn shape_from(doc: &mut Document, donors: &[Document]) {
    let has_fe = member(&doc.root, "m_pFeModel").is_some_and(|n| matches!(n.value, Val::Object(_)));
    if !has_fe {
        if let (Val::Object(m), Some(fe)) = (&mut doc.root.value, donors.first().and_then(|d| member(&d.root, "m_pFeModel"))) {
            m.retain(|(k, _)| k != "m_pFeModel");
            m.push(("m_pFeModel".into(), fe.clone()));
        }
    }
    let Some(Node { value: Val::Object(m), .. }) = node_mut(&mut doc.root, "m_pFeModel") else { return };
    for (k, n) in m.iter_mut().filter(|(_, n)| empty_list(n)) {
        if let Some(d) = donors.iter().filter_map(|d| member(member(&d.root, "m_pFeModel")?, k)).find(|d| !empty_list(d)) {
            *n = d.clone();
        }
    }
}

/// Set the cloth flags of `bones` in the model's skeleton.
fn flag_bones(model: &mut Model, bones: &[(String, bool)]) -> R<()> {
    let skeleton = model.skeleton().map_err(|e| e.to_string())?;
    if skeleton.is_empty() {
        return Err("the model has no skeleton".into());
    }
    for (b, turns) in bones {
        let bone = skeleton.iter().find(|x| &x.name == b).ok_or_else(|| format!("no bone {b}"))?;
        let add = if *turns { 0x40_0008u64 } else { 8 };
        model.set_bone_flags(b, bone.flags | add).map_err(|e| flag_error(b, e))?;
    }
    Ok(())
}

fn flag_error(bone: &str, e: s2_model::Error) -> String {
    match e {
        s2_model::Error::Edit { .. } => format!("the skeleton flags of {bone} are stored in a way I can't change ({e})"),
        e => format!("the skeleton flags of {bone}: {e}"),
    }
}

/// Refuses a model with more than one physics block: no game model has two, and values read from one could be written to the other.
pub fn one_physics(bytes: &[u8]) -> Result<(), Error> {
    // A file that is no resource has no physics to mix up.
    let Ok(res) = s2_resource::Resource::parse(bytes) else { return Ok(()) };
    match res.blocks().iter().filter(|b| b.kind == s2_resource::FourCC::PHYS).count() {
        n @ 2.. => Err(format!("this model has {n} physics blocks; game models have one, so it is left as it is").into()),
        _ => Ok(()),
    }
}

/// A model as s2-model reads it; map and mesh blocks older builds left with empty typed lists are mended.
pub fn parse(bytes: &[u8]) -> Result<Model<'_>, Error> {
    Model::parse_with(bytes, Limits::default().with_lenient(true)).map_err(|e| format!("this model file does not read: {e}").into())
}

/// The physics block the block map names, as a document; an error when it does not decode.
fn own_physics(model: &Model) -> R<Option<Document>> {
    model.physics().map(|b| repaired(b).map_err(|e| format!("this model's physics does not read: {e}"))).transpose()
}

/// The physics block the model's block map names, read as older builds may have left it.
fn phys_doc(bytes: &[u8]) -> Option<Document> {
    repaired(parse(bytes).ok()?.physics()?).ok()
}

/// Write a block in the number formats of `like`. Empty lists are always written plain: the game
/// refuses a whole file with an empty typed list ("Invalid uniform array count").
fn encode(v: &Value, like: &Document, out: Output) -> R<Vec<u8>> {
    let mut doc = Document::from_value_like(v, like).map_err(|e| e.to_string())?;
    doc.normalize();
    doc.encode_kept(out.compression()).map_err(|e| e.to_string())
}

/// The model with its physics block rewritten, if it has the empty typed lists older versions of
/// this app wrote (the game shows ERROR instead of such a model). `None` when nothing needs it.
pub fn heal(bytes: &[u8]) -> Result<Option<Vec<u8>>, Error> {
    let e = |e: &dyn std::fmt::Display| Error::from(format!("its physics can't be repaired: {e}"));
    let Ok(mut model) = parse(bytes) else { return Ok(heal_block(bytes)?) };
    let Some(block) = model.physics() else { return Ok(None) };
    let Some(fixed) = s2_kv3::mended(block).map_err(|x| e(&x))? else { return Ok(None) };
    model.set_physics(fixed).map_err(|x| e(&x))?;
    model.to_bytes().map(Some).map_err(|x| e(&x))
}

// For a file s2-model refuses: its only physics block mended in place.
fn heal_block(bytes: &[u8]) -> R<Option<Vec<u8>>> {
    use s2_resource::{FourCC, Resource};
    let e = |e: &dyn std::fmt::Display| format!("its physics can't be repaired: {e}");
    // Not a compiled file at all: no version of this app wrote it.
    let Ok(res) = Resource::parse(bytes) else { return Ok(None) };
    let mut at = res.blocks().iter().enumerate().filter(|(_, b)| b.kind == FourCC::PHYS).map(|(i, _)| i);
    let (Some(i), None) = (at.next(), at.next()) else { return Ok(None) };
    let Some(block) = res.block(i) else { return Ok(None) };
    let Some(fixed) = s2_kv3::mended(block).map_err(|x| e(&x))? else { return Ok(None) };
    let mut buf = res.to_buf();
    buf.replace(i, fixed).map_err(|x| e(&x))?;
    Ok(Some(buf.encode()))
}

/// A block as older builds of this app may have left it: empty typed lists are read, not refused.
fn read_lenient(block: &[u8]) -> Result<Document, String> {
    s2_kv3::decode_with(block, s2_kv3::DecodeOptions::lenient(None)).map_err(|e| e.to_string())
}

/// Every read of a model's own block goes through this: empty typed lists are made plain arrays.
pub(crate) fn repaired(block: &[u8]) -> Result<Document, String> {
    let mut doc = read_lenient(block)?;
    doc.normalize();
    Ok(doc)
}

/// Add physics to a model. `donors` are game models with physics of their own, for the number
/// formats (and the field list when this model has no physics at all).
pub fn add(bytes: &[u8], chains: &[AddChain], body: &[String], donors: &[Vec<u8>], out: Output) -> Result<Vec<u8>, Error> {
    fn e(e: impl std::fmt::Display) -> String {
        e.to_string()
    }
    one_physics(bytes)?;
    let mut model = parse(bytes)?;
    let sk = Skel::read(&model)?;
    let donors: Vec<Document> =
        donors.iter().filter_map(|d| phys_doc(d)).filter(|d| member(&d.root, "m_pFeModel").is_some_and(|f| matches!(f.value, Val::Object(_)))).collect();
    let donor = donors.first().ok_or("the game's own models are needed to add physics: set the Deadlock folder first")?;
    let own = own_physics(&model)?;
    let (mut phys, mut doc) = match own {
        Some(d) => (d.to_value(), d),
        // No physics block at all: an empty one, without body parts.
        None => {
            let mut v = donor.to_value();
            if let Value::Object(m) = &mut v {
                m.retain(|(k, _)| k != "m_pFeModel");
                for (_, x) in m.iter_mut().filter(|(_, x)| matches!(x, Value::Array(_))) {
                    *x = Value::Array(vec![]);
                }
            }
            (v, donor.clone())
        }
    };
    let mut fe = match get(&phys, "m_pFeModel") {
        Some(x @ Value::Object(_)) => x.clone(),
        _ => blank(donor.to_value().get("m_pFeModel").unwrap_or(&Value::Null))?,
    };
    let flags = merge(&mut fe, &phys, &sk, chains, body)?;
    let (nodes, rods) = (num(&fe, "m_nNodeCount"), list(&fe, "m_Rods").len());
    *slot(&mut phys, "m_pFeModel")? = fe;
    shape_from(&mut doc, &donors);
    let block = encode(&phys, &doc, out)?;
    if s2_kv3::decode(&block).map_err(e)?.to_value().get("m_pFeModel").map(|f| list(f, "m_CtrlName").len()) != Some(nodes) {
        return Err("the new physics does not read back".into());
    }
    flag_bones(&mut model, &flags)?;
    // A model without physics gets the block just before its block map, as the game's files have it.
    model.set_physics(block).map_err(e)?;
    let model = model.to_bytes().map_err(e)?;
    // Must read back as built.
    let back = read_back(&model)?.ok_or("the model does not read back with its new physics")?;
    if back.len() != nodes || back.rods.len() != rods {
        return Err("the model does not read back the same with its new physics".into());
    }
    Skel::read(&parse(&model)?)?;
    Ok(model)
}

/// The cloth model of a model just written, as the game will read it.
fn read_back(model: &[u8]) -> R<Option<s2_model::FeModel>> {
    parse(model)?.fe_model().map_err(|e| format!("the model does not read back with its new physics: {e}"))
}

fn fe_value(bytes: &[u8]) -> Option<Value> {
    phys_doc(bytes)?.to_value().get("m_pFeModel").cloned()
}

/// A jiggle bone, for the preview.
#[derive(Clone, Serialize)]
pub struct Jiggle {
    pub node: usize,
    spring: f64,
    damping: f64,
    spring2: f64,
    damping2: f64,
    /// Radians, then inches along the bone's X.
    angle: f64,
    len: f64,
    sag: f64,
    bounce: f64,
    bounce_damping: f64,
    /// Bounds along the bone's forward, left and up axes, in inches.
    base_limits: [[f64; 2]; 3],
    /// ModelDoc's paired yaw and pitch constraints, in radians.
    swing_limits: Option<[[f64; 2]; 2]>,
}

pub type Twist = (usize, usize, f64, f64);

#[cfg(test)]
fn extras(bytes: &[u8]) -> (usize, Vec<Jiggle>) {
    let (locked, jiggles, _) = preview_extras(bytes);
    (locked, jiggles)
}

pub fn preview_extras(bytes: &[u8]) -> (usize, Vec<Jiggle>, Vec<Twist>) {
    let Some(fe) = fe_value(bytes) else { return Default::default() };
    let twists = list(&fe, "m_Twists")
        .iter()
        .filter_map(|t| Some((num(t, "nNodeOrient"), num(t, "nNodeEnd"), float(get(t, "flTwistRelax")?), float(get(t, "flSwingRelax")?))))
        .collect();
    let jiggles = list(&fe, "m_JiggleBones")
        .iter()
        .filter_map(|j| {
            let b = get(j, "m_jiggleBone")?;
            let g = |k: &str| get(b, k).map_or(0.0, float);
            let flags = num(b, "m_nFlags");
            Some(Jiggle {
                node: num(j, "m_nNode"),
                spring: g("m_flYawStiffness"),
                damping: g("m_flYawDamping"),
                spring2: g("m_flPitchStiffness"),
                damping2: g("m_flPitchDamping"),
                angle: if flags & 16 != 0 { g("m_flAngleLimit") } else { std::f64::consts::PI },
                len: g("m_flLength"),
                sag: g("m_flTipMass"),
                bounce: if flags & 64 != 0 { g("m_flBaseStiffness") } else { 0.0 },
                bounce_damping: g("m_flBaseDamping"),
                base_limits: [
                    [g("m_flBaseMinForward"), g("m_flBaseMaxForward")],
                    [g("m_flBaseMinLeft"), g("m_flBaseMaxLeft")],
                    [g("m_flBaseMinUp"), g("m_flBaseMaxUp")],
                ],
                // Paired yaw/pitch limits compile to flags 61, 49 without them.
                swing_limits: (flags & 12 == 12).then(|| [[g("m_flMinYaw"), g("m_flMaxYaw")], [g("m_flMinPitch"), g("m_flMaxPitch")]]),
            })
        })
        .collect();
    (num(&fe, "m_nRotLockStaticNodes"), jiggles, twists)
}

/// The first reason that keeps a bone off the "Add physics" list.
fn why_hidden(driven: bool, body: bool, cloth: Option<&str>, skinned: bool) -> Option<&'static str> {
    match (body, cloth) {
        _ if driven => Some("is driven by another bone"),
        (true, _) => Some("carries the body, a weapon or the camera"),
        (_, Some("fixed")) => Some("already holds physics in place"),
        (_, Some(_)) => Some("already has physics"),
        _ => (!skinned).then_some("moves nothing in the default look"),
    }
}

/// A bone the animation system aims at: it follows others and carries nothing itself.
fn ik_helper(b: &str) -> bool {
    let b = b.to_lowercase();
    b.starts_with("ik_") || b.contains("iktarget")
}

/// The bones and body shapes that "Add physics" offers.
pub fn offer(bytes: &[u8]) -> Result<AddInfo, Error> {
    one_physics(bytes)?;
    let model = parse(bytes)?;
    let sk = Skel::read(&model)?;
    let phys = own_physics(&model)?.map_or(Value::Null, |d| d.to_value());
    let mut parts: HashSet<String> = list(&phys, "m_boneNames").iter().map(|n| text(n).to_string()).collect();
    // Hero swaps can skin the torso to constrained copies absent from PHYS.
    // Keep these as animation anchors when suggesting new chains.
    let driven: HashSet<String> = crate::constraints::model_constraints(bytes, &sk.names).into_iter().map(|c| c.slave).filter(|b| !parts.contains(b)).collect();
    parts.extend(driven.iter().cloned());
    let locked = locked_bones(&sk, &parts);
    let null = Value::Null;
    let fe = get(&phys, "m_pFeModel").unwrap_or(&null);
    let s = num(fe, "m_nStaticNodes");
    let names = list(fe, "m_CtrlName");
    let cloth = |n: &str| names.iter().position(|x| text(x) == n).map(|i| if i < s { "fixed" } else { "moving" });
    let skinned = skinned_bones(&body_vertices(&model)?, &sk.names);
    let bones = (0..sk.names.len())
        .zip(locked)
        .map(|(i, body)| {
            let name = sk.names[i].clone();
            let (cloth, skinned) = (cloth(&name), skinned.as_ref().is_none_or(|s| s.contains(&name)));
            let hidden = why_hidden(driven.contains(&name) || ik_helper(&name), body, cloth, skinned);
            AddBone { name, parent: sk.parents[i].map_or(-1, |p| p as i32), pos: sk.poses[i].position, cloth, body, skinned, hidden }
        })
        .collect();
    let used: HashSet<&str> = RIGIDS.iter().flat_map(|k| list(fe, k)).filter_map(|c| names.get(num(c, "nNode"))).map(text).collect();
    let body = body_shapes(&phys).into_keys().map(|b| AddBody { used: used.contains(b.as_str()), bone: b }).collect();
    Ok(AddInfo { bones, body })
}

/// The vertex buffers of the meshes the game draws by default: LOD 0 of the default body group, without the
/// inflated forms. Meshes kept in other files have none here.
pub(crate) fn body_vertices(m: &Model) -> R<Vec<Vertices>> {
    let bad = |e: s2_model::Error| format!("this model's mesh does not read: {e}");
    let lods = m.lods().map_err(bad)?.mesh_masks;
    let groups = m.body_groups().map_err(bad)?;
    let shown = |i: usize| match groups.default_mask.filter(|&d| d != 0 && !groups.mesh_masks.is_empty()) {
        Some(d) => groups.mesh_masks.get(i).is_none_or(|m| m & d != 0),
        None => true,
    };
    let inflated = |i: usize| {
        m.mesh(i).is_some_and(|x| {
            let n = x.entry().name.to_ascii_lowercase();
            n == "inflated" || n.contains("viscous_ball")
        })
    };
    let mut out = Vec::new();
    for b in m.buffers().map_err(bad)? {
        let mesh = match b.at {
            BufferAt::List { mesh, list: BufferList::Vertex, .. } | BufferAt::Vbib { mesh, index: false, .. } => mesh,
            _ => continue,
        };
        if lods.get(mesh).is_some_and(|l| l & 1 != 0) && shown(mesh) && !inflated(mesh) {
            out.push(m.vertices(b.at).map_err(bad)?);
        }
    }
    Ok(out)
}

/// The bones the mesh moves with (none when no vertex says).
fn skinned_bones(verts: &[Vertices], names: &[String]) -> Option<HashSet<String>> {
    let mut ids: HashSet<usize> = HashSet::new();
    for v in verts {
        for i in 0..v.len() {
            ids.extend((0..v.influences).filter_map(|k| v.influence(i, k)).filter(|(_, w)| *w > 0.05).filter_map(|(b, _)| b));
        }
    }
    let out: HashSet<String> = ids.into_iter().filter_map(|i| names.get(i)).cloned().collect();
    (!out.is_empty()).then_some(out)
}

// ---- loosening the hair and skirts a model already has ----

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Hair,
    Cloth,
}
/// Hair or clothing, by the bone's name.
fn kind_of(n: &str) -> Option<Kind> {
    let n = n.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|x| n.contains(x));
    if n.starts_with('$') {
        None
    } else if any(&["hair", "braid", "pony", "pigtail", "fringe"]) {
        Some(Kind::Hair)
    } else if any(&["skirt", "dress", "coat", "cape", "cloak", "robe", "jacket", "apron", "flap", "scarf", "veil", "cloth"]) {
        Some(Kind::Cloth)
    } else {
        None
    }
}

fn floats(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().map(float).collect(),
        _ => vec![],
    }
}

/// Round shapes the cloth hits, in model space: both ends and the radius.
fn round_shapes(fe: &Value) -> Vec<([f64; 3], [f64; 3], f64)> {
    let at = |node: usize, s: &[f64]| -> Option<[f64; 3]> {
        let p = floats(list(fe, "m_InitPose").get(node)?);
        let [x, y, z, _, a, b, c, d] = p[..] else { return None };
        let r = rotate([a, b, c, d], [*s.first()?, *s.get(1)?, *s.get(2)?]);
        Some([r[0] + x, r[1] + y, r[2] + z])
    };
    let mut out = vec![];
    for c in list(fe, RIGIDS[0]) {
        let s: Vec<Vec<f64>> = list(c, "vSphere").iter().map(floats).collect();
        if let [a, b] = &s[..] {
            if let (Some(p), Some(q)) = (at(num(c, "nNode"), a), at(num(c, "nNode"), b)) {
                out.push((p, q, a[3].max(b[3])));
            }
        }
    }
    for c in list(fe, RIGIDS[1]) {
        let s = get(c, "vSphere").map(floats).unwrap_or_default();
        if let (Some(p), Some(r)) = (at(num(c, "nNode"), &s), s.get(3)) {
            out.push((p, p, *r));
        }
    }
    out
}

/// Two balls behind the pelvis that fill out the mesh's own backside, which the ragdoll's thin
/// pelvis shape leaves open: skirts sink into it otherwise.
fn add_hips(fe: &mut Value, verts: &[Vertices], names: &[String]) -> R<()> {
    let Some(node) = list(fe, "m_CtrlName").iter().position(|n| text(n).eq_ignore_ascii_case("pelvis")) else { return Ok(()) };
    if node >= num(fe, "m_nStaticNodes") || list(fe, RIGIDS[1]).iter().any(|s| num(s, "nNode") == node) {
        return Ok(());
    }
    let pose = list(fe, "m_InitPose").get(node).map(floats).unwrap_or_default();
    let [px, py, pz, _, a, b, c, d] = pose[..] else { return Ok(()) };
    let hip: HashSet<usize> = (0..names.len())
        .filter(|&i| {
            let n = names[i].to_lowercase();
            n.starts_with("pelvis") || n.starts_with("leg_upper") || n.contains("glute") || n.contains("butt")
        })
        .collect();
    // Points of the body itself around the pelvis, deepest behind first (heroes face +X).
    let mut back: Vec<[f64; 3]> = Vec::new();
    for v in verts {
        for (i, p) in v.positions.iter().enumerate() {
            let on: f32 = (0..v.influences).filter_map(|k| v.influence(i, k)).filter(|(b, _)| b.is_some_and(|b| hip.contains(&b))).map(|(_, w)| w).sum();
            let p = p.map(f64::from);
            let y = (p[1] - py).abs();
            if on > 0.6 && (pz - 8.0..pz + 2.0).contains(&p[2]) && (1.0..7.0).contains(&y) && p[0] < px {
                back.push(p);
            }
        }
    }
    if back.len() < 12 {
        return Ok(());
    }
    back.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let x = back[back.len() / 50];
    let deep: Vec<&[f64; 3]> = back.iter().filter(|p| p[0] < x[0] + 1.0).collect();
    let z = deep.iter().map(|p| p[2]).sum::<f64>() / deep.len() as f64;
    const SIZE: f64 = 4.2;
    for side in [-3.4, 3.4] {
        let w = [x[0] + SIZE - px, side, z - pz];
        let l = rotate([-a, -b, -c, d], w);
        arr(fe, RIGIDS[1])?.push(obj(vec![
            ("vSphere", fs(&[l[0], l[1], l[2], SIZE])),
            ("nNode", u(node)),
            ("nCollisionMask", u(15)),
            ("nVertexMapIndex", u(65535)),
            ("nFlags", u(0)),
        ]));
    }
    let n = list(fe, RIGIDS[1]).len();
    if let Some(last) = arr(fe, "m_RigidColliderPriorities")?.last_mut() {
        if num(last, "m_nSphereRigidIndex") == n - 2 {
            *slot(last, "m_nSphereRigidIndex")? = u(n);
        }
    }
    Ok(())
}

/// A hair or skirt bone held still by the animation although the bone above it swings: let it
/// swing too. Returns the node's new number.
fn unfreeze(fe: &mut Value, sk: &Skel, i: usize, parent: usize) -> R<()> {
    let (n, s) = (num(fe, "m_nNodeCount"), num(fe, "m_nStaticNodes"));
    let map: Vec<usize> = (0..n)
        .map(|j| {
            if j == i {
                s - 1
            } else if j > i && j < s {
                j - 1
            } else {
                j
            }
        })
        .collect();
    renumber(fe, &map, s, n, s - 1)?;
    let ropes = num(fe, "m_nRopeCount");
    for x in arr(fe, "m_Ropes")?.iter_mut().skip(ropes) {
        remap(x, &map);
    }
    *slot(fe, "m_nStaticNodes")? = u(s - 1);
    let (me, up) = (s - 1, map[parent]);
    grow_tree(fe, n - s, &[15])?;
    let d = n - s + 1;
    let like = up - (s - 1);
    for (key, v) in [("m_NodeCollisionRadii", f(1.0)), ("m_DynNodeFriction", f(0.0)), ("m_DynNodeVertexSet", u(1))] {
        let a = arr(fe, key)?;
        if a.len() == d {
            a[0] = a.get(like).cloned().filter(|x| !matches!(x, Value::Null)).unwrap_or(v);
        }
    }
    let wind = arr(fe, "m_DynNodeWindBases")?;
    if wind.len() == d {
        wind[0] = obj(vec![("nNodeX0", u(me)), ("nNodeX1", u(up)), ("nNodeY0", u(0)), ("nNodeY1", u(0))]);
    }
    let name = |k: usize| text(&list(fe, "m_CtrlName")[k]).to_string();
    let (a, b) = (pose(sk, &name(up))?.0, pose(sk, &name(me))?.0);
    let len = (0..3).map(|x| (a[x] - b[x]).powi(2)).sum::<f64>().sqrt();
    if len < 0.01 {
        return Err("two bones sit on the same spot".into());
    }
    arr(fe, "m_NodeInvMasses")?[me] = f(1.0 / (8.0 * len));
    arr(fe, "m_SkelParents")?[me] = Value::Int(up as i64);
    let w = 0.5;
    arr(fe, "m_Rods")?.push(obj(vec![
        ("nNode", us(&[me, up])),
        ("flMaxDist", f(len)),
        ("flMinDist", f(len)),
        ("flWeight0", f(w)),
        ("flRelaxationFactor", f(1.0)),
    ]));
    let four = |x: f64| fs(&[x; 4]);
    arr(fe, "m_SimdRods")?.push(obj(vec![
        ("nNode", Value::Array(vec![us(&[me; 4]), us(&[up; 4])])),
        ("f4MaxDist", four(len)),
        ("f4MinDist", four(len)),
        ("f4Weight0", four(w)),
        ("f4RelaxationFactor", four(1.0)),
    ]));
    // Which way the bones turn: like the model's other chains of this length.
    let twist = |o: usize, e: usize, t: f64, sw: f64| obj(vec![("nNodeOrient", u(o)), ("nNodeEnd", u(e)), ("flTwistRelax", f(t)), ("flSwingRelax", f(sw))]);
    let tw = arr(fe, "m_Twists")?;
    if tw.iter().any(|t| num(t, "nNodeOrient") == up) {
        for t in tw.iter_mut().filter(|t| num(t, "nNodeOrient") == up) {
            *slot(t, "flSwingRelax")? = f(0.0);
        }
        tw.push(twist(up, me, 0.382, 0.5));
        tw.push(twist(me, up, 0.618, 1.0));
    }
    Ok(())
}

/// Let the hair and skirts the model already has swing freely (`amount` 0 to 1): weaker pull to
/// the animation, no leash on how far they may stray from it, and thick enough to stay off the
/// body. `skip`: bones with added physics, which have settings of their own.
pub fn loosen(bytes: &[u8], amount: f64, skip: &HashSet<&str>, donors: &[Vec<u8>], out: Output) -> Result<Vec<u8>, Error> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    one_physics(bytes)?;
    let mut model = parse(bytes)?;
    let sk = Skel::read(&model)?;
    let mut doc = own_physics(&model)?.ok_or("this model has no physics")?;
    let mut phys = doc.to_value();
    let mut fe = match get(&phys, "m_pFeModel") {
        Some(x @ Value::Object(_)) => x.clone(),
        _ => return Ok(bytes.to_vec()),
    };
    let names = |fe: &Value| -> Vec<String> { list(fe, "m_CtrlName").iter().map(|n| text(n).to_string()).collect() };
    let (nodes, poses) = (names(&fe).len(), list(&fe, "m_InitPose"));
    if num(&fe, "m_nStaticNodes") > nodes || list(&fe, "m_NodeIntegrator").len() < nodes || poses.len() < nodes || poses.iter().any(|p| floats(p).len() < 3) {
        return Err("this model's physics is damaged: some of its bones have no rest pose".into());
    }
    let pick = |n: &str| if skip.contains(n) { None } else { kind_of(n) };
    // Bones left frozen in the middle of something that swings.
    loop {
        let (all, s) = (names(&fe), num(&fe, "m_nStaticNodes"));
        let held: HashSet<usize> = RIGIDS.iter().flat_map(|k| list(&fe, k)).map(|c| num(c, "nNode")).collect();
        let found = (num(&fe, "m_nRotLockStaticNodes")..s).find_map(|i| {
            if pick(&all[i]).is_none() || held.contains(&i) {
                return None;
            }
            let up = sk.names.get(sk.parents[sk.find(&all[i])?]?)?;
            let p = all.iter().position(|n| n == up).filter(|&p| p >= s)?;
            (pick(up).is_some() && list(&fe, "m_NodeInvMasses").get(i).is_some_and(|m| float(m) == 0.0)).then_some((i, p))
        });
        match found {
            Some((i, p)) => unfreeze(&mut fe, &sk, i, p)?,
            None => break,
        }
    }
    let (all, s) = (names(&fe), num(&fe, "m_nStaticNodes"));
    if !(s..all.len()).any(|i| pick(&all[i]).is_some()) {
        return Ok(bytes.to_vec());
    }
    add_hips(&mut fe, &body_vertices(&model)?, &sk.names)?;
    let shapes = round_shapes(&fe);
    let up: Vec<i64> = list(&fe, "m_SkelParents").iter().map(|p| int(p).unwrap_or(-1)).collect();
    let depth = |mut i: usize| {
        let mut n = 0;
        while i >= s && n < 64 {
            n += 1;
            match up.get(i).and_then(|&p| usize::try_from(p).ok()) {
                Some(p) => i = p,
                None => break,
            }
        }
        n
    };
    let below = |i: usize| {
        (s..all.len())
            .filter(|&j| {
                let (mut k, mut n) = (j, 0);
                while k != i && n < 64 {
                    n += 1;
                    match up.get(k).and_then(|&p| usize::try_from(p).ok()) {
                        Some(p) => k = p,
                        None => return false,
                    }
                }
                k == i
            })
            .map(depth)
            .max()
            .unwrap_or(1)
    };
    let l = amount.clamp(0.0, 1.0);
    let mut masks: Vec<usize> = Vec::new();
    for (i, name) in all.iter().enumerate().skip(s) {
        let Some(kind) = pick(name) else { continue };
        let (d, m) = (depth(i), below(i));
        let t = if m > 1 { (d as f64 - 1.0) / (m as f64 - 1.0) } else { 0.5 };
        let (top, tip, thick) = match kind {
            Kind::Hair => (0.5 - 0.3 * l, 0.33 - 0.3 * l, 2.0),
            Kind::Cloth => (0.55 - 0.3 * l, 0.4 - 0.3 * l, 4.0),
        };
        let (force, vertex) = goal(top + (tip - top) * t);
        let node = &mut arr(&mut fe, "m_NodeIntegrator")?[i];
        *slot(node, "flAnimationForceAttraction")? = f(force);
        *slot(node, "flAnimationVertexAttraction")? = f(vertex);
        let g = get(node, "flGravity").map_or(360.0, float);
        *slot(node, "flGravity")? = f(g.max(360.0));
        let p = floats(&list(&fe, "m_InitPose")[i]);
        let room = shapes.iter().map(|(a, b, r)| to_segment([p[0], p[1], p[2]], *a, *b) - r).fold(f64::INFINITY, f64::min);
        if room > 0.3 && room.is_finite() {
            if let Some(r) = arr(&mut fe, "m_NodeCollisionRadii")?.get_mut(i - s) {
                *r = f(float(r).max((0.8 * room).min(thick)).min(room));
            }
            masks.push(i - s);
        }
    }
    // They hit the body: in the collision tree, each of them and everything above it.
    let parents: Vec<usize> = list(&fe, "m_TreeParents").iter().map(|x| int(x).unwrap_or(65535) as usize).collect();
    let tree = arr(&mut fe, "m_TreeCollisionMasks")?;
    for leaf in masks {
        let (mut k, mut n) = (leaf, 0);
        while k < tree.len() && n < 64 {
            tree[k] = u(int(&tree[k]).unwrap_or(0) as usize | 15);
            k = parents.get(k).copied().unwrap_or(65535);
            n += 1;
        }
    }
    // The leash: as far as the chain can reach.
    let loose: HashSet<usize> = (s..all.len()).filter(|&i| pick(&all[i]).is_some()).collect();
    let reach = |i: usize| {
        let p = |k: usize| floats(&list(&fe, "m_InitPose")[k]);
        let (mut k, mut sum, mut n) = (i, 0.0, 0);
        while k >= s && n < 64 {
            let Some(q) = up.get(k).and_then(|&q| usize::try_from(q).ok()) else { break };
            let (a, b) = (p(k), p(q));
            sum += (0..3).map(|x| (a[x] - b[x]).powi(2)).sum::<f64>().sqrt();
            k = q;
            n += 1;
        }
        sum * 1.5
    };
    let reach: HashMap<usize, f64> = loose.iter().map(|&i| (i, reach(i))).collect();
    for e in arr(&mut fe, "m_AnimStrayRadii")? {
        let n = list(e, "nNode").first().and_then(int).unwrap_or(-1) as usize;
        if let Some(r) = reach.get(&n) {
            *slot(e, "flMaxDist")? = f(*r);
        }
    }
    for e in arr(&mut fe, "m_SimdAnimStrayRadii")? {
        let ids: Vec<i64> = match list(e, "nNode").first() {
            Some(Value::Array(a)) => a.iter().filter_map(int).collect(),
            _ => continue,
        };
        let mut d = floats(get(e, "flMaxDist").unwrap_or(&Value::Null));
        for (x, n) in d.iter_mut().zip(ids) {
            if let Some(r) = reach.get(&(n as usize)) {
                *x = *r;
            }
        }
        *slot(e, "flMaxDist")? = fs(&d);
    }
    let nodes = all.len();
    *slot(&mut phys, "m_pFeModel")? = fe;
    let donors: Vec<Document> = donors.iter().filter_map(|d| phys_doc(d)).collect();
    shape_from(&mut doc, &donors);
    model.set_physics(encode(&phys, &doc, out)?).map_err(|x| e(&x))?;
    let model = model.to_bytes().map_err(|x| e(&x))?;
    match read_back(&model)? {
        Some(b) if b.len() == nodes => Ok(model),
        _ => Err("the model does not read back with its loosened physics".into()),
    }
}

/// The simulated points that faces, bends or animated rods hold: what their mass does there is not known.
pub(crate) fn held_by_more(bytes: &[u8]) -> HashSet<usize> {
    let Some(fe) = fe_value(bytes) else { return HashSet::new() };
    fn all(v: &Value, out: &mut HashSet<usize>) {
        match v {
            Value::Array(a) => a.iter().for_each(|x| all(x, out)),
            v => out.extend(int(v).and_then(|i| usize::try_from(i).ok())),
        }
    }
    let mut out = HashSet::new();
    for e in ["m_Quads", "m_Tris", "m_KelagerBends", "m_SimdRodsAnim"].iter().flat_map(|k| list(&fe, k)) {
        if let Some(n) = get(e, "nNode") {
            all(n, &mut out);
        }
    }
    out
}

/// Leashes: which number in the file, the node it holds, and how far it may stray.
pub fn leashes(bytes: &[u8]) -> Vec<(Path, usize, f64)> {
    let Some(fe) = fe_value(bytes) else { return vec![] };
    let fe_list = |k: &str| Path::root().key("m_pFeModel").key(k);
    let mut out = vec![];
    for (i, e) in list(&fe, "m_AnimStrayRadii").iter().enumerate() {
        if let Some(n) = list(e, "nNode").first().and_then(int) {
            out.push((fe_list("m_AnimStrayRadii").index(i).key("flMaxDist"), n as usize, get(e, "flMaxDist").map_or(0.0, float)));
        }
    }
    for (i, e) in list(&fe, "m_SimdAnimStrayRadii").iter().enumerate() {
        if let Some(Value::Array(a)) = list(e, "nNode").first() {
            for (k, (n, d)) in a.iter().zip(floats(get(e, "flMaxDist").unwrap_or(&Value::Null))).enumerate() {
                out.push((fe_list("m_SimdAnimStrayRadii").index(i).key("flMaxDist").index(k), int(n).unwrap_or(-1) as usize, d));
            }
        }
    }
    out
}

#[cfg(any(test, feature = "testdata"))]
#[expect(clippy::unwrap_used, reason = "hand-made test files")]
pub mod testdata;
#[cfg(test)]
mod tests;
