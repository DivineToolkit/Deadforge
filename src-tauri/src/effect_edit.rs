//! Editing one effect file. `dl-effect-edit` makes the changes; the file they give is one of the mod's particle edits, so
//! it is previewed, undone, saved and packed like every other.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Mutex;

use dl_effect_edit::{At, Doc, FieldView, Files, Op, Refusal, Session, Starts};
use s2_vpk::VpkArchive;
use serde::Serialize;
use tauri::State;

use super::{change, held, view_of, AppState, Blob, Kind, VfxEdit, View};

/// Where the app puts effect files of its own: only effects of the mod name those, no code of the game.
const OWN: &str = "particles/deadforge/";

const NOT_CHANGED: &str = "The effect was not changed.";

/// The effects of the open mod that were edited since it was opened, by path.
#[derive(Default)]
pub struct Editing(Mutex<HashMap<String, Open>>);

struct Open {
    /// The number of its mod.
    of: u64,
    /// The file without particle edits.
    below: Blob,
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
    edit: Option<Blob>,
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
    if edit.is_some_and(|e| e.hidden) {
        return Err(not("It is hidden in your mod. Undo that first.", None));
    }
    let view = view_of(layers, &edits);
    // A file only the mod's edits made has nothing below.
    let below = match (view.below(Kind::Particle, path), edit) {
        (Ok(b), _) => b,
        (Err(_), Some(e)) => e.bytes.clone(),
        (Err(e), None) => return Err(not("Neither the game nor your mod has it.", Some(e.to_string()))),
    };
    Ok(Moment { of, below, edit: edit.map(|e| e.bytes.clone()), files: Now { view, core: OnceCell::new() } })
}

/// The session of `path` at the file there is now. One that something else changed, such as a recolor or a loaded save, starts
/// from that file.
fn session<'a>(open: &'a mut HashMap<String, Open>, path: &str, now: &Moment) -> Result<&'a mut Open, Refusal> {
    open.retain(|_, o| o.of == now.of);
    let at = now.edit.as_ref().unwrap_or(&now.below);
    let known = match open.get_mut(path).filter(|o| o.below == now.below) {
        Some(o) => o.session.follow(at)?,
        None => false,
    };
    if !known {
        let starts = if path.starts_with(OWN) { Starts::AsChild } else { Starts::ByGame };
        let session = Session::open(path, at.clone(), starts)?;
        open.insert(path.to_owned(), Open { of: now.of, below: now.below.clone(), session });
    }
    open.get_mut(path).ok_or_else(|| refuse(NOT_CHANGED, "Open it again.", None))
}

#[derive(Serialize)]
pub struct Edited {
    #[serde(flatten)]
    doc: Doc,
    /// The file already had changes when editing began: they stay, and are not among `changes`.
    had_changes: bool,
}

impl Edited {
    fn of(o: &Open) -> Edited {
        Edited { doc: o.session.doc(), had_changes: *o.session.start() != o.below }
    }
}

/// The effect file as the editor shows it, with what was changed.
#[tauri::command(async)]
pub fn effect_edit_open(path: String, state: State<AppState>) -> Result<Edited, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now).map(|o| Edited::of(o))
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
        let edit = VfxEdit { bytes: plan.bytes().clone(), changed: plan.count(), skipped: 0, hidden: false };
        let put = change(&state, now.of, |e| {
            if e.vfx_edits.get(&path).map(|x| &x.bytes) != now.edit.as_ref() {
                return Err("Something else changed it at the same moment. Try again.".into());
            }
            if edit.bytes == now.below {
                e.vfx_edits.remove(&path);
            } else {
                e.vfx_edits.insert(path.clone(), edit);
            }
            Ok(())
        });
        put.map_err(|why| refuse(NOT_CHANGED, &why, None))?;
    }
    o.session.commit(plan);
    Ok(Applied { effect: Edited::of(o), changed, notes })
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
        assert_eq!((&r["changed"], &r["notes"], &r["effect"]["had_changes"]), (&json!(true), &json!([]), &json!(false)));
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
        assert_eq!((in_file(&h), count(&h)), (None, 0));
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
        h.call("edits_save", json!({ "replace": true })).ok();
        let saved = h.state().edits().vfx_edits[PATH].bytes.clone();
        let h = Harness::new();
        open(&h, &f, &own);
        h.call("edits_load", json!({})).ok();
        assert_eq!(h.state().edits().vfx_edits[PATH].bytes, saved);
        let doc = opened(&h);
        assert_eq!((&doc["had_changes"], in_file(&h)), (&json!(true), Some(24)));
        let fields = h.call("effect_edit_fields", json!({ "path": PATH, "at": { "on": "system", "path": [] } })).ok().clone();
        let most_now = fields.as_array().unwrap().iter().find(|f| f["field"] == "m_nMaxParticles").unwrap();
        assert_eq!((&most_now["state"], &most_now["value"]), (&json!("stored"), &json!({ "kind": "int", "value": 24 })));
        apply(&h, most(30)).ok();
        assert_eq!(in_file(&h), Some(30));
        // Packed as every other edit is.
        let out = f.0.join("out_dir.vpk");
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": false })).ok();
        let v = s2_vpk::VpkArchive::open(&out).unwrap();
        assert_eq!(v.read(v.get(PATH).unwrap()).unwrap(), h.state().edits().vfx_edits[PATH].bytes);
    }

    #[test]
    fn an_edit_starts_on_a_recolor_and_not_on_a_hidden_effect() {
        let (_f, h, _) = start();
        edit(&h, "vfx_apply", json!({ "paths": [PATH], "recolor": { "mode": "pick", "color": [0, 0, 200], "keepBrightness": false } })).ok();
        assert_eq!(opened(&h)["had_changes"], true);
        apply(&h, most(24)).ok();
        let v: Value = serde_json::from_str(h.call("vfx_data", json!({ "path": PATH, "edited": true })).ok().as_str().unwrap()).unwrap();
        assert_eq!((v["m_ConstantColor"][2].as_f64(), in_file(&h)), (Some(200.0), Some(24)));
        edit(&h, "vfx_hide", json!({ "paths": [PATH] })).ok();
        let Reply::Err(e) = h.call("effect_edit_open", json!({ "path": PATH })) else { panic!("it was opened") };
        assert_eq!(e["said"], "This effect cannot be edited. It is hidden in your mod. Undo that first.");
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
            held(&s.store).vfx_edits.insert(PATH.into(), VfxEdit { bytes, changed: 1, skipped: 0, hidden: false });
        }));
        let Reply::Err(e) = apply(&h, most(24)) else { panic!("it was taken") };
        assert_eq!(e["said"], "The effect was not changed. Something else changed it at the same moment. Try again.");
        assert_eq!((in_file(&h), opened(&h)["had_changes"].clone()), (None, json!(true)));
    }
}
