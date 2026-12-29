//! Scenario 39 (a mod whose files lie in two places), 40 (packs over a mod, and its backups put back), 41 (saves set aside),
//! 42 (packs kept for saves) and 43 (another folder for the cache).

use serde_json::{json, Value};

use super::inputs::{read, OTHER_PARTICLE, PICKED_PARTICLE};
use super::record::Scenario;
use super::s_edits::shift;
use super::s_install::pin_times;
use super::s_packs::{in_parts, small};
use super::scenarios::{open, Ctx, Place};

const PAK: &str = "pak05_dir.vpk";

/// When a file was last written, where nothing says when it was packed.
const VARIES: [&str; 1] = ["at"];

/// The mod `files` in numbered parts, one of which lies among the mods that are off.
pub fn in_two_places(s: &mut Scenario, at: &Place, files: &[(String, Vec<u8>)]) {
    let pak = in_parts(&at.addons, "pak05", files);
    let (part, off) = (pak.with_file_name("pak05_001.vpk"), at.addons.join("_disabled"));
    std::fs::create_dir_all(&off).unwrap();
    std::fs::rename(&part, off.join("pak05_001.vpk")).unwrap();
    let scan = |s: &mut Scenario| {
        pin_times(&at.addons);
        s.call("library_scan", json!({ "gameVpk": at.addons.with_file_name("pak01_dir.vpk") })).ok().clone()
    };
    let dir = scan(s)["dir"].clone();
    s.call("library_toggle", json!({ "dir": dir, "id": PAK, "enable": false }));
    // Another file has its place.
    std::fs::write(&part, b"another mod's").unwrap();
    scan(s);
    s.call("library_put_together", json!({ "dir": dir, "id": PAK }));
    std::fs::remove_file(&part).unwrap();
    s.call("library_put_together", json!({ "dir": dir, "id": PAK })).ok();
    scan(s);
    s.call("library_put_together", json!({ "dir": dir, "id": PAK })).ok();
    s.call("library_put_together", json!({ "dir": dir, "id": "pak06_dir.vpk" }));
}

pub fn s39_mod_in_two_places(c: &Ctx) {
    let mut s = c.scenario("39_mod_in_two_places");
    in_two_places(&mut s, &c.place(), &small(c));
    c.done(s);
}

fn test_in_game(s: &mut Scenario) {
    s.call("test_in_game", json!({ "name": PAK, "launch": false, "omitBundledMedia": false })).ok();
}

fn save_and_test(s: &mut Scenario) {
    s.call("edits_save", json!({})).ok();
    test_in_game(s);
}

fn recolor(s: &mut Scenario, effect: &str, recolor: Value) {
    s.edit("vfx_apply", json!({ "paths": [effect], "recolor": recolor })).ok();
}

/// The mod in addons packed over twice, the second time over another program's file, and both put back.
pub fn installed_over(s: &mut Scenario, at: &Place, effect: &str) {
    let pak = at.addons.join(PAK);
    at.open(s, &pak);
    s.call("game_addons", json!({}));
    recolor(s, effect, shift());
    save_and_test(s);
    s.call("edit_state", json!({}));
    s2_vpk::write_vpk(&pak, &[("other.txt".to_owned(), b"another program".to_vec())]).unwrap();
    test_in_game(s);
    s.call("game_addons", json!({}));
    let back = |s: &mut Scenario, backup: &str| s.call("backup_restore", json!({ "pak": PAK, "backup": backup }));
    back(s, "pak05_dir.vpk.bak9");
    back(s, "pak05_dir.vpk.bak").ok();
    s.call("edit_state", json!({}));
    s.call("vfx_edits", json!({}));
    back(s, "pak05_dir.vpk.bak2").ok();
    s.call("edit_state", json!({}));
    s.call("game_addons", json!({}));
}

