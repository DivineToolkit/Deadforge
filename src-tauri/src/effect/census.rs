//! Every effect as the Effects page grades it, asked for with the page's own commands. `tests-js/effect-census.mjs` counts it.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use dl_effect::{driving, read_entries, Files, Index, Joint, Role};
use s2_kv3::Value as Data;
use s2_particle::{List, ParticleFile};
use s2_vpk::VpkArchive;
use serde_json::{json, Value};

use crate::ability_data::tests::data;
use crate::command_golden::harness::Harness;
use crate::creator_tests::{effect, Files as Folder};

/// Asked for at once.
const EACH: usize = 48;

/// Each effect with the one it plays inside, if any, whether nothing names it, and what is said of it.
fn seen(h: &Harness, mut each: impl FnMut(&str, Option<&str>, bool, &Value)) {
    let index = h.call("effect_index", json!({})).ok().clone();
    let rows = index["files"].as_array().unwrap();
    let path = |i: &Value| rows[i.as_u64().unwrap() as usize]["path"].clone();
    let asked: Vec<Value> =
        rows.iter().map(|r| json!({ "path": r["path"], "homes": r["homes"].as_array().unwrap().iter().map(path).collect::<Vec<_>>() })).collect();
    let unnamed: HashMap<&str, bool> = rows.iter().map(|r| (r["path"].as_str().unwrap(), r["unnamed"].as_bool().unwrap())).collect();
    for some in asked.chunks(EACH) {
        let said = h.call("effect_look_at", json!({ "all": some })).ok().clone();
        for (a, i) in some.iter().zip(said.as_array().unwrap()) {
            let inside = i["part"].as_array().is_some_and(|p| !p.is_empty());
            let path = a["path"].as_str().unwrap();
            each(path, inside.then(|| i["members"][0]["path"].as_str().unwrap()), unnamed[path], i);
        }
    }
}

/// Of the game whose pak is `DEADFORGE_CENSUS_GAME`, into the file `DEADFORGE_CENSUS`.
#[test]
#[ignore = "plays every effect of the installed game"]
fn every_effect_of_the_game() {
    let at = |name: &str| std::env::var_os(name).unwrap_or_else(|| panic!("{name} is not set"));
    let (pak, file) = (at("DEADFORGE_CENSUS_GAME"), std::fs::File::create(at("DEADFORGE_CENSUS")).unwrap());
    let mut out = std::io::BufWriter::new(file);
    let h = Harness::new();
    h.state().game.found_at(pak.into());
    writeln!(out, "{}", h.call("effect_abilities", json!({})).ok()).unwrap();
    seen(&h, |path, home, unnamed, info| {
        let mut info = if info.is_null() { json!({}) } else { info.clone() };
        info["path"] = path.into();
        info["home"] = home.into();
        info["unnamed"] = unnamed.into();
        writeln!(out, "{info}").unwrap();
    });
}

const SHIELD: &str = "particles/abilities/warden/warden_high_alert_buff_shield.vpcf_c";
/// Nothing in the game starts it, and it names the shield.
const BUFF: &str = "particles/abilities/warden/warden_high_alert_buff.vpcf_c";
const CAST: &str = "particles/ice_cast.vpcf_c";
const HIT: &str = "particles/hit.vpcf_c";
const SPARK: &str = "particles/spark.vpcf_c";
const SMOKE: &str = "particles/smoke.vpcf_c";
/// No script names it, but it is not known that nothing starts it.
const PUFF: &str = "particles/puff.vpcf_c";

/// No file of the game names it, and it starts the edge.
const DUST: &str = "particles/abilities/abrams/abrams_charge_dust_anime.vpcf_c";
const EDGE: &str = "particles/abilities/abrams/abrams_charge_edge.vpcf_c";

