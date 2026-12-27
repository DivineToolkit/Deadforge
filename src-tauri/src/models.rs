//! Replacing models, and what a replaced model takes with it.

use dl_voice::EventsMap;
use dl_workspace::{Blob, Shared};
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;
use std::sync::Arc;
use tauri::{Emitter, State};

use super::{change, events_map, follow_voice_events, held, open_archive, AppState, Clips, Edits, MatEdit, ModelEdit};

// ---- Replacing a model ------------------------------------------------------------------

/// A source of a new model: a VPK, or a compiled `.vmdl_c` sitting in a folder tree
/// (`.../models/x/y.vmdl_c`, with its meshes and materials under the same root).
enum ModelSource {
    Vpk(VpkArchive),
    /// The file, its path as the game would name it, and the folders that could be its root.
    Loose {
        file: std::path::PathBuf,
        model: String,
        roots: Vec<std::path::PathBuf>,
    },
}

impl ModelSource {
    pub(crate) fn open(path: &str) -> Result<Self, String> {
        let p = std::path::Path::new(path);
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".vpk") {
            return VpkArchive::open(p).map(ModelSource::Vpk).map_err(|e| format!("{path}: {e}"));
        }
        if !lower.ends_with(".vmdl_c") {
            return Err("pick a compiled model (.vmdl_c) or a VPK".into());
        }
        if !p.is_file() {
            return Err(format!("{path}: file not found"));
        }
        let roots: Vec<std::path::PathBuf> = p.ancestors().skip(1).map(|a| a.to_path_buf()).collect();
        // Its game path: from the nearest folder named "models" up.
        let parts: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
        let model = match parts.iter().rposition(|c| c == "models") {
            Some(i) => parts[i..].join("/"),
            None => parts.last().cloned().unwrap_or_default(),
        };
        Ok(ModelSource::Loose { file: p.to_path_buf(), model, roots })
    }

    pub(crate) fn models(&self) -> Vec<String> {
        match self {
            ModelSource::Vpk(v) => v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).map(|e| e.path().to_owned()).collect(),
            ModelSource::Loose { model, .. } => vec![model.clone()],
        }
    }

    pub(crate) fn read(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            ModelSource::Vpk(v) => v.get(path).and_then(|e| v.read(e).ok()),
            ModelSource::Loose { file, model, roots } => {
                if path.eq_ignore_ascii_case(model) {
                    return std::fs::read(file).ok();
                }
                roots.iter().map(|r| r.join(path)).find(|f| f.is_file()).and_then(|f| std::fs::read(f).ok())
            }
        }
    }
}

/// The models a VPK (or a loose `.vmdl_c`) offers as a replacement.
#[tauri::command(async)]
pub(crate) fn model_sources(source: String) -> Result<Vec<String>, String> {
    let s = ModelSource::open(&source)?;
    let mut m = s.models();
    m.sort();
    if m.is_empty() {
        return Err("no models (.vmdl_c) in that file".into());
    }
    Ok(m)
}

#[derive(Serialize, Clone)]
pub(crate) struct ModelEditInfo {
    pub(crate) target: String,
    pub(crate) source: String,
    pub(crate) model: String,
    /// Files brought along (the model included) and their total size.
    pub(crate) files: usize,
    pub(crate) bytes: u64,
    /// Files the new model needs that nobody has: it may show pink or not at all for those.
    pub(crate) missing: Vec<String>,
}

/// An edit dropped because the file it was made on was swapped or the swap reverted.
#[derive(Serialize)]
pub(crate) struct Dropped {
    /// `voice`, `particle`, `model` (an older swap), `texture`, `material`, `graph`, `clip` or `physics`.
    pub(crate) kind: &'static str,
    pub(crate) path: String,
}

/// What `model_replace` did: the swap, and the edits made on the files it replaced.
#[derive(Serialize)]
pub(crate) struct ModelReplaced {
    #[serde(flatten)]
    pub(crate) info: ModelEditInfo,
    pub(crate) dropped: Vec<Dropped>,
}

