//! What a creator does, through the commands the page calls, on a small made-up game.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use dl_voice::testdata::{clip, events, torn_events};
use serde_json::{json, Value};

use super::command_golden::harness::{Harness, Reply};
use super::{held, physics::PhysEdit, seams, AnimEdit, Blob, Edits, MatEdit, TexEdit};

const LINE: &str = "sounds/vo/a/a_01.vsnd_c";
const OTHER_LINE: &str = "sounds/vo/a/b_01.vsnd_c";

/// `game/citadel/pak01_dir.vpk` with its `addons`, and a folder of mods; gone when dropped.
struct Files(PathBuf);

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Files {
    fn new() -> Files {
        static N: AtomicU32 = AtomicU32::new(0);
        let f = Files(std::env::temp_dir().join(format!("df-creator-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))));
        let _ = std::fs::remove_dir_all(&f.0);
        std::fs::create_dir_all(f.addons()).unwrap();
        for d in [f.citadel(), f.0.join("mods"), f.addons()] {
            std::fs::create_dir_all(d.join("test-saves")).unwrap();
        }
        f.game(vec![(LINE.into(), clip(1, 44100, -1)), (OTHER_LINE.into(), clip(1, 88200, -1))]);
        f
    }

    fn citadel(&self) -> PathBuf {
        self.0.join("game").join("citadel")
    }

    fn addons(&self) -> PathBuf {
        self.citadel().join("addons")
    }

    fn game_vpk(&self) -> PathBuf {
        self.citadel().join("pak01_dir.vpk")
    }

    /// Writes the game's archive.
    fn game(&self, files: Vec<(String, Vec<u8>)>) {
        s2_vpk::write_vpk(self.game_vpk(), &files).unwrap();
    }

    /// A mod holding one file of its own.
    fn a_mod(&self, name: &str) -> PathBuf {
        let p = self.0.join("mods").join(name);
        s2_vpk::write_vpk(&p, &[(format!("{name}.txt"), b"mod".to_vec())]).unwrap();
        p
    }
}

fn open_with(h: &Harness, f: &Files, path: &Path, more: Value) -> Reply {
    let mut args = json!({ "path": path, "gamePath": f.game_vpk() });
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    h.call("open_vpk", args)
}

fn open(h: &Harness, f: &Files, path: &Path) {
    open_with(h, f, path, json!({})).ok();
}

/// An edit as the page makes it: a checkpoint first.
fn edit(h: &Harness, cmd: &str, args: Value) -> Reply {
    h.call("undo_checkpoint", json!({ "label": cmd })).ok();
    let r = h.call(cmd, args);
    if matches!(r, Reply::Err(_)) {
        h.call("undo_discard", json!({})).ok();
    }
    r
}

fn mute(h: &Harness, clip: &str) {
    edit(h, "voice_mute_clips", json!({ "clips": [clip], "mute": true })).ok();
}

fn error(r: Reply) -> String {
    match r {
        Reply::Err(e) => e.as_str().unwrap().to_string(),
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

fn paths(vpk: &Path) -> Vec<String> {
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
    assert_eq!(paths(&f.game_vpk()).len(), 2);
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
    let tex = || TexEdit { bytes: b(), transparent: 0.0 };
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
        held(&h.state().store).tex_edits.insert("m/t.vtex_c".into(), TexEdit { bytes: Blob::from_static(b"x"), transparent: 0.0 });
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
    held(&h.state().store).tex_edits.insert("m/skin.vtex_c".into(), TexEdit { bytes: Blob::from_static(b"x"), transparent: 0.0 });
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
