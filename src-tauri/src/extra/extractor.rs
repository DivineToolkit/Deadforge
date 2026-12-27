//! The model extractor: models of the game, shown and saved to disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dl_preview::ModelSession;
use dl_workspace::{Scratch, UnpackError, View};
use s2_vpk::Layers;
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

use super::{game_pak, Preview};
use crate::error::{AppError, ErrorKind};
use crate::images::{Ask, Source};
use crate::jobs::{self, Progress};
use crate::{held, AppState, VpkResolver};

#[derive(Serialize)]
pub struct ExtractorInfo {
    path: String,
    models: usize,
}

pub fn extractor(state: &AppState) -> Result<Arc<Layers>, String> {
    held(&state.history.extractor).clone().ok_or_else(|| "the game files are not open".into())
}

/// Open the game's `pak01_dir.vpk` for the extractor (`path`, or found on its own).
#[tauri::command(async)]
pub fn extractor_open(path: Option<String>, state: State<AppState>) -> Result<ExtractorInfo, String> {
    let p = match path.filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => game_pak().ok_or("Deadlock was not found: pick its game/citadel/pak01_dir.vpk")?,
    };
    let l = state.game.alone(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let models = l.top().entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).count();
    *held(&state.history.extractor) = Some(l);
    Ok(ExtractorInfo { path: p.display().to_string(), models })
}

#[derive(Serialize)]
pub struct ModelEntry {
    path: String,
    size: u64,
}

#[tauri::command(async)]
pub fn extractor_models(state: State<AppState>) -> Result<Vec<ModelEntry>, String> {
    let l = extractor(&state)?;
    let mut out: Vec<ModelEntry> =
        l.top().entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).map(|e| ModelEntry { path: e.path().to_owned(), size: e.size() }).collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[derive(Serialize)]
pub struct ExtractResult {
    path: String,
    ok: bool,
    files: Vec<String>,
    error: Option<String>,
}

/// Save models out of the game: as `.glb` (mesh, skeleton and textures, for 3D programs)
/// and/or as the raw compiled files (the model and everything it uses). A cancel leaves the models that are done.
#[tauri::command]
pub async fn extractor_export<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<String>,
    out_dir: String,
    glb: bool,
    raw: bool,
) -> Result<Vec<ExtractResult>, AppError> {
    jobs::run(app, "extract", move |state, job| export(state, job, &paths, Path::new(&out_dir), glb, raw)).await
}

fn export(state: &AppState, job: &dyn Progress, paths: &[String], out: &Path, glb: bool, raw: bool) -> Result<Vec<ExtractResult>, AppError> {
    let l = extractor(state)?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let left = dl_workspace::left_behind(out);
    if !left.is_empty() {
        return Err(UnpackError::CutOff { to: out.to_path_buf(), left }.into());
    }
    let mut results: Vec<ExtractResult> = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let mut files = Vec::new();
        let r = job.go_on(i, paths.len(), path).and_then(|()| save(&l, job, path, out, glb, raw, &mut files));
        if r.as_ref().is_err_and(|e| e.kind() == ErrorKind::Cancelled) {
            let done = results.iter().filter(|r| r.ok).count();
            let said = format!("Cancelled. {done} of {} models were extracted to {}.", paths.len(), out.display());
            return Err(AppError::new(ErrorKind::Cancelled, said));
        }
        results.push(ExtractResult { path: path.clone(), ok: r.is_ok(), files, error: r.err().map(|e| e.to_string()) });
    }
    // All are there: too late to stop.
    let _ = job.step(paths.len(), paths.len(), "");
    Ok(results)
}

/// Saves one model into `out`, the `.glb` and the raw files each whole or not at all; `files` hears what is there.
fn save(l: &Arc<Layers>, job: &dyn Progress, path: &str, out: &Path, glb: bool, raw: bool, files: &mut Vec<String>) -> Result<(), AppError> {
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vmdl_c");
    let scratch = || Scratch::new(out).map_err(|e| format!("{}: {e}", out.display()));
    if glb {
        let bytes = l.read(path).map_err(|e| e.to_string())?;
        let src = VpkResolver(View::new(l.clone()));
        let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
        let g = s.glb(&src, 2048).map_err(|e| e.to_string())?;
        let (new, name) = (scratch()?, PathBuf::from(format!("{stem}.glb")));
        std::fs::write(new.path().join(&name), g).map_err(|e| e.to_string())?;
        job.still()?;
        new.place(std::slice::from_ref(&name), out)?;
        files.push(out.join(name).display().to_string());
    }
    if raw {
        let gathered = dl_model::model_swap::gather(path, path, |p| if job.stopped() { None } else { l.read(p).ok() });
        // Stopped: what it gathered is not all.
        job.still()?;
        let (new, base) = (scratch()?, PathBuf::from(format!("{stem}_files")));
        let mut made = Vec::new();
        for (p, b) in &gathered?.files {
            // A path from inside the game files must stay inside the output folder.
            if p.split(['/', '\\']).any(|c| c == ".." || c.contains(':')) || p.starts_with('/') || p.starts_with('\\') {
                continue;
            }
            job.still()?;
            let f = base.join(p);
            let at = new.path().join(&f);
            if let Some(d) = at.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::write(&at, b).map_err(|e| e.to_string())?;
            made.push(f);
        }
        new.place(&made, out)?;
        files.push(out.join(base).display().to_string());
    }
    Ok(())
}

