//! Animation graph variations (`*.vnmgraph+<hero>.vnmgraph_c`).
//!
//! A hero's animation graph is shared; each hero ships a "variation" per sub-graph that lists
//! the clips it plays (`m_resources`, one per data slot). Clip nodes in the graph pick a slot by
//! index (`m_nDataSlotIdx`) and are named by `m_nodePaths`, e.g. `Hero_UI/Hero_Select/ui_hero_select`.
//! Swapping a clip means pointing a slot at another `.vnmclip` of the same skeleton.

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
    let v = decode(bytes)?;
    Ok(ClipMeta {
        duration: v.get("m_flDuration").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        frames: v.get("m_nNumFrames").and_then(|x| x.as_f64()).unwrap_or(0.0) as u32,
        additive: v.get("m_bIsAdditive").and_then(|x| x.as_bool()).unwrap_or(false),
        skeleton: v.get("m_skeleton").and_then(|x| x.as_str()).unwrap_or("").to_string(),
    })
}

// ---- Neck twist ------------------------------------------------------------------------------
//
// Some clips turn the head far from its rest pose relative to the neck (Holliday's hero-select
// clip: 79 degrees). Her scarf hides the twist; a custom model with a bare neck shows it wringing
// at one ring of vertices. `soften_neck` spreads that turn down over the neck and upper spine
// while keeping the head pointing the same way, and re-encodes the clip in place.

use morphic::model::{decode_nm_clip, NmClip, NmSkeleton, Quat, Vec3};
use std::collections::HashMap;

/// Rest (bind) rotation of each bone, parent-relative, from a model's `m_modelSkeleton`.
pub fn rest_rotations(vmdl_c: &[u8]) -> Result<HashMap<String, Quat>, String> {
    let v = decode(vmdl_c)?;
    let sk = v.get("m_modelSkeleton").ok_or("model has no skeleton")?;
    let names = sk.get("m_boneName").and_then(|x| x.as_array()).ok_or("no bone names")?;
    let rots = sk.get("m_boneRotParent").and_then(|x| x.as_array()).ok_or("no bone rotations")?;
    let mut out = HashMap::new();
    for (n, r) in names.iter().zip(rots) {
        let (Some(n), Some(r)) = (n.as_str(), r.as_array()) else { continue };
        let f = |i: usize| r.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
        out.insert(n.to_string(), Quat { x: f(0), y: f(1), z: f(2), w: f(3) });
    }
    Ok(out)
}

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
/// `t` of the way from no rotation to `q` (shortest path).
fn qscale(q: Quat, t: f32) -> Quat {
    let q = if q.w < 0.0 { Quat { x: -q.x, y: -q.y, z: -q.z, w: -q.w } } else { q };
    let angle = 2.0 * q.w.min(1.0).acos();
    let s = (angle / 2.0).sin();
    if s < 1e-6 {
        return Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    }
    let (ax, ay, az) = (q.x / s, q.y / s, q.z / s);
    let h = angle * t / 2.0;
    qnorm(Quat { x: ax * h.sin(), y: ay * h.sin(), z: az * h.sin(), w: h.cos() })
}

fn track_index(skel: &NmSkeleton, name: &str) -> Option<usize> {
    skel.bone_names.iter().position(|n| n.eq_ignore_ascii_case(name))
}

/// Per-frame rotations of a track (its constant repeated when the channel is static).
fn rotations(clip: &NmClip, i: usize) -> Vec<Quat> {
    let t = &clip.tracks[i];
    t.rotations.clone().unwrap_or_else(|| vec![t.settings.constant_rotation; clip.frame_count as usize])
}

/// How far the clip turns the head away from its rest pose relative to the neck, at most
/// (degrees). `None` for additive clips or when the skeleton has no head/neck.
pub fn head_turn(clip_bytes: &[u8], skel: &NmSkeleton, rest: &HashMap<String, Quat>) -> Option<f32> {
    let clip = decode_nm_clip(clip_bytes).ok()?;
    if clip.additive {
        return None;
    }
    let h = track_index(skel, "head")?;
    let rh = *rest.get("head")?;
    rotations(&clip, h).into_iter().map(|q| qangle(q, rh)).reduce(f32::max)
}

