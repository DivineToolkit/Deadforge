//! Scenario 15 (packs and test-in-game as the page sends them, refusals), 16 (undo and redo), 17 (edits on one file),
//! 24 (edits built on other edits) and 25 (alpha patches on materials).

use serde_json::json;

use super::inputs::{pinned, HERO_MODEL, HUD_IMAGE, PICKED_PARTICLE, SWAP_SOURCE};
use super::s_anim::{menu_slot, HERO_SKELETON};
use super::s_edits::shift;
use super::s_install::pin_times;
use super::scenarios::{open, particle, save_then_pack, tuned, Ctx};

pub fn s15_unsaved_pack_and_test(c: &Ctx) {
    let mut s = c.scenario("15_unsaved_pack_and_refusals");
    open(c, &mut s);
    let pack = |name: &str, only_edits: bool| json!({ "output": c.sb.out().join(name), "onlyEdits": only_edits, "omitBundledMedia": false });
    s.call("pack_vpk", pack("nothing_changes_dir.vpk", true));
    let p = particle(&mut s);
    s.edit("vfx_apply", json!({ "paths": [p], "recolor": shift() }));
    s.call("edit_state", json!({}));
    // The sidebar packs without the page's unsaved check.
    s.call("pack_vpk", pack("unsaved_changes_dir.vpk", true));
    s.call("pack_vpk", pack("unsaved_dir.vpk", false));
    // The page offers the first free slot of the addons folder.
    let addons = s.call("game_addons", json!({}));
    let free = addons.ok()["free"].clone();
    pinned("free addons slot", &free, json!("pak01_dir.vpk"));
    s.call("test_in_game", json!({ "name": free, "launch": false, "omitBundledMedia": false }));
    s.call("edit_state", json!({}));
    s.call("pack_vpk", pack("plain.vpk", false));
    s.call("pack_vpk", json!({ "output": c.inp.mod_vpk, "onlyEdits": false, "omitBundledMedia": false }));
    s.call("edits_save", json!({}));
    s.call("export_dmm", json!({ "output": c.sb.out().join("my_mod.zip"), "pakName": null, "omitBundledMedia": false }));
    // The Voicelines page leaves `omitBundledMedia` out.
    s.call("edit_state", json!({}));
    s.call("pack_vpk", json!({ "output": c.sb.out().join("voice_dir.vpk"), "onlyEdits": true }));
    pin_times(&c.sb.addons());
    s.call("game_addons", json!({}));
    c.done(s);
}

pub fn s16_undo_every_kind(c: &Ctx) {
    let mut s = c.scenario("16_undo_every_kind");
    open(c, &mut s);
    s.call("undo", json!({}));
    s.call("redo", json!({}));
    s.call("edit_state", json!({}));
    // A refused edit on a clean mod: the checkpoint is discarded.
    s.edit("hero_name_set", json!({ "code": "haze", "name": "a\"b" }));
    s.call("edit_state", json!({}));
    // A swap drops the physics of its target; undo brings both back in turn.
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    s.edit("model_replace", json!({ "target": HERO_MODEL, "source": c.inp.source_vpk, "model": SWAP_SOURCE }));
    s.call("phys_edits", json!({}));
    s.call("model_edits", json!({}));
    s.call("undo", json!({}));
    s.call("phys_edits", json!({}));
    s.call("model_edits", json!({}));
    s.call("undo", json!({}));
    s.call("phys_edits", json!({}));
    let heroes = s.call("anim_heroes", json!({}));
    let skel = heroes.ok().as_array().unwrap().iter().find(|h| h["variation"] == "haze").unwrap()["skeleton"].clone();
    pinned("hero skeleton", &skel, json!(HERO_SKELETON));
    let (ui, slot, clip) = menu_slot(&mut s);
    s.edit("anim_swap", json!({ "graph": ui, "original": slot["clip"], "new": clip["clip"], "embedded": null, "skeleton": skel }));
    s.edit("anim_soften", json!({ "skeleton": skel, "clip": clip["clip"], "on": true, "embedded": clip["embedded"] }));
    s.call("edited_paths", json!({}));
    s.call("undo", json!({}));
    s.call("edited_paths", json!({}));
    s.call("undo", json!({}));
    s.call("edited_paths", json!({}));
    s.call("redo", json!({}));
    s.call("edited_paths", json!({}));
    // A new edit drops what could be redone.
    s.call("undo", json!({}));
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": shift() }));
    s.call("redo", json!({}));
    s.call("edit_state", json!({}));
    c.done(s);
}

pub fn s17_edits_on_one_file(c: &Ctx) {
    let mut s = c.scenario("17_edits_on_one_file");
    open(c, &mut s);
    s.edit("texture_image", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png }));
    s.edit("texture_alpha", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png, "outline": true }));
    s.call("texture_edits", json!({}));
    s.edit("vfx_hide", json!({ "paths": [PICKED_PARTICLE] }));
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": shift() }));
    s.call("vfx_edits", json!({}));
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    s.call("phys_edits", json!({}));
    s.edit("phys_revert", json!({ "path": HERO_MODEL }));
    s.call("phys_edits", json!({}));
    s.call("phys_read", json!({ "path": HERO_MODEL }));
    s.call("edited_paths", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    c.done(s);
}

