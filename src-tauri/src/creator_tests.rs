//! What a creator does, through the commands the page calls, on a small made-up game.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use dl_voice::testdata::{clip, events, torn_events};
use serde_json::{json, Value};

use super::command_golden::harness::{Harness, Reply};
use super::{held, physics::PhysEdit, seams, AnimEdit, Blob, Edits, MatEdit, TexEdit};

pub(super) const LINE: &str = "sounds/vo/a/a_01.vsnd_c";
pub(super) const OTHER_LINE: &str = "sounds/vo/a/b_01.vsnd_c";

/// `game/citadel/pak01_dir.vpk` with its `addons`, and a folder of mods; gone when dropped.
pub(super) struct Files(pub PathBuf);

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Files {
    pub(super) fn new() -> Files {
        static N: AtomicU32 = AtomicU32::new(0);
        let f = Files(std::env::temp_dir().join(format!("df-creator-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))));
        let _ = std::fs::remove_dir_all(&f.0);
        std::fs::create_dir_all(f.addons()).unwrap();
        for d in [f.citadel(), f.0.join("mods"), f.addons()] {
            std::fs::create_dir_all(d.join("test-saves")).unwrap();
        }
        f.game(vec![(LINE.into(), clip(1, 44100, -1)), (OTHER_LINE.into(), clip(1, 88200, -1)), ("particles/hat.vpcf_c".into(), effect([1, 2, 3]))]);
        f
    }

    pub(super) fn citadel(&self) -> PathBuf {
        self.0.join("game").join("citadel")
    }

    pub(super) fn addons(&self) -> PathBuf {
        self.citadel().join("addons")
    }

    pub(super) fn game_vpk(&self) -> PathBuf {
        self.citadel().join("pak01_dir.vpk")
    }

    /// Writes the game's archive.
    pub(super) fn game(&self, files: Vec<(String, Vec<u8>)>) {
        s2_vpk::write_vpk(self.game_vpk(), &files).unwrap();
    }

    /// A mod holding one file of its own.
    pub(super) fn a_mod(&self, name: &str) -> PathBuf {
        let p = self.0.join("mods").join(name);
        s2_vpk::write_vpk(&p, &[(format!("{name}.txt"), b"mod".to_vec())]).unwrap();
        p
    }
}

pub(super) fn open_with(h: &Harness, f: &Files, path: &Path, more: Value) -> Reply {
    let mut args = json!({ "path": path, "gamePath": f.game_vpk() });
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    h.call("open_vpk", args)
}

pub(super) fn open(h: &Harness, f: &Files, path: &Path) {
    open_with(h, f, path, json!({})).ok();
}

/// An edit as the page makes it: a checkpoint first.
pub(super) fn edit(h: &Harness, cmd: &str, args: Value) -> Reply {
    h.call("undo_checkpoint", json!({ "label": cmd })).ok();
    let r = h.call(cmd, args);
    if matches!(r, Reply::Err(_)) {
        h.call("undo_discard", json!({})).ok();
    }
    r
}

pub(super) fn mute(h: &Harness, clip: &str) {
    edit(h, "voice_mute_clips", json!({ "clips": [clip], "mute": true })).ok();
}

pub(super) fn error(r: Reply) -> String {
    match r {
        Reply::Err(e) => e.as_str().or(e["message"].as_str()).unwrap().to_string(),
        other => panic!("no error: {other:?}"),
    }
}

#[test]
fn opening_another_mod_never_drops_unsaved_edits_by_itself() {
    let f = Files::new();
    let (one, two) = (f.a_mod("one_dir.vpk"), f.a_mod("two_dir.vpk"));
    let h = Harness::new();
    open(&h, &f, &one);
    mute(&h, LINE);
    let before = h.state().edits();
    assert!(error(open_with(&h, &f, &two, json!({}))).contains("not saved"));
    assert!(h.state().edits().same_as(&before));
    assert_eq!(h.call("edit_state", json!({})).ok()["undo"], "voice_mute_clips");
    // A file that does not open drops nothing, even when told to discard.
    std::fs::write(f.0.join("mods").join("bad_dir.vpk"), b"no").unwrap();
    assert!(!error(open_with(&h, &f, &f.0.join("mods").join("bad_dir.vpk"), json!({ "discard": true }))).contains("not saved"));
    assert!(h.state().edits().same_as(&before));
    // Saved: it opens without asking.
    h.call("edits_save", json!({})).ok();
    open(&h, &f, &two);
    assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 0);
    mute(&h, LINE);
    open_with(&h, &f, &one, json!({ "discard": true })).ok();
    assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 0);
}

#[test]
fn the_window_stays_open_for_unsaved_edits_and_unapplied_sliders() {
    let f = Files::new();
    let h = Harness::new();
    let keeps = || super::has_unsaved(&h.state());
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    assert!(!keeps());
    mute(&h, LINE);
    assert!(keeps());
    h.call("edits_save", json!({})).ok();
    assert!(!keeps());
    h.call("page_pending", json!({ "on": true })).ok();
    assert!(keeps());
    h.call("page_pending", json!({ "on": false })).ok();
    assert!(!keeps());
}

#[test]
fn a_save_with_nothing_in_it_offers_nothing() {
    let f = Files::new();
    let one = f.a_mod("one_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &one);
    mute(&h, LINE);
    assert_eq!(h.call("edits_save", json!({})).ok()["saved"], true);
    h.call("undo", json!({})).ok();
    let now = h.call("edits_save", json!({})).ok().clone();
    assert_eq!((&now["saved"], now.get("unloaded_save")), (&json!(false), None));
    assert_eq!(h.call("edit_state", json!({})).ok()["saved"], false);
}

#[test]
fn a_save_that_was_not_restored_is_never_replaced_by_itself() {
    let f = Files::new();
    let one = f.a_mod("one_dir.vpk");
    let state = |h: &Harness| h.call("edit_state", json!({})).ok().clone();
    {
        let h = Harness::new();
        open(&h, &f, &one);
        assert_eq!(state(&h).get("unloaded_save"), None);
        mute(&h, LINE);
        h.call("edits_save", json!({})).ok();
        // Its own save: saving again needs no question.
        mute(&h, OTHER_LINE);
        h.call("edits_save", json!({})).ok();
    }
    let h = Harness::new();
    open(&h, &f, &one);
    assert_eq!(state(&h)["unloaded_save"], true);
    mute(&h, LINE);
    assert!(error(h.call("edits_save", json!({}))).contains("did not restore"));
    assert_eq!(state(&h)["dirty"], true);
    // The old save is whole.
    h.call("edits_load", json!({})).ok();
    assert_eq!(h.state().edits().voice_edits.keys().collect::<Vec<_>>(), [LINE, OTHER_LINE]);
    mute(&h, LINE);
    h.call("edits_save", json!({})).ok();
    // Told to, it replaces.
    open(&h, &f, &one);
    mute(&h, OTHER_LINE);
    assert!(matches!(h.call("edits_save", json!({})), Reply::Err(_)));
    h.call("edits_save", json!({ "replace": true })).ok();
    open(&h, &f, &one);
    h.call("edits_load", json!({})).ok();
    assert_eq!(h.state().edits().voice_edits.keys().collect::<Vec<_>>(), [OTHER_LINE]);
}

pub(super) fn paths(vpk: &Path) -> Vec<String> {
    s2_vpk::VpkArchive::open(vpk).unwrap().entries().iter().map(|e| e.path().to_string()).collect()
}

#[test]
fn the_games_own_archive_packs_only_the_changes() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.game_vpk());
    let info = h.call("game_addons", json!({})).ok().clone();
    assert_eq!(info["dir"], json!(f.addons()));
    assert_eq!((&info["opened"], &info["game"], &info["free"]), (&Value::Null, &json!(true), &json!("pak01_dir.vpk")));
    let pack = json!({ "name": "pak01_dir.vpk", "launch": false });
    let (vpk, zip) = (f.0.join("mods").join("out_dir.vpk"), f.0.join("mods").join("out.zip"));
    let all = [("test_in_game", pack.clone()), ("export_dmm", json!({ "output": zip })), ("pack_vpk", json!({ "output": vpk, "onlyEdits": false }))];
    for (cmd, args) in &all {
        assert_eq!(error(h.call(cmd, args.clone())), "No edits to pack yet.", "{cmd}");
    }
    mute(&h, LINE);
    h.call("edits_save", json!({})).ok();
    for (cmd, args) in all {
        h.call(cmd, args).ok();
    }
    for made in [f.addons().join("pak01_dir.vpk"), vpk] {
        assert_eq!(paths(&made), [LINE]);
    }
    // A small zip: one stored file.
    assert!(std::fs::metadata(zip).unwrap().len() < std::fs::metadata(f.game_vpk()).unwrap().len());
    assert_eq!(paths(&f.game_vpk()).len(), 3);
}

