//! Commands on a small mod, through the real state; run alone, as the recorder.

use std::path::PathBuf;

use s2_resource::{FourCC, Resource};
use s2_vpk::VpkArchive;
use serde_json::{json, Value};

use super::harness::{Harness, Reply};
use super::sandbox::Sandbox;

/// The game archive, and the app on a sandbox with a mod of `files` open.
fn with_mod(name: &str, files: impl Fn(&VpkArchive) -> Vec<(String, Vec<u8>)>, run: impl FnOnce(&Harness)) {
    let corpus = s2_testkit::Corpus::open().expect("the game install was not found");
    let game: PathBuf = corpus.install().game_vpk();
    let sb = Sandbox::new(std::env::temp_dir().join(format!("deadforge-check-{name}-{}", std::process::id())));
    let mod_vpk = sb.inputs().join("pak99_dir.vpk");
    s2_vpk::write_vpk(&mod_vpk, &files(&VpkArchive::open(&game).unwrap())).unwrap();
    let h = Harness::new();
    h.call("open_vpk", json!({ "path": mod_vpk, "gamePath": game })).ok();
    run(&h);
    drop(h);
    let root = sb.root.clone();
    drop(sb);
    let _ = std::fs::remove_dir_all(root);
}

fn default_settings() -> Value {
    json!({ "groups": {}, "colliders": {}, "added": [], "added_body": [], "loose": 0.0 })
}

/// On heroes whose physics has no cloth model: add a chain, save, take it off, save. The edit goes.
#[test]
#[ignore = "reads the installed game; run alone"]
fn ragdoll_only_heroes_drop_the_edit_through_the_command() {
    let models = ["models/heroes_staging/digger/digger.vmdl_c", "models/heroes_staging/wrecker/wrecker.vmdl_c"];
    let files = |v: &VpkArchive| models.iter().map(|p| (p.to_string(), super::inputs::read(v, p))).collect();
    with_mod("ragdoll", files, |h| {
        for path in models {
            let edits = || h.call("phys_edits", json!({})).ok().clone();
            // Saving the defaults before anything was added is no edit either.
            let none = json!({ "changed": 0, "skipped": 0 });
            assert_eq!(h.call("phys_apply", json!({ "path": path, "settings": default_settings() })).ok(), &none, "{path}");
            assert_eq!(edits(), json!([]), "{path}");
            let info = h.call("phys_bones", json!({ "path": path })).ok().clone();
            let bones = info["bones"].as_array().unwrap();
            let free = |b: &Value| b["body"] == false && b["cloth"].is_null();
            let up = |b: &Value| usize::try_from(b["parent"].as_i64().unwrap()).ok().map(|i| &bones[i]);
            let tip = bones.iter().find(|b| free(b) && up(b).is_some_and(|p| free(p) && p["pos"] != b["pos"])).unwrap();
            let mut with = default_settings();
            with["added"] = json!([{ "bones": [up(tip).unwrap()["name"], tip["name"]] }]);
            let applied = h.call("phys_apply", json!({ "path": path, "settings": with })).ok().clone();
            assert!(applied["changed"].as_u64().unwrap() > 0, "{path}: {applied}");
            assert_eq!(edits(), json!([path]), "{path}");
            assert_eq!(h.call("phys_apply", json!({ "path": path, "settings": default_settings() })).ok(), &none, "{path}");
            assert_eq!(edits(), json!([]), "{path}");
        }
    });
}

/// `model` with bytes of one block changed in place.
fn poked(model: &[u8], block: usize, edits: &[(usize, u8)]) -> Vec<u8> {
    let res = Resource::parse(model).unwrap();
    assert_eq!(res.blocks()[block].kind, FourCC::MIDX);
    let mut b = res.block(block).unwrap().to_vec();
    for &(at, x) in edits {
        b[at] = x;
    }
    let mut buf = res.to_buf();
    buf.replace(block, b).unwrap();
    buf.encode()
}

