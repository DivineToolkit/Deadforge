//! Scenario 26 (another effect for an ability), 28 (the effect editor), 29 (recolor, then hide), 30 (what the Effects page
//! says of an effect) and 31 (the game's own archive opened).

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::inputs::{read, PICKED_PARTICLE};
use super::record::Scenario;
use super::s_edits::shift;
use super::scenarios::{open, open_at, save_then_pack, Ctx};
use crate::ability_data::{path, renamed, Named};

pub const ICE: &str = "ability_ice_grenade";
pub const PREVIEW: &str = "m_previewParticle";
pub const ICE_PREVIEW: &str = "particles/abilities/kelvin/kelvin_ice_grenade_preview.vpcf_c";
/// The server starts this one.
const EXPLODE: &str = "m_ExplodeParticle";
const BOLO: &str = "ability_kali_trappers_bolo";
const BOLO_PREVIEW: &str = "particles/abilities/kali/kali_bolo_preview.vpcf_c";
/// A copy as an older pack of the mod holds it. The next copy goes into its folder, which has a random name otherwise.
const OLD_COPY: &str = "particles/deadforge/ice_1/by_ability/ability_kali_trappers_bolo/kali_bolo_preview.vpcf";
const RING: &str = "particles/abilities/kelvin/kelvin_ice_grenade_explode_ring_v2.vpcf_c";

/// The game's ability data with other texts in it.
fn data(game: &s2_vpk::VpkArchive, texts: &[(&str, &str, &str)]) -> (String, Vec<u8>) {
    let mut names = BTreeMap::<String, BTreeMap<String, Named>>::new();
    for (ability, field, name) in texts {
        let named = Named { name: (*name).into(), was: String::new(), class: String::new() };
        names.entry((*ability).into()).or_default().insert((*field).into(), named);
    }
    (path().into(), renamed(&read(game, path()), &names).unwrap())
}

pub fn most(value: i64) -> Value {
    json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": value } }])
}

pub fn s26_ability_data(c: &Ctx) {
    let mut s = c.scenario("26_ability_data");
    let game = s2_vpk::VpkArchive::open(&c.inp.game).unwrap();
    let made = |name: &str, files: [(String, Vec<u8>); 2]| {
        let p = c.sb.inputs().join(name);
        s2_vpk::write_vpk(&p, &files).unwrap();
        p
    };
    let ours = made("ice_dir.vpk", [(format!("{OLD_COPY}_c"), read(&game, BOLO_PREVIEW)), data(&game, &[(BOLO, PREVIEW, OLD_COPY)])]);
    open_at(c, &mut s, &ours);
    s.call("ability_previews", json!({ "effect": ICE_PREVIEW }));
    let copy = s.edit("ability_effect_own", json!({ "ability": ICE, "field": PREVIEW })).ok()["path"].clone();
    s.call("ability_previews", json!({ "effect": copy }));
    s.step("most particles", "effect_edit_apply", json!({ "path": copy, "label": "most particles", "ops": most(7), "drop": false })).ok();
    // The server's place takes no other name.
    s.edit("ability_effect_own", json!({ "ability": ICE, "field": EXPLODE }));
    s.edit("ability_effect_set", json!({ "ability": ICE, "field": EXPLODE, "effect": copy }));
    s.call("pack_unplayed", json!({ "onlyEdits": false }));
    s.call("edits_save", json!({}));
    open_at(c, &mut s, &ours);
    s.call("edits_load", json!({}));
    s.call("edit_state", json!({}));
    s.call("edited_paths", json!({}));
    save_then_pack(c, &mut s, "full_dir.vpk", false, false);
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    // The game's effect back: the copy has work in it and stays, but no pack holds it.
    s.edit("ability_effect_set", json!({ "ability": ICE, "field": PREVIEW, "effect": null }));
    save_then_pack(c, &mut s, "left_out_dir.vpk", false, false);
    // A mod from elsewhere: a new name where only the server starts it, and another sound in the data.
    let texts = [(ICE, EXPLODE, "particles/golden/explode.vpcf"), (ICE, "m_strCastSound", "Kelvin.IceGrenade.Hit")];
    let theirs = made("theirs_dir.vpk", [("particles/golden/explode.vpcf_c".into(), read(&game, RING)), data(&game, &texts)]);
    open_at(c, &mut s, &theirs);
    s.call("pack_unplayed", json!({ "onlyEdits": false }));
    save_then_pack(c, &mut s, "refused_dir.vpk", false, false);
    s.call("export_dmm", json!({ "output": c.sb.out().join("refused.zip"), "pakName": null, "omitBundledMedia": false }));
    let left = |name: &str| json!({ "output": c.sb.out().join(name), "onlyEdits": false, "omitBundledMedia": false, "leaveUnplayed": true });
    let r = s.call("pack_vpk", left("unplayed_dir.vpk"));
    assert_eq!((&r.ok()["unplayed"], &r.ok()["other_data"]), (&json!(1), &json!(true)));
    s.call("export_dmm", json!({ "output": c.sb.out().join("unplayed.zip"), "pakName": null, "omitBundledMedia": false, "leaveUnplayed": true }));
    c.done(s);
}

