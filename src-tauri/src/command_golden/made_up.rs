//! The scenarios that need nothing of the real game, on a small made-up one: which of their calls are refused.

use s2_particle::{List, ParticleFile};
use serde_json::{json, Value};

use super::harness::Harness;
use super::normalise::Normaliser;
use super::record::Scenario;
use super::s_effect_editor::{copies, made_here, new_version, own_folder, pieces, Effects};
use super::s_effect_page::page;
use super::s_files::{in_two_places, installed_over, packs_for_saves, saves_set_aside};
use super::scenarios::Place;
use crate::creator_tests::{effect, Files};

const THEIRS: Effects = Effects {
    root: "particles/root.vpcf_c",
    mid: "particles/mid.vpcf_c",
    leaf: "particles/leaf.vpcf_c",
    played: "particles/played.vpcf_c",
    ability: "ice",
    field: "m_previewParticle",
};

fn drawn(color: i64, children: &[&str]) -> Vec<u8> {
    let mut f = ParticleFile::read(&effect([color, 0, 0])).unwrap();
    f.upgrade().unwrap();
    f.insert_function(List::Renderers, 0, "C_OP_RenderSprites").unwrap();
    for c in children {
        f.add_child(9, c.trim_end_matches("_c")).unwrap();
    }
    f.write().unwrap()
}

fn game() -> Vec<(String, Vec<u8>)> {
    let of = THEIRS;
    let names = crate::ability_data::tests::data(&[(of.ability, &[(of.field, of.played.trim_end_matches("_c"))])]);
    let files = [
        (of.root, drawn(1, &[of.mid])),
        (of.mid, drawn(2, &[of.leaf, of.leaf])),
        (of.leaf, drawn(3, &[])),
        (of.played, drawn(4, &[of.leaf])),
        ("particles/other.vpcf_c", drawn(5, &[of.mid, of.leaf])),
        (crate::ability_data::path(), names),
        // A first emitter draws with it.
        ("materials/particle/glows/glow07.vtex_c", Vec::new()),
    ];
    files.into_iter().map(|(p, b)| (p.to_owned(), b)).collect()
}

/// What `body` records, call by call.
fn recorded(name: &str, body: impl FnOnce(&mut Scenario, &Place, &Files)) -> Vec<(String, Value)> {
    let _alone = crate::held(&crate::seams::ALONE);
    let f = Files::new();
    f.game(game());
    let at = Place { game: f.game_vpk(), addons: f.addons(), out: f.0.join("out") };
    std::fs::create_dir_all(&at.out).unwrap();
    let (h, norm, dir) = (Harness::new(), Normaliser::new(&[(f.0.as_path(), "<sandbox>")]), f.0.join("recorded").join(name));
    let mut s = Scenario::new(&h, &norm, dir.clone()).varying(&["at"]).deaf_to(&["effect-index"]);
    body(&mut s, &at, &f);
    s.close();
    let mut all: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    all.sort();
    let one = |p: std::path::PathBuf| (p.file_stem().unwrap().to_str().unwrap()[4..].to_owned(), serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap());
    all.into_iter().map(one).collect()
}

/// The commands that were refused, and a part of why, which is never empty.
#[track_caller]
fn refused(calls: &[(String, Value)], want: &[(&str, &str)]) {
    let got: Vec<(&str, String)> = calls.iter().filter_map(|(c, v)| Some((c.as_str(), v.get("err")?.to_string()))).collect();
    assert!(want.iter().all(|(_, why)| !why.is_empty()));
    let as_wanted = got.len() == want.len() && got.iter().zip(want).all(|((c, e), (cmd, why))| c == cmd && e.contains(why));
    assert!(as_wanted, "{got:#?}");
}

/// The replies of `cmd`, in order.
fn replies(calls: &[(String, Value)], cmd: &str) -> Vec<Value> {
    calls.iter().filter(|(c, _)| c == cmd).map(|(_, v)| v["ok"].clone()).collect()
}

/// A mod with a folder of its own, as the recorded ones have.
fn a_mod(f: &Files, name: &str) -> std::path::PathBuf {
    let p = f.0.join("mods").join(format!("{name}_dir.vpk"));
    s2_vpk::write_vpk(&p, &[(own_folder(name), drawn(6, &[]))]).unwrap();
    p
}

#[test]
fn copies_go_into_the_folder_the_mod_has_and_undo_takes_each_back() {
    let calls = recorded("copies", |s, at, f| {
        at.open(s, &a_mod(f, "copies"));
        copies(s, at, &THEIRS);
    });
    let why = [
        ("effect_edit_own", "by its name"),
        ("effect_edit_own", "Only this effect starts it already"),
        ("effect_edit_duplicate", "It is no emitter"),
        ("effect_edit_borrow", "It is this emitter itself"),
    ];
    refused(&calls, &why);
    let held: Vec<usize> = replies(&calls, "effect_edited_files").iter().map(|v| v.as_object().unwrap().len()).collect();
    let (own, more, all, twice) = (held[0], held[1], held[2], held[3]);
    assert!(own == 3 && own < twice && twice < all && all < more, "{held:?}");
    assert_eq!(held[2..], [all, twice, own, twice, all, twice, all, more], "{held:?}");
    for v in replies(&calls, "effect_edited_files") {
        assert!(v.as_object().unwrap().keys().all(|p| p == THEIRS.root || p.starts_with("particles/deadforge/copies_1/")), "{v}");
    }
}

