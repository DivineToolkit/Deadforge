//! Physics (cloth, hair and jiggle) of a compiled model: read the `FeModel` the game simulates,
//! group its nodes into chains the user can tune, and write the tuned numbers back in place.
//!
//! Tuning only changes numbers (stiffness, gravity, collision size, weight, friction, collider
//! size), and adds a list of them only where the model has none because all were 0. New chains are built by `phys_add`, and tuned on top like the rest.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use s2_kv3::{Node, Number, Path, Typed, Val, WireType};
use s2_model::{FeModel, Limits};
use s2_vpk::Layers;
use serde::{Deserialize, Serialize};

use crate::phys_add::{self, AddChain, Output};
use crate::phys_joints::{self, JointSetting, Joints};
use crate::Error;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GroupSetting {
    /// Off = the chain follows the animation exactly (no sway).
    #[serde(default = "yes")]
    pub on: bool,
    /// Multipliers on the model's own values (1 = unchanged).
    #[serde(default = "one")]
    pub stiffness: f64,
    #[serde(default = "one")]
    pub gravity: f64,
    #[serde(default = "one")]
    pub radius: f64,
    #[serde(default = "one")]
    pub weight: f64,
    #[serde(default = "one")]
    pub friction: f64,
}
/// The model's own physics.
const AS_MADE: GroupSetting = GroupSetting { on: true, stiffness: 1.0, gravity: 1.0, radius: 1.0, weight: 1.0, friction: 1.0 };
fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct PhysSettings {
    /// Group id -> setting.
    #[serde(default)]
    pub groups: BTreeMap<String, GroupSetting>,
    /// Collider id (`cap:3`, `sph:0`) -> size multiplier.
    #[serde(default)]
    pub colliders: BTreeMap<String, f64>,
    /// Bones given physics they did not have, and body shapes they should hit.
    #[serde(default)]
    pub added: Vec<AddChain>,
    #[serde(default)]
    pub added_body: Vec<String>,
    /// How loose to make the hair and skirts the model already has (0 = as they are).
    #[serde(default)]
    pub loose: f64,
    /// Bone name -> what was set for that joint alone, over what its group has.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joints: BTreeMap<String, JointSetting>,
    /// Settings of the whole cloth model, by the names in [`PhysInfo::params`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model: BTreeMap<String, f64>,
}
impl PhysSettings {
    /// Changes the physics model itself, not only its numbers.
    pub fn builds(&self) -> bool {
        !self.added.is_empty() || !self.added_body.is_empty() || self.loose > 0.0
    }

    /// The game models [`build`] takes parts from; none when nothing is built.
    pub fn donors(&self, layers: &Layers) -> Vec<Vec<u8>> {
        if self.builds() {
            donor_models(layers.base().unwrap_or(layers.top()))
        } else {
            Vec::new()
        }
    }
}

#[derive(Serialize)]
pub struct PhysNode {
    name: String,
    /// Pinned to the body (driven by animation, not simulated).
    pinned: bool,
    /// Pinned, but turns toward the bone below it (the top of a chain).
    turns: bool,
    parent: i32,
    /// Source space (inches, Z up).
    pos: [f32; 3],
    rot: [f32; 4],
    inv_mass: f32,
    gravity: f32,
    damping: f32,
    anim_force: f32,
    anim_vertex: f32,
    radius: f32,
    friction: f32,
    mask: u32,
}

#[derive(Serialize)]
pub struct PhysGroup {
    id: String,
    label: String,
    /// "bones" (hair, earrings, skirt bones) or "cloth" (simulated mesh points).
    kind: String,
    /// The body bone the group hangs from.
    anchor: String,
    nodes: Vec<usize>,
}

#[derive(Serialize)]
pub struct PhysCollider {
    id: String,
    kind: String,
    node: usize,
    /// `[x, y, z, r]` local to `node` (a capsule has two).
    spheres: Vec<[f32; 4]>,
    mask: u32,
}

#[derive(Serialize)]
pub struct PhysInfo {
    path: String,
    nodes: Vec<PhysNode>,
    rods: Vec<(usize, usize, f32, f32, f32, f32)>,
    strays: Vec<(usize, f32, f32)>,
    reverse_offsets: Vec<(usize, usize, [f32; 3])>,
    twists: Vec<phys_add::Twist>,
    extra_iterations: u32,
    /// node, x0, x1, y0, y1, qAdjust: a bone's turn from four solved points.
    bases: Vec<(usize, usize, usize, usize, usize, [f32; 4])>,
    groups: Vec<PhysGroup>,
    /// node, spring, damping, angle limit (radians), arm length (inches, along the bone's X).
    jiggles: Vec<phys_add::Jiggle>,
    colliders: Vec<PhysCollider>,
    gravity_scale: f32,
    /// The settings of the whole cloth model that can be changed.
    params: BTreeMap<String, f64>,
    settings: PhysSettings,
    edited: bool,
    skipped: usize,
}

/// The donor models found in `archive`.
pub fn donor_models(archive: &s2_vpk::VpkArchive) -> Vec<Vec<u8>> {
    dl_data::newest().paths.physics.donors.iter().filter_map(|p| archive.get(p).and_then(|e| archive.read(e).ok())).collect()
}

pub fn build(mut bytes: Vec<u8>, s: &PhysSettings, donors: &[Vec<u8>], out: Output) -> Result<Vec<u8>, Error> {
    if !(s.added.is_empty() && s.added_body.is_empty()) {
        bytes = phys_add::add(&bytes, &s.added, &s.added_body, donors, out)?;
    }
    if s.loose > 0.0 {
        let skip = s.added.iter().flat_map(|c| &c.bones).map(String::as_str).collect();
        bytes = phys_add::loosen(&bytes, s.loose, &skip, donors, out)?;
    }
    Ok(bytes)
}

/// The cloth model in `bytes`; `None` when the model has none.
fn fe_read(bytes: &[u8]) -> Result<Option<FeModel>, String> {
    phys_add::parse(bytes)?.fe_model().map_err(|e| format!("this model's physics does not read: {e}"))
}

fn fe_of(bytes: &[u8]) -> Result<FeModel, String> {
    fe_read(bytes)?
        .ok_or_else(|| "This model has no physics (no cloth, hair or jiggle simulation). Only models compiled with physics can be tuned here.".to_string())
}

/// Driven by the body, not simulated (inverse mass 0).
fn pinned(fe: &FeModel, i: usize) -> bool {
    fe.node_inv_masses.get(i).is_none_or(|&m| m <= 0.0)
}

/// `earring_R_0` -> `earring_R`, `hair_a_12` -> `hair_a`.
fn chain_name(n: &str) -> String {
    let t = n.trim_end_matches(|c: char| c.is_ascii_digit());
    t.trim_end_matches('_').to_string()
}

fn nice(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}

/// The first pinned (body) node up the tree from `i`.
fn anchor_of(fe: &FeModel, i: usize) -> usize {
    let mut n = i;
    for _ in 0..fe.len() {
        if pinned(fe, n) {
            return n;
        }
        let p = fe.skel_parents.get(n).copied().unwrap_or(-1);
        if p < 0 || p as usize >= fe.len() || p as usize == n {
            return n;
        }
        n = p as usize;
    }
    n
}

