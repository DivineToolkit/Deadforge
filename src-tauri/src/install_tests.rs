//! Installing into the addons folder of a small made-up game: whose file is kept, and what the edits lie on then.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::command_golden::harness::Harness;
use super::creator_tests::{edit, effect, error, mute, open, paths, Files, LINE, OTHER_LINE};
use super::{held, seams};

const EFFECT: &str = "particles/hat.vpcf_c";
const MODEL: &str = "models/heroes_staging/hat/hat.vmdl_c";
const OWN: [i64; 3] = [200, 40, 0];

/// `pakNN_dir.vpk` in addons with a coloured effect and a model with cloth, and its bytes.
pub(super) fn downloaded(f: &Files, name: &str) -> (PathBuf, Vec<u8>) {
    let p = f.addons().join(name);
    s2_vpk::write_vpk(&p, &[(EFFECT.into(), effect(OWN)), (MODEL.into(), dl_model::phys_add::testdata::small_model(1))]).unwrap();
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
        assert!(error(back(no)).contains("no such backup"), "{no}");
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
    // The pack of the session before is kept too, once.
    assert_eq!(backups(&pak, &original), [("pak05_dir.vpk.bak".to_string(), true), ("pak05_dir.vpk.bak2".to_string(), false)]);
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

/// Restarts the app, opens the mod at `path` and runs `then`.
fn session<T>(f: &Files, path: &Path, then: impl FnOnce(&Harness) -> T) -> T {
    let h = Harness::new();
    open(&h, f, path);
    then(&h)
}

/// The backups of `pak05_dir.vpk` as the page gets them: name and whether the app packed it.
fn told(h: &Harness) -> Vec<(String, bool)> {
    let list = h.call("game_addons", json!({})).ok()["backups"]["pak05_dir.vpk"].clone();
    list.as_array().into_iter().flatten().map(|b| (b["name"].as_str().unwrap().to_string(), b["ours"].as_bool().unwrap())).collect()
}

fn bak(n: &str, ours: bool) -> (String, bool) {
    (format!("pak05_dir.vpk.bak{n}"), ours)
}

/// One more pack of `path` with another change in it, in a session of its own.
fn pack_again(f: &Files, path: &Path, n: usize) -> Value {
    session(f, path, |h| {
        let recolor = json!({ "mode": "pick", "color": [10 + n, 20, 200], "keepBrightness": false });
        edit(h, "vfx_apply", json!({ "paths": [EFFECT], "recolor": recolor })).ok();
        install(h, "pak05_dir.vpk")
    })
}

pub(super) fn with_effect(f: &Files, name: &str) -> PathBuf {
    let p = f.0.join("mods").join(name);
    s2_vpk::write_vpk(&p, &[(EFFECT.into(), effect(OWN))]).unwrap();
    p
}

#[test]
fn an_earlier_pack_of_ours_is_never_told_as_somebody_elses_file() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    // The pak was free.
    pack_again(&f, &mine, 1);
    pack_again(&f, &mine, 2);
    assert_eq!(session(&f, &mine, told), [bak("", true)]);
    // Another program's file is named as such, whatever its number.
    let pak = f.addons().join("pak05_dir.vpk");
    s2_vpk::write_vpk(&pak, &[("other.txt".into(), b"another program".to_vec())]).unwrap();
    pack_again(&f, &mine, 3);
    assert_eq!(session(&f, &mine, told), [bak("", true), bak("2", false)]);
    // The first copy deleted by hand changes nothing about the others.
    std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak2")).unwrap();
    pack_again(&f, &mine, 4);
    assert!(session(&f, &mine, told).iter().all(|(_, ours)| *ours));
    let paks = session(&f, &mine, |h| h.call("game_addons", json!({})).ok()["paks"].clone());
    assert_eq!(paks[0]["mine"], true, "a pack of an earlier session");
}

#[test]
fn only_the_newest_three_packs_of_ours_are_kept_and_every_other_file() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    let mine = with_effect(&f, "one_dir.vpk");
    let mut deleted = Vec::new();
    for n in 1..=7 {
        if n == 4 {
            s2_vpk::write_vpk(&pak, &[("other.txt".into(), b"another program".to_vec())]).unwrap();
        }
        let r = pack_again(&f, &mine, n);
        deleted.extend(r["dropped"].as_array().into_iter().flatten().map(|d| d.as_str().unwrap().to_string()));
    }
    assert_eq!(session(&f, &mine, told), [bak("", false), bak("4", false), bak("5", true), bak("6", true), bak("7", true)]);
    assert_eq!(deleted, ["pak05_dir.vpk.bak2", "pak05_dir.vpk.bak3"]);
    assert!(std::fs::read(f.addons().join("pak05_dir.vpk.bak")).unwrap() == theirs);
}

#[test]
fn the_pack_that_saved_changes_lie_on_is_not_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    pack_again(&f, &mine, 1);
    // Our own pack opened as a mod and changed further.
    pack_again(&f, &pak, 2);
    let base = f.addons().join("pak05_dir.vpk.bak");
    for n in 3..=8 {
        pack_again(&f, &mine, n);
    }
    assert!(base.is_file());
    assert_eq!(session(&f, &mine, told).len(), 4);
}

#[test]
fn a_mod_installed_without_changes_stays_somebody_elses() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, original) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    h.call("undo", json!({})).ok();
    // The pack is the mod as it was downloaded.
    install(&h, "pak05_dir.vpk");
    assert_eq!(packed_color(&pak), own());
    for n in 1..=6 {
        pack_again(&f, &with_effect(&f, "one_dir.vpk"), n);
    }
    let list = session(&f, &pak, told);
    assert_eq!(list[0], bak("", false));
    assert!(std::fs::read(f.addons().join("pak05_dir.vpk.bak")).unwrap() == original);
}

/// The downloaded mod with its hue moved, saved and installed.
pub(super) fn installed(f: &Files, pak: &Path) -> Vec<f64> {
    session(f, pak, |h| {
        shift(h);
        install(h, "pak05_dir.vpk");
        color(h)
    })
}

fn state(h: &Harness) -> Value {
    h.call("edit_state", json!({})).ok().clone()
}

#[test]
fn an_installed_pack_says_that_it_holds_the_saved_changes() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    assert_eq!(session(&f, &pak, |h| state(h).get("own_pack").cloned()), None);
    let shifted = installed(&f, &pak);
    let h = Harness::new();
    open(&h, &f, &pak);
    let s = state(&h);
    let (has_saved, base, newer) = (&s["own_pack"]["has_saved"], &s["own_pack"]["base"], &s["own_pack"]["newer"]);
    assert_eq!((has_saved, base, newer), (&json!(true), &json!(true), &json!(false)));
    assert!(s["own_pack"]["at"].as_u64().is_some());
    // Going on with them: the exact path, nothing twice.
    h.call("edits_load", json!({})).ok();
    assert_eq!(state(&h).get("own_pack"), None);
    shift(&h);
    assert_eq!(color(&h), shifted);
    // More saved, but not installed.
    mute(&h, LINE);
    h.call("edits_save", json!({})).ok();
    assert_eq!(session(&f, &pak, state)["own_pack"]["newer"], true);
}

#[test]
fn starting_from_the_pack_as_it_is_keeps_the_saved_changes_on_disk() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let shifted = installed(&f, &pak);
    let pack = std::fs::read(&pak).unwrap();
    {
        let h = Harness::new();
        open(&h, &f, &pak);
        assert_eq!(h.call("edits_start_here", json!({})).ok()["start_here"], true);
        // Installed as it is: the saved changes still find their way back.
        h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })).ok();
    }
    assert_eq!(session(&f, &pak, state)["own_pack"]["base"], true);
    let h = Harness::new();
    open(&h, &f, &pak);
    h.call("edits_start_here", json!({})).ok();
    shift(&h);
    let twice = color(&h);
    assert_ne!(twice, shifted, "it adds to what is in the file");
    let saved = h.call("edits_save", json!({})).ok().clone();
    let aside = PathBuf::from(saved["set_aside"].as_str().unwrap());
    assert!(aside.join("manifest.json").is_file());
    assert_eq!((saved["dirty"].as_bool(), saved.get("unloaded_save")), (Some(false), None));
    h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })).ok();
    assert!(backups(&pak, &pack).contains(&("pak05_dir.vpk.bak2".to_string(), true)));
    // The next session goes on from that pack.
    let h = Harness::new();
    open(&h, &f, &pak);
    h.call("edits_load", json!({})).ok();
    assert_eq!(color(&h), twice);
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), shifted);
}

#[test]
fn a_pack_with_no_copy_of_the_mod_under_it_says_so() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak")).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    let s = state(&h);
    assert_eq!((&s["own_pack"]["has_saved"], &s["own_pack"]["base"], s.get("other_mod")), (&json!(true), &json!(false), None));
    let back = h.call("edits_load", json!({})).ok().clone();
    assert!(back["notes"][0].as_str().unwrap().contains("no whole copy"), "{back}");
}

#[test]
fn our_pack_of_another_mod_says_where_it_came_from() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    pack_again(&f, &mine, 1);
    let s = session(&f, &f.addons().join("pak05_dir.vpk"), state);
    assert_eq!((&s["own_pack"]["from"], &s["own_pack"]["has_saved"]), (&json!(mine), &json!(false)));
}

/// A mod in two files: `name` holds only the list, `pak05_000.vpk` the bytes.
pub(super) fn in_parts(f: &Files, name: &str) -> PathBuf {
    let data = effect(OWN);
    let mut tree = b"vpcf_c\0particles\0hat\0".to_vec();
    tree.extend(crc32fast::hash(&data).to_le_bytes());
    tree.extend([0, 0, 0, 0]);
    tree.extend(0u32.to_le_bytes());
    tree.extend((data.len() as u32).to_le_bytes());
    tree.extend([0xff, 0xff, 0, 0, 0]);
    let mut dir = [0x55aa_1234u32, 1, tree.len() as u32].map(u32::to_le_bytes).concat();
    dir.extend(tree);
    let p = f.addons().join(name);
    std::fs::write(p.with_file_name(name.replace("_dir", "_000")), data).unwrap();
    std::fs::write(&p, dir).unwrap();
    p
}

#[test]
fn a_model_built_from_other_game_files_is_not_shown_again() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    let state = h.state();
    let none = json!({ "vertices": 0, "triangles": 0, "bones": 0, "materials": 0, "clips": 0 });
    let summary = serde_json::from_value(json!({ "stats": none, "clips": [], "materials": [], "constraints": [] })).unwrap();
    let built = super::Prepared { path: MODEL.into(), session: Default::default(), summary, glb: vec![] };
    state.previews.once(MODEL, || Ok(built.into())).unwrap();
    assert!(state.previews.get(MODEL).is_some());
    h.call("set_game_vpk", json!({ "path": null })).ok();
    assert!(state.previews.get(MODEL).is_none());
}

#[test]
fn a_mod_in_several_files_is_told_as_it_is() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    let shifted = color(&h);
    install(&h, "pak05_dir.vpk");
    // Reading the copy by its new name would lose the mod's files.
    assert!(error(h.call("set_game_vpk", json!({ "path": f.game_vpk() }))).contains("several files"));
    assert_eq!(color(&h), shifted);
    let s = session(&f, &pak, state);
    assert_eq!((&s["own_pack"]["has_saved"], &s["own_pack"]["base"], s.get("other_mod")), (&json!(true), &json!(false), None));
    // Its files still lie beside it, so it can be put back.
    h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
    assert_eq!(packed_color(&pak), own());
}

#[test]
fn putting_another_file_back_says_that_the_changes_lie_on_it_now() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    pack_again(&f, &with_effect(&f, "one_dir.vpk"), 1);
    pack_again(&f, &with_effect(&f, "one_dir.vpk"), 2);
    let h = Harness::new();
    open(&h, &f, &pak);
    let back = |n: &str| h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": format!("pak05_dir.vpk.bak{n}") })).ok().clone();
    assert_eq!(back("").get("moved"), None, "there are no changes");
    mute(&h, LINE);
    install(&h, "pak05_dir.vpk");
    let list = h.call("game_addons", json!({})).ok()["backups"]["pak05_dir.vpk"].clone();
    assert_eq!((&list[0]["base"], list[1].get("base")), (&json!(true), None));
    assert_eq!(back("").get("moved"), None, "the mod they were made on");
    let moved = back("2");
    assert_eq!((&moved["moved"], &moved["ours"]), (&json!(true), &json!(true)));
}

#[test]
fn a_copy_deleted_before_the_second_try_is_made_again() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, original) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    // What an install does before it writes the pack; here none is written.
    let keep = || super::keep_backup(&h.state(), &pak, false).unwrap().unwrap();
    std::fs::remove_file(keep()).unwrap();
    assert_eq!(keep(), keep());
    assert_eq!(backups(&pak, &original), [("pak05_dir.vpk.bak".to_string(), true)]);
}

#[test]
#[should_panic(expected = "the game's own")]
fn no_test_installs_into_a_real_game() {
    let f = Files::new();
    let exe = f.0.join("game").join("bin").join("win64").join(&dl_data::newest().paths.install.exe);
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(exe, b"").unwrap();
    seams::not_the_games(&f.addons());
}

fn pack_now(h: &Harness) -> Value {
    h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })).ok().clone()
}

/// The next session goes on with the saved changes: the same change does nothing, and Revert gives the mod's own colours.
fn goes_on_from(f: &Files, pak: &Path, once: &[f64], own: [i64; 3]) {
    let h = Harness::new();
    open(&h, f, pak);
    assert_eq!((&state(&h)["own_pack"]["has_saved"], &state(&h)["own_pack"]["base"]), (&json!(true), &json!(true)));
    h.call("edits_load", json!({})).ok();
    shift(&h);
    assert_eq!(color(&h), once, "shifted twice");
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own.map(|c| c as f64));
}

#[test]
fn a_save_restored_on_an_updated_mod_goes_on_from_that_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        h.call("edits_save", json!({})).ok();
    });
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect(OWN)), ("new.txt".into(), b"v2".to_vec())]).unwrap();
    let once = session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        assert_eq!(state(h)["dirty"], false);
        pack_now(h);
        color(h)
    });
    goes_on_from(&f, &pak, &once, OWN);
}

#[test]
fn a_mod_built_again_under_its_edits_is_what_they_go_on_from() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let built = [90, 10, 200];
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = session(&f, &pak, |h| {
        shift(h);
        let mut watch = super::Watch::default();
        watch.look(&h.state());
        install(h, "pak05_dir.vpk");
        watch.look(&h.state());
        s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect(built)), ("new.txt".into(), b"v2".to_vec())]).unwrap();
        assert!((0..3).any(|_| watch.look(&h.state()).is_some()));
        assert_eq!(state(h)["dirty"], false);
        pack_now(h);
        color(h)
    });
    let h = Harness::new();
    open(&h, &f, &pak);
    assert_eq!((&state(&h)["own_pack"]["has_saved"], &state(&h)["own_pack"]["base"]), (&json!(true), &json!(true)));
    h.call("edits_load", json!({})).ok();
    assert_eq!(color(&h), once);
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), built.map(|c| c as f64), "they lie on the older build");
}

#[test]
fn a_file_put_back_under_the_edits_is_what_they_go_on_from() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let other = [90, 10, 200];
    s2_vpk::write_vpk(f.addons().join("pak05_dir.vpk.bak"), &[(EFFECT.into(), effect(other))]).unwrap();
    session(&f, &pak, |h| {
        shift(h);
        install(h, "pak05_dir.vpk");
        h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
        assert_eq!(state(h)["dirty"], false);
        pack_now(h);
    });
    let h = Harness::new();
    open(&h, &f, &pak);
    assert_eq!(state(&h)["own_pack"]["base"], true);
    h.call("edits_load", json!({})).ok();
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), other.map(|c| c as f64));
}

#[test]
fn undoing_keep_editing_and_installing_keeps_the_pack_with_the_change() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let shifted = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        h.call("undo", json!({})).ok();
        assert_eq!(color(h), own());
        h.call("edits_save", json!({})).ok();
        pack_now(h);
    });
    assert_eq!(packed_color(&pak), own());
    assert!(super::backups::of(&pak).iter().any(|p| packed_color(p) == shifted), "the change is nowhere");
}

#[test]
fn saving_no_changes_sets_the_saved_ones_aside() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let aside = session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        h.call("undo", json!({})).ok();
        let saved = h.call("edits_save", json!({})).ok().clone();
        assert_eq!(h.call("edits_save", json!({})).ok().get("set_aside"), None, "nothing to set aside twice");
        PathBuf::from(saved["set_aside"].as_str().unwrap())
    });
    assert!(aside.join("manifest.json").is_file());
    // The pack that is still there is known for what it is.
    let s = session(&f, &pak, state);
    let own = &s["own_pack"];
    assert_eq!((&own["has_saved"], &own["emptied"], &own["base"]), (&json!(false), &json!(true), &json!(true)));
    assert_eq!(s.get("unloaded_save"), None, "a save with nothing in it asks for nothing");
}

