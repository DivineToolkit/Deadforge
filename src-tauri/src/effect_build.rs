//! Building an effect: one that begins empty, and putting any effect in the place of one that an ability plays.

use std::collections::BTreeSet;

use dl_effect::driving;
use dl_effect_edit::{draws, stand_in, End, Op, StandIn, WholeFile};
use s2_kv3::Value;
use s2_particle::ParticleFile;
use serde::Serialize;
use tauri::State;

use super::effect_copy::{folder, free_path, is_made, made_of, plain, step, Copied, Made, With, BY_ABILITY, DATA_GOES_TOO, MADE};
use super::effect_edit::{moment, put_all, refuse, Moment, No, Put, OWN};
use super::particle_edit::{Look, Own, MEANWHILE};
use super::{ability_data, change, effect, held, view_of, AppState};

const NOT_MADE: &str = "No effect was made.";
const NOT_PUT: &str = "The effect was not put there.";
const NOT_DELETED: &str = "The effect was not deleted.";

/// Makes an effect of the mod that draws nothing yet.
#[tauri::command(async)]
pub fn effect_new(name: String, state: State<AppState>) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    let not = |why: String| refuse(NOT_MADE, &why, None);
    let (of, layers, edits) = state.now().map_err(|_| not("Open a mod first.".into()))?;
    let empty = ParticleFile::new().and_then(|f| f.write()).map_err(|e| not(format!("{e}.")))?;
    let view = view_of(layers, &edits);
    let folder = folder(&state, &view);
    let path = free_path(&super::effect_edit::Now::new(view, edits), &[], &folder, MADE, &name);
    let made = Own::none(empty.into()).alone();
    let put = change(&state, of, |e| {
        e.vfx_edits.insert(path.clone(), made);
        Ok(())
    });
    put.map_err(not)?;
    Ok(Made { path, notes: Vec::new() })
}

/// Deletes an effect that a creator began from nothing, with the copies only that one starts.
#[tauri::command(async)]
pub fn effect_delete(path: String, drop: Option<bool>, state: State<AppState>) -> Result<(), No> {
    let _open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    if !is_made(&path) || now.files.view().layers().contains(&path) {
        return Err(refuse(NOT_DELETED, "Only one you made here can be deleted.", None).into());
    }
    put_all(&state, &now, NOT_DELETED, vec![Put::instead(&path, &now, None)], drop)
}

/// A place of an ability where only that one would play another effect.
#[derive(Serialize)]
pub struct Place {
    field: String,
    class: String,
}

/// One way an ability plays an effect.
#[derive(Serialize)]
pub struct Slot {
    path: String,
    #[serde(rename = "use")]
    by: driving::Use,
    /// Code names of other abilities that play the same file.
    others: Vec<String>,
    /// What else in the game's scripts names it: modifiers, creatures and such, by code name.
    elsewhere: Vec<String>,
    /// Where the ability data can name another file for this ability alone.
    alone: Vec<Place>,
    /// What was put there in this mod, by name.
    now: Option<String>,
    /// Neither the game nor the mod has the file.
    missing: bool,
}

/// The effects that the data of `ability` names, and how it plays each.
#[tauri::command(async)]
pub fn effect_slots(ability: String, state: State<AppState>) -> Result<Vec<Slot>, String> {
    let (layers, edits) = effect::layers(&state)?;
    let scripts = effect::scripts(&state)?;
    let abilities = scripts.first().and_then(Value::as_object).unwrap_or_default();
    let (_, data) = abilities.iter().find(|(k, _)| *k == ability).ok_or_else(|| format!("The game has no ability {ability}."))?;
    let alone = Value::Object(vec![(ability.clone(), data.clone())]);
    let starts = ability_data::started(&alone);
    let view = view_of(layers, &edits);
    let paths = driving::named([data]);
    let rest: Vec<(&String, BTreeSet<String>)> =
        scripts.iter().skip(1).flat_map(|s| s.as_object().unwrap_or_default()).map(|(k, v)| (k, driving::named([v]))).collect();
    let mut out = Vec::new();
    for path in paths {
        let elsewhere: Vec<String> = rest.iter().filter(|(_, all)| all.contains(&path)).map(|(k, _)| (*k).clone()).collect();
        let others: Vec<String> = abilities.iter().filter(|(k, v)| *k != ability && driving::named([v]).contains(&path)).map(|(k, _)| k.clone()).collect();
        let own = edits.vfx_edits.get(&path).and_then(|e| e.own.as_ref());
        for by in driving::uses([&alone], &path) {
            let here = starts.iter().filter(|s| s.file == path && s.idle.is_none() && s.field.rsplit('/').next() == Some(by.field.as_str()));
            out.push(Slot {
                others: others.clone(),
                elsewhere: elsewhere.clone(),
                alone: here.map(|s| Place { field: s.field.clone(), class: s.class.clone() }).collect(),
                now: own.and_then(|o| o.changes.replaced_by()).map(str::to_owned),
                missing: !view.contains(&path),
                path: path.clone(),
                by,
            });
        }
    }
    Ok(out)
}