fn game() -> Vec<(String, Vec<u8>)> {
    let drawn = |children: &[&str]| {
        let mut f = ParticleFile::read(&effect([90, 0, 0])).unwrap();
        f.upgrade().unwrap();
        f.insert_function(List::Renderers, 0, "C_OP_RenderSprites").unwrap();
        for c in children {
            f.add_child(9, c.trim_end_matches("_c")).unwrap();
        }
        f.write().unwrap()
    };
    let script = |name: &str, by: &str, path: &str| (script_path(name), data(&[(by, &[("m_effect", path.trim_end_matches("_c"))])]));
    vec![
        (SHIELD.into(), drawn(&[])),
        (BUFF.into(), drawn(&[SHIELD, SPARK, SMOKE])),
        (PUFF.into(), drawn(&[SMOKE])),
        (SMOKE.into(), drawn(&[])),
        (CAST.into(), drawn(&[HIT])),
        (HIT.into(), drawn(&[SPARK])),
        (SPARK.into(), drawn(&[])),
        (DUST.into(), drawn(&[EDGE])),
        (EDGE.into(), drawn(&[])),
        script("abilities", "ice", CAST),
        script("npc_units", "neutral_with_shield", SHIELD),
        script("misc", "pickup", HIT),
    ]
}

fn script_path(name: &str) -> String {
    crate::ability_data::path().replace("abilities", name)
}

struct Pack(VpkArchive);

impl Files for Pack {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        self.0.read(self.0.get(path).ok_or("not there")?).map_err(|e| e.to_string())
    }

    fn has(&self, path: &str) -> bool {
        self.0.get(path).is_some()
    }
}

/// What both have to say alike, whatever random numbers this computer has.
fn told(home: Option<&str>, unnamed: bool, info: &Value) -> Value {
    json!({ "home": home, "unnamed": unnamed, "part": info["part"], "unstarted": info["unstarted"], "counts": info["counts"], "missing": info["missing"], "lowered": info["lowered"] })
}

#[test]
fn the_page_and_the_files_alone_say_the_same_of_every_effect() {
    let f = Folder::new();
    f.game(game());
    let h = Harness::new();
    h.state().game.found_at(f.game_vpk());
    let mut page = BTreeMap::new();
    seen(&h, |path, home, unnamed, info| drop(page.insert(path.to_owned(), told(home, unnamed, info))));

    let files = std::sync::Arc::new(Pack(VpkArchive::open(f.game_vpk()).unwrap()));
    let read = |name: &&str| Some(s2_resource::kv3::data_document(&files.read(&script_path(name)).ok()?, Default::default()).unwrap().to_value());
    let scripts: Vec<Data> = driving::SCRIPTS.iter().filter_map(read).collect();
    let mut paths: Vec<String> = files.0.entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vpcf_c")).collect();
    paths.sort_unstable();
    let entries = read_entries(&paths, &*files, &|_| {});
    let index = Index::new(paths.iter().cloned().zip(entries).collect(), &driving::named(&scripts));
    let mut census = BTreeMap::new();
    for row in &index.files {
        let homes: Vec<String> = row.homes.iter().map(|h| index.files[*h as usize].path.clone()).collect();
        let home = dl_effect::home(&row.path, &homes, &*files);
        let (root, part) = home.clone().unwrap_or((&row.path, Vec::new()));
        let by = driving::uses(&scripts, root).into_iter().next();
        let joint = Joint::open_part(root, &part, files.clone(), None, None, Role { by: by.as_ref(), on: None }).unwrap();
        census.insert(row.path.clone(), told(home.map(|(h, _)| h), row.unnamed, &serde_json::to_value(&joint.info).unwrap()));
    }
    assert_eq!(page, census);

    let of = |p: &str| (page[p]["home"].as_str(), page[p]["unstarted"].as_bool().unwrap());
    assert_eq!(of(SHIELD), (None, false), "a creature's data names it, so no effect that nothing starts has it");
    assert_eq!(of(BUFF), (None, true));
    assert_eq!(of(HIT), (None, false), "it plays as the script that names it says, though an ability's effect starts it too");
    assert_eq!([of(SPARK), of(SMOKE)], [(Some(HIT), false), (Some(PUFF), false)], "not inside the one that nothing starts");
    let unnamed: Vec<&str> = page.iter().filter(|(_, t)| t["unnamed"] == true).map(|(p, _)| p.as_str()).collect();
    assert_eq!(unnamed, [DUST, EDGE], "not what is known to be started by nothing");
    assert_eq!([of(DUST), of(EDGE)], [(None, false), (Some(DUST), false)], "the mark is no grade");
}