/// `pak05` in addons with two effects of the game.
fn downloaded(c: &Ctx) {
    let game = s2_vpk::VpkArchive::open(&c.inp.game).unwrap();
    let files = [PICKED_PARTICLE, OTHER_PARTICLE].map(|p| (p.to_owned(), read(&game, p)));
    s2_vpk::write_vpk(c.sb.addons().join(PAK), &files).unwrap();
}

pub fn s40_installed_over(c: &Ctx) {
    let mut s = c.scenario("40_installed_over").varying(&VARIES);
    downloaded(c);
    installed_over(&mut s, &c.place(), PICKED_PARTICLE);
    // Lets go of the pack, which the sandbox deletes next.
    open(c, &mut s);
    c.done(s);
}

pub fn saves_set_aside(s: &mut Scenario, at: &Place, effect: &str) {
    let pak = at.addons.join(PAK);
    at.open(s, &pak);
    recolor(s, effect, shift());
    save_and_test(s);
    // The next session goes on from the pack as it is.
    at.open(s, &pak);
    s.call("edit_state", json!({}));
    s.call("edits_start_here", json!({}));
    s.edit("vfx_hide", json!({ "paths": [effect] })).ok();
    s.call("edits_save", json!({})).ok();
    let aside = |s: &mut Scenario| s.call("game_addons", json!({})).ok()["asides"][0]["name"].clone();
    let first = aside(s);
    s.call("aside_bring_back", json!({ "name": "../saves" }));
    s.call("aside_bring_back", json!({ "name": first })).ok();
    s.call("edits_load", json!({})).ok();
    s.call("vfx_edits", json!({}));
    let second = aside(s);
    s.edit("vfx_revert", json!({ "paths": null }));
    // Unsaved work is not lost.
    s.call("aside_bring_back", json!({ "name": second }));
    s.call("undo", json!({}));
    s.call("edits_save", json!({})).ok();
    s.call("aside_bring_back", json!({ "name": second })).ok();
    s.call("edits_load", json!({})).ok();
    s.call("vfx_edits", json!({}));
    at.save_then_pack(s, "brought_back_dir.vpk", true, false);
}

pub fn s41_saves_set_aside(c: &Ctx) {
    let mut s = c.scenario("41_saves_set_aside").varying(&VARIES);
    downloaded(c);
    saves_set_aside(&mut s, &c.place(), PICKED_PARTICLE);
    open(c, &mut s);
    c.done(s);
}

/// Each session starts from the pack as it is, saves and packs over it.
pub fn packs_for_saves(s: &mut Scenario, at: &Place, effect: &str) {
    let pak = at.addons.join(PAK);
    for n in 0..6 {
        at.open(s, &pak);
        s.call("edits_start_here", json!({}));
        recolor(s, effect, json!({ "mode": "pick", "color": [10 + n, 20, 200], "keepBrightness": false }));
        save_and_test(s);
    }
    s.call("game_addons", json!({}));
    s.call("backups_free", json!({})).ok();
    s.call("game_addons", json!({}));
    s.call("backups_free", json!({})).ok();
}

pub fn s42_packs_for_saves(c: &Ctx) {
    let mut s = c.scenario("42_packs_for_saves").varying(&VARIES);
    downloaded(c);
    packs_for_saves(&mut s, &c.place(), PICKED_PARTICLE);
    open(c, &mut s);
    c.done(s);
}

pub fn s43_cache_folder(c: &Ctx) {
    let mut s = c.scenario("43_cache_folder").varying(&["free"]);
    s.call("cache_folder", json!({ "folder": c.sb.out().join("nowhere") }));
    s.call("cache_folder", json!({ "folder": c.sb.out() })).ok();
    s.call("cache_info", json!({}));
    // Nothing is being made, so no model waits to be drawn, and a picture nobody asked for is dropped.
    s.call("cache_model_next", json!({})).raw();
    s.call("cache_model_put", json!({ "path": "models/none.vmdl_c", "picture": "" }));
    s.call("model_thumb_kept", json!({ "path": "models/none.vmdl_c" }));
    s.call("cache_folder", json!({ "folder": null })).ok();
    c.done(s);
}