/// Drops the pictures, graphs, clips, repairs and physics made on `paths`, the files a swap
/// brings or brought, and the voice and particle edits the new swap hides under `brings`.
/// Returns them in pack order.
pub(crate) fn drop_built_on(e: &mut Edits, paths: &std::collections::BTreeSet<String>, brings: &std::collections::BTreeSet<String>) -> Vec<Dropped> {
    fn take<T: Clone>(
        m: &mut Shared<std::collections::BTreeMap<String, T>>,
        paths: &std::collections::BTreeSet<String>,
        kind: &'static str,
        out: &mut Vec<Dropped>,
    ) {
        let hit: Vec<String> = m.keys().filter(|p| paths.contains(*p)).cloned().collect();
        for path in hit {
            m.remove(&path);
            out.push(Dropped { kind, path });
        }
    }
    let mut out = Vec::new();
    let voice: std::collections::BTreeSet<String> = e.voice_edits.keys().chain(e.voice_muted.iter()).filter(|p| brings.contains(*p)).cloned().collect();
    for path in voice {
        if e.voice_edits.contains_key(&path) {
            e.voice_edits.remove(&path);
        }
        if e.voice_muted.contains(&path) {
            e.voice_muted.remove(&path);
        }
        out.push(Dropped { kind: "voice", path });
    }
    take(&mut e.vfx_edits, brings, "particle", &mut out);
    // A material goes with its textures, whichever of them the swap touches; what another patch uses too stays.
    let hit = |p: &String, m: &MatEdit| paths.contains(p) || m.textures.iter().any(|t| paths.contains(t));
    let mats: Vec<String> = e.mat_edits.iter().filter(|(p, m)| hit(p, m)).map(|(p, _)| p.clone()).collect();
    let mut tex: std::collections::BTreeSet<String> = mats.iter().filter_map(|m| e.mat_edits.get(m)).flat_map(|m| m.textures.iter().cloned()).collect();
    tex.retain(|t| e.mat_edits.iter().all(|(p, m)| hit(p, m) || !m.textures.contains(t)));
    tex.extend(paths.iter().cloned());
    take(&mut e.tex_edits, &tex, "texture", &mut out);
    for path in mats {
        e.mat_edits.remove(&path);
        out.push(Dropped { kind: "material", path });
    }
    take(&mut e.anim_edits, paths, "graph", &mut out);
    // A clip goes with its soft, converted and placed entries.
    let clips: std::collections::BTreeSet<String> =
        e.clip_edits.keys().chain(e.soft_clips.iter()).chain(e.converted.keys()).chain(e.placed_clips.keys()).filter(|p| paths.contains(*p)).cloned().collect();
    for path in clips {
        if e.clip_edits.contains_key(&path) {
            e.clip_edits.remove(&path);
        }
        if e.soft_clips.contains(&path) {
            e.soft_clips.remove(&path);
        }
        if e.converted.contains_key(&path) {
            e.converted.remove(&path);
        }
        if e.placed_clips.contains_key(&path) {
            e.placed_clips.remove(&path);
        }
        out.push(Dropped { kind: "clip", path });
    }
    take(&mut e.phys_edits, paths, "physics", &mut out);
    out
}

/// Drops what a swap of `target` bringing `files` replaces. An older swap that brings other bytes for one of
/// them goes too; a file both bring byte for byte stays as it is, with the edits made on it.
pub(crate) fn clear_for_swap(e: &mut Edits, target: &str, files: &std::collections::BTreeMap<String, Blob>) -> Vec<Dropped> {
    let mut paths: std::collections::BTreeSet<String> = files.keys().cloned().collect();
    paths.insert(target.to_owned());
    if let Some(old) = e.model_edits.get(target) {
        paths.extend(old.files.keys().cloned());
    }
    let differs = |m: &ModelEdit| m.files.iter().any(|(p, b)| files.get(p).is_some_and(|new| new != b));
    let older: Vec<String> = e.model_edits.iter().filter(|(t, m)| t.as_str() != target && differs(m)).map(|(t, _)| t.clone()).collect();
    for t in &older {
        if let Some(m) = e.model_edits.remove(t) {
            paths.insert(t.clone());
            paths.extend(m.files.into_keys());
        }
    }
    keep_shared(e, Some(target), &mut paths);
    let brings = files.keys().filter(|p| paths.contains(*p)).cloned().collect();
    let mut dropped = drop_built_on(e, &paths, &brings);
    // Pack order: the swaps go after voice and particle edits.
    let at = dropped.iter().take_while(|d| matches!(d.kind, "voice" | "particle")).count();
    dropped.splice(at..at, older.into_iter().map(|path| Dropped { kind: "model", path }));
    dropped
}

/// Leaves out of `paths` what a swap other than that of `target` still brings: swaps that stay agree on the bytes.
fn keep_shared(e: &Edits, target: Option<&str>, paths: &mut std::collections::BTreeSet<String>) {
    for (_, m) in e.model_edits.iter().filter(|(t, _)| Some(t.as_str()) != target) {
        paths.retain(|p| !m.files.contains_key(p));
    }
}

/// Rebuilds the sound event files of the voice edits in `dropped`; `map` is asked for only when there are some.
pub(crate) fn resync_dropped(e: &mut Edits, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>, dropped: &[Dropped]) {
    let clips: Clips = dropped.iter().filter(|d| d.kind == "voice").map(|d| d.path.clone()).collect();
    if !clips.is_empty() {
        follow_voice_events(e, layers, &map(), &clips);
    }
}