#[test]
fn a_save_made_while_the_mod_is_turned_off_is_found_again() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("moved_dir.vpk");
    session(&f, &pak, |h| {
        std::fs::rename(&pak, &off).unwrap();
        shift(h);
        h.call("edits_save", json!({})).ok();
    });
    std::fs::rename(&off, &pak).unwrap();
    assert_eq!(session(&f, &pak, state)["saved"], true);
}

pub(super) fn toggle(h: &Harness, f: &Files, id: &str, enable: bool) -> String {
    h.call("library_toggle", json!({ "dir": f.addons(), "id": id, "enable": enable })).ok()["id"].as_str().unwrap().to_string()
}

#[test]
fn a_save_goes_along_when_a_mod_is_turned_off_and_on() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    let h = Harness::new();
    assert_eq!(toggle(&h, &f, "pak05_dir.vpk", false), "_disabled/pak05_dir.vpk");
    goes_on_from(&f, &f.addons().join("_disabled").join("pak05_dir.vpk"), &once, OWN);
    // Its number is taken now, by a mod with a save of its own.
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
    session(&f, &pak, |h| {
        mute(h, LINE);
        h.call("edits_save", json!({ "replace": true })).ok();
    });
    let name = toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    assert_ne!(name, "pak05_dir.vpk");
    goes_on_from(&f, &f.addons().join(&name), &once, OWN);
    assert_eq!(session(&f, &pak, state).get("other_mod"), None);
}

#[test]
fn what_was_saved_while_a_mod_was_off_wins_when_it_is_on_again() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        h.call("edits_save", json!({})).ok();
        toggle(h, &f, "pak05_dir.vpk", false);
        mute(h, LINE);
        h.call("edits_save", json!({ "replace": true })).ok();
        toggle(h, &f, "_disabled/pak05_dir.vpk", true);
    });
    let edits = session(&f, &pak, |h| h.call("edits_load", json!({})).ok()["edits"].clone());
    assert_eq!(edits, 2);
}

#[test]
fn a_pack_whose_notes_were_lost_is_known_by_the_changes_in_it() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    std::fs::remove_file(crate::extra::save_dir_for(&pak).join("installed.json")).unwrap();
    std::fs::remove_file(f.addons().join("test-saves").join("packs.json")).unwrap();
    goes_on_from(&f, &pak, &once, OWN);
}

#[test]
fn a_pack_that_never_arrived_leaves_the_notes_of_the_one_that_is_there() {
    use std::os::windows::fs::OpenOptionsExt;
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    let h = Harness::new();
    open(&h, &f, &pak);
    h.call("edits_load", json!({})).ok();
    mute(&h, LINE);
    h.call("edits_save", json!({})).ok();
    {
        // Read by another program that lets nobody replace it.
        let _busy = std::fs::OpenOptions::new().read(true).share_mode(1).open(&pak).unwrap();
        error(h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })));
    }
    assert_eq!(packed_color(&pak), once);
    let packs: Value = serde_json::from_slice(&std::fs::read(f.addons().join("test-saves").join("packs.json")).unwrap()).unwrap();
    assert_eq!(packs["packs"].as_object().unwrap().len(), 2, "noted before the pack is there");
    let s = session(&f, &pak, state);
    assert_eq!((&s["own_pack"]["has_saved"], &s["own_pack"]["newer"]), (&json!(true), &json!(true)));
    goes_on_from(&f, &pak, &once, OWN);
}

#[test]
fn an_earlier_pack_put_back_is_still_known_after_a_restart() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        mute(h, LINE);
        install(h, "pak05_dir.vpk");
        h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak2" })).ok();
    });
    assert_eq!(packed_color(&pak), once);
    goes_on_from(&f, &pak, &once, OWN);
}

#[test]
fn a_copy_the_creator_made_by_hand_is_never_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    pack_again(&f, &mine, 1);
    let by_hand = f.addons().join("pak05_dir.vpk.bak");
    std::fs::copy(&pak, &by_hand).unwrap();
    for n in 2..=7 {
        pack_again(&f, &mine, n);
    }
    assert!(by_hand.is_file());
    // Beside it the newest three of those the app kept.
    assert_eq!(session(&f, &mine, told), [bak("", true), bak("4", true), bak("5", true), bak("6", true)]);
}

#[test]
fn a_damaged_record_is_kept_and_deletes_nothing() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    for n in 1..=4 {
        pack_again(&f, &mine, n);
    }
    let record = f.addons().join("test-saves").join("packs.json");
    std::fs::write(&record, b"{ \"packs\": {").unwrap();
    for n in 5..=9 {
        pack_again(&f, &mine, n);
    }
    assert_eq!(std::fs::read(record.with_extension("json.damaged")).unwrap(), b"{ \"packs\": {");
    let ours = session(&f, &mine, told).into_iter().map(|(_, o)| o).collect::<Vec<_>>();
    assert_eq!(ours, [false, false, false, false, true, true, true]);
}

/// Each backup of `pak05_dir.vpk` with what the page may say of one that is not ours.
fn said(h: &Harness) -> Vec<(bool, Option<String>)> {
    let list = h.call("game_addons", json!({})).ok()["backups"]["pak05_dir.vpk"].clone();
    list.as_array().into_iter().flatten().map(|b| (b["ours"] == true, b["from"].as_str().map(Into::into))).collect()
}

fn lost(h: &Harness) -> Value {
    h.call("game_addons", json!({})).ok().get("lost").cloned().unwrap_or(json!([]))
}

#[test]
fn only_a_recorded_first_file_is_from_before_deadforge() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let mine = with_effect(&f, "one_dir.vpk");
    // An older version of the app wrote no record: these two may be packs of its own.
    std::fs::copy(&pak, f.addons().join("pak05_dir.vpk.bak")).unwrap();
    s2_vpk::write_vpk(&pak, &[("other.txt".into(), b"who knows".to_vec())]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    pack_again(&f, &mine, 1);
    pack_again(&f, &mine, 2);
    let earlier = || (false, Some("earlier".to_string()));
    assert_eq!(session(&f, &mine, said), [earlier(), earlier(), (true, None)]);
    // What comes now is another program's.
    s2_vpk::write_vpk(&pak, &[("other.txt".into(), b"another program".to_vec())]).unwrap();
    pack_again(&f, &mine, 3);
    assert_eq!(session(&f, &mine, said)[3], (false, None));
    std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak")).unwrap();
    assert_eq!(session(&f, &mine, lost), json!([]), "it proves nothing about that file");
}

#[test]
fn the_first_file_is_known_when_no_deadforge_ran_before() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let mine = with_effect(&f, "one_dir.vpk");
    super::backups::begin(&pak, true);
    pack_again(&f, &mine, 1);
    pack_again(&f, &mine, 2);
    assert_eq!(session(&f, &mine, said), [(false, Some("before".to_string())), (true, None)]);
    assert_eq!(session(&f, &mine, lost), json!([]));
    // A second start changes nothing about it.
    super::backups::begin(&pak, false);
    std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak")).unwrap();
    assert_eq!(session(&f, &mine, lost), json!(["pak05_dir.vpk"]));
}

#[test]
fn no_file_is_missed_where_the_pak_was_free() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    super::backups::begin(&f.addons().join("pak05_dir.vpk"), true);
    for n in 1..=3 {
        pack_again(&f, &mine, n);
    }
    assert_eq!(session(&f, &mine, said), [(true, None), (true, None)]);
    assert_eq!(session(&f, &mine, lost), json!([]));
}

#[test]
fn a_mod_with_parts_missing_is_not_put_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        install(h, "pak05_dir.vpk");
    });
    let pack = std::fs::read(&pak).unwrap();
    let part = f.addons().join("pak05_000.vpk");
    let whole = std::fs::read(&part).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    let back = || h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" }));
    // Gone, cut short, and the part of another mod.
    for bytes in [None, Some(whole[1..].to_vec()), Some(vec![7; whole.len()])] {
        std::fs::remove_file(&part).ok();
        if let Some(b) = bytes {
            std::fs::write(&part, b).unwrap();
        }
        assert!(error(back()).contains("pak05_000.vpk"));
        assert!(std::fs::read(&pak).unwrap() == pack, "nothing is changed");
        assert_eq!(state(&h)["own_pack"].get("parts"), None);
    }
    std::fs::write(&part, &whole).unwrap();
    back().ok();
    assert_eq!(packed_color(&pak), own());
}

#[test]
fn changes_on_a_mod_in_several_files_go_on_once_it_is_put_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    let h = Harness::new();
    open(&h, &f, &pak);
    let s = state(&h);
    assert_eq!((&s["own_pack"]["base"], &s["own_pack"]["parts"]), (&json!(false), &json!(true)));
    h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
    let s = state(&h);
    assert_eq!((&s["unloaded_save"], s.get("own_pack"), s.get("other_mod")), (&json!(true), None, None));
    assert_eq!(h.call("edits_load", json!({})).ok().get("notes"), None);
    shift(&h);
    assert_eq!(color(&h), once);
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
}

#[test]
fn copies_cut_short_by_a_crash_are_cleaned_up() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let at = |n: &str| f.addons().join(n);
    let names = ["pak07_dir.vpk.4242.copying", "pak07_dir.vpk.mine.copying", "notes.4242.copying", "pak07_dir.vpk.bak"];
    let packs = ["pak07.writing_dir.vpk", "pak07_dir.vpk.bak2", "mine.writing_dir.vpk", "notes.bak2"];
    let names = [names, packs].concat();
    for n in &names {
        std::fs::write(at(n), if n.ends_with("bak2") { "" } else { "half a co" }).unwrap();
    }
    let left = || names.iter().map(|n| at(n).is_file()).collect::<Vec<_>>();
    super::backups::keep(&pak).unwrap();
    assert_eq!(left(), [true; 8], "one may still be made");
    let later = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 + 2 * 3_600_000;
    *held(&seams::NOW) = Some(later);
    super::backups::keep(&pak).unwrap();
    *held(&seams::NOW) = None;
    assert_eq!(left(), [false, true, true, true, false, false, true, true]);
}

/// The saves set aside for the open mod: name and number of changes.
fn asides(h: &Harness) -> Vec<(String, u64)> {
    let list = h.call("game_addons", json!({})).ok().get("asides").cloned().unwrap_or(json!([]));
    list.as_array().unwrap().iter().map(|a| (a["name"].as_str().unwrap().to_string(), a["edits"].as_u64().unwrap())).collect()
}

fn bring_back(h: &Harness, name: &str) {
    h.call("aside_bring_back", json!({ "name": name })).ok();
    h.call("edits_load", json!({})).ok();
}

/// The pack opened as it is, with one muted line saved on it: the recolour in it was set aside.
fn started_from_the_pack(h: &Harness) {
    h.call("edits_start_here", json!({})).ok();
    mute(h, LINE);
    h.call("edits_save", json!({})).ok();
}

#[test]
fn a_save_set_aside_can_be_brought_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    let h = Harness::new();
    open(&h, &f, &pak);
    assert_eq!(asides(&h), []);
    started_from_the_pack(&h);
    let first = asides(&h);
    assert_eq!(first.len(), 1);
    // It goes on the mod it was made on, and the other save is set aside.
    bring_back(&h, &first[0].0);
    let revert = || edit(&h, "vfx_revert", json!({ "paths": null })).ok().clone();
    assert_eq!((color(&h), state(&h)["dirty"].clone()), (once.clone(), json!(false)));
    let second = asides(&h);
    assert_eq!(second.iter().map(|a| a.1).collect::<Vec<_>>(), [1]);
    assert_ne!(first[0].0, second[0].0);
    revert();
    assert_eq!(color(&h), own());
    // Work that is not saved is not lost.
    assert!(error(h.call("aside_bring_back", json!({ "name": second[0].0 }))).contains("Save your changes first"));
    h.call("undo", json!({})).ok();
    h.call("edits_save", json!({})).ok();
    // And that one on the pack it was made on, which is the opened file.
    bring_back(&h, &second[0].0);
    assert_eq!((color(&h), state(&h)["edits"].clone()), (once, json!(1)));
}

#[test]
fn a_save_brought_back_after_more_packs_goes_on_the_file_it_was_made_on() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_start_here", json!({})).ok();
        shift(h);
        h.call("edits_save", json!({})).ok();
        pack_now(h);
    });
    let twice = packed_color(&pak);
    assert_ne!(twice, once);
    let h = Harness::new();
    open(&h, &f, &pak);
    let aside = asides(&h)[0].0.clone();
    h.call("aside_bring_back", json!({ "name": aside })).ok();
    let s = state(&h);
    assert_eq!((&s["own_pack"]["has_saved"], &s["own_pack"]["base"]), (&json!(false), &json!(true)));
    h.call("edits_load", json!({})).ok();
    shift(&h);
    assert_eq!(color(&h), once, "shifted twice");
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
    // The other one still knows the pack it was made on.
    h.call("edits_save", json!({})).ok();
    let other = asides(&h).into_iter().find(|a| a.0 != aside).unwrap().0;
    bring_back(&h, &other);
    assert_eq!(color(&h), twice);
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), once);
}

#[test]
fn a_damaged_save_is_not_brought_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let h = Harness::new();
    open(&h, &f, &pak);
    started_from_the_pack(&h);
    let (name, _) = asides(&h)[0].clone();
    let dir = crate::extra::save_dir_for(&pak);
    std::fs::remove_dir_all(dir.with_file_name(&name).join("blobs")).unwrap();
    let back = |n: &str| error(h.call("aside_bring_back", json!({ "name": n })));
    assert!(back(&name).contains("blobs"));
    assert!(back("../saves").contains("no such"));
    assert_eq!(asides(&h).len(), 1);
    assert_eq!(state(&h)["saved"], true);
}

#[test]
fn the_pack_that_a_save_set_aside_was_made_on_is_not_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_start_here", json!({})).ok();
        shift(h);
        h.call("edits_save", json!({})).ok();
        bring_back(h, &asides(h)[0].0);
    });
    for n in 1..=6 {
        pack_again(&f, &with_effect(&f, "one_dir.vpk"), n);
    }
    let left = super::backups::of(&pak);
    assert!(left.iter().any(|p| packed_color(p) == once) && left.len() < 7, "{left:?}");
}

fn save(h: &Harness) -> Value {
    h.call("edits_save", json!({ "replace": false })).ok().clone()
}

fn edits_after_load(h: &Harness) -> Value {
    h.call("edits_load", json!({})).ok()["edits"].clone()
}

/// What is in every save for the mod at `pak`, the current one first: (effects, lines).
fn in_the_saves(pak: &Path) -> Vec<(usize, usize)> {
    let dir = crate::extra::save_dir_for(pak);
    let all = std::iter::once(dir.clone()).chain(super::saves::asides(&dir));
    all.map(|d| super::saves::read(&d).unwrap()).map(|e| (e.vfx_edits.len(), e.voice_edits.len())).collect()
}

/// `pak05` turned off, its number taken by another mod, and turned on again: where it is then.
fn renumbered(h: &Harness, f: &Files) -> PathBuf {
    toggle(h, f, "pak05_dir.vpk", false);
    s2_vpk::write_vpk(f.addons().join("pak05_dir.vpk"), &[("x.txt".into(), b"other".to_vec())]).unwrap();
    f.addons().join(toggle(h, f, "_disabled/pak05_dir.vpk", true))
}

#[test]
fn undoing_a_restore_and_saving_keeps_what_was_saved() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    let h = Harness::new();
    open(&h, &f, &pak);
    mute(&h, LINE); // not saved
    h.call("edits_load", json!({})).ok(); // "Undo brings those back"
    h.call("undo", json!({})).ok();
    let saved = save(&h);
    assert!(saved["set_aside"].is_string());
    assert_eq!(in_the_saves(&pak), [(0, 1), (1, 0)]);
    // Redone and saved: now the other one would be written over.
    h.call("redo", json!({})).ok();
    save(&h);
    assert_eq!(in_the_saves(&pak), [(1, 0), (1, 0), (0, 1)]);
    // Saving the same work again sets nothing aside.
    mute(&h, LINE);
    assert_eq!(save(&h).get("set_aside"), None);
}

#[test]
fn undoing_a_bring_back_and_saving_keeps_what_was_brought_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    let h = Harness::new();
    open(&h, &f, &pak);
    h.call("edits_start_here", json!({})).ok(); // Esc, then "Keep both"
    mute(&h, LINE);
    save(&h);
    let a = asides(&h);
    bring_back(&h, &a[0].0);
    assert_ne!(color(&h), own());
    h.call("undo", json!({})).ok();
    save(&h);
    let has = in_the_saves(&pak);
    assert!(has.iter().any(|x| x.0 > 0), "the recolour is in no save");
}

