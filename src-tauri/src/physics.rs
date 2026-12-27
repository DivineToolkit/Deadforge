//! The physics page's commands, and the tuned model kept until packed. The work is in `dl_model::physics`.

use dl_model::phys_add::{self, AddInfo, Output};
use dl_model::physics::{build, list_models, read_info, PhysApplied, PhysInfo, PhysModel};
#[cfg(test)]
pub(crate) use dl_model::physics::{donor_models, group_ids, GroupSetting};
pub(crate) use dl_model::physics::{tune, PhysSettings};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::run_blocking;
use super::viewer::clip_reply;
use super::{open_archive, view, AppState};
use dl_workspace::{Kind, View};

/// A tuned physics model kept until packed: the rebuilt file and the settings that made it.
#[derive(Clone)]
pub struct PhysEdit {
    pub bytes: dl_workspace::Blob,
    pub settings: PhysSettings,
    /// Values the file stores in a form that cannot change in place (left as they were).
    pub skipped: usize,
}

/// The model physics starts from: what the edits before physics made of it (a swap, the camera repair), else the VPK's.
fn model_of(v: &View, path: &str) -> Result<Vec<u8>, String> {
    v.below(Kind::Physics, path).map(Vec::from).map_err(|e| format!("{path}: {e}"))
}

/// Why physics was not tuned again.
pub(crate) enum NotTuned {
    /// The model could not be read just now.
    Unread(String),
    /// The settings no longer fit the model.
    NoFit(String),
}

/// Physics tuned with `settings` again, on the model as the edits before physics now leave it.
pub(crate) fn retune(v: &View, path: &str, settings: &PhysSettings) -> Result<Option<PhysEdit>, NotTuned> {
    let bytes = model_of(v, path).map_err(NotTuned::Unread)?;
    Ok(tune(bytes, settings, &settings.donors(v.layers())).map_err(|e| NotTuned::NoFit(e.into()))?.map(|(bytes, a)| PhysEdit {
        bytes: bytes.into(),
        settings: settings.clone(),
        skipped: a.skipped,
    }))
}

impl From<dl_model::Error> for AppError {
    fn from(e: dl_model::Error) -> AppError {
        AppError::refused(e.to_string())
    }
}

/// What the page is told about the tuning already kept.
fn saved(edit: &Option<PhysEdit>) -> Option<(&PhysSettings, usize)> {
    edit.as_ref().map(|e| (&e.settings, e.skipped))
}

/// The physics of the model at `path` with what `settings` adds to it, for reading only: nothing here is saved.
fn read(state: &State<AppState>, path: &str, settings: Option<&PhysSettings>) -> Result<PhysInfo, AppError> {
    let edit = state.edits().phys_edits.get(path).cloned();
    let v = view(state)?;
    let mut bytes = model_of(&v, path)?;
    phys_add::one_physics(&bytes)?;
    if let Some(s) = settings.or(edit.as_ref().map(|e| &e.settings)) {
        bytes = build(bytes, s, &s.donors(v.layers()), Output::Preview)?;
    }
    Ok(read_info(path, &bytes, saved(&edit))?)
}

/// The physics of a model, as the game has it (the original numbers) plus any saved tuning.
#[tauri::command]
pub async fn phys_read<R: Runtime>(app: AppHandle<R>, path: String) -> Result<PhysInfo, AppError> {
    run_blocking(move || read(&app.state(), &path, None)).await
}

/// The physics with bones added (nothing is saved): for the live preview.
#[tauri::command]
pub async fn phys_preview<R: Runtime>(app: AppHandle<R>, path: String, settings: PhysSettings) -> Result<PhysInfo, AppError> {
    run_blocking(move || read(&app.state(), &path, Some(&settings))).await
}

/// The model's own bones and body shapes, to add physics to.
#[tauri::command]
pub async fn phys_bones<R: Runtime>(app: AppHandle<R>, path: String) -> Result<AddInfo, AppError> {
    run_blocking(move || {
        let bytes = model_of(&view(&app.state::<AppState>())?, &path)?;
        Ok::<_, AppError>(phys_add::offer(&bytes)?)
    })
    .await
}

/// Models to tune or add physics to: the opened mod's own (and replaced ones), plus with `game` the
/// heroes' main models from the game.
#[tauri::command]
pub async fn phys_models<R: Runtime>(app: AppHandle<R>, game: bool) -> Result<Vec<PhysModel>, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let layers = open_archive(&state)?;
        let edits = state.edits();
        let v = super::view_of(layers.clone(), &edits);
        let edited = edits.model_edits.keys().chain(edits.phys_edits.keys());
        Ok::<_, AppError>(list_models(&layers, edited, game, |p| model_of(&v, p).ok()))
    })
    .await
}

