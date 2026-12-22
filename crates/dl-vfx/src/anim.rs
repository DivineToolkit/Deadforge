//! Animation graph variations (`*.vnmgraph+<hero>.vnmgraph_c`).
//!
//! A hero's animation graph is shared; each hero ships a "variation" per sub-graph that lists
//! the clips it plays (`m_resources`, one per data slot). Clip nodes in the graph pick a slot by
//! index (`m_nDataSlotIdx`) and are named by `m_nodePaths`, e.g. `Hero_UI/Hero_Select/ui_hero_select`.
//! Swapping a clip means pointing a slot at another `.vnmclip` of the same skeleton.

use s2_kv3::Value as Kv;
use serde::Serialize;
use serde_json::Value;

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
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphInfo {
    pub variation: String,
    pub skeleton: String,
    pub slots: Vec<GraphSlot>,
}

fn decode(bytes: &[u8]) -> Result<Value, String> {
    crate::data_json(bytes, None)
}

/// Just the skeleton and variation id (cheap enough to run over every hero's main graph).
pub fn graph_skeleton(bytes: &[u8]) -> Option<(String, String)> {
    let v = decode(bytes).ok()?;
    Some((v.get("m_skeleton")?.as_str()?.to_string(), v.get("m_variationID")?.as_str()?.to_string()))
}