/// Every preview command answers with an error on a damaged model, and the app goes on.
#[test]
#[ignore = "reads the installed game; run alone"]
fn damaged_models_give_an_error_in_the_preview() {
    let good = "models/heroes_staging/haze/haze.vmdl_c";
    let bad = ["models/t/index_a.vmdl_c", "models/t/index_b.vmdl_c", "models/t/data.vmdl_c", "models/t/phys.vmdl_c"];
    let files = |v: &VpkArchive| {
        let haze = super::inputs::read(v, good);
        let damaged = [
            poked(&haze, 8, &[(23347, 158), (18711, 255), (16277, 117)]),
            poked(&haze, 5, &[(22715, 185), (18178, 187), (4838, 13)]),
            crate::phys_add::tests::damaged(&haze, FourCC::DATA, 17),
            crate::phys_add::tests::damaged(&haze, FourCC::PHYS, 21),
        ];
        bad.iter().map(|p| p.to_string()).zip(damaged).chain([(good.to_string(), haze)]).collect()
    };
    with_mod("damaged", files, |h| {
        for path in bad {
            for cmd in ["model_preview_glb", "model_preview", "model_open", "model_thumb_glb", "phys_clips"] {
                let r = h.call(cmd, json!({ "path": path }));
                assert!(matches!(&r, Reply::Err(e) if e.as_str().is_some_and(|e| !e.is_empty())), "{cmd} {path}: no error");
            }
        }
        assert!(matches!(h.call("model_preview_glb", json!({ "path": good })), Reply::Raw(_)));
    });
}

/// Two characters in one folder: each lists its own clips, and its old-format animations turn into clips that fit it.
#[test]
#[ignore = "reads the installed game; run alone"]
fn each_character_of_a_shared_folder_gets_its_own_clips() {
    use dl_vfx::anim::{clip_meta, decode_skeleton};
    let game = s2_testkit::Corpus::open().unwrap().install().game_vpk();
    let v = VpkArchive::open(&game).unwrap();
    let mut counts = Vec::new();
    with_mod(
        "shared",
        |_| vec![("notes.txt".into(), b"x".to_vec())],
        |h| {
            for sk in ["nurse/nurse", "nurse/nurse_leech", "ratking/ratking", "ratking/ratking_minion"] {
                let skeleton = format!("models/heroes_wip/{sk}.vnmskel");
                let id = decode_skeleton(&super::inputs::read(&v, &format!("{skeleton}_c"))).unwrap().id().to_string();
                let clips = h.call("anim_clips", json!({ "skeleton": skeleton })).ok().clone();
                let (old, files): (Vec<&Value>, Vec<&Value>) = clips.as_array().unwrap().iter().partition(|c| c["embedded"].is_string());
                for c in &files {
                    let path = format!("{}_c", c["clip"].as_str().unwrap());
                    assert_eq!(clip_meta(&super::inputs::read(&v, &path)).unwrap().skeleton, id, "{path}");
                }
                for c in &old {
                    let made = h.call("anim_soften", json!({ "skeleton": skeleton, "clip": c["clip"], "on": false, "embedded": c["embedded"] }));
                    assert!(!matches!(made, Reply::Err(_)), "{skeleton} {}: {made:?}", c["clip"]);
                }
                counts.push((files.len(), old.len()));
            }
        },
    );
    assert_eq!(counts, [(327, 18), (6, 3), (194, 9), (4, 5)]);
}

fn notes(_: &VpkArchive) -> Vec<(String, Vec<u8>)> {
    vec![("notes.txt".into(), b"x".to_vec())]
}

/// Every hero the page lists has graphs, whatever capitals its name has.
#[test]
#[ignore = "reads the installed game; run alone"]
fn every_hero_has_its_menu_graph() {
    with_mod("graphs", notes, |h| {
        let heroes = h.call("anim_heroes", json!({})).ok().clone();
        let mut without = Vec::new();
        for hero in heroes.as_array().unwrap().iter().map(|x| x["variation"].as_str().unwrap()) {
            let graphs = h.call("anim_graphs", json!({ "variation": hero })).ok().clone();
            assert!(!graphs.as_array().unwrap().is_empty(), "{hero}");
            if !graphs.as_array().unwrap().iter().any(|g| g["name"] == "hero_ui") {
                without.push(hero.to_string());
            }
        }
        assert!(heroes.as_array().unwrap().len() > 30);
        // Two leftovers of the game's own work have no menu graph.
        assert_eq!(without, ["gen_man", "haze_wip"]);
    });
}

