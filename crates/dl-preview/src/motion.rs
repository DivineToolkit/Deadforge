//! Clips as tracks of a model's own bones, and as files the viewer plays.

use std::collections::HashMap;

use s2_anim::{Clip, EmbeddedAnimation, EmbeddedAnimations, Skeleton, Transform};
use s2_resource::{FourCC, Resource};
use serde_json::json;

use crate::glb::{Glb, List, Use};
use crate::rig::{add_bones, Rig};
use crate::PreviewError;

/// Source XYZ inches, then yaw in radians.
pub(crate) type Sample = [f32; 4];

#[derive(Default)]
pub(crate) struct Track {
    pub bone: usize,
    pub translation: Option<Vec<[f32; 3]>>,
    pub rotation: Option<Vec<[f32; 4]>>,
    pub scale: Option<Vec<f32>>,
}

/// A clip on a model's bones, one sample a frame.
#[derive(Default)]
pub(crate) struct Motion {
    pub name: String,
    pub fps: f32,
    pub frames: usize,
    pub looping: bool,
    pub additive: bool,
    pub tracks: Vec<Track>,
    /// Where the whole model goes, a sample a frame; empty when it stays.
    pub movement: Vec<Sample>,
}

/// The most poses a clip may hold; the game's largest has 281,096.
const MAX_POSES: u64 = 6_000_000;

fn bounded(name: &str, frames: u32, bones: usize) -> Result<usize, PreviewError> {
    if u64::from(frames).saturating_mul(bones as u64) > MAX_POSES {
        return Err(PreviewError::Decode(format!("clip {name} says it holds {frames} frames of {bones} bones, which no clip does")));
    }
    Ok(frames as usize)
}

fn speed(fps: f32) -> f32 {
    if fps > 0.0 && fps.is_finite() {
        fps
    } else {
        30.0
    }
}

fn turned(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let at = |rotation| Transform { rotation, ..Transform::IDENTITY };
    at(a).then(&at(b)).rotation
}

/// An additive clip holds offsets: played alone, they go on the rest pose, as the engine adds them.
fn over_rest(rig: &Rig, track: &mut Track) {
    let rest = rig.bones[track.bone].rest;
    track.translation.iter_mut().flatten().for_each(|p| *p = std::array::from_fn(|k| rest.position[k] + p[k]));
    track.rotation.iter_mut().flatten().for_each(|q| *q = turned(rest.rotation, *q));
    track.scale.iter_mut().flatten().for_each(|s| *s += rest.scale);
}

/// A stored offset keeps scale 1 where a clip file keeps 0, so it multiplies.
fn offset_over_rest(rig: &Rig, track: &mut Track) {
    let rest = rig.bones[track.bone].rest;
    track.translation.iter_mut().flatten().for_each(|p| *p = std::array::from_fn(|k| rest.position[k] + p[k]));
    track.rotation.iter_mut().flatten().for_each(|q| *q = turned(rest.rotation, *q));
    track.scale.iter_mut().flatten().for_each(|s| *s *= rest.scale);
}