#[test]
fn what_was_saved_while_an_installed_mod_was_off_wins() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        install(h, "pak05_dir.vpk");
        toggle(h, &f, "pak05_dir.vpk", false);
        mute(h, LINE);
        save(h);
        toggle(h, &f, "_disabled/pak05_dir.vpk", true);
    });
    let n = session(&f, &pak, edits_after_load);
    assert_eq!(n, 2, "the newer save was set aside");
}

#[test]
fn what_was_saved_while_a_mod_was_off_is_found_where_it_is() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
        toggle(h, &f, "pak05_dir.vpk", false);
        mute(h, LINE);
        save(h);
    });
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let n = session(&f, &off, edits_after_load);
    assert_eq!(n, 2, "the newer save is not found, and nothing says so");
}

#[test]
fn what_was_saved_after_a_mod_was_turned_on_is_found() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    toggle(&h, &f, "pak05_dir.vpk", false);
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    session(&f, &off, |h| {
        toggle(h, &f, "_disabled/pak05_dir.vpk", true);
        shift(h);
        save(h);
    });
    let s = session(&f, &pak, state);
    assert_eq!(s["saved"], true);
}

#[test]
fn the_open_mod_is_followed_to_its_new_number() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    let h = Harness::new();
    open(&h, &f, &pak);
    h.call("edits_load", json!({})).ok();
    mute(&h, LINE); // not saved
    let new = renumbered(&h, &f);
    assert_ne!(new, pak);
    let info = h.call("game_addons", json!({})).ok().clone();
    assert_eq!((&info["vpk"], &info["opened"]), (&json!(new), &json!(new.file_name().unwrap().to_str())));
    assert_eq!((&state(&h)["edits"], &state(&h)["dirty"]), (&json!(2), &json!(true)));
    save(&h);
    h.call("test_in_game", json!({ "name": new.file_name().unwrap().to_str(), "launch": false })).ok();
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
    goes_on_from(&f, &new, &once, OWN);
}

#[test]
fn a_mod_in_several_files_is_read_where_it_is_now() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    toggle(&h, &f, "pak05_dir.vpk", false);
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    // Its files are read by the name it was opened with: moved, they would be lost to it.
    let no = h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false }));
    assert!(error(no).contains("Open it again"));
    assert!(pak.is_file() && f.addons().join("pak05_000.vpk").is_file());
}

/// Two windows: one turns the mod off and on, the other has it open and saves meanwhile.
#[test]
fn a_newer_save_made_on_the_mod_under_the_pack_wins_and_knows_the_pack() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let other = Harness::new();
    session(&f, &pak, |h| {
        shift(h);
        install(h, "pak05_dir.vpk");
        toggle(&other, &f, "pak05_dir.vpk", false);
        std::thread::sleep(std::time::Duration::from_millis(30));
        let recolor = json!({ "mode": "pick", "color": [1, 20, 200], "keepBrightness": false });
        edit(h, "vfx_apply", json!({ "paths": [EFFECT], "recolor": recolor })).ok();
        mute(h, LINE);
        save(h);
        toggle(&other, &f, "_disabled/pak05_dir.vpk", true);
    });
    let (s, n) = session(&f, &pak, |h| (state(h), edits_after_load(h)));
    assert_eq!(n, 2, "the newer save was set aside");
    let own = &s["own_pack"];
    assert_eq!((&own["has_saved"], &own["newer"], &own["base"]), (&json!(true), &json!(true), &json!(true)));
}

#[test]
fn the_pack_that_the_current_save_was_made_on_is_not_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_start_here", json!({})).ok();
        mute(h, LINE);
        save(h);
    });
    for n in 1..=5 {
        pack_again(&f, &with_effect(&f, "one_dir.vpk"), n);
    }
    let left = super::backups::of(&pak);
    assert!(left.iter().any(|p| packed_color(p) == once), "the pack the saved changes were made on was deleted");
}

#[test]
fn a_pack_of_this_session_that_changes_were_saved_on_is_kept() {
    let _alone = held(&seams::ALONE);
    for put_back in [false, true] {
        let f = Files::new();
        let (pak, _) = downloaded(&f, "pak05_dir.vpk");
        let h = Harness::new();
        open(&h, &f, &pak);
        shift(&h);
        let once = color(&h);
        install(&h, "pak05_dir.vpk");
        open(&h, &f, &pak);
        h.call("edits_start_here", json!({})).ok();
        mute(&h, LINE);
        save(&h);
        if put_back {
            h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
        } else {
            open(&h, &f, &with_effect(&f, "one_dir.vpk"));
            pack_now(&h);
        }
        let left = super::backups::of(&pak);
        assert!(left.iter().any(|p| packed_color(p) == once), "put back: {put_back}");
    }
}

#[test]
fn an_earlier_pack_put_back_and_installed_again_applies_nothing_twice() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        mute(h, LINE);
        install(h, "pak05_dir.vpk");
        h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak2" })).ok();
        pack_now(h);
    });
    goes_on_from(&f, &pak, &once, OWN);
}

#[test]
fn our_pack_with_something_added_by_another_program_is_not_ours() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let v = s2_vpk::VpkArchive::open(&pak).unwrap();
    let mut files: Vec<(String, Vec<u8>)> = v.entries().iter().map(|e| (e.path().to_string(), v.read(e).unwrap())).collect();
    drop(v);
    files.push(("scripts/new_work.txt".into(), b"made elsewhere".to_vec()));
    s2_vpk::write_vpk(&pak, &files).unwrap();
    let theirs = std::fs::read(&pak).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    let s = state(&h);
    assert_eq!((s.get("own_pack"), &s["other_mod"]), (None, &json!(true)));
    h.call("edits_load", json!({})).ok();
    pack_now(&h);
    assert!(paths(&pak).iter().any(|p| p.contains("new_work")), "the other program's work is out of the pak, and nothing said so");
    assert!(backups(&pak, &theirs).iter().any(|b| b.1), "their file is kept");
}

#[test]
fn work_saved_after_a_pack_without_notes_is_told_as_newer() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        mute(h, LINE);
        save(h);
    });
    std::fs::remove_file(crate::extra::save_dir_for(&pak).join("installed.json")).unwrap();
    let own = session(&f, &pak, state)["own_pack"].clone();
    assert_eq!((&own["has_saved"], &own["newer"]), (&json!(true), &json!(true)));
}

#[test]
fn a_part_of_another_mod_is_not_written_over() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    in_parts(&f, "pak05_dir.vpk");
    let h = Harness::new();
    toggle(&h, &f, "pak05_dir.vpk", false);
    // pak05 is another mod in several files; our pack over it was deleted, its backup and its part are there.
    let theirs = f.addons().join("pak05_000.vpk");
    std::fs::write(&theirs, b"the only copy of somebody's part").unwrap();
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    assert_eq!(std::fs::read(&theirs).unwrap(), b"the only copy of somebody's part");
}

#[test]
fn a_build_that_lands_while_packing_is_kept() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, original) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    save(&h);
    let built = f.addons().join("build_dir.vpk");
    let lands = |color: i64| {
        s2_vpk::write_vpk(&built, &[(EFFECT.into(), effect([color, 9, 9])), ("built.txt".into(), b"v2".to_vec())]).unwrap();
        let v2 = std::fs::read(&built).unwrap();
        let (from, to) = (built.clone(), pak.clone());
        *held(&seams::BEFORE_RENAME) = Some((pak.clone(), Box::new(move || std::fs::rename(from, to).unwrap())));
        v2
    };
    let v2 = lands(9);
    let r = pack_now(&h);
    let there: Vec<bool> = super::backups::of(&pak).iter().map(|p| std::fs::read(p).unwrap() == v2).collect();
    assert!(there.contains(&true), "the build is gone");
    assert!(std::fs::read(r["late"].as_str().unwrap()).unwrap() == v2, "it is told where");
    assert!(backups(&pak, &original).iter().any(|b| b.1));
    assert_eq!(pack_now(&h).get("late"), None);
    // The same while a backup is put back.
    let v3 = lands(10);
    let r = h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok().clone();
    assert!(std::fs::read(r["kept"].as_str().unwrap()).unwrap() == v3);
    assert!(std::fs::read(&pak).unwrap() == original);
}

#[test]
fn a_save_brought_back_after_another_number_finds_its_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_start_here", json!({})).ok();
        shift(h);
        save(h);
        pack_now(h);
    });
    let h = Harness::new();
    let new = renumbered(&h, &f);
    open(&h, &f, &new);
    let a = asides(&h);
    h.call("aside_bring_back", json!({ "name": a[0].0 })).ok();
    let l = h.call("edits_load", json!({})).ok().clone();
    assert_eq!(l.get("notes"), None, "the mod it was made on is still in the backups");
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
}

#[test]
fn a_save_brought_back_learns_of_the_packs_from_the_other_save() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    // The recolour was never installed, so only the other save knows a pack.
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    session(&f, &pak, |h| {
        started_from_the_pack(h);
        pack_now(h);
    });
    let h = Harness::new();
    let new = renumbered(&h, &f);
    open(&h, &f, &new);
    let name = asides(&h)[0].0.clone();
    h.call("aside_bring_back", json!({ "name": name })).ok();
    let l = h.call("edits_load", json!({})).ok().clone();
    assert_eq!((&l["edits"], l.get("notes")), (&json!(1), None));
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), own());
}

#[test]
fn a_save_set_aside_before_a_crash_comes_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    super::saves::set_aside(&crate::extra::save_dir_for(&pak)).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    bring_back(&h, &asides(&h)[0].0);
    shift(&h);
    assert_eq!(color(&h), once);
}

#[test]
fn a_save_with_nothing_in_it_is_not_told_as_saved_changes() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        h.call("undo", json!({})).ok();
        save(h);
    });
    let (s, n) = session(&f, &pak, |h| (state(h), edits_after_load(h)));
    assert!(!(s["own_pack"]["has_saved"] == true && n == 0), "'contains your saved changes', and there are none");
}

#[test]
fn a_mod_in_several_files_with_another_number_says_how_to_put_it_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let h = Harness::new();
    let new = renumbered(&h, &f);
    let name = new.file_name().unwrap().to_str().unwrap().to_string();
    open(&h, &f, &new);
    assert_eq!(state(&h)["own_pack"]["parts"], true);
    let e = error(h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })));
    assert!(e.contains(&format!("Rename pak05_dir.vpk.bak to {name}.bak")), "{e}");
    // What it says works.
    std::fs::rename(f.addons().join("pak05_dir.vpk.bak"), f.addons().join(format!("{name}.bak"))).unwrap();
    h.call("backup_restore", json!({ "pak": name, "backup": format!("{name}.bak") })).ok();
    assert_eq!(packed_color(&new), own());
}

#[test]
fn a_first_file_that_is_back_in_its_place_is_not_called_lost() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let mine = with_effect(&f, "one_dir.vpk");
    super::backups::begin(&pak, true);
    pack_again(&f, &mine, 1);
    pack_again(&f, &mine, 2);
    session(&f, &mine, |h| {
        h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
        std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak")).unwrap();
        assert_eq!(lost(h), json!([]));
    });
}

pub(super) fn files_in(d: &Path) -> Vec<String> {
    let files = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().is_file());
    let mut v: Vec<String> = files.map(|e| e.file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

/// The mods the Library tells as torn: which, what it says, and whether they can be put together.
pub(super) fn torn_mods(f: &Files) -> Vec<(String, String, bool)> {
    let paks = library(f)["paks"].as_array().unwrap().clone();
    let torn = paks.iter().filter_map(|p| Some((p["id"].as_str()?.to_string(), p.get("torn")?.clone())));
    torn.map(|(id, t)| (id, t["text"].as_str().unwrap().to_string(), t["ready"].as_bool().unwrap())).collect()
}

fn put_together(f: &Files, id: &str) -> super::command_golden::harness::Reply {
    Harness::new().call("library_put_together", json!({ "dir": f.addons(), "id": id }))
}

/// Another program that has the file open.
pub(super) fn hold(p: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(1).open(p).unwrap()
}

/// `seams::STEP` is empty again when this is dropped.
pub(super) struct Steps;

impl Drop for Steps {
    fn drop(&mut self) {
        *held(&seams::STEP) = None;
    }
}

pub(super) fn at_each_step(f: impl FnMut() + Send + 'static) -> Steps {
    *held(&seams::STEP) = Some(Box::new(f));
    Steps
}

/// The files as the app leaves them when it is killed at step `at` of `then`, in a process of its own that runs only `test`.
fn killed_at(test: &str, at: usize, before: impl Fn(&Files), then: impl Fn(&Files)) -> Files {
    const HERE: &str = "killed in ";
    if std::env::var_os("DEADFORGE_KILL").is_some() {
        let f = Files::new();
        println!("\n{HERE}{}", f.0.display());
        before(&f);
        let mut left = at;
        let _steps = at_each_step(move || {
            if left == 0 {
                std::process::exit(7);
            }
            left -= 1;
        });
        then(&f);
        panic!("there is no step {at}");
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    let out = child.args(["--exact", &format!("install_tests::{test}"), "--nocapture"]).env("DEADFORGE_KILL", "1").output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(7), "{said}{}", String::from_utf8_lossy(&out.stderr));
    Files(said.lines().find_map(|l| l.strip_prefix(HERE)).unwrap().into())
}

fn is_whole(p: &Path) -> bool {
    let v = s2_vpk::VpkArchive::open(p).unwrap();
    let e = v.get(EFFECT).unwrap();
    v.read(e).is_ok_and(|b| b == effect(OWN))
}

#[test]
fn a_mod_in_several_files_is_not_torn_by_a_second_try() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled");
    let h = Harness::new();
    let lock = hold(&pak);
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains("pak05_dir.vpk"), "{e}");
    assert_eq!(files_in(&off), [""; 0], "the first try left a part there");
    drop(lock);
    let id = toggle(&h, &f, "pak05_dir.vpk", false);
    assert_eq!((id.as_str(), files_in(&off)), ("_disabled/pak05_dir.vpk", vec!["pak05_000.vpk".into(), "pak05_dir.vpk".into()]));
    let back = toggle(&h, &f, &id, true);
    let p = f.addons().join(back);
    assert!(is_whole(&p), "the mod is torn, and the second try said it worked");
}

/// Killed between the two files of the mod: the Library tells it, nothing moves until the creator says so, and then it is whole.
fn killed_between_the_files(test: &str, enable: bool) {
    let _alone = held(&seams::ALONE);
    let ids = ["pak05_dir.vpk", "_disabled/pak05_dir.vpk"];
    let before = |f: &Files| {
        in_parts(f, "pak05_dir.vpk");
        if enable {
            toggle(&Harness::new(), f, ids[0], false);
        }
    };
    let f = killed_at(test, 1, before, |f| drop(toggle(&Harness::new(), f, ids[usize::from(enable)], enable)));
    let torn = all_files(&f);
    assert_eq!((torn[0].len(), torn[1].len()), (1, 1), "{torn:?}");
    // Where the list is now, as the Library shows it.
    let id = ids[usize::from(torn[1][0] == "pak05_dir.vpk")];
    let told = torn_mods(&f);
    assert_eq!(told.len(), 1);
    assert_eq!((&told[0].0, told[0].2), (&id.to_string(), true));
    let parts = [r"addons\pak05_", r"addons\_disabled\pak05_"];
    assert!(parts.iter().all(|p| told[0].1.contains(p)), "{}", told[0].1);
    // A switch is refused with the same words.
    let h = Harness::new();
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": id, "enable": id.starts_with('_') })));
    assert!(e.contains(&told[0].1) && e.contains("Put it together"), "{e}");
    assert_eq!(all_files(&f), torn, "moved unasked");
    let said = put_together(&f, id).ok().as_str().unwrap().to_string();
    assert!(said.contains("Moved ") && parts.iter().all(|p| said.contains(p)), "{said}");
    assert!(is_whole(&f.addons().join(id)));
    assert!(torn_mods(&f).is_empty());
    let there = toggle(&h, &f, id, id.starts_with('_'));
    assert!(is_whole(&f.addons().join(&there)));
}

#[test]
fn a_mod_torn_by_a_crash_while_turned_off_is_put_together() {
    killed_between_the_files("a_mod_torn_by_a_crash_while_turned_off_is_put_together", false);
}

#[test]
fn a_mod_torn_by_a_crash_while_turned_on_is_put_together() {
    killed_between_the_files("a_mod_torn_by_a_crash_while_turned_on_is_put_together", true);
}