/// The page asks for the changes that place the particles, then makes them.
fn place(s: &mut Scenario, label: &str, places: Value) {
    let ops = s.call("effect_edit_place_ops", json!({ "path": RING, "places": places })).ok().clone();
    apply(s, label, ops);
}

fn apply(s: &mut Scenario, label: &str, ops: Value) {
    s.step(label, "effect_edit_apply", json!({ "path": RING, "label": label, "ops": ops, "drop": false })).ok();
}

pub fn s28_effect_editor(c: &Ctx) {
    let mut s = c.scenario("28_effect_editor");
    open(c, &mut s);
    let doc = s.call("effect_edit_open", json!({ "path": RING })).ok().clone();
    let lists = doc["lists"].as_array().unwrap();
    let draws = lists.iter().find(|l| l["list"] == "m_Renderers").unwrap()["parts"][0]["class"].clone();
    let texture = json!({ "on": "part", "list": "m_Renderers", "index": 0, "class": draws, "path": ["m_vecTexturesInput", 0, "m_hTexture"] });
    let plain = s.call("effect_edit_plain_textures", json!({})).ok()[0]["file"].clone();
    apply(&mut s, "texture", json!([{ "op": "set", "at": texture, "value": { "kind": "file", "name": plain } }]));
    save_then_pack(c, &mut s, "plain_texture_dir.vpk", true, false);
    // Three rows of three, 24 apart.
    let grid: Vec<[f64; 3]> = (0..9).map(|i| [f64::from(i / 3) * 24.0 - 24.0, f64::from(i % 3) * 24.0 - 24.0, 8.0]).collect();
    place(&mut s, "arrange the places", json!({ "at": grid, "point": 0, "again": false }));
    save_then_pack(c, &mut s, "grid_dir.vpk", true, false);
    place(&mut s, "remove the fixed places", Value::Null);
    save_then_pack(c, &mut s, "no_places_dir.vpk", true, false);
    s.call("undo", json!({}));
    apply(&mut s, "most", most(12));
    s.call("edits_save", json!({}));
    open(c, &mut s);
    s.call("edits_load", json!({}));
    s.call("effect_edit_open", json!({ "path": RING }));
    s.call("effect_edit_fields", json!({ "path": RING, "at": { "on": "system", "path": [] } }));
    save_then_pack(c, &mut s, "loaded_dir.vpk", true, false);
    // A recolor lies on top of what the editor did, and stays when that is taken back.
    s.edit("vfx_apply", json!({ "paths": [RING], "recolor": shift() }));
    save_then_pack(c, &mut s, "recolored_dir.vpk", true, false);
    s.edit("effect_edit_revert", json!({ "path": RING, "drop": false }));
    save_then_pack(c, &mut s, "reverted_dir.vpk", true, false);
    c.done(s);
}

pub fn s29_recolor_then_hide(c: &Ctx) {
    let mut s = c.scenario("29_recolor_then_hide");
    open(c, &mut s);
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": shift() }));
    s.edit("vfx_hide", json!({ "paths": [PICKED_PARTICLE] }));
    s.call("vfx_edits", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    c.done(s);
}

/// As in the game, close to it, and different from it when they were recorded.
const REPORTED: [&str; 3] = [
    "particles/abilities/psychic_drain_light.vpcf_c",
    "particles/abilities/digger/digger_burrow_explode_proj_ground_light_hot.vpcf_c",
    "particles/abilities/ghost_soldier/ghost_soldier_spectral_form.vpcf_c",
];

pub fn s30_effect_report(c: &Ctx) {
    let mut s = c.scenario("30_effect_report");
    open(c, &mut s);
    for path in REPORTED {
        let r = s.call("effect_open", json!({ "path": path, "inexact": false, "by": null, "hero": null }));
        s.call("effect_close", json!({ "session": r.ok()["session"] }));
    }
    c.done(s);
}

pub fn s31_game_pack(c: &Ctx) {
    let mut s = c.scenario("31_game_pack");
    open_at(c, &mut s, &c.inp.game);
    let paths = |l: &Value| l["files"].as_array().unwrap().iter().map(|f| f["path"].clone()).collect::<Value>();
    s.call_kept("vfx_list", json!({ "includeGame": false, "heroes": ["kelvin"] }), paths);
    s.edit("vfx_apply", json!({ "paths": [RING], "recolor": shift() }));
    // Asked for the whole mod, a pack over the game's own files holds the changes only.
    save_then_pack(c, &mut s, "whole_dir.vpk", false, false);
    s.call("export_dmm", json!({ "output": c.sb.out().join("my_mod.zip"), "pakName": null, "omitBundledMedia": false }));
    c.done(s);
}
