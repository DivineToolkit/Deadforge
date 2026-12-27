//! The model extractor: models of the game, shown and saved to disk.

use std::path::PathBuf;
use std::sync::Arc;

use dl_preview::ModelSession;
use dl_workspace::View;
use s2_vpk::Layers;
use serde::Serialize;
use tauri::{Emitter, State};

use super::{game_pak, Preview};
use crate::error::AppError;
use crate::images::{Ask, Source};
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
/// and/or as the raw compiled files (the model and everything it uses).
#[tauri::command(async)]
pub fn extractor_export<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    paths: Vec<String>,
    out_dir: String,
    glb: bool,
    raw: bool,
    state: State<AppState>,
) -> Result<Vec<ExtractResult>, String> {
    let l = extractor(&state)?;
    let out = PathBuf::from(&out_dir);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let _ = app.emit("extract-progress", (i, paths.len(), path.clone()));
        let mut files = Vec::new();
        let r: Result<(), String> = (|| {
            let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vmdl_c").to_string();
            if glb {
                let bytes = l.read(path).map_err(|e| e.to_string())?;
                let src = VpkResolver(View::new(l.clone()));
                let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
                let g = s.glb(&src, 2048).map_err(|e| e.to_string())?;
                let f = out.join(format!("{stem}.glb"));
                std::fs::write(&f, g).map_err(|e| e.to_string())?;
                files.push(f.display().to_string());
            }
            if raw {
                let g = dl_model::model_swap::gather(path, path, |p| l.read(p).ok())?;
                let base = out.join(format!("{stem}_files"));
                for (p, b) in &g.files {
                    // A path from inside the game files must stay inside the output folder.
                    if p.split(['/', '\\']).any(|c| c == ".." || c.contains(':')) || p.starts_with('/') || p.starts_with('\\') {
                        continue;
                    }
                    let f = base.join(p);
                    if let Some(d) = f.parent() {
                        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(&f, b).map_err(|e| e.to_string())?;
                }
                files.push(base.display().to_string());
            }
            Ok(())
        })();
        results.push(ExtractResult { path: path.clone(), ok: r.is_ok(), files, error: r.err() });
    }
    let _ = app.emit("extract-progress", (paths.len(), paths.len(), String::new()));
    Ok(results)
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
