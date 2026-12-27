// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

mod ability_data;
mod animations;
mod backups;
mod browse;
mod cache;
#[cfg(test)]
mod command_golden;
#[cfg(test)]
mod creator_tests;
mod effect;
mod effect_build;
mod effect_copy;
mod effect_edit;
mod effect_names;
mod effect_pieces;
mod error;
mod extra;
mod game;
#[cfg(test)]
mod golden;
mod images;
mod install;
#[cfg(test)]
mod install_tests;
mod jobs;
mod library;
mod logging;
mod modzip;
mod moves;
mod packing;
mod particle_edit;
mod physics;
mod previews;
mod recolor;
mod saves;
#[cfg(test)]
mod seam_tests;
#[cfg(test)]
mod seams;
mod select;
mod state;
mod stock;
#[cfg(test)]
mod store_tests;
mod textures;
mod torn;
mod viewer;
mod voice;

use dl_images::material::color_texture as material_color_texture;
use dl_voice::EventsMap;
use dl_workspace::{Blob, Kind, Shared, View};
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;
use tauri::{Emitter, Manager, State};

#[cfg(test)]
use animations::{clip_files, neck_data, placed_copy_name, read_skeleton, repair_menu_cameras, retune_physics, template_clip};
use animations::{clips_of_model, ClipFiles};
use browse::is_same_file;
#[cfg(test)]
use browse::open_mod;
#[cfg(test)]
use dl_images::material::picture_textures as material_picture_textures;
#[cfg(test)]
use dl_model::phys_add;
use game::{vpk_signature, Signature};
use install::{addons_dir, deadlock_running, is_pak_name, stamp, Packed, Stamp};
#[cfg(test)]
use install::{keep_backup, write_pack, FAIL_READBACK};
#[cfg(test)]
use library::{follow, library_export};
use library::{move_all, DISABLED};
#[cfg(test)]
use particle_edit::{Recolor, VfxEdit};
use recolor::VfxApplied;
#[cfg(test)]
use state::LEFT;
use state::{
    change, edited, files, held, open_archive, put, view, view_of, AnimEdit, AppState, EditCounts, Edits, MatEdit, ModelEdit, TexEdit, Voices, VpkResolver,
};
#[cfg(test)]
use textures::{material_patch, opaque_users_refusal, revert_textures, store_patch};
use viewer::{prepare, Prepared};
use voice::{archive_changed, clear_voice, events_map, follow_voice_events, is_zero, keep_voices, load_saved, playable, rebuild_all_events, Clips};
#[cfg(test)]
use voice::{spread_seed, sync_voice_events};

