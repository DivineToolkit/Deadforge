//! Scenario 8 (mod zip export, test in game into the sandbox) and scenario 9 (extractor and library).

use std::path::{Path, PathBuf};

use serde_json::json;

use super::inputs::{HUD_IMAGE, SWAP_SOURCE};
use super::s_edits::shift;
use super::scenarios::{open, particle, Ctx};

pub fn s08_dmm_and_test(c: &Ctx) {
    let mut s = c.scenario("08_dmm_test_in_game");
    open(c, &mut s);
    let p = particle(&mut s);
    s.edit("vfx_apply", json!({ "paths": [p], "recolor": shift() }));
    s.edit("voice_mute_clips", json!({ "clips": ["sounds/vo/haze/emote/haze_effort_dash_01.vsnd_c"], "mute": true }));
    let dmm = json!({ "output": c.sb.out().join("my_mod.zip"), "pakName": "pak42_dir.vpk", "omitBundledMedia": false });
    s.call("export_dmm", dmm.clone());
    s.call("edits_save", json!({}));
    s.call("export_dmm", dmm);
    s.call("game_addons", json!({}));
    let test = json!({ "name": "pak42_dir.vpk", "launch": false, "omitBundledMedia": false });
    s.call("edit_state", json!({}));
    s.call("test_in_game", test.clone());
    s.call("test_in_game", test);
    pin_times(&c.sb.addons());
    s.call("game_addons", json!({}));
    c.done(s);
}

/// Fixed change times, one second apart in name order, so lists sorted by time are stable.
pub fn pin_times(dir: &Path) {
    let mut files: Vec<PathBuf> = Vec::new();
    collect(dir, &mut files);
    files.sort();
    let start = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_767_225_600);
    for (i, f) in files.iter().enumerate() {
        std::fs::File::options().write(true).open(f).unwrap().set_modified(start + std::time::Duration::from_secs(i as u64)).unwrap();
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            collect(&e.path(), out);
        } else {
            out.push(e.path());
        }
    }
}

pub fn s09_extractor_library(c: &Ctx) {
    let mut s = c.scenario("09_extractor_library");
    s.call("extractor_open", json!({ "path": c.inp.game }));
    s.call("extractor_models", json!({}));
    s.call("extractor_preview", json!({ "path": SWAP_SOURCE }));
    s.call("extractor_glb", json!({ "path": SWAP_SOURCE }));
    s.call("extractor_image", json!({ "path": HUD_IMAGE, "max": 256 }));
    s.call("extractor_export", json!({ "paths": [SWAP_SOURCE], "outDir": c.sb.out().join("export"), "glb": true, "raw": true }));
    s.call("extractor_vpk", json!({ "paths": [SWAP_SOURCE], "output": c.sb.out().join("extracted_dir.vpk") }));
    std::fs::copy(&c.inp.mod_vpk, c.sb.addons().join("pak05_dir.vpk")).unwrap();
    pin_times(&c.sb.addons());
    // The page passes the game VPK it remembers; the library is the `addons` folder next to it.
    let game_vpk = c.sb.root.join("pak01_dir.vpk");
    let lib = s.call("library_scan", json!({ "gameVpk": game_vpk }));
    let dir = lib.ok()["dir"].clone();
    s.call("library_vpk", json!({ "dir": dir, "id": "pak05_dir.vpk", "output": c.sb.out().join("library_dir.vpk") }));
    s.call("library_extract", json!({ "dir": dir, "id": "pak05_dir.vpk", "outDir": c.sb.out(), "name": "My mod" }));
    s.call("library_export", json!({ "dir": dir, "id": "pak05_dir.vpk", "output": c.sb.out().join("library.zip") }));
    let off = s.call("library_toggle", json!({ "dir": dir, "id": "pak05_dir.vpk", "enable": false }));
    pin_times(&c.sb.addons());
    s.call("library_scan", json!({ "gameVpk": game_vpk }));
    s.call("library_toggle", json!({ "dir": dir, "id": off.ok()["id"], "enable": true }));
    pin_times(&c.sb.addons());
    s.call("library_scan", json!({ "gameVpk": game_vpk }));
    c.done(s);
}