/// Write the tuned physics into the model (kept as an edit until packed). Settings at their
/// defaults remove the edit.
#[tauri::command]
pub async fn phys_apply<R: Runtime>(app: AppHandle<R>, path: String, settings: PhysSettings) -> Result<PhysApplied, AppError> {
    run_blocking(move || apply(&app.state(), path, settings)).await
}

fn apply(state: &State<AppState>, path: String, settings: PhysSettings) -> Result<PhysApplied, AppError> {
    let of = state.mod_no();
    let v = view(state)?;
    let made = tune(model_of(&v, &path)?, &settings, &settings.donors(v.layers()))?;
    let (edit, applied) = match made {
        Some((bytes, a)) => (Some(PhysEdit { bytes: bytes.into(), settings, skipped: a.skipped }), a),
        None => (None, PhysApplied { changed: 0, skipped: 0 }),
    };
    keep(state, of, path, edit)?;
    Ok(applied)
}

/// Keeps `edit` as the tuning of `path`, or drops the one there is.
fn keep(state: &State<AppState>, of: u64, path: String, edit: Option<PhysEdit>) -> Result<(), AppError> {
    super::put(state, of, |e| match edit {
        Some(x) => e.phys_edits.insert(path, x),
        None => e.phys_edits.remove(&path),
    })?;
    state.previews.clear();
    Ok(())
}

#[tauri::command]
pub async fn phys_revert<R: Runtime>(app: AppHandle<R>, path: String) -> Result<(), AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        keep(&state, state.mod_no(), path, None)
    })
    .await
}

#[tauri::command]
pub fn phys_edits(state: State<AppState>) -> Vec<String> {
    state.edits().phys_edits.keys().cloned().collect()
}

/// The model's own game animations (and bone constraints), for the live preview.
#[tauri::command]
pub async fn phys_clips<R: Runtime>(app: AppHandle<R>, path: String) -> Result<dl_preview::SessionSummary, AppError> {
    run_blocking(move || super::prepare(&app.state(), &path).map(|p| p.summary.clone())).await
}

/// One game animation of `path`: `u32 LE json_len`, the clip info as JSON, then a bones-only glb.
#[tauri::command]
pub async fn phys_clip_glb<R: Runtime>(app: AppHandle<R>, path: String, index: usize) -> Result<Response, AppError> {
    run_blocking(move || clip_glb(&app.state(), &path, index)).await
}