#[test]
fn packing_twice_over_another_mod_keeps_that_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let other = f.addons().join("pak05_dir.vpk");
    s2_vpk::write_vpk(&other, &[("other.txt".into(), b"other".to_vec())]).unwrap();
    let theirs = std::fs::read(&other).unwrap();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let pack = |clip: &str| {
        mute(&h, clip);
        h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })).ok()["backup"].as_str().unwrap().to_string()
    };
    let first = pack(LINE);
    assert_eq!(pack(OTHER_LINE), first);
    assert_eq!(std::fs::read(&first).unwrap(), theirs);
    assert_eq!(h.call("game_addons", json!({})).ok()["paks"][0]["mine"], true);
    // Changed by someone else since: that is another file to keep.
    s2_vpk::write_vpk(&other, &[("newer.txt".into(), b"newer mod".to_vec())]).unwrap();
    let newer = std::fs::read(&other).unwrap();
    assert!(h.call("game_addons", json!({})).ok()["paks"][0].get("mine").is_none());
    let second = pack(LINE);
    assert_ne!(second, first);
    assert_eq!((std::fs::read(&first).unwrap(), std::fs::read(&second).unwrap()), (theirs, newer));
}

#[test]
fn every_change_is_counted_once_and_the_same_everywhere() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let counts = |change: &dyn Fn(&mut Edits)| {
        let state = h.state();
        *held(&state.store) = Edits::default();
        change(&mut held(&state.store));
        let info = h.call("game_addons", json!({})).ok().clone();
        let info: std::collections::BTreeMap<String, u64> = info
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.ends_with("_edits"))
            .filter_map(|(k, v)| Some((k.clone(), v.as_u64()?)))
            .filter(|(_, n)| *n > 0)
            .collect();
        assert_eq!(h.call("edit_state", json!({})).ok()["edits"], info.values().sum::<u64>());
        info.into_iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
    };
    let b = || Blob::from_static(b"x");
    let tex = || TexEdit::new(b(), 0.0);
    let phys = || PhysEdit { bytes: b(), settings: Default::default(), skipped: 0 };
    assert_eq!(counts(&|e| drop(e.phys_edits.insert("m/a.vmdl_c".into(), phys()))), "phys_edits 1");
    let patch = |e: &mut Edits| {
        for t in ["m/a_color.vtex_c", "m/a_outline.vtex_c", "m/a_metal.vtex_c"] {
            e.tex_edits.insert(t.into(), tex());
        }
        e.mat_edits.insert("m/a.vmat_c".into(), MatEdit { bytes: b(), textures: e.tex_edits.keys().cloned().collect() });
    };
    assert_eq!(counts(&patch), "tex_edits 1");
    assert_eq!(
        counts(&|e| {
            patch(e);
            e.tex_edits.insert("m/other.vtex_c".into(), tex());
        }),
        "tex_edits 2"
    );
    // A softened clip or repaired cameras are no swapped graph, and a swap's own copies are part of the swap.
    let soften = |e: &mut Edits, p: &str| {
        e.clip_edits.insert(p.into(), b());
        e.soft_clips.insert(p.into());
    };
    assert_eq!(counts(&|e| soften(e, "m/a.vnmclip_c")), "clip_edits 1");
    assert_eq!(counts(&|e| drop(e.clip_edits.insert("m/a.vmdl_c".into(), b()))), "camera_edits 1");
    let swap = |e: &mut Edits| {
        e.anim_edits.insert("m/a.vnmgraph_c".into(), AnimEdit { swaps: Default::default(), loops: Default::default(), bytes: b() });
        e.clip_edits.insert("m/a__at_1.vnmclip_c".into(), b());
        e.placed_clips.insert("m/a__at_1.vnmclip_c".into(), Default::default());
    };
    assert_eq!(counts(&swap), "anim_edits 1");
    assert_eq!(
        counts(&|e| {
            swap(e);
            soften(e, "m/a__at_1.vnmclip_c");
        }),
        "anim_edits 1, clip_edits 1"
    );
}

const EVENTS: &str = "soundevents/vo/generated_vo_hero_a.vsndevts_c";

/// One line per clip, `length` seconds each.
fn lines(clips: &[&str], length: f64) -> Vec<(&'static str, s2_kv3::Value)> {
    use s2_kv3::Value as V;
    let names = ["a_one_01", "a_two_01"];
    let event = |c: &str| V::Object(vec![("vsnd_files".into(), V::String(c.trim_end_matches("_c").into())), ("vsnd_duration".into(), V::Double(length))]);
    names.into_iter().zip(clips).map(|(n, c)| (n, event(c))).collect()
}

/// Lengths in the events file as it would be packed now; `None` when no edit makes one.
fn packed_lengths(h: &Harness) -> Option<Vec<f64>> {
    let bytes = h.state().edits().voice_events.get(EVENTS)?.clone();
    let file = s2_sound::SoundEvents::parse(&bytes).unwrap();
    let out = file.events().filter_map(|e| e.vsnd_duration()).map(|d| (d * 100.0).round() / 100.0).collect();
    Some(out)
}

const SILENCE: f64 = 0.52;

impl Files {
    /// Another game archive: both clips unless `gone`, and this events file.
    fn other_game(&self, name: &str, gone: Option<&str>, events: Vec<u8>) -> PathBuf {
        let p = self.0.join("mods").join(name);
        let mut files = vec![(LINE.to_string(), clip(1, 44100, -1)), (OTHER_LINE.to_string(), clip(1, 88200, -1)), (EVENTS.to_string(), events)];
        files.retain(|(p, _)| Some(p.as_str()) != gone);
        s2_vpk::write_vpk(&p, &files).unwrap();
        p
    }
}

#[test]
fn a_damaged_events_file_costs_no_saved_edit() {
    let f = Files::new();
    let one = f.a_mod("one_dir.vpk");
    let good = f.other_game("good_dir.vpk", None, events(lines(&[LINE, OTHER_LINE], 1.0)));
    let noise = f.other_game("noise_dir.vpk", None, vec![0; 40]);
    let torn = f.other_game("torn_dir.vpk", None, torn_events(lines(&[OTHER_LINE], 1.0)));
    {
        let h = Harness::new();
        open_with(&h, &f, &one, json!({ "gamePath": good })).ok();
        mute(&h, LINE);
        held(&h.state().store).tex_edits.insert("m/t.vtex_c".into(), TexEdit::new(Blob::from_static(b"x"), 0.0));
        h.call("edits_save", json!({})).ok();
    }
    let h = Harness::new();
    open_with(&h, &f, &one, json!({ "gamePath": noise })).ok();
    let back = h.call("edits_load", json!({})).ok().clone();
    assert_eq!(back["edits"], 2);
    let notes = back["notes"].as_array().unwrap();
    assert!(notes.len() == 1 && notes[0].as_str().unwrap().starts_with(EVENTS), "{notes:?}");
    // Nothing is known about a file of noise: new voice edits are refused, taking back is not.
    let mute_it = |c: &str, on: bool| edit(&h, "voice_mute_clips", json!({ "clips": [c], "mute": on }));
    assert!(error(mute_it(OTHER_LINE, true)).starts_with(EVENTS));
    mute_it(LINE, false).ok();
    assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 1);
    // One that still tells its clips stands in the way of those only.
    h.call("set_game_vpk", json!({ "path": torn })).ok();
    mute_it(LINE, true).ok();
    assert!(error(mute_it(OTHER_LINE, true)).starts_with(EVENTS));
    edit(&h, "voice_revert", json!({ "clip": LINE })).ok();
    assert!(h.state().edits().voice_edits.is_empty());
}

#[test]
fn events_files_follow_the_archive_under_the_edits() {
    let f = Files::new();
    let first = f.other_game("first_dir.vpk", None, events(lines(&[LINE, OTHER_LINE], 1.0)));
    let second = f.other_game("second_dir.vpk", None, events(lines(&[LINE, OTHER_LINE], 3.0)));
    let h = Harness::new();
    open_with(&h, &f, &f.a_mod("one_dir.vpk"), json!({ "gamePath": first })).ok();
    mute(&h, LINE);
    assert_eq!(packed_lengths(&h), Some(vec![SILENCE, 1.0]));
    mute(&h, OTHER_LINE);
    edit(&h, "voice_revert", json!({ "clip": OTHER_LINE })).ok();
    h.call("set_game_vpk", json!({ "path": second })).ok();
    assert_eq!(packed_lengths(&h), Some(vec![SILENCE, 3.0]));
    // Steps from before the change are built again too.
    h.call("undo", json!({})).ok();
    assert_eq!(packed_lengths(&h), Some(vec![SILENCE, SILENCE]));
    h.call("undo", json!({})).ok();
    assert_eq!(packed_lengths(&h), Some(vec![SILENCE, 3.0]));
    h.call("undo", json!({})).ok();
    assert_eq!(packed_lengths(&h), None);
    h.call("redo", json!({})).ok();
    assert_eq!(packed_lengths(&h), Some(vec![SILENCE, 3.0]));
    h.call("voice_revert", json!({ "clip": LINE })).ok();
    assert_eq!(packed_lengths(&h), None);
}

#[test]
fn the_events_map_is_that_of_the_archive_asked_about() {
    let f = Files::new();
    let layers = |p: PathBuf| std::sync::Arc::new(super::Layers::new(super::VpkArchive::open(p).unwrap(), None));
    let (a, b) = (layers(f.game_vpk()), layers(f.other_game("b_dir.vpk", None, events(lines(&[LINE], 1.0)))));
    let h = Harness::new();
    let state = h.state();
    assert_eq!(super::events_map(&state, &a).clips(), 0);
    let of_b = super::events_map(&state, &b);
    assert_eq!(of_b.clips(), 1);
    assert!(std::sync::Arc::ptr_eq(&of_b, &super::events_map(&state, &b)));
}