fn groups_of(fe: &FeModel) -> Vec<PhysGroup> {
    let n = fe.len();
    let dynamic: Vec<usize> = (0..n).filter(|&i| !pinned(fe, i)).collect();
    let mut out: Vec<PhysGroup> = Vec::new();
    // Bones (named nodes) group by chain name.
    let mut by_chain: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut cloth: Vec<usize> = Vec::new();
    for &i in &dynamic {
        if fe.ctrl_name[i].starts_with('$') {
            cloth.push(i);
        } else {
            by_chain.entry(chain_name(&fe.ctrl_name[i])).or_default().push(i);
        }
    }
    for (name, nodes) in by_chain {
        let anchor = fe.ctrl_name[anchor_of(fe, nodes[0])].clone();
        out.push(PhysGroup { id: format!("b:{name}"), label: nice(&name), kind: "bones".into(), anchor, nodes });
    }
    // Cloth points: one group per connected piece (through rods).
    let mut uf: HashMap<usize, usize> = cloth.iter().map(|&i| (i, i)).collect();
    fn find(uf: &mut HashMap<usize, usize>, x: usize) -> usize {
        let p = uf[&x];
        if p == x {
            return x;
        }
        let r = find(uf, p);
        uf.insert(x, r);
        r
    }
    for r in &fe.rods {
        let [a, b] = r.node.map(usize::from);
        if uf.contains_key(&a) && uf.contains_key(&b) {
            let (a, b) = (find(&mut uf, a), find(&mut uf, b));
            if a != b {
                uf.insert(a, b);
            }
        }
    }
    let mut pieces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &i in &cloth {
        let r = find(&mut uf, i);
        pieces.entry(r).or_default().push(i);
    }
    let mut pieces: Vec<Vec<usize>> = pieces.into_values().collect();
    pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let many = pieces.len() > 1;
    for (k, nodes) in pieces.into_iter().enumerate() {
        // The body bones the piece hangs from, most used first.
        let mut votes: HashMap<usize, usize> = HashMap::new();
        for &i in &nodes {
            *votes.entry(anchor_of(fe, i)).or_default() += 1;
        }
        let mut votes: Vec<(usize, usize)> = votes.into_iter().collect();
        votes.sort_by_key(|(a, c)| (std::cmp::Reverse(*c), *a));
        let anchor = votes.iter().take(3).map(|(a, _)| fe.ctrl_name[*a].clone()).collect::<Vec<_>>().join(", ");
        let label = if many { format!("Cloth {}", k + 1) } else { "Cloth".to_string() };
        out.push(PhysGroup { id: format!("c:{}", k + 1), label, kind: "cloth".into(), anchor, nodes });
    }
    out
}

fn colliders_of(fe: &FeModel) -> Vec<PhysCollider> {
    let mut out = Vec::new();
    for (i, c) in fe.tapered_capsule_rigids.iter().enumerate() {
        let (node, mask) = (c.node.into(), c.collision_mask.into());
        out.push(PhysCollider { id: format!("cap:{i}"), kind: "capsule".into(), node, spheres: c.sphere.to_vec(), mask });
    }
    for (i, s) in fe.sphere_rigids.iter().enumerate() {
        out.push(PhysCollider { id: format!("sph:{i}"), kind: "sphere".into(), node: s.node.into(), spheres: vec![s.sphere], mask: s.collision_mask.into() });
    }
    out
}

/// A model without physics: nothing to tune, but bones can be given some.
fn no_physics(path: &str) -> PhysInfo {
    PhysInfo {
        path: path.to_string(),
        nodes: vec![],
        rods: vec![],
        strays: vec![],
        reverse_offsets: vec![],
        twists: vec![],
        extra_iterations: 0,
        bases: vec![],
        groups: vec![],
        jiggles: vec![],
        colliders: vec![],
        gravity_scale: 1.0,
        params: BTreeMap::new(),
        settings: PhysSettings::default(),
        edited: false,
        skipped: 0,
    }
}

/// The physics in `bytes`, with any added chains of `edit` already in them.
/// `saved`: the settings already kept for this model, and how many values they had to skip.
pub fn read_info(path: &str, bytes: &[u8], saved: Option<(&PhysSettings, usize)>) -> Result<PhysInfo, Error> {
    Ok(match fe_read(bytes)? {
        Some(fe) => info_of(path, bytes, &fe, saved),
        None => no_physics(path),
    })
}

fn info_of(path: &str, bytes: &[u8], fe: &FeModel, saved: Option<(&PhysSettings, usize)>) -> PhysInfo {
    let (locked, jiggles, twists) = phys_add::preview_extras(bytes);
    let is_jiggle = |i: usize| jiggles.iter().any(|j| j.node == i);
    let nodes = (0..fe.len())
        .map(|i| {
            let (pose, integ) = (&fe.init_pose[i], &fe.node_integrator[i]);
            PhysNode {
                name: fe.ctrl_name[i].clone(),
                // A jiggle bone stays where the body carries it and only turns.
                pinned: pinned(fe, i) || is_jiggle(i),
                turns: pinned(fe, i) && i >= locked,
                parent: fe.skel_parents[i].into(),
                pos: pose.position,
                rot: pose.rotation,
                inv_mass: fe.node_inv_masses[i],
                gravity: integ.gravity,
                damping: integ.point_damping,
                anim_force: integ.animation_force_attraction,
                anim_vertex: integ.animation_vertex_attraction,
                radius: fe.collision_radius(i).unwrap_or(0.0),
                friction: fe.friction(i).unwrap_or(0.0),
                mask: fe.collision_mask(i).map_or(0xFFFF, u32::from),
            }
        })
        .collect();
    let at = usize::from;
    PhysInfo {
        path: path.to_string(),
        nodes,
        rods: fe.rods.iter().map(|r| (at(r.node[0]), at(r.node[1]), r.min_dist, r.max_dist, r.relaxation_factor, r.weight0)).collect(),
        strays: fe.anim_stray_radii.iter().map(|r| (at(r.node[0]), r.max_dist, r.relaxation_factor)).collect(),
        reverse_offsets: fe.reverse_offsets.iter().map(|r| (at(r.bone_ctrl), at(r.target_node), r.offset)).collect(),
        twists,
        extra_iterations: fe.extra_iterations.into(),
        bases: fe.node_bases.iter().map(|b| (at(b.node), at(b.node_x[0]), at(b.node_x[1]), at(b.node_y[0]), at(b.node_y[1]), b.q_adjust)).collect(),
        groups: groups_of(fe)
            .into_iter()
            .filter_map(|mut g| {
                g.nodes.retain(|&i| !is_jiggle(i));
                (!g.nodes.is_empty()).then_some(g)
            })
            .collect(),
        jiggles: jiggles.clone(),
        colliders: colliders_of(fe),
        gravity_scale: fe.default_gravity_scale,
        params: params(fe),
        settings: saved.map(|(s, _)| s.clone()).unwrap_or_default(),
        edited: saved.is_some(),
        skipped: saved.map_or(0, |(_, n)| n),
    }
}

/// The model list's count of simulated points (0 without physics).
pub fn phys_dynamic(bytes: &[u8]) -> Result<usize, Error> {
    Ok(fe_read(bytes)?.map_or(0, |fe| (0..fe.len()).filter(|&i| !pinned(&fe, i)).count()))
}

/// More than one bone, so physics can be added to it.
pub fn bones_to_add_to(bytes: &[u8]) -> bool {
    s2_model::Model::parse_with(bytes, Limits::default().with_lenient(true)).and_then(|m| m.skeleton()).is_ok_and(|s| s.len() > 1)
}

/// A model to tune or add physics to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhysModel {
    pub path: String,
    /// Simulated points (0 = no physics).
    pub dynamic: usize,
    /// "mod" (in the opened VPK or replaced) or "game".
    pub origin: &'static str,
    /// The game's hero data names it as no hero's model: older, or a form of a hero.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub not_main: bool,
    /// Why the model is not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The model file of each hero, as the hero data names it. Empty when the data does not read.
fn hero_models(layers: &Layers) -> BTreeSet<String> {
    let data = layers.read(&dl_data::newest().paths.scripts.heroes).ok();
    let data = data.and_then(|b| Some(s2_resource::kv3::data_document(&b, Default::default()).ok()?.to_value()));
    let heroes = data.as_ref().and_then(|d| d.as_object()).unwrap_or_default().iter().filter(|(k, _)| k.starts_with("hero_"));
    heroes.filter_map(|(_, h)| dl_heroes::list::model_of(h)).collect()
}

/// `models/heroes_wip/geist/geist.vmdl_c`: a model that has the name of its hero folder.
fn named_as_its_folder(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() == 4 && path.starts_with("models/heroes") && parts[3].strip_suffix(".vmdl_c") == Some(parts[2])
}

/// The opened mod's own models and those of `edited`, plus with `game` the heroes' models from the game:
/// path, origin, and whether it is no hero's main model.
fn model_paths<'a>(layers: &Layers, edited: impl Iterator<Item = &'a String>, game: bool) -> Vec<(String, &'static str, bool)> {
    let own = layers.top().entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vmdl_c"));
    let mut seen = BTreeSet::new();
    let mut paths: Vec<_> = own.chain(edited.cloned()).filter(|p| seen.insert(p.clone())).map(|p| (p, "mod", false)).collect();
    if let Some(base) = layers.base().filter(|_| game) {
        let used = hero_models(layers);
        for p in base.entries().iter().map(|e| e.path()).filter(|p| !seen.contains(*p)) {
            if used.contains(p) {
                paths.push((p.to_owned(), "game", false));
            } else if named_as_its_folder(p) {
                paths.push((p.to_owned(), "game", !used.is_empty()));
            }
        }
    }
    paths
}

