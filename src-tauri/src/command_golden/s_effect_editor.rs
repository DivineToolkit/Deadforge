//! Scenario 34 (an effect's own emitters: copied, duplicated, added), 35 (pieces), 36 (an effect made here and put in an
//! ability) and 37 (changes made again on a new version of the file).

use std::path::PathBuf;

use serde_json::{json, Value};

use super::inputs::read;
use super::record::Scenario;
use super::s_effects::{most, ICE, ICE_PREVIEW, PREVIEW};
use super::scenarios::{Ctx, Place};

/// The effects these scenarios work on.
pub struct Effects<'a> {
    /// It starts `mid`, which starts `leaf`; others start both too.
    pub root: &'a str,
    pub mid: &'a str,
    pub leaf: &'a str,
    /// `ability` names it in `field`, where its data can name another one.
    pub played: &'a str,
    pub ability: &'a str,
    pub field: &'a str,
}

pub const GAMES: Effects = Effects {
    root: "particles/abilities/priest/priest_snaptrap_root_pnt.vpcf_c",
    mid: "particles/modifiers/root_line.vpcf_c",
    leaf: "particles/modifiers/root_ring.vpcf_c",
    played: ICE_PREVIEW,
    ability: ICE,
    field: PREVIEW,
};

const RENDERERS: &str = "m_Renderers";

/// `<name>_dir.vpk` with one effect in the mod's own folder: the copies made next go there, which has a random name otherwise.
fn a_mod(c: &Ctx, name: &str) -> PathBuf {
    let game = s2_vpk::VpkArchive::open(&c.inp.game).unwrap();
    let p = c.sb.inputs().join(format!("{name}_dir.vpk"));
    s2_vpk::write_vpk(&p, &[(own_folder(name), read(&game, GAMES.leaf))]).unwrap();
    p
}

pub fn own_folder(name: &str) -> String {
    format!("particles/deadforge/{name}_1/older/ring.vpcf_c")
}

/// The place of the emitter `file` in the effect at `path`, as the page names it.
fn child(s: &mut Scenario, path: &str, file: &str) -> Value {
    let doc = s.call("effect_edit_open", json!({ "path": path })).ok().clone();
    let name = file.trim_end_matches("_c");
    let c = doc["children"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("{path} does not start {name}"));
    json!({ "on": "child", "index": c["index"], "name": name })
}

fn path_of(made: &Value) -> String {
    made["path"].as_str().unwrap().to_owned()
}

pub fn copies(s: &mut Scenario, at: &Place, of: &Effects) {
    let (mid, leaf) = (child(s, of.root, of.mid), child(s, of.mid, of.leaf));
    s.call("effect_tree", json!({ "path": of.root }));
    s.edit("effect_edit_own", json!({ "root": of.root, "place": [] }));
    let own = json!({ "root": of.root, "place": [mid["index"], leaf["index"]] });
    s.edit("effect_edit_own", own.clone()).ok();
    // Only this effect starts it now.
    s.edit("effect_edit_own", own);
    s.call("effect_edited_files", json!({}));
    let doc = s.call("effect_edit_open", json!({ "path": of.root })).ok().clone();
    let first = doc["children"].as_array().unwrap().iter().find(|c| c["index"] == mid["index"]).unwrap();
    let twice = json!({ "on": "child", "index": first["index"], "name": first["name"] });
    s.edit("effect_edit_duplicate", json!({ "path": of.root, "target": twice })).ok();
    s.edit("effect_edit_duplicate", json!({ "path": of.root, "target": { "on": "system" } }));
    // The page asks what comes along, then adds it with the end that is offered.
    let plan = s.call("effect_edit_borrow_plan", json!({ "path": of.root, "from": of.played, "root": of.root, "above": null, "piece": null }));
    let end = plan.ok()["end"].clone();
    let add = |from: &str| json!({ "path": of.root, "from": from, "above": null, "points": [], "atEnd": true, "end": end, "piece": null });
    let added = path_of(s.edit("effect_edit_borrow", add(of.played)).ok());
    s.edit("effect_edit_borrow", add(of.root));
    // As the emitter it comes from starts it.
    s.edit("effect_edit_borrow", json!({ "path": added, "from": of.leaf, "above": of.mid, "points": null, "atEnd": null, "end": null, "piece": null })).ok();
    s.call("effect_tree", json!({ "path": of.root }));
    s.call("effect_edited_files", json!({}));
    // Each step takes its copies back and brings them again.
    for step in ["undo", "undo", "undo", "redo", "redo", "undo", "redo", "redo"] {
        s.call(step, json!({}));
        s.call("effect_edited_files", json!({}));
    }
    at.save_then_pack(s, "copies_dir.vpk", true, false);
}

