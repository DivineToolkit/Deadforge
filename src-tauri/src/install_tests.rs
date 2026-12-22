//! Installing into the game's addons folder, on the small made-up game of `creator_tests`: whose file is kept, and
//! what the edits lie on afterwards.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::command_golden::harness::Harness;
use super::creator_tests::{edit, effect, mute, open, paths, Files, LINE, OTHER_LINE};
use super::{held, seams};

const EFFECT: &str = "particles/hat.vpcf_c";
const MODEL: &str = "models/heroes_staging/hat/hat.vmdl_c";
const OWN: [i64; 3] = [200, 40, 0];

/// `pakNN_dir.vpk` in addons with a coloured effect and a model with cloth, and its bytes.
fn downloaded(f: &Files, name: &str) -> (PathBuf, Vec<u8>) {
    let p = f.addons().join(name);
    s2_vpk::write_vpk(&p, &[(EFFECT.into(), effect(OWN)), (MODEL.into(), crate::phys_add::tests::small_model(1))]).unwrap();
    let bytes = std::fs::read(&p).unwrap();
    (p, bytes)
}

fn install(h: &Harness, name: &str) -> Value {
    h.call("edits_save", json!({ "replace": true })).ok();
    h.call("test_in_game", json!({ "name": name, "launch": false })).ok().clone()
}

/// Every backup of the pak at `p` by name, and whether it holds `bytes`.
fn backups(p: &Path, bytes: &[u8]) -> Vec<(String, bool)> {
    let name = p.file_name().unwrap().to_str().unwrap();
    let mut out: Vec<(String, bool)> = std::fs::read_dir(p.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap())
        .map(|e| (e.file_name().into_string().unwrap(), e.path()))
        .filter(|(n, _)| n.starts_with(name) && n != name)
        .map(|(n, p)| (n, std::fs::read(p).unwrap() == bytes))
        .collect();
    out.sort();
    out
}

fn color_in(bytes: &[u8]) -> Vec<f64> {
    let v: Value = serde_json::to_value(dl_vfx::data_json(bytes, None).unwrap()).unwrap();
    v["m_ConstantColor"].as_array().unwrap().iter().take(3).map(|c| c.as_f64().unwrap()).collect()
}

/// The effect's colour as it would be packed now.
fn color(h: &Harness) -> Vec<f64> {
    color_in(&super::view(&h.state()).unwrap().current(EFFECT).unwrap())
}

fn packed_color(p: &Path) -> Vec<f64> {
    let v = s2_vpk::VpkArchive::open(p).unwrap();
    color_in(&v.read(v.get(EFFECT).unwrap()).unwrap())
}

fn shift(h: &Harness) {
    let recolor = json!({ "mode": "shift", "t": { "hue": 60.0, "sat": 1.0, "val": 1.0 } });
    edit(h, "vfx_apply", json!({ "paths": [EFFECT], "recolor": recolor })).ok();
}

fn own() -> Vec<f64> {
    OWN.map(|c| c as f64).to_vec()
}

#[test]
fn another_mod_packed_over_is_still_kept_after_a_restart() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    {
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        mute(&h, LINE);
        install(&h, "pak05_dir.vpk");
    }
    assert_eq!(backups(&pak, &theirs), [("pak05_dir.vpk.bak".to_string(), true)]);
    let h = Harness::new();
    open(&h, &f, &pak);
    mute(&h, OTHER_LINE);
    install(&h, "pak05_dir.vpk");
    assert_eq!(backups(&pak, &theirs)[0], ("pak05_dir.vpk.bak".to_string(), true));
}

#[test]
fn a_downloaded_mod_is_kept_over_two_sessions() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, original) = downloaded(&f, "pak05_dir.vpk");
    for clip in [LINE, OTHER_LINE] {
        let h = Harness::new();
        open(&h, &f, &pak);
        mute(&h, clip);
        install(&h, "pak05_dir.vpk");
    }
    assert_eq!(backups(&pak, &original)[0], ("pak05_dir.vpk.bak".to_string(), true));
}

#[test]
fn a_backup_is_listed_with_the_original_first_and_can_be_put_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, original) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    assert_eq!(h.call("game_addons", json!({})).ok().get("backups"), None);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    // Something else replaces the pack, then the creator packs again.
    s2_vpk::write_vpk(&pak, &[("other.txt".into(), b"another program".to_vec())]).unwrap();
    let theirs = std::fs::read(&pak).unwrap();
    install(&h, "pak05_dir.vpk");
    let list = h.call("game_addons", json!({})).ok()["backups"].clone();
    let names: Vec<&str> = list["pak05_dir.vpk"].as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["pak05_dir.vpk.bak", "pak05_dir.vpk.bak2"]);
    assert_eq!(backups(&pak, &theirs), [("pak05_dir.vpk.bak".to_string(), false), ("pak05_dir.vpk.bak2".to_string(), true)]);

    let back = |backup: &str| h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": backup }));
    for no in ["pak05_dir.vpk", "pak05_dir.vpk.bak3", "../pak05_dir.vpk.bak"] {
        assert!(super::creator_tests::error(back(no)).contains("no such backup"), "{no}");
    }
    // A pack of our own is not kept; the edits stay, on the mod as it was.
    assert_eq!(back("pak05_dir.vpk.bak").ok()["kept"], Value::Null);
    assert!(std::fs::read(&pak).unwrap() == original);
    assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 1);
    assert_ne!(color(&h), own());
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
    // The other way: the original is kept already.
    assert_eq!(back("pak05_dir.vpk.bak2").ok()["kept"], json!(format!("{}.bak", pak.display())));
    assert!(std::fs::read(&pak).unwrap() == theirs);
    assert_eq!(backups(&pak, &original).len(), 2);
}