/// Spread the head's turn over head, neck and upper spine: the head keeps `keep` of its turn
/// away from rest, the neck takes the rest (and passes part of its own on to `spine_3`). The
/// head ends up facing the same way in every frame.
pub fn soften_neck(clip_bytes: &[u8], skel: &NmSkeleton, rest: &HashMap<String, Quat>, keep: f32) -> Result<Vec<u8>, String> {
    let mut clip = decode_nm_clip(clip_bytes).map_err(|e| e.to_string())?;
    if clip.additive {
        return Err("additive clips are left alone".into());
    }
    let idx = |n: &str| track_index(skel, n).filter(|&i| i < clip.tracks.len()).ok_or(format!("clip has no {n} track"));
    let (h, n, s) = (idx("head")?, idx("neck_0")?, idx("spine_3")?);
    let rest_of = |b: &str| rest.get(b).copied().ok_or(format!("model has no {b} bone"));
    let (rh, rn) = (rest_of("head")?, rest_of("neck_0")?);
    let (mut qh, mut qn, mut qs) = (rotations(&clip, h), rotations(&clip, n), rotations(&clip, s));
    for f in 0..clip.frame_count as usize {
        // head -> neck, keeping neck*head the same
        let dh = qmul(qconj(rh), qh[f]);
        let new_h = qnorm(qmul(rh, qscale(dh, keep)));
        let new_n = qnorm(qmul(qmul(qn[f], qh[f]), qconj(new_h)));
        // neck -> spine_3, keeping spine*neck the same
        let dn = qmul(qconj(rn), new_n);
        let new_n2 = qnorm(qmul(rn, qscale(dn, (1.0 + keep) / 2.0)));
        let new_s = qnorm(qmul(qmul(qs[f], new_n), qconj(new_n2)));
        qh[f] = new_h;
        qn[f] = new_n2;
        qs[f] = new_s;
    }
    clip.tracks[h].rotations = Some(qh);
    clip.tracks[n].rotations = Some(qn);
    clip.tracks[s].rotations = Some(qs);
    write_clip(clip_bytes, &clip, false)
}