pub fn s34_effect_copies(c: &Ctx) {
    let mut s = c.scenario("34_effect_copies");
    let at = c.place();
    at.open(&mut s, &a_mod(c, "copies"));
    copies(&mut s, &at, &GAMES);
    // Saved, and loaded again.
    at.open(&mut s, &c.sb.inputs().join("copies_dir.vpk"));
    s.call("edits_load", json!({}));
    s.call("effect_edited_files", json!({}));
    c.done(s);
}

pub fn pieces(s: &mut Scenario, of: &Effects) {
    s.call("piece_list", json!({}));
    s.step("most particles", "effect_edit_apply", json!({ "path": of.leaf, "label": "most particles", "ops": most(7), "drop": false })).ok();
    let picture = "data:image/png;base64,AAEC";
    let kept = path_of(s.call("piece_save", json!({ "path": of.root, "name": " My snare ", "picture": picture })).ok());
    s.call("piece_save", json!({ "path": of.leaf, "name": "A ring", "picture": null })).ok();
    s.call("piece_save", json!({ "path": of.leaf, "name": " ", "picture": null }));
    let list = s.call("piece_list", json!({})).ok().clone();
    let first = &list.as_array().unwrap().iter().find(|p| p["id"] == kept.as_str()).unwrap()["files"][0];
    let plan = s.call("effect_edit_borrow_plan", json!({ "path": of.played, "from": first, "root": null, "above": null, "piece": kept }));
    let end = plan.ok()["end"].clone();
    let add = json!({ "path": of.played, "from": first, "above": null, "points": [], "atEnd": null, "end": end, "piece": kept });
    s.edit("effect_edit_borrow", add.clone()).ok();
    s.call("effect_edited_files", json!({}));
    s.call("piece_delete", json!({ "id": kept })).ok();
    s.call("piece_delete", json!({ "id": kept }));
    s.edit("effect_edit_borrow", add);
    s.call("piece_list", json!({}));
}

pub fn s35_effect_pieces(c: &Ctx) {
    let mut s = c.scenario("35_effect_pieces").varying(&["at"]);
    c.place().open(&mut s, &a_mod(c, "pieces"));
    pieces(&mut s, &GAMES);
    c.done(s);
}