pub fn s24_dependents(c: &Ctx) {
    let mut s = c.scenario("24_dependents");
    open(c, &mut s);
    let swap = json!({ "target": HERO_MODEL, "source": c.inp.source_vpk, "model": SWAP_SOURCE });
    let extract = |name: &str| json!({ "paths": [HERO_MODEL], "folders": [], "game": false, "output": c.sb.out().join(name) });
    // A picture and physics made on a swapped model, then the swap reverted.
    s.edit("model_replace", swap.clone());
    s.edit("texture_image", json!({ "path": c.inp.swap_material, "pngPath": c.inp.png }));
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    s.call("edited_paths", json!({}));
    s.edit("model_revert", json!({ "targets": [HERO_MODEL] }));
    s.call("texture_edits", json!({}));
    s.call("phys_edits", json!({}));
    s.call("edited_paths", json!({}));
    // Physics made before the camera repair; then the repair; then the repair reverted.
    let settings = tuned(&mut s, HERO_MODEL);
    s.edit("phys_apply", json!({ "path": HERO_MODEL, "settings": settings }));
    s.call("extract_vpk", extract("physics_dir.vpk"));
    s.call("anim_heroes", json!({}));
    s.call("extract_vpk", extract("repaired_dir.vpk"));
    s.edit("anim_revert", json!({ "graph": null }));
    s.call("phys_edits", json!({}));
    s.call("extract_vpk", extract("reverted_dir.vpk"));
    // The repair again, then a swap of the repaired model, then the hero list once more.
    s.call("anim_heroes", json!({}));
    s.edit("model_replace", swap);
    s.call("anim_heroes", json!({}));
    s.call("edited_paths", json!({}));
    s.call("extract_vpk", extract("swapped_dir.vpk"));
    c.done(s);
}

pub const OPAQUE_MATERIAL: &str = "models/heroes_staging/hornet_v3/materials/vindicta_headv2.vmat_c";
pub const ALPHA_TEST_MATERIAL: &str = "models/heroes_wip/artist/materials/artist_hair_cards.vmat_c";

pub fn s25_alpha_patch(c: &Ctx) {
    let mut s = c.scenario("25_alpha_patch");
    open(c, &mut s);
    // An opaque material becomes alpha tested; one that tests alpha already keeps its mode.
    let opaque = s.edit("texture_alpha", json!({ "path": OPAQUE_MATERIAL, "pngPath": c.inp.png, "outline": true }));
    let undo = json!({ "paths": [opaque.ok()["texture"], opaque.ok()["outline"]] });
    s.edit("texture_alpha", json!({ "path": ALPHA_TEST_MATERIAL, "pngPath": c.inp.png, "outline": true }));
    s.call("texture_edits", json!({}));
    s.call("edited_paths", json!({}));
    s.call("preview_texture", json!({ "path": OPAQUE_MATERIAL, "maxDim": 256 }));
    // Saved, loaded back and packed.
    s.call("edits_save", json!({}));
    s.call("edits_load", json!({}));
    s.call("edited_paths", json!({}));
    save_then_pack(c, &mut s, "alpha_dir.vpk", true, false);
    // The page's undo names the texture and the outline; the material and its metalness go with them.
    s.edit("texture_revert", undo);
    s.call("texture_edits", json!({}));
    s.call("edited_paths", json!({}));
    s.call("undo", json!({}));
    s.call("edited_paths", json!({}));
    // A material the rules do not cover is refused and nothing is written.
    s.edit("texture_alpha", json!({ "path": "materials/dev/zipline_cylinder_glow.vmat_c", "pngPath": c.inp.png, "outline": true }));
    s.call("edited_paths", json!({}));
    // A patch on a material a swap brought goes when the swap is reverted.
    s.call("texture_revert", json!({ "paths": null }));
    s.edit("model_replace", json!({ "target": HERO_MODEL, "source": c.inp.source_vpk, "model": SWAP_SOURCE }));
    s.edit("texture_alpha", json!({ "path": c.inp.swap_material, "pngPath": c.inp.png, "outline": true }));
    s.call("edited_paths", json!({}));
    s.edit("model_revert", json!({ "targets": [HERO_MODEL] }));
    s.call("edited_paths", json!({}));
    // Both materials of a shared colour texture patched: neither writes it, and the page's undo of the first leaves the second.
    let head = s.edit("texture_alpha", json!({ "path": SHARED_HEAD, "pngPath": c.inp.png, "outline": true }));
    s.edit("texture_alpha", json!({ "path": SHARED_INVIS, "pngPath": c.inp.png, "outline": true }));
    s.call("edited_paths", json!({}));
    // The page sends the outline only when there is one.
    let paths: Vec<&serde_json::Value> = [&head.ok()["texture"], &head.ok()["outline"]].into_iter().filter(|p| !p.is_null()).collect();
    s.edit("texture_revert", json!({ "paths": paths }));
    s.call("edited_paths", json!({}));
    c.done(s);
}

const SHARED_HEAD: &str = "models/heroes_staging/haze/materials/hazev2_head.vmat_c";
const SHARED_INVIS: &str = "models/heroes_staging/haze/materials/hazev2_head_invis.vmat_c";