/// The hero's skeleton and menu graph, as the page finds them.
fn menu_of(h: &Harness, hero: &str) -> (String, String) {
    let heroes = h.call("anim_heroes", json!({})).ok().clone();
    let skeleton = heroes.as_array().unwrap().iter().find(|x| x["variation"] == hero).unwrap()["skeleton"].as_str().unwrap().to_string();
    let graphs = h.call("anim_graphs", json!({ "variation": hero })).ok().clone();
    let ui = graphs.as_array().unwrap().iter().find(|g| g["name"] == "hero_ui").unwrap()["path"].as_str().unwrap().to_string();
    (skeleton, ui)
}

/// The slots of a graph that some state plays, and the hero's clips that are files.
fn slots_and_clips(h: &Harness, skeleton: &str, graph: &str) -> (Vec<Value>, Vec<Value>) {
    let view = h.call("anim_graph", json!({ "path": graph })).ok().clone();
    let slots = view["info"]["slots"].as_array().unwrap().iter().filter(|s| !s["used_by"].as_array().unwrap().is_empty()).cloned().collect();
    let clips = h.call("anim_clips", json!({ "skeleton": skeleton })).ok().clone();
    (slots, clips.as_array().unwrap().iter().filter(|c| c["embedded"].is_null()).cloned().collect())
}

/// A clip that only adds motion is refused in a menu slot with plain words, and nothing is changed by it.
#[test]
#[ignore = "reads the installed game; run alone"]
fn a_refused_clip_changes_nothing() {
    with_mod("refused", notes, |h| {
        let (skeleton, ui) = menu_of(h, "haze");
        let (slots, clips) = slots_and_clips(h, &skeleton, &ui);
        let swap = |slot: &Value, clip: &Value| {
            h.call("anim_swap", json!({ "graph": ui, "original": slot["clip"], "new": clip["clip"], "embedded": null, "skeleton": skeleton }))
        };
        let plain = clips.iter().find(|c| c["additive"] == false && c["head_turn"].is_number()).unwrap();
        let additive = clips.iter().find(|c| c["additive"] == true).unwrap();
        let state = || (h.call("edited_paths", json!({})).ok().clone(), h.call("anim_graph", json!({ "path": ui })).ok().clone());
        assert!(matches!(swap(&slots[0], plain), Reply::Json(_)));
        let copy = format!("{}_c", crate::placed_copy_name(slots[0]["clip"].as_str().unwrap(), plain["clip"].as_str().unwrap()));
        let copies = || h.clip_edit(&copy);
        let (before, first) = (state(), copies());
        assert!(first.is_some());
        let Reply::Err(e) = swap(&slots[1], additive) else { panic!("an additive clip was taken") };
        assert!(e.as_str().unwrap().contains("only adds motion"), "{e}");
        assert_eq!(state(), before);
        // A failure halfway leaves nothing behind either.
        let half =
            h.call("anim_swap", json!({ "graph": ui, "original": slots[1]["clip"], "new": plain["clip"], "embedded": null, "skeleton": "none.vnmskel" }));
        assert!(matches!(half, Reply::Err(_)), "{half:?}");
        assert_eq!(state(), before);
        assert!(matches!(swap(&slots[1], plain), Reply::Json(_)));
        let soft = h.call("anim_soften", json!({ "skeleton": skeleton, "clip": plain["clip"], "on": true, "embedded": null }));
        assert!(matches!(soft, Reply::Json(_)), "{soft:?}");
        assert_ne!(copies(), first);
        let undo = h.call("anim_soften", json!({ "skeleton": skeleton, "clip": plain["clip"], "on": false, "embedded": null }));
        assert!(matches!(undo, Reply::Json(_)), "{undo:?}");
        // The copy in the first slot is again the one without softening.
        assert_eq!(copies(), first);
        assert!(matches!(swap(&slots[1], &json!({ "clip": null })), Reply::Json(_)));
        assert_eq!(state(), before);
        assert_eq!(copies(), first);
    });
}

