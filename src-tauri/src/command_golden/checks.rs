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
            dl_model::phys_add::testdata::damaged(&haze, FourCC::DATA, 17),
            dl_model::phys_add::testdata::damaged(&haze, FourCC::PHYS, 21),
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
    use dl_model::anim::{clip_meta, decode_skeleton};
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
    assert_eq!(counts, [(336, 18), (7, 3), (194, 9), (4, 5)]);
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
        // The menu graph of the first plays no clip, the second has none.
        assert_eq!(without, ["fortuna", "haze_wip"]);
    });
}

/// Every hero shows its own model, and the viewer plays the clips the page says it can.
#[test]
#[ignore = "reads the installed game; run alone"]
fn every_hero_previews_its_clips_on_its_own_model() {
    with_mod("models", notes, |h| {
        let heroes = h.call("anim_heroes", json!({})).ok().clone();
        let (mut models, mut shared) = (std::collections::BTreeMap::new(), Vec::new());
        for x in heroes.as_array().unwrap() {
            let (hero, skeleton) = (x["variation"].as_str().unwrap().to_lowercase(), &x["skeleton"]);
            let Some(model) = x["model"].as_str() else {
                models.insert(hero, String::new());
                continue;
            };
            let graphs = h.call("anim_graphs", json!({ "variation": hero })).ok().clone();
            if let Some(ui) = graphs.as_array().unwrap().iter().find(|g| g["name"] == "hero_ui") {
                let view = h.call("anim_graph", json!({ "path": ui["path"] })).ok().clone();
                if view["model"] != x["model"] {
                    // The page shows the hero's own model where the skeleton is the hero's.
                    assert_eq!(&view["info"]["skeleton"], skeleton, "{hero}");
                    shared.push((hero.clone(), ui["path"].as_str().unwrap().to_string()));
                }
            }
            let clips = h.call("anim_clips", json!({ "skeleton": skeleton, "model": model })).ok().clone();
            let shown = h.call("model_open", json!({ "path": model })).ok().clone();
            let mut played = 0;
            for (i, c) in clips.as_array().unwrap().iter().enumerate() {
                let name = c["embedded"].as_str().or(c["name"].as_str()).unwrap();
                let there = shown["clips"].as_array().unwrap().iter().find(|s| s["name"] == name.trim_start_matches('@'));
                assert!(there.is_some() || c["viewable"] == false, "{hero}: {name}");
                if let Some(s) = there.filter(|_| i % 40 == 0) {
                    let r = h.call("model_clip_glb", json!({ "index": s["index"] }));
                    assert!(matches!(r, Reply::Raw(_)), "{hero}: {name}: {r:?}");
                    played += 1;
                }
            }
            assert!(played > 0, "{hero}");
            models.insert(hero, model.to_string());
        }
        // The stand-in for unfinished heroes plays the menu graph of another hero, on its skeleton.
        assert_eq!(shared, [("gen_man".to_string(), "animgraphs/animgraph2/hero/hero_ui.vnmgraph+magician.vnmgraph_c".to_string())]);
        for (hero, model) in [
            ("kelvin", "heroes_staging/kelvin_v2/kelvin"),
            ("viscous_v1", "heroes_staging/viscous/viscous"),
            ("mo_krill", "heroes_staging/digger/digger"),
            ("ivy", "heroes_wip/ivy/ivy"),
            ("yamato", "heroes_staging/yamato_v2/yamato"),
            ("pocket", "heroes_wip/pocket/pocket"),
            ("geist", "heroes_wip/geist/geist"),
            ("haze", "heroes_staging/haze/haze"),
        ] {
            assert_eq!(models[hero], format!("models/{model}.vmdl_c"));
        }
        let without: Vec<_> = models.iter().filter(|(_, m)| m.is_empty()).map(|(h, _)| h.as_str()).collect();
        // The game has graphs of these, but neither skeleton nor model.
        assert_eq!(without, ["boho", "druid", "fortuna", "haze_wip", "viscous"]);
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
        let half = h.call("anim_swap", json!({ "graph": ui, "original": slots[1]["clip"], "new": plain["clip"], "embedded": "none", "skeleton": skeleton }));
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

/// A graph of a hero's helper (a bird, a turret) takes clips of its own skeleton only, whatever the page asks for.
#[test]
#[ignore = "reads the installed game; run alone"]
fn every_graph_takes_only_clips_of_its_own_skeleton() {
    use dl_model::anim::{clip_meta, decode_skeleton, graph_info};
    let game = s2_testkit::Corpus::open().unwrap().install().game_vpk();
    let v = VpkArchive::open(&game).unwrap();
    let (mut taken, mut helpers, mut refused) = (0, 0, 0);
    with_mod("skeletons", notes, |h| {
        let mut lists: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
        let mut clips_of = |skeleton: &str| -> Vec<Value> {
            let ask = || match h.call("anim_clips", json!({ "skeleton": skeleton })) {
                Reply::Json(list) => list.as_array().unwrap().clone(),
                _ => Vec::new(),
            };
            lists.entry(skeleton.to_string()).or_insert_with(ask).clone()
        };
        for hero in h.call("anim_heroes", json!({})).ok().as_array().unwrap() {
            let own = clips_of(hero["skeleton"].as_str().unwrap());
            for graph in h.call("anim_graphs", json!({ "variation": hero["variation"] })).ok().as_array().unwrap() {
                let path = graph["path"].as_str().unwrap();
                let info = h.call("anim_graph", json!({ "path": path })).ok()["info"].clone();
                let skeleton = info["skeleton"].as_str().unwrap();
                let listed = clips_of(skeleton);
                let slots = info["slots"].as_array().unwrap();
                let Some(slot) = slots.iter().find(|s| !s["used_by"].as_array().unwrap().is_empty()).or(slots.first()) else { continue };
                let swap = |c: &Value, skeleton: &str| {
                    h.call("anim_swap", json!({ "graph": path, "original": slot["clip"], "new": c["clip"], "embedded": c["embedded"], "skeleton": skeleton }))
                };
                let old = |c: &&Value| c["embedded"].is_string() && c["additive"] == false;
                let plain = |c: &&Value| c["embedded"].is_null() && c["additive"] == false && c["clip"] != slot["clip"];
                // Turning an old animation into a clip reads the whole model: menus and helpers only.
                let helper = hero["skeleton"] != info["skeleton"];
                let converts = listed.iter().find(old).filter(|_| helper || path.contains("/hero_ui."));
                for c in [listed.iter().find(plain), converts].into_iter().flatten() {
                    let r = swap(c, skeleton);
                    assert!(!matches!(r, Reply::Err(_)), "{path} <- {c}: {r:?}");
                    let id = decode_skeleton(&super::inputs::read(&v, &format!("{skeleton}_c"))).unwrap().id().to_string();
                    let e = h.state().edits();
                    let now = graph_info(&e.anim_edits[path].bytes).unwrap().slots[slot["index"].as_u64().unwrap() as usize].clip.clone() + "_c";
                    let edit = e.clip_edits.iter().find(|(p, _)| p.eq_ignore_ascii_case(&now));
                    let bytes = edit.map_or_else(|| super::inputs::read(&v, &now), |(_, b)| b.to_vec());
                    assert_eq!(clip_meta(&bytes).unwrap().skeleton, id, "{path} plays {now}");
                    taken += 1;
                }
                if !helper {
                    continue;
                }
                helpers += 1;
                let before = h.call("edited_paths", json!({})).ok().clone();
                for c in [own.iter().find(plain), own.iter().find(old)].into_iter().flatten() {
                    for sent in [skeleton, hero["skeleton"].as_str().unwrap()] {
                        if c["embedded"].is_string() && sent == skeleton {
                            continue;
                        }
                        let Reply::Err(e) = swap(c, sent) else { panic!("{path} took {c}") };
                        let e = e.as_str().unwrap();
                        assert!(e.contains("another character") || e.contains("no skeleton"), "{path} <- {c}: {e}");
                        refused += 1;
                    }
                }
                assert_eq!(h.call("edited_paths", json!({})).ok(), &before);
            }
            h.call("anim_revert", json!({ "graph": null })).ok();
        }
    });
    eprintln!("taken {taken}, helper graphs {helpers}, refused {refused}");
    assert!(taken > 300 && helpers > 20 && refused > 40, "{taken} {helpers} {refused}");
}

/// Where the head is in a clip's first frame.
fn head_of(clip: &[u8], skel: &dl_model::anim::AnimSkeleton) -> [f32; 3] {
    let frame = s2_anim::Clip::parse(clip).unwrap().frame(0).unwrap();
    let mut at = skel.bone_index("head").unwrap();
    let mut t = frame[at];
    while let Some(up) = skel.bones()[at].parent {
        (at, t) = (up, frame[up].then(&t));
    }
    t.translation
}

/// One old-format animation in two menu slots stands in each where that slot's own clip does.
#[test]
#[ignore = "reads the installed game; run alone"]
fn an_old_animation_is_framed_for_every_slot_it_plays_in() {
    let game = s2_testkit::Corpus::open().unwrap().install().game_vpk();
    let v = VpkArchive::open(&game).unwrap();
    let read = |p: &str| super::inputs::read(&v, &format!("{p}_c"));
    with_mod("two-slots", notes, |h| {
        let (skeleton, ui) = menu_of(h, "haze");
        let skel = dl_model::anim::decode_skeleton(&read(&skeleton)).unwrap();
        let clips = h.call("anim_clips", json!({ "skeleton": skeleton })).ok().clone();
        let old = clips.as_array().unwrap().iter().find(|c| c["name"] == "WallAttach_forward" && c["embedded"].is_string()).unwrap();
        let (slots, _) = slots_and_clips(h, &skeleton, &ui);
        let slot = |end: &str| slots.iter().find(|s| s["clip"].as_str().unwrap().ends_with(end)).unwrap()["clip"].as_str().unwrap().to_string();
        let (select, shop) = (slot("/ui_hero_select.vnmclip"), slot("/ui_shop.vnmclip"));
        let swap = |slot: &str, on: bool| {
            let new = if on { old["clip"].clone() } else { Value::Null };
            h.call("anim_swap", json!({ "graph": ui, "original": slot, "new": new, "embedded": old["embedded"], "skeleton": skeleton })).ok();
        };
        // The head in what the slot plays now, and in the game's own clip.
        let heads = |slot: &str| {
            let e = h.state().edits();
            let at = slots.iter().find(|s| s["clip"] == slot).unwrap()["index"].as_u64().unwrap() as usize;
            let now = dl_model::anim::graph_info(&e.anim_edits[&ui].bytes).unwrap().slots[at].clip.clone();
            let file = e.clip_edits.iter().find(|(p, _)| p.eq_ignore_ascii_case(&format!("{now}_c"))).unwrap().1;
            (head_of(file, &skel), head_of(&read(slot), &skel))
        };
        let same = |slot: &str| {
            let (now, want) = heads(slot);
            assert!(now.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02), "{slot}: {now:?} instead of {want:?}");
            now
        };
        swap(&select, true);
        let first = same(&select);
        assert!([-4.12, 1.00, 80.67].iter().zip(first).all(|(a, b)| (a - b).abs() < 0.01), "{first:?}");
        swap(&shop, true);
        assert_eq!(same(&select), first);
        same(&shop);
        let soften = |on: bool| h.call("anim_soften", json!({ "skeleton": skeleton, "clip": old["clip"], "on": on, "embedded": old["embedded"] })).clone();
        let copy = || h.clip_edit(&copy_of(&select, old)).unwrap();
        let plain = copy();
        assert!(!matches!(soften(true), Reply::Err(_)));
        assert_ne!(copy(), plain);
        assert!(!matches!(soften(false), Reply::Err(_)));
        assert_eq!(copy(), plain);
        swap(&shop, false);
        assert_eq!(same(&select), first);
        swap(&select, false);
        assert_eq!(h.call("edited_paths", json!({})).ok(), &json!([]));
    });
}

fn copy_of(slot: &str, clip: &Value) -> String {
    format!("{}_c", crate::placed_copy_name(slot, clip["clip"].as_str().unwrap()))
}

/// A softened clip of an opened mod that an earlier build placed stays softened when a menu slot changes.
#[test]
#[ignore = "reads the installed game; run alone"]
fn a_softened_clip_of_the_mod_outlives_a_swap() {
    const CLIP: &str = "models/heroes_staging/haze/clips/ability_bullet_flurry__at_ui_shop.vnmclip";
    let files = |v: &VpkArchive| vec![(format!("{CLIP}_c"), super::inputs::read(v, "models/heroes_staging/haze/clips/ability_bullet_flurry.vnmclip_c"))];
    with_mod("soft", files, |h| {
        let (skeleton, ui) = menu_of(h, "haze");
        let (slots, clips) = slots_and_clips(h, &skeleton, &ui);
        let soft = || {
            let list = h.call("anim_clips", json!({ "skeleton": skeleton })).ok().clone();
            list.as_array().unwrap().iter().find(|c| c["clip"] == CLIP).unwrap()["softened"] == true
        };
        h.call("anim_soften", json!({ "skeleton": skeleton, "clip": CLIP, "on": true, "embedded": null })).ok();
        let kept = h.clip_edit(&format!("{CLIP}_c"));
        assert!(kept.is_some() && soft());
        // Not the clip whose copy in this slot would have the same name.
        let other = clips
            .iter()
            .find(|c| c["additive"] == false && !c["name"].as_str().unwrap().starts_with("ability_bullet_flurry") && c["clip"] != slots[0]["clip"])
            .unwrap();
        for new in [other["clip"].clone(), Value::Null] {
            h.call("anim_swap", json!({ "graph": ui, "original": slots[0]["clip"], "new": new, "embedded": null, "skeleton": skeleton })).ok();
            assert_eq!((h.clip_edit(&format!("{CLIP}_c")) == kept, soft()), (true, true), "{new}");
        }
    });
}

/// Clips are found by the skeleton they name, whatever folder they lie in, and an old animation of such a hero converts.
#[test]
#[ignore = "reads the installed game; run alone"]
fn heroes_with_clips_in_other_folders_list_them() {
    with_mod("folders", notes, |h| {
        let mut counts = Vec::new();
        for (hero, name) in
            [("kelvin", 365), ("ivy", 160), ("warden", 166), ("lash", 283), ("magician", 106), ("mirage", 404), ("mcginnis", 483), ("astro", 229)]
        {
            let heroes = h.call("anim_heroes", json!({})).ok().clone();
            let skeleton =
                heroes.as_array().unwrap().iter().find(|x| x["skeleton"].as_str().unwrap().ends_with(&format!("/{hero}.vnmskel"))).unwrap()["skeleton"].clone();
            let list = h.call("anim_clips", json!({ "skeleton": skeleton })).ok().clone();
            let (old, files): (Vec<&Value>, Vec<&Value>) = list.as_array().unwrap().iter().partition(|c| c["embedded"].is_string());
            counts.push((hero, files.len(), name));
            let names: std::collections::BTreeSet<&str> = files.iter().map(|c| c["name"].as_str().unwrap()).collect();
            assert_eq!(names.len(), files.len(), "{hero}: two clips of one name");
            if let Some(c) = old.iter().find(|c| c["additive"] == false) {
                let made = h.call("anim_soften", json!({ "skeleton": skeleton, "clip": c["clip"], "on": true, "embedded": c["embedded"] }));
                assert!(matches!(made, Reply::Json(_)), "{hero}: {made:?}");
            }
        }
        assert!(counts.iter().all(|(_, n, want)| n == want), "{counts:?}");
    });
}

/// The page lists every clip the game has for each hero's skeleton, and nothing for a hero whose skeleton it lacks.
#[test]
#[ignore = "reads the installed game; run alone"]
fn every_hero_lists_all_its_clips() {
    let v = VpkArchive::open(s2_testkit::Corpus::open().unwrap().install().game_vpk()).unwrap();
    let mut exist: std::collections::BTreeMap<String, usize> = Default::default();
    for e in v.entries().iter().filter(|e| e.path().ends_with(".vnmclip_c") && !e.path().contains(".vnmclip+")) {
        let made_for = s2_anim::Clip::parse(&v.read(e).unwrap()).unwrap().skeleton().to_ascii_lowercase();
        *exist.entry(made_for).or_default() += 1;
    }
    with_mod("all-clips", notes, |h| {
        let heroes = h.call("anim_heroes", json!({})).ok().clone();
        let (mut checked, mut bare) = (0, Vec::new());
        for hero in heroes.as_array().unwrap() {
            let skeleton = hero["skeleton"].as_str().unwrap();
            let list = h.call("anim_clips", json!({ "skeleton": skeleton })).ok().clone();
            let files = list.as_array().unwrap().iter().filter(|c| c["embedded"].is_null()).count();
            let want = v.get(&format!("{skeleton}_c")).map_or(0, |_| exist.get(&skeleton.to_ascii_lowercase()).copied().unwrap_or(0));
            assert_eq!(files, want, "{hero}");
            checked += 1;
            if files == 0 {
                bare.push(hero["variation"].as_str().unwrap().to_owned());
            }
        }
        // The game build of 2026-12 ships no clip made for these.
        assert_eq!((checked, bare), (51, ["Viscous", "boho", "druid", "fortuna", "haze_wip"].map(String::from).to_vec()));
    });
}

/// A clip is made in the shape of one that plays on its own, where the skeleton has any.
#[test]
#[ignore = "reads the installed game; run alone"]
fn a_new_clip_takes_its_shape_from_one_that_plays_alone() {
    with_mod("template", notes, |h| {
        let state = h.state();
        let layers = crate::open_archive(&state).unwrap();
        let mut first_adds = 0;
        for (skeleton, files) in crate::clip_files(&state, &layers).iter() {
            let additive = |p: &String| dl_model::anim::clip_meta(&layers.read(p).unwrap()).unwrap().additive;
            let Ok(skel) = crate::read_skeleton(&layers, skeleton) else { continue };
            let template = crate::template_clip(&state, &layers, &skel).unwrap();
            let adds = dl_model::anim::clip_meta(&template).unwrap().additive;
            assert_eq!(adds, files.iter().all(additive), "{skeleton}");
            first_adds += usize::from(additive(&files[0]) && !adds);
        }
        assert!(first_adds > 0, "no skeleton whose first clip only adds motion");
    });
}
