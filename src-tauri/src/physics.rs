//! The physics page's commands, and the tuned model kept until packed. The work is in `dl_model::physics`.

use dl_model::phys_add::{self, AddInfo, Output};
use dl_model::physics::{bones_to_add_to, build, phys_dynamic, read_info, PhysApplied, PhysInfo};
pub(crate) use dl_model::physics::{donor_models, tune, PhysSettings};
#[cfg(test)]
pub(crate) use dl_model::physics::{group_ids, GroupSetting};
use serde::Serialize;
use tauri::State;

use super::{open_archive, AppState};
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
    let donors = if settings.builds() { donor_models(v.layers().base().unwrap_or(v.layers().top())) } else { Vec::new() };
    Ok(tune(bytes, settings, &donors).map_err(|e| NotTuned::NoFit(e.into()))?.map(|(bytes, a)| PhysEdit {
        bytes: bytes.into(),
        settings: settings.clone(),
        skipped: a.skipped,
    }))
}

fn current_model(path: &str, state: &State<AppState>) -> Result<Vec<u8>, String> {
    model_of(&super::view(state)?, path)
}

/// What the page is told about the tuning already kept.
fn saved(edit: &Option<PhysEdit>) -> Option<(&PhysSettings, usize)> {
    edit.as_ref().map(|e| (&e.settings, e.skipped))
}

/// `bytes` with the added physics of `s` (if any), for reading only: nothing here is saved.
fn with_added(bytes: Vec<u8>, s: &PhysSettings, state: &State<AppState>) -> Result<Vec<u8>, String> {
    if !s.builds() {
        return Ok(bytes);
    }
    let layers = open_archive(state)?;
    Ok(build(bytes, s, &donor_models(layers.base().unwrap_or(layers.top())), Output::Preview)?)
}

/// The physics of a model, as the game has it (the original numbers) plus any saved tuning.
#[tauri::command(async)]
pub fn phys_read(path: String, state: State<AppState>) -> Result<PhysInfo, String> {
    let edit = state.edits().phys_edits.get(&path).cloned();
    let mut bytes = current_model(&path, &state)?;
    phys_add::one_physics(&bytes)?;
    if let Some(e) = &edit {
        bytes = with_added(bytes, &e.settings, &state)?;
    }
    Ok(read_info(&path, &bytes, saved(&edit))?)
}

/// The physics with bones added (nothing is saved): for the live preview.
#[tauri::command(async)]
pub fn phys_preview(path: String, settings: PhysSettings, state: State<AppState>) -> Result<PhysInfo, String> {
    let bytes = current_model(&path, &state)?;
    phys_add::one_physics(&bytes)?;
    let bytes = with_added(bytes, &settings, &state)?;
    let edit = state.edits().phys_edits.get(&path).cloned();
    Ok(read_info(&path, &bytes, saved(&edit))?)
}

/// The model's own bones and body shapes, to add physics to.
#[tauri::command(async)]
pub fn phys_bones(path: String, state: State<AppState>) -> Result<AddInfo, String> {
    Ok(phys_add::offer(&current_model(&path, &state)?)?)
}

#[derive(Serialize)]
pub struct PhysModel {
    path: String,
    /// Simulated points (0 = no physics).
    dynamic: usize,
    /// "mod" (in the opened VPK or replaced) or "game".
    origin: &'static str,
    /// Why the model is not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Models to tune or add physics to: the opened mod's own (and replaced ones), plus with `game` the
/// heroes' main models from the game.
#[tauri::command(async)]
pub fn phys_models(game: bool, state: State<AppState>) -> Result<Vec<PhysModel>, String> {
    let layers = open_archive(&state)?;
    let mut paths: Vec<(String, &'static str)> =
        layers.top().entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vmdl_c")).map(|p| (p, "mod")).collect();
    let edits = state.edits();
    for e in edits.model_edits.keys().chain(edits.phys_edits.keys()) {
        if !paths.iter().any(|(p, _)| p == e) {
            paths.push((e.clone(), "mod"));
        }
    }
    if game {
        if let Some(base) = layers.base() {
            for e in base.entries() {
                let p = e.path();
                if !p.starts_with("models/heroes") || !p.ends_with(".vmdl_c") || paths.iter().any(|(q, _)| q == p) {
                    continue;
                }
                // `models/heroes_wip/geist/geist.vmdl_c`: the hero's main model only.
                let parts: Vec<&str> = p.split('/').collect();
                if parts.len() == 4 && parts[3].strip_suffix(".vmdl_c") == Some(parts[2]) {
                    paths.push((p.to_owned(), "game"));
                }
            }
        }
    }
    let mut out = Vec::new();
    let v = super::view(&state)?;
    for (p, origin) in paths {
        if let Ok(b) = model_of(&v, &p) {
            if let Err(e) = phys_add::one_physics(&b) {
                out.push(PhysModel { path: p, dynamic: 0, origin, error: Some(e.into()) });
                continue;
            }
            // Models without physics are listed too: it can be added to their bones.
            let dynamic = match phys_dynamic(&b) {
                Ok(n) => n,
                Err(e) => {
                    out.push(PhysModel { path: p, dynamic: 0, origin, error: Some(e.into()) });
                    continue;
                }
            };
            if dynamic > 0 || bones_to_add_to(&b) {
                out.push(PhysModel { path: p, dynamic, origin, error: None });
            }
        }
    }
    out.sort_by(|a, b| (a.origin, &a.path).cmp(&(b.origin, &b.path)));
    Ok(out)
}

/// Write the tuned physics into the model (kept as an edit until packed). Settings at their
/// defaults remove the edit.
#[tauri::command(async)]
pub fn phys_apply(path: String, settings: PhysSettings, state: State<AppState>) -> Result<PhysApplied, String> {
    let of = state.mod_no();
    let bytes = current_model(&path, &state)?;
    let donors = if settings.builds() {
        let layers = open_archive(&state)?;
        donor_models(layers.base().unwrap_or(layers.top()))
    } else {
        Vec::new()
    };
    match tune(bytes, &settings, &donors)? {
        Some((bytes, applied)) => {
            let skipped = applied.skipped;
            super::put(&state, of, |e| e.phys_edits.insert(path, PhysEdit { bytes: bytes.into(), settings, skipped }))?;
            state.previews.clear();
            Ok(applied)
        }
        None => {
            super::put(&state, of, |e| e.phys_edits.remove(&path))?;
            state.previews.clear();
            Ok(PhysApplied { changed: 0, skipped: 0 })
        }
    }
}

#[tauri::command]
pub fn phys_revert(path: String, state: State<AppState>) -> Result<(), String> {
    super::put(&state, state.mod_no(), |e| e.phys_edits.remove(&path))?;
    state.previews.clear();
    Ok(())
}

#[tauri::command]
pub fn phys_edits(state: State<AppState>) -> Vec<String> {
    state.edits().phys_edits.keys().cloned().collect()
}

/// The model's own game animations (and bone constraints), for the live preview.
#[tauri::command(async)]
pub fn phys_clips(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    Ok(super::prepare(&state, &path)?.summary.clone())
}

/// One game animation of `path`: `u32 LE json_len`, the clip info as JSON, then a bones-only glb.
#[tauri::command(async)]
pub fn phys_clip_glb(path: String, index: usize, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let p = super::prepare(&state, &path)?;
    let clip = p.session(&state)?.clip_glb(index, &super::VpkResolver(super::view(&state)?)).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec(&clip.info).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(4 + json.len() + clip.glb.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&clip.glb);
    Ok(tauri::ipc::Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;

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
