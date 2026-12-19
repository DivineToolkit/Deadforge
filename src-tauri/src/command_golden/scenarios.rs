//! The scenarios of the backend rework, in a fixed order, each from a freshly opened mod.

use std::path::PathBuf;

use serde_json::{json, Value};

use super::harness::Harness;
use super::inputs::{Inputs, HUD_IMAGE, SWAP_SOURCE};
use super::normalise::Normaliser;
use super::record::Scenario;
use super::sandbox::Sandbox;

pub struct Ctx<'a> {
    pub h: &'a Harness,
    pub norm: &'a Normaliser,
    pub sb: &'a Sandbox,
    pub inp: &'a Inputs,
    pub out: PathBuf,
}

impl Ctx<'_> {
    pub fn scenario(&self, name: &str) -> Scenario<'_> {
        Scenario::new(self.h, self.norm, self.out.join(name))
    }

    /// Keeps what a scenario wrote, then empties the sandbox for the next one.
    pub fn done(&self, s: Scenario<'_>) {
        s.keep_written(&self.sb.root, &self.sb.written());
        self.sb.reset();
    }
}

pub fn open(c: &Ctx, s: &mut Scenario) -> Value {
    s.call("open_vpk", json!({ "path": c.inp.mod_vpk, "gamePath": c.inp.game })).ok().clone()
}

/// The mod's first particle with colors to change.
pub fn particle(s: &mut Scenario) -> String {
    let l = s.call("vfx_list", json!({ "includeGame": false, "heroes": null }));
    let files = l.ok()["files"].as_array().unwrap();
    files.iter().find(|f| f["colors"].as_u64().is_some_and(|n| n > 0)).map(|f| f["path"].as_str().unwrap().to_string()).unwrap()
}

pub fn s01_open(c: &Ctx) {
    let mut s = c.scenario("01_open_search_list");
    open(c, &mut s);
    s.call("edit_state", json!({}));
    s.call("search_vpk", json!({ "query": "", "game": false }));
    s.call("search_vpk", json!({ "query": "abrams_ambient", "game": true }));
    s.call("search_vpk", json!({ "query": ".vmdl_c", "game": false }));
    s.call("list_dir", json!({ "dir": "", "game": false }));
    s.call("list_dir", json!({ "dir": "particles/abilities/abrams", "game": true }));
    s.call("dir_samples", json!({ "dir": "", "game": false }));
    s.call("vpk_overview", json!({}));
    s.call("set_game_vpk", json!({ "path": c.inp.game }));
    s.call("preview_texture", json!({ "path": HUD_IMAGE, "maxDim": 256, "opaque": false }));
    s.call("preview_texture", json!({ "path": HUD_IMAGE }));
    s.call("model_preview", json!({ "path": SWAP_SOURCE }));
    s.call("model_preview_glb", json!({ "path": SWAP_SOURCE }));
    s.call("model_open", json!({ "path": SWAP_SOURCE }));
    s.call("model_clip_glb", json!({ "index": 0 }));
    s.call("model_thumb_glb", json!({ "path": SWAP_SOURCE }));
    let p = particle(&mut s);
    s.call("vfx_scan", json!({ "path": p }));
    s.call("vfx_raw", json!({ "path": p }));
    s.call("vfx_data", json!({ "path": p }));
    s.call("image_list", json!({ "prefix": "panorama/images/hud/" }));
    s.call("image_png", json!({ "path": HUD_IMAGE, "original": true, "max": 512 }));
    c.done(s);
}

pub fn all(c: &Ctx) {
    s01_open(c);
}