#[test]
fn a_pack_opened_as_a_mod_is_kept_when_packed_over() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    mute(&h, LINE);
    install(&h, "pak05_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    let pack = std::fs::read(&pak).unwrap();
    open(&h, &f, &pak);
    for clip in [OTHER_LINE, LINE] {
        mute(&h, clip);
        install(&h, "pak05_dir.vpk");
    }
    assert_eq!(backups(&pak, &pack), [("pak05_dir.vpk.bak".to_string(), true)]);
}

#[test]
fn the_same_recolor_after_an_install_changes_nothing_and_undo_brings_the_own_colours_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    let shifted = color(&h);
    assert_ne!(shifted, own());
    install(&h, "pak05_dir.vpk");
    assert_eq!((color(&h), packed_color(&pak)), (shifted.clone(), shifted.clone()));
    shift(&h);
    assert_eq!(color(&h), shifted);
    install(&h, "pak05_dir.vpk");
    assert_eq!(packed_color(&pak), shifted);
    edit(&h, "vfx_revert", json!({ "paths": [EFFECT] })).ok();
    assert_eq!(color(&h), own());
    // Undone and installed, the game has the mod as it was downloaded.
    for _ in 0..3 {
        h.call("undo", json!({})).ok();
    }
    assert_eq!(color(&h), own());
    install(&h, "pak05_dir.vpk");
    assert_eq!(packed_color(&pak), own());
}

#[test]
fn the_watcher_tells_our_own_pack_from_another_programs_file() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    let shifted = color(&h);
    let mut watch = super::Watch::default();
    let mut looks = || [(); 3].map(|()| watch.look(&h.state()).is_some());
    assert_eq!(looks(), [false; 3]);
    install(&h, "pak05_dir.vpk");
    assert_eq!(looks(), [false; 3]);
    shift(&h);
    assert_eq!(color(&h), shifted, "shifted twice");
    let other = [10, 200, 90];
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect(other))]).unwrap();
    assert_eq!(looks(), [false, true, false]);
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), other.map(|c| c as f64), "the new file was not read");
}

#[test]
fn the_same_physics_after_an_install_changes_nothing() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    let now = || super::view(&h.state()).unwrap().current(MODEL).unwrap();
    let before = now();
    let tune = || edit(&h, "phys_apply", json!({ "path": MODEL, "settings": { "groups": { "b:skirt": { "stiffness": 0.5, "gravity": 0.5 } } } })).ok().clone();
    tune();
    let tuned = now();
    assert_ne!(tuned, before);
    install(&h, "pak05_dir.vpk");
    tune();
    assert!(now() == tuned, "tuned twice");
    edit(&h, "phys_revert", json!({ "path": MODEL })).ok();
    assert!(now() == before, "the mod's own physics is gone");
}

#[test]
fn a_restored_save_lies_on_the_mod_as_it_was_downloaded() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, original) = downloaded(&f, "pak05_dir.vpk");
    let shifted = {
        let h = Harness::new();
        open(&h, &f, &pak);
        shift(&h);
        install(&h, "pak05_dir.vpk");
        color(&h)
    };
    let h = Harness::new();
    open(&h, &f, &pak);
    let back = h.call("edits_load", json!({})).ok().clone();
    assert_eq!((&back["edits"], back.get("notes")), (&json!(1), None));
    shift(&h);
    assert_eq!(color(&h), shifted);
    // It is still the pak the creator opened, for saving, for installing and for the page.
    let info = h.call("game_addons", json!({})).ok().clone();
    assert_eq!((&info["opened"], &info["vpk"]), (&json!("pak05_dir.vpk"), &json!(pak)));
    h.call("set_game_vpk", json!({ "path": f.game_vpk() })).ok();
    shift(&h);
    assert_eq!(color(&h), shifted);
    mute(&h, LINE);
    install(&h, "pak05_dir.vpk");
    assert_eq!(packed_color(&pak), shifted);
    assert_eq!(backups(&pak, &original), [("pak05_dir.vpk.bak".to_string(), true)], "one copy is enough");
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
}

#[test]
fn a_save_of_another_mod_at_the_same_path_says_so() {
    let f = Files::new();
    let one = f.a_mod("one_dir.vpk");
    {
        let h = Harness::new();
        open(&h, &f, &one);
        mute(&h, LINE);
        h.call("edits_save", json!({})).ok();
    }
    let load = || {
        let h = Harness::new();
        open(&h, &f, &one);
        let state = h.call("edit_state", json!({})).ok().clone();
        (state, h.call("edits_load", json!({})).ok().clone())
    };
    let (state, back) = load();
    assert_eq!((state.get("other_mod"), back.get("notes")), (None, None));
    s2_vpk::write_vpk(&one, &[("one_dir.vpk.txt".into(), b"new".to_vec())]).unwrap();
    let (state, back) = load();
    assert_eq!((&state["unloaded_save"], &state["other_mod"]), (&json!(true), &json!(true)));
    assert_eq!(back["edits"], 1);
    assert!(back["notes"][0].as_str().unwrap().contains("not the file"), "{back}");
    assert_eq!(paths(&one).len(), 1);
}
