//! The commands that recolor and hide effects. The work is in `dl_vfx` and `particle_edit`.

use std::sync::Arc;

use dl_vfx::list::{Opened, VfxFile};
use dl_vfx::owner::Owners;
use dl_voice::VoiceIndex;
use s2_vpk::Layers;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::{self, run_blocking};
use super::particle_edit::Recolor;
use super::{effect, held, keep_voices, open_archive, particle_edit, playable, put, view_of, AppState, Voices};

/// The kind of the jobs here.
const RECOLOR: &str = "recolor";

fn before_look(state: &AppState, path: &str) -> Result<Vec<u8>, AppError> {
    let (_, layers, edits) = state.now()?;
    Ok(particle_edit::before_look(&view_of(layers, &edits), path, &edits)?)
}

/// Colors inside one `.vpcf_c`, before any recolor. Read only.
#[tauri::command]
pub(crate) async fn vfx_scan<R: Runtime>(app: AppHandle<R>, path: String) -> Result<Vec<dl_vfx::Slot>, AppError> {
    run_blocking(move || {
        let bytes = before_look(&app.state::<AppState>(), &path)?;
        dl_vfx::scan_vpcf(&bytes).map_err(|e| AppError::refused(format!("{path}: cannot read particle data: {e}")))
    })
    .await
}

/// The decoded particle data as JSON text, to see what a file really holds.
#[tauri::command]
pub(crate) async fn vfx_raw<R: Runtime>(app: AppHandle<R>, path: String) -> Result<String, AppError> {
    run_blocking(move || {
        let bytes = before_look(&app.state::<AppState>(), &path)?;
        dl_vfx::raw_json(&bytes, 60_000).map_err(|e| AppError::refused(format!("{path}: {e}")))
    })
    .await
}

#[derive(Serialize)]
pub(crate) struct VfxList {
    /// Heroes whose game particles are added (the chosen ones, else the detected ones).
    heroes: Vec<String>,
    /// Heroes the opened VPK is for, judged from its own file paths.
    detected: Vec<String>,
    /// Every known hero, to pick more from.
    all_heroes: Vec<String>,
    files: Vec<VfxFile>,
    /// The opened VPK is the game itself: nothing in it is the creator's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    whole_game: bool,
}

/// Hero names, taken from the game's voice events. Built once and kept.
fn known_heroes(state: &State<AppState>, layers: &Arc<Layers>) -> Vec<String> {
    if let Some(v) = held(&state.voice).as_ref() {
        return v.full.heroes();
    }
    match VoiceIndex::build(layers) {
        Ok(full) => {
            let heroes = full.heroes();
            keep_voices(state, layers, Voices { full: Arc::new(full), shown: None, scope: None });
            heroes
        }
        Err(_) => Vec::new(),
    }
}

/// Whose effects are whose, in the open game.
fn owners(state: &State<AppState>, layers: &Layers) -> Owners {
    let mut owners = Owners::new(dl_heroes::names::game_names(layers), effect::OLD_HEROES.clone());
    // Without the scripts the folders still tell.
    for a in effect::effect_abilities(state.clone()).unwrap_or_default() {
        owners.ability(&a.heroes, &a.effects);
    }
    // What the creator changed stays listed.
    owners.keep(state.edits().vfx_edits.keys().cloned());
    owners
}

/// Particle files for the VFX tab: the opened (custom) VPK's own and copies made in the effect editor, each already scanned for
/// colors, so the tab fills itself. `include_game` adds the game's particles of the mod's
/// hero(es) (or of `heroes`, when the user picked them). Over the game's own archive no hero is
/// detected and no file is read: only names are listed.
#[tauri::command]
pub(crate) async fn vfx_list<R: Runtime>(app: AppHandle<R>, include_game: bool, heroes: Option<Vec<String>>) -> Result<VfxList, AppError> {
    run_blocking(move || list(&app.state(), include_game, heroes)).await
}