#[test]
fn pieces_are_kept_used_and_deleted() {
    let calls = recorded("pieces", |s, at, f| {
        at.open(s, &a_mod(f, "pieces"));
        pieces(s, &THEIRS);
    });
    refused(&calls, &[("piece_save", "It has no name"), ("piece_delete", "was not deleted"), ("effect_edit_borrow", "cannot be read")]);
    let lists = replies(&calls, "piece_list");
    let names = |v: &Value| v.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(lists.iter().map(names).collect::<Vec<_>>(), [vec![], vec!["A ring".to_owned(), "My snare".into()], vec!["A ring".into()]]);
    assert_eq!(lists[1][0]["at"], "<varies>");
}

#[test]
fn an_effect_made_here_goes_to_an_ability_and_is_deleted() {
    let calls = recorded("made", |s, at, f| {
        at.open(s, &a_mod(f, "made"));
        made_here(s, at, &THEIRS);
    });
    let why = [
        ("effect_put", "Nothing in it draws"),
        ("effect_edit_new_parts", "There is no such list"),
        ("effect_edit_first_ops", "There are parts in it already"),
        ("effect_slots", "The game has no ability nobody"),
        ("effect_put", "It is this effect itself"),
        ("effect_put", "would be lost"),
        ("effect_put_alone", "No place was chosen"),
        ("effect_delete", "Only one you made here"),
        ("effect_delete", "drops"),
    ];
    refused(&calls, &why);
    let edited = replies(&calls, "effect_edited_files");
    let new = "particles/deadforge/made_1/made/golden_glow_.vpcf_c";
    assert_eq!([edited[0].get(new).is_some(), edited[1].get(new).is_some()], [false, true], "{edited:?}");
}

#[test]
fn changes_are_made_again_on_a_new_version_of_the_file() {
    let calls = recorded("version", |s, at, f| {
        let file = a_mod(f, "version");
        let newer = || s2_vpk::write_vpk(&file, &[(THEIRS.leaf.to_owned(), drawn(7, &[]))]).unwrap();
        new_version(s, at, &THEIRS, &file, newer);
    });
    refused(&calls, &[("effect_edit_replay", "newest version"), ("effect_edit_replay", "newest version")]);
    let docs = replies(&calls, "effect_edit_open");
    assert_eq!((&docs[0]["other_start"], replies(&calls, "effect_edit_replay")[1]["effect"]["other_start"].clone()), (&json!(true), json!(false)));
    assert_eq!(replies(&calls, "effect_edit_replay")[1]["lost"], json!([]));
}

#[test]
fn an_effect_plays_alone_together_and_as_a_picture() {
    let calls = recorded("page", |s, at, f| {
        at.open(s, &a_mod(f, "page"));
        page(s, &THEIRS);
    });
    // This game has no heroes, no pictures and no random numbers, without which a picture does not play.
    let why = [
        ("effect_abilities", "scripts/heroes.vdata_c"),
        ("effect_texture", "no such texture"),
        ("effect_model", "no such model"),
        ("effect_model", "no such model"),
        ("effect_change", "10 to 1000"),
        ("effect_frames", "session"),
        ("effect_frames", "no longer open"),
        ("effect_frames", "no longer open"),
    ];
    refused(&calls, &why);
}

#[test]
fn a_mod_in_two_places_is_put_together() {
    let calls = recorded("places", |s, at, _| {
        let files: Vec<_> = game().into_iter().filter(|(p, _)| p.ends_with(".vpcf_c")).collect();
        in_two_places(s, at, &files);
    });
    let why = [
        ("library_toggle", "do not lie together"),
        ("library_put_together", "another file has its place"),
        ("library_put_together", "pak06_dir.vpk: not found in the addons folder"),
    ];
    refused(&calls, &why);
    let ready: Vec<Value> = replies(&calls, "library_scan").iter().map(|v| v["paks"][0]["torn"]["ready"].clone()).collect();
    assert_eq!(ready, [json!(true), json!(false), Value::Null]);
}

/// `pak05` in addons with one effect.
fn downloaded(at: &Place) {
    s2_vpk::write_vpk(at.addons.join("pak05_dir.vpk"), &[(THEIRS.leaf.to_owned(), effect([200, 40, 0]))]).unwrap();
}

#[test]
fn a_mod_packed_over_is_put_back() {
    let calls = recorded("over", |s, at, _| {
        downloaded(at);
        installed_over(s, at, THEIRS.leaf);
    });
    refused(&calls, &[("backup_restore", "no such backup")]);
    let names = |v: &Value| v["backups"]["pak05_dir.vpk"].as_array().map_or(0, Vec::len);
    assert_eq!(replies(&calls, "game_addons").iter().map(names).collect::<Vec<_>>(), [0, 2, 2]);
}

#[test]
fn both_saves_of_a_mod_are_brought_back() {
    let calls = recorded("aside", |s, at, _| {
        downloaded(at);
        saves_set_aside(s, at, THEIRS.leaf);
    });
    refused(&calls, &[("aside_bring_back", "no such save"), ("aside_bring_back", "Save your changes first")]);
    let asides: Vec<Value> = replies(&calls, "game_addons").iter().map(|v| v["asides"][0]["name"].clone()).collect();
    assert_eq!(asides, ["pak05_dir_HASH.aside1", "pak05_dir_HASH.aside2"]);
}

#[test]
fn packs_that_only_saves_need_are_deleted_when_asked() {
    let calls = recorded("saves", |s, at, _| {
        downloaded(at);
        packs_for_saves(s, at, THEIRS.leaf);
    });
    refused(&calls, &[]);
    let told: Vec<Value> = replies(&calls, "game_addons").iter().map(|v| v["for_saves"]["packs"].clone()).collect();
    assert_eq!(told, [json!(2), Value::Null]);
    let freed: Vec<usize> = replies(&calls, "backups_free").iter().map(|v| v["deleted"].as_array().unwrap().len()).collect();
    assert_eq!(freed, [2, 0]);
}