#[test]
fn a_part_away_from_its_list_is_found_under_any_number() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    // Torn into two numbers, as an earlier version did.
    std::fs::rename(&pak, off.join("pak01_dir.vpk")).unwrap();
    std::fs::rename(f.addons().join("pak05_000.vpk"), off.join("pak05_000.vpk")).unwrap();
    // Neither a part of another mod nor one that is only somebody's is taken for it.
    std::fs::write(f.addons().join("pak07_000.vpk"), b"somebody's part").unwrap();
    let id = "_disabled/pak01_dir.vpk";
    let lock = hold(&off.join("pak05_000.vpk"));
    let e = error(put_together(&f, id));
    assert!(e.contains("could not move pak05_000.vpk"), "{e}");
    assert_eq!(all_files(&f)[1], ["pak01_dir.vpk", "pak05_000.vpk"], "nothing moves while a part can't");
    drop(lock);
    put_together(&f, id).ok();
    assert_eq!(toggle(&Harness::new(), &f, id, true), "pak01_dir.vpk");
    assert!(is_whole(&f.addons().join("pak01_dir.vpk")));
    assert_eq!(std::fs::read(f.addons().join("pak07_000.vpk")).unwrap(), b"somebody's part");
    // A part that a mod beside it uses stays there.
    in_parts(&f, "pak05_dir.vpk");
    std::fs::remove_file(f.addons().join("pak01_000.vpk")).unwrap();
    assert!(torn_mods(&f).is_empty());
    toggle(&Harness::new(), &f, "pak01_dir.vpk", false);
    assert!(is_whole(&pak));
}

#[test]
fn the_file_saved_changes_were_made_on_stays_under_its_old_number() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    pack_again(&f, &mine, 1); // the creator's own mod
    let first = packed_color(&pak);
    session(&f, &pak, |h| {
        shift(h);
        install(h, "pak05_dir.vpk");
    });
    let h = Harness::new();
    let new = renumbered(&h, &f);
    drop(h);
    for n in 2..=7 {
        pack_again(&f, &mine, n);
    }
    let left = super::backups::of(&pak);
    let there = |p: &PathBuf| s2_vpk::VpkArchive::open(p).is_ok_and(|v| v.get(EFFECT).is_some()) && packed_color(p) == first;
    assert!(left.iter().any(there), "the file the saved changes were made on is deleted");
    assert!(left.len() < 8, "older packs still go: {left:?}");
    assert_eq!(session(&f, &new, state)["own_pack"]["base"], true);
}

#[test]
fn copies_of_the_same_save_do_not_pile_up() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    let h = Harness::new();
    open(&h, &f, &pak);
    mute(&h, LINE);
    h.call("edits_load", json!({})).ok();
    let round = || {
        h.call("undo", json!({})).ok();
        let first = save(&h);
        h.call("redo", json!({})).ok();
        [first, save(&h)].map(|s| PathBuf::from(s["set_aside"].as_str().unwrap()))
    };
    for _ in 0..5 {
        let there = round();
        assert!(there.iter().all(|d| super::saves::read(d).is_ok()), "it is told where the copy is");
    }
    assert_eq!(asides(&h).len(), 2);
    assert_eq!(in_the_saves(&pak), [(1, 0), (1, 0), (0, 1)]);
    // One that can't be read is no copy.
    let dir = crate::extra::save_dir_for(&pak);
    std::fs::remove_dir_all(super::saves::asides(&dir)[0].join("blobs")).unwrap();
    round();
    assert_eq!(super::saves::asides(&dir).iter().filter(|d| super::saves::read(d).is_ok_and(|e| e.vfx_edits.len() == 1)).count(), 1);
}

#[test]
fn copies_of_the_same_save_push_no_pack_out() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let once = installed(&f, &pak);
    session(&f, &pak, |h| {
        h.call("edits_start_here", json!({})).ok();
        mute(h, LINE);
        save(h);
    });
    // The save on the pack is set aside for the older one.
    let h = Harness::new();
    open(&h, &f, &pak);
    let a = asides(&h);
    bring_back(&h, &a[0].0);
    for _ in 0..3 {
        h.call("undo", json!({})).ok();
        mute(&h, OTHER_LINE);
        save(&h);
        h.call("edits_load", json!({})).ok();
        h.call("undo", json!({})).ok();
        save(&h);
    }
    drop(h);
    for n in 1..=6 {
        pack_again(&f, &with_effect(&f, "one_dir.vpk"), n);
    }
    assert!(super::backups::of(&pak).iter().any(|p| packed_color(p) == once), "the pack a set-aside save was made on is deleted");
}

#[test]
fn a_save_made_again_at_another_place_is_not_told_as_newer() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    toggle(&h, &f, "pak05_dir.vpk", false);
    mute(&h, LINE);
    h.call("undo", json!({})).ok();
    save(&h);
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let s = session(&f, &off, state);
    assert_eq!((&s["own_pack"]["has_saved"], &s["own_pack"]["newer"]), (&json!(true), &json!(false)));
    // A change taken away since is one.
    session(&f, &off, |h| {
        h.call("edits_load", json!({})).ok();
        mute(h, LINE);
        save(h);
    });
    assert_eq!(session(&f, &off, state)["own_pack"]["newer"], true);
}

#[test]
fn a_save_left_behind_by_a_crash_is_found_with_its_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    let there = off.join("pak05_dir.vpk");
    // Another mod that comes there does not get it.
    s2_vpk::write_vpk(&there, &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
    assert_eq!(session(&f, &there, state)["saved"], false);
    std::fs::remove_file(&there).unwrap();
    // Nor does a copy, while the mod is where it was.
    std::fs::copy(&pak, &there).unwrap();
    assert_eq!(session(&f, &there, state)["saved"], false);
    std::fs::remove_file(&there).unwrap();
    std::fs::rename(&pak, &there).unwrap();
    let s = session(&f, &there, state);
    assert_eq!((&s["saved"], &s["unloaded_save"]), (&json!(true), &json!(true)), "nothing is offered");
    let h = Harness::new();
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    assert_eq!(session(&f, &pak, state)["saved"], true);
}

#[test]
fn a_mod_killed_before_its_save_moved_keeps_its_changes() {
    let _alone = held(&seams::ALONE);
    let before = |f: &Files| {
        let (pak, _) = downloaded(f, "pak05_dir.vpk");
        installed(f, &pak);
    };
    let test = "a_mod_killed_before_its_save_moved_keeps_its_changes";
    let f = killed_at(test, 1, before, |f| drop(toggle(&Harness::new(), f, "pak05_dir.vpk", false)));
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let s = session(&f, &off, state);
    assert_eq!((&s["own_pack"]["has_saved"], &s["own_pack"]["base"]), (&json!(true), &json!(true)));
    assert_eq!(session(&f, &off, edits_after_load), 1);
}

#[test]
fn a_mod_that_cannot_be_read_after_the_move_goes_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    save(&h);
    mute(&h, LINE);
    // What is there after the move can't be read.
    let (there, mut n) = (off.clone(), 0);
    let steps = at_each_step(move || {
        n += 1;
        if n == 2 {
            std::fs::rename(&there, there.with_file_name("moved")).unwrap();
            std::fs::write(&there, b"not a mod").unwrap();
        }
    });
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    drop(steps);
    assert!(e.contains("was not turned off") && !e.contains("Save your changes"), "{e}");
    assert!(pak.is_file() && !off.exists(), "{e}");
    std::fs::rename(off.with_file_name("moved"), &pak).unwrap();
    save(&h);
    drop(h);
    assert_eq!(session(&f, &pak, edits_after_load), 2, "saved as told, opened again as told, and the change is not there");
}

/// Five other files in a row while a pack or a backup is put in place.
#[test]
fn a_file_written_again_and_again_stops_the_pack_and_names_the_copies() {
    let _alone = held(&seams::ALONE);
    for put_back in [false, true] {
        let f = Files::new();
        let (pak, _) = downloaded(&f, "pak05_dir.vpk");
        let h = Harness::new();
        open(&h, &f, &pak);
        shift(&h);
        save(&h);
        if put_back {
            pack_now(&h);
        }
        let (p, mut n) = (pak.clone(), 0);
        let steps = at_each_step(move || {
            n += 1;
            std::fs::write(&p, vec![n; 1000 + usize::from(n)]).unwrap();
        });
        let e = error(match put_back {
            false => h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })),
            true => h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })),
        });
        drop(steps);
        assert!(e.contains("still writing"), "{e}");
        let copies = files_in(&f.addons()).into_iter().filter(|n| std::fs::metadata(f.addons().join(n)).unwrap().len() < 1006 && n.contains(".bak"));
        let copies: Vec<String> = copies.collect();
        assert_eq!(copies.len(), 5);
        assert!(copies.iter().all(|n| e.contains(n)), "{copies:?} are not all in: {e}");
        assert_eq!(std::fs::metadata(&pak).unwrap().len(), 1005, "nothing went over the file");
    }
}

#[test]
fn a_file_that_lands_on_a_free_number_is_named_also_when_the_pack_fails() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &with_effect(&f, "one_dir.vpk"));
    shift(&h);
    save(&h);
    let pak = f.addons().join("pak05_dir.vpk");
    let p = pak.clone();
    *held(&seams::BEFORE_RENAME) = Some((pak.clone(), Box::new(move || std::fs::write(p, b"theirs").unwrap())));
    let r = pack_now(&h);
    assert!(std::fs::read(r["late"].as_str().unwrap()).unwrap() == b"theirs");
    std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak")).unwrap();
    let lock = std::sync::Arc::new(std::sync::Mutex::new(None));
    let lands = || {
        let (p, l) = (pak.clone(), lock.clone());
        let then = move || {
            std::fs::write(&p, b"theirs again").unwrap();
            *l.lock().unwrap() = Some(hold(&p));
        };
        *held(&seams::BEFORE_RENAME) = Some((pak.clone(), Box::new(then)));
    };
    lands();
    let e = error(h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })));
    assert!(e.contains("kept as") && e.contains("pak05_dir.vpk.bak"), "{e}");
    *lock.lock().unwrap() = None;
    std::fs::write(&pak, b"another").unwrap();
    let theirs = f.addons().join("pak05_dir.vpk.bak9");
    s2_vpk::write_vpk(&theirs, &[("x.txt".into(), b"x".to_vec())]).unwrap();
    std::fs::remove_file(f.addons().join("pak05_dir.vpk.bak")).unwrap();
    lands();
    let e = error(h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak9" })));
    assert!(e.contains("kept as") && e.contains("pak05_dir.vpk.bak11"), "{e}");
}

#[test]
fn a_pack_of_this_session_with_changes_on_it_is_kept_when_a_backup_is_put_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    let once = color(&h);
    install(&h, "pak05_dir.vpk");
    open(&h, &f, &pak);
    h.call("edits_start_here", json!({})).ok();
    mute(&h, LINE);
    h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
    assert!(super::backups::of(&pak).iter().any(|p| packed_color(p) == once), "the pack the changes lay on is gone");
}

#[test]
fn a_file_taken_out_of_our_pack_is_told_when_it_comes_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let v = s2_vpk::VpkArchive::open(&pak).unwrap();
    let files: Vec<(String, Vec<u8>)> = v.entries().iter().filter(|e| e.path() != MODEL).map(|e| (e.path().to_string(), v.read(e).unwrap())).collect();
    drop(v);
    s2_vpk::write_vpk(&pak, &files).unwrap();
    let theirs = std::fs::read(&pak).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    assert_eq!(state(&h)["own_pack"].get("at"), None);
    h.call("edits_load", json!({})).ok();
    let r = pack_now(&h);
    assert_eq!(r["put_back"], json!([MODEL]));
    assert!(paths(&pak).contains(&MODEL.to_string()));
    assert!(backups(&pak, &theirs).iter().any(|b| b.1), "their version is kept");
    // Only then.
    assert_eq!(pack_now(&h).get("put_back"), None);
    let s = session(&f, &pak, |h| {
        h.call("edits_load", json!({})).ok();
        pack_now(h)
    });
    assert_eq!(s.get("put_back"), None);
}

/// Another save counts where the open mod went.
#[test]
fn the_open_mod_asks_again_when_it_meets_another_save() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    std::fs::create_dir_all(off.parent().unwrap()).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    save(&h);
    // The same mod was once there too, and a newer save for it.
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::copy(&pak, &off).unwrap();
    session(&f, &off, |h| {
        mute(h, LINE);
        mute(h, OTHER_LINE);
        save(h);
    });
    std::fs::remove_file(&off).unwrap();
    toggle(&h, &f, "pak05_dir.vpk", false);
    assert_eq!(state(&h)["unloaded_save"], true);
    assert!(error(h.call("edits_save", json!({ "replace": false }))).contains("did not restore"));
    assert_eq!(in_the_saves(&off), [(0, 2), (1, 0)]);
}

#[test]
fn the_page_is_told_where_the_open_mod_went() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    let told = || h.take_events().into_iter().filter(|e| e.0 == "mod-moved").map(|e| e.1).collect::<Vec<_>>();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    toggle(&h, &f, "pak05_dir.vpk", false);
    assert!(told().is_empty(), "another mod is open");
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    open(&h, &f, &pak);
    toggle(&h, &f, "pak05_dir.vpk", false);
    assert_eq!(told(), [json!(f.addons().join("_disabled").join("pak05_dir.vpk"))]);
}

#[test]
fn our_pack_is_still_ours_under_its_new_number() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    let new = renumbered(&h, &f);
    h.call("test_in_game", json!({ "name": new.file_name().unwrap().to_str(), "launch": false })).ok();
    assert!(super::backups::of(&new).is_empty(), "a backup nobody needs");
}

/// The watcher waits for the switch, then the file it saw is not the open mod any more.
#[test]
fn the_watcher_looks_again_after_a_switch() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    std::fs::create_dir_all(off.parent().unwrap()).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    let mut watch = super::Watch::default();
    let s = h.state();
    let s: &super::AppState = &s;
    assert_eq!(watch.look(s), None);
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect([10, 200, 90]))]).unwrap();
    assert_eq!(watch.look(s), None);
    std::thread::scope(|t| {
        let switch = held(&s.files);
        let seen = t.spawn(|| watch.look(s));
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::copy(&pak, &off).unwrap();
        assert!(super::follow(s, &pak, &off).unwrap());
        drop(switch);
        assert_eq!(seen.join().unwrap(), None);
    });
    let open = held(&s.vpk).clone().unwrap();
    assert_eq!(super::backups::opened_path(s, &open), off);
}

/// The pack in addons has the changes in it already: read as the mod, it would get them twice.
#[test]
fn an_update_of_the_game_goes_under_the_open_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    let shifted = color(&h);
    let mut watch = super::Watch::default();
    let mut looks = || [(); 3].map(|()| watch.look(&h.state()));
    assert_eq!(looks(), [None, None, None]);
    let game = |text: &[u8]| f.game(vec![(EFFECT.into(), effect([1, 2, 3])), ("a/of_today.txt".into(), text.to_vec())]);
    game(b"new");
    assert_eq!(looks(), [None, Some(f.game_vpk()), None]);
    let read = || super::view(&h.state()).unwrap().current("a/of_today.txt").unwrap().to_vec();
    assert_eq!((read(), color(&h)), (b"new".to_vec(), shifted.clone()));
    // The pack is still known as ours.
    shift(&h);
    install(&h, "pak05_dir.vpk");
    assert_eq!((packed_color(&pak), backups(&pak, &[]).len()), (shifted, 1));
    game(b"newer");
    assert_eq!(looks(), [None, Some(f.game_vpk()), None]);
    assert_eq!(read(), b"newer");
}

/// Before the watcher looked for the first time.
#[test]
fn a_file_changed_right_after_it_was_opened_is_read_again() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    let mut watch = super::Watch::default();
    let mut looks = || [(); 3].map(|()| watch.look(&h.state()));
    let game = |text: &[u8]| f.game(vec![(EFFECT.into(), effect([1, 2, 3])), ("a/of_today.txt".into(), text.to_vec())]);
    let read = || super::view(&h.state()).unwrap().current("a/of_today.txt").unwrap().to_vec();
    open(&h, &f, &pak);
    game(b"new");
    assert_eq!(looks(), [None, Some(f.game_vpk()), None]);
    assert_eq!(read(), b"new");
    // Opened again after an update nobody looked at: what is shown is new already.
    game(b"newer");
    open(&h, &f, &pak);
    assert_eq!((looks(), read()), ([None, None, None], b"newer".to_vec()));
    // The mod itself.
    open(&h, &f, &pak);
    let other = [10, 200, 90];
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect(other))]).unwrap();
    assert_eq!(looks(), [None, Some(pak.clone()), None]);
    assert_eq!(color(&h), other.map(|c| c as f64));
}

