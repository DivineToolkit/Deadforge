//! Scenario 4 (heat, recolor and hide in each order), 5 (the merge order of a pack) and 6 (model revert).

use serde_json::{json, Value};

use super::inputs::{pinned, HERO_MODEL, MENU_SWAP_CLIP, OTHER_PARTICLE, SWAP_SOURCE};
use super::record::Scenario;
use super::s_anim::HERO_SKELETON;
use super::scenarios::{open, particle, save_then_pack, tuned, Ctx};

pub fn shift() -> Value {
    json!({ "mode": "shift", "t": { "hue": 120.0, "sat": 1.2, "val": 0.9 } })
}

fn stops() -> Value {
    json!([{ "pos": 0.0, "rgb": [255, 255, 255] }, { "pos": 0.5, "rgb": [255, 128, 0] }, { "pos": 1.0, "rgb": [128, 0, 0] }])
}

pub fn s04_particles(c: &Ctx) {
    let mut s = c.scenario("04_heat_recolor_hide");
    open(c, &mut s);
    let p = particle(&mut s);
    let files = s.call("vfx_list", json!({ "includeGame": false, "heroes": null }));
    let q = files.ok()["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().to_string()).find(|x| *x != p).unwrap();
    pinned("second particle", &json!(q), json!(OTHER_PARTICLE));
    s.edit("vfx_apply", json!({ "paths": [p], "recolor": shift() }));
    s.edit("vfx_heat", json!({ "paths": [p], "stops": stops() }));
    s.call("vfx_edits", json!({}));
    s.edit("vfx_apply", json!({ "paths": [p], "recolor": { "mode": "pick", "color": [40, 160, 255], "keepBrightness": true } }));
    s.call("vfx_edits", json!({}));
    s.edit("vfx_hide", json!({ "paths": [q] }));
    s.edit("vfx_heat", json!({ "paths": [q], "stops": stops() }));
    s.call("vfx_edits", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    s.edit("vfx_revert", json!({ "paths": [p] }));
    s.call("vfx_edits", json!({}));
    c.done(s);
}

fn swap(c: &Ctx, s: &mut Scenario) {
    s.edit("model_replace", json!({ "target": HERO_MODEL, "source": c.inp.source_vpk, "model": SWAP_SOURCE }));
    s.call("model_edits", json!({}));
}

pub fn s05_merge(c: &Ctx) {
    let mut s = c.scenario("05_merge_order_pack");
    open(c, &mut s);
    swap(c, &mut s);
    s.edit("texture_image", json!({ "path": c.inp.swap_material, "pngPath": c.inp.png }));
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    let clips = s.call("anim_clips", json!({ "skeleton": HERO_SKELETON }));
    let clip = clips.ok().as_array().unwrap().iter().find(|x| x["embedded"].is_null() && x["head_turn"].is_number()).unwrap()["clip"].clone();
    pinned("softened clip", &clip, json!(MENU_SWAP_CLIP));
    s.edit("anim_soften", json!({ "skeleton": HERO_SKELETON, "clip": clip, "on": true, "embedded": null }));
    let p = particle(&mut s);
    s.edit("vfx_apply", json!({ "paths": [p], "recolor": shift() }));
    s.call("edited_paths", json!({}));
    s.call("game_addons", json!({}));
    save_then_pack(c, &mut s, "full_dir.vpk", false, false);
    save_then_pack(c, &mut s, "edits_dir.vpk", true, true);
    c.done(s);
}

pub fn s06_model_revert(c: &Ctx) {
    let mut s = c.scenario("06_model_revert_keeps_physics");
    open(c, &mut s);
    swap(c, &mut s);
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    s.call("phys_edits", json!({}));
    s.edit("model_revert", json!({ "targets": [HERO_MODEL] }));
    s.call("model_edits", json!({}));
    s.call("phys_edits", json!({}));
    s.call("edited_paths", json!({}));
    // The physics edit was built on the swapped model and goes with it: nothing is left to pack.
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    c.done(s);
}