fn list(state: &State<AppState>, include_game: bool, heroes: Option<Vec<String>>) -> Result<VfxList, AppError> {
    let layers = open_archive(state)?;
    let known = known_heroes(state, &layers);
    let opened = Opened::new(&layers);
    let owners = owners(state, &layers);
    let mut detected = dl_voice::detect_heroes(opened.own_paths(), &known);
    detected.extend(opened.own_paths().filter(|p| p.ends_with(".vpcf_c")).filter_map(|p| owners.among(p, &known)));
    detected.sort_unstable();
    detected.dedup();
    let heroes = opened.heroes(heroes, &detected, &known);
    let mut files = opened.effects(&heroes, &owners, include_game);
    let (_, now, edits) = state.now()?;
    let v = view_of(now.clone(), &edits);
    files.extend(edits.vfx_edits.keys().filter(|p| !now.contains(p)).map(|p| VfxFile::of_edit(p, &owners, particle_edit::before_look(&v, p, &edits), &heroes)));
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(VfxList { heroes, detected, whole_game: opened.whole_game(), all_heroes: playable(state, known), files })
}

#[derive(Serialize)]
pub(crate) struct VfxApplied {
    pub(crate) path: String,
    pub(crate) changed: usize,
    pub(crate) skipped: usize,
    pub(crate) error: Option<String>,
    pub(crate) hidden: bool,
    /// Made by the recolor page, not only by the effect editor.
    pub(crate) look: bool,
    /// Another number with every change of the effect editor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) own: Option<u32>,
}

impl VfxApplied {
    /// Nothing is different.
    pub(crate) fn none(path: &str) -> Self {
        Self { path: path.to_owned(), changed: 0, skipped: 0, error: None, hidden: false, look: false, own: None }
    }

    /// It stayed as it was, and why.
    pub(crate) fn failed(path: &str, why: String) -> Self {
        Self { error: Some(why), ..Self::none(path) }
    }
}

/// Recolor these particle files (applying again replaces the last recolor) and keep the new files
/// until packed. A file whose colors do not change is left out.
#[tauri::command]
pub(crate) async fn vfx_apply<R: Runtime>(app: AppHandle<R>, paths: Vec<String>, recolor: Recolor) -> Result<Vec<VfxApplied>, AppError> {
    jobs::run(app, RECOLOR, move |state, job| particle_edit::set_look(state, paths, job, |l| (l.recolor, l.heat) = (Some(recolor.clone()), None))).await
}

/// Give these particle files a color that changes over each particle's life ("temperature":
/// white-hot, yellow, orange, red...). Builds on a recolor already saved for the file.
#[tauri::command]
pub(crate) async fn vfx_heat<R: Runtime>(app: AppHandle<R>, paths: Vec<String>, stops: Vec<dl_vfx::heat::Stop>) -> Result<Vec<VfxApplied>, AppError> {
    jobs::run(app, RECOLOR, move |state, job| particle_edit::set_look(state, paths, job, |l| l.heat = Some(stops.clone()))).await
}

/// Recolors waiting to be packed.
#[tauri::command]
pub(crate) fn vfx_edits(state: State<AppState>) -> Vec<VfxApplied> {
    state.edits().vfx_edits.iter().map(|(p, e)| e.applied(p)).collect()
}

/// Switch these particle files off: they still load, but draw nothing in game. Kept until
/// packed like a recolor (and undone the same way, with `vfx_revert`).
#[tauri::command]
pub(crate) async fn vfx_hide<R: Runtime>(app: AppHandle<R>, paths: Vec<String>) -> Result<Vec<VfxApplied>, AppError> {
    jobs::run(app, RECOLOR, move |state, job| particle_edit::hide(state, paths, job)).await
}