/// The events map when there are voice edits a swap could drop: built before the store is locked.
fn map_for_drops(state: &AppState, layers: &Arc<Layers>) -> Option<Arc<EventsMap>> {
    (!state.edits().voice_edits.is_empty()).then(|| events_map(state, layers))
}

fn model_info(target: &str, e: &ModelEdit) -> ModelEditInfo {
    ModelEditInfo {
        target: target.to_string(),
        source: e.source.clone(),
        model: e.model.clone(),
        files: e.files.len(),
        bytes: e.files.values().map(|b| b.len() as u64).sum(),
        missing: e.missing.clone(),
    }
}

/// Put `model` from `source` (a VPK or a `.vmdl_c` file) in place of `target`, bringing every
/// mesh, material and texture it needs that the source has. Kept until packed, like the other
/// edits, and shown by the model viewer.
#[tauri::command(async)]
pub(crate) fn model_replace<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    target: String,
    source: String,
    model: Option<String>,
    state: State<AppState>,
) -> Result<ModelReplaced, String> {
    let of = state.mod_no();
    let vpk = open_archive(&state)?;
    if !target.ends_with(".vmdl_c") {
        return Err("only models (.vmdl_c) can be replaced here".into());
    }
    let src = ModelSource::open(&source)?;
    let models = src.models();
    let model = match model {
        Some(m) => m,
        None => {
            // One model, or the one with the same path, or the same file name.
            let name = target.rsplit('/').next().unwrap_or(&target);
            models
                .iter()
                .find(|m| m.eq_ignore_ascii_case(&target))
                .or_else(|| models.iter().find(|m| m.rsplit('/').next() == Some(name)))
                .or_else(|| if models.len() == 1 { models.first() } else { None })
                .cloned()
                .ok_or("that VPK has more than one model: pick which one")?
        }
    };
    let mut g = dl_model::model_swap::gather(&model, &target, |p| src.read(p))?;
    // Engine-wide default textures some builds ship: replacing them would change every
    // material in the game that falls back to them, so keep the game's own.
    let defaults = dl_data::newest().paths.materials.defaults.as_str();
    g.files.retain(|p, _| !(p.starts_with(defaults) && vpk.contains(p)));
    // A file missing from the source is fine when the opened mod or the game has it.
    let missing: Vec<String> = g.missing.into_iter().filter(|p| !vpk.contains(p)).collect();
    let edit = ModelEdit { source: source.clone(), model, files: g.files.into_iter().map(|(p, b)| (p, Blob::from(b))).collect(), missing };
    let info = model_info(&target, &edit);
    // What was made on the old model or on the files this swap brings does not fit it.
    let map = map_for_drops(&state, &vpk);
    let dropped = change(&state, of, |e| {
        let dropped = clear_for_swap(e, &target, &edit.files);
        resync_dropped(e, &vpk, || map.unwrap_or_else(|| events_map(&state, &vpk)), &dropped);
        e.model_edits.insert(target, edit);
        Ok(dropped)
    })?;
    state.previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(ModelReplaced { info, dropped })
}

#[tauri::command]
pub(crate) fn model_edits(state: State<AppState>) -> Vec<ModelEditInfo> {
    state.edits().model_edits.iter().map(|(t, e)| model_info(t, e)).collect()
}

/// Undo model replacements (`None` = all of them), with the edits made on the files they
/// brought. Returns those edits.
#[tauri::command(async)]
pub(crate) fn model_revert<R: tauri::Runtime>(app: tauri::AppHandle<R>, targets: Option<Vec<String>>, state: State<AppState>) -> Result<Vec<Dropped>, String> {
    let of = state.mod_no();
    let layers = held(&state.vpk).clone();
    let map = layers.as_ref().and_then(|l| map_for_drops(&state, l));
    let dropped = change(&state, of, |e| {
        let gone: Vec<(String, ModelEdit)> = match targets {
            Some(t) => t.into_iter().filter_map(|x| e.model_edits.remove(&x).map(|e| (x, e))).collect(),
            None => std::mem::take(&mut e.model_edits).iter().map(|(t, e)| (t.clone(), e.clone())).collect(),
        };
        let mut paths = gone.iter().flat_map(|(t, e)| std::iter::once(t.clone()).chain(e.files.keys().cloned())).collect();
        keep_shared(e, None, &mut paths);
        let dropped = drop_built_on(e, &paths, &Default::default());
        if let Some(layers) = &layers {
            resync_dropped(e, layers, || map.unwrap_or_else(|| events_map(&state, layers)), &dropped);
        }
        Ok(dropped)
    })?;
    state.previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(dropped)
}
