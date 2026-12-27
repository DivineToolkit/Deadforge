//! What the app does with the game's own clips, judged from the files it writes.
#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use dl_model::anim;
use s2_anim::{rotation_difference, Clip, EmbeddedAnimations, EventKind, Skeleton, Transform};
use s2_vpk::VpkArchive;

fn game() -> VpkArchive {
    VpkArchive::open(s2_testkit::Corpus::open().expect("the game").install().game_vpk()).unwrap()
}

fn read(v: &VpkArchive, p: &str) -> Vec<u8> {
    v.read(v.get(p).unwrap_or_else(|| panic!("{p}"))).unwrap()
}

/// A skeleton with a model beside it: their paths without the ending, and the clips in the folder next to them.
struct Rig {
    path: String,
    clips: Vec<String>,
}

impl Rig {
    fn skeleton(&self, v: &VpkArchive) -> Vec<u8> {
        read(v, &format!("{}.vnmskel_c", self.path))
    }
    fn model(&self, v: &VpkArchive) -> Vec<u8> {
        read(v, &format!("{}.vmdl_c", self.path))
    }
}

fn rigs(v: &VpkArchive) -> Vec<Rig> {
    let mut clips: Vec<&str> = v.entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vnmclip_c") && !p.contains(".vnmclip+")).collect();
    clips.sort_unstable();
    let mut out: Vec<Rig> = v
        .entries()
        .iter()
        .filter_map(|e| e.path().strip_suffix(".vnmskel_c"))
        .filter(|p| v.get(&format!("{p}.vmdl_c")).is_some())
        .map(|p| {
            let dir = format!("{}/clips/", p.rsplit_once('/').unwrap().0);
            Rig { path: p.to_string(), clips: clips.iter().filter(|c| c.strip_prefix(&dir).is_some_and(|f| !f.contains('/'))).map(|c| c.to_string()).collect() }
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn inverse(t: &Transform) -> Transform {
    let [x, y, z, w] = t.rotation;
    let r = Transform { translation: [0.0; 3], scale: 1.0 / t.scale, rotation: [-x, -y, -z, w] };
    let moved = r.then(&Transform { translation: t.translation, ..Transform::IDENTITY }).translation;
    Transform { translation: moved.map(|c| -c), ..r }
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// Model-space poses of a frame.
fn world(sk: &Skeleton, frame: &[Transform]) -> Vec<Transform> {
    let mut out: Vec<Transform> = Vec::new();
    for (b, t) in sk.bones().iter().zip(frame) {
        out.push(b.parent.map_or(*t, |p| out[p].then(t)));
    }
    out
}

/// How many frames have another track than the named ones changed; what is not a pose stays as it was.
fn touched(before: &Clip, after: &Clip, changed: &[usize], what: &str) -> usize {
    after.check().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!((after.frame_count(), after.duration(), after.is_additive()), (before.frame_count(), before.duration(), false), "{what}");
    assert_eq!((after.events(), after.sync_track(), after.root_motion()), (before.events(), before.sync_track(), before.root_motion()), "{what}");
    let other = |f: &[Transform]| f.iter().enumerate().filter(|(i, _)| !changed.contains(i)).map(|(_, t)| *t).collect::<Vec<_>>();
    before.frames().unwrap().iter().zip(after.frames().unwrap()).filter(|(a, b)| other(a) != other(b)).count()
}

#[test]
#[ignore = "reads every clip of the installed game"]
fn the_animation_page_lists_the_games_clips() {
    let v = game();
    let (mut clips, mut frames, mut additive, mut turned, mut embedded) = (0, 0, 0, 0, 0);
    let (mut seconds, mut embedded_seconds, mut worst, mut largest) = (0.0f64, 0.0f64, 0.0f32, 0.0f32);
    for rig in rigs(&v) {
        let model = rig.model(&v);
        let names = anim::embedded_names(&model);
        embedded += names.len();
        embedded_seconds += names.iter().map(|n| f64::from(n.1)).sum::<f64>();
        let skel = anim::decode_skeleton(&rig.skeleton(&v)).unwrap();
        let sk = Skeleton::parse(&rig.skeleton(&v)).unwrap();
        let Ok(rest) = anim::rest_rotations(&model) else { continue };
        let bones = s2_model::Model::parse(&model).unwrap().skeleton().unwrap();
        for p in &rig.clips {
            let b = read(&v, p);
            let m = anim::clip_meta(&b).unwrap();
            assert_eq!(anim::clip_skeleton(&b).as_ref(), Some(&m.skeleton), "{p}");
            let c = Clip::parse(&b).unwrap();
            assert_eq!((m.frames, m.duration, m.additive, m.skeleton.as_str()), (c.frame_count(), c.duration(), c.is_additive(), c.skeleton()), "{p}");
            clips += 1;
            frames += m.frames;
            seconds += f64::from(m.duration);
            additive += usize::from(m.additive);
            let head = sk
                .bones()
                .iter()
                .position(|b| b.name.eq_ignore_ascii_case("head"))
                .filter(|_| !c.is_additive())
                .zip(bones.iter().find(|b| b.name.eq_ignore_ascii_case("head")));
            // A clip of another skeleton in the same folder is not this skeleton's to measure.
            if c.skeleton() != sk.id() {
                continue;
            }
            let want =
                head.map(|(h, r)| (0..c.frame_count()).map(|f| rotation_difference(c.track_frame(h, f).unwrap().rotation, r.rotation)).fold(0.0, f32::max));
            let got = anim::head_turn(&b, &skel, &rest);
            assert_eq!(want.is_some(), got.is_some(), "{p}");
            if let Some((w, g)) = want.zip(got) {
                turned += 1;
                worst = worst.max((w - g).abs());
                largest = largest.max(g);
            }
        }
    }
    eprintln!("clips {clips}, frames {frames}, {seconds:.2} s, additive {additive}; head measured in {turned}, largest {largest:.2}, off by {worst:.4}");
    eprintln!("embedded {embedded}, {embedded_seconds:.2} s");
    // Exact for the game build of 2026-12.
    assert_eq!((clips, frames, additive, turned, embedded), (10_495, 363_724, 1_625, 7_074, 6_273));
    assert!(worst < 0.001 && (seconds - 12_275.21).abs() < 0.01 && (embedded_seconds - 6_265.25).abs() < 0.01);
}

#[test]
#[ignore = "reads the installed game"]
fn a_softened_clip_faces_the_same_way() {
    let v = game();
    let (mut done, mut frames, mut facing, mut kept, mut spoiled) = (0, 0, 0.0f32, 0.0f32, 0);
    for rig in rigs(&v) {
        let sk = Skeleton::parse(&rig.skeleton(&v)).unwrap();
        let at = |n: &str| sk.bones().iter().position(|b| b.name.eq_ignore_ascii_case(n));
        let (Some(h), Some(n), Some(s)) = (at("head"), at("neck_0"), at("spine_3")) else { continue };
        let skel = anim::decode_skeleton(&rig.skeleton(&v)).unwrap();
        let rest = anim::rest_rotations(&rig.model(&v)).unwrap();
        let bones = s2_model::Model::parse(&rig.model(&v)).unwrap().skeleton().unwrap();
        let rest_head = bones.iter().find(|b| b.name.eq_ignore_ascii_case("head")).unwrap().rotation;
        for p in rig.clips.iter().step_by(15) {
            let b = read(&v, p);
            let c = Clip::parse(&b).unwrap();
            if c.is_additive() || c.skeleton() != sk.id() {
                continue;
            }
            let out = Clip::parse(&anim::soften_neck(&b, &skel, &rest, 0.35).unwrap()).unwrap();
            spoiled += touched(&c, &out, &[h, n, s], p);
            for f in 0..c.frame_count() {
                let chain = |c: &Clip| [s, n, h].map(|t| c.track_frame(t, f).unwrap());
                let (a, b) = (chain(&c), chain(&out));
                let head = |x: [Transform; 3]| x[0].then(&x[1]).then(&x[2]).rotation;
                facing = facing.max(rotation_difference(head(a), head(b)));
                kept = kept.max((rotation_difference(b[2].rotation, rest_head) - 0.35 * rotation_difference(a[2].rotation, rest_head)).abs());
                assert!((0..3).all(|k| apart(a[k].translation, b[k].translation) < 1e-3), "{p}");
                frames += 1;
            }
            done += 1;
        }
    }
    eprintln!("softened {done} clips, {frames} frames: head turned by at most {facing:.4}, its share off by at most {kept:.4} degrees; other tracks changed in {spoiled} frames");
    assert!(done > 300 && facing < 0.05 && kept < 0.05 && spoiled == 0);
}

#[test]
#[ignore = "reads the installed game"]
fn a_placed_clip_stands_where_the_slots_clip_stands() {
    let v = game();
    let (mut done, mut head_off, mut yaw_off, mut path_off, mut spoiled) = (0, 0.0f32, 0.0f32, 0.0f32, 0);
    let mut left = (0.0f32, String::new());
    for rig in rigs(&v) {
        let sk = Skeleton::parse(&rig.skeleton(&v)).unwrap();
        let (Some(h), Some(p)) = (sk.bone_index("head"), sk.bone_index("pelvis")) else { continue };
        let mine = |b: &[u8]| Clip::parse(b).ok().filter(|c| !c.is_additive() && c.skeleton() == sk.id());
        let Some(slot) = rig.clips.iter().find(|c| c.contains("ui_hero_select")).map(|c| read(&v, c)).filter(|b| mine(b).is_some()) else { continue };
        let slot_clip = mine(&slot).unwrap();
        let skel = anim::decode_skeleton(&rig.skeleton(&v)).unwrap();
        for path in rig.clips.iter().step_by(25) {
            let b = read(&v, path);
            let Some(c) = mine(&b) else { continue };
            let out = Clip::parse(&place(&b, &slot, &skel)).unwrap();
            let beside: Vec<usize> = (0..sk.bones().len()).filter(|&i| sk.bones()[i].parent == Some(0)).collect();
            spoiled += touched(&c, &out, &beside, path);
            let first = |c: &Clip| world(&sk, &c.frame(0).unwrap());
            let (want, got) = (first(&slot_clip), first(&out));
            head_off = head_off.max(apart(want[h].translation, got[h].translation));
            // What is left between the two pelvis rotations has no turn about the vertical.
            let d = want[p].then(&inverse(&got[p])).rotation;
            yaw_off = yaw_off.max(2.0 * d[2].atan2(d[3]).to_degrees().abs().min(180.0 - d[2].atan2(d[3]).to_degrees().abs()));
            // The pelvis goes the same way as before, seen from its first frame.
            for f in 0..c.frame_count() {
                let step = |c: &Clip| inverse(&c.track_frame(p, 0).unwrap()).then(&c.track_frame(p, f).unwrap());
                path_off = path_off.max(apart(step(&c).translation, step(&out).translation));
                // Everything keeps its place beside the pelvis.
                let (a, b) = (world(&sk, &c.frame(f).unwrap()), world(&sk, &out.frame(f).unwrap()));
                for i in 1..a.len() {
                    let d = apart(inverse(&a[p]).then(&a[i]).translation, inverse(&b[p]).then(&b[i]).translation);
                    if d > left.0 {
                        left = (d, format!("{path} {}", sk.bones()[i].name));
                    }
                }
            }
            done += 1;
        }
    }
    eprintln!("placed {done} clips: head off by at most {head_off:.4}, facing off by {yaw_off:.4} degrees, pelvis path off by {path_off:.4}; other tracks changed in {spoiled} frames");
    eprintln!("a bone left beside the pelvis by at most {left:?}");
    assert!(left.0 < 0.1 && done > 100 && head_off < 0.05 && yaw_off < 0.05 && path_off < 0.05 && spoiled == 0);
}

/// A menu frames the hero where the slot's own clip stands, whatever way the skeleton spells its bones.
#[test]
#[ignore = "reads the installed game"]
fn every_hero_stands_where_its_menu_clips_stand() {
    let v = game();
    let mut clips: std::collections::BTreeMap<String, Vec<&str>> = Default::default();
    for p in v.entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vnmclip_c") && !p.contains(".vnmclip+")) {
        if let Some(s) = anim::clip_skeleton(&read(&v, p)) {
            clips.entry(s).or_default().push(p);
        }
    }
    let (mut placed, mut left) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for g in v.entries().iter().map(|e| e.path()).filter(|p| p.contains("/hero_ui.vnmgraph+") && p.ends_with(".vnmgraph_c")) {
        let info = anim::graph_info(&read(&v, g)).unwrap();
        let Some(file) = v.get(&format!("{}_c", info.skeleton)).map(|e| v.read(e).unwrap()) else { continue };
        let (sk, skel) = (Skeleton::parse(&file).unwrap(), anim::decode_skeleton(&file).unwrap());
        let named = |n: &str| sk.bones().iter().position(|b| b.name.eq_ignore_ascii_case(n));
        let plays = |p: &&str| Clip::parse(&read(&v, p)).is_ok_and(|c| !c.is_additive() && c.skeleton() == sk.id());
        for slot in info.slots.iter().map(|s| format!("{}_c", s.clip)).filter(|p| v.get(p).is_some() && plays(&p.as_str())) {
            let Some(other) = clips[sk.id()].iter().filter(|p| **p != slot).find(|p| plays(p)) else { continue };
            let Some(p) = named("pelvis") else {
                left.insert(info.skeleton.rsplit('/').next().unwrap().to_string());
                continue;
            };
            let first = |b: &[u8]| world(&sk, &Clip::parse(b).unwrap().frame(0).unwrap());
            let (want, got) = (first(&read(&v, &slot)), first(&place(&read(&v, other), &read(&v, &slot), &skel)));
            let (a, b) = named("head").map_or((want[p], got[p]), |h| (want[h], got[h]));
            let height = if named("head").is_some() { b.translation[2] } else { a.translation[2] };
            assert!(apart(a.translation, [b.translation[0], b.translation[1], height]) < 0.05, "{other} in {slot}: {a:?} {b:?}");
            placed.insert(info.skeleton.clone());
        }
    }
    eprintln!("placed for {} skeletons; without a pelvis: {left:?}", placed.len());
    assert!(placed.iter().any(|s| s.ends_with("/kelvin.vnmskel")) && placed.len() > 40, "{placed:?}");
}

/// The slot's clip and the clip to place there.
fn place(clip: &[u8], slot: &[u8], skel: &anim::AnimSkeleton) -> Vec<u8> {
    anim::place_clip(clip, slot, skel).unwrap()
}

/// A damaged frame count is an error, not gigabytes of poses.
#[test]
#[ignore = "reads the installed game"]
fn an_embedded_animation_with_a_false_frame_count_is_refused() {
    use s2_resource::{FourCC, Resource};
    let v = game();
    let rig = rigs(&v).into_iter().find(|r| r.path.ends_with("/haze")).unwrap();
    let (model, skel) = (rig.model(&v), anim::decode_skeleton(&rig.skeleton(&v)).unwrap());
    let name = EmbeddedAnimations::parse(&model).unwrap().unwrap().animations()[0].name.clone();
    let res = Resource::parse(&model).unwrap();
    let (at, block) = res.find(FourCC::ANIM).unwrap();
    let frames = s2_kv3::Path::root().key("m_animArray").index(0).key("m_pData").key("m_nFrames");
    let patched = s2_kv3::patch::set_numbers(block, &[(frames, s2_kv3::Number::Int(20_000_000))]).unwrap();
    assert!(patched.skipped.is_empty());
    let mut buf = res.to_buf();
    buf.replace(at, patched.bytes).unwrap();
    let template = rig.clips.iter().map(|c| read(&v, c)).find(|b| Clip::parse(b).is_ok_and(|c| !c.is_additive())).unwrap();
    let e = anim::clip_from_embedded(&template, &skel, &buf.encode(), &name).unwrap_err();
    assert!(e.to_string().contains("too many frames"), "{e}");
}

#[test]
#[ignore = "reads the installed game"]
fn an_embedded_animation_keeps_its_poses_as_a_clip() {
    let v = game();
    let (mut done, mut bones, mut moved, mut turned) = (0, 0, 0.0f32, 0.0f32);
    let (mut events, mut lacking, mut roots, mut stands) = (0, 0, 0, 0.0f32);
    let mut off: std::collections::BTreeMap<String, (usize, f32)> = Default::default();
    let mut refused = Vec::new();
    for rig in rigs(&v) {
        let model = rig.model(&v);
        let Some(em) = EmbeddedAnimations::parse(&model).unwrap() else { continue };
        let sk = Skeleton::parse(&rig.skeleton(&v)).unwrap();
        let skel = anim::decode_skeleton(&rig.skeleton(&v)).unwrap();
        let Some(template) = rig.clips.iter().map(|c| read(&v, c)).find(|b| Clip::parse(b).is_ok_and(|c| c.skeleton() == sk.id() && !c.is_additive())) else {
            continue;
        };
        for (i, a) in em.animations().iter().enumerate().step_by(20) {
            let what = format!("{} {}", rig.path, a.name);
            let made = anim::clip_from_embedded(&template, &skel, &model, &a.name)
                .map_err(String::from)
                .and_then(|b| Clip::parse(&b).map_err(|e| format!("does not read: {e}")));
            let out = match made {
                Ok(c) => c,
                Err(e) => {
                    refused.push(format!("{what}: {e}"));
                    continue;
                }
            };
            if let Err(e) = out.check() {
                refused.push(format!("{what}: {e}"));
            }
            let adds = anim::holds_offsets(&em, i);
            assert_eq!((out.frame_count(), out.is_additive(), out.skeleton()), (a.frame_count, adds, sk.id()), "{what}");
            assert!((out.duration() - s2_anim::duration_for(a.frame_count, a.fps)).abs() < 1e-4, "{what}");
            let slot = Clip::parse(&template).unwrap();
            let legacy: Vec<_> = slot.events().iter().filter(|e| matches!(e.kind, EventKind::Legacy { .. })).cloned().collect();
            assert_eq!(out.events(), legacy, "{what}");
            events += legacy.len();
            // Offsets are held against the game's own additive clips below.
            if adds {
                done += 1;
                continue;
            }
            let first = out.frame(0).unwrap();
            for (b, t) in sk.bones().iter().zip(&first).skip(1).filter(|(b, _)| !em.bones().iter().any(|k| k.name.eq_ignore_ascii_case(&b.name))) {
                // A bone beside the pelvis moves along with the body.
                if b.parent != Some(0) {
                    assert!(apart(b.parent_space.translation, t.translation) < 0.01, "{what} {}", b.name);
                    lacking += 1;
                }
            }
            if let Some(h) = sk.bone_index("head").filter(|_| sk.bone_index("pelvis").is_some()) {
                let at = |f: &[Transform]| world(&sk, f)[h].translation;
                stands = stands.max(apart(at(&slot.frame(0).unwrap()), at(&first)));
            }
            let from = sk.bone_index("pelvis").unwrap_or(1);
            let Some(from_src) = em.bones().iter().position(|b| b.name.eq_ignore_ascii_case(&sk.bones()[from].name)) else { continue };
            for f in (0..a.frame_count).step_by(7) {
                let pose = em.pose(i, f).unwrap();
                let mut src: Vec<Transform> = Vec::new();
                for (b, t) in em.bones().iter().zip(&pose) {
                    src.push(b.parent.map_or(*t, |p| src[p].then(t)));
                }
                let dst = world(&sk, &out.frame(f).unwrap());
                assert_eq!(dst[0], Transform::IDENTITY, "{what}: the root stays at the origin");
                roots += usize::from(pose[0] != Transform::IDENTITY);
                let (a0, b0) = (inverse(&src[from_src]), inverse(&dst[from]));
                for (k, b) in em.bones().iter().enumerate() {
                    let Some(t) = sk.bone_index(&b.name).filter(|&t| sk.bones()[t].parent.is_some()) else { continue };
                    let (x, y) = (a0.then(&src[k]), b0.then(&dst[t]));
                    let (d, r) = (apart(x.translation, y.translation), rotation_difference(x.rotation, y.rotation));
                    bones += 1;
                    // The clip format rounds every turn, and each one above a bone moves it by its lever.
                    let up = std::iter::successors(Some(t), |&t| sk.bones()[t].parent);
                    let levers = up.chain([from]).map(|u| apart(dst[u].translation, dst[t].translation)).sum::<f32>();
                    if d > 0.02 + 1e-4 * levers || r > 0.1 {
                        let e = off.entry(format!("{} {}", rig.path, b.name)).or_default();
                        *e = (e.0 + 1, e.1.max(d));
                    } else {
                        (moved, turned) = (moved.max(d), turned.max(r));
                    }
                }
            }
            done += 1;
        }
    }
    eprintln!("clips made {done}, bone samples {bones}: within {moved:.4} units and {turned:.4} degrees of the animation, seen from the pelvis");
    eprintln!("bones that are not: {} {off:?}\nrefused {}: {:?}", off.len(), refused.len(), &refused[..refused.len().min(5)]);
    eprintln!("legacy events kept {events}, bones the animation lacks {lacking}, frames with a turned or moved root {roots}, head off the template's by at most {stands:.4}");
    assert!(done > 100 && refused.is_empty() && off.is_empty() && stands < 0.1);
}

/// A stored offset written as a clip says what the game's own additive clip of that name says.
#[test]
#[ignore = "reads the installed game"]
fn a_stored_offset_becomes_an_additive_clip() {
    let v = game();
    let (mut done, mut agree, mut samples, mut scaled) = (0, 0, 0, 0.0f32);
    let mut off = Vec::new();
    for rig in rigs(&v) {
        let model = rig.model(&v);
        let skel = anim::decode_skeleton(&rig.skeleton(&v)).unwrap();
        let sk = Skeleton::parse(&rig.skeleton(&v)).unwrap();
        let listed = anim::embedded_names(&model);
        for (name, _, adds) in &listed {
            let file = format!("/clips/{}.vnmclip_c", name.trim_start_matches('@'));
            let Some(path) = rig.clips.iter().find(|c| c.ends_with(&file)).filter(|_| *adds) else { continue };
            let Some(game) = Clip::parse(&read(&v, path)).ok().filter(|c| c.is_additive() && c.skeleton() == sk.id()) else { continue };
            let made = Clip::parse(&anim::clip_from_embedded(&read(&v, path), &skel, &model, name).unwrap()).unwrap();
            assert!(made.is_additive(), "{path}");
            if made.frame_count() != game.frame_count() {
                continue;
            }
            let (mut worst, mut turn) = (0.0f32, 0.0f32);
            for f in 0..made.frame_count() {
                for (a, b) in made.frame(f).unwrap().iter().zip(&game.frame(f).unwrap()).skip(1) {
                    (worst, turn) = (worst.max(apart(a.translation, b.translation)), turn.max(rotation_difference(a.rotation, b.rotation)));
                    scaled = scaled.max(a.scale.abs().min((a.scale - b.scale).abs()));
                    samples += 1;
                }
            }
            done += 1;
            if worst < 0.1 && turn < 1.0 {
                agree += 1;
            } else {
                off.push(format!("{path} {worst:.2} {turn:.1}"));
            }
        }
    }
    eprintln!("offsets {done}, as the game's own {agree}, bone samples {samples}, scale off {scaled:.3}: {:?}", &off[..off.len().min(12)]);
    // Exact for the game build of 2026-12. In the other six the stored numbers are not the clip file's.
    assert_eq!((done, agree), (24, 18));
    assert!(scaled < 0.01);
}