/// Models to tune or add physics to, each as `read` gives it: the mod's, those of `edited`, and with `game` the
/// heroes' models. One without physics is listed when it can be added to its bones.
pub fn list_models<'a>(layers: &Layers, edited: impl Iterator<Item = &'a String>, game: bool, read: impl Fn(&str) -> Option<Vec<u8>>) -> Vec<PhysModel> {
    let mut out = Vec::new();
    for (path, origin, not_main) in model_paths(layers, edited, game) {
        let Some(b) = read(&path) else { continue };
        match phys_add::one_physics(&b).and_then(|()| phys_dynamic(&b)) {
            Ok(dynamic) if dynamic > 0 || bones_to_add_to(&b) => out.push(PhysModel { path, dynamic, origin, not_main, error: None }),
            Ok(_) => {}
            Err(e) => out.push(PhysModel { path, dynamic: 0, origin, not_main, error: Some(e.into()) }),
        }
    }
    out.sort_by(|a, b| (a.origin, a.not_main, &a.path).cmp(&(b.origin, b.not_main, &b.path)));
    out
}

/// `m_pFeModel.<list>`, the start of every path tuning writes to.
fn fe_list(list: &str) -> Path {
    Path::root().key("m_pFeModel").key(list)
}

/// In `m_nDynamicNodeFlags`: a node is pulled to its animation, and one falls unlike the others usually do. The compiler sets
/// them from the nodes, and without the first the solver pulls in another way.
const PULLED: u32 = 0x80;
const OWN_GRAVITY: u32 = 0x800;

/// What tuning writes, and why some of what was asked for cannot be written.
#[derive(Default)]
struct Plan {
    edits: Vec<(Path, f64)>,
    left: Vec<&'static str>,
}

const NO_LEASH: &str = "this joint has no limit on how far it strays";
const FULL_PULL: &str = "this joint was made to follow its animation exactly: give it a goal strength below 1 to let it move";
const HELD_BY_MORE: &str = "the weight of a point that faces, bends or animated links hold too cannot be changed yet";
const NOT_KNOWN: &str = "what this setting of the whole model does in the game is not known yet";

/// The settings of the whole model whose effect in the solver is known: the page's name, the file's, and whether it is a count.
const PARAMS: [(&str, &str, bool); 4] = [
    ("gravity", "m_flDefaultGravityScale", false),
    ("iterations", "m_nExtraIterations", true),
    ("goal_iterations", "m_nExtraGoalIterations", true),
    ("local_drag", "m_flLocalDrag1", false),
];

/// What `fe` has for each of [`PARAMS`].
fn params(fe: &FeModel) -> BTreeMap<String, f64> {
    // 1.1 is shown as it was typed, not as the nearest number of the file.
    let short = |v: f32| v.to_string().parse().unwrap_or(f64::from(v));
    let values = [short(fe.default_gravity_scale), fe.extra_iterations.into(), fe.extra_goal_iterations.into(), short(fe.local_drag1)];
    PARAMS.iter().zip(values).map(|((name, ..), v)| (name.to_string(), v)).collect()
}

/// Every number to write for `settings` (only those that change).
fn plan(fe: &FeModel, groups: &[PhysGroup], s: &PhysSettings, held: &HashSet<usize>) -> Plan {
    let Plan { mut edits, mut left } = Plan::default();
    let changed = |a: f64, b: f64| (a - b).abs() > 1e-7 * (1.0 + a.abs());
    let joints = phys_joints::by_node(fe, &s.joints);
    let followers = usize::from(fe.first_position_driven_node);
    let mut flags = fe.dynamic_node_flags;
    let mut masses = Masses::default();
    for g in groups {
        let of_group = s.groups.get(&g.id);
        for &i in &g.nodes {
            let own = joints.get(&i);
            if of_group.is_none() && own.is_none() {
                continue;
            }
            let (gs, own) = (of_group.unwrap_or(&AS_MADE), own.cloned().unwrap_or_default());
            let n = &fe.node_integrator[i];
            let (anim_vertex, anim_force, gravity) = (n.animation_vertex_attraction as f64, n.animation_force_attraction as f64, n.gravity as f64);
            let integ = |f: &str| fe_list("m_NodeIntegrator").index(i).key(f);
            let times = |v: f64| (v * gs.stiffness).clamp(0.0, 1.0);
            let moves = own.simulate.unwrap_or(gs.on);
            let (force, vtx) = if moves { own.pull(times(anim_force), times(anim_vertex)) } else { (1.0, 1.0) };
            if own.simulate == Some(true) && force >= 1.0 && vtx >= 1.0 {
                left.push(FULL_PULL);
            }
            if changed(vtx, anim_vertex) {
                edits.push((integ("flAnimationVertexAttraction"), vtx));
            }
            if changed(force, anim_force) {
                edits.push((integ("flAnimationForceAttraction"), force));
                if force > 0.0 {
                    flags |= PULLED;
                }
            }
            // A bone that only follows its side nodes does not fall.
            let grav = own.gravity.filter(|_| i < followers).map_or(gravity * gs.gravity, |g| g * phys_joints::GRAVITY);
            if changed(grav, gravity) {
                edits.push((integ("flGravity"), grav));
                if changed(grav, phys_joints::GRAVITY) {
                    flags |= OWN_GRAVITY;
                }
            }
            let inv_mass = fe.node_inv_masses[i] as f64;
            let mass = own.mass.unwrap_or(gs.weight);
            if inv_mass > 0.0 && mass > 0.0 && changed(mass, 1.0) && i < followers {
                if held.contains(&i) {
                    left.push(HELD_BY_MORE);
                    masses.refused.insert(i);
                } else {
                    masses.times.insert(i, mass);
                    // The compiler squares the mass of a chain's joint here. Only hinges read this number.
                    let cloth = fe.ctrl_name[i].starts_with('$') && phys_joints::side_of(&fe.ctrl_name[i]).is_none();
                    edits.push((fe_list("m_NodeInvMasses").index(i), inv_mass / if cloth { mass } else { mass * mass }));
                }
            }
            if let Some(slot) = fe.dynamic_slot(i) {
                let radius = fe.collision_radius(i).unwrap_or(0.0) as f64;
                let r = own.radius.map_or(radius * gs.radius, |r| r.max(0.0));
                if changed(r, radius) {
                    edits.push((fe_list("m_NodeCollisionRadii").index(slot), r));
                }
                let friction = fe.friction(i).unwrap_or(0.0) as f64;
                let f = own.friction.unwrap_or(friction * gs.friction).clamp(0.0, 1.0);
                if changed(f, friction) {
                    edits.push((fe_list("m_DynNodeFriction").index(slot), f));
                }
            }
        }
    }
    edits.extend(shares(fe, &masses));
    if flags != fe.dynamic_node_flags {
        edits.push((fe_list("m_nDynamicNodeFlags"), f64::from(flags)));
    }
    for (id, &m) in &s.colliders {
        if (m - 1.0).abs() < 1e-6 {
            continue;
        }
        let (kind, idx) = id.split_once(':').unwrap_or(("", ""));
        let Ok(idx) = idx.parse::<usize>() else { continue };
        match kind {
            "cap" => {
                if let Some(c) = fe.tapered_capsule_rigids.get(idx) {
                    for (j, sp) in c.sphere.iter().enumerate() {
                        edits.push((fe_list("m_TaperedCapsuleRigids").index(idx).key("vSphere").index(j).index(3), sp[3] as f64 * m));
                    }
                }
            }
            "sph" => {
                if let Some(sp) = fe.sphere_rigids.get(idx) {
                    edits.push((fe_list("m_SphereRigids").index(idx).key("vSphere").index(3), sp.sphere[3] as f64 * m));
                }
            }
            _ => {}
        }
    }
    let links = links(fe, &joints);
    edits.extend(links.edits);
    left.extend(links.left);
    let now = params(fe);
    for (name, &v) in &s.model {
        let Some((_, key, whole)) = PARAMS.iter().find(|(n, ..)| n == name) else {
            left.push(NOT_KNOWN);
            continue;
        };
        // The file keeps the rounds in a byte.
        let v = if *whole { v.round().clamp(0.0, 255.0) } else { v };
        if now.get(name).is_some_and(|&n| changed(n, v)) {
            edits.push((fe_list(key), v));
        }
    }
    Plan { edits, left }
}

