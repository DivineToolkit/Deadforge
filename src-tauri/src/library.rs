//! The mods in the addons folder.

use serde::Serialize;
use tauri::{Emitter, State};

#[cfg(test)]
use super::seams;
use super::{
    addons_dir, backups, deadlock_running, extra, held, is_pak_name, is_same_file, modzip, moves, open_archive, packing, read_opened_again, saves, torn,
    AppState,
};

#[derive(Serialize)]
pub(crate) struct LibraryPak {
    /// Where it is in addons: `pak05_dir.vpk`, or `_disabled/pak05_dir.vpk` when turned off.
    pub(crate) id: String,
    pub(crate) enabled: bool,
    pub(crate) name: String,
    pub(crate) bytes: u64,
    /// Last written, ms since 1970.
    modified: u64,
    /// Its files do not lie together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) torn: Option<torn::Torn>,
}

#[derive(Serialize)]
pub(crate) struct LibraryInfo {
    pub(crate) dir: Option<String>,
    pub(crate) paks: Vec<LibraryPak>,
}

/// The mods in the game's addons folder, newest first. Works without an opened mod: the
/// folder comes from the game VPK path the app remembers, or from where Steam installs it.
#[tauri::command(async)]
pub(crate) fn library_scan(game_vpk: Option<String>, state: State<AppState>) -> Result<LibraryInfo, String> {
    let from_game = game_vpk.map(std::path::PathBuf::from).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir());
    let from_open = open_archive(&state).ok().and_then(|l| addons_dir(&l));
    let from_steam = || {
        let here = std::env::current_dir().ok()?;
        dl_game::guess_game_vpk(&here).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir())
    };
    let Some(dir) = from_game.or(from_open).or_else(from_steam) else {
        return Ok(LibraryInfo { dir: None, paks: vec![] });
    };
    // While a mod is being moved, its files are in two places anyway.
    let still = state.files.try_lock();
    let list = |d: &std::path::Path, enabled: bool| -> Vec<LibraryPak> {
        let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
        rd.filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if !is_pak_name(&name) {
                    return None;
                }
                let m = e.metadata().ok()?;
                let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                let id = if enabled { name.clone() } else { format!("{DISABLED}/{name}") };
                Some(LibraryPak { id, enabled, name, bytes: m.len(), modified, torn: still.as_ref().ok().and_then(|_| torn::look(&dir, &e.path())) })
            })
            .collect()
    };
    let mut paks = list(&dir, true);
    paks.extend(list(&dir.join(DISABLED), false));
    paks.sort_by(|a, b| b.modified.cmp(&a.modified));
    Ok(LibraryInfo { dir: Some(dir.display().to_string()), paks })
}

/// Zip an installed mod (and its `_000` parts), ready to share.
#[tauri::command(async)]
pub(crate) fn library_export(dir: String, id: String, output: String) -> Result<u64, String> {
    let addons = std::path::PathBuf::from(&dir);
    let file = packing::library_pak(&dir, &id)?;
    let folder = file.parent().ok_or("bad path")?.to_path_buf();
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let slot = dl_game::addons::parse_slot(&name).ok_or_else(|| format!("{name}: not a pakNN_dir.vpk the game mounts"))?;
    if let Some(t) = torn::look(&addons, &file) {
        return Err(format!("{name} was not zipped. {}{}", t.text, first_together(&t)));
    }
    let theirs = torn::parts_of_others(&addons, &file, false).map_err(|e| format!("{name} was not zipped. {e}."))?;
    let mut names = pak_files(&folder, &format!("{slot:02}"));
    names.retain(|n| !theirs.contains(&folder.join(n)));
    names.sort();
    if names.iter().any(|n| is_same_file(&folder.join(n), std::path::Path::new(&output))) {
        return Err("pick another file than the mod itself".into());
    }
    let files = names.into_iter().map(|n| match std::fs::File::open(folder.join(&n)) {
        Ok(f) => Ok((n, f)),
        Err(e) => Err(format!("{n}: {e}")),
    });
    modzip::write(std::path::Path::new(&output), files)
}

fn first_together(t: &torn::Torn) -> &'static str {
    if t.ready {
        " Press \"Put it together\" on the mod first."
    } else {
        ""
    }
}

/// Turned-off mods wait here, inside addons (the game only loads `pakNN_dir.vpk` files that
/// sit in addons itself).
pub(crate) const DISABLED: &str = "_disabled";

/// The files that make up pak `NN` in `dir`: `pakNN_dir.vpk` and any `pakNN_000.vpk` parts.
fn pak_files(dir: &std::path::Path, num: &str) -> Vec<String> {
    let pre = format!("pak{num}_");
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.to_ascii_lowercase().starts_with(&pre) && n.to_ascii_lowercase().ends_with(".vpk"))
                .collect()
        })
        .unwrap_or_default()
}

/// Moves all `files`, each from its first path to its second, or none of them.
pub(crate) fn move_all(files: &[(std::path::PathBuf, std::path::PathBuf)]) -> Result<(), String> {
    for (n, (from, to)) in files.iter().enumerate() {
        #[cfg(test)]
        seams::step();
        if let Err(e) = moves::move_new(from, to) {
            let name = from.file_name().unwrap_or_default().to_string_lossy();
            return Err(format!("could not move {name}: {}. {}", moves::why(&e), told_back(&move_back(&files[..n]))));
        }
    }
    #[cfg(test)]
    seams::step();
    Ok(())
}

