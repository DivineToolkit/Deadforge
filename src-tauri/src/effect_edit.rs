//! Editing one effect file. `dl-effect-edit` makes the changes; the file they give is one of the mod's particle edits, so
//! it is previewed, undone, saved and packed like every other. The recolor page's work lies on top of it.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use dl_effect_edit::{At, Doc, FieldView, Files, NeedView, Op, ProblemView, Refusal, Session, Starts};
use s2_vpk::VpkArchive;
use serde::Serialize;
use tauri::State;

use super::particle_edit::{Look, Own, VfxEdit, MEANWHILE};
use super::{change, held, view_of, AppState, Blob, Kind, View};

/// Where the app puts effect files of its own: only effects of the mod name those, no code of the game.
const OWN: &str = "particles/deadforge/";

const NOT_CHANGED: &str = "The effect was not changed.";

/// The effects of the open mod that were edited since it was opened, by path.
#[derive(Default)]
pub struct Editing(Mutex<HashMap<String, Open>>);

struct Open {
    /// The number of its mod.
    of: u64,
    session: Session,
}

/// The files as they are now, over the engine's own.
struct Now {
    view: View,
    core: OnceCell<Option<VpkArchive>>,
}

impl Now {
    fn core(&self) -> Option<&VpkArchive> {
        let open = || {
            let layers = self.view.layers();
            let game = layers.base().or_else(|| layers.opened_game().then(|| layers.top()))?;
            VpkArchive::open(game.dir_path().parent()?.parent()?.join("core").join("pak01_dir.vpk")).ok()
        };
        self.core.get_or_init(open).as_ref()
    }
}

impl Files for Now {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if self.view.contains(path) {
            return self.view.current(path).ok().map(Vec::from);
        }
        let core = self.core()?;
        core.read(core.get(path)?).ok()
    }

    fn has(&self, path: &str) -> bool {
        self.view.contains(path) || self.core().is_some_and(|c| c.get(path).is_some())
    }
}

/// What a command works on, of one moment.
struct Moment {
    of: u64,
    files: Now,
    below: Blob,
    /// The particle edit there is.
    edit: Option<VfxEdit>,
}

impl Moment {
    /// The file editing starts from. One from a save that does not say how it was made is taken as it is.
    fn start(&self) -> &Blob {
        match &self.edit {
            Some(VfxEdit { own: Some(o), .. }) => &o.start,
            Some(e) if e.look.is_none() => &e.bytes,
            _ => &self.below,
        }
    }

    /// The file the editor works on now, without the recolor.
    fn at(&self) -> &Blob {
        self.edit.as_ref().and_then(|e| e.own.as_ref()).map_or_else(|| self.start(), |o| &o.bytes)
    }

    fn look(&self) -> Look {
        self.edit.as_ref().map(|e| e.look.clone()).unwrap_or_default()
    }
}

fn refuse(lead: &str, why: &str, detail: Option<String>) -> Refusal {
    Refusal { said: format!("{lead} {why}"), detail, reopen: false }
}

fn moment(state: &AppState, path: &str) -> Result<Moment, Refusal> {
    let not = |why: &str, detail: Option<String>| refuse("This effect cannot be edited.", why, detail);
    let (of, layers, edits) = state.now().map_err(|e| not("Open a mod first.", Some(e)))?;
    if !path.ends_with(".vpcf_c") {
        return Err(not("It is no effect file.", Some(path.to_owned())));
    }
    let edit = edits.vfx_edits.get(path);
    let view = view_of(layers, &edits);
    // A file only the mod's edits made has nothing below.
    let below = match (view.below(Kind::Particle, path), edit) {
        (Ok(b), _) => b,
        (Err(_), Some(e)) => e.bytes.clone(),
        (Err(e), None) => return Err(not("Neither the game nor your mod has it.", Some(e.to_string()))),
    };
    Ok(Moment { of, below, edit: edit.cloned(), files: Now { view, core: OnceCell::new() } })
}

