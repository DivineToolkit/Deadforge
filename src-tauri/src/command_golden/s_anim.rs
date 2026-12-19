//! Scenario 3 (animation swap into a menu graph, soften, loop, revert) and scenario 7 (menu cameras).

use serde_json::{json, Value};

use super::inputs::HERO_MODEL;
use super::record::Scenario;
use super::scenarios::{open, save_then_pack, tuned, Ctx};

pub const HERO_SKELETON: &str = "models/heroes_staging/haze/haze.vnmskel";

/// The hero_ui graph of the hero, its first played slot, and a clip of the skeleton to put there.
pub fn menu_slot(s: &mut Scenario) -> (String, Value, Value) {
    let graphs = s.call("anim_graphs", json!({ "variation": "haze" }));
    let ui = graphs.ok().as_array().unwrap().iter().find(|g| g["name"] == "hero_ui").map(|g| g["path"].as_str().unwrap().to_string()).unwrap();
    let view = s.call("anim_graph", json!({ "path": ui }));
    let slot = view.ok()["info"]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["clip"].as_str().unwrap().ends_with(".vnmclip") && !x["used_by"].as_array().unwrap().is_empty())
        .unwrap()
        .clone();
    let clips = s.call("anim_clips", json!({ "skeleton": HERO_SKELETON }));
    let clip = clips
        .ok()
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["embedded"].is_null() && x["head_turn"].is_number() && !x["clip"].as_str().unwrap().eq_ignore_ascii_case(slot["clip"].as_str().unwrap()))
        .unwrap()
        .clone();
    (ui, slot, clip)
}

pub fn s03_animation(c: &Ctx) {
    let mut s = c.scenario("03_animation");
    open(c, &mut s);
    s.call("anim_heroes", json!({}));
    let (ui, slot, clip) = menu_slot(&mut s);
    s.edit("anim_swap", json!({ "graph": ui, "original": slot["clip"], "new": clip["clip"], "embedded": null, "skeleton": HERO_SKELETON }));
    s.call("anim_graph", json!({ "path": ui }));
    s.edit("anim_soften", json!({ "skeleton": HERO_SKELETON, "clip": clip["clip"], "on": true, "embedded": null }));
    s.edit("anim_loop", json!({ "graph": ui, "slot": slot["index"], "on": !slot["looping"].as_bool().unwrap() }));
    let clips = s.call("anim_clips", json!({ "skeleton": HERO_SKELETON }));
    if let Some(e) = clips.ok().as_array().unwrap().iter().find(|x| x["embedded"].is_string()).cloned() {
        let view = s.call("anim_graph", json!({ "path": ui }));
        let other = view.ok()["info"]["slots"].as_array().unwrap().iter().filter(|x| !x["used_by"].as_array().unwrap().is_empty()).nth(1).unwrap().clone();
        s.edit("anim_swap", json!({ "graph": ui, "original": other["clip"], "new": e["clip"], "embedded": e["embedded"], "skeleton": HERO_SKELETON }));
    } else {
        s.skipped("anim_swap_embedded", "the hero's model has no embedded animations");
    }
    s.call("anim_graphs", json!({ "variation": "haze" }));
    s.call("edited_paths", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    s.edit("anim_revert", json!({ "graph": null }));
    s.call("edited_paths", json!({}));
    c.done(s);
}

pub fn s07_menu_cameras(c: &Ctx) {
    let mut s = c.scenario("07_menu_camera_repair");
    open(c, &mut s);
    s.call("edited_paths", json!({}));
    s.call("anim_heroes", json!({}));
    s.call("edited_paths", json!({}));
    s.call("edit_state", json!({}));
    s.call("game_addons", json!({}));
    // The repaired model equals the game's, so a pack of the edits has nothing left in it.
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    let extract = |name: &str| json!({ "paths": [HERO_MODEL], "folders": [], "game": false, "output": c.sb.out().join(name) });
    s.call("extract_vpk", extract("repaired_dir.vpk"));
    // Today's behaviour: physics reads the model without the repair, and wins over it.
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    s.call("extract_vpk", extract("with_physics_dir.vpk"));
    c.done(s);
}