/// The effect at `path` as the game has it, whatever stands there in this mod now.
fn before(now: &Moment, path: &str) -> [Copied; 1] {
    [Copied { path: path.to_owned(), bytes: now.under.bytes.clone() }]
}

/// How the effect `from` does in the place of `to`. `sets`: control points that the ability's code writes there.
#[tauri::command(async)]
pub fn effect_put_check(from: String, to: String, sets: Vec<i64>, state: State<AppState>) -> Result<StandIn, No> {
    source(&state, &from)?;
    let now = moment(&state, &to)?;
    Ok(stand_in(&from, &to, &sets, &With(&now.files, &before(&now, &to)))?)
}

/// The colours of an effect go where it goes; one that is hidden is put to be seen.
fn look_of(from: &Moment) -> Look {
    Look { hidden: false, ..from.look() }
}

/// The effect to put somewhere, which has to show something there.
fn source(state: &AppState, path: &str) -> Result<Moment, No> {
    let from = moment(state, path)?;
    let hidden = |p: &str| p != path && from.files.edits().vfx_edits.get(p).is_some_and(|e| e.look.hidden);
    if !draws(path, &from.files, hidden) {
        return Err(refuse(NOT_PUT, "Nothing in it draws, so the ability would show nothing. Add an emitter or switch one on first.", None).into());
    }
    Ok(from)
}

/// Puts the effect `from` over all there is, and then the end it gets.
fn ops_of(from: &str, ours: &Moment, end: Option<End>) -> Result<Vec<Op>, No> {
    let mut ops = vec![Op::Replace { name: plain(from), file: WholeFile(ours.own().bytes) }];
    if let Some(end) = end {
        ops.push(end.op().map_err(|e| refuse(NOT_PUT, "It cannot be given an end.", Some(e)))?);
    }
    Ok(ops)
}

/// Puts the effect `from` in the place of the file `to`, for everything that plays that one. `drop`: also when changes made
/// there are lost.
#[tauri::command(async)]
pub fn effect_put(from: String, to: String, end: Option<End>, drop: Option<bool>, state: State<AppState>) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    if from == to {
        return Err(refuse(NOT_PUT, "It is this effect itself.", None).into());
    }
    if to.starts_with(OWN) {
        return Err(refuse(NOT_PUT, "That place already has a file of your mod's own.", None).into());
    }
    let (ours, now) = (source(&state, &from)?, moment(&state, &to)?);
    let ops = ops_of(&from, &ours, end)?;
    let (own, _) = step(&to, Own::none(now.under.bytes.clone()), "put another effect here", ops, &now.files, NOT_PUT)?;
    let made = made_of(own, look_of(&ours), NOT_PUT)?;
    put_all(&state, &now, NOT_PUT, vec![Put::instead(&to, &now, Some(made))], drop)?;
    Ok(Made { path: to, notes: Vec::new() })
}

