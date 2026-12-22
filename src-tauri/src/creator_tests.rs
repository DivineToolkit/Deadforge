//! What a creator does, through the commands the page calls, on a small made-up game.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use dl_voice::testdata::clip;
use serde_json::{json, Value};

use super::command_golden::harness::{Harness, Reply};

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