// ---- Writing clips ---------------------------------------------------------------------------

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
        for (k, b) in [("m_bIsRotationStatic", st.rotation_static), ("m_bIsTranslationStatic", st.translation_static), ("m_bIsScaleStatic", st.scale_static)] {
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
pub fn clip_from_embedded(template: &[u8], skel: &NmSkeleton, vmdl_c: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let model = morphic::model::decode(vmdl_c).map_err(|e| e.to_string())?;
    let src = model.animations.iter().find(|c| c.name == name).ok_or(format!("the model has no animation named {name}"))?;
    let mut clip = decode_nm_clip(template).map_err(|e| e.to_string())?;
    let frames = src.frame_count.max(1);
    let fps = if src.fps > 0.0 { src.fps } else { 30.0 };
    clip.frame_count = frames as u32;
    clip.duration = if frames > 1 { (frames - 1) as f32 / fps } else { 0.0 };
    clip.additive = false;
    for (i, t) in clip.tracks.iter_mut().enumerate() {
        let bone = skel.bone_names.get(i).and_then(|n| model.skeleton.find_bone(n));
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
    let track_of = |b: usize| skel.bone_names.iter().position(|x| x.eq_ignore_ascii_case(&model.skeleton.bones[b].name));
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
fn place_like(clip: &mut NmClip, reference: &NmClip, skel: &NmSkeleton, model_skel: &morphic::model::Skeleton) {
    let track_of = |b: usize| skel.bone_names.iter().position(|x| x.eq_ignore_ascii_case(&model_skel.bones[b].name));
    // Stand where the template's clip stands, facing the same way (so a menu camera framed
    // for that clip still frames this one).
    if let Some(p) = track_index(skel, "pelvis").filter(|&p| p < clip.tracks.len() && p < reference.tracks.len()) {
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

/// A copy of `clip_bytes` placed where `reference_bytes` stands (see `place_like`).
pub fn place_clip(clip_bytes: &[u8], reference_bytes: &[u8], skel: &NmSkeleton, vmdl_c: &[u8]) -> Result<Vec<u8>, String> {
    let model = morphic::model::decode(vmdl_c).map_err(|e| e.to_string())?;
    let mut clip = decode_nm_clip(clip_bytes).map_err(|e| e.to_string())?;
    if clip.additive {
        return Err("additive clips are left where they are".into());
    }
    let reference = decode_nm_clip(reference_bytes).map_err(|e| e.to_string())?;
    place_like(&mut clip, &reference, skel, &model.skeleton);
    write_clip(clip_bytes, &clip, false)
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

pub use morphic::model::NmSkeleton as AnimSkeleton;
pub use morphic::model::Quat as AnimQuat;

pub fn decode_skeleton(vnmskel_c: &[u8]) -> Result<NmSkeleton, String> {
    morphic::model::decode_nm_skeleton(vnmskel_c).map_err(|e| e.to_string())
}

// ---- Menu camera repair ---------------------------------------------------------------------

fn kv_f32s(v: Option<&Kv>) -> Option<Vec<f32>> {
    match v? {
        Kv::Array(a) => a
            .iter()
            .map(|x| match x {
                Kv::Double(d) => Some(*d as f32),
                Kv::Int(i) => Some(*i as f32),
                Kv::UInt(i) => Some(*i as f32),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// Attachment offsets in the mesh blocks `blocks`: (block index, attachment index, name, offset).
fn camera_points(vmdl_c: &[u8], blocks: &[usize]) -> Result<Vec<(usize, usize, String, [f32; 3])>, String> {
    let res = s2_resource::Resource::parse(vmdl_c).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for &bi in blocks {
        let Some(bytes) = res.block(bi) else { continue };
        let Ok(v) = s2_kv3::decode_with(bytes, s2_kv3::DecodeOptions::lenient(None)).map(|d| d.to_value()) else { continue };
        let Some(Kv::Array(list)) = v.get("m_attachments") else { continue };
        for (ai, a) in list.iter().enumerate() {
            let Some(v) = a.get("value") else { continue };
            let Some(name) = v.get("m_name").and_then(|n| n.as_str()) else { continue };
            let Some(Kv::Array(offs)) = v.get("m_vInfluenceOffsets") else { continue };
            let Some(o) = kv_f32s(offs.first()) else { continue };
            if o.len() >= 3 {
                out.push((bi, ai, name.to_string(), [o[0], o[1], o[2]]));
            }
        }
    }
    Ok(out)
}

// Kept from before s2-model: its attachment edit refuses meshes that disagree, so each mesh's offset is set alone.
fn restore_offsets_by_block(vmdl_c: &[u8], blocks: &[usize], want: &[(String, [f32; 3])]) -> Result<Option<Vec<u8>>, String> {
    use s2_kv3::{Number, Path};
    let res = s2_resource::Resource::parse(vmdl_c).map_err(|e| e.to_string())?;
    let mut per_block: std::collections::BTreeMap<usize, Vec<(Path, Number)>> = Default::default();
    for (bi, ai, name, off) in camera_points(vmdl_c, blocks)? {
        let Some((_, to)) = want.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)) else { continue };
        for axis in 0..3 {
            if (off[axis] - to[axis]).abs() > OFFSET_EPS {
                let path = Path::root().key("m_attachments").index(ai).key("value").key("m_vInfluenceOffsets").index(0).index(axis);
                per_block.entry(bi).or_default().push((path, Number::Double(to[axis].into())));
            }
        }
    }
    if per_block.is_empty() {
        return Ok(None);
    }
    let mut buf = res.to_buf();
    for (bi, edits) in &per_block {
        let bytes = res.block(*bi).ok_or("missing block")?;
        let mended = s2_kv3::mended(bytes).map_err(|e| e.to_string())?;
        let patched = s2_kv3::patch::set_numbers(mended.as_deref().unwrap_or(bytes), edits).map_err(|e| format!("camera points: {e}"))?;
        if let Some((path, why)) = patched.skipped.first() {
            return Err(format!("camera points: {path}: {why:?}"));
        }
        buf.replace(*bi, patched.bytes).map_err(|e| e.to_string())?;
    }
    Ok(Some(buf.encode()))
}

const OFFSET_EPS: f32 = 1e-3;
const ROTATION_EPS: f32 = 1e-4;

fn far<const N: usize>(a: &[f32; N], b: &[f32; N], eps: f32) -> bool {
    a.iter().zip(b).any(|(x, y)| (x - y).abs() > eps)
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

/// Put a mod model's camera attachments (those a camera of the game's model reads) back where the
/// game's model has them, in every mesh. `None` when they already match.
pub fn restore_menu_cameras(mod_vmdl: &[u8], game_vmdl: &[u8]) -> Result<Option<Vec<u8>>, String> {
    use s2_model::{Limits, Model};
    let lenient = Limits::default().with_lenient(true);
    let err = |e: s2_model::Error| e.to_string();
    let game = Model::parse_with(game_vmdl, lenient).map_err(err)?;
    let mut mine = Model::parse_with(mod_vmdl, lenient).map_err(err)?;
    let theirs = game.attachments().map_err(err)?;
    let names: Vec<String> = game.camera_attachments().map_err(err)?.attachments.into_iter().filter(|c| c.present).map(|c| c.name).collect();
    let meshes: Vec<Vec<s2_model::Attachment>> = mine.meshes().map(|m| m.attachments()).collect::<Result<_, _>>().map_err(err)?;
    let blocks: Vec<usize> = mine.meshes().map(|m| m.block()).collect();
    let mut changed = false;
    let mut by_block = Vec::new();
    for name in &names {
        let Some(want) = theirs.iter().find(|a| a.key.eq_ignore_ascii_case(name)) else { continue };
        let mut edits = Vec::new();
        for have in meshes.iter().filter_map(|m| m.iter().find(|a| a.key.eq_ignore_ascii_case(name))) {
            for (k, (w, h)) in want.influences.iter().zip(&have.influences).enumerate() {
                if let Some(e) = camera_edit(k, w, h).filter(|e| !edits.contains(e)) {
                    edits.push(e);
                }
            }
        }
        for e in &edits {
            match mine.set_attachment(name, e) {
                Ok(()) => changed = true,
                Err(s2_model::Error::AttachmentsDisagree(_)) => {
                    if let Some(i) = want.influences.first() {
                        by_block.push((name.clone(), i.offset));
                    }
                    break;
                }
                Err(e) => return Err(format!("camera {name}: {e}")),
            }
        }
    }
    let out = if changed { Some(mine.to_bytes().map_err(err)?) } else { None };
    if by_block.is_empty() {
        return Ok(out);
    }
    let base = out.clone().unwrap_or_else(|| mod_vmdl.to_vec());
    Ok(restore_offsets_by_block(&base, &blocks, &by_block)?.or(out))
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

    // A camera attachment in the saver's shape: one influence on `root_motion`, three slots.
    fn camera(name: &str, offset: [f64; 3], rotation: [f64; 4]) -> Value {
        let d = |v: &[f64]| Value::Array(v.iter().map(|x| Value::Double(*x)).collect());
        let value = Value::Object(vec![
            ("m_name".into(), Value::String(name.into())),
            ("m_influenceNames".into(), Value::Array(vec![Value::String("root_motion".into()), Value::String(String::new()), Value::String(String::new())])),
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
        let lz4 = Compression::Lz4 { frame_size: 16384 };
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: lz4, dict_id: 0 };
        let enc = |v: &Value| Document::new(header, Node::from_value(v, Version::V5).unwrap()).encode().unwrap();
        let mdat = |m: usize| {
            let (x, z, r) = moved(m);
            let list = vec![
                camera("portrait_camera", [x, -95.0, 28.0], [0.0, 0.0, 0.98, 0.2]),
                camera("standing_pivot", [0.0, 0.0, z], r),
                camera("near_00", [-16.0, -16.0, 86.0], UP),
                camera("head_fx", [1.0, 2.0, 3.0], UP),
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
        buf.push(FourCC::DATA, enc(&Value::Object(vec![("m_name".into(), Value::String("t".into()))]))).unwrap();
        buf.encode()
    }

    fn mesh_attachments(model: &[u8]) -> Vec<Vec<s2_model::Attachment>> {
        let m = s2_model::Model::parse(model).unwrap();
        m.meshes().map(|x| x.attachments().unwrap()).collect()
    }

    #[test]
    fn menu_cameras_go_back_where_the_game_has_them() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        assert_eq!(restore_menu_cameras(&game, &game).unwrap(), None);
        // Offset, pivot and rotation moved in both meshes.
        let moved = camera_model(|_| (265.0, 90.0, [0.0, 0.5, 0.0, 0.866]));
        let fixed = restore_menu_cameras(&moved, &game).unwrap().unwrap();
        assert_eq!(mesh_attachments(&fixed), mesh_attachments(&game));
        assert_eq!(fixed, game);
    }

    #[test]
    fn menu_cameras_go_back_in_meshes_that_disagree() {
        let game = camera_model(|_| (255.0, 86.0, UP));
        let moved = camera_model(|m| (if m == 0 { 265.0 } else { 255.0 }, 86.0, UP));
        let fixed = restore_menu_cameras(&moved, &game).unwrap().unwrap();
        assert_eq!(mesh_attachments(&fixed), mesh_attachments(&game));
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
        let fixed = restore_menu_cameras(&buf.encode(), &game).unwrap().unwrap();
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
            assert!(restore_menu_cameras(&moved, &game).unwrap().unwrap() == game, "{p}");
        }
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
