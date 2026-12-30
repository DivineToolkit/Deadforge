//! Scenario 14 (the disk cache): it fills on its own threads, so only what does not depend on timing is kept.

use serde_json::json;

use super::record::Scenario;
use super::scenarios::Ctx;

pub fn s14_game_cache(c: &Ctx) {
    let mut s = c.scenario("14_game_cache").volatile(&["bytes", "free", "done", "total"]);
    s.call("cache_info", json!({}));
    s.call("cache_start", json!({ "mode": "pictures" }));
    s.call("cache_stop", json!({}));
    s.wait_for("game-cache", |p| p["running"] == false);
    // Paused: another folder, the same one again, and the usual one.
    for folder in [json!(c.sb.out()), json!(c.sb.out()), json!(null)] {
        s.call("cache_folder", json!({ "folder": folder })).ok();
    }
    s.call("cache_start", json!({ "mode": "off" })).ok();
    s.call("cache_info", json!({}));
    s.call("cache_delete", json!({}));
    s.call("cache_info", json!({}));
    s.close();
    // The settings file only: what was drawn before the stop depends on timing.
    let kept = Scenario::new(c.h, c.norm, c.out.join("14_game_cache"));
    kept.keep_written(&c.sb.root, &[c.sb.root.join("appdata")]);
    c.sb.reset();
}