/// The ends of every rod, where its numbers are, and its place in a group of four; the solver reads the groups.
fn rod_ends(fe: &FeModel) -> impl Iterator<Item = (Path, Option<usize>, [usize; 2])> + '_ {
    let single = fe.rods.iter().enumerate().map(|(i, r)| (fe_list("m_Rods").index(i), None, r.node.map(usize::from)));
    let fours = fe.simd_rods.iter().enumerate();
    let fours = fours.flat_map(|(i, r)| (0..4).map(move |k| (fe_list("m_SimdRods").index(i), Some(k), [r.node[0][k], r.node[1][k]].map(usize::from))));
    single.chain(fours)
}

/// How many times as heavy each node gets, and the nodes that were to be but cannot.
#[derive(Default)]
struct Masses {
    times: HashMap<usize, f64>,
    refused: HashSet<usize>,
}

/// How the ends of each rod share its correction with `masses`. A rod to a node that was refused stays as it is.
fn shares(fe: &FeModel, masses: &Masses) -> Vec<(Path, f64)> {
    let mass = |i: usize| masses.times.get(&i).copied().unwrap_or(1.0);
    if masses.times.is_empty() {
        return Vec::new();
    }
    let was = fe.rods.iter().map(|r| r.weight0).chain(fe.simd_rods.iter().flat_map(|r| r.weight0));
    rod_ends(fe)
        .zip(was)
        .filter(|((.., ends), _)| !ends.iter().any(|e| masses.refused.contains(e)))
        .filter_map(|((at, four, [a, b]), was)| {
            let was = f64::from(was);
            let now = phys_joints::rod_share(was, mass(a), mass(b));
            let at = match four {
                Some(k) => at.key("f4Weight0").index(k),
                None => at.key("flWeight0"),
            };
            ((now - was).abs() > 1e-7).then_some((at, now))
        })
        .collect()
}

/// How firmly each rod holds its length, as `joints` set it.
fn links(fe: &FeModel, joints: &HashMap<usize, JointSetting>) -> Plan {
    let rods: Vec<_> = rod_ends(fe).collect();
    let ends: Vec<[usize; 2]> = rods.iter().map(|(.., ends)| *ends).collect();
    let (firm, left) = Joints::of(fe).firmness(&ends, joints);
    let was = fe.rods.iter().map(|r| r.relaxation_factor).chain(fe.simd_rods.iter().flat_map(|r| r.relaxation_factor));
    let edits = rods.into_iter().zip(firm).zip(was).filter_map(|(((at, four, _), firm), was)| {
        let at = match four {
            Some(k) => at.key("f4RelaxationFactor").index(k),
            None => at.key("flRelaxationFactor"),
        };
        firm.filter(|v| (v - f64::from(was)).abs() > 1e-7).map(|v| (at, v))
    });
    Plan { edits: edits.collect(), left }
}

/// Less stiffness also lets a part stray further from its animation.
fn leash_plan(fe: &FeModel, leashes: &[(Path, usize, f64)], groups: &[PhysGroup], s: &PhysSettings) -> Plan {
    let joints = phys_joints::by_node(fe, &s.joints);
    let Plan { edits: mut out, mut left } = Plan::default();
    let held: BTreeSet<usize> = leashes.iter().map(|(_, node, _)| *node).collect();
    left.extend(joints.iter().filter(|(i, j)| j.stray.is_some() && !held.contains(i)).map(|_| NO_LEASH));
    for (path, node, dist) in leashes {
        if let Some(far) = joints.get(node).and_then(|j| j.stray) {
            if (far - dist).abs() > 1e-7 * (1.0 + far.abs()) {
                out.push((path.clone(), far.max(0.0)));
            }
            continue;
        }
        let gs = groups.iter().find(|g| g.nodes.contains(node)).and_then(|g| s.groups.get(&g.id));
        if let Some(gs) = gs.filter(|g| g.on && g.stiffness < 0.999) {
            out.push((path.clone(), dist / gs.stiffness.max(0.1)));
        }
    }
    Plan { edits: out, left }
}

/// The lists that the compiler leaves out when every number in them is 0.
const LEFT_OUT: [&str; 2] = ["m_NodeCollisionRadii", "m_DynNodeFriction"];

/// `block` with each of those lists that `edits` write to and the model lacks: one 0 per simulated node, stored as the masses are.
fn with_lists(block: &[u8], fe: &FeModel, edits: &[(Path, f64)]) -> Result<Option<Vec<u8>>, String> {
    let empty = [fe.node_collision_radii.is_empty(), fe.dyn_node_friction.is_empty()];
    let wanted = |list: &str| edits.iter().any(|(p, _)| p.segs().starts_with(fe_list(list).segs()));
    let add: Vec<&str> = LEFT_OUT.into_iter().zip(empty).filter(|(list, empty)| *empty && wanted(list)).map(|(list, _)| list).collect();
    if add.is_empty() {
        return Ok(None);
    }
    let mut doc = phys_add::repaired(block)?;
    let like = doc.get(&fe_list("m_NodeInvMasses")).ok_or("this model's physics has no masses")?.ty;
    let len = fe.len() - usize::from(fe.static_nodes);
    for list in add {
        let zeros = Typed { elem: WireType::Double, flag: None, items: vec![Val::Double(0.0); len] };
        let node = Node::new(if like.is_typed_array() { like } else { WireType::ArrayTyped }, Val::Typed(zeros));
        let Some(fe) = phys_add::node_mut(&mut doc.root, "m_pFeModel") else { return Err("this model has no physics".into()) };
        match phys_add::node_mut(fe, list) {
            Some(old) => *old = node,
            None => match &mut fe.value {
                Val::Object(m) => m.push((list.into(), node)),
                _ => return Err("this model has no physics".into()),
            },
        }
    }
    doc.encode().map(Some).map_err(|e| e.to_string())
}

/// Patch every edit that can be patched; returns the block and how many had to be left out
/// (a path the block does not have, or a fraction for a whole-number field).
pub(crate) fn patch(block: &[u8], edits: &[(Path, f64)]) -> Result<(Vec<u8>, usize), String> {
    let mended = s2_kv3::mended(block).map_err(|e| e.to_string())?;
    let block = mended.as_deref().unwrap_or(block);
    let edits: Vec<(Path, Number)> = edits.iter().map(|(p, v)| (p.clone(), Number::Double(*v))).collect();
    let p = s2_kv3::patch::set_numbers(block, &edits).map_err(|e| e.to_string())?;
    Ok((p.bytes, p.skipped.len()))
}

#[derive(Serialize)]
pub struct PhysApplied {
    pub changed: usize,
    pub skipped: usize,
}

const UNNAMED: &str = "this model's block map names no physics, so the game simulates none";

