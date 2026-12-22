//! Physics (cloth, hair and jiggle) of a compiled model: read the `FeModel` the game simulates,
//! group its nodes into chains the user can tune, and write the tuned numbers back in place.
//!
//! Tuning only changes numbers that already exist (stiffness, gravity, collision size, weight,
//! friction, collider size). New chains are built by `phys_add`, and tuned on top like the rest.

use std::collections::{BTreeMap, HashMap};

use s2_kv3::{Number, Path};
use s2_model::{FeModel, Limits};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::phys_add::{self, AddChain, AddInfo, Output};
use super::{open_archive, AppState};
use dl_workspace::{Kind, View};

/// A tuned physics model kept until packed: the rebuilt file and the settings that made it.
#[derive(Clone)]
pub struct PhysEdit {
    pub bytes: dl_workspace::Blob,
    pub settings: PhysSettings,
    /// Values the file stores in a form that cannot change in place (left as they were).
    pub skipped: usize,
}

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
}
impl PhysSettings {
    /// Changes the physics model itself, not only its numbers.
    fn builds(&self) -> bool {
        !self.added.is_empty() || !self.added_body.is_empty() || self.loose > 0.0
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
    settings: PhysSettings,
    edited: bool,
    skipped: usize,
}

/// The model physics starts from: what the edits before physics made of it (a swap, the camera repair), else the VPK's.
fn model_of(v: &View, path: &str) -> Result<Vec<u8>, String> {
    v.below(Kind::Physics, path).map(Vec::from).map_err(|e| format!("{path}: {e}"))
}

/// Why physics was not tuned again.
pub(crate) enum NotTuned {
    /// The model could not be read just now.
    Unread(String),
    /// The settings no longer fit the model.
    NoFit(String),
}

/// Physics tuned with `settings` again, on the model as the edits before physics now leave it.
pub(crate) fn retune(v: &View, path: &str, settings: &PhysSettings) -> Result<Option<PhysEdit>, NotTuned> {
    let bytes = model_of(v, path).map_err(NotTuned::Unread)?;
    let donors = if settings.builds() { donor_models(v.layers().base().unwrap_or(v.layers().top())) } else { Vec::new() };
    Ok(tune(bytes, settings, &donors).map_err(NotTuned::NoFit)?.map(|(bytes, a)| PhysEdit {
        bytes: bytes.into(),
        settings: settings.clone(),
        skipped: a.skipped,
    }))
}

fn current_model(path: &str, state: &State<AppState>) -> Result<Vec<u8>, String> {
    model_of(&super::view(state)?, path)
}

/// The donor models found in `archive`.
pub(crate) fn donor_models(archive: &s2_vpk::VpkArchive) -> Vec<Vec<u8>> {
    dl_data::newest().paths.physics.donors.iter().filter_map(|p| archive.get(p).and_then(|e| archive.read(e).ok())).collect()
}

/// `bytes` with the added physics of `s` (if any), for reading only: nothing here is saved.
fn with_added(bytes: Vec<u8>, s: &PhysSettings, state: &State<AppState>) -> Result<Vec<u8>, String> {
    if !s.builds() {
        return Ok(bytes);
    }
    let layers = open_archive(state)?;
    build(bytes, s, &donor_models(layers.base().unwrap_or(layers.top())), Output::Preview)
}

pub(crate) fn build(mut bytes: Vec<u8>, s: &PhysSettings, donors: &[Vec<u8>], out: Output) -> Result<Vec<u8>, String> {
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
        settings: PhysSettings::default(),
        edited: false,
        skipped: 0,
    }
}

/// The physics in `bytes`, with any added chains of `edit` already in them.
pub(crate) fn read_info(path: &str, bytes: &[u8], edit: Option<&PhysEdit>) -> Result<PhysInfo, String> {
    Ok(match fe_read(bytes)? {
        Some(fe) => info_of(path, bytes, &fe, edit),
        None => no_physics(path),
    })
}

fn info_of(path: &str, bytes: &[u8], fe: &FeModel, edit: Option<&PhysEdit>) -> PhysInfo {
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
        settings: edit.map(|e| e.settings.clone()).unwrap_or_default(),
        edited: edit.is_some(),
        skipped: edit.map(|e| e.skipped).unwrap_or(0),
    }
}