fn ex_prepared(state: &AppState, path: &str) -> Result<Preview, String> {
    {
        let c = held(&state.history.ex_cache);
        if let Some((_, p)) = c.iter().find(|(k, _)| k == path) {
            return Ok(p.clone());
        }
    }
    let l = extractor(state)?;
    let p = Arc::new(match state.cache.model(path, &l, &|_| false) {
        Some(kept) => kept,
        None => {
            let bytes = l.read(path).map_err(|e| format!("{path}: {e}"))?;
            let src = VpkResolver(View::new(l.clone()));
            let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
            let summary = s.summary(&src);
            let glb = s.glb(&src, 1024).map_err(|e| e.to_string())?;
            (summary, glb)
        }
    });
    let mut c = held(&state.history.ex_cache);
    c.retain(|(k, _)| k != path);
    c.push((path.to_string(), p.clone()));
    while c.len() > 6 {
        c.remove(0);
    }
    Ok(p)
}

/// Details of a game model for the extractor's preview (stats, materials, animations).
#[tauri::command(async)]
pub fn extractor_preview(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    Ok(ex_prepared(&state, &path)?.0.clone())
}

/// The game model's textured mesh, for the extractor's 3D preview.
#[tauri::command(async)]
pub fn extractor_glb(path: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(ex_prepared(&state, &path)?.1.clone()))
}

/// Where the page finds a texture (or a material's color texture) of the game files.
/// Empty when the file is not there (hero portraits that don't exist, for example).
#[tauri::command(async)]
pub fn extractor_image(path: String, max: Option<u32>, state: State<AppState>) -> Result<String, AppError> {
    let l = extractor(&state)?;
    if !l.contains(&path) {
        return Ok(String::new());
    }
    let opaque = crate::cache::opaque(&path);
    Ask { source: Source::Game, path, max: max.unwrap_or(256), opaque }.url(&View::new(l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{error, Files};
    use crate::packing::tests::{compiled, ended, job_of, names, StopAt};
    use serde_json::json;

    #[test]
    fn a_cancelled_list_of_models_keeps_those_that_are_done() {
        let f = Files::new();
        let out = f.0.join("out");
        let model = |n: &str| (format!("models/{n}.vmdl_c"), compiled(&["materials/x.vmat"]));
        f.game(vec![model("a"), model("b"), ("materials/x.vmat_c".into(), compiled(&[]))]);
        let h = Harness::new();
        h.call("extractor_open", json!({ "path": f.game_vpk() })).ok();
        let paths = ["a", "none", "b"].map(|n| format!("models/{n}.vmdl_c"));
        let args = json!({ "paths": paths, "outDir": out, "glb": false, "raw": true });
        let said = |n: usize| format!("Cancelled. {n} of 3 models were extracted to {}.", out.display());

        let (r, events) = job_of(&h, "extractor_export", args.clone(), true);
        assert_eq!((error(r), ended(&events), &events[0]["kind"]), (said(0), (0, 3, "cancelled"), &json!("extract")));
        assert!(names(&out).is_empty());
        // The second was not there to extract.
        let e = export(&h.state(), &StopAt(2), &paths, &out, false, true).err().unwrap();
        assert_eq!((e.to_string(), e.kind()), (said(1), ErrorKind::Cancelled));
        assert_eq!(names(&out), ["a_files"]);

        let (r, events) = job_of(&h, "extractor_export", args, false);
        let made = r.ok().as_array().unwrap();
        assert_eq!(made.iter().map(|m| m["ok"] == true).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!((ended(&events), &events[0]["item"]), ((3, 3, "done"), &json!(paths[0])));
        assert_eq!(names(&out), ["a_files", "b_files"]);
        assert_eq!(std::fs::read(out.join("b_files/models/b.vmdl_c")).unwrap(), compiled(&["materials/x.vmat"]));
        assert_eq!(names(&out.join("b_files/materials")), ["x.vmat_c"]);
    }
}
