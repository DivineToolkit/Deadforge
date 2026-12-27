//! Scenario 44: the viewer window's questions, pictures by address, the Images page's cards and a drawn title.

use serde_json::json;

use super::inputs::{HERO_MODEL, HUD_IMAGE, SWAP_SOURCE};
use super::s_cover_edits::OPAQUE_MATERIAL;
use super::scenarios::{open, Ctx};

pub fn s44_viewer_and_pictures(c: &Ctx) {
    let mut s = c.scenario("44_viewer_and_pictures");
    open(c, &mut s);
    s.call("viewer_target", json!({}));
    s.call("model_glb", json!({}));
    s.h.show_in_viewer(HERO_MODEL, Some("ui_shop"));
    s.call("viewer_target", json!({}));
    s.call("viewer_take_clip", json!({}));
    s.call("viewer_take_clip", json!({}));
    s.call("model_glb", json!({})).raw();
    s.call("model_opening_glb", json!({ "path": HERO_MODEL, "game": false })).raw();
    s.call("model_opening_glb", json!({ "path": SWAP_SOURCE, "game": false })).raw();
    s.call("extractor_open", json!({ "path": c.inp.game }));
    s.call("model_opening_glb", json!({ "path": HERO_MODEL, "game": true })).raw();
    s.call("preview_place", json!({})).raw();

    let picture = |path: &str, opaque: bool| json!({ "path": path, "max": 256, "opaque": opaque });
    s.call("picture_url", picture(HUD_IMAGE, false)).ok();
    s.call("picture_url", picture(HUD_IMAGE, true)).ok();
    s.call("picture_url", picture(OPAQUE_MATERIAL, false)).ok();
    s.call("picture_url", picture("panorama/images/none.vtex_c", false));
    s.call("texture_cards", json!({ "path": HUD_IMAGE }));
    s.edit("texture_image", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png })).ok();
    s.call("texture_cards", json!({ "path": HUD_IMAGE }));
    s.call("picture_url", picture(HUD_IMAGE, false)).ok();
    s.edit("texture_alpha", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png, "outline": true })).ok();
    s.call("texture_cards", json!({ "path": HUD_IMAGE }));
    s.edit("texture_alpha", json!({ "path": OPAQUE_MATERIAL, "pngPath": c.inp.png, "outline": true })).ok();
    let cards = s.call("texture_cards", json!({ "path": OPAQUE_MATERIAL })).ok().clone();
    s.edit("texture_revert", json!({ "paths": cards["alpha_files"] })).ok();
    s.call("texture_cards", json!({ "path": OPAQUE_MATERIAL }));

    let font = c.inp.game.with_file_name("panorama").join("fonts").join("jost-bold.ttf");
    let title = |text: &str, color: &str| json!({ "text": text, "font": font, "index": 0, "color": color, "spacing": 5.0 });
    s.call("title_draw", title("Golden AV", "#ffcc00")).ok();
    s.call("title_draw", title(" ", "#ffcc00"));
    s.call("title_draw", title("Golden", "yellow"));
    c.done(s);
}

#[test]
fn the_viewer_asks_what_the_window_was_opened_for() {
    let h = super::harness::Harness::new();
    h.show_in_viewer("models/a.vmdl_c", Some("run"));
    let ask = |cmd: &str| h.call(cmd, json!({})).ok().clone();
    assert_eq!([ask("viewer_target"), ask("viewer_take_clip"), ask("viewer_take_clip")], [json!("models/a.vmdl_c"), json!("run"), json!(null)]);
}