/// The physics of a model, as the game has it (the original numbers) plus any saved tuning.
#[tauri::command(async)]
pub fn phys_read(path: String, state: State<AppState>) -> Result<PhysInfo, String> {
    let edit = state.edits().phys_edits.get(&path).cloned();
    let mut bytes = current_model(&path, &state)?;
    phys_add::one_physics(&bytes)?;
    if let Some(e) = &edit {
        bytes = with_added(bytes, &e.settings, &state)?;
    }
    read_info(&path, &bytes, edit.as_ref())
}

/// The physics with bones added (nothing is saved): for the live preview.
#[tauri::command(async)]
pub fn phys_preview(path: String, settings: PhysSettings, state: State<AppState>) -> Result<PhysInfo, String> {
    let bytes = current_model(&path, &state)?;
    phys_add::one_physics(&bytes)?;
    let bytes = with_added(bytes, &settings, &state)?;
    let edit = state.edits().phys_edits.get(&path).cloned();
    read_info(&path, &bytes, edit.as_ref())
}

/// The model's own bones and body shapes, to add physics to.
#[tauri::command(async)]
pub fn phys_bones(path: String, state: State<AppState>) -> Result<AddInfo, String> {
    phys_add::offer(&current_model(&path, &state)?)
}

#[derive(Serialize)]
pub struct PhysModel {
    path: String,
    /// Simulated points (0 = no physics).
    dynamic: usize,
    /// "mod" (in the opened VPK or replaced) or "game".
    origin: &'static str,
    /// Why the model is not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Models to tune or add physics to: the opened mod's own (and replaced ones), plus with `game` the
/// heroes' main models from the game.
#[tauri::command(async)]
pub fn phys_models(game: bool, state: State<AppState>) -> Result<Vec<PhysModel>, String> {
    let layers = open_archive(&state)?;
    let mut paths: Vec<(String, &'static str)> =
        layers.top().entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vmdl_c")).map(|p| (p, "mod")).collect();
    let edits = state.edits();
    for e in edits.model_edits.keys().chain(edits.phys_edits.keys()) {
        if !paths.iter().any(|(p, _)| p == e) {
            paths.push((e.clone(), "mod"));
        }
    }
    if game {
        if let Some(base) = layers.base() {
            for e in base.entries() {
                let p = e.path();
                if !p.starts_with("models/heroes") || !p.ends_with(".vmdl_c") || paths.iter().any(|(q, _)| q == p) {
                    continue;
                }
                // `models/heroes_wip/geist/geist.vmdl_c`: the hero's main model only.
                let parts: Vec<&str> = p.split('/').collect();
                if parts.len() == 4 && parts[3].strip_suffix(".vmdl_c") == Some(parts[2]) {
                    paths.push((p.to_owned(), "game"));
                }
            }
        }
    }
    let mut out = Vec::new();
    let v = super::view(&state)?;
    for (p, origin) in paths {
        if let Ok(b) = model_of(&v, &p) {
            if let Err(e) = phys_add::one_physics(&b) {
                out.push(PhysModel { path: p, dynamic: 0, origin, error: Some(e) });
                continue;
            }
            // Models without physics are listed too: it can be added to their bones.
            let dynamic = match phys_dynamic(&b) {
                Ok(n) => n,
                Err(e) => {
                    out.push(PhysModel { path: p, dynamic: 0, origin, error: Some(e) });
                    continue;
                }
            };
            if dynamic > 0 || bones_to_add_to(&b) {
                out.push(PhysModel { path: p, dynamic, origin, error: None });
            }
        }
    }
    out.sort_by(|a, b| (a.origin, &a.path).cmp(&(b.origin, &b.path)));
    Ok(out)
}

/// The model list's count of simulated points (0 without physics).
pub(crate) fn phys_dynamic(bytes: &[u8]) -> Result<usize, String> {
    Ok(fe_read(bytes)?.map_or(0, |fe| (0..fe.len()).filter(|&i| !pinned(&fe, i)).count()))
}

/// More than one bone, so physics can be added to it.
fn bones_to_add_to(bytes: &[u8]) -> bool {
    s2_model::Model::parse_with(bytes, Limits::default().with_lenient(true)).and_then(|m| m.skeleton()).is_ok_and(|s| s.len() > 1)
}

/// `m_pFeModel.<list>`, the start of every path tuning writes to.
fn fe_list(list: &str) -> Path {
    Path::root().key("m_pFeModel").key(list)
}

/// Every number to write for `settings` (only those that change).
fn plan(fe: &FeModel, groups: &[PhysGroup], s: &PhysSettings) -> Vec<(Path, f64)> {
    let mut edits = Vec::new();
    let changed = |a: f64, b: f64| (a - b).abs() > 1e-7 * (1.0 + a.abs());
    for g in groups {
        let Some(gs) = s.groups.get(&g.id) else { continue };
        for &i in &g.nodes {
            let n = &fe.node_integrator[i];
            let (anim_vertex, anim_force, gravity) = (n.animation_vertex_attraction as f64, n.animation_force_attraction as f64, n.gravity as f64);
            let integ = |f: &str| fe_list("m_NodeIntegrator").index(i).key(f);
            let vtx = if gs.on { (anim_vertex * gs.stiffness).clamp(0.0, 1.0) } else { 1.0 };
            if changed(vtx, anim_vertex) {
                edits.push((integ("flAnimationVertexAttraction"), vtx));
            }
            let force = if gs.on { (anim_force * gs.stiffness).clamp(0.0, 1.0) } else { 1.0 };
            if changed(force, anim_force) {
                edits.push((integ("flAnimationForceAttraction"), force));
            }
            let grav = gravity * gs.gravity;
            if changed(grav, gravity) {
                edits.push((integ("flGravity"), grav));
            }
            let inv_mass = fe.node_inv_masses[i] as f64;
            if inv_mass > 0.0 && gs.weight > 0.0 {
                let im = inv_mass / gs.weight;
                if changed(im, inv_mass) {
                    edits.push((fe_list("m_NodeInvMasses").index(i), im));
                }
            }
            if let Some(slot) = fe.dynamic_slot(i) {
                let radius = fe.collision_radius(i).unwrap_or(0.0) as f64;
                let r = radius * gs.radius;
                if changed(r, radius) {
                    edits.push((fe_list("m_NodeCollisionRadii").index(slot), r));
                }
                let friction = fe.friction(i).unwrap_or(0.0) as f64;
                let f = (friction * gs.friction).clamp(0.0, 1.0);
                if changed(f, friction) {
                    edits.push((fe_list("m_DynNodeFriction").index(slot), f));
                }
            }
        }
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
    edits
}

/// Less stiffness also lets a part stray further from its animation.
fn leash_plan(leashes: &[(Path, usize, f64)], groups: &[PhysGroup], s: &PhysSettings) -> Vec<(Path, f64)> {
    let mut out = Vec::new();
    for (path, node, dist) in leashes {
        let gs = groups.iter().find(|g| g.nodes.contains(node)).and_then(|g| s.groups.get(&g.id));
        if let Some(gs) = gs.filter(|g| g.on && g.stiffness < 0.999) {
            out.push((path.clone(), dist / gs.stiffness.max(0.1)));
        }
    }
    out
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
    changed: usize,
    skipped: usize,
}

const UNNAMED: &str = "this model's block map names no physics, so the game simulates none";

/// The model `phys_apply` keeps for `bytes` and `settings`; `None` drops the edit.
pub(crate) fn tune(bytes: Vec<u8>, settings: &PhysSettings, donors: &[Vec<u8>]) -> Result<Option<(Vec<u8>, PhysApplied)>, String> {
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
    let mut edits = plan(&fe, &groups, settings);
    edits.extend(leash_plan(&phys_add::leashes(&bytes), &groups, settings));
    if edits.is_empty() {
        if added {
            let n = settings.added.iter().map(|c| c.bones.len()).sum::<usize>().max(1);
            return Ok(Some((bytes, PhysApplied { changed: n, skipped: 0 })));
        }
        return Ok(None);
    }
    let mut model = s2_model::Model::parse_with(&bytes, Limits::default().with_lenient(true)).map_err(|e| e.to_string())?;
    let block = model.physics().ok_or(UNNAMED)?;
    let (new_block, skipped) = patch(block, &edits)?;
    let changed = edits.len() - skipped;
    if changed == 0 && !added {
        return Err("None of these values can change in this model.".into());
    }
    model.set_physics(new_block).map_err(|e| e.to_string())?;
    let out = model.to_bytes().map_err(|e| e.to_string())?;
    // Must read back with the same layout.
    let back = fe_read(&out)?.ok_or("tuned model does not read back")?;
    if back.len() != fe.len() || back.rods.len() != fe.rods.len() {
        return Err("tuned model does not read back the same".into());
    }
    Ok(Some((out, PhysApplied { changed, skipped })))
}

/// Write the tuned physics into the model (kept as an edit until packed). Settings at their
/// defaults remove the edit.
#[tauri::command(async)]
pub fn phys_apply(path: String, settings: PhysSettings, state: State<AppState>) -> Result<PhysApplied, String> {
    let of = state.mod_no();
    let bytes = current_model(&path, &state)?;
    let donors = if settings.builds() {
        let layers = open_archive(&state)?;
        donor_models(layers.base().unwrap_or(layers.top()))
    } else {
        Vec::new()
    };
    match tune(bytes, &settings, &donors)? {
        Some((bytes, applied)) => {
            let skipped = applied.skipped;
            super::put(&state, of, |e| e.phys_edits.insert(path, PhysEdit { bytes: bytes.into(), settings, skipped }))?;
            super::held(&state.preview_cache).clear();
            Ok(applied)
        }
        None => {
            super::put(&state, of, |e| e.phys_edits.remove(&path))?;
            super::held(&state.preview_cache).clear();
            Ok(PhysApplied { changed: 0, skipped: 0 })
        }
    }
}

/// Ids of the physics groups of a model, for tests that tune every group.
#[cfg(test)]
pub(crate) fn group_ids(bytes: &[u8]) -> Result<Vec<String>, String> {
    Ok(groups_of(&fe_of(bytes)?).into_iter().map(|g| g.id).collect())
}

#[tauri::command]
pub fn phys_revert(path: String, state: State<AppState>) -> Result<(), String> {
    super::put(&state, state.mod_no(), |e| e.phys_edits.remove(&path))?;
    super::held(&state.preview_cache).clear();
    Ok(())
}

#[tauri::command]
pub fn phys_edits(state: State<AppState>) -> Vec<String> {
    state.edits().phys_edits.keys().cloned().collect()
}

/// The model's own game animations (and bone constraints), for the live preview.
#[tauri::command(async)]
pub fn phys_clips(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    Ok(super::prepare(&state, &path)?.summary.clone())
}

/// One game animation of `path`: `u32 LE json_len`, the clip info as JSON, then a bones-only glb.
#[tauri::command(async)]
pub fn phys_clip_glb(path: String, index: usize, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let p = super::prepare(&state, &path)?;
    let clip = p.session(&state)?.clip_glb(index, &super::VpkResolver(super::view(&state)?)).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec(&clip.info).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(4 + json.len() + clip.glb.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&clip.glb);
    Ok(tauri::ipc::Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_resource::{FourCC, Resource};

    /// DF_GAME=1: which game models count as having bones to add physics to, in the game build of 2026-12.
    #[test]
    fn models_with_bones_are_the_ones_recorded() {
        if std::env::var("DF_GAME").is_err() {
            return;
        }
        let v = s2_vpk::VpkArchive::open("C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk").unwrap();
        let (mut many, mut names) = (0, 0);
        for e in v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
            let b = v.read(e).unwrap();
            if bones_to_add_to(&b) {
                (many, names) = (many + 1, crate::cache::fnv(format!("{names:x} {}", e.path()).as_bytes()));
            }
        }
        assert_eq!((many, names), (258, 0xbc3b_4987_4563_95f2));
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
    fn a_file_that_is_no_model_is_refused_with_why() {
        let e = tune(vec![0u8; 64], &PhysSettings::default(), &[]).map(|_| ()).unwrap_err();
        assert!(e.contains("does not read"), "{e}");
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
        let edits = plan(&fe, &groups, &s);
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
    /// Set DF_PHYS_DUMP to an output folder: writes Geist's physics JSON and preview glb.
    #[test]
    fn dump_for_ui_test() {
        let Ok(out) = std::env::var("DF_PHYS_DUMP") else { return };
        let game = "C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk";
        let layers = std::sync::Arc::new(s2_vpk::Layers::new(s2_vpk::VpkArchive::open(game).unwrap(), None));
        let path = &std::env::var("DF_PHYS_PATH").unwrap_or("models/heroes_wip/geist/geist.vmdl_c".into());
        let bytes = layers.read(path).unwrap();
        // DF_PHYS_ADD: settings JSON with physics to add, written as added.json.
        if let Ok(j) = std::env::var("DF_PHYS_ADD") {
            let s: PhysSettings = serde_json::from_str(&j).unwrap();
            let donors: Vec<Vec<u8>> = dl_data::newest().paths.physics.donors.iter().map(|p| layers.read(p).unwrap()).collect();
            let b = phys_add::add(&bytes, &s.added, &s.added_body, &donors, Output::Kept).unwrap();
            std::fs::write(format!("{out}/added.json"), serde_json::to_vec(&read_info(path, &b, None).unwrap()).unwrap()).unwrap();
            std::fs::write(format!("{out}/added.vmdl_c"), &b).unwrap();
        }
        std::fs::write(format!("{out}/geist_bones.json"), serde_json::to_vec(&phys_add::offer(&bytes).unwrap()).unwrap()).unwrap();
        std::fs::write(format!("{out}/geist_phys.json"), serde_json::to_vec(&read_info(path, &bytes, None).unwrap()).unwrap()).unwrap();
        let src = crate::VpkResolver(View::new(layers));
        let session = dl_preview::ModelSession::open(&bytes, path, &src).unwrap();
        std::fs::write(format!("{out}/geist.glb"), session.glb(&src, 512).unwrap()).unwrap();
        let sum = session.summary(&src);
        std::fs::write(format!("{out}/geist_clips.json"), serde_json::to_vec(&sum).unwrap()).unwrap();
        let mut n = 0;
        for c in &sum.clips {
            let l = c.name.to_lowercase();
            if (n < 12 || l == "primary_run_n" || l == "run_n")
                && (l.ends_with("run_n") || l.contains("run") || l.contains("walk") || l.contains("idle") || l.contains("jump"))
            {
                if l.contains("aim") {
                    continue;
                }
                if let Ok(g) = session.clip_glb(c.index, &src) {
                    std::fs::write(format!("{out}/clip_{}.glb", c.index), &g.glb).unwrap();
                    println!("clip {} {}", c.index, c.name);
                    n += 1;
                }
            }
        }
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
        Ok(plan(&fe, &groups_of(&fe), s).into_iter().map(|(p, v)| (p.to_string(), v)).collect())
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

    const GAME: &str = "C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk";

    /// Every game model's physics as the page shows it, every number tuning writes, and what the page shows of physics the app
    /// built. The checksums are of the game build of 2026-12.
    #[test]
    #[ignore = "reads the installed game"]
    fn the_physics_page_reads_every_game_model_as_recorded() {
        let v = s2_vpk::VpkArchive::open(GAME).unwrap();
        let donors = donor_models(&v);
        let (mut models, mut cloth, mut nodes, mut groups, mut edits, mut built, mut empty) = (0, 0, 0, 0, 0, 0, 0);
        let mut points = 0;
        let mut sums = [0u64; 3];
        let mut sum = |k: usize, what: &str, x: &serde_json::Value| {
            sums[k] = crate::cache::fnv(format!("{:x} {what} {x}", sums[k]).as_bytes());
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
                edits += plan.len();
                plan.sort_by(|a, b| a.0.cmp(&b.0));
                sum(1, p, &serde_json::json!(plan));
            }
            sum(0, p, &serde_json::to_value(&read).unwrap());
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
        assert_eq!((models, cloth, empty, nodes, points, groups, edits, built), (4_806, 88, 0, 14_974, 12_707, 1_292, 57_823, 96));
        let recorded = [0xcdff_3513_8845_1a7f, 0x544b_e5cb_fb75_3eef, 0x640a_50fc_0d15_96c9];
        assert_eq!(sums, recorded, "what the page shows, what tuning writes, what it shows of built physics");
    }
}