/// Lets only `ability` play the effect `from`, where its data names one in `fields`: the same one in all of them.
#[tauri::command(async)]
pub fn effect_put_alone(from: String, ability: String, fields: Vec<String>, end: Option<End>, state: State<AppState>) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    let not = |why: String| refuse(NOT_PUT, &why, None);
    let ours = source(&state, &from)?;
    let layers = ours.files.view().layers().clone();
    let first = fields.first().ok_or_else(|| not("No place was chosen.".into()))?;
    let old = ability_data::current(ours.files.view(), &ability, first).map_err(not)?;
    if old == from {
        return Err(refuse(NOT_PUT, "The ability plays it there already.", None).into());
    }
    let now = moment(&state, &old)?;
    let ops = ops_of(&from, &ours, end)?;
    let (own, _) = step(&old, Own::none(now.under.bytes.clone()), "put another effect here", ops, &now.files, NOT_PUT)?;
    let made = made_of(Own::none(own.bytes), look_of(&ours), NOT_PUT)?;
    let folder = format!("{}/{BY_ABILITY}", folder(&state, now.files.view()));
    let new = free_path(&now.files, &[], &folder, &ability, &old);
    let put = change(&state, ours.of, |e| {
        if e.vfx_edits.contains_key(&new) || e.vfx_edits.get(&from).map(|x| &x.bytes) != ours.edit.as_ref().map(|x| &x.bytes) {
            return Err(MEANWHILE.into());
        }
        e.vfx_edits.insert(new.clone(), made);
        let mut notes = Vec::new();
        for field in &fields {
            notes.extend(ability_data::put_and_tidy(e, &layers, &ability, field, Some(&new))?);
        }
        Ok(notes)
    });
    let mut notes = put.map_err(not)?;
    notes.push(DATA_GOES_TOO.into());
    Ok(Made { path: new, notes })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{json, Value};
    use tauri::ipc::InvokeBody;

    use crate::ability_data::tests::data;
    use crate::command_golden::harness::{invoke, Harness, Reply};
    use crate::creator_tests::{edit, effect, open, paths, Files};

    const HAT: &str = "particles/hat.vpcf_c";
    const SPARK: &str = "particles/spark.vpcf_c";
    const FIELD: &str = "m_previewParticle";

    fn drawn(color: [i64; 3]) -> Vec<u8> {
        let mut f = s2_particle::ParticleFile::read(&effect(color)).unwrap();
        f.upgrade().unwrap();
        f.insert_function(s2_particle::List::Renderers, 0, "C_OP_RenderSprites").unwrap();
        f.write().unwrap()
    }

    #[test]
    fn a_point_that_code_writes_has_three_numbers_known_or_not() {
        let set = |at: Value| {
            let sets = json!([{ "point": 1, "at": at, "on": null, "what": "the radius", "sure": true, "over": true }]);
            let by = json!({ "by": "ice", "field": FIELD, "kind": "cast", "ends": "alone", "configuration": null, "sets": sets, "whole": false });
            serde_json::from_value::<super::driving::Use>(by).map(|u| serde_json::to_value(u.sets[0].at).unwrap())
        };
        assert_eq!(set(json!([276.0, null, null])).unwrap(), json!([276.0, null, null]));
        assert!(set(json!([276.0])).is_err() && set(json!([1.0, 2.0, 3.0, 4.0])).is_err());
    }

    /// `ice` and `fire` both play the hat, `ice` a spark too.
    fn start() -> (Files, Harness, std::path::PathBuf) {
        let f = Files::new();
        let (hat, spark) = (HAT.trim_end_matches("_c"), SPARK.trim_end_matches("_c"));
        let abilities = data(&[("ice", &[(FIELD, hat), ("m_strHitParticle", spark)]), ("fire", &[(FIELD, hat)])]);
        let modifiers = crate::ability_data::path().replace("abilities", "modifiers");
        let game = [
            (HAT, drawn([90, 0, 0])),
            (SPARK, drawn([2, 0, 0])),
            (crate::ability_data::path(), abilities),
            (modifiers.as_str(), data(&[("modifier_sprint", &[("m_effect", spark)])])),
        ];
        f.game(game.into_iter().map(|(p, b)| (p.to_owned(), b)).collect());
        let (h, own) = (Harness::new(), f.a_mod("one-hat_dir.vpk"));
        open(&h, &f, &own);
        (f, h, own)
    }

    fn made(r: &Reply) -> String {
        r.ok()["path"].as_str().unwrap().to_owned()
    }

    fn edited(h: &Harness) -> Vec<String> {
        h.state().edits().vfx_edits.keys().cloned().collect()
    }

    fn doc(h: &Harness, path: &str) -> Value {
        h.call("effect_edit_open", json!({ "path": path })).ok().clone()
    }

    fn slots(h: &Harness, ability: &str) -> Vec<Value> {
        h.call("effect_slots", json!({ "ability": ability })).ok().as_array().unwrap().clone()
    }

    fn said(r: Reply) -> String {
        let Reply::Err(e) = r else { panic!("it was taken") };
        e["said"].as_str().unwrap().to_owned()
    }

    /// A new effect that starts a copy of the spark.
    fn glow(h: &Harness) -> (String, String) {
        let glow = made(&edit(h, "effect_new", json!({ "name": "My Glow!" })));
        let spark = made(&edit(h, "effect_edit_borrow", json!({ "path": glow, "from": SPARK })));
        (glow, spark)
    }

    #[test]
    fn the_delete_question_names_a_copy_nothing_was_changed_in() {
        let (_f, h, _) = start();
        let (glow, spark) = glow(&h);
        let most = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 7 } }]);
        edit(&h, "effect_edit_apply", json!({ "path": glow, "label": "x", "ops": most })).ok();
        let Reply::Err(no) = edit(&h, "effect_delete", json!({ "path": glow })) else { panic!("it was deleted") };
        let untouched = json!({ "path": spark, "changes": 0, "look": false });
        assert!(no["drops"].as_array().unwrap().contains(&untouched), "{no}");
    }

    #[test]
    fn a_new_effect_stays_until_it_is_deleted_and_no_pack_holds_it() {
        let (f, h, file) = start();
        let (glow, spark) = glow(&h);
        assert!(glow.starts_with("particles/deadforge/one_hat_") && glow.ends_with("/made/my_glow_.vpcf_c"), "{glow}");
        assert!(made(&edit(&h, "effect_new", json!({ "name": "my glow " }))).ends_with("/made/my_glow__2.vpcf_c"));
        h.call("undo", json!({})).ok();
        assert_eq!(edited(&h).len(), 2);
        // Another edit does not take it away, and a save keeps it.
        edit(&h, "vfx_hide", json!({ "paths": [HAT] })).ok();
        h.call("edits_save", json!({ "replace": true })).ok();
        let h = Harness::new();
        open(&h, &f, &file);
        h.call("edits_load", json!({})).ok();
        assert_eq!(edited(&h).len(), 3);
        assert_eq!(doc(&h, &glow)["children"][0]["name"], spark.trim_end_matches("_c"));
        let out = f.0.join("out_dir.vpk");
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": true })).ok().clone();
        assert_eq!((&r["left_out"], paths(&out)), (&json!(2), vec![HAT.to_owned()]));

        assert_eq!(said(edit(&h, "effect_delete", json!({ "path": HAT }))), "The effect was not deleted. Only one you made here can be deleted.");
        edit(&h, "effect_delete", json!({ "path": glow, "drop": true })).ok();
        assert_eq!(edited(&h), [HAT]);
        for gone in [&glow, &spark] {
            let Reply::Err(e) = h.call("effect_tree", json!({ "path": gone })) else { panic!("it opened") };
            assert_eq!(e, json!(format!("Neither the game nor your mod has {gone}.")));
        }
        h.call("undo", json!({})).ok();
        assert_eq!(edited(&h).len(), 3);
    }

    #[test]
    fn effects_are_looked_at_inside_what_starts_them() {
        let (_f, h, _) = start();
        let (glow, spark) = glow(&h);
        let one = |path: &str, homes: &[&str]| json!({ "path": path, "homes": homes });
        let all = [one(&spark, &[HAT, &glow]), one(&spark, &[]), one("particles/nowhere.vpcf_c", &[]), one(HAT, &[])];
        let said = h.call("effect_look_at", json!({ "all": all })).ok().clone();
        assert_eq!((&said[0]["part"], &said[1]["part"], &said[2]), (&json!([0]), &json!([]), &Value::Null));
        assert_eq!((said[0]["members"].as_array().unwrap().len(), said[3]["exact"].is_boolean()), (2, true));
    }

    #[test]
    fn an_edit_never_waits_for_grading() {
        let (_f, h, _) = start();
        let all: Vec<_> = (0..4000).map(|_| json!({ "path": HAT, "homes": [] })).collect();
        let (told, over) = std::sync::mpsc::channel();
        // One for each thread that answers the page, and one more.
        let looks = std::thread::available_parallelism().map_or(1, |n| n.get()) + 1;
        let state = h.state();
        std::thread::scope(|s| {
            // None of these can stop: each waits for the scripts.
            let scripts = crate::held(&state.effect.scripts);
            for _ in 0..looks {
                let window = h.window();
                s.spawn(move || drop(invoke(&window, "effect_look_at", InvokeBody::Json(json!({ "all": [{ "path": HAT, "homes": [] }] })), &[])));
            }
            let is_free = (0..400).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                state.effect.looks.load(std::sync::atomic::Ordering::Relaxed) as usize == looks
            });
            drop(scripts);
            assert!(is_free, "the threads that answer the page wait for the grading");
        });
        std::thread::scope(|s| {
            for n in 0..looks {
                let (window, all, told) = (h.window(), &all, told.clone());
                s.spawn(move || {
                    let said = invoke(&window, "effect_look_at", InvokeBody::Json(json!({ "all": all })), &[]);
                    told.send((n, said.is_ok())).unwrap();
                });
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let most = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 24 } }]);
            edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "most", "ops": most })).ok();
            h.call("edits_save", json!({ "replace": true })).ok();
            let ended: Vec<_> = over.try_iter().collect();
            h.call("effect_look_at", json!({ "all": [] })).ok();
            assert!(ended.iter().all(|(_, whole)| !whole), "the edit waited until one was whole: {ended:?}");
        });
        drop(told);
        assert!(over.iter().all(|(_, whole)| !whole), "each stops when the next is asked for");
    }

    #[test]
    fn an_ability_says_what_it_plays() {
        let (_f, h, _) = start();
        let all = slots(&h, "ice");
        assert_eq!((&all[0]["elsewhere"], &all[1]["elsewhere"]), (&json!([]), &json!(["modifier_sprint"])));
        let of = |s: &Value| (s["path"].clone(), s["use"]["field"].clone(), s["others"].clone(), s["alone"].as_array().unwrap().len(), s["now"].clone());
        let hat = (json!(HAT), json!(FIELD), json!(["fire"]), 1, Value::Null);
        assert_eq!(all.iter().map(of).collect::<Vec<_>>(), [hat, (json!(SPARK), json!("m_strHitParticle"), json!([]), 0, Value::Null)]);
        assert!(matches!(h.call("effect_slots", json!({ "ability": "nobody" })), Reply::Err(_)));
    }

    #[test]
    fn an_effect_takes_the_place_of_another_and_gives_it_back() {
        let (f, h, _) = start();
        let empty = made(&edit(&h, "effect_new", json!({ "name": "empty" })));
        assert!(said(edit(&h, "effect_put", json!({ "from": empty, "to": HAT }))).starts_with("The effect was not put there. Nothing in it draws"));
        let (glow, spark) = glow(&h);
        let check = h.call("effect_put_check", json!({ "from": glow, "to": HAT, "sets": [] })).ok().clone();
        assert_eq!(check, json!({ "points": [], "lasts": "alike", "end": null }));
        assert_eq!(made(&edit(&h, "effect_put", json!({ "from": glow, "to": HAT }))), HAT);
        let now = doc(&h, HAT);
        assert_eq!((&now["children"][0]["name"], &now["changes"][0]["name"]), (&json!(spark.trim_end_matches("_c")), &json!("my_glow_")));
        assert_eq!(slots(&h, "ice")[0]["now"], "my_glow_");
        // Only what the ability plays goes into the pack.
        let out = f.0.join("out_dir.vpk");
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": true })).ok();
        assert_eq!(BTreeSet::from_iter(paths(&out)), [spark.clone(), HAT.to_owned()].into());
        // Another one in the same place starts from the game's file again.
        edit(&h, "effect_put", json!({ "from": SPARK, "to": HAT })).ok();
        assert_eq!(doc(&h, HAT)["changes"].as_array().unwrap().len(), 1);
        edit(&h, "effect_edit_revert", json!({ "path": HAT })).ok();
        assert_eq!((slots(&h, "ice")[0]["now"].clone(), edited(&h).contains(&spark)), (Value::Null, true));
        assert!(said(edit(&h, "effect_put", json!({ "from": HAT, "to": HAT }))).contains("this effect itself"));
        assert!(said(edit(&h, "effect_put", json!({ "from": HAT, "to": glow }))).contains("file of your mod's own"));
    }

    #[test]
    fn what_a_creator_changed_there_goes_only_when_they_say_so() {
        let (_f, h, _) = start();
        let (glow, _) = glow(&h);
        let put = |from: &str, drop: Value| edit(&h, "effect_put", json!({ "from": from, "to": HAT, "drop": drop }));
        let most = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 24 } }]);
        let change = || edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "most", "ops": most })).ok().clone();
        let drops = |r: Reply| {
            let Reply::Err(e) = r else { panic!("it was taken") };
            e["drops"].clone()
        };
        change();
        let before = edited(&h);
        let one = json!([{ "path": HAT, "changes": 1, "look": false, "here": true }]);
        assert_eq!(drops(put(&glow, Value::Null)), one);
        assert_eq!((edited(&h), doc(&h, HAT)["changes"].as_array().unwrap().len()), (before, 1));
        put(&glow, json!(true)).ok();
        // What was put there is no change of theirs, but what they did to it since is.
        put(SPARK, Value::Null).ok();
        change();
        assert_eq!(drops(put(&glow, Value::Null)), one);
        edit(&h, "effect_edit_revert", json!({ "path": HAT })).ok();
        let recolor = json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false });
        edit(&h, "vfx_apply", json!({ "paths": [HAT], "recolor": recolor })).ok();
        assert_eq!(drops(put(&glow, Value::Null)), json!([{ "path": HAT, "changes": 0, "look": true, "here": true }]));
    }

    #[test]
    fn an_effect_that_shows_nothing_is_not_put() {
        let (_f, h, _) = start();
        let (glow, spark) = glow(&h);
        let name = doc(&h, &glow)["children"][0]["name"].clone();
        let child = json!({ "on": "child", "index": 0, "name": name });
        let refused = || {
            let calls = [
                edit(&h, "effect_put", json!({ "from": glow, "to": HAT })),
                edit(&h, "effect_put_alone", json!({ "from": glow, "ability": "ice", "fields": [FIELD] })),
                h.call("effect_put_check", json!({ "from": glow, "to": HAT, "sets": [] })),
            ];
            calls.into_iter().all(|r| said(r).contains("Nothing in it draws"))
        };
        for op in [json!({ "op": "turn", "target": child, "enabled": false }), json!({ "op": "remove", "target": child })] {
            edit(&h, "effect_edit_apply", json!({ "path": glow, "label": "x", "ops": [op], "drop": true })).ok();
            assert!(refused(), "{op}");
            h.call("undo", json!({})).ok();
        }
        edit(&h, "vfx_hide", json!({ "paths": [spark] })).ok();
        assert!(refused(), "hidden");
        h.call("undo", json!({})).ok();
        edit(&h, "effect_put", json!({ "from": glow, "to": HAT })).ok();
    }

    #[test]
    fn an_effect_gets_an_end_where_it_is_put() {
        let (_f, h, _) = start();
        let end = json!({ "seconds": 0.8, "way": "fade" });
        edit(&h, "effect_put", json!({ "from": SPARK, "to": HAT, "end": end })).ok();
        let now = doc(&h, HAT);
        assert_eq!((now["changes"].as_array().unwrap().len(), &now["changes"][1]["part_class"]), (2, &json!("C_OP_StopAfterCPDuration")));
        // It came with the effect, so nothing is asked.
        edit(&h, "effect_put", json!({ "from": SPARK, "to": HAT })).ok();
        let path = made(&edit(&h, "effect_put_alone", json!({ "from": SPARK, "ability": "ice", "fields": [FIELD], "end": end })));
        assert!(doc(&h, &path)["lists"].to_string().contains("C_OP_StopAfterCPDuration"));
    }

    #[test]
    fn an_effect_goes_to_one_ability_alone() {
        let (_f, h, _) = start();
        let (glow, spark) = glow(&h);
        let put = edit(&h, "effect_put_alone", json!({ "from": glow, "ability": "ice", "fields": [FIELD] })).ok().clone();
        let path = put["path"].as_str().unwrap();
        assert!(path.ends_with("/by_ability/ice/hat.vpcf_c"), "{path}");
        assert!(put["notes"][0].as_str().unwrap().contains("whole ability data"));
        assert_eq!(doc(&h, path)["children"][0]["name"], spark.trim_end_matches("_c"));
        assert_eq!((slots(&h, "ice").iter().any(|s| s["path"] == path), &slots(&h, "fire")[0]["path"]), (true, &json!(HAT)));
        // Another one there: the first copy goes.
        let second = made(&edit(&h, "effect_put_alone", json!({ "from": SPARK, "ability": "ice", "fields": [FIELD] })));
        assert!(second != path && !edited(&h).contains(&path.to_owned()) && edited(&h).contains(&glow));
        edit(&h, "ability_effect_set", json!({ "ability": "ice", "field": FIELD })).ok();
        assert_eq!(edited(&h).len(), 2);
        assert!(said(edit(&h, "effect_put_alone", json!({ "from": glow, "ability": "ice", "fields": ["m_strHitParticle"] }))).contains("server"));
    }
}
