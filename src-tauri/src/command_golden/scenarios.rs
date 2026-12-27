//! The scenarios of the backend rework, in a fixed order, each from a freshly opened mod.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::harness::{Harness, Reply};
use super::inputs::{pinned, Inputs, HUD_IMAGE, PICKED_PARTICLE, SWAP_SOURCE};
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

/// Where a scenario's files are: in the sandbox, or beside a small made-up game.
pub struct Place {
    pub game: PathBuf,
    pub addons: PathBuf,
    pub out: PathBuf,
}

impl Place {
    /// The page asks before it drops what is unsaved.
    pub fn open(&self, s: &mut Scenario, path: &Path) -> Value {
        let mut args = json!({ "path": path, "gamePath": self.game });
        if s.h.call("edit_state", json!({})).ok()["dirty"] == true {
            args["discard"] = json!(true);
        }
        s.call("open_vpk", args).ok().clone()
    }

    /// What the page does before packing: refuse while unsaved, so save first.
    pub fn save_then_pack(&self, s: &mut Scenario, name: &str, only_edits: bool, omit: bool) -> Reply {
        if s.call("edit_state", json!({})).ok()["dirty"] == true {
            s.call("edits_save", json!({}));
        }
        s.call("pack_vpk", json!({ "output": self.out.join(name), "onlyEdits": only_edits, "omitBundledMedia": omit }))
    }
}

impl Ctx<'_> {
    pub fn place(&self) -> Place {
        Place { game: self.inp.game.clone(), addons: self.sb.addons(), out: self.sb.out() }
    }

    pub fn scenario(&self, name: &str) -> Scenario<'_> {
        Scenario::new(self.h, self.norm, self.out.join(name))
    }

    /// Keeps what a scenario wrote, then empties the sandbox for the next one.
    pub fn done(&self, mut s: Scenario<'_>) {
        s.finish();
        s.keep_written(&self.sb.root, &self.sb.written());
        self.sb.reset();
    }
}

/// The scenarios' own mod.
pub fn open(c: &Ctx, s: &mut Scenario) -> Value {
    open_at(c, s, &c.inp.mod_vpk)
}

/// Another file than the scenarios' own mod.
pub fn open_at(c: &Ctx, s: &mut Scenario, path: &Path) -> Value {
    c.place().open(s, path)
}

pub fn save_then_pack(c: &Ctx, s: &mut Scenario, name: &str, only_edits: bool, omit: bool) -> Reply {
    c.place().save_then_pack(s, name, only_edits, omit)
}

/// The mod's first particle with colors to change.
pub fn particle(s: &mut Scenario) -> String {
    let l = s.call("vfx_list", json!({ "includeGame": false, "heroes": null }));
    let files = l.ok()["files"].as_array().unwrap();
    let p = files.iter().find(|f| f["colors"].as_u64().is_some_and(|n| n > 0)).map(|f| f["path"].clone()).unwrap();
    pinned("particle", &p, json!(PICKED_PARTICLE));
    p.as_str().unwrap().to_string()
}

/// Every physics group of a model, stiffer and heavier.
pub fn tuned(s: &mut Scenario, path: &str) -> Value {
    let info = s.call("phys_read", json!({ "path": path }));
    let groups: serde_json::Map<String, Value> = info.ok()["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (g["id"].as_str().unwrap().to_string(), json!({ "on": true, "stiffness": 0.5, "gravity": 2.0, "radius": 1.5, "weight": 1.0, "friction": 1.0 }))
        })
        .collect();
    json!({ "groups": groups, "colliders": {}, "added": [], "added_body": [], "loose": 0.0 })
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
    s.call("image_list", json!({ "prefix": "panorama/images/hud/" }));
    s.call("image_png", json!({ "path": HUD_IMAGE, "original": true, "max": 512 }));
    c.done(s);
}

pub fn all(c: &Ctx) {
    s01_open(c);
    super::s_voice::s02_voice(c);
    super::s_anim::s03_animation(c);
    super::s_edits::s04_particles(c);
    super::s_edits::s05_merge(c);
    super::s_edits::s06_model_revert(c);
    super::s_anim::s07_menu_cameras(c);
    super::s_install::s08_dmm_and_test(c);
    super::s_install::s09_extractor_library(c);
    super::s_voice::s10_sounds(c);
    super::s_select::s11_hero_select(c);
    super::s_select::s12_physics_add(c);
    super::s_select::s13_undo_save_load(c);
    super::s_cache::s14_game_cache(c);
    super::s_cover_edits::s15_unsaved_pack_and_test(c);
    super::s_cover_edits::s16_undo_every_kind(c);
    super::s_cover_edits::s17_edits_on_one_file(c);
    super::s_cover_looks::s18_palette_and_title(c);
    super::s_cover_looks::s19_physics_page_chain(c);
    super::s_cover_files::s20_files_out(c);
    super::s_cover_voice::s21_voice_drops(c);
    super::s_cover_voice::s22_sound_names(c);
    super::s_cover_edits::s24_dependents(c);
    super::s_cover_edits::s25_alpha_patch(c);
    super::s_effects::s26_ability_data(c);
    super::s_packs::s27_mod_in_a_zip(c);
    super::s_effects::s28_effect_editor(c);
    super::s_effects::s29_recolor_then_hide(c);
    super::s_effects::s30_effect_report(c);
    super::s_effects::s31_game_pack(c);
    super::s_packs::s32_numbered_parts(c);
    super::s_packs::s33_other_packs(c);
    super::s_cover_files::s23_restart_load(c);
    super::s_effect_editor::s34_effect_copies(c);
    super::s_effect_editor::s35_effect_pieces(c);
    super::s_effect_editor::s36_effect_made_here(c);
    super::s_effect_editor::s37_effect_new_version(c);
    super::s_effect_page::s38_effect_page(c);
    super::s_files::s39_mod_in_two_places(c);
    super::s_files::s40_installed_over(c);
    super::s_files::s41_saves_set_aside(c);
    super::s_files::s42_packs_for_saves(c);
    super::s_files::s43_cache_folder(c);
    super::s_viewer::s44_viewer_and_pictures(c);
}