/// The page knows which slots take only clips that play on their own; every other choice it offers in a menu works.
#[test]
#[ignore = "reads the installed game; run alone"]
fn every_offered_menu_clip_is_taken() {
    with_mod("offered", notes, |h| {
        let mut missing = 0;
        for hero in ["haze", "Bookworm", "nurse"] {
            let (skeleton, ui) = menu_of(h, hero);
            let (slots, clips) = slots_and_clips(h, &skeleton, &ui);
            let own = h.call("anim_graph", json!({ "path": ui })).ok()["own_pose"].as_array().unwrap().clone();
            for s in &slots {
                missing += usize::from(!clips.iter().any(|c| c["clip"].as_str().unwrap().eq_ignore_ascii_case(s["clip"].as_str().unwrap())));
                for additive in [false, true] {
                    let Some(c) = clips.iter().find(|c| c["additive"] == additive && c["clip"] != s["clip"]) else { continue };
                    let r = h.call("anim_swap", json!({ "graph": ui, "original": s["clip"], "new": c["clip"], "embedded": null, "skeleton": skeleton }));
                    let offered = !(additive && own.contains(&s["index"]));
                    assert_eq!(!matches!(r, Reply::Err(_)), offered, "{hero} {} <- {}: {r:?}", s["clip"], c["clip"]);
                }
            }
        }
        assert!(missing > 0, "no menu slot whose clip the game does not ship");
    });
}

/// Two heroes changed at the same menu screen both keep their placed copy.
#[test]
#[ignore = "reads the installed game; run alone"]
fn a_second_hero_keeps_the_first_heros_clip() {
    with_mod("two", notes, |h| {
        let mut copies = Vec::new();
        for hero in ["haze", "abrams"] {
            let (skeleton, ui) = menu_of(h, hero);
            let (slots, clips) = slots_and_clips(h, &skeleton, &ui);
            let slot = slots.iter().find(|s| s["clip"].as_str().unwrap().ends_with("/ui_hero_select.vnmclip")).unwrap();
            let clip = clips.iter().find(|c| c["additive"] == false && c["clip"] != slot["clip"]).unwrap();
            h.call("anim_swap", json!({ "graph": ui, "original": slot["clip"], "new": clip["clip"], "embedded": null, "skeleton": skeleton })).ok();
            copies.push(crate::placed_copy_name(slot["clip"].as_str().unwrap(), clip["clip"].as_str().unwrap()));
            let edited = h.call("edited_paths", json!({})).ok().to_string();
            for c in &copies {
                assert!(edited.contains(c.as_str()), "after {hero}: {c} is gone from {edited}");
            }
        }
    });
}

/// The voice page offers the heroes of the select screen, the others apart, and shows a mod's lines that no hero says.
#[test]
#[ignore = "reads the installed game; run alone"]
fn the_voice_page_tells_heroes_from_other_voices() {
    let votes = |v: &VpkArchive| {
        let of = |p: &&str| p.starts_with("sounds/ui/ui_prematch_vote_") && p.ends_with(".vsnd_c");
        v.entries().iter().map(|e| e.path()).filter(of).map(|p| (p.to_string(), super::inputs::read(v, p))).collect::<Vec<_>>()
    };
    with_mod("votes", votes, |h| {
        let info = h.call("voice_open", json!({})).ok().clone();
        let ids = |v: &Value| v.as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let (heroes, others) = (ids(&info["all_heroes"]), ids(&info["others"]));
        let select = h.call("select_heroes", json!({})).ok().clone();
        let playable: Vec<&str> = select.as_array().unwrap().iter().map(|x| x["code"].as_str().unwrap()).collect();
        assert!(heroes.len() > 30 && heroes.iter().all(|x| playable.contains(&x.as_str())), "{heroes:?}");
        assert!(others.iter().any(|x| x == "npc_shopkeeper") && others.iter().all(|x| !playable.contains(&x.as_str())), "{others:?}");
        assert_eq!(info["scope"], json!([dl_voice::NO_HERO]));
        assert_eq!(ids(&info["facets"]["heroes"]), [dl_voice::NO_HERO]);
        let list = h.call("vfx_list", json!({ "includeGame": false, "heroes": null })).ok().clone();
        assert!(list["all_heroes"].as_array().unwrap().iter().all(|x| playable.contains(&x.as_str().unwrap())), "{}", list["all_heroes"]);
    });
}