#[test]
fn a_line_the_game_no_longer_has_is_named_when_it_comes_back() {
    let f = Files::new();
    let one = f.a_mod("one_dir.vpk");
    let names = || events(lines(&[LINE, OTHER_LINE], 1.0));
    let (before, after) = (f.other_game("before_dir.vpk", None, names()), f.other_game("after_dir.vpk", Some(LINE), names()));
    let h = Harness::new();
    open_with(&h, &f, &one, json!({ "gamePath": before })).ok();
    mute(&h, LINE);
    mute(&h, OTHER_LINE);
    h.call("edits_save", json!({})).ok();
    assert!(h.call("edits_load", json!({})).ok().get("notes").is_none());
    open_with(&h, &f, &one, json!({ "gamePath": after })).ok();
    let back = h.call("edits_load", json!({})).ok().clone();
    assert_eq!(back["edits"], 2);
    let notes = back["notes"].as_array().unwrap();
    assert!(notes.len() == 1 && notes[0].as_str().unwrap().starts_with(LINE), "{notes:?}");
}

/// A compiled file that names `refs`, with `mark` in its data.
fn resource(refs: &[&str], mark: u8) -> Vec<u8> {
    use s2_resource::{rerl, FourCC, ResourceBuf};
    let mut buf = ResourceBuf::new(0);
    buf.push(FourCC::RERL, rerl::write(&refs.iter().map(|n| rerl::ExtRef::named(n)).collect::<Vec<_>>())).unwrap();
    buf.push(FourCC::DATA, vec![mark; 8]).unwrap();
    buf.encode()
}

impl Files {
    /// A mod with the models `a` and `b`, both using the texture `m/skin.vtex_c`.
    fn models(&self, name: &str, skin: u8) -> PathBuf {
        let p = self.0.join("mods").join(name);
        let model = |n: u8| resource(&["m/skin.vtex"], n);
        s2_vpk::write_vpk(&p, &[("m/a.vmdl_c".into(), model(1)), ("m/b.vmdl_c".into(), model(2)), ("m/skin.vtex_c".into(), resource(&[], skin))]).unwrap();
        p
    }
}

#[test]
fn swaps_of_one_skin_live_together_and_undo_brings_back_a_dropped_one() {
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let (one, two) = (f.models("one_skin_dir.vpk", 1), f.models("two_skin_dir.vpk", 2));
    let swap =
        |target: &str, source: &PathBuf| edit(&h, "model_replace", json!({ "target": target, "source": source, "model": target })).ok()["dropped"].clone();
    let targets = || h.state().edits().model_edits.keys().cloned().collect::<Vec<_>>();
    assert_eq!(swap("m/a.vmdl_c", &one), json!([]));
    held(&h.state().store).tex_edits.insert("m/skin.vtex_c".into(), TexEdit::new(Blob::from_static(b"x"), 0.0));
    assert_eq!(swap("m/b.vmdl_c", &one), json!([]));
    assert_eq!(targets(), ["m/a.vmdl_c", "m/b.vmdl_c"]);
    // One of the two goes back: the other still brings the skin.
    assert_eq!(edit(&h, "model_revert", json!({ "targets": ["m/b.vmdl_c"] })).ok(), &json!([]));
    assert_eq!(h.state().edits().tex_edits.len(), 1);
    // Another skin under the same name: the first swap goes, with the picture on it.
    let before = h.state().edits();
    let gone = json!([{ "kind": "model", "path": "m/a.vmdl_c" }, { "kind": "texture", "path": "m/skin.vtex_c" }]);
    assert_eq!(swap("m/b.vmdl_c", &two), gone);
    assert_eq!(targets(), ["m/b.vmdl_c"]);
    h.call("undo", json!({})).ok();
    assert!(h.state().edits().same_as(&before));
    h.call("redo", json!({})).ok();
    assert_eq!(targets(), ["m/b.vmdl_c"]);
    assert!(h.state().edits().tex_edits.is_empty());
    // The last one that brings it.
    edit(&h, "model_revert", json!({ "targets": null })).ok();
    assert!(targets().is_empty());
}

