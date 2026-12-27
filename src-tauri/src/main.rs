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
mod models;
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
use dl_workspace::{Blob, Kind, View};
use s2_vpk::Layers;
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
#[cfg(test)]
use dl_voice::EventsMap;
use game::{vpk_signature, Signature};
use install::{addons_dir, deadlock_running, is_pak_name, stamp, Packed, Stamp};
#[cfg(test)]
use install::{keep_backup, write_pack, FAIL_READBACK};
#[cfg(test)]
use library::{follow, library_export};
use library::{move_all, DISABLED};
#[cfg(test)]
use models::{clear_for_swap, drop_built_on, resync_dropped, Dropped};
#[cfg(test)]
use particle_edit::{Recolor, VfxEdit};
use recolor::VfxApplied;
#[cfg(test)]
use s2_vpk::VpkArchive;
#[cfg(test)]
use state::LEFT;
use state::{change, edited, held, open_archive, put, view, view_of, AnimEdit, AppState, EditCounts, Edits, MatEdit, ModelEdit, TexEdit, Voices, VpkResolver};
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
            models::model_sources,
            models::model_replace,
            models::model_edits,
            models::model_revert,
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