pub fn graph_info(bytes: &[u8]) -> Result<GraphInfo, String> {
    let v = decode(bytes)?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let resources: Vec<String> =
        v.get("m_resources").and_then(|x| x.as_array()).map(|a| a.iter().map(|r| r.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
    let paths: Vec<&str> = v.get("m_nodePaths").and_then(|x| x.as_array()).map(|a| a.iter().map(|p| p.as_str().unwrap_or("")).collect()).unwrap_or_default();
    let mut slots: Vec<GraphSlot> =
        resources.iter().enumerate().map(|(index, clip)| GraphSlot { index, clip: clip.clone(), used_by: vec![], looping: false }).collect();
    for (i, n) in v.get("m_nodes").and_then(|x| x.as_array()).into_iter().flatten().enumerate() {
        let Some(slot) = n.get("m_nDataSlotIdx").and_then(|x| x.as_f64()) else { continue };
        if slot < 0.0 {
            continue;
        }
        if let Some(s) = slots.get_mut(slot as usize) {
            if n.get("m_bAllowLooping").and_then(|x| x.as_bool()).unwrap_or(false) {
                s.looping = true;
            }
            let name = paths.get(i).copied().unwrap_or("");
            if !name.is_empty() && !s.used_by.iter().any(|u| u == name) {
                s.used_by.push(name.to_string());
            }
        }
    }
    Ok(GraphInfo { variation: s("m_variationID"), skeleton: s("m_skeleton"), slots })
}

/// Write `tree` as the DATA block of `original`, shaped like the original's, and lay the file out Valve's way.
pub(crate) fn encode_like(original: &[u8], tree: &Kv) -> Result<Vec<u8>, String> {
    let shape = s2_resource::kv3::data_document(original, Default::default()).map_err(|e| e.to_string())?;
    write_data(original, &s2_kv3::Document::from_value_like(tree, &shape).map_err(|e| e.to_string())?)
}

/// `original` with `doc` as its DATA block, laid out Valve's way.
fn write_data(original: &[u8], doc: &s2_kv3::Document) -> Result<Vec<u8>, String> {
    let res = s2_resource::Resource::parse(original).map_err(|e| e.to_string())?;
    let mut buf = res.to_buf();
    buf.replace_kind(s2_resource::FourCC::DATA, doc.encode_kept(None).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(buf.encode())
}

/// Make every node that plays data slot `slot` loop (or play once and hold the last frame).
pub fn set_slot_looping(bytes: &[u8], slot: usize, on: bool) -> Result<Vec<u8>, String> {
    let mut doc = s2_resource::kv3::data_document(bytes, Default::default()).map_err(|e| e.to_string())?;
    let nodes = s2_kv3::Path::root().key("m_nodes");
    let Some(list) = doc.get(&nodes).filter(|n| matches!(n.value, s2_kv3::Val::Array(_) | s2_kv3::Val::Typed(_))) else {
        return Err("graph has no nodes".into());
    };
    let plays =
        |n: &s2_kv3::NodeRef| n.members().find(|(k, _)| *k == "m_nDataSlotIdx").and_then(|(_, x)| x.as_f64()).is_some_and(|i| i >= 0.0 && i as usize == slot);
    let has = |n: &s2_kv3::NodeRef| n.members().any(|(k, _)| k == "m_bAllowLooping");
    let hits: Vec<s2_kv3::Path> =
        list.items().enumerate().filter(|(_, n)| plays(n) && has(n)).map(|(i, _)| nodes.clone().index(i).key("m_bAllowLooping")).collect();
    if hits.is_empty() {
        return Err("no clip node plays that slot".into());
    }
    for p in &hits {
        doc.set_value(p, &Kv::Bool(on)).map_err(|e| e.to_string())?;
    }
    write_data(bytes, &doc)
}

/// Point clips of a graph at others: `(old, new)` clip names as the graph stores them
/// (`models/.../x.vnmclip`). Every slot naming `old` changes, and the file's precache list
/// follows. Returns the new file.
pub fn swap_clips(bytes: &[u8], swaps: &[(String, String)]) -> Result<Vec<u8>, String> {
    let map: Vec<(String, String)> = swaps.iter().filter(|(a, b)| !a.eq_ignore_ascii_case(b)).cloned().collect();
    if map.is_empty() {
        return Ok(bytes.to_vec());
    }
    repoint_refs(bytes, &map)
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
pub fn clip_meta(bytes: &[u8]) -> Result<ClipMeta, String> {
    let c = Clip::parse(bytes).map_err(e)?;
    Ok(ClipMeta { duration: c.duration(), frames: c.frame_count(), additive: c.is_additive(), skeleton: c.skeleton().to_string() })
}

// ---- Neck twist ------------------------------------------------------------------------------
//
// Some clips turn the head far from its rest pose relative to the neck (Holliday's hero-select
// clip: 79 degrees). Her scarf hides the twist; a custom model with a bare neck shows it wringing
// at one ring of vertices. `soften_neck` spreads that turn down over the neck and upper spine
// while keeping the head pointing the same way, and re-encodes the clip in place.

use s2_anim::{rotation_difference, Clip, Transform};
use std::collections::HashMap;

pub use s2_anim::Skeleton as AnimSkeleton;
/// A rotation: x, y, z, w.
pub type AnimQuat = [f32; 4];

fn e(e: s2_anim::Error) -> String {
    e.to_string()
}

pub fn decode_skeleton(vnmskel_c: &[u8]) -> Result<AnimSkeleton, String> {
    AnimSkeleton::parse(vnmskel_c).map_err(e)
}

/// Rest (bind) rotation of each bone, parent-relative, from a model's `m_modelSkeleton`.
pub fn rest_rotations(vmdl_c: &[u8]) -> Result<HashMap<String, AnimQuat>, String> {
    let model = s2_model::Model::parse_with(vmdl_c, s2_model::Limits::default().with_lenient(true)).map_err(|e| e.to_string())?;
    Ok(model.skeleton().map_err(|e| e.to_string())?.into_iter().map(|b| (b.name, b.rotation)).collect())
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
    let (h, rh) = (skel.bone_index("head")?, *rest.get("head")?);
    (0..clip.frame_count())
        .map(|f| Some(rotation_difference(clip.track_frame(h, f).ok()?.rotation, rh)))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .reduce(f32::max)
}

/// Spread the head's turn over head, neck and upper spine: the head keeps `keep` of its turn
/// away from rest, the neck takes the rest (and passes part of its own on to `spine_3`). The
/// head ends up facing the same way in every frame.
pub fn soften_neck(clip_bytes: &[u8], skel: &AnimSkeleton, rest: &HashMap<String, AnimQuat>, keep: f32) -> Result<Vec<u8>, String> {
    let mut clip = Clip::parse(clip_bytes).map_err(e)?;
    if clip.is_additive() {
        return Err("additive clips are left alone".into());
    }
    let idx = |n: &str| skel.bone_index(n).filter(|&i| i < clip.tracks().len()).ok_or(format!("clip has no {n} track"));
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
    clip.to_bytes().map_err(e)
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

/// The turn about the vertical and the move that put `have` where `reference` stands at its first frame, with the
/// head at the same spot (menu cameras are framed for the clip they were made with). `None` without a pelvis.
fn way_to(have: &[Transform], reference: &Clip, skel: &AnimSkeleton) -> Result<Option<Transform>, String> {
    let Some(p) = skel.bone_index("pelvis").filter(|_| !reference.is_additive()) else { return Ok(None) };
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
    let (a, b, axes) = match skel.bone_index("head") {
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
pub fn place_clip(clip_bytes: &[u8], reference_bytes: &[u8], skel: &AnimSkeleton) -> Result<Vec<u8>, String> {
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
    clip.to_bytes().map_err(e)
}

mod old {
    use morphic::model::{decode_nm_clip, NmClip, Quat, Vec3};

    use super::{encode_like, AnimSkeleton};

    fn qmul(a: Quat, b: Quat) -> Quat {
        Quat {
            x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        }
    }
    fn qconj(q: Quat) -> Quat {
        Quat { x: -q.x, y: -q.y, z: -q.z, w: q.w }
    }
    fn qnorm(q: Quat) -> Quat {
        let l = (q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w).sqrt().max(1e-9);
        Quat { x: q.x / l, y: q.y / l, z: q.z / l, w: q.w / l }
    }
    /// Angle between two rotations, degrees.
    fn qangle(a: Quat, b: Quat) -> f32 {
        let d = (a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w).abs().min(1.0);
        2.0 * d.acos().to_degrees()
    }
    /// Per-frame rotations of a track (its constant repeated when the channel is static).
    fn rotations(clip: &NmClip, i: usize) -> Vec<Quat> {
        let t = &clip.tracks[i];
        t.rotations.clone().unwrap_or_else(|| vec![t.settings.constant_rotation; clip.frame_count as usize])
    }

    use morphic::model::{encode_compressed_pose, QuantRange};
    use s2_kv3::Value as Kv;

    fn set_num(slot: &mut Kv, v: f64) {
        *slot = match slot {
            Kv::Int(_) => Kv::Int(v.round() as i64),
            Kv::UInt(_) => Kv::UInt(v.max(0.0).round() as u64),
            _ => Kv::Double(v),
        };
    }
    fn obj_get_mut<'a>(v: &'a mut Kv, key: &str) -> Option<&'a mut Kv> {
        match v {
            Kv::Object(pairs) => pairs.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn range_of(samples: impl Iterator<Item = f32>) -> QuantRange {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for v in samples {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if lo > hi {
            QuantRange { start: 0.0, length: 0.1 }
        } else if hi - lo < 1e-6 {
            QuantRange { start: lo, length: 0.1 }
        } else {
            QuantRange { start: lo, length: hi - lo }
        }
    }

    /// The cloth event Valve's menu clips carry (harmless: it only stiffens cloth for a moment).
    fn cloth_event() -> Kv {
        let t = |v: f64| Kv::Object(vec![("m_flValue".into(), Kv::Double(v))]);
        Kv::Object(vec![
            ("_class".into(), Kv::String("CNmLegacyEvent".into())),
            ("m_flStartTime".into(), t(0.0)),
            ("m_flDuration".into(), t(0.0)),
            ("m_syncID".into(), Kv::String(String::new())),
            ("m_animEventClassName".into(), Kv::String("AE_CL_CLOTH_STIFFEN".into())),
            (
                "m_KV".into(),
                Kv::Object(vec![
                    ("Length".into(), Kv::Double(-1.0)),
                    ("SpeedIn".into(), Kv::Double(0.0)),
                    ("SpeedOut".into(), Kv::Double(0.0)),
                    ("Value".into(), Kv::Double(1.0)),
                    ("VertexSet".into(), Kv::Null),
                ]),
            ),
        ])
    }

    /// Write `clip` into a copy of `template` (a `.vnmclip_c`): pose stream, frame offsets, frame
    /// count, duration and every track's settings, including `m_nTrackReadOffset` (where each
    /// track's words start in a frame; the engine reads tracks by it, so it must follow which
    /// channels are animated). `new_clip` also drops the template's events.
    pub fn write_clip(template: &[u8], clip: &NmClip, new_clip: bool) -> Result<Vec<u8>, String> {
        let mut work = clip.clone();
        for t in &mut work.tracks {
            // Channels that never change are stored as constants, as Valve's compiler does: it
            // keeps the per-frame data small (old-format animations key every channel).
            if let Some(r) = &t.rotations {
                if r.iter().all(|q| qangle(*q, r[0]) < 0.01) {
                    t.settings.constant_rotation = r[0];
                    t.rotations = None;
                }
            }
            if let Some(tr) = &t.translations {
                let f = tr[0];
                if tr.iter().all(|v| (v.x - f.x).abs() < 1e-4 && (v.y - f.y).abs() < 1e-4 && (v.z - f.z).abs() < 1e-4) {
                    t.settings.translation_range = [f.x, f.y, f.z].map(|v| QuantRange { start: v, length: 0.1 });
                    t.translations = None;
                }
            }
            if let Some(sc) = &t.scales {
                if sc.iter().all(|v| (v - sc[0]).abs() < 1e-5) {
                    t.settings.scale_range = QuantRange { start: sc[0], length: 0.1 };
                    t.scales = None;
                }
            }
            if let Some(tr) = &t.translations {
                for axis in 0..3 {
                    t.settings.translation_range[axis] = range_of(tr.iter().map(|v| [v.x, v.y, v.z][axis]));
                }
            }
            if let Some(sc) = &t.scales {
                t.settings.scale_range = range_of(sc.iter().copied());
            }
            // Valve writes a static channel's window as (value, 0.1), never zero-length.
            if t.translations.is_none() {
                for r in &mut t.settings.translation_range {
                    if r.length == 0.0 {
                        r.length = 0.1;
                    }
                }
            }
            if t.scales.is_none() && t.settings.scale_range.length == 0.0 {
                t.settings.scale_range.length = 0.1;
            }
            t.settings.rotation_static = t.rotations.is_none();
            t.settings.translation_static = t.translations.is_none();
            t.settings.scale_static = t.scales.is_none();
        }
        let (blob, offsets) = encode_compressed_pose(&work);
        let mut tree = s2_resource::kv3::data_document(template, Default::default()).map_err(|e| e.to_string())?.to_value();
        if let Some(x) = obj_get_mut(&mut tree, "m_nNumFrames") {
            set_num(x, work.frame_count as f64);
        }
        if let Some(x) = obj_get_mut(&mut tree, "m_flDuration") {
            set_num(x, work.duration as f64);
        }
        if let Some(x) = obj_get_mut(&mut tree, "m_compressedPoseData") {
            *x = Kv::Blob(blob);
        }
        if let Some(Kv::Array(a)) = obj_get_mut(&mut tree, "m_compressedPoseOffsets") {
            let proto = a.first().cloned().unwrap_or(Kv::UInt(0));
            *a = offsets
                .iter()
                .map(|&o| {
                    let mut v = proto.clone();
                    set_num(&mut v, o as f64);
                    v
                })
                .collect();
        }
        if let Some(rm) = obj_get_mut(&mut tree, "m_rootMotion") {
            if let Some(x) = obj_get_mut(rm, "m_nNumFrames") {
                set_num(x, work.frame_count as f64);
            }
        }
        if new_clip {
            // The template's sounds and footsteps don't belong to the new animation, but the list
            // must not end up empty: an empty event list is written in a shape Valve's files never
            // use, and the game then refuses the clip (she stays in her bind pose). Keep the
            // harmless cloth event, or one stand-in like it.
            if let Some(Kv::Array(a)) = obj_get_mut(&mut tree, "m_events") {
                let is_legacy = |e: &Kv| e.get("_class").and_then(|c| c.as_str()) == Some("CNmLegacyEvent");
                let first = a.first().cloned();
                a.retain(|e| is_legacy(e));
                if a.is_empty() {
                    if let Some(Kv::Object(mut m)) = first {
                        m.retain(|(k, _)| matches!(k.as_str(), "_class" | "m_flDuration" | "m_flStartTime" | "m_syncID"));
                        for (k, v) in m.iter_mut() {
                            match k.as_str() {
                                "_class" => *v = Kv::String("CNmLegacyEvent".into()),
                                "m_flStartTime" | "m_flDuration" => {
                                    if let Some(x) = obj_get_mut(v, "m_flValue") {
                                        set_num(x, 0.0);
                                    }
                                }
                                _ => {}
                            }
                        }
                        m.push(("m_animEventClassName".into(), Kv::String("AE_CL_CLOTH_STIFFEN".into())));
                        a.push(Kv::Object(m));
                    }
                }
                if a.is_empty() {
                    a.push(cloth_event());
                }
            }
        }
        let Some(Kv::Array(ts)) = obj_get_mut(&mut tree, "m_trackCompressionSettings") else {
            return Err("clip has no track settings".into());
        };
        if ts.len() != work.tracks.len() {
            return Err("track count does not match the clip".into());
        }
        let mut read = 0u32;
        for (slot, t) in ts.iter_mut().zip(&work.tracks) {
            let st = &t.settings;
            for (k, b) in
                [("m_bIsRotationStatic", st.rotation_static), ("m_bIsTranslationStatic", st.translation_static), ("m_bIsScaleStatic", st.scale_static)]
            {
                if let Some(x) = obj_get_mut(slot, k) {
                    *x = Kv::Bool(b);
                }
            }
            let r = st.translation_range;
            for (k, q) in [("m_translationRangeX", r[0]), ("m_translationRangeY", r[1]), ("m_translationRangeZ", r[2]), ("m_scaleRange", st.scale_range)] {
                if let Some(o) = obj_get_mut(slot, k) {
                    if let Some(x) = obj_get_mut(o, "m_flRangeStart") {
                        set_num(x, q.start as f64);
                    }
                    if let Some(x) = obj_get_mut(o, "m_flRangeLength") {
                        set_num(x, q.length as f64);
                    }
                }
            }
            if let Some(Kv::Array(a)) = obj_get_mut(slot, "m_constantRotation") {
                let c = st.constant_rotation;
                for (x, v) in a.iter_mut().zip([c.x, c.y, c.z, c.w]) {
                    set_num(x, v as f64);
                }
            }
            if let Some(x) = obj_get_mut(slot, "m_nTrackReadOffset") {
                set_num(x, read as f64);
            }
            read += if st.rotation_static { 0 } else { 3 } + if st.translation_static { 0 } else { 3 } + if st.scale_static { 0 } else { 1 };
        }
        encode_like(template, &tree)
    }

    /// Turn one of a model's embedded (old-format) animations into an AnimGraph2 clip for
    /// `skel`, using `template` (any clip of that skeleton) for the file's shape. Bones the old
    /// animation does not move hold the model's rest pose.
    pub fn clip_from_embedded(template: &[u8], skel: &AnimSkeleton, vmdl_c: &[u8], name: &str) -> Result<Vec<u8>, String> {
        let model = morphic::model::decode(vmdl_c).map_err(|e| e.to_string())?;
        let src = model.animations.iter().find(|c| c.name == name).ok_or(format!("the model has no animation named {name}"))?;
        let mut clip = decode_nm_clip(template).map_err(|e| e.to_string())?;
        let frames = src.frame_count.max(1);
        let fps = if src.fps > 0.0 { src.fps } else { 30.0 };
        clip.frame_count = frames as u32;
        clip.duration = if frames > 1 { (frames - 1) as f32 / fps } else { 0.0 };
        clip.additive = false;
        for (i, t) in clip.tracks.iter_mut().enumerate() {
            let bone = skel.bones().get(i).and_then(|b| model.skeleton.find_bone(&b.name));
            let Some(b) = bone else {
                // Not in the model: keep the template's constants, nothing animated.
                t.rotations = None;
                t.translations = None;
                t.scales = None;
                continue;
            };
            let rest = &model.skeleton.bones[b];
            let track = src.tracks.iter().find(|x| x.bone == b);
            fn fit<T: Clone>(v: &Option<Vec<T>>, n: usize) -> Option<Vec<T>> {
                v.as_ref().filter(|v| v.len() == n).cloned()
            }
            t.rotations = track.and_then(|x| fit(&x.rotations, frames));
            t.translations = track.and_then(|x| fit(&x.translations, frames));
            t.scales = track.and_then(|x| fit(&x.scales, frames));
            if t.rotations.is_none() {
                t.settings.constant_rotation = rest.rotation;
            }
            if t.translations.is_none() {
                let p = rest.position;
                t.settings.translation_range = [p.x, p.y, p.z].map(|v| QuantRange { start: v, length: 0.0 });
            }
            if t.scales.is_none() {
                t.settings.scale_range = QuantRange { start: 1.0, length: 0.0 };
            }
        }
        // Old-format animations carry an axis change in the root bone; AnimGraph2 clips keep the
        // root still at the origin. Move the root's transform into its children instead.
        let n = frames as usize;
        let track_of = |b: usize| skel.bones().iter().position(|x| x.name.eq_ignore_ascii_case(&model.skeleton.bones[b].name));
        if let Some(root_b) = model.skeleton.bones.iter().position(|b| b.parent.is_none()) {
            if let Some(r) = track_of(root_b).filter(|&r| r < clip.tracks.len()) {
                let (rq, rt) = (rotations(&clip, r), translations(&clip, r));
                let kids: Vec<usize> = (0..model.skeleton.bones.len())
                    .filter(|&b| model.skeleton.bones[b].parent == Some(root_b))
                    .filter_map(track_of)
                    .filter(|&i| i < clip.tracks.len())
                    .collect();
                for i in kids {
                    let (q, t) = (rotations(&clip, i), translations(&clip, i));
                    clip.tracks[i].rotations = Some((0..n).map(|f| qnorm(qmul(rq[f], q[f]))).collect());
                    clip.tracks[i].translations = Some((0..n).map(|f| vadd(rt[f], qrot(rq[f], t[f]))).collect());
                }
                let t = &mut clip.tracks[r];
                t.rotations = None;
                t.translations = None;
                t.settings.constant_rotation = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
                t.settings.translation_range = [QuantRange { start: 0.0, length: 0.0 }; 3];
            }
        }
        let reference = decode_nm_clip(template).map_err(|e| e.to_string())?;
        place_like(&mut clip, &reference, skel, &model.skeleton);
        write_clip(template, &clip, true)
    }

    /// Put `clip` where `reference` stands at its first frame, facing the same way, with the head
    /// at the same spot (menu cameras are framed for the clip they were made with).
    fn place_like(clip: &mut NmClip, reference: &NmClip, skel: &AnimSkeleton, model_skel: &morphic::model::Skeleton) {
        let track_of = |b: usize| skel.bones().iter().position(|x| x.name.eq_ignore_ascii_case(&model_skel.bones[b].name));
        // Stand where the template's clip stands, facing the same way (so a menu camera framed
        // for that clip still frames this one).
        if let Some(p) = skel.bone_index("pelvis").filter(|&p| p < clip.tracks.len() && p < reference.tracks.len()) {
            let (want_q, want_t) = (rotations(&reference, p)[0], translations(&reference, p)[0]);
            let (have_q, have_t) = (rotations(&clip, p), translations(&clip, p));
            let d = qmul(want_q, qconj(have_q[0]));
            let yaw = qnorm(Quat { x: 0.0, y: 0.0, z: d.z, w: d.w });
            let first = qrot(yaw, have_t[0]);
            let shift = Vec3 { x: want_t.x - first.x, y: want_t.y - first.y, z: 0.0 };
            clip.tracks[p].rotations = Some(have_q.iter().map(|q| qnorm(qmul(yaw, *q))).collect());
            clip.tracks[p].translations = Some(have_t.iter().map(|t| vadd(qrot(yaw, *t), shift)).collect());
            // Then move the whole body so the head is where the template's head is: menu cameras
            // frame the face.
            let head_at = |c: &NmClip| -> Option<Vec3> {
                let mut b = model_skel.find_bone("head")?;
                let mut pos = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
                loop {
                    let i = track_of(b).filter(|&i| i < c.tracks.len())?;
                    pos = vadd(translations(c, i)[0], qrot(rotations(c, i)[0], pos));
                    match model_skel.bones[b].parent {
                        Some(up) => b = up,
                        None => break,
                    }
                }
                Some(pos)
            };
            if let (Some(want), Some(have)) = (head_at(&reference), head_at(clip)) {
                let d = Vec3 { x: want.x - have.x, y: want.y - have.y, z: want.z - have.z };
                if let Some(t) = clip.tracks[p].translations.as_mut() {
                    for v in t.iter_mut() {
                        *v = vadd(*v, d);
                    }
                }
            }
        }
    }

    fn vadd(a: Vec3, b: Vec3) -> Vec3 {
        Vec3 { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
    }
    /// `v` turned by `q`.
    fn qrot(q: Quat, v: Vec3) -> Vec3 {
        let p = qmul(qmul(q, Quat { x: v.x, y: v.y, z: v.z, w: 0.0 }), qconj(q));
        Vec3 { x: p.x, y: p.y, z: p.z }
    }
    /// Per-frame translations of a track (its constant repeated when the channel is static).
    fn translations(clip: &NmClip, i: usize) -> Vec<Vec3> {
        let t = &clip.tracks[i];
        t.translations.clone().unwrap_or_else(|| {
            let r = t.settings.translation_range;
            vec![Vec3 { x: r[0].start, y: r[1].start, z: r[2].start }; clip.frame_count as usize]
        })
    }

    /// Names of a model's embedded (old-format) animations.
    pub fn embedded_names(vmdl_c: &[u8]) -> Vec<(String, f32)> {
        morphic::model::decode(vmdl_c)
            .map(|m| m.animations.iter().map(|c| (c.name.clone(), if c.fps > 0.0 { c.frame_count.saturating_sub(1) as f32 / c.fps } else { 0.0 })).collect())
            .unwrap_or_default()
    }
}

pub use old::{clip_from_embedded, embedded_names};

// ---- Menu camera repair ---------------------------------------------------------------------

const OFFSET_EPS: f32 = 1e-3;
const ROTATION_EPS: f32 = 1e-4;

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

fn kept_bone(b: &str) -> String {
    format!("kept the mod's bone, the game's {b:?} is not in this model's skeleton")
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
            notes.add(name, format!("left out what followed the game's {:?}, which is not in this model's skeleton", i.bone));
        }
        keep
    });
    for (k, i) in a.influences.iter_mut().enumerate() {
        if has_bone(bones, &i.bone) {
            continue;
        }
        notes.add(name, kept_bone(&i.bone));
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

/// What the camera repair did to a mod model.
#[derive(Debug, Default, PartialEq)]
pub struct CameraRepair {
    /// The repaired file; `None` when nothing changed.
    pub bytes: Option<Vec<u8>>,
    pub repaired: Vec<String>,
    /// What could not be put back, and why.
    pub skipped: Vec<String>,
}

/// Put the camera attachments of a mod model back where the game's model has them, one attachment at a time.
pub fn restore_menu_cameras(mod_vmdl: &[u8], game_vmdl: &[u8]) -> Result<CameraRepair, String> {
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
            out.skipped.push(format!("scene cameras named in the {who} model text: not checked, {e}"));
        }
        for c in cams.attachments.into_iter().filter(|c| c.present) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&c.name)) {
                names.push(c.name);
            }
        }
    }
    let bones = bone_names(&mine);
    let meshes: Vec<Vec<s2_model::Attachment>> = mine.meshes().map(|m| m.attachments()).collect::<Result<_, _>>().map_err(err)?;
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
                notes.add(name, kept_bone(&b));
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
        assert_eq!(err, "resource reference not found in DATA: models/x.vnmclip");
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