fn png(f: impl Fn(u32) -> [u8; 4]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(16, 16, |x, _| image::Rgba(f(x))).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// The left half cut out, or the right one, in this colour.
fn cut(left: bool, [r, g, b]: [u8; 3]) -> Vec<u8> {
    png(move |x| [r, g, b, if (x < 8) == left { 0 } else { 255 }])
}

fn solid([r, g, b]: [u8; 3]) -> Vec<u8> {
    png(move |_| [r, g, b, 255])
}

/// A pbr material with these switches and textures.
fn material(features: &[&str], textures: &[(&str, &str)]) -> Vec<u8> {
    use s2_kv3::Value as V;
    let item = |n: &str, k: &str, v: V| V::Object(vec![("m_name".into(), V::String(n.into())), (k.into(), v)]);
    let v = V::Object(vec![
        ("m_materialName".into(), V::String("m/x.vmat".into())),
        ("m_shaderName".into(), V::String("pbr.vfx".into())),
        ("m_intParams".into(), V::Array(features.iter().map(|n| item(n, "m_nValue", V::Int(1))).collect())),
        ("m_floatParams".into(), V::Array(vec![])),
        ("m_textureParams".into(), V::Array(textures.iter().map(|(n, t)| item(n, "m_pValue", V::String((*t).into()))).collect())),
    ]);
    data_file(&v)
}

fn kv3(v: &s2_kv3::Value) -> Vec<u8> {
    use s2_kv3::{Compression, Document, Guid, Header, Node, Version};
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    Document::new(header, Node::from_value(v, Version::V5).unwrap()).encode().unwrap()
}

/// A compiled file of one data block.
fn data_file(v: &s2_kv3::Value) -> Vec<u8> {
    let mut buf = s2_resource::ResourceBuf::new(1);
    buf.push(s2_resource::FourCC::DATA, kv3(v)).unwrap();
    buf.encode()
}

const SKIN: &str = "m/skin.vtex_c";
const COLOR: (&str, &str) = ("g_tColor", "m/skin.vtex");
const OUTLINE: (&str, &str) = ("g_tNprOutlineMask", "m/mask.vtex");
/// The colour the game's texture has.
const OLD: [u8; 3] = [10, 20, 30];
const NEW: [u8; 3] = [200, 60, 40];

/// The app with a mod of these materials open; `m/skin`, `m/copy` hold colours, `m/mask` an outline mask.
fn textured(f: &Files, materials: &[(&str, Vec<u8>)]) -> Harness {
    let texture = s2_texture::png_texture_from(&png(|_| [10, 20, 30, 200]), s2_texture::Flags(0)).unwrap();
    let mask = s2_texture::ati1n_texture(&s2_texture::Image::rgba8(16, 16, [255, 0, 0, 255].repeat(256)).unwrap()).unwrap();
    let mut files = vec![
        (SKIN.to_string(), texture.clone()),
        ("m/copy.vtex_c".into(), texture.clone()),
        ("m/other.vtex_c".into(), texture),
        ("m/mask.vtex_c".into(), mask),
    ];
    files.extend(materials.iter().map(|(p, b)| (p.to_string(), b.clone())));
    let vpk = f.0.join("mods").join("textured_dir.vpk");
    s2_vpk::write_vpk(&vpk, &files).unwrap();
    let h = Harness::new();
    open(&h, f, &vpk);
    h
}

impl Files {
    fn image(&self, name: &str, bytes: Vec<u8>) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

/// The file at `path` as the game would get it.
fn now(h: &Harness, path: &str) -> Vec<u8> {
    let state = h.state();
    super::view_of(super::open_archive(&state).unwrap(), &state.edits()).current(path).unwrap().to_vec()
}

/// The texture the material at `path` has in `slot`.
fn named(h: &Harness, path: &str, slot: &str) -> String {
    let b = now(h, path);
    match s2_material::Material::parse(&b).unwrap().get(s2_material::Kind::Texture, slot) {
        Some(s2_material::Value::Texture(t)) => format!("{t}_c"),
        other => panic!("{path} {slot}: {other:?}"),
    }
}

/// The first and the last pixel of the first row.
fn ends(h: &Harness, path: &str) -> [[u8; 4]; 2] {
    let b = now(h, path);
    let s2_texture::Pixels::Rgba8(px) = s2_texture::Texture::parse(&b).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
    [px.as_chunks().0[0], px.as_chunks().0[15]]
}

fn with_alpha([r, g, b]: [u8; 3], a: u8) -> [u8; 4] {
    [r, g, b, a]
}

const A: &str = "m/a.vmat_c";
const B: &str = "m/b.vmat_c";

#[test]
fn a_cut_out_picture_is_refused_where_another_material_reads_the_alpha() {
    let f = Files::new();
    let (cut_out, whole) = (f.image("cut.png", cut(true, NEW)), f.image("whole.png", solid(NEW)));
    let broken = resource(&["m/skin.vtex"], 1);
    for (other, why) in [(material(&[], &[COLOR]), "look wrong there"), (broken, "could not be read")] {
        let h = textured(&f, &[(A, material(&["F_ALPHA_TEST"], &[COLOR])), (B, other)]);
        let e = error(edit(&h, "texture_image", json!({ "path": A, "pngPath": cut_out })));
        assert!(e.contains(B) && !e.contains(A) && e.contains(why), "{e}");
        // Given to the texture itself, both ways.
        for cmd in ["texture_image", "texture_alpha"] {
            let e = error(edit(&h, cmd, json!({ "path": SKIN, "pngPath": cut_out })));
            assert!(e.contains(B), "{cmd}: {e}");
        }
        assert!(h.state().edits().tex_edits.is_empty());
        edit(&h, "texture_image", json!({ "path": A, "pngPath": whole })).ok();
        assert_eq!(ends(&h, SKIN), [with_alpha(NEW, 200); 2]);
    }
    let h = textured(&f, &[(A, material(&["F_ALPHA_TEST"], &[COLOR])), (B, material(&["F_ALPHA_TEST"], &[COLOR]))]);
    edit(&h, "texture_image", json!({ "path": A, "pngPath": cut_out })).ok();
    assert_eq!(ends(&h, SKIN).map(|p| p[3]), [0, 255]);
}

#[test]
fn the_chosen_part_of_a_picture_goes_in_a_texture_and_a_material() {
    let f = Files::new();
    // The left half is one color and the right one another; the texture is 16 x 16.
    let halves = f.image("halves.png", png(|x| with_alpha(if x < 8 { NEW } else { [0, 0, 250] }, 255)));
    let give = |h: &Harness, path: &str, frame: Value| edit(h, "texture_image", json!({ "path": path, "pngPath": halves, "keepShape": false, "frame": frame }));
    let (right, wide) = (json!({ "x": 8, "y": 0, "width": 8, "height": 8 }), json!({ "x": -8, "y": 0, "width": 16, "height": 16 }));
    let blue = with_alpha([0, 0, 250], 255);
    for path in [SKIN, A] {
        let h = textured(&f, &[(A, material(&["F_ALPHA_TEST"], &[COLOR]))]);
        let r = give(&h, path, right.clone()).ok().clone();
        assert_eq!((&r["texture"], &r["png_width"], r.get("fitted")), (&json!(SKIN), &json!(16), None), "{r}");
        assert_eq!(ends(&h, SKIN), [blue; 2]);
        // Past the picture it is clear, or filled.
        give(&h, path, wide.clone()).ok();
        assert_eq!((ends(&h, SKIN)[0][3], ends(&h, SKIN)[1]), (0, with_alpha(NEW, 255)));
        let mut filled = wide.clone();
        filled["fill"] = json!([1, 2, 3]);
        give(&h, path, filled).ok();
        assert_eq!(ends(&h, SKIN), [[1, 2, 3, 255], with_alpha(NEW, 255)]);
        let was = now(&h, SKIN);
        assert!(error(give(&h, path, json!({ "x": 0, "y": 0, "width": 0, "height": 8 }))).contains("is empty"));
        assert!(now(&h, SKIN) == was);
    }
    // On a material that is not see-through the clear part makes it so, and the reply tells the picked picture's size.
    let h = textured(&f, &[(A, material(&[], &[COLOR]))]);
    let r = give(&h, A, wide).ok().clone();
    assert_eq!((&r["material"], &r["png_width"], ends(&h, SKIN)[0][3]), (&json!(A), &json!(16), 0), "{r}");
}

#[test]
fn a_picture_and_a_transparency_live_together() {
    let f = Files::new();
    let (whole, cut_out) = (f.image("whole.png", solid(NEW)), f.image("cut.png", cut(true, [1, 2, 3])));
    let alone = vec![(A, material(&[], &[COLOR, OUTLINE]))];
    let shared = vec![(A, material(&[], &[COLOR, OUTLINE])), (B, material(&[], &[COLOR, OUTLINE]))];
    for materials in [alone, shared] {
        let h = textured(&f, &materials);
        edit(&h, "texture_image", json!({ "path": A, "pngPath": whole })).ok();
        let give = || edit(&h, "texture_alpha", json!({ "path": A, "pngPath": cut_out })).ok().clone();
        let first = give();
        let color = named(&h, A, "g_tColor");
        assert_eq!(first["texture"], color);
        assert_eq!((ends(&h, &color)[1], ends(&h, &color)[0][3]), (with_alpha(NEW, 255), 0));
        // Again, and after the changes were saved and opened.
        let held_now = || h.state().edits().tex_edits.iter().map(|(p, x)| (p.clone(), x.bytes.clone())).collect::<Vec<_>>();
        let once = held_now();
        give();
        assert_eq!(held_now(), once);
        h.call("edits_save", json!({ "replace": true })).ok();
        h.call("edits_load", json!({})).ok();
        give();
        assert_eq!(named(&h, A, "g_tColor"), color);
        assert_eq!(ends(&h, &color)[1], with_alpha(NEW, 255));
        // The cards tell both, and what taking each back takes along.
        let cards = h.call("texture_cards", json!({ "path": A })).ok().clone();
        assert_eq!((&cards["picture"], &cards["alpha"], &cards["outline"], &cards["transparent"]), (&json!(true), &json!(true), &json!(true), &json!(0.5)));
        edit(&h, "texture_revert", json!({ "paths": cards["alpha_files"] })).ok();
        let cards = h.call("texture_cards", json!({ "path": A })).ok().clone();
        assert_eq!(cards["alpha"], json!(false));
        edit(&h, "texture_revert", json!({ "paths": cards["picture_files"] })).ok();
        assert!(h.state().edits().tex_edits.is_empty() && h.state().edits().mat_edits.is_empty());
    }
}

#[test]
fn the_cards_of_a_texture_say_what_was_put_in_it() {
    let f = Files::new();
    let (whole, cut_out) = (f.image("whole.png", solid(NEW)), f.image("cut.png", cut(true, [1, 2, 3])));
    let h = textured(&f, &[(A, material(&["F_ALPHA_TEST"], &[COLOR]))]);
    let says = |path: &str| {
        let c = h.call("texture_cards", json!({ "path": path })).ok().clone();
        (c["picture"] == json!(true), c["alpha"] == json!(true))
    };
    assert_eq!((says(SKIN), says(A)), ((false, false), (false, false)));
    edit(&h, "texture_image", json!({ "path": SKIN, "pngPath": whole })).ok();
    assert_eq!((says(SKIN), says(A)), ((true, false), (true, false)));
    edit(&h, "texture_alpha", json!({ "path": SKIN, "pngPath": cut_out })).ok();
    assert_eq!((says(SKIN), says(A)), ((true, true), (true, true)));
    assert_eq!(ends(&h, SKIN)[1], with_alpha(NEW, 255));
    // A new opaque picture keeps the cut-out.
    edit(&h, "texture_image", json!({ "path": SKIN, "pngPath": whole })).ok();
    assert_eq!((says(SKIN), ends(&h, SKIN)[0][3]), ((true, true), 0));
    h.call("undo", json!({})).ok();
    h.call("undo", json!({})).ok();
    assert_eq!(says(SKIN), (true, false));
}

#[test]
fn the_other_copies_of_a_picture_go_with_the_patch() {
    let f = Files::new();
    let cut_out = f.image("cut.png", cut(true, NEW));
    let copy = ("g_tNprTransmissiveColor", "m/copy.vtex");
    let h = textured(&f, &[(A, material(&[], &[COLOR, copy]))]);
    let r = edit(&h, "texture_image", json!({ "path": A, "pngPath": cut_out })).ok().clone();
    assert_eq!(r["also"], json!(["m/copy.vtex_c"]));
    assert_eq!(ends(&h, "m/copy.vtex_c")[1], with_alpha(NEW, 255));
    // Its transparency given again leaves the copy.
    edit(&h, "texture_alpha", json!({ "path": A, "pngPath": cut_out })).ok();
    assert_eq!(ends(&h, "m/copy.vtex_c")[1], with_alpha(NEW, 255));
    let cards = h.call("texture_cards", json!({ "path": A })).ok().clone();
    edit(&h, "texture_revert", json!({ "paths": cards["alpha_files"] })).ok();
    assert_eq!(ends(&h, "m/copy.vtex_c"), [with_alpha(OLD, 200); 2]);
    assert!(h.state().edits().tex_edits.is_empty());
    // A copy that is another material's colour texture stays, and the reply says so.
    let h = textured(&f, &[(A, material(&[], &[COLOR, copy])), (B, material(&[], &[("g_tColor", "m/copy.vtex")]))]);
    let r = edit(&h, "texture_image", json!({ "path": A, "pngPath": cut_out })).ok().clone();
    assert_eq!(r["also"], json!([]));
    let skipped = r["skipped"][0].as_str().unwrap();
    assert!(skipped.starts_with("m/copy.vtex_c: ") && skipped.contains(B), "{skipped}");
    assert_eq!(ends(&h, "m/copy.vtex_c"), [with_alpha(OLD, 200); 2]);
    // One that is the colour texture itself moves with it.
    let same = ("g_tNprTransmissiveColor", "m/skin.vtex");
    let h = textured(&f, &[(A, material(&[], &[COLOR, same])), (B, material(&[], &[COLOR]))]);
    edit(&h, "texture_image", json!({ "path": A, "pngPath": cut_out })).ok();
    let color = named(&h, A, "g_tColor");
    assert_ne!(color, SKIN);
    assert_eq!(named(&h, A, "g_tNprTransmissiveColor"), color);
}

#[test]
fn the_outline_follows_every_new_cut_out() {
    let f = Files::new();
    let (left, right) = (f.image("left.png", cut(true, NEW)), f.image("right.png", cut(false, NEW)));
    let h = textured(&f, &[(A, material(&[], &[COLOR, OUTLINE])), (B, material(&[], &[COLOR, OUTLINE]))]);
    let give = |png: &PathBuf| {
        edit(&h, "texture_image", json!({ "path": A, "pngPath": png })).ok();
        (ends(&h, &named(&h, A, "g_tColor")).map(|p| p[3]), ends(&h, &named(&h, A, OUTLINE.0)).map(|p| p[0]))
    };
    assert_eq!(give(&left), ([0, 255], [0, 255]));
    assert_eq!(give(&right), ([255, 0], [255, 0]));
    // The outline the creator left alone stays alone.
    edit(&h, "texture_revert", json!({ "paths": null })).ok();
    edit(&h, "texture_alpha", json!({ "path": A, "pngPath": left, "outline": false })).ok();
    assert_eq!(give(&right), ([255, 0], [255, 255]));
}

#[test]
fn a_texture_made_for_a_material_names_it() {
    let f = Files::new();
    let cut_out = f.image("cut.png", cut(true, NEW));
    let h = textured(&f, &[(A, material(&[], &[COLOR])), (B, material(&[], &[COLOR]))]);
    edit(&h, "texture_alpha", json!({ "path": A, "pngPath": cut_out })).ok();
    let made = named(&h, A, "g_tColor");
    let e = error(edit(&h, "texture_alpha", json!({ "path": made, "pngPath": cut_out })));
    assert_eq!(e, format!("This texture was made for {A}. Open that material and add the transparency there."));
}

#[test]
fn a_renamed_hero_goes_by_the_new_name_at_once() {
    let f = Files::new();
    let paths = &dl_data::newest().paths.localization;
    let dir = f.citadel().join(&paths.hero_names);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(&paths.hero_names_english), "\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"hero_astro:n\" \"Holliday\"\r\n\t}\r\n}\r\n").unwrap();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let name = || h.call("hero_names", json!({})).ok()["shown"]["astro"].clone();
    assert_eq!(name(), "Holliday");
    edit(&h, "hero_name_set", json!({ "code": "astro", "name": "Doc" })).ok();
    assert_eq!(h.call("hero_names", json!({})).ok(), &json!({ "game": { "astro": "Holliday" }, "shown": { "astro": "Doc" } }));
    h.call("undo", json!({})).ok();
    assert_eq!(name(), "Holliday");
    // The next mod has names of its own.
    edit(&h, "hero_name_set", json!({ "code": "astro", "name": "Doc" })).ok();
    h.call("edits_save", json!({})).ok();
    open(&h, &f, &f.a_mod("two_dir.vpk"));
    assert_eq!(name(), "Holliday");
}

/// A model of one mesh whose camera points stand at this height.
fn camera_model(z: f64) -> Vec<u8> {
    use s2_kv3::Value as V;
    use s2_resource::{FourCC, ResourceBuf};
    let list = |v: &[f64]| V::Array(v.iter().map(|x| V::Double(*x)).collect());
    let text = |s: &str| V::String(s.into());
    let object = |v: Vec<(&str, V)>| V::Object(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    let camera = |name: &str| {
        let value = object(vec![
            ("m_name", text(name)),
            ("m_influenceNames", V::Array(["root_motion", "", ""].map(text).into())),
            ("m_vInfluenceRotations", V::Array(vec![list(&[0.0, 0.0, 0.0, 1.0]); 3])),
            ("m_vInfluenceOffsets", V::Array(vec![list(&[0.0, 0.0, z]), list(&[0.0; 3]), list(&[0.0; 3])])),
            ("m_influenceWeights", list(&[1.0, 0.0, 0.0])),
            ("m_bInfluenceRootTransform", V::Array(vec![V::Bool(false); 3])),
            ("m_nInfluences", V::UInt(1)),
            ("m_bIgnoreRotation", V::Bool(false)),
        ]);
        object(vec![("key", text(name)), ("value", value)])
    };
    let mesh = object(vec![("m_attachments", V::Array(vec![camera("portrait_camera"), camera("standing_pivot")]))]);
    let vertices = object(vec![("m_nBlockIndex", V::Int(0)), ("m_nElementCount", V::UInt(0))]);
    let entry = object(vec![("m_nDataBlock", V::Int(1)), ("m_vertexBuffers", V::Array(vec![vertices]))]);
    let one = |v: V| V::Array(vec![v]);
    let skeleton = object(vec![
        ("m_boneName", one(text("root_motion"))),
        ("m_nParent", one(V::Int(-1))),
        ("m_bonePosParent", one(list(&[0.0; 3]))),
        ("m_boneRotParent", one(list(&[0.0, 0.0, 0.0, 1.0]))),
        ("m_boneScaleParent", one(V::Double(1.0))),
        ("m_boneSphere", one(V::Double(0.0))),
        ("m_nFlag", one(V::UInt(0))),
    ]);
    let mut info = vec![("m_nFlags", V::UInt(0)), ("m_keyValueText", text("")), ("m_sSurfaceProperty", text(""))];
    info.extend(["m_vHullMin", "m_vHullMax", "m_vViewMin", "m_vViewMax", "m_vEyePosition"].map(|k| (k, list(&[0.0; 3]))));
    let data = object(vec![("m_name", text("t")), ("m_modelInfo", object(info)), ("m_modelSkeleton", skeleton)]);
    let mut buf = ResourceBuf::new(0);
    let ctrl = object(vec![("embedded_meshes", one(entry))]);
    for (k, b) in [(FourCC::MVTX, vec![0u8; 4]), (FourCC::MDAT, kv3(&mesh)), (FourCC::CTRL, kv3(&ctrl)), (FourCC::DATA, kv3(&data))] {
        buf.push(k, b).unwrap();
    }
    buf.encode()
}

#[test]
fn moved_cameras_go_back_again_after_every_undo_and_name_the_physics_they_cost() {
    use s2_kv3::Value as V;
    let f = Files::new();
    let hero = |n: &str| format!("models/heroes/{n}/{n}.vmdl_c");
    let graph = |n: &str| {
        let id = V::Object(vec![("m_skeleton".into(), V::String(format!("models/heroes/{n}/{n}.vnmskel"))), ("m_variationID".into(), V::String(n.into()))]);
        (format!("{}{n}.vnmgraph_c", dl_data::newest().paths.animation.hero_graph), data_file(&id))
    };
    let (a, b) = (hero("a"), hero("b"));
    f.game(vec![graph("a"), graph("b"), (a.clone(), camera_model(86.0)), (b.clone(), camera_model(86.0))]);
    let vpk = f.0.join("mods").join("moved_dir.vpk");
    s2_vpk::write_vpk(&vpk, &[(a.clone(), camera_model(90.0)), (b.clone(), camera_model(91.0))]).unwrap();
    let h = Harness::new();
    open(&h, &f, &vpk);
    let settings = serde_json::from_value(json!({ "loose": 1.0 })).unwrap();
    held(&h.state().store).phys_edits.insert(b.clone(), PhysEdit { bytes: Blob::from_static(b"x"), settings, skipped: 0 });
    let list = || h.call("anim_heroes", json!({})).ok().as_array().unwrap().clone();
    // Only looked at: both are told, nothing changes.
    let asked = |repair: Value| h.call("anim_heroes", json!({ "repair": repair })).ok().clone();
    let waits = |l: &Value| [0, 1].map(|i| (l[i]["cameras"]["waiting"] == true, l[i]["cameras"]["changed"].as_array().unwrap().len()));
    assert_eq!(waits(&asked(json!([]))), [(true, 2), (true, 2)]);
    let e = h.state().edits();
    assert!(e.clip_edits.is_empty() && e.phys_edits.contains_key(&b));
    // One of them, then a look at both.
    assert_eq!(waits(&asked(json!([a]))), [(false, 2), (true, 2)]);
    assert_eq!(h.state().edits().clip_edits.keys().collect::<Vec<_>>(), [&a]);
    assert_eq!(waits(&asked(json!([]))), [(false, 2), (true, 2)]);
    let first = list();
    let both = json!(["standing_pivot", "portrait_camera"]);
    for x in &first {
        assert_eq!((&x["cameras"]["changed"], &x["cameras"]["skipped"]), (&both, &json!([])), "{x}");
    }
    // Told as a change that is not saved.
    assert_eq!(h.call("edit_state", json!({})).ok()["dirty"], true);
    // The physics of the second hero goes in a field of its own.
    assert!(first[0].get("physics_dropped").is_none());
    assert!(first[1]["physics_dropped"][0].as_str().unwrap().contains(&b));
    assert!(h.state().edits().phys_edits.is_empty());
    let packed = || now(&h, &a) == camera_model(86.0);
    assert!(packed());
    // Told again, the same report.
    assert_eq!(list()[0], first[0]);
    // Everything undone, the mod's own cameras are back; the next listing repairs them and says so.
    h.call("anim_revert", json!({ "graph": null })).ok();
    assert!(!packed());
    assert_eq!(list()[0], first[0]);
    assert!(packed());
    // A repair kept from before that differs is made new.
    held(&h.state().store).clip_edits.insert(a.clone(), Blob::from_static(b"old"));
    assert_eq!(list()[0], first[0]);
    assert!(packed());
}

#[test]
fn cameras_without_a_game_to_compare_with_say_so() {
    let f = Files::new();
    let vpk = f.0.join("mods").join("alone_dir.vpk");
    s2_vpk::write_vpk(&vpk, &[("models/heroes/a/a.vmdl_c".into(), camera_model(90.0))]).unwrap();
    let h = Harness::new();
    let layers = std::sync::Arc::new(super::Layers::new(super::VpkArchive::open(&vpk).unwrap(), None));
    let state = h.state();
    let (report, _) = super::repair_menu_cameras(&layers, &state, state.mod_no(), "models/heroes/a/a.vmdl_c", true);
    assert!(report.unwrap().error.unwrap().contains("no game files are linked"));
}

#[test]
fn a_pack_refuses_a_model_whose_physics_cannot_be_repaired() {
    let f = Files::new();
    let (name, h) = ("models/hat/hat.vmdl_c", Harness::new());
    let own = f.0.join("mods").join("hat_dir.vpk");
    let out = f.0.join("out_dir.vpk");
    for (model, good) in [(dl_model::phys_add::testdata::cut_model(), false), (dl_model::phys_add::testdata::small_model(1), true)] {
        s2_vpk::write_vpk(&own, &[(name.to_string(), model)]).unwrap();
        open(&h, &f, &own);
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": false }));
        if good {
            r.ok();
        } else {
            let e = error(r);
            assert!(e.contains(name) && e.contains("can't be repaired"), "{e}");
        }
        assert_eq!(out.exists(), good);
    }
}

#[test]
fn a_game_model_with_tuned_physics_is_listed_with_the_mod() {
    let f = Files::new();
    let path = "models/heroes_staging/hat/hat.vmdl_c";
    f.game(vec![(path.into(), dl_model::phys_add::testdata::small_model(1))]);
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let listed = |game: bool| {
        let all = h.call("phys_models", json!({ "game": game })).ok().clone();
        all.as_array().unwrap().iter().map(|m| (m["path"].as_str().unwrap().to_string(), m["origin"].as_str().unwrap().to_string())).collect::<Vec<_>>()
    };
    assert_eq!((listed(false), listed(true)), (vec![], vec![(path.into(), "game".into())]));
    edit(&h, "phys_apply", json!({ "path": path, "settings": { "groups": { "b:skirt": { "stiffness": 0.5 } } } })).ok();
    assert_eq!((listed(false), listed(true)), (vec![(path.into(), "mod".into())], vec![(path.into(), "mod".into())]));
}

/// A particle file of one constant colour that makes one particle.
pub(super) fn effect(color: [i64; 3]) -> Vec<u8> {
    use s2_kv3::{Compression, Document, Header, Node, Value as V, Version};
    let v = V::Object(vec![
        ("_class".into(), V::String("CParticleSystemDefinition".into())),
        ("m_nBehaviorVersion".into(), V::Int(12)),
        ("m_ConstantColor".into(), V::Array(color.map(V::Int).to_vec())),
        ("m_Operators".into(), V::Array(Vec::new())),
        ("m_Emitters".into(), V::Array(vec![V::Object(vec![("_class".into(), V::String("C_OP_InstantaneousEmitter".into()))])])),
    ]);
    let header = Header { version: Version::V5, format: s2_particle::Format::Vpcf(66).guid().unwrap(), compression: Compression::None, dict_id: 0 };
    let mut buf = s2_resource::ResourceBuf::new(1);
    buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap()).unwrap();
    buf.encode()
}

#[test]
fn a_search_counts_and_filters_types_before_it_stops() {
    let f = Files::new();
    let own = f.0.join("mods").join("many_dir.vpk");
    let mut files: Vec<(String, Vec<u8>)> = (0..2100).map(|i| (format!("a/haze_{i}.vsnd_c"), vec![0])).collect();
    files.push(("z/haze/body.vtex_c".into(), vec![0]));
    files.push(("z/haze/body.vmat_c".into(), vec![0]));
    files.push(("z/other/body.vtex_c".into(), vec![0]));
    s2_vpk::write_vpk(&own, &files).unwrap();
    f.game(vec![("z/haze/face.vtex_c".into(), vec![0])]);
    let h = Harness::new();
    open(&h, &f, &own);
    let search = |args: Value| h.call("search_vpk", args).ok().clone();
    let paths = |r: &Value| r["rows"].as_array().unwrap().iter().map(|x| x["path"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let all = search(json!({ "query": "haze" }));
    assert_eq!((all["matches"].as_u64(), paths(&all).len()), (Some(2102), 2000));
    assert_eq!(all["exts"], json!({ "vsnd_c": 2100, "vtex_c": 1, "vmat_c": 1 }));
    let textures = search(json!({ "query": "haze", "exts": ["vtex_c", "vmat_c"] }));
    assert_eq!((textures["matches"].as_u64(), paths(&textures)), (Some(2), vec!["z/haze/body.vmat_c".into(), "z/haze/body.vtex_c".into()]));
    assert_eq!(textures["exts"], all["exts"]);
    let game = search(json!({ "query": "haze", "exts": ["vtex_c"], "game": true }));
    assert_eq!(paths(&game), ["z/haze/body.vtex_c", "z/haze/face.vtex_c"]);
    // Every word, in any order and any case.
    assert_eq!(paths(&search(json!({ "query": " .VTEX_C  Haze" }))), ["z/haze/body.vtex_c"]);
    assert_eq!(search(json!({ "query": "haze nothing" }))["matches"], 0);
}

const COPY: (&str, &str) = ("g_tNprTransmissiveColor", "m/copy.vtex");
const COPY_FILE: &str = "m/copy.vtex_c";
const OTHER: [u8; 3] = [30, 90, 220];

/// Two materials with colour textures of their own and one copy both use, each given a cut-out picture.
fn two_with_one_copy(f: &Files) -> Harness {
    let h = textured(f, &[(A, material(&[], &[COLOR, COPY])), (B, material(&[], &[("g_tColor", "m/other.vtex"), COPY]))]);
    edit(&h, "texture_image", json!({ "path": A, "pngPath": f.image("a.png", cut(true, NEW)) })).ok();
    edit(&h, "texture_image", json!({ "path": B, "pngPath": f.image("b.png", cut(true, OTHER)) })).ok();
    h
}

/// `path` is still cut out in this colour, and its patch and textures are there.
fn cut_in(h: &Harness, path: &str, color: [u8; 3]) {
    let e = h.state().edits();
    let patch = e.mat_edits.get(path).unwrap_or_else(|| panic!("{path} lost its transparency"));
    assert!(patch.textures.iter().all(|t| e.tex_edits.contains_key(t)), "{path}: {:?}", patch.textures);
    let ends = ends(h, &named(h, path, "g_tColor"));
    assert_eq!((ends[0][3], ends[1]), (0, with_alpha(color, 255)), "{path}");
}

#[test]
fn undoing_one_materials_transparency_leaves_the_other_with_the_same_copy() {
    let f = Files::new();
    for (gone, kept, color) in [(A, B, OTHER), (B, A, NEW)] {
        let h = two_with_one_copy(&f);
        cut_in(&h, A, NEW);
        cut_in(&h, B, OTHER);
        let cards = h.call("texture_cards", json!({ "path": gone })).ok().clone();
        edit(&h, "texture_revert", json!({ "paths": cards["alpha_files"], "material": gone })).ok();
        cut_in(&h, kept, color);
        // The copy shows the picture of the material that still uses it.
        assert_eq!(ends(&h, COPY_FILE)[1], with_alpha(color, 255));
        assert_eq!(h.state().edits().mat_edits.keys().collect::<Vec<_>>(), [kept]);
        let cards = h.call("texture_cards", json!({ "path": kept })).ok().clone();
        edit(&h, "texture_revert", json!({ "paths": cards["alpha_files"] })).ok();
        let e = h.state().edits();
        assert!(e.tex_edits.is_empty() && e.mat_edits.is_empty(), "{:?}", e.tex_edits.keys());
    }
}

#[test]
fn a_new_cut_out_for_one_material_leaves_the_other_with_the_same_copy() {
    let f = Files::new();
    let h = two_with_one_copy(&f);
    let third = [7, 200, 90];
    edit(&h, "texture_image", json!({ "path": A, "pngPath": f.image("c.png", cut(true, third)) })).ok();
    cut_in(&h, A, third);
    cut_in(&h, B, OTHER);
    edit(&h, "texture_alpha", json!({ "path": B, "pngPath": f.image("d.png", cut(false, NEW)) })).ok();
    cut_in(&h, A, third);
    assert_eq!(ends(&h, &named(&h, B, "g_tColor"))[0], with_alpha(OTHER, 255));
}

#[test]
fn undoing_a_picture_leaves_the_transparency_of_a_material_with_the_same_copy() {
    let f = Files::new();
    let h = textured(&f, &[(A, material(&["F_ALPHA_TEST"], &[COLOR, COPY])), (B, material(&[], &[("g_tColor", "m/other.vtex"), COPY]))]);
    edit(&h, "texture_image", json!({ "path": A, "pngPath": f.image("a.png", solid(NEW)) })).ok();
    edit(&h, "texture_image", json!({ "path": B, "pngPath": f.image("b.png", cut(true, OTHER)) })).ok();
    let cards = h.call("texture_cards", json!({ "path": A })).ok().clone();
    edit(&h, "texture_revert", json!({ "paths": cards["picture_files"], "material": A })).ok();
    cut_in(&h, B, OTHER);
    assert_eq!(ends(&h, SKIN), [with_alpha(OLD, 200); 2]);
    // Now the copy is of one patch only, and takes it along.
    edit(&h, "texture_revert", json!({ "paths": [COPY_FILE] })).ok();
    assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 0);
}

#[test]
fn a_copy_two_patches_share_goes_back_alone_when_asked_for_by_path() {
    let f = Files::new();
    let h = two_with_one_copy(&f);
    edit(&h, "texture_revert", json!({ "paths": [COPY_FILE] })).ok();
    cut_in(&h, A, NEW);
    cut_in(&h, B, OTHER);
    assert_eq!(ends(&h, COPY_FILE), [with_alpha(OLD, 200); 2]);
    // What is left can be saved and read back.
    h.call("edits_save", json!({})).ok();
    h.call("edits_load", json!({})).ok();
    cut_in(&h, A, NEW);
}

#[test]
fn a_swap_that_takes_one_material_leaves_the_copy_another_uses() {
    let f = Files::new();
    let h = two_with_one_copy(&f);
    let mut e = h.state().edits();
    super::drop_built_on(&mut e, &[A.to_string()].into(), &Default::default());
    assert_eq!(e.mat_edits.keys().collect::<Vec<_>>(), [B]);
    assert!(e.mat_edits[B].textures.iter().all(|t| e.tex_edits.contains_key(t)));
}

#[test]
fn an_edit_that_ends_after_a_save_is_not_called_saved() {
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    mute(&h, LINE);
    // The page's order when Ctrl+S falls into a slow change.
    h.call("undo_checkpoint", json!({ "label": "mute" })).ok();
    assert_eq!(h.call("edits_save", json!({})).ok()["dirty"], false);
    h.call("voice_mute_clips", json!({ "clips": [OTHER_LINE], "mute": true })).ok();
    let now = h.call("edit_state", json!({})).ok().clone();
    assert_eq!((&now["edits"], &now["dirty"]), (&json!(2), &json!(true)));
    assert!(super::has_unsaved(&h.state()));
    assert!(error(open_with(&h, &f, &f.a_mod("two_dir.vpk"), json!({}))).contains("not saved"));
    // It ends while the save is being written.
    *held(&h.state().meanwhile) = Some(Box::new(|s| {
        super::put(s, s.mod_no(), |e| e.voice_muted.insert("sounds/late.vsnd_c".into())).unwrap();
    }));
    assert_eq!(h.call("edits_save", json!({})).ok()["dirty"], true);
    assert_eq!(h.call("edits_save", json!({})).ok()["dirty"], false);
    h.call("voice_revert", json!({ "clip": LINE })).ok();
    assert_eq!(h.call("edit_state", json!({})).ok()["dirty"], true);
    assert_eq!(h.call("edits_load", json!({})).ok()["edits"], 2);
}

#[test]
fn changes_that_were_all_undone_are_none() {
    let f = Files::new();
    let h = Harness::new();
    let (one, two) = (f.a_mod("one_dir.vpk"), f.a_mod("two_dir.vpk"));
    open(&h, &f, &one);
    let dirty = || h.call("edit_state", json!({})).ok()["dirty"].clone();
    edit(&h, "voice_mute_clips", json!({ "clips": [LINE], "mute": true })).ok();
    assert_eq!(dirty(), true);
    // Taken back by hand, as another step.
    edit(&h, "voice_revert", json!({ "clip": LINE })).ok();
    assert_eq!(dirty(), false);
    h.call("undo", json!({})).ok();
    assert_eq!(dirty(), true);
    h.call("undo", json!({})).ok();
    assert_eq!(dirty(), false);
    // Another mod opens without a question.
    open_with(&h, &f, &two, json!({})).ok();
    open_with(&h, &f, &one, json!({})).ok();
    // Beside a save: back at what was saved is clean, back before it is not.
    edit(&h, "voice_mute_clips", json!({ "clips": [LINE], "mute": true })).ok();
    h.call("edits_save", json!({})).ok();
    edit(&h, "voice_mute_clips", json!({ "clips": [OTHER_LINE], "mute": true })).ok();
    assert_eq!(dirty(), true);
    h.call("undo", json!({})).ok();
    assert_eq!(dirty(), false);
    h.call("undo", json!({})).ok();
    assert_eq!(dirty(), true);
}

/// Every kind of edit that can run for a while: the mod it is made on and the command.
fn slow_edits(f: &Files) -> Vec<(&'static str, Value)> {
    let cut_out = f.image("cut.png", cut(true, NEW));
    let whole = f.image("whole.png", solid(NEW));
    let sound = f.image("tone.wav", dl_voice::testdata::wav(44100, 1, 4410));
    let recolor = json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false });
    let hat = "particles/hat.vpcf_c";
    let tuned = json!({ "groups": { "b:skirt": { "stiffness": 0.5 } } });
    vec![
        ("texture_image", json!({ "path": SKIN, "pngPath": whole })),
        ("texture_image", json!({ "path": A, "pngPath": cut_out })),
        ("texture_alpha", json!({ "path": "m/other.vtex_c", "pngPath": cut_out })),
        ("texture_alpha", json!({ "path": A, "pngPath": cut_out })),
        ("texture_revert", json!({ "paths": null })),
        ("voice_replace", json!({ "clips": [LINE], "audioPath": sound })),
        ("voice_replace_spread", json!({ "clips": [LINE], "audioPaths": [sound] })),
        ("voice_mute_clips", json!({ "clips": [LINE], "mute": true })),
        ("voice_mute_clips", json!({ "clips": [LINE], "mute": false })),
        ("voice_revert", json!({ "clip": LINE })),
        ("vfx_apply", json!({ "paths": [hat], "recolor": recolor })),
        ("vfx_heat", json!({ "paths": [hat], "stops": [{ "pos": 0.0, "rgb": [255, 255, 255] }, { "pos": 1.0, "rgb": [128, 0, 0] }] })),
        ("vfx_hide", json!({ "paths": [hat] })),
        ("vfx_revert", json!({ "paths": null })),
        ("anim_revert", json!({ "graph": null })),
        ("model_replace", json!({ "target": "m/a.vmdl_c", "source": f.models("skins_dir.vpk", 1), "model": "m/a.vmdl_c" })),
        ("model_revert", json!({ "targets": null })),
        ("phys_apply", json!({ "path": HAT, "settings": tuned })),
        ("phys_revert", json!({ "path": HAT })),
        ("hero_name_set", json!({ "code": "astro", "name": "Doc" })),
        ("edits_load", json!({})),
    ]
}