fn nothing_changes(left: &[&'static str]) -> String {
    let why: BTreeSet<&str> = left.iter().copied().collect();
    let why: Vec<&str> = why.into_iter().collect();
    if why.is_empty() {
        return "None of these values can change in this model.".into();
    }
    format!("None of these values can change in this model: {}.", why.join("; "))
}

/// The model `phys_apply` keeps for `bytes` and `settings`; `None` drops the edit.
pub fn tune(bytes: Vec<u8>, settings: &PhysSettings, donors: &[Vec<u8>]) -> Result<Option<(Vec<u8>, PhysApplied)>, Error> {
    phys_add::one_physics(&bytes)?;
    let added = settings.builds();
    if !added && fe_read(&bytes)?.is_none() {
        let has_block = s2_resource::Resource::parse(&bytes).is_ok_and(|r| r.find(s2_resource::FourCC::PHYS).is_some());
        if has_block && phys_add::parse(&bytes)?.physics().is_none() {
            return Err(UNNAMED.into());
        }
        // Physics was added to a model without cloth of its own, and taken off again.
        return Ok(None);
    }
    let bytes = if added { build(bytes, settings, donors, Output::Kept)? } else { bytes };
    let fe = fe_of(&bytes)?;
    let groups = groups_of(&fe);
    let Plan { mut edits, mut left } = plan(&fe, &groups, settings, &phys_add::held_by_more(&bytes));
    let leashes = leash_plan(&fe, &phys_add::leashes(&bytes), &groups, settings);
    edits.extend(leashes.edits);
    left.extend(leashes.left);
    if edits.is_empty() {
        if !added && !left.is_empty() {
            return Err(nothing_changes(&left).into());
        }
        if added {
            let n = settings.added.iter().map(|c| c.bones.len()).sum::<usize>().max(1);
            return Ok(Some((bytes, PhysApplied { changed: n, skipped: left.len() })));
        }
        return Ok(None);
    }
    let mut model = s2_model::Model::parse_with(&bytes, Limits::default().with_lenient(true)).map_err(|e| e.to_string())?;
    let block = model.physics().ok_or(UNNAMED)?;
    let grown = with_lists(block, &fe, &edits)?;
    let (new_block, skipped) = patch(grown.as_deref().unwrap_or(block), &edits)?;
    let changed = edits.len() - skipped;
    if changed == 0 && !added {
        return Err(nothing_changes(&left).into());
    }
    let skipped = skipped + left.len();
    model.set_physics(new_block).map_err(|e| e.to_string())?;
    let out = model.to_bytes().map_err(|e| e.to_string())?;
    // Must read back with the same layout.
    let back = fe_read(&out)?.ok_or("tuned model does not read back")?;
    if back.len() != fe.len() || back.rods.len() != fe.rods.len() {
        return Err("tuned model does not read back the same".into());
    }
    Ok(Some((out, PhysApplied { changed, skipped })))
}

/// Ids of the physics groups of a model, for tests that tune every group.
#[cfg(any(test, feature = "testdata"))]
pub fn group_ids(bytes: &[u8]) -> Result<Vec<String>, Error> {
    Ok(groups_of(&fe_of(bytes)?).into_iter().map(|g| g.id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_resource::{FourCC, Resource};

    /// Which game models count as having bones to add physics to, in game build 27678042.
    #[test]
    #[ignore = "reads the installed game"]
    fn models_with_bones_are_the_ones_recorded() {
        let v = s2_vpk::VpkArchive::open("C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk").unwrap();
        let (mut many, mut names) = (0, 0);
        for e in v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
            let b = v.read(e).unwrap();
            if bones_to_add_to(&b) {
                (many, names) = (many + 1, crate::fnv(format!("{names:x} {}", e.path()).as_bytes()));
            }
        }
        assert_eq!((many, names), (265, 0x552d_3b2f_ec79_a1a7));
    }
    #[test]
    fn patch_writes_constants_and_skips_only_paths_the_block_lacks() {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
        let lz4 = Compression::Lz4 { frame_size: 16384 };
        // flGravity is 0.0, which the game stores as a constant with no bytes of its own.
        let integrator = Value::Array(vec![Value::Object(vec![("flGravity".into(), Value::Double(0.0))])]);
        let v = Value::Object(vec![("m_pFeModel".into(), Value::Object(vec![("m_NodeIntegrator".into(), integrator)]))]);
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: lz4, dict_id: 0 };
        let block = Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap();
        let gravity = fe_list("m_NodeIntegrator").index(0).key("flGravity");
        let (out, skipped) = patch(&block, &[(gravity.clone(), 360.0), (fe_list("m_NodeIntegrator").index(5).key("flGravity"), 1.0)]).unwrap();
        assert_eq!(skipped, 1);
        let d = s2_kv3::decode(&out).unwrap();
        assert_eq!((d.get(&gravity).and_then(|n| n.as_f64()), d.header.compression), (Some(360.0), lz4));
    }
    #[test]
    fn the_list_holds_the_mods_models_and_the_heroes_main_ones() {
        use crate::phys_add::testdata::{cut_model, small_model};
        let dir = std::env::temp_dir().join(format!("dl-model-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (own, pak) = (dir.join("own_dir.vpk"), dir.join("pak_dir.vpk"));
        let file = |p: &str, b: Vec<u8>| (p.to_string(), b);
        s2_vpk::write_vpk(&own, &[file("m/z.vmdl_c", small_model(1)), file("m/cut.vmdl_c", cut_model()), file("m/a.txt", vec![1])]).unwrap();
        let heroes =
            ["models/heroes_wip/hat/hat.vmdl_c", "models/heroes_wip/hat/hat_gun.vmdl_c", "models/heroes_wip/cap/cap.vmdl_c", "models/props/hat/hat.vmdl_c"];
        s2_vpk::write_vpk(&pak, &heroes.map(|p| file(p, small_model(1)))).unwrap();
        let open = |p| s2_vpk::VpkArchive::open(p).unwrap();
        let layers = Layers::new(open(&own), Some(open(&pak)));
        let edited = ["m/z.vmdl_c".to_string(), heroes[2].to_string(), "m/gone.vmdl_c".to_string()];
        let list = |game| list_models(&layers, edited.iter(), game, |p| layers.read(p).ok());
        let short = |l: &[PhysModel]| l.iter().map(|m| (m.path.clone(), m.origin, m.dynamic > 0, m.error.is_some())).collect::<Vec<_>>();
        let of_mod = [("m/cut.vmdl_c".into(), "mod", false, true), ("m/z.vmdl_c".into(), "mod", true, false), (heroes[2].into(), "mod", true, false)];
        assert_eq!(short(&list(false)), of_mod);
        let all = short(&list(true));
        drop(layers);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((&all[1..], &all[0]), (&of_mod[..], &(heroes[0].into(), "game", true, false)));
    }
    #[test]
    fn a_heros_model_is_the_one_the_hero_data_names() {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
        let object = |m: &[(&str, Value)]| Value::Object(m.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
        let hero = |m: &str| object(&[("m_strModelName", Value::String(m.into()))]);
        let data = object(&[
            ("generic", Value::Int(1)),
            ("hero_hat", hero("models/heroes_staging/Hat_v4/hat.vmdl")),
            ("hero_cap", hero("models/heroes_wip/cap/cap.vmdl")),
            ("hero_none", hero("")),
        ]);
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::None, dict_id: 0 };
        let mut script = s2_resource::ResourceBuf::new(0);
        script.push(FourCC::DATA, Document::new(header, Node::from_value(&data, Version::V5).unwrap()).encode().unwrap()).unwrap();
        let model = || crate::phys_add::testdata::small_model(1);
        let dir = std::env::temp_dir().join(format!("dl-model-named-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (own, pak) = (dir.join("own_dir.vpk"), dir.join("pak_dir.vpk"));
        s2_vpk::write_vpk(&own, &[("m/a.txt".to_string(), vec![1])]).unwrap();
        let (now, old, cap) = ("models/heroes_staging/hat_v4/hat.vmdl_c", "models/heroes_staging/hat/hat.vmdl_c", "models/heroes_wip/cap/cap.vmdl_c");
        let other = "models/heroes_staging/hat_v3/hat.vmdl_c";
        let mut files: Vec<_> = [now, old, cap, other].map(|p| (p.to_string(), model())).into();
        files.push((dl_data::newest().paths.scripts.heroes.clone(), script.encode()));
        s2_vpk::write_vpk(&pak, &files).unwrap();
        let open = |p| s2_vpk::VpkArchive::open(p).unwrap();
        let layers = Layers::new(open(&own), Some(open(&pak)));
        let list = list_models(&layers, std::iter::empty(), true, |p| layers.read(p).ok());
        drop(layers);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(list.iter().map(|m| (m.path.as_str(), m.not_main)).collect::<Vec<_>>(), [(now, false), (cap, false), (old, true)]);
    }
    #[test]
    fn only_added_physics_takes_parts_from_the_game() {
        assert!(!PhysSettings::default().builds());
        assert!(PhysSettings { loose: 0.5, ..Default::default() }.builds());
        let small = crate::phys_add::testdata::small_model(1);
        assert_eq!(build(small.clone(), &PhysSettings::default(), &[], Output::Preview).unwrap(), small);
    }
    #[test]
    fn joint_and_model_settings_are_kept_in_a_save() {
        let text = r#"{"groups":{},"colliders":{},"added":[],"added_body":[],"loose":0.0,"joints":{"a":{"bend":0.5}},"model":{"gravity":2.0}}"#;
        let s: PhysSettings = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&s).unwrap(), text);
    }

    fn joints(j: serde_json::Value) -> PhysSettings {
        serde_json::from_value(serde_json::json!({ "joints": j })).unwrap()
    }
    fn tuned(bytes: &[u8], s: &PhysSettings) -> (FeModel, PhysApplied) {
        let (out, a) = tune(bytes.to_vec(), s, &[]).unwrap().unwrap();
        (fe_of(&out).unwrap(), a)
    }
    fn refusal(bytes: &[u8], s: &PhysSettings) -> String {
        tune(bytes.to_vec(), s, &[]).map(|_| ()).unwrap_err().to_string()
    }

    #[test]
    fn a_joint_is_set_on_its_own_and_over_its_group() {
        use serde_json::json;
        let bytes = crate::phys_add::testdata::small_model(1);
        let mut s =
            joints(json!({ "skirt_1": { "goal_strength": 0.3, "goal_damping": 0.05, "gravity": -0.5, "radius": 2.5, "friction": 0.25, "stray": 9.0 } }));
        s.groups.insert("b:skirt".into(), GroupSetting { gravity: 3.0, radius: 7.0, on: false, ..AS_MADE });
        let off = tuned(&bytes, &s).0.node_integrator[1];
        assert_eq!((off.animation_force_attraction, off.gravity), (1.0, -180.0), "the part is off, the joint says nothing of that");
        s.joints.get_mut("skirt_1").unwrap().simulate = Some(true);
        let (fe, applied) = tuned(&bytes, &s);
        let n = &fe.node_integrator[1];
        assert!((n.animation_force_attraction - 0.027).abs() < 1e-6 && (n.animation_vertex_attraction - 0.470038).abs() < 2e-6, "{n:?}");
        assert_eq!((n.gravity, fe.collision_radius(1), fe.friction(1), fe.anim_stray_radii[0].max_dist), (-180.0, Some(2.5), Some(0.25), 9.0));
        assert_eq!((fe.dynamic_node_flags, applied.skipped), (0x2000 | PULLED | OWN_GRAVITY, 0));
        let fe = tuned(&bytes, &joints(json!({ "skirt_1": { "simulate": false, "goal_strength": 0.1 } }))).0;
        assert_eq!((fe.node_integrator[1].animation_force_attraction, fe.node_integrator[1].animation_vertex_attraction), (1.0, 1.0));
        assert!(tune(bytes.clone(), &joints(json!({ "tail_1": { "gravity": 0.0 } })), &[]).unwrap().is_none(), "a bone the model does not have");
        let e = refusal(&bytes, &joints(json!({ "skirt_1": { "bend": 0.5 } })));
        assert!(e.contains("not tied to another one"), "{e}");
        let whole = |name: &str, v: f64| PhysSettings { model: [(name.to_string(), v)].into(), ..Default::default() };
        assert_eq!(tuned(&bytes, &whole("gravity", 1.5)).0.default_gravity_scale, 1.5);
        assert_eq!(tuned(&bytes, &whole("iterations", 1000.0)).0.extra_iterations, 255);
        let e = refusal(&bytes, &whole("windage", 1.0));
        assert!(e.contains("not known yet"), "{e}");
    }

    /// Every cloth model of the installed game.
    fn game_cloth(mut each: impl FnMut(&str, &[u8], &FeModel)) {
        let v = s2_vpk::VpkArchive::open(GAME).unwrap();
        for e in v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
            let b = v.read(e).unwrap();
            if let Some(fe) = fe_read(&b).unwrap_or_default().filter(|f| !f.is_empty()) {
                each(e.path(), &b, &fe);
            }
        }
    }
    fn simulated(fe: &FeModel) -> std::ops::Range<usize> {
        usize::from(fe.static_nodes)..usize::from(fe.first_position_driven_node)
    }

    /// The same change to every joint of every cloth model of the game, read back; what was not asked for stays.
    #[test]
    #[ignore = "reads the installed game"]
    fn every_game_model_takes_pull_gravity_size_friction_and_leash() {
        let (mut models, mut no_radii, mut no_friction, mut no_pull, mut leashed, mut nodes) = (0, 0, 0, 0, 0, 0);
        game_cloth(|path, b, fe| {
            models += 1;
            let any = |fe: &FeModel, f: fn(&s2_model::FeNodeIntegrator) -> bool| fe.node_integrator[usize::from(fe.static_nodes)..].iter().any(f);
            let as_compiled = |fe: &FeModel| {
                let flag = |bit| fe.dynamic_node_flags & bit != 0;
                assert_eq!(flag(PULLED), any(fe, |n| n.animation_force_attraction > 0.0), "{path}: pull");
                assert_eq!(flag(OWN_GRAVITY), any(fe, |n| n.gravity != 360.0), "{path}: gravity");
            };
            as_compiled(fe);
            no_radii += usize::from(fe.node_collision_radii.is_empty());
            no_friction += usize::from(fe.dyn_node_friction.is_empty());
            no_pull += usize::from(fe.dynamic_node_flags & PULLED == 0);
            leashed += usize::from(!fe.anim_stray_radii.is_empty());
            let first = simulated(fe).next().unwrap();
            let set = JointSetting {
                goal_strength: Some(0.3),
                goal_damping: Some(0.05),
                gravity: Some(0.5),
                radius: Some(2.25),
                friction: Some(0.125),
                stray: Some(7.5),
                ..Default::default()
            };
            let one = PhysSettings { joints: [(fe.ctrl_name[first].clone(), set.clone())].into(), ..Default::default() };
            let all = PhysSettings { joints: fe.ctrl_name.iter().map(|n| (n.clone(), set.clone())).collect(), ..Default::default() };
            for s in [&one, &all] {
                let back = tuned(b, s).0;
                as_compiled(&back);
                let set = phys_joints::by_node(fe, &s.joints);
                for i in usize::from(fe.static_nodes)..fe.len() {
                    let (was, n) = (fe.node_integrator[i], back.node_integrator[i]);
                    let (r, f) = (back.collision_radius(i), back.friction(i));
                    if !set.contains_key(&i) {
                        assert_eq!((was, fe.collision_radius(i).or(r.map(|_| 0.0)), fe.friction(i).or(f.map(|_| 0.0))), (n, r, f), "{path} {i}");
                        continue;
                    }
                    nodes += 1;
                    assert!((n.animation_force_attraction - 0.027).abs() < 1e-6 && (n.animation_vertex_attraction - 0.470038).abs() < 2e-6, "{path} {i}");
                    assert_eq!((r, f), (Some(2.25), Some(0.125)), "{path} {i}");
                    assert_eq!(n.gravity, if simulated(fe).contains(&i) { 180.0 } else { was.gravity }, "{path} {i}");
                }
                for (r, was) in back.anim_stray_radii.iter().zip(&fe.anim_stray_radii) {
                    let wanted = if set.contains_key(&usize::from(r.node[0])) { 7.5 } else { was.max_dist };
                    assert!((r.max_dist - wanted).abs() < 1e-5, "{path}");
                }
                assert_eq!((&back.rods, &back.node_inv_masses, &back.init_pose), (&fe.rods, &fe.node_inv_masses, &fe.init_pose), "{path}");
            }
        });
        eprintln!("{models} models; without sizes {no_radii}, friction {no_friction}, pull {no_pull}; with a leash {leashed}; {nodes} nodes set");
        assert_eq!((models, no_radii, no_friction, no_pull, leashed), (89, 33, 48, 3, 40));
    }
    #[test]
    fn a_file_that_is_no_model_is_refused_with_why() {
        let e = tune(vec![0u8; 64], &PhysSettings::default(), &[]).map(|_| ()).unwrap_err();
        assert!(e.to_string().contains("does not read"), "{e}");
        assert!(group_ids(&[0u8; 64]).is_err());
    }
    /// Set DF_PHYS_MODEL to a .vmdl_c with cloth to run.
    #[test]
    fn tune_real_model() {
        let Ok(p) = std::env::var("DF_PHYS_MODEL") else { return };
        let bytes = std::fs::read(p).unwrap();
        let fe = fe_of(&bytes).unwrap();
        let groups = groups_of(&fe);
        for g in &groups {
            println!("{} | {} | {} nodes | on {}", g.id, g.label, g.nodes.len(), g.anchor);
        }
        let mut s = PhysSettings::default();
        for g in &groups {
            s.groups.insert(g.id.clone(), GroupSetting { on: true, stiffness: 2.0, gravity: 0.5, radius: 1.5, weight: 2.0, friction: 0.5 });
        }
        s.groups.get_mut(&groups[0].id).unwrap().on = false;
        s.colliders.insert("cap:0".into(), 1.3);
        let edits = plan(&fe, &groups, &s, &phys_add::held_by_more(&bytes)).edits;
        let res = Resource::parse(&bytes).unwrap();
        let (idx, block) = res.find(FourCC::PHYS).unwrap();
        let t = std::time::Instant::now();
        let (nb, skipped) = patch(block, &edits).unwrap();
        println!("edits {} skipped {} in {:?}", edits.len(), skipped, t.elapsed());
        let mut buf = res.to_buf();
        buf.replace(idx, nb).unwrap();
        let out = buf.encode();
        let back = fe_of(&out).unwrap();
        let g0 = &groups[0];
        let i = g0.nodes[0];
        let vtx = |f: &FeModel| f.node_integrator[i].animation_vertex_attraction;
        println!("node {} vtx {} -> {}", fe.ctrl_name[i], vtx(&fe), vtx(&back));
        let j = groups.last().unwrap().nodes[0];
        let (grav, r) = (|f: &FeModel| f.node_integrator[j].gravity, |f: &FeModel| f.collision_radius(j));
        println!("node {} grav {} -> {}, r {:?} -> {:?}", fe.ctrl_name[j], grav(&fe), grav(&back), r(&fe), r(&back));
        println!("cap0 r {} -> {}", fe.tapered_capsule_rigids[0].sphere[0][3], back.tapered_capsule_rigids[0].sphere[0][3]);
        assert_eq!(back.len(), fe.len());
        // the rest of the model is untouched
        assert!(s2_model::Model::parse(&out).is_ok());
    }
    /// Settings that touch every group and collider of `info`.
    fn every_group(info: &PhysInfo) -> PhysSettings {
        let mut s = PhysSettings::default();
        for (k, g) in info.groups.iter().enumerate() {
            s.groups.insert(g.id.clone(), GroupSetting { on: k > 0, stiffness: 0.5, gravity: 1.5, radius: 1.3, weight: 2.0, friction: 0.5 });
        }
        for c in &info.colliders {
            s.colliders.insert(c.id.clone(), 1.2);
        }
        s
    }

    fn new_plan(bytes: &[u8], s: &PhysSettings) -> Result<Vec<(String, f64)>, String> {
        let fe = fe_of(bytes)?;
        Ok(plan(&fe, &groups_of(&fe), s, &phys_add::held_by_more(bytes)).edits.into_iter().map(|(p, v)| (p.to_string(), v)).collect())
    }

    /// The physics settings of the first free bone pair, as the recorder picks it.
    fn first_free_pair(bytes: &[u8]) -> Option<PhysSettings> {
        let offer = serde_json::to_value(phys_add::offer(bytes).ok()?).ok()?;
        let bones = offer["bones"].as_array()?;
        let free = |x: &serde_json::Value| x["body"] == false && x["cloth"].is_null();
        let tip = bones.iter().find(|x| {
            let p = x["parent"].as_i64().unwrap_or(-1);
            p >= 0 && free(x) && free(&bones[p as usize]) && bones[p as usize]["pos"] != x["pos"]
        })?;
        let chain = serde_json::json!({ "bones": [bones[tip["parent"].as_i64()? as usize]["name"], tip["name"]] });
        Some(PhysSettings { added: vec![serde_json::from_value(chain).ok()?], ..Default::default() })
    }

    /// Every second joint of every cloth model of the game three times as heavy, and whole parts twice.
    #[test]
    #[ignore = "reads the installed game"]
    fn a_mass_reaches_the_rods_of_every_game_model() {
        let (mut models, mut able, mut heavy, mut kept, mut moved, mut parts, mut tied) = (0, 0, 0, 0, 0, 0, 0);
        game_cloth(|path, b, fe| {
            let held = phys_add::held_by_more(b);
            let free = |i: u16| simulated(fe).contains(&usize::from(i));
            able += usize::from(fe.rods.iter().any(|r| r.node.iter().all(|&i| free(i)) && r.node.iter().any(|&i| !held.contains(&usize::from(i)))));
            let joints = simulated(fe).step_by(2).map(|i| (fe.ctrl_name[i].clone(), JointSetting { mass: Some(3.0), ..Default::default() }));
            let s = PhysSettings { joints: joints.collect(), ..Default::default() };
            let set = phys_joints::by_node(fe, &s.joints);
            let mass = |i: usize| if set.contains_key(&i) && simulated(fe).contains(&i) && !held.contains(&i) { 3.0f64 } else { 1.0 };
            let (back, applied) = match tune(b.to_vec(), &s, &[]) {
                Ok(made) => made.map(|(out, a)| (fe_of(&out).unwrap(), a)).unwrap(),
                Err(e) => {
                    assert!(e.to_string().contains(HELD_BY_MORE) && simulated(fe).step_by(2).all(|i| held.contains(&i)), "{path}: {e}");
                    return eprintln!("{path}: every chosen joint is held by more");
                }
            };
            kept += applied.skipped;
            for i in simulated(fe) {
                let cloth = fe.ctrl_name[i].starts_with('$') && phys_joints::side_of(&fe.ctrl_name[i]).is_none();
                let by = if cloth { mass(i) } else { mass(i).powi(2) };
                let (was, now) = (f64::from(fe.node_inv_masses[i]), f64::from(back.node_inv_masses[i]));
                assert!((was / by - now).abs() < 1e-6 * was, "{path} {i}: {was} {now}");
                heavy += usize::from(mass(i) > 1.0);
            }
            // w = 1 / mass: the odds of the two ends change as their masses do.
            let refused = |i: usize| set.contains_key(&i) && held.contains(&i);
            let check = |[a, b]: [usize; 2], was: f32, now: f32| {
                if refused(a) || refused(b) {
                    assert_eq!(was, now, "{path} {a} {b}");
                    return 0;
                }
                let (was, now) = (f64::from(was), f64::from(now));
                assert!((now * (1.0 - was) * mass(a) - was * (1.0 - now) * mass(b)).abs() < 1e-5, "{path} {a} {b}: {was} {now}");
                usize::from(was != now)
            };
            let mut here = 0;
            for (r, n) in fe.rods.iter().zip(&back.rods) {
                here += check(r.node.map(usize::from), r.weight0, n.weight0);
                assert_eq!((r.node, r.max_dist, r.relaxation_factor), (n.node, n.max_dist, n.relaxation_factor), "{path}");
            }
            for (r, n) in fe.simd_rods.iter().zip(&back.simd_rods) {
                for k in 0..4 {
                    check([r.node[0][k], r.node[1][k]].map(usize::from), r.weight0[k], n.weight0[k]);
                }
            }
            assert_eq!(both_rod_lists(&back), (true, true), "{path}");
            moved += here;
            models += usize::from(here > 0);
            let groups = groups_of(fe);
            parts += groups.len();
            // A part as a whole pulls otherwise only on points of other parts.
            tied += groups
                .iter()
                .filter(|g| {
                    fe.rods.iter().any(|r| r.node.iter().all(|&i| free(i)) && g.nodes.contains(&r.node[0].into()) != g.nodes.contains(&r.node[1].into()))
                })
                .count();
            let groups = groups.into_iter().map(|g| (g.id, GroupSetting { weight: 2.0, ..AS_MADE })).collect();
            if let Ok(Some((out, _))) = tune(b.to_vec(), &PhysSettings { groups, ..Default::default() }, &[]) {
                assert_eq!(fe_of(&out).unwrap().rods, fe.rods, "{path}: all alike");
            }
        });
        eprintln!("{models} models of {able} that have such rods, {heavy} heavy joints, {kept} left as they are, {moved} rods; {tied} of {parts} parts are tied to another");
        assert!(models >= 70 && tied > 0, "{models} {tied}");
    }

    /// Every joint of every cloth model of the game with links of its own firmness, in both lists of rods.
    #[test]
    #[ignore = "reads the installed game"]
    fn links_reach_both_rod_lists_of_every_game_model() {
        let (mut models, mut kinds, mut rods, mut tubes) = (0, [0; 3], 0, 0);
        game_cloth(|path, b, fe| {
            let all = |f: fn(f64) -> JointSetting, v: f64| PhysSettings {
                joints: simulated(fe).chain(usize::from(fe.first_position_driven_node)..fe.len()).map(|i| (fe.ctrl_name[i].clone(), f(v))).collect(),
                ..Default::default()
            };
            let set: [fn(f64) -> JointSetting; 3] = [
                |v| JointSetting { stretch: Some(v), ..Default::default() },
                |v| JointSetting { bend: Some(v), ..Default::default() },
                |v| JointSetting { torsion: Some(v), ..Default::default() },
            ];
            let mut any = false;
            for (k, f) in set.into_iter().enumerate() {
                let (out, applied) = match tune(b.to_vec(), &all(f, 0.375), &[]) {
                    Ok(Some(x)) => x,
                    Ok(None) => panic!("{path}: dropped"),
                    Err(e) => {
                        assert!(e.to_string().contains("None of these values"), "{path}: {e}");
                        continue;
                    }
                };
                let back = fe_of(&out).unwrap();
                assert_eq!(both_rod_lists(&back), (true, true), "{path}");
                for (r, was) in back.rods.iter().zip(&fe.rods) {
                    assert!(r.relaxation_factor == 0.375 || r.relaxation_factor == was.relaxation_factor, "{path}");
                    assert_eq!((r.node, r.weight0, r.max_dist, r.min_dist), (was.node, was.weight0, was.max_dist, was.min_dist), "{path}");
                    rods += usize::from(r.relaxation_factor == 0.375);
                }
                assert!(applied.changed > 0);
                kinds[k] += 1;
                any = true;
            }
            models += usize::from(any);
            let j = Joints::of(fe);
            tubes += usize::from(j.has_tubes());
        });
        eprintln!("{models} models with links to set: stretch {}, bend {}, torsion {}; {rods} rods; {tubes} with tubes", kinds[0], kinds[1], kinds[2]);
        assert!(kinds[0] >= 40, "{kinds:?}");
    }

    /// The settings of the whole model on every cloth model of the game.
    #[test]
    #[ignore = "reads the installed game"]
    fn every_game_model_takes_the_whole_models_settings() {
        let mut models = 0;
        game_cloth(|path, b, fe| {
            let set = [("gravity", 0.5), ("iterations", 2.4), ("goal_iterations", 3.0), ("local_drag", 0.25), ("world_radius", 4.0)];
            let s = PhysSettings { model: set.map(|(k, v)| (k.to_string(), v)).into(), ..Default::default() };
            let (back, applied) = tuned(b, &s);
            assert_eq!(params(&back).into_values().collect::<Vec<_>>(), [3.0, 0.5, 2.0, 0.25], "{path}: in the order of their names");
            assert_eq!((applied.changed, applied.skipped), (4, 1), "{path}");
            assert_eq!((back.add_world_collision_radius, &back.rods), (fe.add_world_collision_radius, &fe.rods), "{path}");
            let same = PhysSettings { model: params(fe), ..Default::default() };
            assert!(tune(b.to_vec(), &same, &[]).unwrap().is_none(), "{path}: its own values change nothing");
            models += 1;
        });
        assert_eq!(models, 89);
    }

    /// Each rod is in the groups of four, and each rod of a group is in the list, with the same numbers.
    fn both_rod_lists(fe: &FeModel) -> (bool, bool) {
        let key = |n: [u16; 2], v: [f32; 4]| (n, v.map(f32::to_bits));
        let one: BTreeSet<_> = fe.rods.iter().map(|r| key(r.node, [r.max_dist, r.min_dist, r.weight0, r.relaxation_factor])).collect();
        let fours = fe.simd_rods.iter();
        let four: BTreeSet<_> = fours
            .flat_map(|r| (0..4).map(move |k| key([r.node[0][k], r.node[1][k]], [r.max_dist[k], r.min_dist[k], r.weight0[k], r.relaxation_factor[k]])))
            .collect();
        (one.is_subset(&four), four.is_subset(&one))
    }

    const GAME: &str = "C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk";

    #[test]
    #[ignore = "reads the installed game"]
    fn every_heros_named_model_is_in_the_list() {
        let dir = std::env::temp_dir().join(format!("dl-model-heroes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let own = dir.join("own_dir.vpk");
        s2_vpk::write_vpk(&own, &[("m/a.txt".to_string(), vec![1])]).unwrap();
        let open = |p: &std::path::Path| s2_vpk::VpkArchive::open(p).unwrap();
        let layers = Layers::new(open(&own), Some(open(GAME.as_ref())));
        let named = hero_models(&layers);
        let list = list_models(&layers, std::iter::empty(), true, |p| layers.read(p).ok());
        let there: Vec<_> = named.iter().filter(|p| layers.contains(p)).collect();
        for m in &list {
            eprintln!("{} {} {:?}", if m.not_main { "other" } else { "main " }, m.path, m.error);
        }
        eprintln!("named {}, not in the game: {:?}", named.len(), named.iter().filter(|p| !layers.contains(p)).collect::<Vec<_>>());
        drop(layers);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(there.len() > 30, "{}", there.len());
        for p in there {
            assert!(list.iter().any(|m| m.path == *p && !m.not_main), "{p}");
        }
    }

    /// Every game model's physics as the page shows it, every number tuning writes, and what the page shows of physics the app
    /// built. The checksums are of game build 27678042.
    #[test]
    #[ignore = "reads the installed game"]
    fn the_physics_page_reads_every_game_model_as_recorded() {
        let v = s2_vpk::VpkArchive::open(GAME).unwrap();
        let donors = donor_models(&v);
        let (mut models, mut cloth, mut nodes, mut groups, mut edits, mut built, mut empty) = (0, 0, 0, 0, 0, 0, 0);
        let mut points = 0;
        let mut sums = [0u64; 3];
        let mut sum = |k: usize, what: &str, x: &serde_json::Value| {
            sums[k] = crate::fnv(format!("{:x} {what} {x}", sums[k]).as_bytes());
        };
        let info = |p: &str, b: &[u8]| serde_json::to_value(read_info(p, b, None).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap();
        for e in v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
            let (p, b) = (e.path(), v.read(e).unwrap());
            if Resource::parse(&b).ok().and_then(|r| r.find(FourCC::PHYS).map(|_| ())).is_none() {
                continue;
            }
            models += 1;
            let read = read_info(p, &b, None).unwrap_or_else(|e| panic!("{p}: {e}"));
            empty += usize::from(fe_read(&b).is_ok_and(|f| f.is_some_and(|f| f.is_empty())));
            points += phys_dynamic(&b).unwrap();
            if !read.nodes.is_empty() {
                cloth += 1;
                nodes += read.nodes.len();
                groups += read.groups.len();
                let mut plan = new_plan(&b, &every_group(&read)).unwrap();
                // Newer than the recording.
                plan.retain(|(p, _)| !p.ends_with("m_nDynamicNodeFlags"));
                edits += plan.len();
                plan.sort_by(|a, b| a.0.cmp(&b.0));
                sum(1, p, &serde_json::json!(plan));
            }
            let mut shown = serde_json::to_value(&read).unwrap();
            // Newer than the recording.
            shown.as_object_mut().unwrap().remove("params");
            sum(0, p, &shown);
            // Physics the app builds on a hero's main model, read back by the page.
            let parts: Vec<&str> = p.split('/').collect();
            if parts.len() == 4 && parts[0] == "models" && parts[1].starts_with("heroes") && parts[3].strip_suffix(".vmdl_c") == Some(parts[2]) {
                let loose = PhysSettings { loose: 0.5, ..Default::default() };
                for s in first_free_pair(&b).into_iter().chain([loose]) {
                    let Ok(out) = build(b.clone(), &s, &donors, Output::Kept) else { continue };
                    built += 1;
                    // Without places and masses, which follow the toolkit's rounding.
                    let shown = info(p, &out);
                    sum(2, p, &serde_json::json!([shown["groups"], shown["rods"].as_array().map(Vec::len)]));
                    for n in shown["nodes"].as_array().unwrap() {
                        sum(2, "", &serde_json::json!([n["name"], n["pinned"], n["turns"], n["parent"], n["gravity"], n["anim_force"], n["anim_vertex"]]));
                    }
                }
            }
        }
        eprintln!("models {models}, with cloth {cloth} (and {empty} with an empty one), nodes {nodes}, moving {points}, groups {groups}, tune numbers {edits}, built {built}; {sums:#x?}");
        assert_eq!((models, cloth, empty, nodes, points, groups, edits, built), (4_810, 89, 0, 15_026, 12_753, 1_320, 57_228, 96));
        let recorded = [0xb844_7602_b937_4bd0, 0x8ca4_26dc_6c8d_8f1f, 0x640a_50fc_0d15_96c9];
        assert_eq!(sums, recorded, "what the page shows, what tuning writes, what it shows of built physics");
    }
}