/// The session of `path` at the file there is now: another when an undo or a loaded save led to one it does not know.
fn session<'a>(open: &'a mut HashMap<String, Open>, path: &str, now: &Moment) -> Result<&'a mut Open, Refusal> {
    open.retain(|_, o| o.of == now.of);
    let known = match open.get_mut(path).filter(|o| o.session.start() == now.start()) {
        Some(o) => o.session.follow(now.at())?,
        None => false,
    };
    if !known {
        let starts = if path.starts_with(OWN) { Starts::AsChild } else { Starts::ByGame };
        let session = match now.edit.as_ref().and_then(|e| e.own.as_ref()) {
            Some(o) => Session::resume(path, o.start.clone(), o.bytes.clone(), starts, &o.changes)?,
            None => Session::open(path, now.start().clone(), starts)?,
        };
        open.insert(path.to_owned(), Open { of: now.of, session });
    }
    open.get_mut(path).ok_or_else(|| refuse(NOT_CHANGED, "Open it again.", None))
}

#[derive(Serialize)]
pub struct Edited {
    #[serde(flatten)]
    doc: Doc,
    /// The file editing starts from is not the one the mod or the game has now.
    other_start: bool,
    /// The recolor page changed its colours; that lies on top.
    recolored: bool,
    /// It draws nothing in the game.
    hidden: bool,
    problems: Vec<ProblemView>,
    needs: Vec<NeedView>,
}

impl Edited {
    fn of(o: &Open, now: &Moment) -> Edited {
        let (problems, needs) = o.session.judge(&now.files);
        let look = now.look();
        let recolored = look.recolor.is_some() || look.heat.is_some();
        Edited { doc: o.session.doc(), other_start: *o.session.start() != now.below, recolored, hidden: look.hidden, problems, needs }
    }
}

/// The effect file as the editor shows it, with what was changed.
#[tauri::command(async)]
pub fn effect_edit_open(path: String, state: State<AppState>) -> Result<Edited, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now).map(|o| Edited::of(o, &now))
}

/// Every setting of a part, a child, the emitter itself or an object within them.
#[tauri::command(async)]
pub fn effect_edit_fields(path: String, at: At, state: State<AppState>) -> Result<Vec<FieldView>, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now)?.session.fields(&at)
}

#[derive(Serialize)]
pub struct Applied {
    effect: Edited,
    /// False when everything already was as asked.
    changed: bool,
    /// What the creator should know about the change.
    notes: Vec<String>,
}

/// Makes one step of changes, all or none.
#[tauri::command(async)]
pub fn effect_edit_apply(path: String, label: String, ops: Vec<Op>, state: State<AppState>) -> Result<Applied, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    let o = session(&mut open, &path, &now)?;
    let plan = o.session.plan(&label, ops, &now.files)?;
    let (changed, notes) = (plan.is_change(), plan.notes().to_vec());
    if changed {
        let own = Own { start: now.start().clone(), bytes: plan.bytes().clone(), changes: Arc::new(plan.saved()) };
        let own = Some(own).filter(|o| !(plan.is_back() && o.start == now.below));
        keep(&state, &path, &now, own)?;
    }
    o.session.commit(plan);
    Ok(Applied { effect: Edited::of(o, &now), changed, notes })
}

/// Writes the effect with the editor's changes `own` under the look it has.
fn keep(state: &AppState, path: &str, now: &Moment, own: Option<Own>) -> Result<(), Refusal> {
    let made = VfxEdit::make(&now.below, own, now.look());
    let made = made.map_err(|e| refuse(NOT_CHANGED, "Its recolor cannot be put on the change. Undo the recolor first.", Some(e)))?;
    let put = change(state, now.of, |e| {
        if e.vfx_edits.get(path).map(|x| &x.bytes) != now.edit.as_ref().map(|x| &x.bytes) {
            return Err(MEANWHILE.into());
        }
        match made {
            Some(m) => e.vfx_edits.insert(path.to_owned(), m),
            None => e.vfx_edits.remove(path),
        };
        Ok(())
    });
    put.map_err(|why| refuse(NOT_CHANGED, &why, None))
}

