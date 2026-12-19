//! Scenario 11 (hero title and names), 12 (physics added to a model without any) and 13 (undo, save, load).

use serde_json::{json, Value};

use super::inputs::{pinned, ADDED_CHAIN, HUD_IMAGE};
use super::s_anim::menu_slot;
use super::s_edits::shift;
use super::scenarios::{open, particle, save_then_pack, Ctx};

pub const NO_PHYSICS: &str = "models/heroes_staging/digger/digger.vmdl_c";
pub const TITLE_SVG: &str =
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="50" viewBox="0 0 200 50"><path d="M0 0 L200 0 L200 50 Z" fill="#ffffff"/></svg>"##;

pub fn s11_hero_select(c: &Ctx) {
    let mut s = c.scenario("11_hero_title_and_names");
    open(c, &mut s);
    s.call("select_heroes", json!({}));
    s.call("select_text", json!({ "code": "haze" }));
    s.call("hero_names", json!({}));
    s.edit("hero_title_set", json!({ "code": "haze", "svg": TITLE_SVG }));
    s.edit("hero_name_set", json!({ "code": "hornet", "name": "Golden" }));
    s.edit("hero_name_set", json!({ "code": "haze", "name": "Second" }));
    s.call("texture_edits", json!({}));
    s.call("select_text", json!({ "code": "haze" }));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    s.edit("hero_name_set", json!({ "code": "hornet", "name": null }));
    s.call("texture_edits", json!({}));
    c.done(s);
}

/// The first free bone pair under a moving parent, as the Physics page offers it.
fn chain(offer: &Value) -> Value {
    let bones = offer["bones"].as_array().unwrap();
    let free = |x: &Value| !x["body"].as_bool().unwrap() && x["cloth"].is_null();
    let tip = bones
        .iter()
        .find(|x| {
            let p = x["parent"].as_i64().unwrap();
            p >= 0 && free(x) && free(&bones[p as usize]) && bones[p as usize]["pos"] != x["pos"]
        })
        .unwrap();
    let c = json!({ "bones": [bones[tip["parent"].as_i64().unwrap() as usize]["name"], tip["name"]] });
    pinned("added chain", &c["bones"], json!(ADDED_CHAIN));
    c
}

pub fn s12_physics_add(c: &Ctx) {
    let mut s = c.scenario("12_physics_add");
    open(c, &mut s);
    s.call("phys_models", json!({ "game": true }));
    s.call("phys_read", json!({ "path": NO_PHYSICS }));
    let offer = s.call("phys_bones", json!({ "path": NO_PHYSICS }));
    let settings = json!({ "groups": {}, "colliders": {}, "added": [chain(offer.ok())], "added_body": [], "loose": 0.0 });
    s.call("phys_preview", json!({ "path": NO_PHYSICS, "settings": settings }));
    s.edit("phys_apply", json!({ "path": NO_PHYSICS, "settings": settings }));
    s.call("phys_read", json!({ "path": NO_PHYSICS }));
    s.call("phys_edits", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    c.done(s);
}

pub fn s13_undo_save_load(c: &Ctx) {
    let mut s = c.scenario("13_undo_redo_save_load");
    open(c, &mut s);
    let p = particle(&mut s);
    let (ui, slot, _) = menu_slot(&mut s);
    s.edit("vfx_apply", json!({ "paths": [p], "recolor": shift() }));
    s.edit("voice_mute_clips", json!({ "clips": ["sounds/vo/haze/emote/haze_effort_dash_01.vsnd_c"], "mute": true }));
    s.edit("texture_alpha", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png, "outline": true }));
    s.edit("anim_loop", json!({ "graph": ui, "slot": slot["index"], "on": !slot["looping"].as_bool().unwrap() }));
    s.edit("hero_name_set", json!({ "code": "hornet", "name": "Golden" }));
    s.call("edit_state", json!({}));
    for _ in 0..3 {
        s.call("undo", json!({}));
    }
    s.call("edit_state", json!({}));
    for _ in 0..2 {
        s.call("redo", json!({}));
    }
    s.call("edit_state", json!({}));
    s.call("texture_edits", json!({}));
    s.call("edits_save", json!({}));
    open(c, &mut s);
    s.call("edit_state", json!({}));
    s.call("edits_load", json!({}));
    s.call("edit_state", json!({}));
    s.call("vfx_edits", json!({}));
    s.call("voice_edits", json!({}));
    s.call("texture_edits", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    c.done(s);
}
