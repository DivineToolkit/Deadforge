//! Animation graph variations (`*.vnmgraph+<hero>.vnmgraph_c`).
//!
//! A hero's animation graph is shared; each hero ships a "variation" per sub-graph that lists
//! the clips it plays (`m_resources`, one per data slot). Clip nodes in the graph pick a slot by
//! index (`m_nDataSlotIdx`) and are named by `m_nodePaths`, e.g. `Hero_UI/Hero_Select/ui_hero_select`.
//! Swapping a clip means pointing a slot at another `.vnmclip` of the same skeleton.

use s2_kv3::Value as Kv;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

use crate::Error;

/// One clip slot of a graph variation.
#[derive(Debug, Clone, Serialize)]
pub struct GraphSlot {
    pub index: usize,
    /// Clip resource as the graph names it (`models/.../clips/x.vnmclip`).
    pub clip: String,
    /// Graph nodes that play this slot (their paths, e.g. `Hero_UI/Hero_Select/ui_hero_select`).
    pub used_by: Vec<String>,
    /// Whether the nodes playing this slot start over when the clip ends (else it holds the
    /// last frame).
    pub looping: bool,
    /// Other slots that loop or stop with this one: they are mixed by one blend.
    pub linked: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphInfo {
    pub variation: String,
    pub skeleton: String,
    pub slots: Vec<GraphSlot>,
}

fn decode(bytes: &[u8]) -> Result<Value, String> {
    dl_vfx::data_json(bytes, None)
}

/// Just the skeleton and variation id (cheap enough to run over every hero's main graph).
pub fn graph_skeleton(bytes: &[u8]) -> Option<(String, String)> {
    let v = decode(bytes).ok()?;
    Some((v.get("m_skeleton")?.as_str()?.to_string(), v.get("m_variationID")?.as_str()?.to_string()))
}

/// What a graph plays itself, and the graphs it hands over to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GraphLinks {
    pub skeleton: String,
    pub clips: usize,
    /// Each with the path of the node that plays it.
    pub graphs: Vec<(String, String)>,
}

pub fn graph_links(bytes: &[u8]) -> Result<GraphLinks, Error> {
    let doc = s2_resource::kv3::data_document(bytes, s2_kv3::DecodeOptions::default()).map_err(|e| e.to_string())?.to_value();
    let list = |k: &str| doc.get(k).and_then(Kv::as_array).unwrap_or_default();
    let resources = list("m_resources");
    let at = |of: &Kv, k: &str| of.get(k).and_then(Kv::as_f64).filter(|i| *i >= 0.0).map(|i| i as usize);
    let named = |s: &Kv| {
        let graph = resources.get(at(s, "m_dataSlotIdx")?)?.as_str()?.to_lowercase();
        let node = at(s, "m_nNodeIdx").and_then(|i| list("m_nodePaths").get(i)?.as_str()).unwrap_or("");
        graph.ends_with(".vnmgraph").then(|| (graph, node.to_string()))
    };
    Ok(GraphLinks {
        skeleton: doc.get("m_skeleton").and_then(Kv::as_str).unwrap_or("").to_string(),
        clips: resources.iter().filter_map(Kv::as_str).filter(|r| r.ends_with(".vnmclip")).count(),
        graphs: list("m_referencedGraphSlots").iter().filter_map(named).collect(),
    })
}

