//! The mods in the addons folder.

use std::path::{Path, PathBuf};

use dl_addons::{same_place, told_back, Addons, LibraryPak, Notes};
use serde::Serialize;
use tauri::{Emitter, State};

use super::error::AppError;
#[cfg(test)]
use super::seams;
use super::{addons_dir, backups, deadlock_running, extra, held, is_same_file, modzip, open_archive, read_opened_again, saves, AppState};

#[derive(Serialize)]
pub(crate) struct LibraryInfo {
    pub(crate) dir: Option<String>,
    pub(crate) paks: Vec<LibraryPak>,
}

/// The app's own notes on the packs it put in addons.
struct OurNotes;

impl Notes for OurNotes {
    fn under(&self, pak: &Path) -> Vec<PathBuf> {
        backups::near(&extra::save_dir_for(pak), pak)
    }

    #[cfg(test)]
    fn step(&self) {
        seams::step();
    }
}

fn addons(dir: impl Into<PathBuf>) -> Addons<'static> {
    Addons::new(dir, &OurNotes)
}

/// Fails while Deadlock runs. No test touches the folder of a real game.
fn may_move(_dir: &str) -> Result<(), AppError> {
    #[cfg(test)]
    seams::not_the_games(Path::new(_dir));
    if cfg!(not(test)) && deadlock_running() {
        return Err("Deadlock is running: close it first, it holds the mods open.".into());
    }
    Ok(())
}

/// The mods in the game's addons folder, newest first. Works without an opened mod: the
/// folder comes from the game VPK path the app remembers, or from where Steam installs it.
#[tauri::command(async)]
pub(crate) fn library_scan(game_vpk: Option<String>, state: State<AppState>) -> Result<LibraryInfo, AppError> {
    let from_game = game_vpk.map(PathBuf::from).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir());
    let from_open = || open_archive(&state).ok().and_then(|l| addons_dir(&l));
    let from_steam = || {
        let here = std::env::current_dir().ok()?;
        dl_game::guess_game_vpk(&here).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir())
    };
    let Some(dir) = from_game.or_else(from_open).or_else(from_steam) else {
        return Ok(LibraryInfo { dir: None, paks: vec![] });
    };
    let still = state.files.try_lock();
    let paks = addons(&dir).scan(still.is_ok());
    Ok(LibraryInfo { dir: Some(dir.display().to_string()), paks })
}

/// Zip an installed mod (and its `_000` parts), ready to share.
#[tauri::command(async)]
pub(crate) fn library_export(dir: String, id: String, output: String) -> Result<u64, AppError> {
    let files = addons(dir).files_of(&id)?;
    let output = Path::new(&output);
    if files.iter().any(|f| is_same_file(f, output)) {
        return Err(AppError::user("pick another file than the mod itself"));
    }
    let files = files.into_iter().map(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        std::fs::File::open(&p).map_err(|e| format!("{name}: {e}")).map(|f| (name, f))
    });
    Ok(modzip::write(output, files)?)
}

/// What a switch did: the mod's new library id, and which files went where.
#[derive(Serialize)]
pub(crate) struct Toggled {
    pub(crate) id: String,
    pub(crate) moved: String,
}

/// Turn a mod off (move it to addons/_disabled) or on (move it back, to its old number when
/// that is free, else the first free one). The open mod stays open.
#[tauri::command(async)]
pub(crate) fn library_toggle<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    dir: String,
    id: String,
    enable: bool,
    state: State<AppState>,
) -> Result<Toggled, AppError> {
    may_move(&dir)?;
    let addons = addons(dir);
    let what = if enable { "on" } else { "off" };
    let _one = held(&state.files);
    let was = addons.before_switch(&id, enable)?;
    let name = was.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let open = open_archive(&state).ok().filter(|l| same_place(&backups::opened_path(&state, l), &was));
    if open.is_some_and(|l| held(&state.replaced).is_some() && !backups::in_one_file(l.top())) {
        return Err(AppError::refused(format!(
            "{name} was not turned {what}: you have it open, it comes in several files, and your pack lies over it. Open it again, then turn it {what}."
        )));
    }
    let moved = addons.switch(&id, enable)?;
    let now = &moved.now;
    let save = saves::sum(&extra::save_dir_for(&was));
    let open = follow(&state, &was, now).map_err(|e| {
        let stay = moved.undo();
        // Where its list is, there the mod is.
        if stay.contains(now) {
            // A save that is there already is weighed when the mod is opened: it can be read then.
            if !extra::save_dir_for(now).exists() {
                let _ = extra::save_goes_along(&was, now);
            }
            let there = backups::listing(&stay).unwrap_or_default();
            return format!("{name} is turned {what}, but it could not be read there ({e}), and these files could not be moved back: {there}. Close the program that has them open.");
        }
        format!("{name} was not turned {what}: it could not be read after the move ({e}). {}.", told_back(&stay))
    })?;
    // Before the save is there, so no other window takes it in between.
    if open {
        extra::hold_moved(&state, now);
    }
    let along = extra::save_goes_along(&was, now);
    if open {
        extra::save_moved(&state, save, now);
        let _ = app.emit("mod-moved", now.display().to_string());
    }
    along.map_err(|e| format!("{name} was moved to {}, but not its saved changes: {e}", now.file_name().unwrap_or_default().to_string_lossy()))?;
    Ok(Toggled { moved: format!("Turned {what}. {}", moved.moved()), id: moved.id })
}

/// Moves the files of a mod that lies in two places together, as `library_scan` told. Returns what was moved.
#[tauri::command(async)]
pub(crate) fn library_put_together(dir: String, id: String, state: State<AppState>) -> Result<String, AppError> {
    may_move(&dir)?;
    let addons = addons(dir);
    let _one = held(&state.files);
    Ok(addons.put_together(&addons.mod_at(&id)?)?)
}

/// The file at `was` is at `now`: when it is the open mod, the edits go on there. False when it is not.
pub(crate) fn follow(state: &AppState, was: &Path, now: &Path) -> Result<bool, String> {
    let open = follow_open(state, was, now)?;
    let mut packed = held(&state.packed);
    let old = packed.keys().find(|p| same_place(p, was)).cloned();
    if let Some(w) = old.and_then(|p| packed.remove(&p)) {
        packed.insert(now.to_path_buf(), w);
    }
    Ok(open)
}

fn follow_open(state: &AppState, was: &Path, now: &Path) -> Result<bool, String> {
    loop {
        let Some(cur) = held(&state.vpk).clone() else { return Ok(false) };
        if !same_place(&backups::opened_path(state, &cur), was) {
            return Ok(false);
        }
        if let Some(r) = held(&state.replaced).as_mut() {
            // What is shown is its backup, which stays where it is.
            r.opened = now.to_path_buf();
            return Ok(true);
        }
        if read_opened_again(state, &cur, now)? {
            return Ok(true);
        }
    }
}
