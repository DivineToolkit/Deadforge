//! Scenario 18 (the page's palette recolor, a hero title put back) and 19 (physics added as the Physics page builds it).

use serde_json::{json, Value};

use super::inputs::{pinned, PICKED_PARTICLE};
use super::s_select::{NO_PHYSICS, TITLE_SVG};
use super::scenarios::{open, save_then_pack, Ctx};

const GLOW_PARTICLE: &str = "particles/abilities/abrams/abrams_ambient_book_glow.vpcf_c";
/// The default palette of the Particles page.
const TOXIC: [[u8; 3]; 3] = [[235, 160, 90], [200, 240, 100], [100, 230, 110]];
const HAZE_TITLES: [&str; 2] = ["panorama/images/heroes/hero_names/haze.vsvg_c", "panorama/images/heroes/hero_names/haze_localized.vsvg_c"];
/// The first chain the Physics page offers on the model.
const PAGE_CHAIN: [&str; 3] = ["rider_neck_0", "rider_head", "rider_head_end"];
/// The body parts ticked in the added chain.
const BODY_PARTS: [&str; 2] = ["neck_0", "spine_2"];
/// The Physics page's first clip for the model.
const DEFAULT_CLIP: u64 = 37;

/// The page's `heatRange` by brightness over the effect's colors.
fn bright_range(slots: &Value) -> (f64, f64) {
    let heat = |c: &Value| (0.2126 * c[0].as_f64().unwrap() + 0.7152 * c[1].as_f64().unwrap() + 0.0722 * c[2].as_f64().unwrap()) / 255.0;
    let h: Vec<f64> = slots.as_array().unwrap().iter().map(|s| heat(&s["rgb"])).collect();
    if h.is_empty() {
        return (0.0, 1.0);
    }
    (h.iter().copied().fold(f64::INFINITY, f64::min), h.iter().copied().fold(f64::NEG_INFINITY, f64::max))
}

pub fn s18_palette_and_title(c: &Ctx) {
    let mut s = c.scenario("18_palette_and_title_revert");
    open(c, &mut s);
    s.call("vfx_scan", json!({ "path": PICKED_PARTICLE }));
    let two = json!({ "mode": "palette", "colors": [[255, 0, 0], [0, 0, 255]], "by": "bright", "lo": 0, "hi": 1, "keepBrightness": true });
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": two }));
    let scan = s.call("vfx_scan", json!({ "path": GLOW_PARTICLE }));
    let (lo, hi) = bright_range(scan.ok());
    let toxic = json!({ "mode": "palette", "colors": TOXIC, "by": "bright", "lo": lo, "hi": hi, "keepBrightness": false });
    s.edit("vfx_apply", json!({ "paths": [GLOW_PARTICLE], "recolor": toxic }));
    // The page spans every file of the preview, child effects too, which this one-file range leaves out: fixed values as well.
    let fixed = json!({ "mode": "palette", "colors": TOXIC, "by": "bright", "lo": 0.2, "hi": 0.8, "keepBrightness": false });
    s.edit("vfx_apply", json!({ "paths": [GLOW_PARTICLE], "recolor": fixed }));
    s.call("vfx_edits", json!({}));
    s.call("vfx_data", json!({ "path": PICKED_PARTICLE }));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    let heroes = s.call("select_heroes", json!({}));
    let titles = heroes.ok().as_array().unwrap().iter().find(|h| h["code"] == "haze").unwrap()["titles"].clone();
    pinned("hero titles", &titles, json!(HAZE_TITLES));
    s.edit("hero_title_set", json!({ "code": "haze", "svg": TITLE_SVG }));
    s.call("texture_edits", json!({}));
    s.edit("texture_revert", json!({ "paths": titles }));
    s.call("select_text", json!({ "code": "haze" }));
    s.call("texture_edits", json!({}));
    c.done(s);
}

/// The page's `newChain` for a chain whose names fit no kind: the tail preset and the soft jiggle.
fn new_chain(bones: &[&str]) -> Value {
    json!({ "bones": bones, "stiff_top": 0.6, "stiff_tip": 0.2, "gravity": 0.8, "bend": 0.5, "radius": 0.6, "radius_tip": 1, "friction": 0,
            "spring": 100, "damping": 4, "spring2": null, "damping2": null, "angle": 25, "sag": 0, "bounce": 0, "bounce_damping": 5, "bounce_max": 1 })
}

/// The Physics page's first clip: a run forward, else a walk, else an idle, else the first (additive ones left out).
fn default_clip(clips: &[Value]) -> Option<&Value> {
    let ok: Vec<&Value> = clips.iter().filter(|c| c["additive"] != true).collect();
    let name = |c: &&Value| c["name"].as_str().unwrap_or("").to_ascii_lowercase();
    let by = |f: &dyn Fn(&str) -> bool| ok.iter().copied().find(|c| f(&name(c)));
    by(&|n| n == "primary_run_n")
        .or_else(|| by(&|n| n == "run_n" || n.ends_with("_run_n")))
        .or_else(|| by(&|n| ["runf", "runfwd", "runforward", "run_f", "run_fwd", "run_forward"].contains(&n)))
        .or_else(|| by(&|n| n.find("run").is_some_and(|i| ["forward", "fwd"].iter().any(|x| n[i..].contains(x)))))
        .or_else(|| by(&|n| n.starts_with("run")))
        .or_else(|| by(&|n| n.contains("run")))
        .or_else(|| by(&|n| n.contains("walk")))
        .or_else(|| by(&|n| n.contains("idle")))
        .or_else(|| ok.first().copied())
}

pub fn s19_physics_page_chain(c: &Ctx) {
    let mut s = c.scenario("19_physics_page_chain");
    open(c, &mut s);
    s.call("phys_read", json!({ "path": NO_PHYSICS }));
    let offer = s.call("phys_bones", json!({ "path": NO_PHYSICS }));
    let bones = offer.ok()["bones"].as_array().unwrap();
    let names: Vec<&str> = bones.iter().map(|b| b["name"].as_str().unwrap()).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    for w in PAGE_CHAIN.windows(2) {
        pinned("chain link", &bones[at(w[1])]["parent"], json!(at(w[0])));
    }
    let sum = s.call("phys_clips", json!({ "path": NO_PHYSICS }));
    let first = default_clip(sum.ok()["clips"].as_array().unwrap()).unwrap()["index"].clone();
    pinned("default clip", &first, json!(DEFAULT_CLIP));
    for part in BODY_PARTS {
        let found = offer.ok()["body"].as_array().unwrap().iter().any(|b| b["bone"] == part && b["used"] == false);
        assert!(found, "body part {part} is not an unused entry of the phys_bones reply");
    }
    s.call("phys_clip_glb", json!({ "path": NO_PHYSICS, "index": first }));
    let settings = |body: Value| json!({ "groups": {}, "colliders": {}, "added": [new_chain(&PAGE_CHAIN)], "added_body": body, "loose": 0 });
    // Added as offered, then with two body parts ticked.
    s.call("phys_preview", json!({ "path": NO_PHYSICS, "settings": settings(json!([])) }));
    s.call("phys_preview", json!({ "path": NO_PHYSICS, "settings": settings(json!(BODY_PARTS)) }));
    s.edit("phys_apply", json!({ "path": NO_PHYSICS, "settings": settings(json!(BODY_PARTS)) }));
    s.call("phys_read", json!({ "path": NO_PHYSICS }));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    s.edit("phys_revert", json!({ "path": NO_PHYSICS }));
    s.call("phys_edits", json!({}));
    c.done(s);
}