fn clip_glb(state: &State<AppState>, path: &str, index: usize) -> Result<Response, AppError> {
    let p = super::prepare(state, path)?;
    let clip = p.session(state)?.clip_glb(index, &super::VpkResolver(view(state)?))?;
    clip_reply(&clip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, error, open, Files};
    use serde_json::{json, Value};

    const HAT: &str = "models/heroes_staging/hat/hat.vmdl_c";

    #[test]
    fn tuning_is_read_back_and_reverted() {
        let f = Files::new();
        f.game(vec![(HAT.into(), dl_model::phys_add::testdata::small_model(1))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        let read = || h.call("phys_read", json!({ "path": HAT })).ok().clone();
        let edits = || h.call("phys_edits", json!({})).ok().clone();
        let was = read();
        let soft = json!({ "groups": { "b:skirt": { "stiffness": 0.5 } } });
        assert_eq!(h.call("phys_preview", json!({ "path": HAT, "settings": soft })).ok(), &was, "a preview keeps nothing");
        assert_eq!(edits(), json!([]));
        assert!(edit(&h, "phys_apply", json!({ "path": HAT, "settings": soft })).ok()["changed"].as_u64().unwrap() > 0);
        assert_eq!(edits(), json!([HAT]));
        assert_ne!(read(), was);
        assert_eq!(edit(&h, "phys_revert", json!({ "path": HAT })).ok(), &Value::Null);
        assert_eq!((edits(), read()), (json!([]), was));
        edit(&h, "phys_apply", json!({ "path": HAT, "settings": soft })).ok();
        let none = json!({ "changed": 0, "skipped": 0 });
        assert_eq!(edit(&h, "phys_apply", json!({ "path": HAT, "settings": {} })).ok(), &none, "the defaults are no edit");
        assert_eq!(edits(), json!([]));
        assert!(matches!(h.call("phys_bones", json!({ "path": HAT })), Reply::Json(_)));
    }

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        let h = Harness::new();
        let calls = [
            ("phys_read", json!({ "path": HAT })),
            ("phys_preview", json!({ "path": HAT, "settings": {} })),
            ("phys_bones", json!({ "path": HAT })),
            ("phys_models", json!({ "game": true })),
            ("phys_apply", json!({ "path": HAT, "settings": {} })),
            ("phys_clips", json!({ "path": HAT })),
            ("phys_clip_glb", json!({ "path": HAT, "index": 0 })),
        ];
        for (cmd, args) in &calls {
            assert_eq!(error(h.call(cmd, args.clone())), "no VPK open", "{cmd}");
        }
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        for (cmd, args) in calls.iter().filter(|(c, _)| ["phys_read", "phys_preview", "phys_bones", "phys_apply"].contains(c)) {
            let e = error(h.call(cmd, args.clone()));
            assert!(e.starts_with(&format!("{HAT}: ")), "{cmd}: {e}");
        }
    }

    #[test]
    fn a_clip_is_the_same_bytes_here_and_in_the_viewer() {
        let f = Files::new();
        f.game(vec![(HAT.into(), dl_model::anim::testdata::model("models/hat.vnmskel", &[], &["root", "head"], "wave"))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        let src = crate::VpkResolver(view(&h.state()).unwrap());
        let session = dl_preview::ModelSession::open(&src.0.current(HAT).unwrap(), HAT, &src).unwrap();
        let clip = session.clip_glb(0, &src).unwrap();
        let built = crate::Prepared { path: HAT.into(), session: Default::default(), summary: session.summary(&src), glb: vec![] };
        h.state().previews.once(HAT, || Ok(built.into())).unwrap();
        let info = serde_json::to_vec(&clip.info).unwrap();
        let expected = [&(info.len() as u32).to_le_bytes()[..], &info, &clip.glb].concat();
        assert_eq!(h.call("phys_clip_glb", json!({ "path": HAT, "index": 0 })).raw(), expected);
        h.call("model_open", json!({ "path": HAT })).ok();
        assert_eq!(h.call("model_clip_glb", json!({ "index": 0 })).raw(), expected);
    }

    /// Set DF_PHYS_DUMP to an output folder: writes Geist's physics JSON and preview glb.
    #[test]
    fn dump_for_ui_test() {
        let Ok(out) = std::env::var("DF_PHYS_DUMP") else { return };
        let game = "C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk";
        let layers = std::sync::Arc::new(s2_vpk::Layers::new(s2_vpk::VpkArchive::open(game).unwrap(), None));
        let path = &std::env::var("DF_PHYS_PATH").unwrap_or("models/heroes_wip/geist/geist.vmdl_c".into());
        let bytes = layers.read(path).unwrap();
        // DF_PHYS_ADD: settings JSON with physics to add, written as added.json.
        if let Ok(j) = std::env::var("DF_PHYS_ADD") {
            let s: PhysSettings = serde_json::from_str(&j).unwrap();
            let donors: Vec<Vec<u8>> = dl_data::newest().paths.physics.donors.iter().map(|p| layers.read(p).unwrap()).collect();
            let b = phys_add::add(&bytes, &s.added, &s.added_body, &donors, Output::Kept).unwrap();
            std::fs::write(format!("{out}/added.json"), serde_json::to_vec(&read_info(path, &b, None).unwrap()).unwrap()).unwrap();
            std::fs::write(format!("{out}/added.vmdl_c"), &b).unwrap();
        }
        std::fs::write(format!("{out}/geist_bones.json"), serde_json::to_vec(&phys_add::offer(&bytes).unwrap()).unwrap()).unwrap();
        std::fs::write(format!("{out}/geist_phys.json"), serde_json::to_vec(&read_info(path, &bytes, None).unwrap()).unwrap()).unwrap();
        let src = crate::VpkResolver(View::new(layers));
        let session = dl_preview::ModelSession::open(&bytes, path, &src).unwrap();
        std::fs::write(format!("{out}/geist.glb"), session.glb(&src, 512).unwrap()).unwrap();
        let sum = session.summary(&src);
        std::fs::write(format!("{out}/geist_clips.json"), serde_json::to_vec(&sum).unwrap()).unwrap();
        let mut n = 0;
        for c in &sum.clips {
            let l = c.name.to_lowercase();
            if (n < 12 || l == "primary_run_n" || l == "run_n")
                && (l.ends_with("run_n") || l.contains("run") || l.contains("walk") || l.contains("idle") || l.contains("jump"))
            {
                if l.contains("aim") {
                    continue;
                }
                if let Ok(g) = session.clip_glb(c.index, &src) {
                    std::fs::write(format!("{out}/clip_{}.glb", c.index), &g.glb).unwrap();
                    println!("clip {} {}", c.index, c.name);
                    n += 1;
                }
            }
        }
    }
}