/// The app's own folder in `%APPDATA%` or `%LOCALAPPDATA%`.
fn app_folder(var: &str) -> std::path::PathBuf {
    let dir = std::env::var_os(var).map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Deadforge");
    #[cfg(test)]
    seams::in_a_sandbox(&dir);
    dir
}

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
    fn open(path: &str) -> Result<Self, String> {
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

    fn models(&self) -> Vec<String> {
        match self {
            ModelSource::Vpk(v) => v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).map(|e| e.path().to_owned()).collect(),
            ModelSource::Loose { model, .. } => vec![model.clone()],
        }
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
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
fn model_sources(source: String) -> Result<Vec<String>, String> {
    let s = ModelSource::open(&source)?;
    let mut m = s.models();
    m.sort();
    if m.is_empty() {
        return Err("no models (.vmdl_c) in that file".into());
    }
    Ok(m)
}

#[derive(Serialize, Clone)]
struct ModelEditInfo {
    target: String,
    source: String,
    model: String,
    /// Files brought along (the model included) and their total size.
    files: usize,
    bytes: u64,
    /// Files the new model needs that nobody has: it may show pink or not at all for those.
    missing: Vec<String>,
}

/// An edit dropped because the file it was made on was swapped or the swap reverted.
#[derive(Serialize)]
struct Dropped {
    /// `voice`, `particle`, `model` (an older swap), `texture`, `material`, `graph`, `clip` or `physics`.
    kind: &'static str,
    path: String,
}

/// What `model_replace` did: the swap, and the edits made on the files it replaced.
#[derive(Serialize)]
struct ModelReplaced {
    #[serde(flatten)]
    info: ModelEditInfo,
    dropped: Vec<Dropped>,
}

/// Drops the pictures, graphs, clips, repairs and physics made on `paths`, the files a swap
/// brings or brought, and the voice and particle edits the new swap hides under `brings`.
/// Returns them in pack order.
fn drop_built_on(e: &mut Edits, paths: &std::collections::BTreeSet<String>, brings: &std::collections::BTreeSet<String>) -> Vec<Dropped> {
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
fn clear_for_swap(e: &mut Edits, target: &str, files: &std::collections::BTreeMap<String, Blob>) -> Vec<Dropped> {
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
fn resync_dropped(e: &mut Edits, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>, dropped: &[Dropped]) {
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
fn model_replace<R: tauri::Runtime>(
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
fn model_edits(state: State<AppState>) -> Vec<ModelEditInfo> {
    state.edits().model_edits.iter().map(|(t, e)| model_info(t, e)).collect()
}

/// Undo model replacements (`None` = all of them), with the edits made on the files they
/// brought. Returns those edits.
#[tauri::command(async)]
fn model_revert<R: tauri::Runtime>(app: tauri::AppHandle<R>, targets: Option<Vec<String>>, state: State<AppState>) -> Result<Vec<Dropped>, String> {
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

/// Reads the opened mod again from `path`, under its edits. False when another mod was opened meanwhile.
fn read_opened_again(state: &AppState, cur: &Arc<Layers>, path: &std::path::Path) -> Result<bool, String> {
    let top = state.game.opened(path).map_err(|e| e.to_string())?;
    let base = state.game.under(cur);
    {
        let mut g = held(&state.vpk);
        if !g.as_ref().is_some_and(|x| Arc::ptr_eq(x, cur)) {
            return Ok(false);
        }
        *g = Some(Arc::new(Layers::shared(top, base)));
        *held(&state.replaced) = None;
    }
    archive_changed(state);
    state.previews.clear();
    Ok(true)
}

/// The opened VPK on disk as the watcher last saw it.
#[derive(Default)]
struct Watch {
    last: Option<(std::path::PathBuf, Signature)>,
    pending: Option<Signature>,
}

impl Watch {
    /// One look at the opened file: when another program rewrote it, reads it again and returns its path.
    fn look(&mut self, state: &AppState) -> Option<std::path::PathBuf> {
        let Some(cur) = held(&state.vpk).clone() else {
            self.last = None;
            return None;
        };
        let path = backups::opened_path(state, &cur);
        let sig = vpk_signature(&path)?;
        match &self.last {
            Some((p, s)) if *p == path && *s == sig => return None,
            Some((p, _)) if *p == path => {}
            _ => {
                self.last = Some((path, sig));
                self.pending = None;
                return None;
            }
        }
        // Changed: wait until the writer is done (same signature twice in a row).
        if self.pending.as_ref() != Some(&sig) {
            self.pending = Some(sig);
            return None;
        }
        self.pending = None;
        // Our own pack of this mod: what is shown is the same.
        if held(&state.packed).iter().any(|(p, w)| w.mine && w.stamp == stamp(&path) && is_same_file(p, &path)) {
            self.last = Some((path, sig));
            return None;
        }
        // Turned off or packed since: the next look.
        let _one = held(&state.files);
        if backups::opened_path(state, &cur) != path || vpk_signature(&path).as_ref() != Some(&sig) {
            return None;
        }
        // Half-written: the next look.
        let read = read_opened_again(state, &cur, &path).ok()?;
        self.last = read.then(|| (path.clone(), sig));
        read.then_some(path)
    }
}

/// Watch the opened VPK on disk and tell the windows when it was read again (the model viewer reloads itself).
fn watch_opened_vpk<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    let mut watch = Watch::default();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(800));
        if let Some(path) = watch.look(&app.state::<AppState>()) {
            let _ = app.emit("vpk-changed", path.to_string_lossy().to_string());
            let _ = app.emit_to("viewer", "textures-changed", ());
        }
    }
}

/// The page has changes it has not applied yet, or no longer has.
#[tauri::command]
fn page_pending(on: bool, state: State<AppState>) {
    state.page_pending.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Closing the main window now may lose work, also that of a change still running: the page then looks closer.
fn has_unsaved(state: &AppState) -> bool {
    held(&state.history.steps).dirty() || state.page_pending.load(std::sync::atomic::Ordering::Relaxed)
}

/// The page asked what to do with the changes: end the app.
#[tauri::command]
fn quit<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    app.exit(0);
}

/// The app as it runs: plugins, state, watcher, every command and the window rules.
fn app<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(images::SCHEME, |ctx, req, out| images::serve(ctx.app_handle().clone(), req.uri().to_string(), out))
        .manage(AppState::default())
        .manage(jobs::Jobs::default())
        .setup(|app| {
            let h = app.handle().clone();
            std::thread::spawn(move || watch_opened_vpk(h));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cache::cache_info,
            cache::cache_start,
            cache::cache_stop,
            cache::cache_delete,
            cache::cache_folder,
            cache::cache_model_next,
            cache::cache_model_put,
            cache::model_thumb_kept,
            physics::phys_read,
            physics::phys_preview,
            physics::phys_bones,
            physics::phys_models,
            physics::phys_apply,
            physics::phys_revert,
            physics::phys_edits,
            recolor::vfx_heat,
            physics::phys_clips,
            physics::phys_clip_glb,
            library::library_scan,
            library::library_toggle,
            library::library_put_together,
            install::start_game,
            browse::open_vpk,
            browse::set_game_vpk,
            browse::search_vpk,
            browse::list_dir,
            browse::extract_entries,
            textures::preview_texture,
            images::picture_url,
            viewer::model_open,
            viewer::model_glb,
            viewer::model_clip_glb,
            viewer::open_viewer_window,
            viewer::viewer_target,
            voice::voice_open,
            voice::voice_set_scope,
            voice::voice_search,
            voice::voice_audio,
            voice::voice_replace,
            voice::voice_revert,
            voice::voice_edits,
            voice::voice_mute_clips,
            voice::voice_mute_matching,
            voice::voice_tree,
            voice::voice_revert_matching,
            voice::voice_replace_spread,
            voice::voice_stage_file,
            voice::voice_save_clip,
            install::pack_vpk,
            recolor::vfx_scan,
            recolor::vfx_list,
            recolor::vfx_raw,
            recolor::vfx_apply,
            recolor::vfx_edits,
            recolor::vfx_hide,
            install::export_dmm,
            install::open_kofi,
            viewer::model_preview,
            viewer::model_preview_glb,
            browse::vpk_overview,
            extra::extractor_preview,
            extra::extractor_glb,
            extra::extractor_image,
            library::library_export,
            recolor::vfx_revert,
            effect_copy::ability_effect_own,
            ability_data::ability_effect_set,
            ability_data::ability_previews,
            effect_names::pack_unplayed,
            textures::texture_alpha,
            textures::texture_image,
            textures::texture_edits,
            textures::texture_cards,
            textures::texture_revert,
            animations::anim_heroes,
            animations::anim_graphs,
            animations::anim_graph,
            animations::anim_clips,
            animations::anim_soften,
            animations::anim_loop,
            animations::anim_swap,
            animations::anim_revert,
            viewer::viewer_take_clip,
            viewer::model_prepare,
            install::game_addons,
            install::test_in_game,
            backups::backup_restore,
            backups::backups_free,
            jobs::cancel_job,
            viewer::model_opening_glb,
            model_sources,
            model_replace,
            model_edits,
            model_revert,
            extra::edit_state,
            extra::undo_checkpoint,
            extra::undo_discard,
            extra::undo,
            extra::edits_save,
            extra::edits_start_here,
            extra::aside_bring_back,
            extra::edits_load,
            extra::sounds_list,
            extra::sounds_mkdir,
            extra::sounds_import,
            extra::sounds_add,
            extra::sounds_delete,
            extra::sounds_move,
            extra::sounds_rename,
            extra::sounds_read,
            extra::hero_names,
            previews::preview_place,
            select::select_heroes,
            select::select_text,
            select::hero_title_set,
            select::hero_name_set,
            select::title_fonts,
            select::title_draw,
            select::svg_read,
            extra::image_list,
            extra::extractor_open,
            extra::extractor_models,
            extra::extractor_export,
            packing::image_png,
            packing::image_save,
            packing::images_save,
            packing::extract_vpk,
            packing::extract_folder,
            packing::edited_paths,
            packing::library_extract,
            packing::library_vpk,
            packing::library_reveal,
            packing::open_link,
            packing::extractor_vpk,
            packing::model_thumb_glb,
            packing::dir_samples,
            extra::redo,
            effect::effect_list,
            effect::effect_open,
            effect::effect_open_together,
            effect::effect_open_still,
            effect::recolor::effect_recolor_open,
            effect::recolor::effect_recolor_tree,
            effect::effect_tree,
            effect::effect_index,
            effect::effect_edited_files,
            effect::effect_abilities,
            effect::effect_stop,
            effect::effect_frames,
            effect::effect_change,
            effect::effect_texture,
            effect::effect_model,
            effect::effect_hero,
            effect::effect_close,
            effect_edit::effect_edit_open,
            effect_edit::effect_edit_fields,
            effect_edit::effect_edit_apply,
            effect_edit::effect_edit_revert,
            effect_edit::effect_edit_replay,
            effect_edit::effect_edit_new_parts,
            effect_edit::effect_edit_part_fields,
            effect_edit::effect_edit_part,
            effect_edit::effect_edit_first_ops,
            effect_edit::effect_edit_place_ops,
            effect_edit::effect_edit_plain_textures,
            effect_edit::effect_edit_shapes,
            effect_build::effect_new,
            effect_build::effect_delete,
            effect_build::effect_slots,
            effect_build::effect_put_check,
            effect_build::effect_put,
            effect_build::effect_put_alone,
            effect_pieces::piece_save,
            effect_pieces::piece_list,
            effect_pieces::piece_delete,
            effect_copy::effect_edit_own,
            effect_copy::effect_edit_duplicate,
            effect_copy::effect_edit_borrow,
            effect_copy::effect_edit_borrow_plan,
            page_pending,
            quit
        ])
        .on_window_event(|window, event| {
            // Closing the viewer only hides it: the next model opens without a new window.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "viewer" {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                // The page asks first, then calls `quit`.
                if window.label() == "main" && has_unsaved(&window.state::<AppState>()) {
                    api.prevent_close();
                    let _ = window.emit_to("main", "close-asked", ());
                    return;
                }
            }
            if let tauri::WindowEvent::Destroyed = event {
                match window.label() {
                    // Closing the viewer frees the open model.
                    "viewer" => {
                        let state = window.state::<AppState>();
                        let mut v = held(&state.viewer);
                        (v.model, v.target) = (None, None);
                    }
                    // Closing the main window quits, even if the viewer is still open.
                    "main" => window.app_handle().exit(0),
                    _ => {}
                }
            }
        })
}

fn main() {
    let context = tauri::generate_context!();
    // Before the window makes its folder.
    backups::begin(std::path::Path::new(""), extra::never_ran(&context.config().identifier));
    logging::start(&app_folder("APPDATA").join("logs"));
    modzip::clean_up();
    std::thread::spawn(packing::clean_up);
    app(tauri::Builder::default()).run(context).expect("error while running Deadforge");
}