const HAT: &str = "models/heroes_staging/hat/hat.vmdl_c";

#[test]
fn an_edit_that_ends_after_another_mod_was_opened_is_dropped() {
    let f = Files::new();
    let paths = &dl_data::newest().paths.localization;
    let names = f.citadel().join(&paths.hero_names);
    std::fs::create_dir_all(&names).unwrap();
    std::fs::write(names.join(&paths.hero_names_english), "\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"hero_astro:n\" \"Holliday\"\r\n\t}\r\n}\r\n").unwrap();
    let game = |p: &str, b: Vec<u8>| (p.to_string(), b);
    f.game(vec![game(LINE, clip(1, 44100, -1)), game("particles/hat.vpcf_c", effect([200, 40, 0])), game(HAT, dl_model::phys_add::testdata::small_model(1))]);
    let two = f.a_mod("two_dir.vpk");
    let mut wrong = Vec::new();
    for (cmd, args) in slow_edits(&f) {
        let run = |leave: bool| {
            let h = textured(&f, &[(A, material(&[], &[COLOR]))]);
            h.call("edits_save", json!({ "replace": true })).ok();
            h.call("undo_checkpoint", json!({ "label": cmd })).ok();
            if leave {
                let (two, game) = (two.display().to_string(), f.game_vpk().display().to_string());
                *held(&h.state().meanwhile) = Some(Box::new(move |s| drop(super::open_mod(s, two, Some(game), true).unwrap())));
            }
            let r = h.call(cmd, args.clone());
            (h, r)
        };
        // It works when the mod stays open.
        if let (_, Reply::Err(e)) = run(false) {
            wrong.push(format!("{cmd} {args}: {e}"));
        }
        let (h, r) = run(true);
        if !matches!(&r, Reply::Err(e) if e.as_str().or(e["message"].as_str()) == Some(super::LEFT)) {
            wrong.push(format!("{cmd} {args}: {r:?}"));
        }
        let now = h.call("edit_state", json!({})).ok().clone();
        if (&now["edits"], &now["dirty"], &now["undo"]) != (&json!(0), &json!(false), &Value::Null) || !super::view(&h.state()).unwrap().edits().is_empty() {
            wrong.push(format!("{cmd} {args}: the new mod has {now}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

const OTHER_SKIN: &str = "m/other.vtex_c";

fn undo_picture(h: &Harness, path: &str) {
    let cards = h.call("texture_cards", json!({ "path": path })).ok().clone();
    assert_eq!(cards["picture"], true, "{path}");
    edit(h, "texture_revert", json!({ "paths": cards["picture_files"], "material": path })).ok();
}

fn rgb(h: &Harness, path: &str) -> [u8; 3] {
    let [r, g, b, _] = ends(h, path)[1];
    [r, g, b]
}

#[test]
fn undoing_one_opaque_picture_leaves_the_copy_the_other_material_uses() {
    let f = Files::new();
    let (whole, cut_out) = (f.image("a.png", solid(NEW)), f.image("a_cut.png", cut(true, NEW)));
    // The first of the two: opaque like the second, or cut out.
    for mine in [&whole, &cut_out] {
        for (gone, kept) in [(A, B), (B, A)] {
            let h = textured(&f, &[(A, material(&[], &[COLOR, COPY])), (B, material(&[], &[("g_tColor", "m/other.vtex"), COPY]))]);
            edit(&h, "texture_image", json!({ "path": A, "pngPath": mine })).ok();
            edit(&h, "texture_image", json!({ "path": B, "pngPath": f.image("b.png", solid(OTHER)) })).ok();
            assert_eq!(rgb(&h, COPY_FILE), OTHER);
            // Also after a restart.
            h.call("edits_save", json!({ "replace": true })).ok();
            h.call("edits_load", json!({})).ok();
            undo_picture(&h, gone);
            let (own, color) = if kept == A { (named(&h, A, "g_tColor"), NEW) } else { (OTHER_SKIN.to_string(), OTHER) };
            assert_eq!((rgb(&h, &own), rgb(&h, COPY_FILE)), (color, color), "{kept} after {gone}");
            undo_picture(&h, kept);
            assert!(h.state().edits().tex_edits.is_empty(), "{:?}", h.state().edits().tex_edits.keys());
        }
    }
}

#[test]
fn a_material_keeps_its_own_picture_when_the_one_it_is_a_copy_for_is_undone() {
    let f = Files::new();
    let copied = ("g_tNprTransmissiveColor", "m/other.vtex");
    let h = textured(&f, &[(A, material(&[], &[COLOR, copied])), (B, material(&[], &[("g_tColor", "m/other.vtex")]))]);
    let give = |path: &str, name: &str, color: [u8; 3]| edit(&h, "texture_image", json!({ "path": path, "pngPath": f.image(name, solid(color)) })).ok().clone();
    give(A, "a.png", NEW);
    give(B, "b.png", OTHER);
    undo_picture(&h, A);
    assert_eq!((rgb(&h, SKIN), rgb(&h, OTHER_SKIN)), (OLD, OTHER));
    // The other way round the copy shows the picture of the first again.
    give(A, "a.png", NEW);
    give(B, "b.png", OTHER);
    undo_picture(&h, B);
    assert_eq!((rgb(&h, SKIN), rgb(&h, OTHER_SKIN)), (NEW, NEW));
}

#[test]
fn a_material_nobody_gave_a_picture_offers_no_undo_for_a_copy() {
    let f = Files::new();
    let c = "m/c.vmat_c";
    let h = textured(&f, &[(A, material(&[], &[COLOR, COPY])), (c, material(&[], &[("g_tColor", "m/other.vtex"), COPY]))]);
    edit(&h, "texture_image", json!({ "path": A, "pngPath": f.image("a.png", solid(NEW)) })).ok();
    let cards = h.call("texture_cards", json!({ "path": c })).ok().clone();
    assert_eq!((&cards["picture"], &cards["picture_files"]), (&json!(false), &json!([])));
}

#[test]
fn recolor_over_the_game_lists_nothing_until_asked_and_reads_no_file() {
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.game_vpk());
    let list = |heroes: Value| h.call("vfx_list", json!({ "includeGame": true, "heroes": heroes })).ok().clone();
    let first = list(Value::Null);
    assert_eq!((&first["whole_game"], &first["heroes"], &first["detected"], &first["files"]), (&json!(true), &json!([]), &json!([]), &json!([])));
    let every = list(json!(["*"]))["files"].clone();
    let row = every.as_array().unwrap().iter().find(|r| r["path"] == "particles/hat.vpcf_c").cloned().unwrap();
    assert_eq!((&row["path"], &row["origin"], &row["colors"]), (&json!("particles/hat.vpcf_c"), &json!("game"), &Value::Null));
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    assert_eq!(list(json!(["*"])).get("whole_game"), None);
}

#[test]
fn the_edit_state_counts_by_kind_what_the_pack_card_counts() {
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let state = || h.call("edit_state", json!({})).ok().clone();
    assert_eq!(state().get("counts"), None);
    mute(&h, LINE);
    edit(&h, "vfx_hide", json!({ "paths": ["particles/hat.vpcf_c"] })).ok();
    let (now, card) = (state(), h.call("game_addons", json!({})).ok().clone());
    let counts = now["counts"].as_object().unwrap();
    assert!(counts.iter().all(|(kind, n)| card[kind] == *n), "{now} {card}");
    assert_eq!(now["edits"].as_u64(), Some(counts.values().filter_map(Value::as_u64).sum()));
}

#[test]
fn a_copy_of_the_games_pak_elsewhere_is_listed_like_the_game() {
    let f = Files::new();
    let h = Harness::new();
    let copy = f.0.join("mods").join("pak01_dir.vpk");
    std::fs::copy(f.game_vpk(), &copy).unwrap();
    open(&h, &f, &copy);
    let list = |heroes: Value| h.call("vfx_list", json!({ "includeGame": true, "heroes": heroes })).ok().clone();
    let first = list(Value::Null);
    assert_eq!((&first["whole_game"], &first["detected"], &first["files"]), (&json!(true), &json!([]), &json!([])));
    let all = list(json!(["*"]))["files"].clone();
    assert!(all.as_array().unwrap().iter().all(|r| r["origin"] == "game" && r["colors"].is_null()), "{all}");
}

#[test]
fn a_second_instance_is_refused_the_saves_another_has() {
    let f = Files::new();
    let path = f.a_mod("one_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &path);
    let dir = crate::extra::save_dir_for(&path);
    // Another instance has these saves: the lock as its process holds it.
    let locks = dir.parent().unwrap().parent().unwrap().join("locks");
    std::fs::create_dir_all(&locks).unwrap();
    let name = dir.file_name().unwrap().to_str().unwrap();
    let other = std::fs::File::create(locks.join(format!("{name}.lock"))).unwrap();
    other.lock().unwrap();
    std::fs::write(locks.join(format!("{name}.who")), " (process 4242)").unwrap();
    mute(&h, LINE);
    for (cmd, args) in [("edits_save", json!({})), ("edits_save", json!({ "replace": true })), ("edits_load", json!({}))] {
        let e = error(h.call(cmd, args));
        assert!(e.starts_with("one_dir.vpk: another Deadforge that is running (process 4242)"), "{cmd}: {e}");
    }
    assert!(!dir.join("manifest.json").exists());
    let now = h.call("edit_state", json!({})).ok().clone();
    assert_eq!((&now["edits"], &now["dirty"]), (&json!(1), &json!(true)));
    // The other one lets go: the save works, and this process shares what it has.
    drop(other);
    h.call("edits_save", json!({})).ok();
    let again = Harness::new();
    open(&again, &f, &path);
    again.call("edits_load", json!({})).ok();
}

#[test]
fn a_save_made_elsewhere_while_the_mod_was_open_here_is_not_written_over() {
    let f = Files::new();
    let (path, other) = (f.a_mod("one_dir.vpk"), f.a_mod("two_dir.vpk"));
    // Each opens the mod, and opening another one lets its saves go.
    let first = Harness::new();
    open(&first, &f, &path);
    first.call("edits_save", json!({})).ok();
    open(&first, &f, &other);
    let here = Harness::new();
    open(&here, &f, &path);
    assert_eq!(here.call("edit_state", json!({})).ok()["saved"], json!(false));
    let there = Harness::new();
    open(&there, &f, &path);
    mute(&there, LINE);
    mute(&there, OTHER_LINE);
    there.call("edits_save", json!({})).ok();
    open(&there, &f, &other);
    mute(&here, LINE);
    let dir = crate::extra::save_dir_for(&path);
    let e = error(here.call("edits_save", json!({})));
    assert!(e.starts_with("You saved changes for this mod before"), "{e}");
    assert_eq!(crate::saves::count(&dir), Some(2));
    assert_eq!(here.call("edit_state", json!({})).ok()["unloaded_save"], json!(true));
    // Asked for, it saves over them.
    here.call("edits_save", json!({ "replace": true })).ok();
    assert_eq!(crate::saves::count(&dir), Some(1));
}

#[test]
fn reverting_every_animation_runs_off_the_window_thread() {
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let ran = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen = ran.clone();
    *held(&h.state().meanwhile) = Some(Box::new(move |_| *held(&seen) = Some(std::thread::current().id())));
    h.call("anim_revert", json!({ "graph": null })).ok();
    assert_ne!(held(&ran).expect("the revert wrote nothing"), std::thread::current().id());
}

#[test]
fn a_broken_events_file_in_the_mod_is_named_and_nothing_changes() {
    let f = Files::new();
    let h = Harness::new();
    let path = f.0.join("mods").join("broken_dir.vpk");
    s2_vpk::write_vpk(&path, &[("soundevents/broken.vsndevts_c".to_string(), b"junk".to_vec())]).unwrap();
    open(&h, &f, &path);
    let e = error(h.call("voice_mute_clips", json!({ "clips": [LINE], "mute": true })));
    assert!(e.starts_with("soundevents/broken.vsndevts_c in the open mod is broken"), "{e}");
    assert!(e.contains("Nothing was changed") && e.contains("Repair that file"), "{e}");
    assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 0);
}
