//! Scenario 20 (files the Browser and Images pages write, model sources, titles from a file, model builds)
//! and 23 (saved edits loaded again by a fresh app, and the load's errors).

use serde_json::json;

use super::harness::Harness;
use super::inputs::{HUD_IMAGE, PICKED_PARTICLE, SWAP_SOURCE};
use super::s_edits::shift;
use super::s_select::TITLE_SVG;
use super::scenarios::{open, save_then_pack, Ctx};

/// The mod's second HUD picture.
const OTHER_IMAGE: &str = "panorama/images/hud/abilities/archer/archer_charged_shot_psd.vtex_c";

pub fn s20_files_out(c: &Ctx) {
    let mut s = c.scenario("20_files_out");
    open(c, &mut s);
    s.call("image_list", json!({ "prefix": "panorama/images/" }));
    s.call("extract_entries", json!({ "paths": [HUD_IMAGE], "outDir": c.sb.out().join("entries") }));
    s.call("extract_folder", json!({ "dir": "particles/abilities/abrams", "outDir": c.sb.out().join("folder"), "game": false }));
    s.call("image_save", json!({ "path": HUD_IMAGE, "out": c.sb.out().join("ability_activate.png") }));
    let images = c.sb.out().join("images");
    std::fs::create_dir_all(&images).unwrap();
    // Twice into one folder: the second keeps the first's files.
    s.call("images_save", json!({ "paths": [HUD_IMAGE, OTHER_IMAGE], "dir": images }));
    s.call("images_save", json!({ "paths": [HUD_IMAGE], "dir": images }));
    s.call("model_sources", json!({ "source": c.inp.source_vpk }));
    s.call("model_sources", json!({ "source": c.inp.mod_vpk }));
    let svg = c.sb.inputs().join("title.svg");
    std::fs::write(&svg, TITLE_SVG).unwrap();
    s.call("svg_read", json!({ "path": svg }));
    s.call("svg_read", json!({ "path": c.sb.inputs().join("missing.svg") }));
    s.call("model_thumb_kept", json!({ "path": SWAP_SOURCE }));
    s.call("model_prepare", json!({ "path": SWAP_SOURCE }));
    c.done(s);
}

pub fn s23_restart_load(c: &Ctx) {
    // Declared first, so it outlives the scenario that switches to it.
    let fresh: Harness;
    let mut s = c.scenario("23_restart_load");
    open(c, &mut s);
    s.call("edits_load", json!({}));
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": shift() }));
    s.edit("voice_mute_clips", json!({ "clips": ["sounds/vo/haze/emote/haze_effort_dash_01.vsnd_c"], "mute": true }));
    s.edit("texture_alpha", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png, "outline": true }));
    s.call("edits_save", json!({}));
    let left = s.h.take_events();
    assert!(left.is_empty(), "scenario 23: the first app has events waiting before the restart: {left:?}");
    // The app started again: new state, same saves folder.
    fresh = Harness::new();
    s.h = &fresh;
    s.call("edit_state", json!({}));
    s.call("edits_load", json!({}));
    open(c, &mut s);
    s.call("edit_state", json!({}));
    s.call("edits_load", json!({}));
    s.call("edit_state", json!({}));
    s.call("vfx_edits", json!({}));
    s.call("voice_edits", json!({}));
    s.call("texture_edits", json!({}));
    s.call("edited_paths", json!({}));
    // A damaged save (fixed text, so no path or length reaches the error), put back afterwards so it is kept whole.
    let manifest = std::fs::read_dir(c.sb.root.join("appdata").join("Deadforge").join("saves")).unwrap().next().unwrap().unwrap().path().join("manifest.json");
    let whole = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, r#"{"vpk": "#).unwrap();
    s.call("edits_load", json!({}));
    std::fs::write(&manifest, &whole).unwrap();
    s.call("edit_state", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    c.done(s);
}