/// Takes back everything the editor changed in an effect. Its recolor stays.
#[tauri::command(async)]
pub fn effect_edit_revert(path: String, state: State<AppState>) -> Result<(), Refusal> {
    let _open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    // One without a list goes back to the file below too.
    if now.edit.as_ref().is_some_and(|e| e.own.is_some() || e.look.is_none()) {
        keep(&state, &path, &now, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, open, Files};
    use crate::{held, VfxEdit};

    const PATH: &str = "particles/hat.vpcf_c";

    fn start() -> (Files, Harness, std::path::PathBuf) {
        let f = Files::new();
        f.game(vec![(PATH.into(), effect([200, 40, 0])), ("particles/other.vpcf_c".into(), effect([1, 2, 3]))]);
        let (h, own) = (Harness::new(), f.a_mod("one_dir.vpk"));
        open(&h, &f, &own);
        (f, h, own)
    }

    fn most(value: i64) -> Value {
        json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": value } }])
    }

    fn apply(h: &Harness, ops: Value) -> Reply {
        edit(h, "effect_edit_apply", json!({ "path": PATH, "label": "most", "ops": ops }))
    }

    fn opened(h: &Harness) -> Value {
        h.call("effect_edit_open", json!({ "path": PATH })).ok().clone()
    }

    /// What the file holds as it would be packed.
    fn in_file(h: &Harness) -> Option<i64> {
        let v = crate::view(&h.state()).unwrap().current(PATH).unwrap();
        s2_particle::ParticleFile::read(&v).unwrap().system().get("m_nMaxParticles").and_then(|n| n.as_i64())
    }

    fn count(h: &Harness) -> usize {
        opened(h)["changes"].as_array().unwrap().len()
    }

    #[test]
    fn a_step_is_a_particle_edit_and_the_apps_undo_takes_it_back() {
        let (_f, h, _) = start();
        assert_eq!((in_file(&h), count(&h)), (None, 0));
        let r = apply(&h, most(24)).ok().clone();
        assert_eq!((&r["changed"], &r["notes"], &r["effect"]["other_start"]), (&json!(true), &json!([]), &json!(false)));
        apply(&h, most(25)).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(25), 1));
        assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 1);
        h.call("undo", json!({})).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(24), 1));
        h.call("undo", json!({})).ok();
        assert_eq!((in_file(&h), count(&h), h.state().edits().vfx_edits.len()), (None, 0, 0));
        h.call("redo", json!({})).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(24), 1));
        edit(&h, "vfx_revert", json!({ "paths": [PATH] })).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(24), 1), "that is for recolors");
        edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
        assert_eq!((in_file(&h), count(&h), h.state().edits().vfx_edits.len()), (None, 0, 0));
        // Going back by hand leaves nothing either.
        apply(&h, most(24)).ok();
        apply(&h, json!([{ "op": "reset", "at": { "on": "system", "path": ["m_nMaxParticles"] } }])).ok();
        assert_eq!((count(&h), h.state().edits().vfx_edits.len()), (0, 0));
    }

    #[test]
    fn a_refused_step_leaves_the_mod_as_it_was() {
        let (_f, h, _) = start();
        apply(&h, most(24)).ok();
        let before = h.state().edits();
        let both = json!([most(9)[0], { "op": "add_child", "index": 0, "name": "particles/gone.vpcf" }]);
        let Reply::Err(e) = apply(&h, both) else { panic!("it was taken") };
        assert_eq!(e["said"], "Nothing was changed. The effect would need “particles/gone.vpcf”, and neither the game nor your mod has it.");
        assert_eq!(e["reopen"], false);
        assert!(h.state().edits().same_as(&before));
        let Reply::Err(e) = apply(&h, json!([{ "op": "renumber", "points": [[0, 5]] }])) else { panic!("it was taken") };
        assert!(e["said"].as_str().unwrap().starts_with("The control points kept their numbers."), "{e}");
        assert!(h.state().edits().same_as(&before));
        apply(&h, json!([{ "op": "add_child", "index": 0, "name": "particles/other.vpcf" }])).ok();
        assert_eq!(opened(&h)["children"][0]["name"], "particles/other.vpcf");
    }

    #[test]
    fn a_saved_and_loaded_edit_goes_on_from_its_file() {
        let (f, h, own) = start();
        apply(&h, most(24)).ok();
        let radius = json!({ "op": "set", "at": { "on": "system", "path": ["m_flConstantRadius"] }, "value": { "kind": "float", "value": 0.1 } });
        apply(&h, json!([radius, { "op": "add_child", "index": 0, "name": "particles/other.vpcf" }])).ok();
        let list = opened(&h)["changes"].clone();
        assert_eq!(list.as_array().unwrap().len(), 3);
        h.call("edits_save", json!({ "replace": true })).ok();
        let saved = h.state().edits().vfx_edits[PATH].bytes.clone();
        // The same next step without a restart.
        apply(&h, most(30)).ok();
        let unbroken = opened(&h)["changes"].clone();
        let h = Harness::new();
        open(&h, &f, &own);
        h.call("edits_load", json!({})).ok();
        assert_eq!(h.state().edits().vfx_edits[PATH].bytes, saved);
        let doc = opened(&h);
        assert_eq!((&doc["other_start"], in_file(&h), &doc["changes"]), (&json!(false), Some(24), &list));
        let fields = h.call("effect_edit_fields", json!({ "path": PATH, "at": { "on": "system", "path": [] } })).ok().clone();
        let most_now = fields.as_array().unwrap().iter().find(|f| f["field"] == "m_nMaxParticles").unwrap();
        assert_eq!((&most_now["state"], &most_now["value"]), (&json!("stored"), &json!({ "kind": "int", "value": 24 })));
        apply(&h, most(30)).ok();
        assert_eq!((in_file(&h), &opened(&h)["changes"]), (Some(30), &unbroken));
        // Packed as every other edit is.
        let out = f.0.join("out_dir.vpk");
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": false })).ok();
        let v = s2_vpk::VpkArchive::open(&out).unwrap();
        assert_eq!(v.read(v.get(PATH).unwrap()).unwrap(), h.state().edits().vfx_edits[PATH].bytes);
    }

    /// What a creator sees of the three: the number the editor set, the blue of the recolor, and whether it draws.
    fn seen(h: &Harness) -> (Option<i64>, Option<f64>, bool) {
        let v = crate::view(&h.state()).unwrap().current(PATH).unwrap();
        let v: Value = serde_json::from_str(&dl_vfx::preview_json(&v).unwrap()).unwrap();
        (in_file(h), v["m_ConstantColor"][2].as_f64(), v["m_Emitters"].as_array().is_some_and(|e| !e.is_empty()))
    }

    fn do_one(h: &Harness, what: &str) {
        let recolor = json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false });
        match what {
            "edit" => apply(h, most(24)).ok(),
            "recolor" => edit(h, "vfx_apply", json!({ "paths": [PATH], "recolor": recolor })).ok(),
            "hide" => edit(h, "vfx_hide", json!({ "paths": [PATH] })).ok(),
            _ => panic!("{what}"),
        };
    }

    #[test]
    fn the_editor_the_recolor_and_hiding_never_wipe_each_other() {
        let all = ["edit", "recolor", "hide"];
        let mut files = Vec::new();
        for a in 0..3 {
            for b in (0..3).filter(|b| *b != a) {
                let order = [all[a], all[b], all[3 - a - b]];
                let (f, h, own) = start();
                let mut done: Vec<&str> = Vec::new();
                for what in order {
                    do_one(&h, what);
                    done.push(what);
                    let has = |x: &str| done.contains(&x);
                    let want = (has("edit").then_some(24), Some(if has("recolor") { 200.0 } else { 0.0 }), !has("hide"));
                    assert_eq!(seen(&h), want, "{done:?}");
                }
                files.push(h.state().edits().vfx_edits[PATH].bytes.clone());
                let doc = opened(&h);
                assert_eq!((&doc["recolored"], &doc["hidden"], count(&h)), (&json!(true), &json!(true), 1), "{order:?}");
                // Again after a save and a restart, and each taken away alone.
                h.call("edits_save", json!({ "replace": true })).ok();
                let h = Harness::new();
                open(&h, &f, &own);
                h.call("edits_load", json!({})).ok();
                assert_eq!((seen(&h), count(&h)), ((Some(24), Some(200.0), false), 1), "{order:?}");
                edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
                assert_eq!((seen(&h), count(&h)), ((None, Some(200.0), false), 0), "{order:?}");
                apply(&h, most(25)).ok();
                edit(&h, "vfx_revert", json!({ "paths": null })).ok();
                assert_eq!((seen(&h), count(&h)), ((Some(25), Some(0.0), true), 1), "{order:?}");
                h.call("undo", json!({})).ok();
                assert_eq!((seen(&h), count(&h)), ((Some(25), Some(200.0), false), 1), "{order:?}");
            }
        }
        assert!(files.iter().all(|x| *x == files[0]), "the order leaves no trace");
    }

    #[test]
    fn a_save_that_does_not_say_how_an_effect_was_made_goes_on_from_its_file() {
        let (_f, h, _) = start();
        let bytes = effect([9, 9, 9]).into();
        held(&h.state().store).vfx_edits.insert(PATH.into(), VfxEdit { bytes, changed: 1, skipped: 0, look: Default::default(), own: None });
        assert_eq!((&opened(&h)["other_start"], count(&h)), (&json!(true), 0));
        apply(&h, most(24)).ok();
        assert_eq!(seen(&h), (Some(24), Some(9.0), true));
        edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
        assert_eq!((seen(&h).1, h.state().edits().vfx_edits.len()), (Some(0.0), 0));
    }

    #[test]
    fn a_step_for_a_mod_that_was_left_is_dropped() {
        let (f, h, _) = start();
        let other = f.a_mod("two_dir.vpk");
        let game = f.game_vpk();
        *held(&h.state().meanwhile) = Some(Box::new(move |s| {
            let layers = crate::Layers::new(crate::VpkArchive::open(&other).unwrap(), Some(crate::VpkArchive::open(&game).unwrap()));
            *held(&s.vpk) = Some(std::sync::Arc::new(layers));
            *held(&s.store) = Default::default();
            s.mod_no.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        let Reply::Err(e) = apply(&h, most(24)) else { panic!("it was taken") };
        assert!(e["said"].as_str().unwrap().contains("dropped"), "{e}");
        assert_eq!((in_file(&h), count(&h)), (None, 0));
    }

    #[test]
    fn a_change_made_meanwhile_is_kept() {
        let (_f, h, _) = start();
        *held(&h.state().meanwhile) = Some(Box::new(|s| {
            let bytes = effect([9, 9, 9]).into();
            held(&s.store).vfx_edits.insert(PATH.into(), VfxEdit { bytes, changed: 1, skipped: 0, look: Default::default(), own: None });
        }));
        let Reply::Err(e) = apply(&h, most(24)) else { panic!("it was taken") };
        assert_eq!(e["said"], "The effect was not changed. Something else changed it at the same moment. Try again.");
        assert_eq!((in_file(&h), opened(&h)["other_start"].clone()), (None, json!(true)));
    }
}
