//! What a creator does, through the commands the page calls, on a small made-up game.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use dl_voice::testdata::clip;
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
        s2_vpk::write_vpk(&self.game_vpk(), &files).unwrap();
    }

    /// A mod holding one file of its own.
    fn a_mod(&self, name: &str) -> PathBuf {
        let p = self.0.join("mods").join(name);
        s2_vpk::write_vpk(&p, &[(format!("{name}.txt"), b"mod".to_vec())]).unwrap();
        p
    }
}

fn open_with(h: &Harness, f: &Files, path: &PathBuf, more: Value) -> Reply {
    let mut args = json!({ "path": path, "gamePath": f.game_vpk() });
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    h.call("open_vpk", args)
}

fn open(h: &Harness, f: &Files, path: &PathBuf) {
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

fn paths(vpk: &PathBuf) -> Vec<String> {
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