#[test]
fn a_file_of_the_same_size_and_time_as_our_pack_is_kept() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let h = Harness::new();
    open(&h, &f, &f.a_mod("one_dir.vpk"));
    mute(&h, LINE);
    install(&h, "pak05_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    let ours = std::fs::metadata(&pak).unwrap();
    let theirs = vec![7; ours.len() as usize];
    let next = f.addons().join("next");
    std::fs::write(&next, &theirs).unwrap();
    std::fs::File::options().write(true).open(&next).unwrap().set_modified(ours.modified().unwrap()).unwrap();
    std::fs::rename(&next, &pak).unwrap();
    install(&h, "pak05_dir.vpk");
    assert_eq!(backups(&pak, &theirs), [("pak05_dir.vpk.bak".to_string(), true)]);
}

/// Writes `bytes` to `p` at step `at` of what comes next.
pub(super) fn lands_at(at: usize, p: &Path, bytes: &'static [u8]) -> Steps {
    let (p, mut n) = (p.to_path_buf(), 0);
    at_each_step(move || {
        if n == at {
            std::fs::write(&p, bytes).unwrap();
        }
        n += 1;
    })
}

#[test]
fn a_switch_writes_over_no_file_that_lands_in_between() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let to = f.addons().join("_disabled").join("pak05_dir.vpk");
    let steps = lands_at(0, &to, b"somebody's file");
    let e = error(Harness::new().call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    drop(steps);
    assert!(e.contains("pak05_dir.vpk") && e.contains("another file has that name"), "{e}");
    assert!(std::fs::read(&to).unwrap() == b"somebody's file" && pak.is_file(), "written over");
}

#[test]
fn a_file_that_lands_after_the_last_look_is_kept() {
    let _alone = held(&seams::ALONE);
    for free in [false, true] {
        let f = Files::new();
        let pak = f.addons().join("pak05_dir.vpk");
        let h = Harness::new();
        open(&h, &f, &with_effect(&f, "one_dir.vpk"));
        shift(&h);
        save(&h);
        if !free {
            downloaded(&f, "pak05_dir.vpk");
        }
        let there = |p: &str| std::fs::read(p).unwrap() == b"somebody's file";
        let steps = lands_at(1, &pak, b"somebody's file");
        let r = pack_now(&h);
        drop(steps);
        assert!(there(r["late"].as_str().unwrap()), "{r}");
        assert_eq!(packed_color(&pak), color(&h));
        // The same while a backup is put back.
        std::fs::remove_file(&pak).unwrap();
        s2_vpk::write_vpk(f.addons().join("pak05_dir.vpk.bak9"), &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
        if !free {
            downloaded(&f, "pak05_dir.vpk");
        }
        let steps = lands_at(1, &pak, b"somebody's file");
        let r = h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak9" })).ok().clone();
        drop(steps);
        assert!(there(r["kept"].as_str().unwrap()), "{r}");
        assert_eq!(packed_color(&pak), [1.0, 2.0, 3.0]);
        assert!(files_in(&f.addons()).iter().all(|n| !n.contains("copying") && !n.contains("writing")));
    }
}

#[test]
fn putting_a_mod_together_writes_over_no_file() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let off = f.addons().join("_disabled");
    in_parts(&f, "pak05_dir.vpk");
    std::fs::create_dir_all(&off).unwrap();
    let part = f.addons().join("pak05_000.vpk");
    std::fs::rename(&part, off.join("pak05_000.vpk")).unwrap();
    let steps = lands_at(0, &part, b"somebody's file");
    let e = error(put_together(&f, "pak05_dir.vpk"));
    drop(steps);
    let as_it_was = || std::fs::read(&part).unwrap() == b"somebody's file" && off.join("pak05_000.vpk").is_file();
    assert!(as_it_was() && e.contains("another file has that name"), "written over: {e}");
    // Nor when it was there before.
    let told = torn_mods(&f);
    assert!(!told[0].2 && told[0].1.contains("has its place"), "{told:?}");
    assert_eq!(error(put_together(&f, "pak05_dir.vpk")), told[0].1);
    assert!(as_it_was());
}

/// A mod in several files: each of `files` is its name, what is in it and the number of its part. Without `sums` it lists no checksums.
pub(super) fn a_mod_of(dir: &Path, name: &str, files: &[(&str, Vec<u8>, u16)], sums: bool) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let mut tree = b"vpcf_c\0particles\0".to_vec();
    let mut parts: std::collections::BTreeMap<u16, Vec<u8>> = Default::default();
    for (stem, data, n) in files {
        let part = parts.entry(*n).or_default();
        tree.extend(stem.as_bytes());
        tree.push(0);
        tree.extend(if sums { crc32fast::hash(data) } else { 0 }.to_le_bytes());
        tree.extend(0u16.to_le_bytes());
        tree.extend(n.to_le_bytes());
        tree.extend((part.len() as u32).to_le_bytes());
        tree.extend((data.len() as u32).to_le_bytes());
        tree.extend([0xff, 0xff]);
        part.extend(data);
    }
    tree.extend([0, 0, 0]);
    let mut d = [0x55aa_1234u32, 1, tree.len() as u32].map(u32::to_le_bytes).concat();
    d.extend(tree);
    let p = dir.join(name);
    for (n, b) in parts {
        std::fs::write(p.with_file_name(name.replace("_dir", &format!("_{n:03}"))), b).unwrap();
    }
    std::fs::write(&p, d).unwrap();
    p
}

/// What is in `particles/<stem>.vpcf_c` of the mod at `p`, when it can be read.
pub(super) fn read_in(p: &Path, stem: &str) -> Option<Vec<u8>> {
    let v = s2_vpk::VpkArchive::open(p).ok()?;
    v.read(v.get(&format!("particles/{stem}.vpcf_c"))?).ok()
}

fn library(f: &Files) -> Value {
    Harness::new().call("library_scan", json!({ "gameVpk": f.game_vpk() })).ok().clone()
}

/// Every file in addons and among the mods that are off.
pub(super) fn all_files(f: &Files) -> [Vec<String>; 2] {
    [f.addons(), f.addons().join("_disabled")].map(|d| files_in(&d))
}

/// B is torn: its part is in addons, its list is off. The mod at `pak03` misses its own part, and can't prove that this is it.
#[test]
fn a_mod_never_gets_the_part_of_another_mod() {
    let _alone = held(&seams::ALONE);
    // Without checksums, and complete but for the part of an empty file.
    for (files, sums) in [(vec![("a", vec![1; 500], 0)], false), (vec![("a", vec![], 0), ("c", vec![5; 40], 1)], true)] {
        let f = Files::new();
        let (on, off) = (f.addons(), f.addons().join("_disabled"));
        let b = a_mod_of(&off, "pak07_dir.vpk", &[("b", vec![2; 900], 0)], true);
        std::fs::rename(off.join("pak07_000.vpk"), on.join("pak07_000.vpk")).unwrap();
        a_mod_of(&on, "pak03_dir.vpk", &files, sums);
        std::fs::remove_file(on.join("pak03_000.vpk")).unwrap();
        let told = torn_mods(&f);
        // The empty file needs no part.
        assert_eq!(told.iter().find(|t| t.0 == "pak03_dir.vpk").map(|t| t.2), (!sums).then_some(false), "{told:?}");
        let before = all_files(&f);
        put_together(&f, "pak03_dir.vpk");
        assert_eq!(all_files(&f), before);
        put_together(&f, "_disabled/pak07_dir.vpk").ok();
        assert_eq!(read_in(&b, "b"), Some(vec![2; 900]), "the part of B went to another mod: {:?}", all_files(&f));
    }
}

/// Another program turned a mod off by giving its list another name, or it is our own backup: the part still belongs to that.
#[test]
fn a_part_beside_a_list_with_another_name_is_not_alone() {
    let _alone = held(&seams::ALONE);
    for other in ["local-1_pak07_dir.vpk", "pak07_dir.vpk.alice-disabled", "pak07_dir.vpk.bak", "PAK07_DIR.vpk.off"] {
        for sums in [true, false] {
            let f = Files::new();
            let on = f.addons();
            let files = [("b", vec![2; 900], 0)];
            let whole = a_mod_of(&on, "pak07_dir.vpk", &files, true);
            std::fs::rename(&whole, on.join(other)).unwrap();
            a_mod_of(&on, "pak03_dir.vpk", &files, sums);
            std::fs::remove_file(on.join("pak03_000.vpk")).unwrap();
            let before = all_files(&f);
            let told = torn_mods(&f);
            assert!(!told[0].2 && told[0].1.contains("pak07_000.vpk") && (!sums || told[0].1.contains(other)), "{told:?}");
            assert_eq!(error(put_together(&f, "pak03_dir.vpk")), told[0].1);
            assert_eq!(all_files(&f), before, "{other}");
        }
    }
}

/// Two mods with the same part, both torn: whose it is can't be told.
#[test]
fn a_part_that_two_torn_mods_miss_is_not_moved() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let files = [("b", vec![2; 900], 0)];
    a_mod_of(&off, "pak07_dir.vpk", &files, true);
    std::fs::rename(off.join("pak07_000.vpk"), on.join("pak07_000.vpk")).unwrap();
    a_mod_of(&on, "pak03_dir.vpk", &files, true);
    std::fs::remove_file(on.join("pak03_000.vpk")).unwrap();
    let before = all_files(&f);
    let e = error(put_together(&f, "pak03_dir.vpk"));
    assert!(e.contains(r"addons\_disabled\pak07_dir.vpk may need it"), "{e}");
    assert_eq!(all_files(&f), before);
    // Its own number says more.
    put_together(&f, "_disabled/pak07_dir.vpk").ok();
    assert!(read_in(&off.join("pak07_dir.vpk"), "b").is_some());
}

/// With a part missing, the ones that are there stay too.
#[test]
fn a_mod_is_put_together_whole_or_not_at_all() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let whole = vec![1; 500];
    let pak = a_mod_of(&on, "pak11_dir.vpk", &[("a", whole.clone(), 0), ("a2", vec![4; 500], 0), ("b", vec![2; 9], 1)], true);
    std::fs::create_dir_all(&off).unwrap();
    // Cut short after its first file.
    std::fs::write(off.join("pak20_000.vpk"), &whole).unwrap();
    std::fs::rename(on.join("pak11_001.vpk"), off.join("pak21_001.vpk")).unwrap();
    std::fs::rename(on.join("pak11_000.vpk"), f.0.join("part")).unwrap();
    let e = error(put_together(&f, "pak11_dir.vpk"));
    assert!(e.contains("pak11_000.vpk was not found") && e.contains("pak21_001.vpk"), "{e}");
    assert_eq!(all_files(&f)[1], ["pak20_000.vpk", "pak21_001.vpk"]);
    std::fs::rename(f.0.join("part"), off.join("pak21_000.vpk")).unwrap();
    put_together(&f, "pak11_dir.vpk").ok();
    assert_eq!((read_in(&pak, "a2"), read_in(&pak, "b")), (Some(vec![4; 500]), Some(vec![2; 9])));
    assert_eq!(all_files(&f)[1], ["pak20_000.vpk"]);
}

/// A mod in three files, killed at each step of a switch, with its number free and taken there.
#[test]
fn a_mod_killed_at_any_step_of_a_switch_can_be_put_together() {
    let _alone = held(&seams::ALONE);
    const AT: &str = "DEADFORGE_KILL_AT";
    let files = [("a", vec![1u8; 300], 0u16), ("b", vec![2; 200], 1), ("c", vec![3; 100], 2)];
    let theirs = [("z", vec![9u8; 50], 0u16), ("y", vec![8; 50], 1)];
    let child = std::env::var(AT).ok().and_then(|v| v.parse().ok());
    for case in child.map_or(0..20, |c: usize| c..c + 1) {
        std::env::set_var(AT, case.to_string());
        let (enable, taken, at) = (case >= 10, case % 10 >= 5, case % 5);
        let dir = |f: &Files, on: bool| if on { f.addons() } else { f.addons().join("_disabled") };
        let before = |f: &Files| {
            a_mod_of(&dir(f, !enable), "pak05_dir.vpk", &files, true);
            if taken {
                a_mod_of(&dir(f, enable), "pak05_dir.vpk", &theirs, true);
            }
        };
        let id = if enable { "_disabled/pak05_dir.vpk" } else { "pak05_dir.vpk" };
        let test = "a_mod_killed_at_any_step_of_a_switch_can_be_put_together";
        let f = killed_at(test, at, before, |f| drop(toggle(&Harness::new(), f, id, enable)));
        for (id, _, ready) in torn_mods(&f) {
            assert!(ready, "case {case}: {:?}", all_files(&f));
            put_together(&f, &id).ok();
        }
        let paks = library(&f)["paks"].as_array().unwrap().iter().map(|p| f.addons().join(p["id"].as_str().unwrap())).collect::<Vec<_>>();
        let whole = |files: &[(&str, Vec<u8>, u16)]| paks.iter().filter(|p| files.iter().all(|(n, b, _)| read_in(p, n).as_ref() == Some(b))).count();
        assert_eq!((whole(&files), whole(&theirs)), (1, usize::from(taken)), "case {case}: {:?}", all_files(&f));
    }
    std::env::remove_var(AT);
}

/// Another program holds the lone part so that it can't even be read.
#[test]
fn a_part_that_cannot_be_read_is_not_told_as_missing() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let off = f.addons().join("_disabled");
    in_parts(&f, "pak05_dir.vpk");
    std::fs::create_dir_all(&off).unwrap();
    let part = off.join("pak05_000.vpk");
    std::fs::rename(f.addons().join("pak05_000.vpk"), &part).unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&part).unwrap();
    let e = error(Harness::new().call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains("was found, but could not be read") && !e.contains("missing"), "{e}");
    let told = torn_mods(&f);
    assert!(e.contains(&told[0].1) && !told[0].2, "{told:?}");
    assert_eq!(all_files(&f)[1], ["pak05_000.vpk"], "torn into two numbers");
    drop(lock);
    put_together(&f, "pak05_dir.vpk").ok();
    assert!(is_whole(&f.addons().join("pak05_dir.vpk")));
}

/// Another mod came to the number beside the lone part.
#[test]
fn a_torn_mod_is_not_turned_on_without_its_data() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let off = f.addons().join("_disabled");
    let pak = in_parts(&f, "pak05_dir.vpk");
    std::fs::create_dir_all(&off).unwrap();
    std::fs::rename(&pak, off.join("pak05_dir.vpk")).unwrap();
    downloaded(&f, "pak05_dir.vpk");
    let before = all_files(&f);
    let e = error(Harness::new().call("library_toggle", json!({ "dir": f.addons(), "id": "_disabled/pak05_dir.vpk", "enable": true })));
    assert!(e.contains(r"needs addons\pak05_000.vpk beside it") && e.contains("Put it together"), "{e}");
    assert_eq!(all_files(&f), before);
}

#[test]
fn a_switch_tells_which_files_it_moved() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    in_parts(&f, "pak05_dir.vpk");
    let r = Harness::new().call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })).ok().clone();
    let went = ["pak05_000.vpk", "pak05_dir.vpk"].map(|n| format!(r"addons\{n} to addons\_disabled\{n}"));
    assert_eq!(r["moved"], json!(format!("Turned off. Moved {}.", went.join(", "))));
}

#[test]
fn a_mod_that_can_be_neither_read_nor_moved_back_is_told_where_it_is() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    let (there, mut n) = (off.clone(), 0);
    let lock = std::sync::Arc::new(std::sync::Mutex::new(None));
    let l = lock.clone();
    let steps = at_each_step(move || {
        n += 1;
        if n == 2 {
            std::fs::write(&there, b"not a mod").unwrap();
            *held(&l) = Some(hold(&there));
        }
    });
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    drop(steps);
    assert!(e.contains("is turned off") && !e.contains("was not turned") && e.contains(&off.display().to_string()), "{e}");
    assert!(off.is_file() && !pak.exists());
}

#[test]
fn a_save_that_cannot_be_read_now_keeps_its_pack() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    pack_again(&f, &mine, 1);
    let first = packed_color(&pak);
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    use std::os::windows::fs::OpenOptionsExt;
    let m = crate::extra::save_dir_for(&pak).join("manifest.json");
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&m).unwrap();
    for n in 2..=7 {
        pack_again(&f, &mine, n);
    }
    drop(lock);
    assert!(super::backups::of(&pak).iter().any(|p| packed_color(p) == first), "the pack is gone, the save is fine");
    // Read again, it keeps only its own.
    pack_again(&f, &mine, 8);
    assert_eq!(super::backups::of(&pak).len(), 4);
}

