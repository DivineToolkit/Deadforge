//! Scenario 38: what the Effects page lists, and an effect that plays: alone, with all it starts, as a picture, in other colours.

use serde_json::{json, Value};

use super::harness::Reply;
use super::record::Scenario;
use super::s_edits::shift;
use super::s_effect_editor::{Effects, GAMES};
use super::s_effects::most;
use super::scenarios::{open, Ctx};

/// A long list as its length and checksum.
fn sum(v: &Value) -> Value {
    json!({ "count": v.as_array().map_or(0, Vec::len), "crc": format!("{:08x}", crc32fast::hash(v.to_string().as_bytes())) })
}

fn frames(s: &mut Scenario, session: &Value, from: u32, count: u32) -> Reply {
    s.call("effect_frames", json!({ "session": session, "from": from, "count": count, "camera": null }))
}

pub fn page(s: &mut Scenario, of: &Effects) {
    s.step("most particles", "effect_edit_apply", json!({ "path": of.leaf, "label": "most particles", "ops": most(7), "drop": false })).ok();
    s.call_kept("effect_list", json!({}), |l| json!({ "mod_files": l["mod_files"], "game_files": sum(&l["game_files"]) }));
    // The files of the mod and the changed ones come first.
    let first = |i: &Value| i["files"].as_array().unwrap().iter().take(4).cloned().collect::<Value>();
    let index = |i: &Value| json!({ "classes": i["classes"], "uses": sum(&i["uses"]), "files": sum(&i["files"]), "first": first(i) });
    s.call_kept("effect_index", json!({}), index);
    s.call("effect_abilities", json!({}));
    s.call("effect_edited_files", json!({}));
    s.call("effect_tree", json!({ "path": of.played }));

    let together = |part: Value| json!({ "path": of.played, "inexact": true, "by": null, "hero": null, "part": part });
    let n = s.call("effect_open_together", together(json!([]))).ok()["session"].clone();
    frames(s, &n, 0, 8).raw();
    let camera = json!({ "eye": [300.0, 0.0, 60.0], "forward": [-1.0, 0.0, 0.0], "up": [0.0, 0.0, 1.0], "wide": [0.8, 0.5] });
    s.call("effect_frames", json!({ "session": n, "from": 30, "count": 4, "camera": camera })).raw();
    s.call("effect_texture", json!({ "session": n, "index": 0, "most": 64 }));
    s.call("effect_model", json!({ "session": n, "model": 0 }));
    s.call("effect_model", json!({ "session": n, "model": 99 }));
    s.call("effect_hero", json!({ "session": n }));
    // No moment to go on from: whether that costs too much depends on the machine.
    let placed = json!([{ "point": 0, "at": [10.0, 0.0, 0.0] }]);
    let change = |rate: f64| json!({ "rate": rate, "cast": 7, "seeded": true, "points": placed, "off": null, "shown": null });
    s.call("effect_change", json!({ "session": n, "change": change(30.0) })).ok();
    frames(s, &n, 10, 4).raw();
    s.call("effect_change", json!({ "session": n, "change": change(1.0) }));
    s.call("effect_stop", json!({ "session": n, "at": 12, "how": "gone" })).ok();
    frames(s, &n, 10, 6).raw();
    s.call("effect_stop", json!({ "session": n, "at": null, "how": "full" })).ok();
    frames(s, &n, 12, 2).raw();

    // A small picture beside it; both play on.
    let still = s.call("effect_open_still", json!({ "path": of.leaf })).ok()["session"].clone();
    frames(s, &still, 0, 1);
    frames(s, &n, 12, 1).raw();
    s.call("effect_recolor_tree", json!({ "path": of.played }));
    let recolor = |colors: Value| json!({ "path": of.played, "part": [], "by": null, "colors": colors, "paths": [of.played] });
    for colors in [json!("before"), json!({ "with": shift() })] {
        let r = s.call("effect_recolor_open", recolor(colors)).ok()["session"].clone();
        frames(s, &r, 5, 1).raw();
        s.call("effect_close", json!({ "session": r }));
    }
    // One emitter of it takes the place of the whole.
    let part = s.call("effect_open_together", together(json!([0]))).ok()["session"].clone();
    frames(s, &part, 5, 1).raw();
    frames(s, &n, 0, 1);
    s.call("effect_close", json!({ "session": part }));
    frames(s, &part, 0, 1);
}

pub fn s38_effect_page(c: &Ctx) {
    // The first look at an effect is cut short on a busy machine.
    let mut s = c.scenario("38_effect_page").varying(&["probe"]).deaf_to(&["effect-index"]);
    open(c, &mut s);
    page(&mut s, &GAMES);
    let on_kelvin = json!({ "path": GAMES.root, "inexact": false, "by": null, "hero": "kelvin", "part": [] });
    let n = s.call("effect_open_together", on_kelvin).ok()["session"].clone();
    s.call("effect_hero", json!({ "session": n })).raw();
    s.call("effect_close", json!({ "session": n }));
    c.done(s);
}