/// Drop saved recolors and show hidden effects again (`None` = all of them). What the effect editor changed stays.
#[tauri::command]
pub(crate) async fn vfx_revert<R: Runtime>(app: AppHandle<R>, paths: Option<Vec<String>>) -> Result<(), AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        put(&state, state.mod_no(), |e| {
            let paths = paths.unwrap_or_else(|| e.vfx_edits.keys().cloned().collect());
            for p in paths {
                if let Some(own) = e.vfx_edits.remove(&p).and_then(|x| x.own) {
                    e.vfx_edits.insert(p, own.alone());
                }
            }
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::ops::ControlFlow;
    use std::sync::Mutex;

    use serde_json::{json, Value};
    use tauri::Listener;

    use super::super::jobs::Progress;
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, error, open, Files};

    const HAT: &str = "particles/hat.vpcf_c";
    const CAPE: &str = "particles/cape.vpcf_c";
    const BAD: &str = "particles/bad.vpcf_c";

    fn start() -> (Files, Harness) {
        let f = Files::new();
        f.game(vec![(HAT.into(), effect([200, 40, 0])), (CAPE.into(), effect([0, 40, 200])), (BAD.into(), b"junk".to_vec())]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        (f, h)
    }

    fn green() -> Value {
        json!({ "mode": "pick", "color": [0, 200, 0], "keepBrightness": false })
    }

    fn changed(h: &Harness) -> Vec<String> {
        h.state().edits().vfx_edits.keys().cloned().collect()
    }

    /// Calls `cmd` and gives its reply and its `job` events; with `cancel` the page cancels at the first.
    fn job_of(h: &Harness, cmd: &str, args: Value, cancel: bool) -> (Reply, Vec<Value>) {
        let events: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (sink, app) = (events.clone(), h.window());
        let id = h.window().listen_any("job", move |e| {
            let e: Value = serde_json::from_str(e.payload()).unwrap();
            if cancel {
                app.state::<jobs::Jobs>().cancel(e["id"].as_u64().unwrap());
            }
            held(&sink).push(e);
        });
        let reply = h.call(cmd, args);
        h.window().unlisten(id);
        let events = std::mem::take(&mut *held(&events));
        (reply, events)
    }

    #[test]
    fn a_recolor_is_a_job_that_tells_how_far_it_is() {
        let (_f, h) = start();
        let (reply, events) = job_of(&h, "vfx_apply", json!({ "paths": [HAT, BAD, CAPE], "recolor": green() }), false);
        let rows = reply.ok().as_array().unwrap().clone();
        assert_eq!(rows.iter().map(|r| r["path"].as_str().unwrap()).collect::<Vec<_>>(), [HAT, BAD, CAPE]);
        assert_eq!(rows.iter().map(|r| r["changed"].as_u64().unwrap()).collect::<Vec<_>>(), [1, 0, 1]);
        assert_eq!(rows.iter().map(|r| r["error"].is_string()).collect::<Vec<_>>(), [false, true, false], "one that fails keeps no other back");
        assert_eq!(changed(&h), [CAPE, HAT]);
        let last = events.last().unwrap();
        assert_eq!((&last["kind"], &last["done"], &last["total"], &last["outcome"]), (&json!("recolor"), &json!(3), &json!(3), &json!("done")));
    }

    #[test]
    fn a_cancelled_recolor_or_hiding_leaves_the_mod_as_it_was() {
        let (_f, h) = start();
        edit(&h, "vfx_apply", json!({ "paths": [CAPE], "recolor": green() })).ok();
        h.call("edits_save", json!({})).ok();
        let was = h.state().edits().vfx_edits[CAPE].bytes.clone();
        let state = h.call("edit_state", json!({})).ok().clone();
        let red = json!({ "mode": "pick", "color": [200, 0, 0], "keepBrightness": false });
        for (cmd, args) in [("vfx_apply", json!({ "paths": [HAT, CAPE], "recolor": red })), ("vfx_hide", json!({ "paths": [HAT, CAPE] }))] {
            let (reply, events) = job_of(&h, cmd, args, true);
            assert_eq!(error(reply), "Cancelled.", "{cmd}");
            assert_eq!(events.last().unwrap()["outcome"], "cancelled", "{cmd}");
            assert_eq!((changed(&h), h.state().edits().vfx_edits[CAPE].bytes.clone()), (vec![CAPE.to_owned()], was.clone()), "{cmd}");
            assert_eq!(h.call("edit_state", json!({})).ok(), &state, "{cmd}");
        }
    }

    /// Stops the work once every file is done.
    struct AtTheEnd;

    impl Progress for AtTheEnd {
        fn step(&self, done: usize, total: usize, _: &str) -> ControlFlow<()> {
            if total > 0 && done == total {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        }
    }

    #[test]
    fn a_recolor_cancelled_after_its_last_file_changes_nothing_either() {
        let (_f, h) = start();
        let made = particle_edit::set_look(&h.state(), vec![HAT.into(), CAPE.into()], &AtTheEnd, |l| l.hidden = true);
        assert_eq!(made.err().unwrap().to_string(), "Cancelled.");
        assert_eq!(changed(&h), Vec::<String>::new());
    }

    #[test]
    fn an_effect_something_else_changed_meanwhile_is_the_only_one_left_out() {
        let (_f, h) = start();
        *held(&h.state().meanwhile) = Some(Box::new(|s| {
            let bytes = effect([9, 9, 9]).into();
            let other = particle_edit::VfxEdit { bytes, changed: 1, skipped: 0, look: Default::default(), own: None };
            held(&s.store).vfx_edits.insert(HAT.into(), other);
        }));
        let rows = h.call("vfx_apply", json!({ "paths": [HAT, CAPE], "recolor": green() })).ok().clone();
        assert_eq!((&rows[0]["error"], &rows[1]["error"]), (&json!(particle_edit::MEANWHILE), &Value::Null));
        assert_eq!(h.state().edits().vfx_edits[HAT].bytes.to_vec(), effect([9, 9, 9]));
        assert_eq!(changed(&h), [CAPE, HAT]);
    }

    #[test]
    fn an_effect_named_twice_is_recolored_once() {
        let (_f, h) = start();
        let rows = h.call("vfx_apply", json!({ "paths": [HAT, HAT], "recolor": green() })).ok().clone();
        assert_eq!((&rows[0], &rows[0]["error"]), (&rows[1], &Value::Null));
        assert_eq!(changed(&h), [HAT]);
    }

    /// The paths `vfx_list` gives for one hero.
    fn listed(h: &Harness, hero: &str) -> BTreeSet<String> {
        let list = h.call("vfx_list", json!({ "includeGame": true, "heroes": [hero] })).ok().clone();
        list["files"].as_array().unwrap().iter().filter(|f| f["origin"] == "game").map(|f| f["path"].as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn a_hero_has_the_effects_in_the_folder_of_the_name_players_know() {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Value as V, Version};
        let object = |m: Vec<(&str, V)>| V::Object(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
        let file = |v: V| {
            let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::None, dict_id: 0 };
            let mut buf = s2_resource::ResourceBuf::new(0);
            buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap()).unwrap();
            buf.encode()
        };
        let hero = |ability: &str| object(vec![("m_mapBoundAbilities", object(vec![("ESlot_Signature_1", V::String(ability.into()))]))]);
        let heroes = file(object(vec![("hero_atlas", hero("charge")), ("hero_haze", hero("smoke"))]));
        let charge = object(vec![("m_strParticle", V::String("particles/weapons/shot.vpcf".into()))]);
        let paths = &dl_data::newest().paths;
        let voice = |h: &str| format!("soundevents/vo/generated_vo_hero_{h}.vsndevts_c");
        let (abrams, bull, shot, smoke) =
            ("particles/abilities/abrams/a.vpcf_c", "particles/abilities/bull/b.vpcf_c", "particles/weapons/shot.vpcf_c", "particles/abilities/haze/s.vpcf_c");
        let line = |h: &str| file(object(vec![("line", object(vec![("context_name", V::String(format!("hero_{h}")))]))]));
        let mut files: Vec<_> = [abrams, bull, shot, smoke].map(|p| (p.to_owned(), effect([200, 40, 0]))).into();
        files.extend([(paths.scripts.heroes.clone(), heroes), (paths.scripts.abilities.clone(), file(object(vec![("charge", charge)])))]);
        files.extend(["atlas", "haze"].map(|h| (voice(h), line(h))));
        let f = Files::new();
        f.game(files);
        let dir = f.citadel().join(&paths.localization.hero_names);
        std::fs::create_dir_all(&dir).unwrap();
        let names = "\"lang\"\n{\n\"Tokens\"\n{\n\"hero_atlas:n\" \"Abrams\"\n\"hero_haze:n\" \"Haze\"\n}\n}\n";
        std::fs::write(dir.join(&paths.localization.hero_names_english), names).unwrap();
        let h = Harness::new();
        let own = f.0.join("mods").join("one_dir.vpk");
        s2_vpk::write_vpk(&own, &[(abrams.to_owned(), effect([0, 0, 200]))]).unwrap();
        open(&h, &f, &own);
        assert_eq!(listed(&h, "atlas"), [bull, shot].map(String::from).into());
        assert_eq!(listed(&h, "haze"), [smoke.to_owned()].into());
        let found = || h.call("vfx_list", json!({ "includeGame": false, "heroes": null })).ok().clone();
        assert_eq!((&found()["detected"], &found()["files"][0]["hero"]), (&json!(["atlas"]), &json!("atlas")));
        // A new name in the mod changes no folder of the game; the Effects page is told both.
        edit(&h, "hero_name_set", json!({ "code": "atlas", "name": "Haze" })).ok();
        assert_eq!(h.call("hero_names", json!({})).ok()["shown"]["atlas"], "Haze");
        assert_eq!(h.call("effect_list", json!({})).ok()["heroes"], json!({ "atlas": "Abrams", "haze": "Haze" }));
        assert_eq!((listed(&h, "atlas"), listed(&h, "haze")), ([bull, shot].map(String::from).into(), [smoke.to_owned()].into()));
        assert_eq!(found()["detected"], json!(["atlas"]));
    }

    /// Every hero has the same effects here as on the Effects page, also in a mod that renames two. `DF_GAME_PAK`: another archive than the installed one.
    #[test]
    #[ignore = "reads the installed game; needs node"]
    fn every_hero_has_the_effects_the_effects_page_lists() {
        let pak = std::env::var_os("DF_GAME_PAK")
            .map_or_else(|| s2_testkit::Corpus::open().expect("the game install was not found").install().game_vpk(), Into::into);
        let f = Files::new();
        let h = Harness::new();
        h.call("open_vpk", json!({ "path": f.a_mod("one_dir.vpk"), "gamePath": pak })).ok();
        // One name of a folder the game has, one nobody has.
        for (code, name) in [("shiv", "Fire"), ("atlas", "Bob the Second")] {
            edit(&h, "hero_name_set", json!({ "code": code, "name": name })).ok();
        }
        let names = h.call("hero_names", json!({})).ok()["shown"].clone();
        assert_eq!((&names["shiv"], &names["atlas"]), (&json!("Fire"), &json!("Bob the Second")));
        let answers = json!({ "names": names, "abilities": h.call("effect_abilities", json!({})).ok(), "list": h.call("effect_list", json!({})).ok() });
        let file = f.0.join("answers.json");
        std::fs::write(&file, answers.to_string()).unwrap();
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests-js/effect-heroes.mjs");
        let node = std::process::Command::new("node").arg("--experimental-strip-types").arg(script).arg(&file).output().unwrap();
        assert!(node.status.success(), "{}", String::from_utf8_lossy(&node.stderr));
        let of: BTreeMap<String, String> = serde_json::from_slice(&node.stdout).unwrap();
        let there = h.call("vfx_list", json!({ "includeGame": true, "heroes": [] })).ok()["all_heroes"].clone();
        let there: BTreeSet<String> = serde_json::from_value(there).unwrap();
        let mut wrong = Vec::new();
        for hero in &there {
            let name = names[hero].as_str().unwrap_or(hero);
            let (here, page) = (listed(&h, hero), of.iter().filter(|(_, n)| *n == name).map(|(p, _)| p.clone()).collect::<BTreeSet<_>>());
            eprintln!("{hero} ({name}): recolor {}, effects page {}", here.len(), page.len());
            if here != page || page.is_empty() {
                wrong.push((hero, here.symmetric_difference(&page).cloned().collect::<Vec<_>>()));
            }
        }
        let shown: BTreeSet<String> = crate::select::hero_codes(&h.state());
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(there, shown, "heroes the select screen has");
        assert!(there.len() > 30, "{}", there.len());
    }

    #[test]
    fn reverting_runs_off_the_window_thread() {
        let (_f, h) = start();
        edit(&h, "vfx_apply", json!({ "paths": [HAT], "recolor": green() })).ok();
        let ran = Arc::new(Mutex::new(None));
        let seen = ran.clone();
        *held(&h.state().meanwhile) = Some(Box::new(move |_| *held(&seen) = Some(std::thread::current().id())));
        assert_eq!(h.call("vfx_revert", json!({ "paths": null })).ok(), &Value::Null);
        assert_ne!(held(&ran).expect("the revert wrote nothing"), std::thread::current().id());
        assert_eq!(changed(&h), Vec::<String>::new());
    }

    #[test]
    fn errors_keep_their_words() {
        let (_f, h) = start();
        let e = error(h.call("vfx_scan", json!({ "path": BAD })));
        assert!(e.starts_with(&format!("{BAD}: cannot read particle data: ")), "{e}");
        assert!(error(h.call("vfx_raw", json!({ "path": BAD }))).starts_with(&format!("{BAD}: ")));
        let gone = error(h.call("vfx_scan", json!({ "path": "particles/gone.vpcf_c" })));
        assert!(gone.starts_with("particles/gone.vpcf_c: "), "{gone}");
        let shut = Harness::new();
        for (cmd, args) in [
            ("vfx_list", json!({ "includeGame": true, "heroes": null })),
            ("vfx_scan", json!({ "path": HAT })),
            ("vfx_apply", json!({ "paths": [HAT], "recolor": green() })),
            ("vfx_hide", json!({ "paths": [HAT] })),
        ] {
            assert_eq!(error(shut.call(cmd, args)), "no VPK open", "{cmd}");
        }
    }
}