/// The angle between two rotations.
fn apart(a: [f32; 4], b: [f32; 4]) -> f64 {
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
pub(crate) fn holds_offsets(all: &EmbeddedAnimations, index: usize) -> bool {
    let Some(last) = all.animations().get(index).and_then(|a| a.frame_count.checked_sub(1)) else { return false };
    let (mut samples, mut to_identity, mut to_rest) = (0, 0.0, 0.0);
    for f in [0, last.div_ceil(2), last] {
        let Ok(pose) = all.frame(index, f) else { continue };
        for (bone, sample) in all.bones().iter().zip(&pose) {
            let rest = bone.pose.rotation;
            if let Some(q) = sample.rotation.filter(|_| rest[3].abs() < 0.97) {
                samples += 1;
                to_identity += apart(q, Transform::IDENTITY.rotation);
                to_rest += apart(q, rest);
            }
        }
    }
    samples >= 3 && to_identity < 0.5 * to_rest
}

/// A clip or skeleton file; what the game refuses only for an empty list, as older tools wrote them, reads too.
pub(crate) fn read_file<T>(file: &[u8], parse: fn(&[u8]) -> s2_anim::Result<T>) -> s2_anim::Result<T> {
    parse(file).or_else(|e| mended(file).and_then(|f| parse(&f).ok()).ok_or(e))
}

fn mended(file: &[u8]) -> Option<Vec<u8>> {
    let r = Resource::parse(file).ok()?;
    let data = s2_kv3::mended(r.data().ok()?).ok()??;
    let mut out = r.to_buf();
    out.replace_kind(FourCC::DATA, data).ok()?;
    Some(out.encode())
}

/// A clip file on the bones that `skel` names like the model does.
pub(crate) fn from_loose(clip: &Clip, skel: &Skeleton, rig: &Rig, name: &str) -> Result<Motion, PreviewError> {
    let bad = |e: s2_anim::Error| PreviewError::Decode(format!("clip {name}: {e}"));
    let order = skel.track_order(rig.bones.iter().map(|b| b.name.as_str()));
    let mapped: Vec<(usize, usize)> = order.into_iter().enumerate().filter_map(|(bone, t)| Some((bone, t.filter(|&t| t < clip.tracks().len())?))).collect();
    let frames = bounded(name, clip.frame_count(), clip.tracks().len())?;
    let poses = if mapped.is_empty() { Vec::new() } else { clip.frames().map_err(bad)? };
    let tracks = mapped
        .into_iter()
        .map(|(bone, t)| {
            let mut track = Track {
                bone,
                translation: Some(poses.iter().map(|p| p[t].translation).collect()),
                rotation: Some(poses.iter().map(|p| p[t].rotation).collect()),
                scale: Some(poses.iter().map(|p| p[t].scale).collect()),
            };
            if clip.is_additive() {
                over_rest(rig, &mut track);
            }
            track
        })
        .collect();
    let fps = if clip.duration() > 0.0 && frames > 1 { (frames - 1) as f32 / clip.duration() } else { 30.0 };
    let movement = root_samples(&clip.root_motion().transforms, frames).unwrap_or_default();
    Ok(Motion { name: name.into(), fps: speed(fps), frames, looping: true, additive: clip.is_additive(), tracks, movement })
}

/// The name a creator knows: stored ones may start with an `@`.
pub(crate) fn shown_name(a: &EmbeddedAnimation) -> &str {
    a.name.strip_prefix('@').unwrap_or(&a.name)
}

pub(crate) fn shown_fps(a: &EmbeddedAnimation) -> f32 {
    speed(a.fps)
}

/// Each stored bone's place in the model: by its exact name, else by the only one that differs in case.
fn places(all: &EmbeddedAnimations, rig: &Rig) -> Vec<Option<usize>> {
    let exact: HashMap<&str, usize> = rig.bones.iter().enumerate().rev().map(|(i, b)| (b.name.as_str(), i)).collect();
    let mut loose: HashMap<String, Option<usize>> = HashMap::new();
    for (i, b) in rig.bones.iter().enumerate() {
        loose.entry(b.name.to_ascii_lowercase()).and_modify(|x| *x = None).or_insert(Some(i));
    }
    let of = |name: &str| exact.get(name).copied().or_else(|| loose.get(&name.to_ascii_lowercase()).copied().flatten());
    all.bones().iter().map(|b| of(&b.name)).collect()
}

/// An animation stored in the model itself.
pub(crate) fn from_embedded(all: &EmbeddedAnimations, index: usize, rig: &Rig) -> Result<Motion, PreviewError> {
    let a = all.animations().get(index).ok_or_else(|| PreviewError::Decode(format!("no clip number {index}")))?;
    let name = shown_name(a);
    let places = places(all, rig);
    let mapped: Vec<(usize, usize)> = places.iter().enumerate().filter_map(|(k, b)| Some((k, (*b)?))).collect();
    let frames = bounded(name, a.frame_count, all.bones().len())?;
    let mut tracks: Vec<Track> = mapped.iter().map(|&(_, bone)| Track { bone, ..Track::default() }).collect();
    let offsets = !a.delta && holds_offsets(all, index);
    for f in 0..if mapped.is_empty() { 0 } else { frames } {
        let pose = all.frame(index, f as u32).map_err(|e| PreviewError::Decode(format!("clip {name}: {e}")))?;
        for (&(k, _), t) in mapped.iter().zip(&mut tracks) {
            // No sample in a delta or an offset means no change.
            let rest = if a.delta {
                Transform { scale: 0.0, ..Transform::IDENTITY }
            } else if offsets {
                Transform::IDENTITY
            } else {
                all.bones()[k].pose
            };
            // A channel begins with its first sample; frames without one rest.
            fn put<T: Copy>(list: &mut Option<Vec<T>>, sample: Option<T>, rest: T, f: usize, frames: usize) {
                if list.is_none() && sample.is_some() {
                    let mut v = Vec::with_capacity(frames);
                    v.resize(f, rest);
                    *list = Some(v);
                }
                if let Some(l) = list {
                    l.push(sample.unwrap_or(rest));
                }
            }
            put(&mut t.translation, pose[k].position, rest.translation, f, frames);
            put(&mut t.rotation, pose[k].rotation, rest.rotation, f, frames);
            put(&mut t.scale, pose[k].scale, rest.scale, f, frames);
        }
    }
    tracks.retain(|t| t.translation.is_some() || t.rotation.is_some() || t.scale.is_some());
    if a.delta {
        tracks.iter_mut().for_each(|t| over_rest(rig, t));
    } else if offsets {
        tracks.iter_mut().for_each(|t| offset_over_rest(rig, t));
    }
    let movement = along(&keys(a), frames);
    Ok(Motion { name: name.into(), fps: speed(a.fps), frames, looping: a.looping, additive: a.delta || offsets, tracks, movement })
}

/// The ends of an animation's movement: frame, and where the model is by then.
fn keys(a: &EmbeddedAnimation) -> Vec<(usize, Sample)> {
    let mut keys: Vec<(usize, Sample)> = Vec::new();
    for m in &a.movement {
        let Ok(end) = usize::try_from(m.end_frame) else { continue };
        let sample = [m.position[0], m.position[1], 0.0, m.angle.to_radians()];
        if sample.iter().all(|x| x.is_finite()) && keys.last().is_none_or(|(prev, _)| end > *prev) {
            keys.push((end, sample));
        }
    }
    if keys.iter().all(|(_, s)| *s == [0.0; 4]) {
        keys.clear();
    }
    keys
}

/// A sample a frame between the ends.
fn along(keys: &[(usize, Sample)], frames: usize) -> Vec<Sample> {
    if keys.is_empty() {
        return Vec::new();
    }
    let mut samples = Vec::with_capacity(frames);
    let (mut start, mut prev) = (0, [0.0f32; 4]);
    let mut last_heading = None;
    for &(end, mut next) in keys {
        // Segment headings may cross the signed 180 degree boundary.
        // Leave explicit full revolutions intact.
        let heading = next[3];
        if let Some(last) = last_heading {
            let delta: f32 = heading - last;
            if f32::abs(last) <= std::f32::consts::PI && heading.abs() <= std::f32::consts::PI {
                next[3] = prev[3] + if delta.abs() > std::f32::consts::PI { delta.sin().atan2(delta.cos()) } else { delta };
            }
        }
        last_heading = Some(heading);
        while samples.len() <= end && samples.len() < frames {
            let t = if end == start { 1.0 } else { (samples.len() - start) as f32 / (end - start) as f32 };
            samples.push(std::array::from_fn(|i| prev[i] + t * (next[i] - prev[i])));
        }
        (start, prev) = (end, next);
    }
    samples.resize(frames, prev);
    samples
}

/// Root motion as places and yaw, unwrapped so that turning through 180 degrees takes the short path.
fn root_samples(transforms: &[Transform], frames: usize) -> Option<Vec<Sample>> {
    let mut samples = Vec::with_capacity(transforms.len().min(frames));
    let mut yaw = 0.0f32;
    for t in transforms.iter().take(frames) {
        let ([px, py, pz], [x, y, z, w]) = (t.translation, t.rotation);
        let angle = (2.0 * (x * y + w * z)).atan2(1.0 - 2.0 * (y * y + z * z));
        let diff = angle - yaw;
        yaw += diff.sin().atan2(diff.cos());
        let sample = [px, py, pz, yaw];
        if sample.iter().any(|v| !v.is_finite()) {
            return None;
        }
        samples.push(sample);
    }
    if samples.iter().all(|s| *s == [0.0; 4]) {
        return None;
    }
    samples.resize(frames, *samples.last()?);
    Some(samples)
}

/// The bones and this one clip, no mesh. Bone names match the model's file, which is how the viewer joins them.
pub(crate) fn clip_glb(rig: &Rig, m: &Motion) -> Result<Vec<u8>, PreviewError> {
    let none = || PreviewError::Decode(format!("clip {} animates none of this model's bones", m.name));
    if m.tracks.is_empty() || m.frames == 0 {
        return Err(none());
    }
    let mut g = Glb::new();
    let nodes = add_bones(&mut g, rig)?.ok_or_else(none)?;
    let times: Vec<[f32; 1]> = (0..m.frames).map(|f| [f as f32 / m.fps]).collect();
    let times = g.floats(&times, Use::Data, true)?;
    let (mut samplers, mut channels) = (Vec::new(), Vec::new());
    for t in &m.tracks {
        let mut add = |path: &str, output: usize| {
            samplers.push(json!({ "input": times, "output": output, "interpolation": "LINEAR" }));
            channels.push(json!({ "sampler": samplers.len() - 1, "target": { "node": nodes.first + t.bone, "path": path } }));
        };
        if let Some(rows) = &t.translation {
            add("translation", g.floats(rows, Use::Data, false)?);
        }
        if let Some(rows) = &t.rotation {
            add("rotation", g.floats(rows, Use::Data, false)?);
        }
        if let Some(rows) = &t.scale {
            let rows: Vec<[f32; 3]> = rows.iter().map(|s| [*s; 3]).collect();
            add("scale", g.floats(&rows, Use::Data, false)?);
        }
    }
    g.push(List::Animations, json!({ "name": m.name, "samplers": samplers, "channels": channels }));
    g.finish(vec![nodes.top])
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::rig::tests::bone;
    use crate::rig::Bone;
    use crate::testing::{anim, animations, at, bob_and_spin, file, skeleton, still, Anim};
    use crate::tests::game_file;
    use s2_model::BonePose;

    pub(crate) fn rig(bones: Vec<Bone>) -> Rig {
        Rig { bones, inverse_rest: Vec::new() }
    }
    fn root() -> Rig {
        rig(vec![bone("root", None, [0.0; 3], 1.0)])
    }
    fn embedded(rig: &Rig, a: Anim) -> Motion {
        let bones: Vec<_> = rig.bones.iter().map(|b| (b.name.as_str(), Transform::IDENTITY)).collect();
        from_embedded(&animations(&bones, &[a]), 0, rig).unwrap()
    }
    fn loose(poses: &[Transform], additive: bool) -> Clip {
        Clip::parse(&file(&[(FourCC::DATA, &still(poses, 2, 2, 0.5, additive))])).unwrap()
    }
    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn an_additive_clip_goes_on_the_rest_pose() {
        let rest = BonePose { position: [7.0, 0.0, 0.0], rotation: [1.0, 0.0, 0.0, 0.0], scale: 1.1 };
        let rig = rig(vec![Bone { name: "root".into(), parent: None, rest }]);
        let delta = Transform { translation: [-2.0, 0.0, 0.0], scale: 0.0, rotation: [0.0, 1.0, 0.0, 0.0] };
        let skel = Skeleton::parse(&skeleton(&["root"])).unwrap();
        let m = from_loose(&loose(&[delta], true), &skel, &rig, "add").unwrap();
        let t = &m.tracks[0];
        assert_eq!(t.translation.as_ref().unwrap()[0][0], 5.0);
        assert_eq!(t.rotation.as_ref().unwrap()[0], [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(t.scale.as_ref().unwrap()[1], 1.1);
        assert!(m.additive && m.looping && m.frames == 2 && m.fps == 2.0);

        let m = embedded(&rig, Anim { delta: true, ..anim("d", 30.0, vec![vec![delta]]) });
        assert_eq!((m.additive, m.tracks[0].translation.as_ref().unwrap()[0][0]), (true, 5.0));
    }

    /// Half a turn around x, as far from identity as a rest rotation gets.
    const BENT: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

    #[test]
    fn a_stored_offset_is_composed_over_the_rest_pose() {
        let rest = BonePose { position: [7.0, 0.0, 0.0], rotation: BENT, scale: 1.1 };
        let rig = rig(vec![Bone { name: "root".into(), parent: None, rest }]);
        let stored = Transform { translation: rest.position, scale: 1.0, rotation: BENT };
        let of = |sample: Transform| {
            let a = anim("x", 30.0, vec![vec![sample]; 3]);
            from_embedded(&animations(&[("root", stored)], &[a]), 0, &rig).unwrap()
        };
        let m = of(Transform { translation: [-2.0, 0.0, 0.0], scale: 1.0, rotation: [0.0, 0.0, 0.6, 0.8] });
        let t = &m.tracks[0];
        assert!(m.additive);
        assert_eq!(t.translation.as_ref().unwrap()[0], [5.0, 0.0, 0.0]);
        // Rest then offset, in that order.
        assert!(close(&t.rotation.as_ref().unwrap()[0], &[0.8, -0.6, 0.0, 0.0]), "{:?}", t.rotation);
        // A sample near the rest rotation is a whole pose.
        let m = of(Transform { translation: [-2.0, 0.0, 0.0], scale: 1.0, rotation: BENT });
        assert_eq!((m.additive, m.tracks[0].translation.as_ref().unwrap()[0][0]), (false, -2.0));

        let mut track = Track { bone: 0, scale: Some(vec![1.0, 2.0]), ..Track::default() };
        offset_over_rest(&rig, &mut track);
        assert_eq!(track.scale.unwrap(), [1.1, 2.2]);

        // Frames without a sample of an offset change nothing.
        let turn = Transform { translation: [-2.0, 0.0, 0.0], scale: 1.0, rotation: [0.0, 0.0, 0.0, 1.0] };
        let a = Anim { cut: true, ..anim("cut", 30.0, vec![vec![turn; 2]; 3]) };
        let m = from_embedded(&animations(&[("root", stored), ("tip", stored)], &[a]), 0, &rig).unwrap();
        let t = &m.tracks[0];
        assert!(m.additive);
        assert_eq!((t.translation.as_ref().unwrap()[2], t.rotation.as_ref().unwrap()[2]), (rest.position, BENT));
    }

    #[test]
    fn offsets_are_told_by_the_bones_that_rest_far_from_identity() {
        let near = Transform { rotation: [0.0, 0.0, 0.1, 0.995], ..Transform::IDENTITY };
        let bent = Transform { rotation: BENT, ..Transform::IDENTITY };
        let of = |rest: Transform, frames: usize, sample: [f32; 4]| {
            let a = anim("x", 30.0, vec![vec![Transform { rotation: sample, ..Transform::IDENTITY }]; frames]);
            holds_offsets(&animations(&[("root", rest)], &[a]), 0)
        };
        assert!(of(bent, 3, [0.0, 0.0, 0.0, 1.0]));
        assert!(!of(bent, 3, BENT));
        // Halfway is nearer to neither.
        assert!(!of(bent, 3, [std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2]));
        // A bone that rests near identity tells nothing.
        assert!(!of(near, 3, [0.0, 0.0, 0.0, 1.0]));
    }

    /// Offsets and whole poses among the game's stored clips, which their names do not tell apart.
    #[test]
    #[ignore = "reads every model of the installed game"]
    fn the_games_stored_offsets_are_told_from_whole_poses() {
        let Some(corpus) = s2_testkit::Corpus::open() else { return };
        let vpk = s2_vpk::VpkArchive::open(corpus.install().game_vpk()).unwrap();
        let (mut stored, mut offsets) = (0, 0);
        let mut named = std::collections::BTreeMap::new();
        for e in vpk.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
            let Ok(Some(all)) = EmbeddedAnimations::parse(&vpk.read(e).unwrap()) else { continue };
            for (i, a) in all.animations().iter().enumerate() {
                let is = holds_offsets(&all, i);
                (stored, offsets) = (stored + 1, offsets + usize::from(is));
                if e.path() == "models/heroes_staging/haze/haze.vmdl_c" {
                    named.insert(shown_name(a).to_string(), is);
                }
            }
        }
        println!("{offsets} of {stored} stored clips are offsets");
        // The game at build 27545739.
        assert_eq!((stored, offsets), (15_066, 2_497));
        for name in ["loco_lean_n", "zipline_swing_additive", "flinch_melee_left_add", "invis_run_lean_center"] {
            assert_eq!(named.get(name), Some(&true), "{name}");
        }
        for name in ["zipline_swing_additive_overlap_center_null", "invis_run_lean_center_null", "primary_stand_idle_lean_r", "primary_idle"] {
            assert_eq!(named.get(name), Some(&false), "{name}");
        }
    }

    #[test]
    fn a_frame_without_a_sample_rests() {
        let rest = BonePose { position: [7.0, 0.0, 0.0], rotation: [1.0, 0.0, 0.0, 0.0], scale: 1.0 };
        let rig = rig(vec![Bone { name: "root".into(), parent: None, rest }]);
        let stored = Transform { translation: rest.position, scale: 1.0, rotation: rest.rotation };
        for delta in [false, true] {
            let a = Anim { delta, cut: true, ..anim("cut", 30.0, vec![vec![at([-2.0, 0.0, 0.0])]; 3]) };
            let m = from_embedded(&animations(&[("root", stored)], &[a]), 0, &rig).unwrap();
            let t = &m.tracks[0];
            let xs: Vec<f32> = t.translation.as_ref().unwrap().iter().map(|p| p[0]).collect();
            assert_eq!(xs, if delta { [5.0, 5.0, 7.0] } else { [-2.0, -2.0, 7.0] });
            assert_eq!(t.rotation.as_ref().unwrap()[2], rest.rotation);
        }
    }

    #[test]
    fn a_plain_clip_maps_by_name_without_case() {
        let skel = Skeleton::parse(&skeleton(&["PELVIS", "gone", "head"])).unwrap();
        let rig = rig(vec![bone("head", None, [0.0; 3], 1.0), bone("extra", None, [0.0; 3], 1.0), bone("pelvis", None, [0.0; 3], 1.0)]);
        let m = from_loose(&loose(&[at([1.0; 3]), at([2.0; 3]), at([3.0; 3])], false), &skel, &rig, "x").unwrap();
        let got: Vec<_> = m.tracks.iter().map(|t| (t.bone, t.translation.as_ref().unwrap()[1][0])).collect();
        assert_eq!(got, [(0, 3.0), (2, 1.0)]);
        assert_eq!(m.movement, [[0.0; 4], [4.0, 0.0, 0.0, 0.0]]);
    }

    #[test]
    fn stored_bones_match_exactly_then_by_the_only_other_case() {
        let rig = rig(["Hand", "hand", "Pelvis"].map(|n| bone(n, None, [0.0; 3], 1.0)).into());
        let all = animations(&["hand", "HAND", "pelvis"].map(|n| (n, Transform::IDENTITY)), &[bob_and_spin("a", 3, 30.0)]);
        assert_eq!(places(&all, &rig), [Some(1), None, Some(2)]);
    }

    #[test]
    fn stored_channels_keep_what_the_file_has() {
        let two = rig(vec![bone("root", None, [0.0; 3], 1.0), bone("arm", Some(0), [0.0; 3], 1.0)]);
        let m = embedded(&two, bob_and_spin("@bob", 31, 30.0));
        assert_eq!((m.name.as_str(), m.frames, m.fps, m.tracks.len()), ("bob", 31, 30.0, 1));
        let t = &m.tracks[0];
        assert!(t.scale.is_none() && t.translation.as_ref().unwrap().len() == 31);
        assert!(close(&t.rotation.as_ref().unwrap()[15], &[0.0, 0.0, 1.0, 0.0]));
        assert_eq!(embedded(&two, bob_and_spin("still", 3, 0.0)).fps, 30.0);
    }

    #[test]
    fn movement_is_not_in_the_bones() {
        let still = embedded(&root(), bob_and_spin("bob", 31, 30.0));
        let m =
            embedded(&root(), Anim { movement: vec![(10, [5.0, 0.0, 9.0], 0.0), (30, [25.0, 4.0, 0.0], 1f32.to_degrees())], ..bob_and_spin("bob", 31, 30.0) });
        assert_eq!(clip_glb(&root(), &still).unwrap(), clip_glb(&root(), &m).unwrap());
        assert!(still.movement.is_empty());
        let path = m.movement;
        assert_eq!((path.len(), path[0]), (31, [0.0; 4]));
        for (i, expected) in [(10, [5.0, 0.0, 0.0, 0.0]), (20, [15.0, 2.0, 0.0, 0.5]), (30, [25.0, 4.0, 0.0, 1.0])] {
            assert!(close(&path[i], &expected), "{:?}", path[i]);
        }
    }

    #[test]
    fn a_turn_crosses_the_half_circle_the_short_way() {
        let movement = [(0, 179f32), (10, -179.0), (20, -175.0), (-3, 0.0)].map(|(i, a)| (i, [0.0; 3], a)).to_vec();
        let path = embedded(&root(), Anim { movement, ..bob_and_spin("bob", 31, 30.0) }).movement;
        for (i, expected) in [(5, 180.), (15, 183.), (30, 185.)] {
            assert!((path[i][3].to_degrees() - expected).abs() < 0.001);
        }
    }

    #[test]
    fn root_motion_keeps_height_and_unwraps_yaw() {
        let turned = |degrees: f32| {
            let (z, w) = (degrees.to_radians() * 0.5).sin_cos();
            Transform { translation: [1.0, 2.0, 3.0], scale: 1.0, rotation: [0.0, 0.0, z, w] }
        };
        let path = root_samples(&[turned(179.0), turned(-179.0)], 3).unwrap();
        assert_eq!(path[0][..3], [1.0, 2.0, 3.0]);
        assert!((path[1][3].to_degrees() - 181.0).abs() < 0.001);
        assert_eq!(path[1], path[2]);
        assert!(root_samples(&[Transform::IDENTITY; 2], 2).is_none());
        assert!(root_samples(&[at([f32::NAN; 3])], 1).is_none());
    }

    #[test]
    fn a_made_up_frame_count_is_refused_at_once() {
        let start = std::time::Instant::now();
        let skel = Skeleton::parse(&skeleton(&["root"])).unwrap();
        let clip = Clip::parse(&file(&[(FourCC::DATA, &still(&[Transform::IDENTITY], u32::MAX, 2, 1.0, false))])).unwrap();
        let e = from_loose(&clip, &skel, &root(), "long").err().unwrap().to_string();
        assert!(e.contains("long") && e.contains("4294967295"), "{e}");
        let all = animations(&[("root", Transform::IDENTITY)], &[Anim { says: Some(i64::from(u32::MAX)), ..bob_and_spin("long", 3, 30.0) }]);
        assert!(from_embedded(&all, 0, &root()).is_err());
        assert!(start.elapsed().as_secs() < 1);
    }

    #[test]
    fn a_clip_with_an_empty_typed_list_reads() {
        let v = still(&[at([1.0; 3])], 2, 2, 1.0, false);
        let mut f = s2_resource::ResourceBuf::new(0);
        f.push(FourCC::DATA, crate::empty_typed::block(|n| crate::empty_typed::document(&v, n))).unwrap();
        let f = f.encode();
        assert!(Clip::parse(&f).is_err());
        assert_eq!(read_file(&f, Clip::parse).unwrap().frame_count(), 2);
        assert!(read_file(&f[..40], Clip::parse).is_err());
    }

    const GAME_CLIP: &str = "models/heroes_wip/yamato/clips/reload_idle_quick.vnmclip_c";

    #[test]
    #[ignore = "reads the installed game"]
    fn a_clip_of_the_game_maps_onto_a_skeleton() {
        let Some(bytes) = game_file(GAME_CLIP) else { return };
        let clip = Clip::parse(&bytes).unwrap();
        let n = clip.tracks().len();
        assert!(n > 0 && clip.frame_count() > 1 && clip.duration() > 0.0, "{n} tracks");
        let skel = Skeleton::parse(&game_file(&format!("{}_c", clip.skeleton())).unwrap()).unwrap();
        let rig = rig(skel.bones().iter().map(|b| bone(&b.name, b.parent, b.parent_space.translation, 1.0)).collect());
        let m = from_loose(&clip, &skel, &rig, "reload").unwrap();
        assert_eq!((m.tracks.len(), m.frames, m.additive), (n, clip.frame_count() as usize, clip.is_additive()));
        assert!((m.fps - (m.frames - 1) as f32 / clip.duration()).abs() < 1e-3);
        let g = gltf::Gltf::from_slice(&clip_glb(&rig, &m).unwrap()).unwrap();
        assert_eq!(g.document.animations().map(|a| a.channels().count()).collect::<Vec<_>>(), [3 * n]);
    }

    #[test]
    fn a_clip_of_other_bones_says_so() {
        let skel = Skeleton::parse(&skeleton(&["no_such_bone"])).unwrap();
        let m = from_loose(&loose(&[Transform::IDENTITY], false), &skel, &root(), "x").unwrap();
        let e = clip_glb(&root(), &m).unwrap_err().to_string();
        assert_eq!(e, "decode failed: clip x animates none of this model's bones");
    }
}