pub fn graph_info(bytes: &[u8]) -> Result<GraphInfo, Error> {
    let v = decode(bytes)?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let resources: Vec<String> =
        v.get("m_resources").and_then(|x| x.as_array()).map(|a| a.iter().map(|r| r.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
    let paths: Vec<&str> = v.get("m_nodePaths").and_then(|x| x.as_array()).map(|a| a.iter().map(|p| p.as_str().unwrap_or("")).collect()).unwrap_or_default();
    let mut slots: Vec<GraphSlot> =
        resources.iter().enumerate().map(|(index, clip)| GraphSlot { index, clip: clip.clone(), used_by: vec![], looping: false, linked: vec![] }).collect();
    let nodes = v.get("m_nodes").and_then(|x| x.as_array()).map_or(&[][..], Vec::as_slice);
    for (i, n) in nodes.iter().enumerate() {
        let Some(slot) = n.get("m_nDataSlotIdx").and_then(|x| x.as_f64()) else { continue };
        if slot < 0.0 {
            continue;
        }
        if let Some(s) = slots.get_mut(slot as usize) {
            let name = paths.get(i).copied().unwrap_or("");
            if !name.is_empty() && !s.used_by.iter().any(|u| u == name) {
                s.used_by.push(name.to_string());
            }
        }
    }
    let blends = blends(nodes);
    for s in &mut slots {
        let (linked, _) = loop_group(nodes, &blends, s.index);
        s.linked = linked.into_iter().filter(|&o| o != s.index && o < resources.len()).collect();
        s.looping = loops(nodes, &blends, s.index);
    }
    Ok(GraphInfo { variation: s("m_variationID"), skeleton: s("m_skeleton"), slots })
}

/// The slot of a clip node.
fn clip_slot(n: &Value) -> Option<usize> {
    n.get("m_bAllowLooping")?;
    n.get("m_nDataSlotIdx")?.as_f64().filter(|i| *i >= 0.0).map(|i| i as usize)
}

/// Every blend with all the nodes it mixes, itself included.
fn blends(nodes: &[Value]) -> Vec<(usize, BTreeSet<usize>)> {
    let blend = |n: &Value| n.get("m_sourceNodeIndices").is_some() && n.get("m_bAllowLooping").is_some();
    let under = |root: usize| {
        let (mut seen, mut next) = (BTreeSet::new(), vec![root]);
        while let Some(i) = next.pop() {
            let Some(n) = nodes.get(i).filter(|_| seen.insert(i)) else { continue };
            let sources = n.get("m_sourceNodeIndices").and_then(Value::as_array).into_iter().flatten();
            next.extend(sources.chain(n.get("m_nChildNodeIdx")).filter_map(Value::as_f64).filter(|c| *c >= 0.0).map(|c| c as usize));
        }
        seen
    };
    nodes.iter().enumerate().filter(|(_, n)| blend(n)).map(|(i, _)| (i, under(i))).collect()
}

/// The slots that loop together with `slot`, and the nodes that say so.
fn loop_group(nodes: &[Value], blends: &[(usize, BTreeSet<usize>)], slot: usize) -> (BTreeSet<usize>, BTreeSet<usize>) {
    let of = |i: &usize| nodes.get(*i).and_then(clip_slot);
    let mut slots = BTreeSet::from([slot]);
    let mut hits: BTreeSet<usize> = (0..nodes.len()).filter(|i| of(i) == Some(slot)).collect();
    loop {
        let before = (slots.len(), hits.len());
        for (_, tree) in blends {
            if tree.iter().filter_map(of).any(|s| slots.contains(&s)) {
                slots.extend(tree.iter().filter_map(of));
                hits.extend(tree.iter().filter(|&&i| nodes.get(i).is_some_and(|n| n.get("m_bAllowLooping").is_some())));
            }
        }
        if before == (slots.len(), hits.len()) {
            return (slots, hits);
        }
    }
}

/// Whether the game starts the slot over: a blend keeps its own time, so the outermost one above a clip decides.
fn loops(nodes: &[Value], blends: &[(usize, BTreeSet<usize>)], slot: usize) -> bool {
    let flag = |i: usize| nodes.get(i).and_then(|n| n.get("m_bAllowLooping")).and_then(Value::as_bool).unwrap_or(false);
    let outer = |root: &usize| !blends.iter().any(|(other, tree)| other != root && tree.contains(root));
    (0..nodes.len()).filter(|&i| nodes.get(i).and_then(clip_slot) == Some(slot)).any(|i| {
        let mut over = blends.iter().filter(|(root, tree)| tree.contains(&i) && outer(root)).peekable();
        match over.peek() {
            Some(_) => over.any(|(root, _)| flag(*root)),
            None => flag(i),
        }
    })
}

/// `original` with `doc` as its DATA block, laid out Valve's way.
fn write_data(original: &[u8], doc: &s2_kv3::Document) -> Result<Vec<u8>, String> {
    let res = s2_resource::Resource::parse(original).map_err(|e| e.to_string())?;
    let mut buf = res.to_buf();
    buf.replace_kind(s2_resource::FourCC::DATA, doc.encode_kept(None).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(buf.encode())
}

/// Make data slot `slot` loop (or play once and hold the last frame): its clip nodes and every blend over
/// them, which takes the other slots of those blends along (`GraphSlot::linked`).
pub fn set_slot_looping(bytes: &[u8], slot: usize, on: bool) -> Result<Vec<u8>, Error> {
    let v = decode(bytes)?;
    let Some(list) = v.get("m_nodes").and_then(Value::as_array) else {
        return Err("graph has no nodes".into());
    };
    let (_, hits) = loop_group(list, &blends(list), slot);
    if hits.is_empty() {
        return Err("no clip node plays that slot".into());
    }
    let mut doc = s2_resource::kv3::data_document(bytes, Default::default()).map_err(|e| e.to_string())?;
    let nodes = s2_kv3::Path::root().key("m_nodes");
    for i in hits {
        doc.set_value(&nodes.clone().index(i).key("m_bAllowLooping"), &Kv::Bool(on)).map_err(|e| e.to_string())?;
    }
    Ok(write_data(bytes, &doc)?)
}

/// Point clips of a graph at others: `(old, new)` clip names as the graph stores them
/// (`models/.../x.vnmclip`). Every slot naming `old` changes, and the file's precache list
/// follows. Returns the new file.
pub fn swap_clips(bytes: &[u8], swaps: &[(String, String)]) -> Result<Vec<u8>, Error> {
    let map: Vec<(String, String)> = swaps.iter().filter(|(a, b)| !a.eq_ignore_ascii_case(b)).cloned().collect();
    if map.is_empty() {
        return Ok(bytes.to_vec());
    }
    Ok(repoint_refs(bytes, &map)?)
}

// Every DATA string naming an old resource names the new one; the reference list follows.
fn repoint_refs(bytes: &[u8], map: &[(String, String)]) -> Result<Vec<u8>, String> {
    use s2_resource::{rerl, FourCC};
    fn e(e: impl std::fmt::Display) -> String {
        e.to_string()
    }
    let res = s2_resource::Resource::parse(bytes).map_err(e)?;
    let (data_at, data) = res.find(FourCC::DATA).ok_or("resource has no DATA block")?;
    let mut doc = s2_kv3::decode(data).map_err(e)?;
    let fields: Vec<(s2_kv3::Path, String)> = doc.leaves().filter_map(|(path, n)| Some((path, n.as_str()?.to_owned()))).collect();
    let pairs: Vec<(String, String)> = map.iter().map(|(old, new)| (old.to_ascii_lowercase(), new.to_ascii_lowercase())).collect();
    let mut after: Vec<&str> = fields.iter().map(|(_, value)| value.as_str()).collect();
    let mut edits = Vec::new();
    for (old, new) in &pairs {
        let before = edits.len();
        for (i, (path, value)) in fields.iter().enumerate() {
            if value.eq_ignore_ascii_case(old) {
                after[i] = new;
                edits.push((path.clone(), new.clone()));
            }
        }
        if edits.len() == before {
            return Err(format!("resource reference not found in DATA: {old}"));
        }
    }
    for (path, new) in &edits {
        doc.set_str(path, new).map_err(e)?;
    }
    let mut buf = res.to_buf();
    buf.replace(data_at, doc.encode_kept(None).map_err(e)?).map_err(e)?;
    if let Some((at, block)) = res.find(FourCC::RERL) {
        let mut refs = rerl::read(block).map_err(e)?;
        for (old, new) in &pairs {
            rerl::repoint(&mut refs, old, new, after.iter().any(|v| v.eq_ignore_ascii_case(old)));
        }
        buf.replace(at, rerl::write(&refs)).map_err(e)?;
    }
    Ok(buf.encode())
}

#[derive(Debug, Clone, Serialize)]
pub struct ClipMeta {
    pub duration: f32,
    pub frames: u32,
    pub additive: bool,
    pub skeleton: String,
}

/// Length and kind of a compiled clip (`.vnmclip_c`).
pub fn clip_meta(bytes: &[u8]) -> Result<ClipMeta, Error> {
    let c = Clip::parse(bytes).map_err(e)?;
    Ok(ClipMeta { duration: c.duration(), frames: c.frame_count(), additive: c.is_additive(), skeleton: c.skeleton().to_string() })
}

/// The skeleton a compiled clip is made for, without reading its poses.
pub fn clip_skeleton(bytes: &[u8]) -> Option<String> {
    use s2_resource::{rerl, FourCC, Resource};
    let res = Resource::parse(bytes).ok()?;
    let refs = res.find(FourCC::RERL).and_then(|(_, b)| rerl::read(b).ok()).unwrap_or_default();
    let mut named = refs.into_iter().map(|r| r.name).filter(|n| n.ends_with(".vnmskel"));
    match (named.next(), named.next()) {
        (Some(one), None) => Some(one),
        _ => clip_meta(bytes).ok().map(|m| m.skeleton),
    }
}

// ---- Neck twist ------------------------------------------------------------------------------
//
// Some clips turn the head far from its rest pose relative to the neck (Holliday's hero-select
// clip: 79 degrees). Her scarf hides the twist; a custom model with a bare neck shows it wringing
// at one ring of vertices. `soften_neck` spreads that turn down over the neck and upper spine
// while keeping the head pointing the same way, and re-encodes the clip in place.

use s2_anim::{duration_for, rotation_difference, Clip, EmbeddedAnimations, EventKind, Transform};
use std::collections::HashMap;

pub use s2_anim::Skeleton as AnimSkeleton;
/// A rotation: x, y, z, w.
pub type AnimQuat = [f32; 4];

fn e(e: s2_anim::Error) -> String {
    e.to_string()
}

pub fn decode_skeleton(vnmskel_c: &[u8]) -> Result<AnimSkeleton, Error> {
    Ok(AnimSkeleton::parse(vnmskel_c).map_err(e)?)
}

/// The bone of this name in any spelling: some heroes have `Pelvis` or `Spine_1`.
fn bone_named(skel: &AnimSkeleton, name: &str) -> Option<usize> {
    skel.bones().iter().position(|b| b.name.eq_ignore_ascii_case(name))
}

/// Rest (bind) rotation of each bone, parent-relative, from a model's `m_modelSkeleton`; names in lower case.
pub fn rest_rotations(vmdl_c: &[u8]) -> Result<HashMap<String, AnimQuat>, Error> {
    let model = s2_model::Model::parse_with(vmdl_c, s2_model::Limits::default().with_lenient(true)).map_err(|e| e.to_string())?;
    Ok(model.skeleton().map_err(|e| e.to_string())?.into_iter().map(|b| (b.name.to_ascii_lowercase(), b.rotation)).collect())
}

fn qmul(a: AnimQuat, b: AnimQuat) -> AnimQuat {
    let turn = |rotation| Transform { rotation, ..Transform::IDENTITY };
    turn(a).then(&turn(b)).rotation
}
fn qconj([x, y, z, w]: AnimQuat) -> AnimQuat {
    [-x, -y, -z, w]
}
fn qnorm(q: AnimQuat) -> AnimQuat {
    let l = q.iter().map(|c| c * c).sum::<f32>().sqrt().max(1e-9);
    q.map(|c| c / l)
}
/// `t` of the way from no rotation to `q` (shortest path).
fn qscale(q: AnimQuat, t: f32) -> AnimQuat {
    let [x, y, z, w] = if q[3] < 0.0 { q.map(|c| -c) } else { q };
    let half = w.min(1.0).acos();
    let s = half.sin();
    if s < 1e-6 {
        return Transform::IDENTITY.rotation;
    }
    let h = half * t;
    qnorm([x / s * h.sin(), y / s * h.sin(), z / s * h.sin(), h.cos()])
}

/// How far the clip turns the head away from its rest pose relative to the neck, at most
/// (degrees). `None` for additive clips or when the skeleton has no head/neck.
pub fn head_turn(clip_bytes: &[u8], skel: &AnimSkeleton, rest: &HashMap<String, AnimQuat>) -> Option<f32> {
    let clip = Clip::parse(clip_bytes).ok().filter(|c| !c.is_additive())?;
    let (h, rh) = (bone_named(skel, "head")?, *rest.get("head")?);
    (0..clip.frame_count())
        .map(|f| Some(rotation_difference(clip.track_frame(h, f).ok()?.rotation, rh)))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .reduce(f32::max)
}

/// Spread the head's turn over head, neck and upper spine: the head keeps `keep` of its turn
/// away from rest, the neck takes the rest (and passes part of its own on to `spine_3`). The
/// head ends up facing the same way in every frame.
pub fn soften_neck(clip_bytes: &[u8], skel: &AnimSkeleton, rest: &HashMap<String, AnimQuat>, keep: f32) -> Result<Vec<u8>, Error> {
    let mut clip = Clip::parse(clip_bytes).map_err(e)?;
    if clip.is_additive() {
        return Err("additive clips are left alone".into());
    }
    let idx = |n: &str| bone_named(skel, n).filter(|&i| i < clip.tracks().len()).ok_or(format!("clip has no {n} track"));
    let (h, n, s) = (idx("head")?, idx("neck_0")?, idx("spine_3")?);
    let rest_of = |b: &str| rest.get(b).copied().ok_or(format!("model has no {b} bone"));
    let (rh, rn) = (rest_of("head")?, rest_of("neck_0")?);
    let mut frames = clip.frames().map_err(e)?;
    for f in &mut frames {
        let (qh, qn, qs) = (f[h].rotation, f[n].rotation, f[s].rotation);
        // head -> neck, keeping neck*head the same
        let new_h = qnorm(qmul(rh, qscale(qmul(qconj(rh), qh), keep)));
        let new_n = qnorm(qmul(qmul(qn, qh), qconj(new_h)));
        // neck -> spine_3, keeping spine*neck the same
        let new_n2 = qnorm(qmul(rn, qscale(qmul(qconj(rn), new_n), (1.0 + keep) / 2.0)));
        f[h].rotation = new_h;
        f[n].rotation = new_n2;
        f[s].rotation = qnorm(qmul(qmul(qs, new_n), qconj(new_n2)));
    }
    repose(&mut clip, &frames, &[h, n, s])?;
    Ok(clip.to_bytes().map_err(e)?)
}

// ---- Writing clips ---------------------------------------------------------------------------

/// Puts `frames` into the clip, where only the tracks `changed` differ from it. A channel that did not change keeps
/// its settings, and so its stored words.
fn repose(clip: &mut Clip, frames: &[Vec<Transform>], changed: &[usize]) -> Result<(), String> {
    let before = clip.frames().map_err(e)?;
    let column: Vec<Vec<Transform>> = frames.iter().map(|f| changed.iter().map(|&t| f[t]).collect()).collect();
    let fresh = s2_anim::compress(&column).map_err(e)?;
    let mut tracks = clip.tracks().to_vec();
    for (new, &t) in fresh.iter().zip(changed) {
        let kept = |same: fn(&Transform, &Transform) -> bool| before.len() == frames.len() && before.iter().zip(frames).all(|(a, b)| same(&a[t], &b[t]));
        if !kept(|a, b| a.rotation == b.rotation) {
            (tracks[t].constant_rotation, tracks[t].rotation_static) = (new.constant_rotation, new.rotation_static);
        }
        if !kept(|a, b| a.translation == b.translation) {
            (tracks[t].translation, tracks[t].translation_static) = (new.translation, new.translation_static);
        }
        if !kept(|a, b| a.scale == b.scale) {
            (tracks[t].scale, tracks[t].scale_static) = (new.scale, new.scale_static);
        }
    }
    let mut at = 0;
    for t in &mut tracks {
        t.read_offset = at;
        at += t.words() as i32;
    }
    clip.set_poses_with(frames, tracks).map_err(e)
}

fn inverse(t: &Transform) -> Transform {
    let turn = Transform { translation: [0.0; 3], scale: 1.0 / t.scale, rotation: qconj(t.rotation) };
    let back = turn.then(&Transform { translation: t.translation, ..Transform::IDENTITY }).translation;
    Transform { translation: back.map(|c| -c), ..turn }
}

/// The angle between two rotations.
fn angle(a: [f32; 4], b: [f32; 4]) -> f64 {
    let dot = |a: [f32; 4], b: [f32; 4]| (0..4).map(|k| f64::from(a[k]) * f64::from(b[k])).sum::<f64>();
    let long = (dot(a, a) * dot(b, b)).sqrt();
    if long > 0.0 {
        2.0 * (dot(a, b).abs() / long).min(1.0).acos()
    } else {
        0.0
    }
}

/// Whether a stored animation holds offsets from the rest pose. No flag says so: on bones that rest well away from
/// identity, the samples of an offset lie far nearer to identity than to the rest rotation.
pub fn holds_offsets(all: &EmbeddedAnimations, index: usize) -> bool {
    let Some(last) = all.animations().get(index).and_then(|a| a.frame_count.checked_sub(1)) else { return false };
    let (mut samples, mut to_identity, mut to_rest) = (0, 0.0, 0.0);
    for f in [0, last.div_ceil(2), last] {
        let Ok(pose) = all.frame(index, f) else { continue };
        for (bone, sample) in all.bones().iter().zip(&pose) {
            let rest = bone.pose.rotation;
            if let Some(q) = sample.rotation.filter(|_| rest[3].abs() < 0.97) {
                samples += 1;
                to_identity += angle(q, Transform::IDENTITY.rotation);
                to_rest += angle(q, rest);
            }
        }
    }
    samples >= 3 && to_identity < 0.5 * to_rest
}

/// Model-space rest rotations of bones listed parents first.
fn rest_turns(bones: impl Iterator<Item = (Option<usize>, AnimQuat)>) -> Vec<AnimQuat> {
    let mut out: Vec<AnimQuat> = Vec::new();
    for (parent, local) in bones {
        out.push(parent.and_then(|p| out.get(p)).map_or(local, |&up| qmul(up, local)));
    }
    out
}

/// Turn one of a model's embedded (old-format) animations into an AnimGraph2 clip for
/// `skel`, using `template` (any clip of that skeleton) for the file's references, its
/// legacy events and the place to stand. Bones the old animation lacks hold the skeleton's
/// reference pose. Stored offsets become an additive clip.
pub fn clip_from_embedded(template: &[u8], skel: &AnimSkeleton, vmdl_c: &[u8], name: &str) -> Result<Vec<u8>, Error> {
    let missing = || format!("the model has no animation named {name}");
    let old = EmbeddedAnimations::parse(vmdl_c).map_err(e)?.ok_or_else(missing)?;
    let at = old.find(name).ok_or_else(missing)?;
    let anim = &old.animations()[at];
    if anim.delta {
        return Err(format!("{name} only adds to another animation, so it can't play on its own").into());
    }
    let template = Clip::parse(template).map_err(e)?;
    let (keys, bones) = (old.bones(), skel.bones());
    let key_of: Vec<Option<usize>> = bones.iter().map(|b| keys.iter().position(|k| k.name.eq_ignore_ascii_case(&b.name))).collect();
    // Hangs from the same bone in both, below the root: the old local pose is the new one.
    let same_parent: Vec<bool> = bones
        .iter()
        .zip(&key_of)
        .map(|(b, k)| b.parent.filter(|&p| p > 0).zip(k.and_then(|k| keys[k].parent)).is_some_and(|(p, q)| key_of[p] == Some(q)))
        .collect();
    // The count is the file's own word, and every pose is kept.
    let size = u64::from(anim.frame_count) * (bones.len() * size_of::<Transform>()) as u64;
    if size > s2_anim::Limits::default().max_kv3_heap {
        return Err(format!("{name} has too many frames ({})", anim.frame_count).into());
    }
    let offsets = holds_offsets(&old, at);
    let (old_rest, new_rest) = if offsets {
        let mut new = rest_turns(bones.iter().map(|b| (b.parent, b.parent_space.rotation)));
        // The clip keeps its root still.
        if let Some(root) = bones.first() {
            let undo = qconj(root.parent_space.rotation);
            new = new.into_iter().map(|q| qmul(undo, q)).collect();
        }
        (rest_turns(keys.iter().map(|k| (k.parent, k.pose.rotation))), new)
    } else {
        Default::default()
    };
    let mut frames = Vec::with_capacity(anim.frame_count as usize);
    for f in 0..anim.frame_count {
        if offsets {
            let sample = old.frame(at, f).map_err(e)?;
            let frame = bones.iter().enumerate().map(|(i, b)| {
                // An additive clip keeps 0 where nothing is scaled; a stored offset keeps 1.
                let mut local = Transform { scale: 0.0, ..Transform::IDENTITY };
                let Some(k) = key_of[i].filter(|_| i > 0) else { return local };
                let s = &sample[k];
                local.rotation = s.rotation.map_or(local.rotation, qnorm);
                local.scale = s.scale.map_or(0.0, |s| s - 1.0);
                local.translation = s.position.unwrap_or_default();
                // The move is in the parent's frame, which the two skeletons may turn differently.
                if !same_parent[i] {
                    let was = keys[k].parent.map_or(Transform::IDENTITY.rotation, |p| old_rest[p]);
                    let is = b.parent.map_or(Transform::IDENTITY.rotation, |p| new_rest[p]);
                    let turn = Transform { rotation: qnorm(qmul(qconj(is), was)), ..Transform::IDENTITY };
                    local.translation = turn.then(&Transform { translation: local.translation, ..Transform::IDENTITY }).translation;
                }
                local
            });
            frames.push(frame.collect());
            continue;
        }
        let pose = old.pose(at, f).map_err(e)?;
        let (mut from, mut to): (Vec<Transform>, Vec<Transform>) = (Vec::new(), Vec::new());
        for (k, t) in keys.iter().zip(&pose) {
            from.push(k.parent.map_or(*t, |p| from[p].then(t)));
        }
        let mut frame = Vec::with_capacity(bones.len());
        for (i, b) in bones.iter().enumerate() {
            let mut local = match key_of[i] {
                // Old-format animations may carry an axis change in the root; clips keep it still at the origin.
                _ if i == 0 => Transform::IDENTITY,
                Some(k) if same_parent[i] => pose[k],
                Some(k) => b.parent.map_or(from[k], |p| inverse(&to[p]).then(&from[k])),
                None => b.parent_space,
            };
            local.rotation = qnorm(local.rotation);
            to.push(b.parent.map_or(local, |p| to[p].then(&local)));
            frame.push(local);
        }
        frames.push(frame);
    }
    if let Some(way) = frames.first().filter(|_| !offsets).map(|f| way_to(f, &template, skel)).transpose()?.flatten() {
        go(&mut frames, &way, skel);
    }
    let fps = if anim.fps > 0.0 { anim.fps } else { 30.0 };
    let mut clip = Clip::from_poses(&template, skel, &frames, duration_for(anim.frame_count, fps), offsets).map_err(e)?;
    // Sounds and footsteps belong to the template's own animation; menu clips use a legacy event to hold cloth still.
    clip.events_mut().extend(template.events().iter().filter(|x| matches!(x.kind, EventKind::Legacy { .. })).cloned());
    Ok(clip.to_bytes().map_err(e)?)
}

/// The turn about the vertical and the move that put `have` where `reference` stands at its first frame, with the
/// head at the same spot (menu cameras are framed for the clip they were made with). `None` without a pelvis.
fn way_to(have: &[Transform], reference: &Clip, skel: &AnimSkeleton) -> Result<Option<Transform>, String> {
    let Some(p) = bone_named(skel, "pelvis").filter(|_| !reference.is_additive()) else { return Ok(None) };
    let want = reference.frame(0).map_err(e)?;
    if have.len() != skel.bones().len() || want.len() != have.len() {
        return Err("this clip is made for another skeleton".into());
    }
    let model_space = |frame: &[Transform], bone: usize| {
        let (mut at, mut t) = (bone, frame[bone]);
        while let Some(up) = skel.bones()[at].parent {
            (at, t) = (up, frame[up].then(&t));
        }
        t
    };
    let (from, to) = (model_space(have, p), model_space(&want, p));
    let d = qmul(to.rotation, qconj(from.rotation));
    let mut way = Transform { rotation: qnorm([0.0, 0.0, d[2], d[3]]), ..Transform::IDENTITY };
    // Menu cameras frame the face; without a head the pelvis goes over the same spot, at its own height.
    let (a, b, axes) = match bone_named(skel, "head") {
        Some(h) => (model_space(have, h), model_space(&want, h), 3),
        None => (from, to, 2),
    };
    let turned = way.then(&a).translation;
    for k in 0..axes {
        way.translation[k] = b.translation[k] - turned[k];
    }
    Ok(Some(way))
}

/// Moves every bone that hangs from the root: the body, and what lies beside it (weapons, IK targets). Returns them.
fn go(frames: &mut [Vec<Transform>], way: &Transform, skel: &AnimSkeleton) -> Vec<usize> {
    let moved: Vec<usize> = (0..skel.bones().len()).filter(|&i| skel.bones()[i].parent == Some(0)).collect();
    for f in frames {
        // The move is in model space; these bones are posed in the root's.
        let way = inverse(&f[0]).then(way).then(&f[0]);
        for &i in &moved {
            f[i] = way.then(&f[i]);
            f[i].rotation = qnorm(f[i].rotation);
        }
    }
    moved
}

/// A copy of `clip_bytes` placed where `reference_bytes` stands (see `way_to`).
pub fn place_clip(clip_bytes: &[u8], reference_bytes: &[u8], skel: &AnimSkeleton) -> Result<Vec<u8>, Error> {
    let mut clip = Clip::parse(clip_bytes).map_err(e)?;
    if clip.is_additive() {
        return Err("additive clips are left where they are".into());
    }
    let mut frames = clip.frames().map_err(e)?;
    let reference = Clip::parse(reference_bytes).map_err(e)?;
    if let Some(way) = frames.first().map(|f| way_to(f, &reference, skel)).transpose()?.flatten() {
        let moved = go(&mut frames, &way, skel);
        repose(&mut clip, &frames, &moved)?;
    }
    Ok(clip.to_bytes().map_err(e)?)
}

/// Names, lengths (seconds) and whether it only adds motion, of a model's embedded (old-format) animations.
pub fn embedded_names(vmdl_c: &[u8]) -> Vec<(String, f32, bool)> {
    let old = EmbeddedAnimations::parse(vmdl_c).ok().flatten();
    let length = |a: &s2_anim::EmbeddedAnimation| if a.fps > 0.0 { duration_for(a.frame_count, a.fps) } else { 0.0 };
    old.iter().flat_map(|o| o.animations().iter().enumerate().map(move |(i, a)| (a.name.clone(), length(a), a.delta || holds_offsets(o, i)))).collect()
}

// ---- Menu camera repair ---------------------------------------------------------------------

const OFFSET_EPS: f32 = 1e-3;
const ROTATION_EPS: f32 = 1e-4;
const WEIGHT_EPS: f32 = 1e-4;

// client.dll reads the near, far and aim poses only after both pivots load near identity and off the origin.
const PIVOT_NOTE: &str = "the game uses this model's camera poses only when both pivots sit where it expects, so the third-person cameras may not apply";

fn far<const N: usize>(a: &[f32; N], b: &[f32; N], eps: f32) -> bool {
    a.iter().zip(b).any(|(x, y)| (x - y).abs() > eps)
}

fn is_pivot(name: &str) -> bool {
    name.eq_ignore_ascii_case("standing_pivot") || name.eq_ignore_ascii_case("crouching_pivot")
}

// Bones an attachment may follow: the skeleton's, else the meshes' own; `None` when they do not read.
fn bone_names(m: &s2_model::Model) -> Option<Vec<String>> {
    let mut names: Vec<String> = m.skeleton().ok()?.into_iter().map(|b| b.name).collect();
    if names.is_empty() {
        for mesh in m.meshes() {
            names.extend(mesh.skeleton().ok()?.bones.into_iter().map(|b| b.name));
        }
    }
    Some(names)
}

// As the attachment edit checks it: an empty name, or a model without bones, needs no bone.
fn has_bone(bones: &Option<Vec<String>>, b: &str) -> bool {
    b.is_empty() || bones.as_ref().is_some_and(|n| n.is_empty() || n.iter().any(|x| x == b))
}

fn no_bone(bones: &Option<Vec<String>>, b: &str) -> String {
    match bones {
        Some(_) => format!("the game's {b:?} is not in this model's skeleton"),
        None => "this model's skeleton could not be read".into(),
    }
}

fn kept_bone(bones: &Option<Vec<String>>, b: &str) -> String {
    format!("kept the mod's bone, {}", no_bone(bones, b))
}

// What could not be put back for one attachment, as the reply says it.
fn skipped_line(name: &str, notes: &[String]) -> String {
    let pivot = if is_pivot(name) { format!("; {PIVOT_NOTE}") } else { String::new() };
    format!("{name}: {}{pivot}", notes.join("; "))
}

// Notes per attachment name, in first-seen order.
#[derive(Default)]
struct Notes(Vec<(String, Vec<String>)>);

impl Notes {
    fn add(&mut self, name: &str, note: String) {
        match self.0.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) if !v.contains(&note) => v.push(note),
            Some(_) => {}
            None => self.0.push((name.to_string(), vec![note])),
        }
    }
}

// The game's attachment `want` for meshes that disagree. Where the mod's skeleton lacks the game's bone, the
// influence keeps the mod's bone of the first mesh: the engine's set is the first mesh's.
fn whole(want: &s2_model::Attachment, meshes: &[Vec<s2_model::Attachment>], bones: &Option<Vec<String>>, notes: &mut Notes) -> s2_model::Attachment {
    let name = want.key.as_str();
    let mine: Vec<&s2_model::Attachment> = meshes.iter().filter_map(|m| m.iter().find(|a| a.key.eq_ignore_ascii_case(name))).collect();
    let mut a = want.clone();
    let slots = mine.first().map_or(0, |m| m.influences.len());
    let mut k = 0;
    a.influences.retain(|i| {
        k += 1;
        let keep = k <= slots || has_bone(bones, &i.bone);
        if !keep {
            notes.add(name, format!("left out one part, {}", no_bone(bones, &i.bone)));
        }
        keep
    });
    for (k, i) in a.influences.iter_mut().enumerate() {
        if has_bone(bones, &i.bone) {
            continue;
        }
        notes.add(name, kept_bone(bones, &i.bone));
        let theirs: Vec<&str> = mine.iter().map(|m| m.influences.get(k).map_or("", |x| x.bone.as_str())).collect();
        let first = theirs.first().copied().unwrap_or_default();
        if theirs.iter().any(|b| *b != first) {
            notes.add(name, format!("the meshes followed different bones ({}); all now follow {first:?}", theirs.join(", ")));
        }
        i.bone = first.to_string();
    }
    a
}

// The edit that brings `have` to `want`, `None` when they already match.
fn camera_edit(k: usize, want: &s2_model::Influence, have: &s2_model::Influence) -> Option<s2_model::AttachmentEdit> {
    let e = s2_model::AttachmentEdit {
        influence: k,
        bone: (want.bone != have.bone).then(|| want.bone.clone()),
        offset: far(&want.offset, &have.offset, OFFSET_EPS).then_some(want.offset),
        rotation: far(&want.rotation, &have.rotation, ROTATION_EPS).then_some(want.rotation),
        ..Default::default()
    };
    (e.bone.is_some() || e.offset.is_some() || e.rotation.is_some()).then_some(e)
}

// Whether `have` is as `goal` (from [`whole`]) for the game's `want`; a bone the mod's skeleton lacks may be any.
fn is_back(have: &s2_model::Attachment, goal: &s2_model::Attachment, want: &s2_model::Attachment) -> bool {
    let same = |(g, h): (&s2_model::Influence, &s2_model::Influence)| {
        !far(&g.offset, &h.offset, OFFSET_EPS)
            && !far(&g.rotation, &h.rotation, ROTATION_EPS)
            && (g.weight - h.weight).abs() <= WEIGHT_EPS
            && g.root_transform == h.root_transform
            && (g.bone == h.bone || !want.influences.iter().any(|w| w.bone == g.bone))
    };
    have.ignore_rotation == goal.ignore_rotation && have.influences.len() == goal.influences.len() && goal.influences.iter().zip(&have.influences).all(same)
}

/// What the camera repair did to a mod model.
#[derive(Debug, Default, PartialEq)]
pub struct CameraRepair {
    /// The repaired file; `None` when nothing changed.
    pub bytes: Option<Vec<u8>>,
    pub repaired: Vec<String>,
    /// Camera points that could not be put back, and why.
    pub skipped: Vec<String>,
    /// What could not be checked.
    pub unread: Vec<String>,
}

/// Put the camera attachments of a mod model back where the game's model has them, one attachment at a time.
pub fn restore_menu_cameras(mod_vmdl: &[u8], game_vmdl: &[u8]) -> Result<CameraRepair, Error> {
    use s2_model::{Limits, Model};
    let lenient = Limits::default().with_lenient(true);
    let err = |e: s2_model::Error| e.to_string();
    let game = Model::parse_with(game_vmdl, lenient).map_err(err)?;
    let mut mine = Model::parse_with(mod_vmdl, lenient).map_err(err)?;
    let theirs = game.attachments().map_err(err)?;
    let mut out = CameraRepair::default();
    // The mod's own text decides which scene cameras the game reads; the game's names are kept too.
    let mut names: Vec<String> = Vec::new();
    for (who, m) in [("game's", &game), ("mod's", &mine)] {
        let cams = m.camera_attachments().map_err(err)?;
        if let Some(e) = cams.text_problem {
            out.unread.push(format!("scene cameras named in the {who} model text: not checked, {e}"));
        }
        for c in cams.attachments.into_iter().filter(|c| c.present) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&c.name)) {
                names.push(c.name);
            }
        }
    }
    let bones = bone_names(&mine);
    let of = |m: &Model| m.meshes().map(|x| x.attachments()).collect::<Result<Vec<Vec<s2_model::Attachment>>, _>>().map_err(err);
    let has = |m: &[s2_model::Attachment], name: &str| m.iter().any(|a| a.key.eq_ignore_ascii_case(name));
    let (meshes, stock) = (of(&mine)?, of(&game)?);
    let mut notes = Notes::default();
    for name in &names {
        let Some(want) = theirs.iter().find(|a| a.key.eq_ignore_ascii_case(name)) else {
            notes.add(name, "the game's model has none, so it stays as the mod has it".into());
            continue;
        };
        let mut edits = Vec::new();
        for have in meshes.iter().filter_map(|m| m.iter().find(|a| a.key.eq_ignore_ascii_case(name))) {
            for (k, (w, h)) in want.influences.iter().zip(&have.influences).enumerate() {
                if let Some(e) = camera_edit(k, w, h).filter(|e| !edits.contains(e)) {
                    edits.push(e);
                }
            }
        }
        let mut done = false;
        for e in &edits {
            let mut e = e.clone();
            if let Some(b) = e.bone.take_if(|b| !has_bone(&bones, b)) {
                notes.add(name, kept_bone(&bones, &b));
                if e.offset.is_none() && e.rotation.is_none() {
                    continue;
                }
            }
            match mine.set_attachment(name, &e) {
                Ok(()) => done = true,
                Err(s2_model::Error::AttachmentsDisagree(_)) => {
                    // Nothing was written yet: the whole attachment goes into every mesh.
                    notes.0.retain(|(n, _)| n != name);
                    match mine.put_attachment(&whole(want, &meshes, &bones, &mut notes)) {
                        Ok(()) => done = true,
                        Err(x) => notes.add(name, x.to_string()),
                    }
                    break;
                }
                Err(x) => notes.add(name, x.to_string()),
            }
        }
        if done {
            out.repaired.push(name.clone());
        }
    }
    // What the edits do not reach: points a mesh lacks, weights and the other switches.
    let now = of(&mine)?;
    for (name, want) in names.iter().filter_map(|n| Some((n, theirs.iter().find(|a| a.key.eq_ignore_ascii_case(n))?))) {
        let mut said = Notes::default();
        let goal = whole(want, &meshes, &bones, &mut said);
        // A mesh may lack it where one of the game's own does.
        let needed = stock.iter().all(|m| has(m, name)) || !now.iter().any(|m| has(m, name));
        let back = |m: &Vec<s2_model::Attachment>| m.iter().find(|a| a.key.eq_ignore_ascii_case(name)).map_or(!needed, |a| is_back(a, &goal, want));
        if !now.is_empty() && now.iter().all(back) {
            continue;
        }
        let failed = match mine.put_attachment(&goal) {
            Ok(()) => {
                if !out.repaired.contains(name) {
                    out.repaired.push(name.clone());
                }
                None
            }
            Err(_) if !now.iter().any(|m| has(m, name)) => Some("the mod has no such camera point, and it could not be added".to_string()),
            Err(x) => Some(x.to_string()),
        };
        for note in said.0.into_iter().flat_map(|(_, v)| v).chain(failed) {
            notes.add(name, note);
        }
    }
    out.bytes = if out.repaired.is_empty() { None } else { Some(mine.to_bytes().map_err(err)?) };
    let order = |n: &str| names.iter().position(|x| x.eq_ignore_ascii_case(n));
    out.repaired.sort_by_key(|n| order(n));
    notes.0.sort_by_key(|(n, _)| order(n));
    out.skipped.extend(notes.0.iter().map(|(n, v)| skipped_line(n, v)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
    use s2_resource::{rerl, FourCC, Resource, ResourceBuf};

    // An uncompressed v4 block holding `v`.
    fn kv3(v: &Value) -> Vec<u8> {
        let header = Header { version: Version::V4, format: Guid([7; 16]), compression: Compression::None, dict_id: 0 };
        Document::new(header, Node::from_value(v, Version::V4).unwrap()).encode().unwrap()
    }

    fn value_of(block: &[u8]) -> Value {
        s2_kv3::decode(block).unwrap().to_value()
    }

    fn clips(names: &[&str]) -> Value {
        Value::Object(vec![("m_resources".into(), Value::Array(names.iter().map(|n| Value::String(n.to_string())).collect()))])
    }

    fn graph(names: &[&str]) -> Vec<u8> {
        let mut graph = ResourceBuf::new(0);
        graph.push(FourCC::RERL, rerl::write(&names.iter().map(|n| rerl::ExtRef::named(n)).collect::<Vec<_>>())).unwrap();
        graph.push(FourCC::RED2, *b"red2").unwrap();
        graph.push(FourCC::DATA, kv3(&clips(names))).unwrap();
        graph.encode()
    }

    fn obj(members: Vec<(&str, Value)>) -> Value {
        Value::Object(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }
    fn arr<T>(items: impl IntoIterator<Item = T>, f: impl FnMut(T) -> Value) -> Value {
        Value::Array(items.into_iter().map(f).collect())
    }
    fn floats(v: &[f32]) -> Value {
        arr(v, |x| Value::Double(f64::from(*x)))
    }
    fn text(s: &str) -> Value {
        Value::String(s.into())
    }
    fn file(blocks: &[(FourCC, &Value)]) -> Vec<u8> {
        let mut buf = ResourceBuf::new(0);
        for (kind, v) in blocks {
            buf.push(*kind, kv3(v)).unwrap();
        }
        buf.encode()
    }

    /// A chain of bones that rest untouched.
    fn skeleton(names: &[&str]) -> Vec<u8> {
        let pose = || arr(names, |_| floats(&Transform::IDENTITY.to_floats()));
        let none = || Value::Array(vec![]);
        let skel = obj(vec![
            ("m_ID", text("models/a.vnmskel")),
            ("m_boneIDs", arr(names, |n| text(n))),
            ("m_parentIndices", arr(0..names.len() as i64, |i| Value::Int(i - 1))),
            ("m_parentSpaceReferencePose", pose()),
            ("m_modelSpaceReferencePose", pose()),
            ("m_numBonesToSampleAtLowLOD", Value::Int(names.len() as i64)),
            ("m_maskDefinitions", none()),
            ("m_secondarySkeletons", none()),
            ("m_floatChannelSets", none()),
            ("m_gameplayRelevantBoneIndices", none()),
            ("m_bIsPropSkeleton", Value::Bool(false)),
            ("m_nSpecialDependencyHash", Value::Int(0)),
        ]);
        file(&[(FourCC::DATA, &skel)])
    }

    /// A clip of one frame for `skeleton`, all bones at rest.
    fn still(bones: usize) -> Vec<u8> {
        let range = |start: f64| obj(vec![("m_flRangeStart", Value::Double(start)), ("m_flRangeLength", Value::Double(0.0))]);
        let track = |_| {
            obj(vec![
                ("m_translationRangeX", range(0.0)),
                ("m_translationRangeY", range(0.0)),
                ("m_translationRangeZ", range(0.0)),
                ("m_scaleRange", range(1.0)),
                ("m_nTrackReadOffset", Value::Int(0)),
                ("m_constantRotation", floats(&[0.0, 0.0, 0.0, 1.0])),
                ("m_bIsRotationStatic", Value::Bool(true)),
                ("m_bIsTranslationStatic", Value::Bool(true)),
                ("m_bIsScaleStatic", Value::Bool(true)),
            ])
        };
        let none = || Value::Array(vec![]);
        let rest = || floats(&Transform::IDENTITY.to_floats());
        let motion = obj(vec![
            ("m_transforms", Value::Array(vec![rest()])),
            ("m_nNumFrames", Value::Int(0)),
            ("m_flAverageLinearVelocity", Value::Double(0.0)),
            ("m_flAverageAngularVelocityRadians", Value::Double(0.0)),
            ("m_totalDelta", rest()),
        ]);
        let clip = obj(vec![
            ("m_skeleton", text("models/a.vnmskel")),
            ("m_nNumFrames", Value::UInt(1)),
            ("m_flDuration", Value::Double(0.0)),
            ("m_compressedPoseData", Value::Blob(Vec::new())),
            ("m_trackCompressionSettings", arr(0..bones, track)),
            ("m_compressedPoseOffsets", Value::Array(vec![Value::UInt(0)])),
            ("m_secondaryAnimations", none()),
            ("m_floatChannelData", none()),
            ("m_modelSpaceSamplingChain", none()),
            ("m_modelSpaceBoneSamplingIndices", none()),
            ("m_events", none()),
            ("m_syncTrack", obj(vec![("m_syncEvents", none()), ("m_nStartEventOffset", Value::Int(0))])),
            ("m_rootMotion", motion),
            ("m_bIsAdditive", Value::Bool(false)),
        ]);
        file(&[(FourCC::DATA, &clip)])
    }

    /// A model file with one stored animation, `x`: a chain of bones where they rest, and their samples frame by frame.
    fn stored(bones: &[(&str, Transform)], frames: &[Vec<Transform>]) -> Vec<u8> {
        let n = bones.len() as i64;
        let ints = |v: std::ops::Range<i64>| arr(v, Value::Int);
        let bone = |(i, (name, p)): (i64, &(&str, Transform))| {
            obj(vec![
                ("m_name", text(name)),
                ("m_parent", Value::Int(i - 1)),
                ("m_pos", floats(&p.translation)),
                ("m_quat", floats(&p.rotation)),
                ("m_scale", Value::Double(f64::from(p.scale))),
            ])
        };
        let kinds = [("Position", "CCompressedFullVector3"), ("Angle", "CCompressedFullQuaternion"), ("Scale", "CCompressedFullFloat")];
        let channel = |(i, kind): (i64, &(&str, &str))| {
            obj(vec![
                ("m_szChannelClass", text("BoneChannel")),
                ("m_szVariableName", text(kind.0)),
                ("m_szElementNameArray", arr(bones, |b| text(b.0))),
                ("m_nElementIndexArray", ints(i * n..(i + 1) * n)),
            ])
        };
        let key = obj(vec![("m_boneArray", arr((0..).zip(bones), bone)), ("m_dataChannelArray", arr((0..).zip(&kinds), channel))]);
        // Decoder, two unread counts, element ids, then a row a frame.
        let segment = |which: usize| {
            let ids = (0..bones.len()).map(|i| (which * bones.len() + i) as u16);
            let mut b: Vec<u8> = [which as u16, 0, n as u16, 0].into_iter().chain(ids).flat_map(u16::to_le_bytes).collect();
            for p in frames.iter().flatten() {
                let row = [&p.translation[..], &p.rotation[..], std::slice::from_ref(&p.scale)][which];
                b.extend(row.iter().flat_map(|x| x.to_le_bytes()));
            }
            obj(vec![("m_nLocalChannel", Value::Int(which as i64)), ("m_container", Value::Blob(b))])
        };
        let last = Value::Int(frames.len() as i64 - 1);
        let block = obj(vec![("m_nStartFrame", Value::Int(0)), ("m_nEndFrame", last), ("m_segmentIndexArray", ints(0..3))]);
        let data =
            obj(vec![("m_nFrames", Value::Int(frames.len() as i64)), ("m_nFramesPerBlock", Value::Int(0)), ("m_frameblockArray", Value::Array(vec![block]))]);
        let flags = obj(vec![("m_bLooping", Value::Bool(false)), ("m_bDelta", Value::Bool(false)), ("m_bHidden", Value::Bool(false))]);
        let one =
            obj(vec![("m_name", text("x")), ("fps", Value::Double(30.0)), ("m_flags", flags), ("m_pData", data), ("m_movementArray", Value::Array(vec![]))]);
        let anim = obj(vec![
            ("m_animArray", Value::Array(vec![one])),
            ("m_decoderArray", arr(&kinds, |k| obj(vec![("m_szName", text(k.1))]))),
            ("m_segmentArray", arr(0..3, segment)),
        ]);
        file(&[(FourCC::ANIM, &anim), (FourCC(*b"AGRP"), &obj(vec![("m_decodeKey", key)]))])
    }

    const BENT: [f32; 4] = [0.8, 0.0, 0.0, 0.6];

    fn turned(rotation: [f32; 4]) -> Transform {
        Transform { rotation, ..Transform::IDENTITY }
    }

    #[test]
    fn offsets_are_told_by_the_bones_that_rest_far_from_identity() {
        let of = |rest: [f32; 4], sample: [f32; 4]| {
            let file = stored(&[("root", turned(rest))], &vec![vec![turned(sample)]; 3]);
            holds_offsets(&EmbeddedAnimations::parse(&file).unwrap().unwrap(), 0)
        };
        let none = [0.0, 0.0, 0.0, 1.0];
        assert!(of(BENT, none));
        assert!(!of(BENT, BENT));
        // Halfway is nearer to neither.
        assert!(!of(BENT, [0.2f32.sqrt(), 0.0, 0.0, 0.8f32.sqrt()]));
        // A bone that rests near identity tells nothing.
        assert!(!of([0.0, 0.0, 0.1, 0.995], none));
    }

    #[test]
    fn a_stored_offset_becomes_an_additive_clip() {
        let names = ["root", "pelvis", "tip"];
        let skel = decode_skeleton(&skeleton(&names)).unwrap();
        let made = |sample: Transform| {
            let model = stored(&names.map(|n| (n, turned(BENT))), &vec![vec![sample; 3]; 3]);
            Clip::parse(&clip_from_embedded(&still(3), &skel, &model, "x").unwrap()).unwrap()
        };
        let lean = [0.0, 0.0, 0.28, 0.96];
        let clip = made(Transform { translation: [1.0, 2.0, 3.0], scale: 1.25, rotation: lean });
        assert!(clip.is_additive());
        let frame = clip.frame(1).unwrap();
        let near = |a: &[f32], b: &[f32]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3), "{a:?}, not {b:?}");
        // The root stays; a scale is held less 1.
        near(&frame[0].to_floats(), &Transform { scale: 0.0, ..Transform::IDENTITY }.to_floats());
        near(&frame[2].rotation, &lean);
        near(&frame[2].translation, &[1.0, 2.0, 3.0]);
        near(&[frame[1].scale, frame[2].scale], &[0.25, 0.25]);
        // A whole pose stays one, its scale as it is.
        let clip = made(Transform { scale: 1.25, ..turned(BENT) });
        assert!(!clip.is_additive());
        near(&[clip.frame(1).unwrap()[2].scale], &[1.25]);
    }

    #[test]
    fn a_bone_is_found_in_any_spelling() {
        let skel = decode_skeleton(&skeleton(&["root", "Pelvis", "Spine_1", "head"])).unwrap();
        let at = ["pelvis", "spine_1", "HEAD", "neck_0"].map(|n| bone_named(&skel, n));
        assert_eq!(at, [Some(1), Some(2), Some(3), None]);
    }

    #[test]
    fn swapping_a_clip_keeps_valve_layout_and_the_reference_list() {
        let out = swap_clips(&graph(&["models/a.vnmclip"]), &[("models/a.vnmclip".into(), "models/b.vnmclip".into())]).unwrap();
        let r = Resource::parse(&out).unwrap();
        assert_eq!(r.blocks()[0].offset, Some(52));
        assert_eq!(rerl::read(r.block(0).unwrap()).unwrap(), [rerl::ExtRef::named("models/b.vnmclip")]);
        assert_eq!(value_of(r.data().unwrap()), clips(&["models/b.vnmclip"]));
    }

    #[test]
    fn swapping_a_clip_the_graph_does_not_name_is_an_error() {
        let mut graph = ResourceBuf::new(0);
        graph.push(FourCC::DATA, kv3(&clips(&["models/a.vnmclip"]))).unwrap();
        let err = swap_clips(&graph.encode(), &[("models/x.vnmclip".into(), "models/b.vnmclip".into())]).unwrap_err();
        assert_eq!(err.to_string(), "resource reference not found in DATA: models/x.vnmclip");
    }

    #[test]
    fn swapping_a_clip_with_itself_keeps_the_reference_list() {
        let bytes = graph(&["models/a.vnmclip", "models/c.vnmclip"]);
        for new in ["models/a.vnmclip", "Models/A.vnmclip"] {
            let out = repoint_refs(&bytes, &[("models/a.vnmclip".into(), new.into())]).unwrap();
            let r = Resource::parse(&out).unwrap();
            let list = rerl::read(r.block(0).unwrap()).unwrap();
            assert_eq!(list, [rerl::ExtRef::named("models/a.vnmclip"), rerl::ExtRef::named("models/c.vnmclip")], "{new}");
            assert_eq!(value_of(r.data().unwrap()), clips(&["models/a.vnmclip", "models/c.vnmclip"]));
        }
        let out = swap_clips(&bytes, &[("models/a.vnmclip".into(), "Models/A.vnmclip".into())]).unwrap();
        assert_eq!(out, bytes);
    }

    fn looping_graph(names: &[&str]) -> Vec<u8> {
        let node =
            |slot: i64, looping: bool| Value::Object(vec![("m_nDataSlotIdx".into(), Value::Int(slot)), ("m_bAllowLooping".into(), Value::Bool(looping))]);
        let doc = Value::Object(vec![
            ("m_resources".into(), Value::Array(names.iter().map(|n| Value::String(n.to_string())).collect())),
            ("m_nodes".into(), Value::Array(vec![node(0, false), node(1, false)])),
        ]);
        let mut graph = ResourceBuf::new(0);
        graph.push(FourCC::RERL, rerl::write(&names.iter().map(|n| rerl::ExtRef::named(n)).collect::<Vec<_>>())).unwrap();
        graph.push(FourCC::RED2, *b"red2").unwrap();
        graph.push(FourCC::DATA, kv3(&doc)).unwrap();
        graph.encode()
    }

    // Clip 1 sits under a blend through a speed scale, the blend under another; clip 3 is alone.
    fn blend_graph() -> Vec<u8> {
        let obj = |f: &[(&str, Value)]| Value::Object(f.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
        let (int, flag) = (Value::Int, Value::Bool);
        let list = |ids: &[i64]| Value::Array(ids.iter().map(|i| int(*i)).collect());
        let clip = |slot, on| obj(&[("m_nDataSlotIdx", int(slot)), ("m_bAllowLooping", flag(on))]);
        let blend = |on, ids: &[i64]| obj(&[("m_sourceNodeIndices", list(ids)), ("m_bAllowLooping", flag(on))]);
        let nodes = vec![
            clip(0, false),
            clip(1, false),
            obj(&[("m_nChildNodeIdx", int(1))]),
            blend(true, &[0, 2]),
            blend(true, &[3, 6]),
            clip(3, true),
            obj(&[("m_nDataSlotIdx", int(2))]),
        ];
        let names = ["models/a.vnmclip", "models/b.vnmclip", "models/c.vnmclip", "models/d.vnmclip"];
        let doc = obj(&[("m_resources", Value::Array(names.iter().map(|n| Value::String(n.to_string())).collect())), ("m_nodes", Value::Array(nodes))]);
        let mut graph = ResourceBuf::new(0);
        graph.push(FourCC::DATA, kv3(&doc)).unwrap();
        graph.encode()
    }

    fn flags(graph: &[u8]) -> Vec<Option<bool>> {
        let v = value_of(Resource::parse(graph).unwrap().data().unwrap());
        v.get("m_nodes").and_then(Value::as_array).unwrap().iter().map(|n| n.get("m_bAllowLooping").and_then(Value::as_bool)).collect()
    }

    #[test]
    fn a_blend_decides_how_its_clips_loop_and_takes_them_together() {
        let info = graph_info(&blend_graph()).unwrap();
        let seen: Vec<(bool, Vec<usize>)> = info.slots.iter().map(|s| (s.looping, s.linked.clone())).collect();
        assert_eq!(seen, [(true, vec![1]), (true, vec![0]), (false, vec![]), (true, vec![])]);
        let once = set_slot_looping(&blend_graph(), 1, false).unwrap();
        let (f, t) = (Some(false), Some(true));
        assert_eq!(flags(&once), [f, f, None, f, f, t, None]);
        assert!(graph_info(&once).unwrap().slots.iter().take(2).all(|s| !s.looping));
        let alone = set_slot_looping(&blend_graph(), 3, false).unwrap();
        assert_eq!(flags(&alone), [f, f, None, t, t, f, None]);
    }

    #[test]
    fn looping_a_swapped_graph_keeps_the_reference_list_and_alignment() {
        let swapped = swap_clips(&looping_graph(&["models/a.vnmclip", "models/c.vnmclip"]), &[("models/a.vnmclip".into(), "models/b.vnmclip".into())]).unwrap();
        let looped = set_slot_looping(&swapped, 0, true).unwrap();
        let (before, after) = (Resource::parse(&swapped).unwrap(), Resource::parse(&looped).unwrap());
        let list = |r: &Resource| rerl::read(r.find(FourCC::RERL).unwrap().1).unwrap();
        assert_eq!(list(&after), list(&before));
        for b in after.blocks() {
            let Some(start) = b.offset else { continue };
            if b.kind == FourCC::RERL {
                let table = u32::from_le_bytes(looped[start..start + 4].try_into().unwrap()) as usize;
                assert_eq!((start + table) % 8, 0, "entry table off the 8-byte boundary");
            } else {
                assert_eq!(start % 16, 0, "{:?} not on 16", b.kind);
            }
        }
    }

    #[test]
    fn swapping_and_looping_keep_the_version_and_compression() {
        let lz4 = Compression::Lz4 { frame_size: 16384 };
        let node = Value::Object(vec![("m_nDataSlotIdx".into(), Value::Int(0)), ("m_bAllowLooping".into(), Value::Bool(false))]);
        let v = Value::Object(vec![
            ("m_resources".into(), Value::Array(vec![Value::String("models/a.vnmclip".into())])),
            ("m_nodes".into(), Value::Array(vec![node])),
        ]);
        let header = Header { version: Version::V4, format: Guid([7; 16]), compression: lz4, dict_id: 0 };
        let mut graph = ResourceBuf::new(0);
        graph.push(FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V4).unwrap()).encode().unwrap()).unwrap();
        let swapped = swap_clips(&graph.encode(), &[("models/a.vnmclip".into(), "models/b.vnmclip".into())]).unwrap();
        let looped = set_slot_looping(&swapped, 0, true).unwrap();
        for f in [&swapped, &looped] {
            let d = s2_kv3::decode(Resource::parse(f).unwrap().data().unwrap()).unwrap();
            assert_eq!((d.header.version, d.header.compression), (Version::V4, lz4));
        }
        let v = value_of(Resource::parse(&looped).unwrap().data().unwrap());
        assert_eq!(v.get("m_resources"), Some(&Value::Array(vec![Value::String("models/b.vnmclip".into())])));
        assert_eq!(v.get("m_nodes").and_then(Value::as_array).and_then(|n| n[0].get("m_bAllowLooping")), Some(&Value::Bool(true)));
    }

    // A camera attachment in the saver's shape: one influence on `bone`, three slots.
    fn camera(name: &str, bone: &str, offset: [f64; 3], rotation: [f64; 4]) -> Value {
        let d = |v: &[f64]| Value::Array(v.iter().map(|x| Value::Double(*x)).collect());
        let value = Value::Object(vec![
            ("m_name".into(), Value::String(name.into())),
            ("m_influenceNames".into(), Value::Array(vec![Value::String(bone.into()), Value::String(String::new()), Value::String(String::new())])),
            ("m_vInfluenceRotations".into(), Value::Array(vec![d(&rotation), d(&[0.0, 0.0, 0.0, 1.0]), d(&[0.0, 0.0, 0.0, 1.0])])),
            ("m_vInfluenceOffsets".into(), Value::Array(vec![d(&offset), d(&[0.0; 3]), d(&[0.0; 3])])),
            ("m_influenceWeights".into(), d(&[1.0, 0.0, 0.0])),
            ("m_bInfluenceRootTransform".into(), Value::Array(vec![Value::Bool(false); 3])),
            ("m_nInfluences".into(), Value::UInt(1)),
            ("m_bIgnoreRotation".into(), Value::Bool(false)),
        ]);
        Value::Object(vec![("key".into(), Value::String(name.into())), ("value".into(), value)])
    }

    const UP: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

    // A model of two meshes; `moved(mesh)` gives each mesh's (portrait x, pivot z, pivot rotation).
    fn camera_model(moved: impl Fn(usize) -> (f64, f64, [f64; 4])) -> Vec<u8> {
        camera_model_on(|_| "root_motion", None, moved)
    }

    // As `camera_model`, each mesh's attachments on `bone(mesh)`, and a skeleton of `bones` when given.
    fn camera_model_on(bone: impl Fn(usize) -> &'static str, bones: Option<&[&str]>, moved: impl Fn(usize) -> (f64, f64, [f64; 4])) -> Vec<u8> {
        let lz4 = Compression::Lz4 { frame_size: 16384 };
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: lz4, dict_id: 0 };
        let enc = |v: &Value| Document::new(header, Node::from_value(v, Version::V5).unwrap()).encode().unwrap();
        let mdat = |m: usize| {
            let ((x, z, r), b) = (moved(m), bone(m));
            let list = vec![
                camera("portrait_camera", b, [x, -95.0, 28.0], [0.0, 0.0, 0.98, 0.2]),
                camera("standing_pivot", b, [0.0, 0.0, z], r),
                camera("near_00", b, [-16.0, -16.0, 86.0], UP),
                camera("head_fx", b, [1.0, 2.0, 3.0], UP),
            ];
            enc(&Value::Object(vec![("m_attachments".into(), Value::Array(list))]))
        };
        let entry = |m: usize, block: i64| {
            let buf = Value::Object(vec![("m_nBlockIndex".into(), Value::Int(block)), ("m_nElementCount".into(), Value::UInt(0))]);
            Value::Object(vec![("m_nDataBlock".into(), Value::Int(1 + 2 * m as i64)), ("m_vertexBuffers".into(), Value::Array(vec![buf]))])
        };
        let ctrl = Value::Object(vec![("embedded_meshes".into(), Value::Array(vec![entry(0, 0), entry(1, 2)]))]);
        let mut buf = ResourceBuf::new(0);
        for (k, b) in [(FourCC::MVTX, vec![0u8; 4]), (FourCC::MDAT, mdat(0)), (FourCC::MVTX, vec![0u8; 4]), (FourCC::MDAT, mdat(1))] {
            buf.push(k, b).unwrap();
        }
        buf.push(FourCC::CTRL, enc(&ctrl)).unwrap();
        let zero = || Value::Array(vec![Value::Double(0.0); 3]);
        let mut info = vec![("m_nFlags".to_string(), Value::UInt(0)), ("m_keyValueText".into(), Value::String(String::new()))];
        info.extend(["m_vHullMin", "m_vHullMax", "m_vViewMin", "m_vViewMax", "m_vEyePosition"].map(|k| (k.to_string(), zero())));
        info.push(("m_sSurfaceProperty".into(), Value::String(String::new())));
        let info = Value::Object(info);
        let mut data = vec![("m_name".into(), Value::String("t".into())), ("m_modelInfo".into(), info)];
        if let Some(bones) = bones {
            let each = |v: Value| Value::Array(vec![v; bones.len()]);
            let d = |v: &[f64]| Value::Array(v.iter().map(|x| Value::Double(*x)).collect());
            let skeleton = Value::Object(vec![
                ("m_boneName".into(), Value::Array(bones.iter().map(|b| Value::String(b.to_string())).collect())),
                ("m_nParent".into(), each(Value::Int(-1))),
                ("m_bonePosParent".into(), each(d(&[0.0; 3]))),
                ("m_boneRotParent".into(), each(d(&UP))),
                ("m_boneScaleParent".into(), each(Value::Double(1.0))),
                ("m_boneSphere".into(), each(Value::Double(0.0))),
                ("m_nFlag".into(), each(Value::UInt(0))),
            ]);
            data.push(("m_modelSkeleton".into(), skeleton));
        }
        buf.push(FourCC::DATA, enc(&Value::Object(data))).unwrap();
        buf.encode()
    }

    fn mesh_attachments(model: &[u8]) -> Vec<Vec<s2_model::Attachment>> {
        let m = s2_model::Model::parse(model).unwrap();
        m.meshes().map(|x| x.attachments().unwrap()).collect()
    }

    #[test]
    fn menu_cameras_go_back_where_the_game_has_them() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        assert_eq!(restore_menu_cameras(&game, &game).unwrap(), CameraRepair::default());
        // Offset, pivot and rotation moved in both meshes.
        let moved = camera_model(|_| (265.0, 90.0, [0.0, 0.5, 0.0, 0.866]));
        let r = restore_menu_cameras(&moved, &game).unwrap();
        let fixed = r.bytes.unwrap();
        assert_eq!(mesh_attachments(&fixed), mesh_attachments(&game));
        assert_eq!(fixed, game);
        assert_eq!(r.repaired, ["standing_pivot", "portrait_camera"]);
        assert_eq!(r.skipped, Vec::<String>::new());
    }

    #[test]
    fn cameras_on_a_bone_the_mod_lacks_keep_their_bone_and_the_rest_goes_back() {
        // The game's cameras follow root_motion; the mod renamed that bone to root and moved them.
        let game = camera_model(|_| (255.0, 86.0, UP));
        let moved = camera_model_on(|_| "root", Some(&["root"]), |_| (265.0, 90.0, [0.0, 0.5, 0.0, 0.866]));
        let r = restore_menu_cameras(&moved, &game).unwrap();
        let want = camera_model_on(|_| "root", Some(&["root"]), |_| (255.0, 86.0, UP));
        assert_eq!(mesh_attachments(&r.bytes.unwrap()), mesh_attachments(&want));
        assert_eq!(r.repaired, ["standing_pivot", "portrait_camera"]);
        assert_eq!(r.skipped.len(), 3, "{:?}", r.skipped);
        let pivot = r.skipped.iter().find(|s| s.starts_with("standing_pivot")).unwrap();
        assert!(pivot.contains("\"root_motion\"") && pivot.contains("may not"), "{pivot}");
    }

    #[test]
    fn menu_cameras_go_back_in_meshes_that_disagree() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        // The portrait moved in the first mesh, the pivot's turn in the first and its height in the second.
        let moved = camera_model(|m| if m == 0 { (265.0, 86.0, [0.0, 0.5, 0.0, 0.866]) } else { (255.0, 90.0, UP) });
        let r = restore_menu_cameras(&moved, &game).unwrap();
        assert_eq!(mesh_attachments(&r.bytes.unwrap()), mesh_attachments(&game));
        assert_eq!(r.repaired, ["standing_pivot", "portrait_camera"]);
        assert_eq!(r.skipped, Vec::<String>::new());
    }

    #[test]
    fn a_bone_goes_back_in_meshes_that_disagree_when_the_skeleton_has_it() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        let moved = camera_model_on(|m| if m == 0 { "pelvis" } else { "root_motion" }, Some(&["root_motion", "pelvis"]), |_| (255.0, 86.0, UP));
        let r = restore_menu_cameras(&moved, &game).unwrap();
        let want = camera_model_on(|m| if m == 0 { "pelvis" } else { "root_motion" }, Some(&["root_motion", "pelvis"]), |_| (255.0, 86.0, UP));
        let cams = |b: &[u8]| mesh_attachments(b).into_iter().map(|m| m.into_iter().filter(|a| a.key != "head_fx").collect::<Vec<_>>()).collect::<Vec<_>>();
        let fixed = r.bytes.unwrap();
        assert_eq!(cams(&fixed), cams(&camera_model(|_| (255.0, 86.0, UP))));
        assert_eq!(
            mesh_attachments(&fixed).iter().map(|m| m[3].clone()).collect::<Vec<_>>(),
            mesh_attachments(&want).iter().map(|m| m[3].clone()).collect::<Vec<_>>()
        );
        assert_eq!(r.skipped, Vec::<String>::new());
    }

    #[test]
    fn a_bone_the_skeleton_lacks_goes_to_the_first_meshs_bone_in_meshes_that_disagree() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        let moved = camera_model_on(|m| if m == 0 { "pelvis" } else { "root" }, Some(&["root", "pelvis"]), |m| (255.0 + m as f64, 86.0, UP));
        let r = restore_menu_cameras(&moved, &game).unwrap();
        let fixed = mesh_attachments(&r.bytes.unwrap());
        // The engine's set is the first mesh's, so the portrait now follows its bone in every mesh; what matched the game stays.
        let want = mesh_attachments(&camera_model_on(|_| "pelvis", Some(&["root", "pelvis"]), |_| (255.0, 86.0, UP)));
        assert_eq!((&fixed[0][0], &fixed[1][0]), (&want[0][0], &want[0][0]));
        assert_eq!(fixed[1][1..].iter().map(|a| a.influences[0].bone.as_str()).collect::<Vec<_>>(), ["root"; 3]);
        assert!(r.skipped.iter().any(|s| s.starts_with("standing_pivot") && s.contains("may not")), "{:?}", r.skipped);
        assert!(r.skipped.iter().any(|s| s.starts_with("portrait_camera") && s.contains("different bones")), "{:?}", r.skipped);
    }

    // `model` without the attachment `key` in these meshes.
    fn without(model: &[u8], key: &str, meshes: &[usize]) -> Vec<u8> {
        let mut buf = Resource::parse(model).unwrap().to_buf();
        for m in meshes {
            let block = 1 + 2 * m;
            let mut v = s2_kv3::decode(Resource::parse(model).unwrap().block(block).unwrap()).unwrap().to_value();
            let Value::Object(root) = &mut v else { panic!("no object") };
            for (_, list) in root.iter_mut().filter(|(k, _)| k == "m_attachments") {
                let Value::Array(list) = list else { panic!("no list") };
                list.retain(|a| a.get("key").and_then(Value::as_str) != Some(key));
            }
            buf.replace(block, kv3(&v)).unwrap();
        }
        buf.encode()
    }

    #[test]
    fn a_camera_point_the_mod_lacks_is_added_or_named() {
        let on = |bone: &'static str, bones: &[&str], x: f64| camera_model_on(|_| bone, Some(bones), |_| (x, 86.0, UP));
        let game = on("root_motion", &["root_motion"], 255.0);
        let sorted = |b: &[u8]| {
            let mut all = mesh_attachments(b);
            all.iter_mut().for_each(|m| m.sort_by(|a, b| a.key.cmp(&b.key)));
            all
        };
        for meshes in [&[0, 1][..], &[1]] {
            let moved = without(&on("root_motion", &["root_motion"], 265.0), "standing_pivot", meshes);
            let r = restore_menu_cameras(&moved, &game).unwrap();
            assert_eq!(sorted(&r.bytes.unwrap()), sorted(&game));
            assert_eq!((r.repaired, r.skipped), (vec!["standing_pivot".to_string(), "portrait_camera".into()], vec![]));
        }
        // On a skeleton without the game's bone it cannot be made.
        let r = restore_menu_cameras(&without(&on("root", &["root"], 255.0), "standing_pivot", &[0, 1]), &game).unwrap();
        let said = r.skipped.iter().find(|s| s.starts_with("standing_pivot: ")).unwrap();
        assert!(said.contains("the mod has no such camera point") && said.contains(PIVOT_NOTE), "{said}");
        assert!(!r.repaired.contains(&"standing_pivot".to_string()));
    }

    #[test]
    fn a_camera_point_with_another_weight_or_switch_goes_back() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        let mut m = s2_model::Model::parse(&game).unwrap();
        let mut a = mesh_attachments(&game)[0][0].clone();
        a.influences[0].weight = 0.5;
        m.put_attachment(&a).unwrap();
        let mut a = mesh_attachments(&game)[0][1].clone();
        (a.ignore_rotation, a.influences[0].root_transform) = (true, true);
        m.put_attachment(&a).unwrap();
        let r = restore_menu_cameras(&m.to_bytes().unwrap(), &game).unwrap();
        assert_eq!(mesh_attachments(&r.bytes.unwrap()), mesh_attachments(&game));
        assert_eq!((r.repaired, r.skipped), (vec!["standing_pivot".to_string(), "portrait_camera".into()], vec![]));
    }

    #[test]
    fn a_skeleton_that_cannot_be_read_is_called_that() {
        assert_eq!(kept_bone(&None, "root"), "kept the mod's bone, this model's skeleton could not be read");
        assert!(kept_bone(&Some(vec!["a".into()]), "root").contains("\"root\" is not in this model's skeleton"));
    }

    #[test]
    fn an_influence_the_mod_has_no_slot_for_is_left_out() {
        let at = |bone: &str, weight: f32| s2_model::Influence {
            bone: bone.into(),
            offset: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            weight,
            root_transform: false,
        };
        let attachment = |list: Vec<s2_model::Influence>| {
            let mut a = mesh_attachments(&camera_model(|_| (255.0, 86.0, UP)))[0][0].clone();
            a.influences = list;
            a
        };
        let bones = Some(vec!["root".to_string()]);
        let mut notes = Notes::default();
        let mine = [vec![attachment(vec![at("root", 1.0)])], vec![attachment(vec![at("root", 0.5)])]];
        let a = whole(&attachment(vec![at("root", 0.25), at("spine_3", 0.75)]), &mine, &bones, &mut notes);
        assert_eq!(a.influences, [at("root", 0.25)]);
        let said = &notes.0[0].1;
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("\"spine_3\"") && !said[0].contains("\"\""), "{said:?}");
    }

    // `model` with numbers of one attachment changed in the mesh block `block` only.
    fn moved_in_one_mesh(model: &[u8], block: usize, key: &str, edits: &[(&str, f64)]) -> Vec<u8> {
        let res = Resource::parse(model).unwrap();
        let mdat = res.block(block).unwrap();
        let v = s2_kv3::decode(mdat).unwrap().to_value();
        let Some(Value::Array(list)) = v.get("m_attachments") else { panic!("no attachments") };
        let i = list.iter().position(|a| a.get("key").and_then(Value::as_str) == Some(key)).unwrap();
        let at = s2_kv3::Path::root().key("m_attachments").index(i).key("value");
        let path = |p: &str| p.split('.').fold(at.clone(), |q, k| k.parse::<usize>().map_or_else(|_| q.clone().key(k), |n| q.clone().index(n)));
        let edits: Vec<_> = edits.iter().map(|(p, x)| (path(p), s2_kv3::Number::Double(*x))).collect();
        let patched = s2_kv3::patch::set_numbers(mdat, &edits).unwrap();
        assert!(patched.skipped.is_empty());
        let mut buf = res.to_buf();
        buf.replace(block, patched.bytes).unwrap();
        buf.encode()
    }

    #[test]
    fn a_whole_attachment_goes_back_in_meshes_that_disagree() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        // The first mesh's portrait moved and half weighted: the meshes disagree.
        let moved = moved_in_one_mesh(&game, 1, "portrait_camera", &[("m_vInfluenceOffsets.0.0", 265.0), ("m_influenceWeights.0", 0.5)]);
        let r = restore_menu_cameras(&moved, &game).unwrap();
        assert_eq!(mesh_attachments(&r.bytes.unwrap()), mesh_attachments(&game));
        assert_eq!((r.repaired, r.skipped), (vec!["portrait_camera".to_string()], Vec::<String>::new()));
    }

    #[test]
    fn menu_cameras_are_restored_in_a_model_with_an_empty_typed_list() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        let moved = camera_model(|_| (265.0, 86.0, UP));
        // An empty typed list in the first mesh: its count is the only byte that differs from one item.
        let mesh = |items: usize| {
            let v = s2_kv3::decode(Resource::parse(&moved).unwrap().block(1).unwrap()).unwrap().to_value();
            let mut root = Node::from_value(&v, Version::V4).unwrap();
            if let s2_kv3::Val::Object(m) = &mut root.value {
                let list = s2_kv3::Typed { elem: s2_kv3::WireType::True, flag: None, items: vec![s2_kv3::Val::None; items] };
                m.push(("m_extra".into(), Node::new(s2_kv3::WireType::ArrayTypedByteLength, s2_kv3::Val::Typed(list))));
            }
            let header = Header { version: Version::V4, format: Guid::GENERIC, compression: Compression::None, dict_id: 0 };
            Document::new(header, root).encode().unwrap()
        };
        let (one, two) = (mesh(1), mesh(2));
        let at = (0..one.len()).find(|&i| one[i] != two[i]).unwrap();
        let mut empty = one;
        empty[at] = 0;
        assert!(s2_kv3::decode(&empty).is_err());
        let mut buf = Resource::parse(&moved).unwrap().to_buf();
        buf.replace(1, empty).unwrap();
        let fixed = restore_menu_cameras(&buf.encode(), &game).unwrap().bytes.unwrap();
        assert_eq!(mesh_attachments(&fixed), mesh_attachments(&game));
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn a_game_hero_with_moved_cameras_is_repaired_to_the_game_file() {
        let a = s2_vpk::VpkArchive::open("C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk").unwrap();
        for p in ["models/heroes_staging/haze/haze.vmdl_c", "models/heroes_staging/digger/digger.vmdl_c"] {
            let game = a.read(a.get(p).unwrap()).unwrap();
            let mut m = s2_model::Model::parse(&game).unwrap();
            let e = s2_model::AttachmentEdit { offset: Some([1.0, 2.0, 3.0]), rotation: Some([0.0, 0.6, 0.0, 0.8]), ..Default::default() };
            for name in ["portrait_camera", "standing_pivot", "near_01", "portrait_camera_attach"] {
                m.set_attachment(name, &e).unwrap();
            }
            let moved = m.to_bytes().unwrap();
            assert_ne!(moved, game);
            assert!(restore_menu_cameras(&moved, &game).unwrap().bytes.unwrap() == game, "{p}");
        }
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn the_games_own_heroes_need_no_repair() {
        let a = s2_vpk::VpkArchive::open("C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk").unwrap();
        let mut heroes = 0;
        for e in a.entries().iter().filter(|e| e.path().starts_with("models/heroes") && e.path().ends_with(".vmdl_c")) {
            // The main models: `.../haze/haze.vmdl_c`.
            let mut parts = e.path().rsplit('/');
            if parts.next().and_then(|f| f.strip_suffix(".vmdl_c")) != parts.next() {
                continue;
            }
            let b = a.read(e).unwrap();
            let r = restore_menu_cameras(&b, &b).unwrap_or_else(|x| panic!("{}: {x}", e.path()));
            assert!(r.bytes.is_none() && r.repaired.is_empty() && r.skipped.is_empty(), "{}: {:?} {:?}", e.path(), r.repaired, r.skipped);
            heroes += 1;
        }
        assert!(heroes > 40, "{heroes}");
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn a_game_hero_whose_meshes_disagree_gets_whole_cameras_back() {
        let a = s2_vpk::VpkArchive::open("C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk").unwrap();
        let game = a.read(a.get("models/heroes_staging/haze/haze.vmdl_c").unwrap()).unwrap();
        let first = s2_model::Model::parse(&game).unwrap().meshes().next().unwrap().block();
        let moved = moved_in_one_mesh(&game, first, "portrait_camera", &[("m_vInfluenceOffsets.0.0", 300.0), ("m_influenceWeights.0", 0.5)]);
        let moved = moved_in_one_mesh(&moved, first, "standing_pivot", &[("m_vInfluenceRotations.0.2", 0.6), ("m_vInfluenceRotations.0.3", 0.8)]);
        assert!(!s2_model::Model::parse(&moved).unwrap().attachments_agree().unwrap());
        let r = restore_menu_cameras(&moved, &game).unwrap();
        assert_eq!(r.repaired, ["standing_pivot", "portrait_camera"]);
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        let fixed = r.bytes.unwrap();
        assert!(mesh_attachments(&fixed) == mesh_attachments(&game));
        assert!(fixed == game);
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn a_game_hero_on_a_renamed_root_bone_gets_its_cameras_back_on_its_own_bone() {
        let a = s2_vpk::VpkArchive::open("C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk").unwrap();
        let game = a.read(a.get("models/heroes_staging/haze/haze.vmdl_c").unwrap()).unwrap();
        // root_motion renamed to root in the skeleton and every attachment, so the skeleton is the mod's own.
        let rename = |bytes: &[u8]| {
            let res = Resource::parse(bytes).unwrap();
            let mut buf = res.to_buf();
            for (i, b) in res.blocks().iter().enumerate() {
                if b.kind != FourCC::DATA && b.kind != FourCC::MDAT {
                    continue;
                }
                let mut d = s2_kv3::decode(res.block(i).unwrap()).unwrap();
                let v = d.to_value();
                let mut at = Vec::new();
                if let Some(Value::Array(names)) = v.get("m_modelSkeleton").and_then(|s| s.get("m_boneName")) {
                    let p = s2_kv3::Path::root().key("m_modelSkeleton").key("m_boneName");
                    at.extend(names.iter().enumerate().filter(|(_, n)| n.as_str() == Some("root_motion")).map(|(j, _)| p.clone().index(j)));
                }
                if let Some(Value::Array(list)) = v.get("m_attachments") {
                    for (k, x) in list.iter().enumerate() {
                        let Some(Value::Array(ns)) = x.get("value").and_then(|x| x.get("m_influenceNames")) else { continue };
                        let p = s2_kv3::Path::root().key("m_attachments").index(k).key("value").key("m_influenceNames");
                        at.extend(ns.iter().enumerate().filter(|(_, n)| n.as_str() == Some("root_motion")).map(|(j, _)| p.clone().index(j)));
                    }
                }
                if !at.is_empty() {
                    at.iter().for_each(|p| d.set_str(p, "root").unwrap());
                    buf.replace(i, d.encode().unwrap()).unwrap();
                }
            }
            buf.encode()
        };
        let renamed = rename(&game);
        let mut m = s2_model::Model::parse(&renamed).unwrap();
        m.set_attachment("portrait_camera", &s2_model::AttachmentEdit { offset: Some([300.0, 0.0, 50.0]), ..Default::default() }).unwrap();
        m.set_attachment("standing_pivot", &s2_model::AttachmentEdit { offset: Some([0.0, 0.0, 120.0]), ..Default::default() }).unwrap();
        let r = restore_menu_cameras(&m.to_bytes().unwrap(), &game).unwrap();
        assert!(r.repaired.contains(&"portrait_camera".to_string()) && r.repaired.contains(&"standing_pivot".to_string()), "{:?}", r.repaired);
        assert!(r.skipped.iter().any(|s| s.starts_with("standing_pivot") && s.contains("root_motion")), "{:?}", r.skipped);
        // Every attachment as the renamed game file has it.
        assert!(mesh_attachments(&r.bytes.unwrap()) == mesh_attachments(&renamed));
    }

    #[test]
    fn looping_writes_the_same_data_block_as_encoding_like_the_original() {
        let bytes = looping_graph(&["models/a.vnmclip", "models/c.vnmclip"]);
        let out = set_slot_looping(&bytes, 1, true).unwrap();
        let template = s2_kv3::decode(Resource::parse(&bytes).unwrap().data().unwrap()).unwrap();
        let tree = value_of(Resource::parse(&out).unwrap().data().unwrap());
        assert_eq!(Resource::parse(&out).unwrap().data().unwrap(), Document::from_value_like(&tree, &template).unwrap().encode().unwrap());
    }
}