/// Each session starts from the pack as it is, saves and installs: every pack stays until the creator says otherwise.
#[test]
fn packs_kept_for_saved_changes_are_told_and_can_be_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    pack_again(&f, &mine, 1);
    for n in 2..=8 {
        session(&f, &pak, |h| {
            h.call("edits_start_here", json!({})).ok();
            let recolor = json!({ "mode": "pick", "color": [10 + n, 20, 200], "keepBrightness": false });
            edit(h, "vfx_apply", json!({ "paths": [EFFECT], "recolor": recolor })).ok();
            save(h);
            pack_now(h);
        });
    }
    let theirs = f.addons().join("pak05_dir.vpk.bak40");
    std::fs::write(&theirs, b"somebody's").unwrap();
    let all = super::backups::of(&pak);
    let saves = in_the_saves(&pak).len();
    let h = Harness::new();
    open(&h, &f, &mine);
    let told = |h: &Harness| h.call("game_addons", json!({})).ok().get("for_saves").cloned();
    let bytes: u64 = all[..4].iter().map(|p| std::fs::metadata(p).unwrap().len()).sum();
    assert_eq!((all.len(), told(&h)), (8, Some(json!({ "packs": 4, "bytes": bytes }))));
    let lock = hold(&all[0]);
    let r = h.call("backups_free", json!({})).ok().clone();
    assert_eq!(r["deleted"].as_array().unwrap().len(), 3);
    assert!(r["left"][0].as_str().unwrap().starts_with("pak05_dir.vpk.bak ("), "{r}");
    drop(lock);
    h.call("backups_free", json!({})).ok();
    assert_eq!((told(&h), super::backups::of(&pak).len(), theirs.is_file()), (None, 4, true));
    assert_eq!(in_the_saves(&pak).len(), saves, "a save is gone");
}

#[test]
fn only_our_own_changed_pack_is_told_as_missing_files() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    install(&h, "pak05_dir.vpk");
    let e = {
        let v = s2_vpk::VpkArchive::open(&pak).unwrap();
        v.read(v.get(EFFECT).unwrap()).unwrap()
    };
    // Another mod that has only files our pack has too.
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
    assert_eq!(install(&h, "pak05_dir.vpk").get("put_back"), None);
    // Ours, with one file gone and one added.
    s2_vpk::write_vpk(&pak, &[(EFFECT.into(), e), ("info.txt".into(), b"x".to_vec())]).unwrap();
    assert_eq!(install(&h, "pak05_dir.vpk")["put_back"], json!([MODEL]));
}

/// No save and no note names the file: only the edits that lie on it now.
#[test]
fn the_file_unsaved_changes_lie_on_is_not_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let mine = with_effect(&f, "one_dir.vpk");
    let pak = f.addons().join("pak05_dir.vpk");
    for n in 1..=5 {
        pack_again(&f, &mine, n);
    }
    let oldest = super::backups::of(&pak)[0].clone();
    let on = packed_color(&oldest);
    // Another save for this place, so the pack is not noted.
    session(&f, &pak, |h| {
        mute(h, LINE);
        save(h);
    });
    let h = Harness::new();
    open(&h, &f, &pak);
    h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": oldest.file_name().unwrap().to_str() })).ok();
    open(&h, &f, &pak);
    shift(&h);
    assert_ne!(color(&h), on);
    pack_now(&h);
    assert!(oldest.is_file(), "the file the edits lie on is deleted");
    edit(&h, "vfx_revert", json!({ "paths": null })).ok();
    assert_eq!(color(&h), on);
}

/// The first mod is gone, so its save is looked at, and it is not for this one.
#[test]
fn a_save_whose_mod_is_gone_goes_to_no_other_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    std::fs::remove_file(&pak).unwrap();
    let other = f.addons().join("pak07_dir.vpk");
    s2_vpk::write_vpk(&other, &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
    assert_eq!(session(&f, &other, state)["saved"], false);
    assert_eq!(in_the_saves(&pak), [(1, 0)], "the save left its place");
}

/// Without checksums any part may be the one: that of the same name is the one to tell.
#[test]
fn a_part_that_is_not_proven_is_told_by_the_name_of_its_mod() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    for (name, color) in [("pak03_dir.vpk", [1, 2, 3]), ("pak05_dir.vpk", [4, 5, 6])] {
        a_mod_of(&f.addons(), name, &[("hat", effect(color), 0)], false);
        let part = name.replace("_dir", "_000");
        std::fs::rename(f.addons().join(&part), off.join(&part)).unwrap();
    }
    for (id, text, ready) in torn_mods(&f) {
        assert!(!ready && text.contains(&format!("_disabled\\{} may belong to it", id.replace("_dir", "_000"))), "{id}: {text}");
    }
}

/// The part at `pak05_000` is of a mod whose list lies in the other folder; another mod came to that number beside it.
#[test]
fn a_switch_leaves_the_lone_part_of_another_mod() {
    let _alone = held(&seams::ALONE);
    let a = [("a", vec![1u8; 500], 0u16)];
    for (enable, sums, parts) in [(false, true, false), (true, true, false), (false, false, false), (false, true, true)] {
        let f = Files::new();
        let (on, off) = (f.addons(), f.addons().join("_disabled"));
        let (from, to) = if enable { (&off, &on) } else { (&on, &off) };
        let torn = a_mod_of(to, "pak05_dir.vpk", &a, sums);
        std::fs::create_dir_all(from).unwrap();
        std::fs::rename(to.join("pak05_000.vpk"), from.join("pak05_000.vpk")).unwrap();
        let b = [("b", vec![2u8; 300], 1u16)];
        a_mod_of(from, "pak05_dir.vpk", if parts { &b } else { &[] }, true);
        let id = if enable { "_disabled/pak05_dir.vpk" } else { "pak05_dir.vpk" };
        let new = f.addons().join(toggle(&Harness::new(), &f, id, enable));
        assert_eq!(files_in(from), ["pak05_000.vpk"], "the part went with another mod");
        assert!(!parts || read_in(&new, "b") == Some(b[0].1.clone()), "its own part stayed");
        let told = torn_mods(&f);
        assert!(told.len() == 1 && told[0].2 == sums && told[0].1.contains("pak05_000.vpk"), "{told:?}");
        if sums {
            put_together(&f, &told[0].0).ok();
            assert_eq!(read_in(&torn, "a"), Some(a[0].1.clone()));
        }
    }
}

/// The mod names the part beside it, but another one may need it: only what is certain is done.
#[test]
fn a_part_that_two_mods_name_goes_with_its_own_or_not_at_all() {
    let _alone = held(&seams::ALONE);
    let (a, b) = ([("a", vec![1u8; 500], 0u16)], [("b", vec![2u8; 300], 0u16)]);
    let both = ["pak05_000.vpk", "pak05_dir.vpk"];
    // Whether each lists checksums, and what stays: None when nothing may move.
    for (torn_sums, sums, stays) in [(true, true, Some(&both[..1])), (true, false, None), (false, true, None), (false, false, Some(&[][..]))] {
        let f = Files::new();
        let (on, off) = (f.addons(), f.addons().join("_disabled"));
        a_mod_of(&on, "pak05_dir.vpk", &b, sums);
        a_mod_of(&off, "pak05_dir.vpk", &a, torn_sums);
        std::fs::remove_file(on.join("pak05_000.vpk")).unwrap();
        std::fs::rename(off.join("pak05_000.vpk"), on.join("pak05_000.vpk")).unwrap();
        let r = Harness::new().call("library_toggle", json!({ "dir": on, "id": "pak05_dir.vpk", "enable": false }));
        match stays {
            Some(_) => drop(r.ok()),
            None => {
                let e = error(r);
                assert!(e.contains("was not turned off") && e.contains(r"addons\_disabled\pak05_dir.vpk"), "{e}");
            }
        }
        assert_eq!(files_in(&on), stays.unwrap_or(&both), "{torn_sums} {sums}");
    }
}

/// Its own part goes along although its checksum is wrong, and so does one nobody else misses.
#[test]
fn a_switch_takes_the_parts_that_no_other_mod_needs() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    a_mod_of(&on, "pak05_dir.vpk", &[("a", vec![1; 500], 0)], true);
    std::fs::write(on.join("pak05_000.vpk"), [7; 500]).unwrap();
    std::fs::write(on.join("pak05_004.vpk"), b"unused").unwrap();
    // Any part could be this one's.
    a_mod_of(&on, "pak09_dir.vpk", &[("c", vec![3; 20], 0)], false);
    std::fs::remove_file(on.join("pak09_000.vpk")).unwrap();
    toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(all_files(&f)[1], ["pak05_000.vpk", "pak05_004.vpk", "pak05_dir.vpk"]);
}

/// Another program turned a mod off by giving its list another name: its part stays beside it, and is not shared with another mod.
#[test]
fn a_switch_and_a_zip_leave_the_part_of_a_renamed_list() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let theirs = a_mod_of(&on, "pak05_dir.vpk", &[("a", vec![1; 500], 0)], true);
    std::fs::rename(&theirs, on.join("pak05_dir.vpk.off")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &[], true);
    let zip = f.0.join("mod.zip");
    Harness::new().call("library_export", json!({ "dir": on, "id": "pak05_dir.vpk", "output": zip })).ok();
    let zip = String::from_utf8_lossy(&std::fs::read(zip).unwrap()).into_owned();
    assert!(zip.contains("pak05_dir.vpk") && !zip.contains("pak05_000.vpk"), "the zip has the data of another mod");
    toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(files_in(&on), ["pak05_000.vpk", "pak05_dir.vpk.off"]);
}

/// The open mod can't be read after the switch, nor moved back; then another mod comes to its old number.
#[test]
fn a_save_goes_along_with_a_mod_that_could_not_be_moved_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    shift(&h);
    save(&h);
    let (there, mut n) = (off.clone(), 0);
    let lock = std::sync::Arc::new(std::sync::Mutex::new(None));
    let l = lock.clone();
    let steps = at_each_step(move || {
        n += 1;
        if n == 2 {
            std::fs::rename(&there, there.with_file_name("moved")).unwrap();
            std::fs::write(&there, b"not a mod").unwrap();
            *held(&l) = Some(hold(&there));
        }
    });
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    drop(steps);
    assert!(e.contains("is turned off"), "{e}");
    *held(&lock) = None;
    drop(h);
    std::fs::remove_file(&off).unwrap();
    std::fs::rename(off.with_file_name("moved"), &off).unwrap();
    s2_vpk::write_vpk(&pak, &[("x.txt".into(), b"other".to_vec())]).unwrap();
    assert_eq!(session(&f, &off, edits_after_load), 1, "its saved changes stayed with the other mod");
}

/// The part is of the mod under our pack. A torn mod without checksums can't tell that it is not its own.
#[test]
fn our_pack_keeps_its_number_and_the_parts_of_the_mod_under_it() {
    let _alone = held(&seams::ALONE);
    for sums in [true, false] {
        let f = Files::new();
        let on = f.addons();
        a_mod_of(&on, "pak05_dir.vpk", &[("hat", effect(OWN), 0)], sums);
        installed(&f, &on.join("pak05_dir.vpk"));
        a_mod_of(&on, "pak09_dir.vpk", &[("c", vec![3; 20], 0)], false);
        std::fs::remove_file(on.join("pak09_000.vpk")).unwrap();
        let before = all_files(&f);
        let h = Harness::new();
        // Also when it got another number, and its backup did not.
        let id = toggle(&h, &f, "pak05_dir.vpk", false);
        assert_eq!(all_files(&f)[1], ["pak05_000.vpk", "pak05_dir.vpk"]);
        assert_eq!(toggle(&h, &f, &id, true), "pak05_dir.vpk");
        assert_eq!(all_files(&f), before);
        let new = renumbered(&h, &f);
        let part = new.with_file_name(new.file_name().unwrap().to_str().unwrap().replace("_dir", "_000"));
        assert!(part.is_file(), "{:?}", all_files(&f));
        let id = toggle(&h, &f, new.file_name().unwrap().to_str().unwrap(), false);
        assert!(!part.exists(), "{id}: {:?}", all_files(&f));
    }
}

/// Two versions of a mod begin with the same file: that alone does not tell whose the part is.
#[test]
fn a_part_that_begins_like_that_of_another_mod_is_not_its_part() {
    let _alone = held(&seams::ALONE);
    let version = |n: u8| [("a", vec![1u8; 500], 0u16), ("b", vec![n; 300], 0)];
    // The mod that is switched is whole, the other one misses its own part.
    let f = Files::new();
    let on = f.addons();
    a_mod_of(&on, "pak07_dir.vpk", &version(3), true);
    std::fs::remove_file(on.join("pak07_000.vpk")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &version(2), false);
    let id = toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(read_in(&on.join(id), "b"), Some(vec![2; 300]));
    // The part is of the list that another program renamed.
    let f = Files::new();
    let on = f.addons();
    a_mod_of(&on, "pak05_dir.vpk", &version(3), true);
    let theirs = a_mod_of(&on, "pak05_dir.vpk", &version(2), true);
    std::fs::rename(&theirs, on.join("pak05_dir.vpk.off")).unwrap();
    std::fs::rename(on.join("pak05_000.vpk"), on.join("part")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &version(3), true);
    std::fs::rename(on.join("part"), on.join("pak05_000.vpk")).unwrap();
    toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(files_in(&on), ["pak05_000.vpk", "pak05_dir.vpk.off"]);
}

