//! Replacing models, and what a replaced model takes with it. What a swap brings is found in `dl_model::model_swap`.

use dl_model::model_swap;
use dl_voice::EventsMap;
use dl_workspace::{Blob, Shared};
use s2_vpk::Layers;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::run_blocking;
use super::{change, events_map, follow_voice_events, held, open_archive, AppState, Clips, Edits, MatEdit, ModelEdit};

/// The models a VPK (or a loose `.vmdl_c`) offers as a replacement.
#[tauri::command]
pub(crate) async fn model_sources(source: String) -> Result<Vec<String>, AppError> {
    run_blocking(move || model_swap::sources(&source)).await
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
#[tauri::command]
pub(crate) async fn model_replace<R: Runtime>(app: AppHandle<R>, target: String, source: String, model: Option<String>) -> Result<ModelReplaced, AppError> {
    run_blocking(move || {
        let done = replace(&app.state(), target, source, model)?;
        shown_again(&app);
        Ok::<_, AppError>(done)
    })
    .await
}

fn replace(state: &State<AppState>, target: String, source: String, model: Option<String>) -> Result<ModelReplaced, AppError> {
    let of = state.mod_no();
    let vpk = open_archive(state)?;
    let new = model_swap::swap(&source, model, &target, |p| vpk.contains(p))?;
    let files = new.files.into_iter().map(|(p, b)| (p, Blob::from(b))).collect();
    let edit = ModelEdit { source, model: new.model, files, missing: new.missing };
    let info = model_info(&target, &edit);
    // What was made on the old model or on the files this swap brings does not fit it.
    let map = map_for_drops(state, &vpk);
    let dropped = change(state, of, |e| {
        let dropped = clear_for_swap(e, &target, &edit.files);
        resync_dropped(e, &vpk, || map.unwrap_or_else(|| events_map(state, &vpk)), &dropped);
        e.model_edits.insert(target, edit);
        Ok(dropped)
    })?;
    Ok(ModelReplaced { info, dropped })
}

/// Models built before the change are old, and the viewer draws its own again.
fn shown_again<R: Runtime>(app: &AppHandle<R>) {
    app.state::<AppState>().previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
}

#[tauri::command]
pub(crate) fn model_edits(state: State<AppState>) -> Vec<ModelEditInfo> {
    state.edits().model_edits.iter().map(|(t, e)| model_info(t, e)).collect()
}

/// Undo model replacements (`None` = all of them), with the edits made on the files they
/// brought. Returns those edits.
#[tauri::command]
pub(crate) async fn model_revert<R: Runtime>(app: AppHandle<R>, targets: Option<Vec<String>>) -> Result<Vec<Dropped>, AppError> {
    run_blocking(move || {
        let dropped = revert(&app.state(), targets)?;
        shown_again(&app);
        Ok::<_, AppError>(dropped)
    })
    .await
}

fn revert(state: &State<AppState>, targets: Option<Vec<String>>) -> Result<Vec<Dropped>, AppError> {
    let of = state.mod_no();
    let layers = held(&state.vpk).clone();
    let map = layers.as_ref().and_then(|l| map_for_drops(state, l));
    let dropped = change(state, of, |e| {
        let gone: Vec<(String, ModelEdit)> = match targets {
            Some(t) => t.into_iter().filter_map(|x| e.model_edits.remove(&x).map(|e| (x, e))).collect(),
            None => std::mem::take(&mut e.model_edits).iter().map(|(t, e)| (t.clone(), e.clone())).collect(),
        };
        let mut paths = gone.iter().flat_map(|(t, e)| std::iter::once(t.clone()).chain(e.files.keys().cloned())).collect();
        keep_shared(e, None, &mut paths);
        let dropped = drop_built_on(e, &paths, &Default::default());
        if let Some(layers) = &layers {
            resync_dropped(e, layers, || map.unwrap_or_else(|| events_map(state, layers)), &dropped);
        }
        Ok(dropped)
    })?;
    Ok(dropped)
}

#[cfg(test)]
mod tests {
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{error, open, Files};
    use serde_json::json;

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        let h = Harness::new();
        let replace = |target: &str, source: &str| error(h.call("model_replace", json!({ "target": target, "source": source })));
        assert_eq!(replace("m/a.txt", "none.txt"), "no VPK open");
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        h.take_events();
        assert_eq!(replace("m/a.txt", "none.txt"), "only models (.vmdl_c) can be replaced here");
        assert_eq!(replace("m/a.vmdl_c", "none.txt"), "pick a compiled model (.vmdl_c) or a VPK");
        assert_eq!(replace("m/a.vmdl_c", "none.vmdl_c"), "none.vmdl_c: file not found");
        assert_eq!(error(h.call("model_sources", json!({ "source": "none.txt" }))), "pick a compiled model (.vmdl_c) or a VPK");
        assert_eq!(h.call("model_edits", json!({})).ok(), &json!([]));
        assert_eq!(h.call("model_revert", json!({ "targets": ["m/a.vmdl_c"] })).ok(), &json!([]));
    }
}
