//! What the app does with the game's own clips, judged from the files it writes.
#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use dl_vfx::anim;
use s2_anim::{rotation_difference, Clip, Skeleton, Transform};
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
            let c = Clip::parse(&b).unwrap();
            assert_eq!((m.frames, m.duration, m.additive, m.skeleton.as_str()), (c.frame_count(), c.duration(), c.is_additive(), c.skeleton()), "{p}");
            clips += 1;
            frames += m.frames;
            seconds += f64::from(m.duration);
            additive += usize::from(m.additive);
            let head = sk.bone_index("head").filter(|_| !c.is_additive()).zip(bones.iter().find(|b| b.name == "head"));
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
    assert_eq!((clips, frames, additive, turned, embedded), (10_495, 363_724, 1_625, 7_071, 6_276));
    assert!(worst < 0.001 && (seconds - 12_275.21).abs() < 0.01 && (embedded_seconds - 6_269.45).abs() < 0.01);
}

#[test]
#[ignore = "reads the installed game"]
fn a_softened_clip_faces_the_same_way() {
    let v = game();
    let (mut done, mut frames, mut facing, mut kept, mut spoiled) = (0, 0, 0.0f32, 0.0f32, 0);
    for rig in rigs(&v) {
        let sk = Skeleton::parse(&rig.skeleton(&v)).unwrap();
        let at = |n: &str| sk.bone_index(n);
        let (Some(h), Some(n), Some(s)) = (at("head"), at("neck_0"), at("spine_3")) else { continue };
        let skel = anim::decode_skeleton(&rig.skeleton(&v)).unwrap();
        let rest = anim::rest_rotations(&rig.model(&v)).unwrap();
        let bones = s2_model::Model::parse(&rig.model(&v)).unwrap().skeleton().unwrap();
        let rest_head = bones.iter().find(|b| b.name == "head").unwrap().rotation;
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

/// The slot's clip and the clip to place there.
fn place(clip: &[u8], slot: &[u8], skel: &anim::AnimSkeleton) -> Vec<u8> {
    anim::place_clip(clip, slot, skel).unwrap()
}