/// What the refusal says to do works, and tears nothing.
#[test]
fn a_refused_switch_says_how_to_go_on() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let files = [("a", vec![1u8; 500], 0u16)];
    a_mod_of(&on, "pak07_dir.vpk", &files, true);
    std::fs::remove_file(on.join("pak07_000.vpk")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &files, false);
    let e = error(Harness::new().call("library_toggle", json!({ "dir": on, "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains(r"move addons\pak07_dir.vpk to another folder") && !e.contains("move the file"), "{e}");
    std::fs::rename(on.join("pak07_dir.vpk"), f.0.join("pak07_dir.vpk")).unwrap();
    let id = toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(read_in(&on.join(id), "a"), Some(vec![1; 500]));
}

/// Neither the mod nor the list that another program renamed has checksums: whose the part is can't be told.
#[test]
fn a_part_that_a_renamed_list_may_need_is_not_moved() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let theirs = a_mod_of(&on, "pak05_dir.vpk", &[("a", vec![1; 500], 0)], false);
    std::fs::rename(&theirs, on.join("pak05_dir.vpk.off")).unwrap();
    std::fs::rename(on.join("pak05_000.vpk"), on.join("part")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &[("b", vec![2; 300], 0)], false);
    std::fs::rename(on.join("part"), on.join("pak05_000.vpk")).unwrap();
    let before = all_files(&f);
    let e = error(Harness::new().call("library_toggle", json!({ "dir": on, "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains(r"may belong to addons\pak05_dir.vpk.off"), "{e}");
    assert_eq!(all_files(&f), before);
}

/// Another program renamed a list in the other folder, and its part is here.
#[test]
fn a_switch_leaves_the_part_of_a_renamed_list_in_the_other_folder() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let theirs = a_mod_of(&off, "pak05_dir.vpk", &[("a", vec![1; 500], 0)], true);
    std::fs::rename(&theirs, off.join("pak05_dir.vpk.off")).unwrap();
    std::fs::rename(off.join("pak05_000.vpk"), on.join("pak05_000.vpk")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &[], true);
    toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(files_in(&on), ["pak05_000.vpk"]);
}

/// A damaged list does not say whether the part beside it is its own.
#[test]
fn a_damaged_list_is_not_moved_away_from_a_part_that_may_be_its_own() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    a_mod_of(&on, "pak07_dir.vpk", &[("a", vec![1; 500], 0)], false);
    std::fs::rename(on.join("pak07_000.vpk"), on.join("pak05_000.vpk")).unwrap();
    std::fs::write(on.join("pak05_dir.vpk"), b"damaged").unwrap();
    let before = all_files(&f);
    let e = error(Harness::new().call("library_toggle", json!({ "dir": on, "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains(r"may belong to addons\pak07_dir.vpk"), "{e}");
    assert_eq!(all_files(&f), before);
    let e = error(Harness::new().call("library_export", json!({ "dir": on, "id": "pak05_dir.vpk", "output": f.0.join("mod.zip") })));
    assert!(e.contains("was not zipped") && !e.contains("moves nothing"), "{e}");
    // Where nobody else could use it, they go together.
    std::fs::remove_file(on.join("pak07_dir.vpk")).unwrap();
    toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(all_files(&f), [vec![], before[0][..2].to_vec()]);
}

/// The mod beside the lone part has no use for it, so nothing has to be switched first.
#[test]
fn a_mod_that_does_not_name_a_part_does_not_hold_it_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let files = [("a", vec![1u8; 500], 0u16)];
    let torn = a_mod_of(&off, "pak05_dir.vpk", &files, true);
    std::fs::rename(off.join("pak05_000.vpk"), on.join("pak05_000.vpk")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &[], true);
    let told = torn_mods(&f);
    assert!(told.len() == 1 && told[0].2, "{told:?}");
    put_together(&f, "_disabled/pak05_dir.vpk").ok();
    assert_eq!(read_in(&torn, "a"), Some(files[0].1.clone()));
}

/// Our pack has another number than the backup of the mod under it: that mod still needs its part.
#[test]
fn the_part_of_a_mod_under_our_pack_is_not_given_away() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let files = [("hat", effect(OWN), 0u16)];
    a_mod_of(&on, "pak05_dir.vpk", &files, true);
    installed(&f, &on.join("pak05_dir.vpk"));
    renumbered(&Harness::new(), &f);
    a_mod_of(&on, "pak09_dir.vpk", &files, true);
    std::fs::remove_file(on.join("pak09_000.vpk")).unwrap();
    let told = torn_mods(&f);
    assert!(told.len() == 1 && !told[0].2 && told[0].1.contains("pak05_dir.vpk.bak may need it too"), "{told:?}");
}

/// The files of the torn mod are the beginning of the part, but the part is of a list in the other folder.
#[test]
fn a_part_of_a_renamed_list_in_the_other_folder_is_not_given_away() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let files = [("a", vec![1u8; 500], 0u16), ("b", vec![2; 300], 0)];
    let theirs = a_mod_of(&off, "pak05_dir.vpk", &files, true);
    std::fs::rename(&theirs, off.join("pak05_dir.vpk.off")).unwrap();
    std::fs::rename(off.join("pak05_000.vpk"), on.join("pak05_000.vpk")).unwrap();
    a_mod_of(&on, "pak05_dir.vpk", &[], true);
    a_mod_of(&on, "pak09_dir.vpk", &files[..1], true);
    std::fs::remove_file(on.join("pak09_000.vpk")).unwrap();
    let told = torn_mods(&f);
    assert!(told.len() == 1 && !told[0].2 && told[0].1.contains(r"addons\_disabled\pak05_dir.vpk.off may need it too"), "{told:?}");
}

/// The backup of the mod under our pack was moved to the other folder.
#[test]
fn our_pack_keeps_the_parts_of_a_backup_in_the_other_folder() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let files = [("hat", effect(OWN), 0u16)];
    a_mod_of(&on, "pak05_dir.vpk", &files, true);
    installed(&f, &on.join("pak05_dir.vpk"));
    std::fs::create_dir_all(&off).unwrap();
    std::fs::rename(on.join("pak05_dir.vpk.bak"), off.join("pak05_dir.vpk.bak")).unwrap();
    a_mod_of(&on, "pak09_dir.vpk", &files, true);
    std::fs::remove_file(on.join("pak09_000.vpk")).unwrap();
    let told = torn_mods(&f);
    assert!(told.len() == 1 && !told[0].2 && told[0].1.contains(r"addons\_disabled\pak05_dir.vpk.bak may need it too"), "{told:?}");
    toggle(&Harness::new(), &f, "pak05_dir.vpk", false);
    assert_eq!(all_files(&f), [vec!["pak09_dir.vpk"], vec!["pak05_000.vpk", "pak05_dir.vpk", "pak05_dir.vpk.bak"]]);
}

/// The renamed list is an older version: its part is the beginning of the one that both use.
#[test]
fn a_part_that_a_renamed_list_uses_too_is_not_moved() {
    let _alone = held(&seams::ALONE);
    let files = [("a", vec![1u8; 500], 0u16), ("b", vec![2; 300], 0)];
    for (n, sums) in [(1, true), (1, false), (2, true)] {
        let f = Files::new();
        let on = f.addons();
        let older = a_mod_of(&on, "pak05_dir.vpk", &files[..n], sums);
        std::fs::rename(&older, on.join("pak05_dir.vpk.off")).unwrap();
        a_mod_of(&on, "pak05_dir.vpk", &files, true);
        let before = all_files(&f);
        let r = Harness::new().call("library_toggle", json!({ "dir": on, "id": "pak05_dir.vpk", "enable": false }));
        if n == 2 {
            // Only a copy of the same list.
            r.ok();
            assert_eq!(files_in(&on), ["pak05_dir.vpk.off"]);
            continue;
        }
        let e = error(r);
        assert!(e.contains(r"but addons\pak05_dir.vpk.off may need it too"), "{e}");
        assert_eq!(all_files(&f), before);
        // A zip only copies it.
        let zip = f.0.join("mod.zip");
        Harness::new().call("library_export", json!({ "dir": on, "id": "pak05_dir.vpk", "output": zip })).ok();
        let zip = std::fs::read(zip).unwrap();
        let part = files.iter().flat_map(|f| f.1.clone()).collect::<Vec<_>>();
        assert!(zip.windows(part.len()).any(|w| w == part), "the part is not in the zip");
        assert_eq!(all_files(&f), before);
    }
}

/// A mod of the random test: its list, and what each of its parts holds.
pub(super) struct Made {
    pub(super) list: Vec<u8>,
    pub(super) parts: Vec<(u16, Vec<u8>)>,
}

impl Made {
    /// Some list of it lies beside all of its parts; a backup only counts with `backups`.
    fn is_whole(&self, all: &[(PathBuf, Vec<u8>)], backups: bool) -> bool {
        all.iter().filter(|(p, b)| *b == self.list && (backups || p.extension().unwrap() != "bak")).any(|(p, _)| {
            let name = p.file_name().unwrap().to_str().unwrap();
            self.parts.iter().all(|(n, data)| {
                let part = p.with_file_name(format!("{}_{n:03}.vpk", &name[..5]));
                all.iter().any(|(q, b)| *q == part && b.starts_with(data))
            })
        })
    }

    /// The part at `p` is its own by number, and its list in either folder has no other one beside it.
    pub(super) fn waits_for(&self, all: &[(PathBuf, Vec<u8>)], p: &Path, data: &[u8]) -> bool {
        let part = p.file_name().unwrap().to_str().unwrap();
        let own = self.parts.iter().any(|(n, d)| part[6..9].parse() == Ok(*n) && d == data);
        let mut lists = all.iter().filter(|(q, b)| *b == self.list && q.file_name().unwrap().to_str().unwrap()[..5] == part[..5]);
        own && lists.any(|(q, _)| q.with_file_name(part) == *p || !all.iter().any(|a| a.0 == q.with_file_name(part)))
    }
}

/// Numbers that are the same in each run.
pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn roll(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) % n
    }
}

/// Every file in these folders with its bytes.
pub(super) fn read_all(dirs: &[PathBuf]) -> Vec<(PathBuf, Vec<u8>)> {
    let names = dirs.iter().flat_map(|d| files_in(d).into_iter().map(move |n| d.join(n)));
    names.map(|p| (p.clone(), std::fs::read(&p).unwrap())).collect()
}

/// Puts mods at two numbers in both folders, some torn, renamed, without checksums or beginning alike.
pub(super) fn random_mods(f: &Files, dirs: &[PathBuf; 2], dice: &mut Dice) -> Vec<Made> {
    let mut mods = Vec::new();
    for m in 0..2 + dice.roll(4) {
        let (from, name) = (f.0.join(format!("made{m}")), format!("pak0{}_dir.vpk", 5 + dice.roll(2)));
        let stems = [format!("a{m}"), format!("b{m}"), format!("c{m}")];
        let first = if dice.roll(3) == 0 { 0 } else { 10 + m as u8 };
        let mut files = vec![(stems[0].as_str(), vec![first; 60], 0u16), (stems[1].as_str(), vec![20 + m as u8; 40 + 10 * dice.roll(3) as usize], 0)];
        match dice.roll(4) {
            0 => files.push((&stems[2], vec![30 + m as u8; 50], 1)),
            1 => files.clear(),
            // An older version of those that begin alike.
            2 if first == 0 => files.truncate(1),
            _ => {}
        }
        let pak = a_mod_of(&from, &name, &files, dice.roll(2) == 0);
        let mut made = Made { list: std::fs::read(&pak).unwrap(), parts: Vec::new() };
        let home = dice.roll(2) as usize;
        let as_name = match dice.roll(8) {
            0 | 1 => format!("{name}.off"),
            2 => format!("{name}.bak"),
            _ => name.clone(),
        };
        for n in files_in(&from) {
            // Every fifth part lies in the other folder.
            let part = n != name;
            let to = dirs[if part && dice.roll(5) == 0 { 1 - home } else { home }].join(if part { &n } else { &as_name });
            if part {
                made.parts.push((n[6..9].parse().unwrap(), std::fs::read(from.join(&n)).unwrap()));
            }
            if !to.exists() {
                std::fs::rename(from.join(&n), to).unwrap();
            }
        }
        // An empty one looks like any other.
        if !made.parts.is_empty() {
            mods.push(made);
        }
    }
    mods
}

#[test]
fn random_switches_tear_no_mod_and_lose_no_byte() {
    let _alone = held(&seams::ALONE);
    let mut dice = Dice(0xefa6_f4a6_5354_892b);
    let (mut moved, mut refused, mut joined) = (0, 0, 0);
    let h = Harness::new();
    for world in 0..100 {
        let f = Files::new();
        let dirs = [f.addons(), f.addons().join("_disabled")];
        std::fs::create_dir_all(&dirs[1]).unwrap();
        let read = || read_all(&dirs);
        let mods = random_mods(&f, &dirs, &mut dice);
        for step in 0..4 {
            let before = read();
            let paks: Vec<_> = before.iter().filter(|(p, _)| p.to_str().unwrap().ends_with("_dir.vpk")).collect();
            if paks.is_empty() {
                break;
            }
            let pak = &paks[dice.roll(paks.len() as u64) as usize].0;
            let (off, name) = (pak.parent() == Some(&dirs[1]), pak.file_name().unwrap().to_str().unwrap());
            let id = if off { format!("_disabled/{name}") } else { name.to_string() };
            let switch = dice.roll(4) > 0;
            let r = match switch {
                true => h.call("library_toggle", json!({ "dir": dirs[0], "id": id, "enable": off })),
                false => h.call("library_put_together", json!({ "dir": dirs[0], "id": id })),
            };
            let at = format!("world {world}, step {step}, {id}, switch {switch}: {:?}", before.iter().map(|b| &b.0).collect::<Vec<_>>());
            let after = read();
            if !matches!(r, super::command_golden::harness::Reply::Err(_)) {
                *(if switch { &mut moved } else { &mut joined }) += 1;
            } else {
                refused += 1;
                assert!(before == after, "moved although it was refused: {at}");
            }
            let bytes = |all: &[(PathBuf, Vec<u8>)]| {
                let mut b: Vec<_> = all.iter().map(|a| a.1.clone()).collect();
                b.sort();
                b
            };
            assert!(bytes(&before) == bytes(&after), "bytes were lost: {at}");
            // A switch leaves the backup of a mod where it is.
            for m in mods.iter().filter(|m| m.is_whole(&before, !switch)) {
                assert!(m.is_whole(&after, !switch), "a mod was torn: {at}, now {:?}", after.iter().map(|b| &b.0).collect::<Vec<_>>());
            }
            let list = &before.iter().find(|b| b.0 == *pak).unwrap().1;
            for (p, data) in before.iter().filter(|b| !switch && !after.contains(b)) {
                let own = mods.iter().any(|m| m.list == *list && m.parts.iter().any(|(_, d)| d == data));
                assert!(own || !mods.iter().any(|m| m.waits_for(&before, p, data)), "{} was given away: {at}", p.display());
            }
        }
    }
    assert!(moved > 200 && refused > 20 && joined > 20, "{moved} {refused} {joined}");
}

/// Another window is refused the saves where the mod is now: this one took them along.
#[test]
fn a_window_that_has_a_mods_saves_has_them_where_the_mod_moves_to() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    mute(&h, LINE);
    h.call("edits_save", json!({})).ok();
    // As another Deadforge would ask for them.
    let free = |mod_at: &Path| {
        let dir = crate::extra::save_dir_for(mod_at);
        let name = format!("{}.lock", dir.file_name().unwrap().to_str().unwrap());
        let lock = dir.parent().unwrap().parent().unwrap().join("locks").join(name);
        std::fs::File::options().read(true).create(true).append(true).open(lock).unwrap().try_lock().is_ok()
    };
    assert!(!free(&pak));
    toggle(&h, &f, "pak05_dir.vpk", false);
    assert!(!free(&off), "another window could save over them unseen");
    assert!(free(&pak));
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    assert!(!free(&pak) && free(&off));
}

#[test]
fn saves_another_window_has_where_a_mod_moves_to_are_left_alone() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    std::fs::create_dir_all(off.parent().unwrap()).unwrap();
    let h = Harness::new();
    open(&h, &f, &pak);
    mute(&h, LINE);
    h.call("edits_save", json!({})).ok();
    let (old, new) = (crate::extra::save_dir_for(&pak), crate::extra::save_dir_for(&off));
    // Another Deadforge has the saves of the new place.
    let locks = new.parent().unwrap().parent().unwrap().join("locks");
    std::fs::create_dir_all(&locks).unwrap();
    let other = std::fs::File::create(locks.join(format!("{}.lock", new.file_name().unwrap().to_str().unwrap()))).unwrap();
    other.lock().unwrap();
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains("but not its saved changes") && e.contains("another Deadforge"), "{e}");
    assert_eq!((crate::saves::count(&old), new.join("manifest.json").exists()), (Some(1), false));
    // One that was set aside is told of too.
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    crate::saves::set_aside(&old).unwrap();
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.contains("but not its saved changes"), "{e}");
}

#[test]
fn a_mod_without_saved_changes_tells_only_of_notes_left_behind() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled").join("pak05_dir.vpk");
    std::fs::create_dir_all(off.parent().unwrap()).unwrap();
    let (old, new) = (crate::extra::save_dir_for(&pak), crate::extra::save_dir_for(&off));
    let locks = new.parent().unwrap().parent().unwrap().join("locks");
    std::fs::create_dir_all(&locks).unwrap();
    let other = std::fs::File::create(locks.join(format!("{}.lock", new.file_name().unwrap().to_str().unwrap()))).unwrap();
    other.lock().unwrap();
    let h = Harness::new();
    toggle(&h, &f, "pak05_dir.vpk", false);
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    // Notes of our packs are no saved changes, but they stay behind.
    open(&h, &f, &pak);
    mute(&h, LINE);
    install(&h, "pak05_dir.vpk");
    let notes = old.join("installed.json");
    let noted = std::fs::read(&notes).unwrap();
    std::fs::remove_file(old.join("manifest.json")).unwrap();
    let e = error(h.call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert!(e.starts_with("pak05_dir.vpk was moved to pak05_dir.vpk, but not the notes about its packs: another Deadforge"), "{e}");
    assert!(e.ends_with(&format!("The notes are still in {}.", notes.display())) && !e.contains("saved changes"), "{e}");
    assert!(off.exists() && std::fs::read(&notes).unwrap() == noted && !new.exists());
    // Once the other window is gone they go along again.
    drop(other);
    toggle(&h, &f, "_disabled/pak05_dir.vpk", true);
    toggle(&h, &f, "pak05_dir.vpk", false);
    assert!(std::fs::read(new.join("installed.json")).unwrap() == noted && !notes.exists());
}

#[test]
fn a_switch_takes_the_first_number_with_no_file_at_all() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (_, bytes) = downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    let there = ["PAK02_dir.vpk", "pak01_000.vpk", "pak05_000.vpk"];
    for n in there {
        std::fs::write(off.join(n), n).unwrap();
    }
    assert_eq!(toggle(&Harness::new(), &f, "pak05_dir.vpk", false), "_disabled/pak03_dir.vpk");
    assert!(std::fs::read(off.join("pak03_dir.vpk")).unwrap() == bytes);
    assert!(there.iter().all(|n| std::fs::read(off.join(n)).unwrap() == n.as_bytes()));
}

#[test]
fn a_switch_without_a_free_number_moves_nothing() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    downloaded(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    for n in 1..=99 {
        std::fs::write(off.join(format!("pak{n:02}_dir.vpk")), b"another mod").unwrap();
    }
    let before = all_files(&f);
    let e = error(Harness::new().call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert_eq!((e.as_str(), all_files(&f)), ("no free pak number left", before));
}

#[test]
fn a_zip_that_fails_leaves_the_older_one() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    in_parts(&f, "pak05_dir.vpk");
    let out = f.0.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let zip = out.join("mod.zip");
    std::fs::write(&zip, b"old").unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(f.addons().join("pak05_000.vpk")).unwrap();
    let export = || Harness::new().call("library_export", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "output": zip }));
    let e = error(export());
    assert!(e.starts_with("pak05_000.vpk: "), "{e}");
    assert_eq!((std::fs::read(&zip).unwrap(), std::fs::read_dir(&out).unwrap().count()), (b"old".to_vec(), 1));
    drop(lock);
    let size = export().ok().as_u64().unwrap();
    assert_eq!((std::fs::metadata(&zip).unwrap().len(), std::fs::read_dir(&out).unwrap().count()), (size, 1));
}