/// Takes the move of `files` back. Returns those that could not be moved back, where they are now.
fn move_back(files: &[(std::path::PathBuf, std::path::PathBuf)]) -> Vec<std::path::PathBuf> {
    files.iter().rev().filter(|(from, to)| moves::move_new(to, from).is_err()).map(|(_, to)| to.clone()).collect()
}

fn told_back(stay: &[std::path::PathBuf]) -> String {
    let Some(stay) = backups::listing(stay) else { return "The mod is where it was".into() };
    format!("These files were moved already and could not be moved back: {stay}. Close the program that has them open, then look at the mod in the Library: it says what lies where")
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
) -> Result<Toggled, String> {
    // No test touches the folder of a real game.
    if cfg!(not(test)) && deadlock_running() {
        return Err("Deadlock is running: close it first, it holds the mods open.".into());
    }
    let addons = std::path::PathBuf::from(&dir);
    #[cfg(test)]
    seams::not_the_games(&addons);
    let off = addons.join(DISABLED);
    let name = id.rsplit('/').next().unwrap_or(&id).to_string();
    if !is_pak_name(&name) {
        return Err(format!("{name} is not a pak file"));
    }
    let num = name[3..5].to_string();
    let (from, to) = if enable { (off.clone(), addons.clone()) } else { (addons.clone(), off.clone()) };
    let _one = held(&state.files);
    let was = from.join(&name);
    // The page may show a mod that another program took away since.
    if !was.is_file() {
        return Err(format!("{id}: not found in the addons folder"));
    }
    let open = open_archive(&state).ok().filter(|l| backups::same_place(&backups::opened_path(&state, l), &was));
    let what = if enable { "on" } else { "off" };
    if open.is_some_and(|l| held(&state.replaced).is_some() && !backups::in_one_file(l.top())) {
        return Err(format!(
            "{name} was not turned {what}: you have it open, it comes in several files, and your pack lies over it. Open it again, then turn it {what}."
        ));
    }
    std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    if let Some(t) = torn::look(&addons, &was) {
        return Err(format!("{name} was not turned {what}. {}{}", t.text, first_together(&t)));
    }
    let theirs = torn::parts_of_others(&addons, &was, true).map_err(|e| format!("{name} was not turned {what}. {e}."))?;
    // Also by a part alone: it may belong to a backup.
    let taken = |n: &str| !pak_files(&to, n).is_empty();
    let new_num = if !taken(&num) { num.clone() } else { (1..=99).map(|n| format!("{n:02}")).find(|n| !taken(n)).ok_or("no free pak number left")? };
    let own = pak_files(&from, &num).into_iter().filter(|f| !theirs.contains(&from.join(f)));
    let files: Vec<_> = own.map(|f| (from.join(&f), to.join(format!("pak{new_num}{}", &f[5..])))).collect();
    move_all(&files).map_err(|e| format!("{name} was not turned {what}: Deadforge {e}."))?;
    let new_name = format!("pak{new_num}_dir.vpk");
    let now = to.join(&new_name);
    let save = saves::sum(&extra::save_dir_for(&was));
    let open = follow(&state, &was, &now).map_err(|e| {
        let stay = move_back(&files);
        // Where its list is, there the mod is.
        if stay.contains(&now) {
            // A save that is there already is weighed when the mod is opened: it can be read then.
            if !extra::save_dir_for(&now).exists() {
                let _ = extra::save_goes_along(&was, &now);
            }
            let there = backups::listing(&stay).unwrap_or_default();
            return format!("{name} is turned {what}, but it could not be read there ({e}), and these files could not be moved back: {there}. Close the program that has them open.");
        }
        format!("{name} was not turned {what}: it could not be read after the move ({e}). {}.", told_back(&stay))
    })?;
    // Before the save is there, so no other window takes it in between.
    if open {
        extra::hold_moved(&state, &now);
    }
    let along = extra::save_goes_along(&was, &now);
    if open {
        extra::save_moved(&state, save, &now);
        let _ = app.emit("mod-moved", now.display().to_string());
    }
    along.map_err(|e| format!("{name} was moved to {new_name}, but not its saved changes: {e}"))?;
    let moved = format!("Turned {what}. {}", torn::moved(&files));
    Ok(Toggled { id: if enable { new_name } else { format!("{DISABLED}/{new_name}") }, moved })
}

/// Moves the files of a mod that lies in two places together, as `library_scan` told. Returns what was moved.
#[tauri::command(async)]
pub(crate) fn library_put_together(dir: String, id: String, state: State<AppState>) -> Result<String, String> {
    if cfg!(not(test)) && deadlock_running() {
        return Err("Deadlock is running: close it first, it holds the mods open.".into());
    }
    let pak = packing::library_pak(&dir, &id)?;
    let _one = held(&state.files);
    torn::put_together(std::path::Path::new(&dir), &pak)
}

/// The file at `was` is at `now`: when it is the open mod, the edits go on there. False when it is not.
pub(crate) fn follow(state: &AppState, was: &std::path::Path, now: &std::path::Path) -> Result<bool, String> {
    let open = follow_open(state, was, now)?;
    let mut packed = held(&state.packed);
    let old = packed.keys().find(|p| backups::same_place(p, was)).cloned();
    if let Some(w) = old.and_then(|p| packed.remove(&p)) {
        packed.insert(now.to_path_buf(), w);
    }
    Ok(open)
}

fn follow_open(state: &AppState, was: &std::path::Path, now: &std::path::Path) -> Result<bool, String> {
    loop {
        let Some(cur) = held(&state.vpk).clone() else { return Ok(false) };
        if !backups::same_place(&backups::opened_path(state, &cur), was) {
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