pub fn made_here(s: &mut Scenario, at: &Place, of: &Effects) {
    let new = path_of(s.edit("effect_new", json!({ "name": "Golden glow!" })).ok());
    s.edit("effect_new", json!({ "name": "golden glow " })).ok();
    // It draws nothing yet, so it goes nowhere.
    s.edit("effect_put", json!({ "from": new, "to": of.played, "end": null, "drop": null }));
    s.call("effect_edit_new_parts", json!({ "path": new, "list": RENDERERS }));
    s.call("effect_edit_new_parts", json!({ "path": new, "list": "m_Nothing" }));
    let ops = s.call("effect_edit_first_ops", json!({ "path": new })).ok().clone();
    s.step("first emitter", "effect_edit_apply", json!({ "path": new, "label": "first emitter", "ops": ops, "drop": false })).ok();
    s.call("effect_edit_first_ops", json!({ "path": new }));
    let doc = s.call("effect_edit_open", json!({ "path": new })).ok().clone();
    let draws = &doc["lists"].as_array().unwrap().iter().find(|l| l["list"] == RENDERERS).unwrap()["parts"][0];
    let target = json!({ "on": "part", "list": RENDERERS, "index": draws["index"], "class": draws["class"] });
    let part = s.call("effect_edit_part", json!({ "path": new, "target": target })).ok().clone();
    s.call("effect_edit_part_fields", json!({ "path": of.leaf, "list": RENDERERS, "part": part }));
    s.call("effect_edit_shapes", json!({}));

    let slots = |s: &mut Scenario| s.call("effect_slots", json!({ "ability": of.ability })).ok().clone();
    slots(s);
    s.call("effect_slots", json!({ "ability": "nobody" }));
    let check = s.call("effect_put_check", json!({ "from": new, "to": of.played, "sets": [1] })).ok().clone();
    s.edit("effect_put", json!({ "from": new, "to": of.played, "end": { "seconds": 0.8, "way": "fade" }, "drop": null }));
    s.edit("effect_put", json!({ "from": new, "to": of.played, "end": check["end"], "drop": null })).ok();
    s.edit("effect_put", json!({ "from": new, "to": new, "end": null, "drop": null }));
    slots(s);
    at.save_then_pack(s, "put_dir.vpk", true, false);
    // What was changed there since would be lost.
    s.step("most particles", "effect_edit_apply", json!({ "path": of.played, "label": "most particles", "ops": most(7), "drop": false })).ok();
    s.edit("effect_put", json!({ "from": of.leaf, "to": of.played, "end": null, "drop": null }));
    s.edit("effect_put", json!({ "from": of.leaf, "to": of.played, "end": null, "drop": true })).ok();
    s.edit("effect_edit_revert", json!({ "path": of.played, "drop": false })).ok();

    let alone = json!({ "from": new, "ability": of.ability, "fields": [of.field], "end": null });
    s.edit("effect_put_alone", alone.clone()).ok();
    s.edit("effect_put_alone", json!({ "from": new, "ability": of.ability, "fields": [], "end": null }));
    slots(s);
    s.call("pack_unplayed", json!({ "onlyEdits": true }));
    at.save_then_pack(s, "alone_dir.vpk", true, false);
    s.edit("effect_delete", json!({ "path": of.played, "drop": null }));
    s.edit("effect_delete", json!({ "path": new, "drop": null }));
    s.edit("effect_delete", json!({ "path": new, "drop": true })).ok();
    s.call("effect_edited_files", json!({}));
    s.call("undo", json!({}));
    s.call("effect_edited_files", json!({}));
}

pub fn s36_effect_made_here(c: &Ctx) {
    let mut s = c.scenario("36_effect_made_here");
    let at = c.place();
    at.open(&mut s, &a_mod(c, "made"));
    made_here(&mut s, &at, &GAMES);
    c.done(s);
}

/// `newer` puts another version of the mod at `file`, with another effect at `of.leaf`.
pub fn new_version(s: &mut Scenario, at: &Place, of: &Effects, file: &std::path::Path, newer: impl FnOnce()) {
    at.open(s, file);
    s.edit("effect_edit_replay", json!({ "path": of.leaf, "drop": null }));
    s.step("most particles", "effect_edit_apply", json!({ "path": of.leaf, "label": "most particles", "ops": most(7), "drop": false })).ok();
    s.call("edits_save", json!({}));
    newer();
    at.open(s, file);
    s.call("edits_load", json!({}));
    s.call("effect_edit_open", json!({ "path": of.leaf }));
    s.edit("effect_edit_replay", json!({ "path": of.leaf, "drop": null })).ok();
    s.edit("effect_edit_replay", json!({ "path": of.leaf, "drop": null }));
    s.call("effect_edited_files", json!({}));
    at.save_then_pack(s, "newer_dir.vpk", true, false);
    s.call("undo", json!({}));
    s.call("effect_edit_open", json!({ "path": of.leaf }));
}

pub fn s37_effect_new_version(c: &Ctx) {
    let mut s = c.scenario("37_effect_new_version");
    let file = a_mod(c, "version");
    let game = s2_vpk::VpkArchive::open(&c.inp.game).unwrap();
    let newer = || s2_vpk::write_vpk(&file, &[(GAMES.leaf.to_owned(), read(&game, GAMES.mid))]).unwrap();
    new_version(&mut s, &c.place(), &GAMES, &file, newer);
    c.done(s);
}