#[test]
fn the_library_calls_no_mod_torn_while_files_are_moved() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    in_parts(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    std::fs::rename(f.addons().join("pak05_000.vpk"), off.join("pak05_000.vpk")).unwrap();
    let h = Harness::new();
    let scan = || h.call("library_scan", json!({ "gameVpk": f.game_vpk() })).ok()["paks"][0].clone();
    let state = h.state();
    let moving = held(&state.files);
    let seen = scan();
    assert_eq!((&seen["id"], seen.get("torn")), (&json!("pak05_dir.vpk"), None));
    drop(moving);
    assert_eq!(scan()["torn"]["ready"], true);
}

#[test]
fn a_switch_of_a_mod_that_is_gone_moves_nothing() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = in_parts(&f, "pak05_dir.vpk");
    session(&f, &pak, |h| {
        shift(h);
        save(h);
    });
    std::fs::rename(&pak, f.0.join("taken_dir.vpk")).unwrap();
    let e = error(Harness::new().call("library_toggle", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "enable": false })));
    assert_eq!(e, "pak05_dir.vpk: not found in the addons folder");
    assert_eq!(all_files(&f), [vec!["pak05_000.vpk".to_string()], vec![]]);
    std::fs::rename(f.0.join("taken_dir.vpk"), &pak).unwrap();
    assert_eq!(session(&f, &pak, state)["saved"], true);
}

#[test]
fn a_zip_never_goes_over_the_mod_nor_takes_a_file_from_elsewhere() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let paks = [in_parts(&f, "pak05_dir.vpk"), on.join("pak05_000.vpk")];
    let bytes = paks.clone().map(|p| std::fs::read(p).unwrap());
    let export = |id: &Path, out: &Path| error(Harness::new().call("library_export", json!({ "dir": on, "id": id, "output": out })));
    for p in &paks {
        assert_eq!(export(Path::new("pak05_dir.vpk"), p), "pick another file than the mod itself");
    }
    assert!(paks.clone().map(|p| std::fs::read(p).unwrap()) == bytes);
    let other = f.0.join("pak07_dir.vpk");
    std::fs::copy(&paks[0], &other).unwrap();
    let zip = f.0.join("mod.zip");
    assert!(export(&other, &zip).ends_with("not found in the addons folder"));
    assert!(!zip.exists());
}

#[test]
fn a_torn_mod_is_not_zipped_without_its_data() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    in_parts(&f, "pak05_dir.vpk");
    let off = f.addons().join("_disabled");
    std::fs::create_dir_all(&off).unwrap();
    std::fs::rename(f.addons().join("pak05_000.vpk"), off.join("pak05_000.vpk")).unwrap();
    let zip = f.0.join("mod.zip");
    let e = error(Harness::new().call("library_export", json!({ "dir": f.addons(), "id": "pak05_dir.vpk", "output": zip })));
    assert!(e.starts_with("pak05_dir.vpk was not zipped. ") && e.contains(&torn_mods(&f)[0].1) && e.contains("Put it together"), "{e}");
    assert!(!zip.exists());
}

/// Whether a file beside `pak`, but not `pak` itself, has these bytes.
fn is_kept(pak: &Path, bytes: &[u8]) -> bool {
    files_in(pak.parent().unwrap()).iter().map(|n| pak.with_file_name(n)).any(|p| p != pak && std::fs::read(p).unwrap() == bytes)
}

/// Window A made the only backup, B counts on it, and then A is stopped.
#[test]
fn a_stopped_test_pack_leaves_the_backup_another_window_counts_on() {
    use std::sync::{mpsc::channel, Mutex};
    use tauri::{Listener, Manager};
    let _alone = held(&seams::ALONE);
    let soon = std::time::Duration::from_secs(60);
    // With another mod open in B, and with this one.
    for over in [false, true] {
        let f = Files::new();
        let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
        let test = json!({ "name": "pak05_dir.vpk", "launch": false });
        let (f, pak, test) = (&f, &pak, &test);
        let ((copied, a_copied), (packed, b_packed), (stopped, a_stopped)) = (channel(), channel(), channel::<()>());
        let r = std::thread::scope(|s| {
            let b = s.spawn(move || {
                let h = Harness::new();
                open(&h, f, &if over { pak.clone() } else { with_effect(f, "two_dir.vpk") });
                shift(&h);
                a_copied.recv_timeout(soon).unwrap();
                let wait = move || {
                    packed.send(()).unwrap();
                    a_stopped.recv_timeout(soon).unwrap();
                };
                *held(&seams::BEFORE_RENAME) = Some((pak.clone(), Box::new(wait)));
                h.call("test_in_game", test.clone()).ok().clone()
            });
            let a = Harness::new();
            open(&a, f, &with_effect(f, "one_dir.vpk"));
            let (app, first) = (a.window(), Mutex::new(Some((copied, b_packed))));
            a.window().listen_any("job", move |e| {
                let Some((copied, b_packed)) = held(&first).take() else { return };
                copied.send(()).unwrap();
                b_packed.recv_timeout(soon).unwrap();
                let e: Value = serde_json::from_str(e.payload()).unwrap();
                app.state::<crate::jobs::Jobs>().cancel(e["id"].as_u64().unwrap());
            });
            assert_eq!(error(a.call("test_in_game", test.clone())), "Cancelled.");
            stopped.send(()).unwrap();
            b.join().unwrap()
        });
        assert!(is_kept(pak, &theirs), "the mod is gone (over the open one: {over}): {:?}", files_in(&f.addons()));
        assert!(std::fs::read(r["backup"].as_str().unwrap()).unwrap() == theirs, "{r}");
    }
}

/// The backup is deleted, or something else is in it, while the pack is written.
#[test]
fn a_mod_whose_backup_is_lost_meanwhile_is_kept_and_told() {
    let _alone = held(&seams::ALONE);
    for over in [false, true] {
        for gone in [false, true] {
            let f = Files::new();
            let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
            let lose = |pak: &Path, copy: &str| {
                let copy = pak.with_file_name(copy);
                let lost = move || if gone { std::fs::remove_file(copy).unwrap() } else { std::fs::write(copy, b"another").unwrap() };
                *held(&seams::BEFORE_RENAME) = Some((pak.to_path_buf(), Box::new(lost)));
            };
            let h = Harness::new();
            open(&h, &f, &if over { pak.clone() } else { with_effect(&f, "one_dir.vpk") });
            shift(&h);
            lose(&pak, "pak05_dir.vpk.bak");
            let r = pack_now(&h);
            let at = PathBuf::from(r["backup"].as_str().unwrap());
            assert!(at != pak && std::fs::read(&at).is_ok_and(|b| b == theirs), "over {over}, gone {gone}: {r}");
            assert_eq!(packed_color(&pak), color(&h));
            if over {
                // The edits lie on the mod, not on what came to its first backup.
                assert_eq!(held(&h.state().replaced).as_ref().unwrap().original, at);
                edit(&h, "vfx_revert", json!({ "paths": null })).ok();
                assert_eq!(color(&h), own());
            }
            // The same while a backup is put back.
            let (pak, theirs) = downloaded(&f, "pak06_dir.vpk");
            s2_vpk::write_vpk(f.addons().join("pak06_dir.vpk.bak"), &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
            lose(&pak, "pak06_dir.vpk.bak2");
            let r = h.call("backup_restore", json!({ "pak": "pak06_dir.vpk", "backup": "pak06_dir.vpk.bak" })).ok().clone();
            assert!(std::fs::read(r["kept"].as_str().unwrap()).is_ok_and(|b| b == theirs), "gone {gone}: {r}");
            assert_eq!(packed_color(&pak), [1.0, 2.0, 3.0]);
        }
    }
}

/// A virus scanner opens the replaced file and does not let go of it.
#[test]
#[cfg(windows)]
fn a_replaced_file_that_can_not_be_deleted_is_told() {
    use std::os::windows::fs::OpenOptionsExt;
    let _alone = held(&seams::ALONE);
    let scan = || {
        let mut open = Vec::new();
        *held(&seams::BEFORE_DELETE) = Some(Box::new(move |p| {
            if open.is_empty() {
                open.push(std::fs::OpenOptions::new().read(true).share_mode(1).open(p).unwrap());
            }
        }));
    };
    let is_told = |r: &Value, pak: &Path, copy: &str, theirs: &[u8]| {
        *held(&seams::BEFORE_DELETE) = None;
        let left = r["left"].as_str().map(PathBuf::from).unwrap_or_else(|| panic!("not told: {r}, {:?}", files_in(pak.parent().unwrap())));
        let copy = Path::new(r[copy].as_str().unwrap());
        assert!(left != copy && left != pak, "{r}");
        assert!([&left, copy].iter().all(|p| std::fs::read(p).unwrap() == theirs), "{r}");
    };
    for over in [false, true] {
        let f = Files::new();
        let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
        let h = Harness::new();
        open(&h, &f, &if over { pak.clone() } else { with_effect(&f, "one_dir.vpk") });
        shift(&h);
        scan();
        is_told(&pack_now(&h), &pak, "backup", &theirs);
        assert_eq!(packed_color(&pak), color(&h));
        // The same while a backup is put back.
        let (pak, theirs) = downloaded(&f, "pak06_dir.vpk");
        s2_vpk::write_vpk(f.addons().join("pak06_dir.vpk.bak"), &[(EFFECT.into(), effect([1, 2, 3]))]).unwrap();
        scan();
        let r = h.call("backup_restore", json!({ "pak": "pak06_dir.vpk", "backup": "pak06_dir.vpk.bak" })).ok().clone();
        is_told(&r, &pak, "kept", &theirs);
        assert_eq!(packed_color(&pak), [1.0, 2.0, 3.0]);
        assert_eq!(pack_now(&h).get("left"), None);
    }
}

/// A Deadlock that was started this many minutes ago; none runs any more when it is dropped.
pub(super) struct Game;

impl Game {
    pub(super) fn started(minutes_ago: u64) -> Game {
        Game.again(minutes_ago)
    }

    fn again(self, minutes_ago: u64) -> Game {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        *held(&seams::DEADLOCK) = Some(now - minutes_ago * 60_000);
        self
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        *held(&seams::DEADLOCK) = None;
    }
}

#[test]
fn a_running_game_keeps_the_paks_it_loaded_and_leaves_new_names_free() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    std::fs::copy(&pak, f.addons().join("pak05_dir.vpk.bak")).unwrap();
    let h = Harness::new();
    open(&h, &f, &with_effect(&f, "one_dir.vpk"));
    shift(&h);
    save(&h);
    let pack = |name: &str| h.call("test_in_game", json!({ "name": name, "launch": false }));
    let is_held = |name: &str| {
        let i = h.call("game_addons", json!({})).ok().clone();
        let p = i["paks"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap().clone();
        (i["running"] == true, p["held"] == true)
    };
    let refused = |r| {
        let e = error(r);
        assert!(e.contains("Deadlock is running and may have pak0") && e.contains("not replaced"), "{e}");
    };
    assert_eq!(is_held("pak05_dir.vpk"), (false, false));
    let there = files_in(&f.addons());
    let game = Game::started(0);
    assert_eq!(is_held("pak05_dir.vpk"), (true, true));
    refused(pack("pak05_dir.vpk"));
    refused(h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })));
    assert_eq!(files_in(&f.addons()), there, "refused before anything is written");
    assert!(std::fs::read(&pak).unwrap() == theirs);

    // A new name, which a game that is still loading may have taken.
    assert_eq!(pack("pak06_dir.vpk").ok()["running"], true);
    assert_eq!(packed_color(&f.addons().join("pak06_dir.vpk")), color(&h));
    refused(pack("pak06_dir.vpk"));
    // It came long after this game was started; the other mod may have been swapped by anybody.
    let game = game.again(10);
    assert_eq!((is_held("pak06_dir.vpk"), is_held("pak05_dir.vpk")), ((true, false), (true, true)));
    pack("pak06_dir.vpk").ok();
    refused(pack("pak05_dir.vpk"));
    drop(game);
    assert_eq!(pack("pak05_dir.vpk").ok().get("running"), None);
}

#[test]
fn a_game_started_while_packing_keeps_its_pak_whole() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &with_effect(&f, "one_dir.vpk"));
    shift(&h);
    save(&h);
    let game = std::sync::Arc::new(std::sync::Mutex::new(None));
    let starts = game.clone();
    *held(&seams::BEFORE_RENAME) = Some((pak.clone(), Box::new(move || *held(&starts) = Some(Game::started(0)))));
    let e = error(h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })));
    assert!(e.contains("Deadlock is running"), "{e}");
    assert!(held(&game).take().is_some());
    assert!(std::fs::read(&pak).unwrap() == theirs);
    assert_eq!(files_in(&f.addons()), ["pak05_dir.vpk", "pak05_dir.vpk.bak"], "no half-written pack is left");
}

/// Every way to write a pack to a file the creator picks.
#[test]
fn no_route_writes_over_a_pak_the_running_game_may_hold() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let model = ("models/a.vmdl_c".to_string(), crate::packing::tests::compiled(&[]));
    f.game(vec![model, (EFFECT.into(), effect([1, 2, 3]))]);
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    downloaded(&f, "pak07_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &with_effect(&f, "one_dir.vpk"));
    h.call("extractor_open", json!({ "path": f.game_vpk() })).ok();
    shift(&h);
    save(&h);
    let there = files_in(&on);
    let mut game = Game::started(0);
    let routes = [
        ("pack_vpk", json!({ "onlyEdits": true })),
        ("extract_vpk", json!({ "paths": [EFFECT], "folders": [] })),
        ("library_vpk", json!({ "dir": on, "id": "pak07_dir.vpk" })),
        ("extractor_vpk", json!({ "paths": ["models/a.vmdl_c"] })),
        ("export_dmm", json!({})),
        ("library_export", json!({ "dir": on, "id": "pak07_dir.vpk" })),
    ];
    let to = |args: &Value, out: &Path| {
        let mut args = args.clone();
        args["output"] = json!(out);
        args
    };
    for (cmd, args) in &routes {
        // However the path is written.
        for out in [pak.clone(), f.0.join("mods").join("..").join(pak.strip_prefix(&f.0).unwrap()), on.join("PAK05_dir.vpk")] {
            let e = error(h.call(cmd, to(args, &out)));
            assert!(e.contains("Deadlock is running and may have") && e.contains("not replaced"), "{cmd}: {e}");
        }
        assert!(std::fs::read(&pak).unwrap() == theirs && files_in(&on) == there, "{cmd}: {:?}", files_in(&on));
    }
    for (n, (cmd, args)) in routes.iter().take(4).enumerate() {
        // A new name; again when the game has been running for long; and a file elsewhere at any time.
        let new = on.join(format!("pak{}_dir.vpk", 11 + n));
        game = game.again(0);
        h.call(cmd, to(args, &new)).ok();
        error(h.call(cmd, to(args, &new)));
        game = game.again(10);
        h.call(cmd, to(args, &new)).ok();
        game = game.again(0);
        let other = f.0.join("mods").join("pak05_dir.vpk");
        for _ in 0..2 {
            h.call(cmd, to(args, &other)).ok();
        }
    }
    drop(game);
    for (cmd, args) in routes.iter().take(4) {
        h.call(cmd, to(args, &pak)).ok();
    }
}

#[test]
fn a_running_game_lets_a_mod_be_turned_on_but_not_off() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    downloaded(&f, "pak07_dir.vpk");
    let h = Harness::new();
    let turn = |id: &str, enable: bool| h.call("library_toggle", json!({ "dir": on, "id": id, "enable": enable }));
    let r = turn("pak07_dir.vpk", false).ok().clone();
    assert!(!r["moved"].as_str().unwrap().contains("Deadlock"), "{r}");
    let refused = |r| {
        let e = error(r);
        assert!(e.contains("Deadlock is running and may have pak0") && e.contains("not turned off. Close Deadlock first."), "{e}");
    };

    let game = Game::started(10);
    refused(turn("pak05_dir.vpk", false));
    assert!(pak.is_file() && files_in(&off) == ["pak07_dir.vpk"]);
    let r = turn("_disabled/pak07_dir.vpk", true).ok().clone();
    assert_eq!(r["id"], "pak07_dir.vpk");
    assert!(r["moved"].as_str().unwrap().ends_with("Deadlock is running: it will see this after you restart it."), "{r}");
    // Its file is old, but this game was running when it came.
    turn("pak07_dir.vpk", false).ok();
    turn("_disabled/pak07_dir.vpk", true).ok();
    // The game was restarted: now it has it.
    let game = game.again(0);
    refused(turn("pak07_dir.vpk", false));
    let e = error(h.call("library_put_together", json!({ "dir": on, "id": "pak05_dir.vpk" })));
    assert!(e.contains("Deadlock is running") && e.contains("not moved"), "{e}");
    drop(game);
    turn("pak05_dir.vpk", false).ok();
    assert_eq!(files_in(&on), ["pak07_dir.vpk"]);
}
