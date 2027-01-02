//! Undo / save of edits, hero names and the image (icon / HUD) list. Beside it: the sound library and
//! the model extractor.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use dl_heroes::names::{english_names, game_names, names_in};
use dl_images::list::{images, ImageEntry};
use dl_workspace::Kind;
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::run_blocking;
use super::{backups, clear_voice, events_map, held, is_pak_name, load_saved, open_archive, rebuild_all_events, saves, view_of, AppState, Edits, DISABLED};

mod extractor;
mod sounds;

pub(crate) use extractor::*;
pub(crate) use sounds::*;

// ---- Undo -----------------------------------------------------------------------------------

/// A model's details and mesh.
type Preview = Arc<(dl_preview::SessionSummary, Vec<u8>)>;

/// Undo history and whether there are changes not yet saved.
#[derive(Default)]
pub struct History {
    /// Undo and redo steps (30 kept) and the unsaved mark.
    pub steps: Mutex<dl_workspace::History<Edits>>,
    /// The edits as they were last saved or loaded; none at first.
    clean: Mutex<Edits>,
    /// The blob names of the last save, so a blob saved before is not hashed again.
    pub names: Mutex<saves::Names>,
    /// The save on disk was loaded or written since the mod was opened, so writing over it loses nothing.
    pub save_known: AtomicBool,
    /// The saved changes this window has, so no other running Deadforge reads or writes them.
    hold: Mutex<Option<(PathBuf, Arc<std::fs::File>)>>,
    /// Counts the saves that were loaded.
    lines: AtomicU64,
    /// The `line` of the edits in the save on disk: writing others over it would lose them.
    saved_line: AtomicU64,
    /// The creator starts from the opened pack as it is: the next save moves the save on disk aside.
    pub start_here: AtomicBool,
    /// What the save on disk finds in these layers of the mod.
    found: Mutex<Option<(std::sync::Weak<Layers>, Found)>>,
    /// The files under the edits changed since the mod was opened, so events files in older steps are out of date.
    pub archive_changed: AtomicBool,
    /// The game VPK the model extractor shows, which need not be the one under the opened mod.
    pub extractor: Mutex<Option<Arc<Layers>>>,
    /// Extractor previews built lately (path, details, mesh), newest last.
    pub ex_cache: Mutex<Vec<(String, Preview)>>,
}

/// An older step as it is put back: its events files follow the archive there is now.
fn restored(s: &AppState, mut v: Edits) -> Edits {
    if s.history.archive_changed.load(Ordering::Relaxed) {
        if let Some(l) = held(&s.vpk).clone() {
            rebuild_all_events(&mut v, &l, || events_map(s, &l));
        }
    }
    s.previews.clear();
    v
}

#[derive(Serialize)]
pub struct EditState {
    /// Edits waiting to be packed.
    edits: usize,
    /// The same by kind; left out with none. Home lists these.
    #[serde(skip_serializing_if = "Option::is_none")]
    counts: Option<crate::EditCounts>,
    /// Changes since the last save.
    dirty: bool,
    /// What Ctrl+Z would undo next.
    undo: Option<String>,
    redo: Option<String>,
    /// A save exists for the opened VPK.
    saved: bool,
    /// That save was neither loaded nor written since the mod was opened: saving now would replace it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unloaded_save: bool,
    /// The save was made on another file of this name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    other_mod: bool,
    /// The opened file is a pack this app installed, and its changes are neither restored nor saved anew.
    #[serde(skip_serializing_if = "Option::is_none")]
    own_pack: Option<backups::OwnPack>,
    /// The next save moves that save aside instead of replacing it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    start_here: bool,
}

#[derive(Clone)]
struct Found {
    other_mod: bool,
    own_pack: Option<backups::OwnPack>,
}

/// What the save for `opened`, if any, finds in the file of `layers`. Looked up once per file.
fn found(s: &AppState, layers: &Arc<Layers>, opened: &Path) -> Found {
    let mut known = held(&s.history.found);
    if let Some((_, f)) = known.as_ref().filter(|(l, _)| l.as_ptr() == Arc::as_ptr(layers)) {
        return f.clone();
    }
    let dir = save_dir_for(opened);
    let fits = saves::made_on(&dir).map(|m| backups::fits(&dir, &m, layers.top(), opened));
    let empty = saves::count(&dir) == Some(0);
    let own_pack = backups::own_pack(&dir, fits.as_ref(), empty, layers.top(), opened);
    let f = Found { other_mod: matches!(fits, Some(backups::Fits::No)), own_pack };
    *known = Some((Arc::downgrade(layers), f.clone()));
    f
}

/// A save for the mod opened as `opened` that was neither loaded nor written since.
pub fn has_unloaded_save(s: &AppState, opened: &Path) -> bool {
    !s.history.save_known.load(Ordering::Relaxed) && save_dir_for(opened).join("manifest.json").is_file()
}

pub fn edit_state_of(s: &AppState) -> EditState {
    let open = held(&s.vpk).clone().map(|l| (backups::opened_path(s, &l), l));
    // A save with nothing in it has nothing to restore, and nothing to lose.
    let saved = open.as_ref().is_some_and(|(p, _)| saves::count(&save_dir_for(p)) != Some(0));
    let unloaded_save = saved && open.as_ref().is_some_and(|(p, _)| has_unloaded_save(s, p));
    // While the edits lie on a backup, or were saved or loaded, there is nothing left to ask.
    let asked = s.history.save_known.load(Ordering::Relaxed) || held(&s.replaced).is_some();
    let f = open.filter(|_| !asked).map(|(p, l)| found(s, &l, &p));
    let other_mod = unloaded_save && f.as_ref().is_some_and(|f| f.other_mod);
    let own_pack = f.and_then(|f| f.own_pack);
    let start_here = unloaded_save && s.history.start_here.load(Ordering::Relaxed);
    let now = s.edits();
    let dirty = is_unsaved(s, &now);
    let (undo, redo) = {
        let h = held(&s.history.steps);
        (h.next_undo().map(str::to_string), h.next_redo().map(str::to_string))
    };
    let counts = crate::EditCounts::of(&now);
    let edits = counts.total();
    let counts = (edits > 0).then_some(counts);
    EditState { edits, counts, dirty, undo, redo, saved, unloaded_save, other_mod, own_pack, start_here }
}

/// The creator goes on from the opened pack as it is; what was saved before stays on disk.
#[tauri::command]
pub async fn edits_start_here<R: Runtime>(app: AppHandle<R>) -> Result<EditState, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        state.history.start_here.store(true, Ordering::Relaxed);
        Ok::<_, AppError>(edit_state_of(&state))
    })
    .await
}

#[tauri::command]
pub async fn edit_state<R: Runtime>(app: AppHandle<R>) -> Result<EditState, AppError> {
    run_blocking(move || Ok::<_, AppError>(edit_state_of(&app.state::<AppState>()))).await
}

/// Called by the UI right before an edit: remembers the edits as they are now.
#[tauri::command]
pub fn undo_checkpoint(label: String, state: State<AppState>) {
    let now = state.edits();
    held(&state.history.steps).checkpoint(label, now);
}

/// The edit after the last checkpoint failed: forget that checkpoint, and the unsaved mark it set.
#[tauri::command]
pub fn undo_discard(state: State<AppState>) {
    discard_checkpoint(&state);
}

/// Puts the unsaved mark back only when the store is still the one the checkpoint saw.
fn discard_checkpoint(s: &AppState) {
    let now = s.edits();
    held(&s.history.steps).discard(|then| now.same_as(then));
}

/// Put the edits back to the last checkpoint. Returns what was undone.
#[tauri::command]
pub async fn undo<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, AppError> {
    run_blocking(move || Ok::<_, AppError>(step(&app, |h, now| h.undo(now)))).await
}

/// Do the last undone change again. Returns what it was.
#[tauri::command]
pub async fn redo<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, AppError> {
    run_blocking(move || Ok::<_, AppError>(step(&app, |h, now| h.redo(now)))).await
}

/// Puts the edits that `take` gives for those of now in their place.
fn step<R: Runtime>(app: &AppHandle<R>, take: impl FnOnce(&mut dl_workspace::History<Edits>, Edits) -> Option<(String, Edits)>) -> Option<String> {
    let state = app.state::<AppState>();
    let mut g = held(&state.store);
    let (label, snap) = take(&mut held(&state.history.steps), g.clone())?;
    *g = restored(&state, snap);
    drop(g);
    let _ = app.emit_to("viewer", "textures-changed", ());
    Some(label)
}

pub fn clear_history(s: &AppState) {
    *held(&s.history.hold) = None;
    s.history.save_known.store(false, Ordering::Relaxed);
    s.history.start_here.store(false, Ordering::Relaxed);
    s.history.archive_changed.store(false, Ordering::Relaxed);
    held(&s.history.steps).clear();
    *held(&s.history.clean) = Edits::default();
}

// ---- Save / load ----------------------------------------------------------------------------

fn data_root() -> PathBuf {
    super::app_folder("APPDATA")
}

/// Whether no Deadforge ran here before: neither its own folder nor that of its window (`identifier`) is there.
pub fn never_ran(identifier: &str) -> bool {
    let window = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(identifier));
    !data_root().exists() && !window.is_some_and(|w| w.exists())
}

/// The locks this process has: it is one Deadforge, so all of it shares them.
static HOLDS: Mutex<BTreeMap<PathBuf, std::sync::Weak<std::fs::File>>> = Mutex::new(BTreeMap::new());

/// Takes the saved changes in `dir` until another mod is opened here, or says who has them.
fn hold_saves(s: &AppState, dir: &Path, opened: &Path) -> Result<(), String> {
    let mut hold = held(&s.history.hold);
    if hold.as_ref().is_some_and(|(d, _)| d == dir) {
        return Ok(());
    }
    let fail = |e: std::io::Error| format!("{}: {e}", dir.display());
    let (locks, lock, who) = lock_of(dir);
    std::fs::create_dir_all(&locks).map_err(fail)?;
    let mut all = held(&HOLDS);
    let file = match all.get(&lock).and_then(std::sync::Weak::upgrade) {
        Some(file) => file,
        None => {
            let file = std::fs::File::options().read(true).create(true).append(true).open(&lock).map_err(fail)?;
            match file.try_lock() {
                Ok(()) => {}
                Err(std::fs::TryLockError::WouldBlock) => {
                    let by = std::fs::read_to_string(who).unwrap_or_default();
                    let of = opened.file_name().unwrap_or_default().to_string_lossy();
                    return Err(format!(
                        "{of}: another Deadforge that is running{by} has the changes saved for this mod, so nothing was read or written here. Open another mod there or close that window, then try again."
                    ));
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(fail(e)),
            }
            // Only for the message; the lock holds without it.
            let _ = std::fs::write(who, format!(" (process {})", std::process::id()));
            let file = Arc::new(file);
            all.insert(lock, Arc::downgrade(&file));
            file
        }
    };
    // Another may have written the save while it was not ours.
    *held(&s.history.found) = None;
    *hold = Some((dir.to_path_buf(), file));
    Ok(())
}

/// The folder of locks, and the files that say who has the saves in `dir`.
fn lock_of(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    // Beside the folder of the saves, as a save folder is renamed and moved.
    let locks = dir.parent().and_then(Path::parent).unwrap_or(dir).join("locks");
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let (lock, who) = (locks.join(format!("{name}.lock")), locks.join(format!("{name}.who")));
    (locks, lock, who)
}

/// Whether another running Deadforge has the saves in `dir`.
fn held_elsewhere(dir: &Path) -> bool {
    let (_, lock, _) = lock_of(dir);
    if held(&HOLDS).get(&lock).is_some_and(|w| w.strong_count() > 0) {
        return false;
    }
    let file = std::fs::File::options().read(true).append(true).open(lock);
    file.is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// The open mod moves to `now`: a window that has its saves takes them there too, so no other one writes them unseen.
pub fn hold_moved(s: &AppState, now: &Path) {
    if held(&s.history.hold).is_none() {
        return;
    }
    if hold_saves(s, &save_dir_for(now), now).is_err() {
        // Another has them there: what it saves is asked about.
        *held(&s.history.hold) = None;
        s.history.save_known.store(false, Ordering::Relaxed);
    }
}

/// The folder of the save for the mod at `vpk`, whether that file is there now or not.
pub fn save_dir_for(vpk: &Path) -> PathBuf {
    let vpk = &super::modzip::stable(vpk);
    let by_folder = vpk.parent().zip(vpk.file_name()).and_then(|(d, n)| Some(d.canonicalize().ok()?.join(n)));
    let dir = save_dir_of(vpk, by_folder.as_deref().unwrap_or(vpk));
    // Saves of a linked file went by the file it leads to.
    let linked = vpk.canonicalize().ok().map(|real| save_dir_of(vpk, &real));
    linked.filter(|l| !dir.exists() && l.exists()).unwrap_or(dir)
}

fn save_dir_of(vpk: &Path, known_as: &Path) -> PathBuf {
    let key = known_as.to_string_lossy().to_ascii_lowercase();
    // FNV-1a: stable across runs (std's hasher is not).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let stem = vpk.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let root = data_for(vpk);
    let root = if root.ends_with(TEST_SAVES) { root } else { root.join("saves") };
    root.join(format!("{stem}_{h:016x}"))
}

const TEST_SAVES: &str = "test-saves";

/// The app's own folder; for a test's mod the one beside it, so tests never write to the user's.
pub fn data_for(_vpk: &Path) -> PathBuf {
    #[cfg(test)]
    if let Some(d) = _vpk.ancestors().skip(1).take(3).map(|d| d.join(TEST_SAVES)).find(|d| d.is_dir()) {
        return d;
    }
    data_root()
}

/// The mod that was at `from` is at `to` now: its save goes along. Of two saves for it, the newer one counts.
/// An error names what stayed where it was, and why.
pub fn save_goes_along(from: &Path, to: &Path) -> Result<(), String> {
    let (old, new) = (save_dir_for(from), save_dir_for(to));
    if old == new {
        return Ok(());
    }
    if held_elsewhere(&new) {
        let has = |d: &Path| saves::count(d) != Some(0);
        if has(&old) || saves::asides(&old).iter().any(|a| has(a)) {
            return Err("its saved changes: another Deadforge that is running has changes saved where the mod is now, so both were left as they are".into());
        }
        return backups::notes_in(&old).map_or(Ok(()), |at| {
            Err(format!(
                "the notes about its packs: another Deadforge that is running has the saves where the mod is now. The notes are still in {}.",
                at.display()
            ))
        });
    }
    take_save(&old, &new, to).map_err(|e| format!("its saved changes: {e}"))
}

/// Moves what is in the save folder `old` to `new`, the one of the mod at `to`.
fn take_save(old: &Path, new: &Path, to: &Path) -> Result<(), String> {
    let content = VpkArchive::open(to).ok().map(|v| backups::content_of(&v));
    let rank = |d: &Path| {
        let at = std::fs::metadata(d.join("manifest.json")).and_then(|m| m.modified()).ok();
        // A pack is noted beside one of the two, and the other may have been made on the mod under it.
        let about = |c: &String| backups::is_about(d, c) || [old, new].iter().any(|n| backups::is_under(n, d, c));
        (at.is_some() && content.as_ref().is_some_and(about), at)
    };
    let stays = new.is_dir() && rank(new) >= rank(old);
    if old.is_dir() {
        if new.is_dir() {
            let (gone, counts) = if stays { (old, new) } else { (new, old) };
            backups::join_notes(gone, counts)?;
            saves::move_aside(gone, new)?;
        }
        if !stays {
            std::fs::rename(old, new).map_err(|e| e.to_string())?;
        }
    }
    for a in saves::asides(old) {
        saves::move_aside(&a, new)?;
    }
    Ok(())
}

/// The mod `top`, about to be opened as `opened`, may have left its save where it was before: the app ended while it was turned off or on.
pub fn save_catches_up(s: &AppState, opened: &Path, top: &VpkArchive) {
    let Some(dir) = opened.parent().filter(|_| opened.file_name().is_some_and(|n| is_pak_name(&n.to_string_lossy()))) else { return };
    let addons = if dir.ends_with(DISABLED) { dir.parent().unwrap_or(dir) } else { dir };
    let places = (1..=99).flat_map(|n| [addons.to_path_buf(), addons.join(DISABLED)].map(|d| d.join(format!("pak{n:02}_dir.vpk"))));
    let left: Vec<PathBuf> = places.filter(|p| !p.exists() && save_dir_for(p).is_dir()).collect();
    if left.is_empty() {
        return;
    }
    let content = backups::content_of(top);
    let _one = held(&s.files);
    for p in left.iter().filter(|p| backups::is_about(&save_dir_for(p), &content)) {
        let _ = save_goes_along(p, opened);
    }
}

/// The open mod is at `now`; its save was `before`. Another one may count there, which the creator has not seen.
pub fn save_moved(s: &AppState, before: Option<u32>, now: &Path) {
    if saves::sum(&save_dir_for(now)) != before {
        s.history.save_known.store(false, Ordering::Relaxed);
    }
}

#[derive(Serialize)]
pub struct SavedNow {
    #[serde(flatten)]
    state: EditState,
    /// Where the changes saved before are now.
    #[serde(skip_serializing_if = "Option::is_none")]
    set_aside: Option<String>,
}

/// Write every edit of the opened VPK to disk, so nothing is lost and it can be applied later.
/// Refuses to replace a save that was not loaded, unless `replace`. An edit that ends meanwhile stays unsaved.
#[tauri::command]
pub async fn edits_save<R: Runtime>(app: AppHandle<R>, replace: Option<bool>) -> Result<SavedNow, AppError> {
    run_blocking(move || save(&app.state(), replace == Some(true))).await
}

fn save(state: &State<AppState>, replace: bool) -> Result<SavedNow, AppError> {
    let _one = held(&state.files);
    let (of, layers, snap) = state.now()?;
    let opened = backups::opened_path(state, &layers);
    let dir = save_dir_for(&opened);
    hold_saves(state, &dir, &opened)?;
    let old = edit_state_of(state);
    if old.unloaded_save && !old.start_here && !replace {
        return Err("You saved changes for this mod before and did not restore them. Nothing was saved, so they are still there.".into());
    }
    let v = view_of(layers.clone(), &snap);
    let below = |k: Kind, p: &str| v.below(k, p).ok().map(|b| (crc32fast::hash(&b), b.len()));
    let made_on = saves::MadeOn { vpk: opened.display().to_string(), content: Some(backups::content_of(layers.top())), game_build: saves::game_build(&layers) };
    // A save with nothing in it takes no saved work away, nor does one from before or after a restore.
    let other_work = state.history.save_known.load(Ordering::Relaxed) && snap.line != state.history.saved_line.load(Ordering::Relaxed);
    let loses = (other_work || crate::EditCounts::of(&snap).total() == 0) && saves::count(&dir) != Some(0);
    let aside = if old.start_here || loses { Some(saves::set_aside(&dir)?) } else { None };
    if let Some(from) = aside.as_ref().filter(|_| !old.start_here) {
        backups::note_stays(from, &dir).map_err(|e| AppError::internal(e.to_string()))?;
    }
    let set_aside = aside.map(|d| d.display().to_string());
    let told = |e: String| match &set_aside {
        Some(at) => format!("{e}. The changes you saved before are in {at}."),
        None => e,
    };
    saves::write(&dir, made_on, &snap, &below, &mut held(&state.history.names)).map_err(told)?;
    #[cfg(test)]
    state.let_happen();
    let g = held(&state.store);
    if state.mod_no() == of {
        state.history.save_known.store(true, Ordering::Relaxed);
        state.history.saved_line.store(snap.line, Ordering::Relaxed);
        if g.same_as(&snap) {
            held(&state.history.steps).saved();
            *held(&state.history.clean) = snap;
        }
    }
    drop(g);
    Ok(SavedNow { state: edit_state_of(state), set_aside })
}

/// A save that was set aside.
#[derive(Serialize)]
pub struct Aside {
    name: String,
    /// When it was made, in ms since 1970.
    at: u64,
    /// None when it can't be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    edits: Option<usize>,
}

/// The saves with changes in them that were set aside for the mod at `opened`, oldest first.
pub fn asides(opened: &Path) -> Vec<Aside> {
    let one = |d: PathBuf| {
        let edits = saves::count(&d);
        let name = d.file_name()?.to_string_lossy().into_owned();
        (edits != Some(0)).then(|| Aside { name, at: backups::written(&d.join("manifest.json")), edits })
    };
    saves::asides(&save_dir_for(opened)).into_iter().filter_map(one).collect()
}

/// Makes a save that was set aside the save of the open mod again; the one there is now is set aside for it.
#[tauri::command]
pub async fn aside_bring_back<R: Runtime>(app: AppHandle<R>, name: String) -> Result<EditState, AppError> {
    run_blocking(move || bring_back(&app.state(), &name)).await
}

fn bring_back(state: &State<AppState>, name: &str) -> Result<EditState, AppError> {
    let _one = held(&state.files);
    let layers = open_archive(state)?;
    let opened = backups::opened_path(state, &layers);
    let dir = save_dir_for(&opened);
    hold_saves(state, &dir, &opened)?;
    let from = saves::asides(&dir).into_iter().find(|p| p.file_name().is_some_and(|n| n == name));
    let from = from.ok_or_else(|| format!("{name}: there is no such save of this mod"))?;
    if is_dirty(state) {
        return Err("Save your changes first (the Save button at the top, or Ctrl+S).".into());
    }
    saves::read(&from)?;
    backups::join_notes(&dir, &from)?;
    let now = if dir.exists() { Some(saves::set_aside(&dir)?) } else { None };
    if let Err(e) = std::fs::rename(&from, &dir) {
        if let Some(n) = now {
            let _ = std::fs::rename(n, &dir);
        }
        return Err(AppError::internal(format!("{name} could not be brought back: {e}")));
    }
    state.history.save_known.store(false, Ordering::Relaxed);
    state.history.start_here.store(false, Ordering::Relaxed);
    *held(&state.history.found) = None;
    Ok(edit_state_of(state))
}

#[derive(Serialize)]
pub struct Loaded {
    #[serde(flatten)]
    state: EditState,
    /// What came back only in part, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

const OTHER_MOD: &str =
    "This is not the file you saved these changes for: another one of the same name is there now, or it was updated. Look at your changes before you pack.";
const BARE: &str =
    "There is no whole copy of this file from before your changes. Undo and Revert go back to what is in the pack now, and doing a change again adds to it.";
const IN_PARTS: &str =
    "The file from before your changes comes in several files. To go on from it, put it back first (Backups, where you pack), then restore your changes again. Until then they lie on the pack, and doing one of them again adds to it.";

/// Bring back the edits saved for the opened VPK (they replace the current ones).
#[tauri::command]
pub async fn edits_load<R: Runtime>(app: AppHandle<R>) -> Result<Loaded, AppError> {
    run_blocking(move || load(&app)).await
}

fn load<R: Runtime>(app: &AppHandle<R>) -> Result<Loaded, AppError> {
    let state = app.state::<AppState>();
    let _one = held(&state.files);
    let of = state.mod_no();
    let mut layers = open_archive(&state)?;
    let opened = backups::opened_path(&state, &layers);
    let dir = save_dir_for(&opened);
    hold_saves(&state, &dir, &opened)?;
    let fits = saves::made_on(&dir).map_or(backups::Fits::Yes, |m| backups::fits(&dir, &m, layers.top(), &opened));
    let under = if let backups::Fits::Under(original) | backups::Fits::Beside(original) = &fits {
        let base = state.game.under(&layers);
        let r = (*original != opened).then(|| backups::Replaced { opened, original: original.clone() });
        layers = Arc::new(Layers::shared(state.game.opened(original).map_err(|e| e.to_string())?, base));
        Some((layers.clone(), r))
    } else {
        None
    };
    let (mut s, mut notes) = load_saved(&dir, &layers, || events_map(&state, &layers))?;
    if matches!(fits, backups::Fits::No) {
        notes.insert(0, OTHER_MOD.into());
    }
    if matches!(fits, backups::Fits::Bare) {
        notes.insert(0, BARE.into());
    }
    if matches!(fits, backups::Fits::InParts) {
        notes.insert(0, IN_PARTS.into());
    }
    let swapped = under.is_some();
    let mut g = state.edits_of(of)?;
    if let Some((layers, r)) = under {
        // The opened file has these edits in it: they go on the mod under it.
        *held(&state.vpk) = Some(layers);
        *held(&state.replaced) = r;
        state.history.archive_changed.store(true, Ordering::Relaxed);
        clear_voice(&state);
    }
    {
        let mut h = held(&state.history.steps);
        h.push("load saved changes".into(), g.clone());
        h.saved();
    }
    s.line = state.history.lines.fetch_add(1, Ordering::Relaxed) + 1;
    state.history.saved_line.store(s.line, Ordering::Relaxed);
    *g = restored(&state, s);
    *held(&state.history.clean) = g.clone();
    drop(g);
    state.history.save_known.store(true, Ordering::Relaxed);
    if swapped {
        let _ = app.emit("vpk-changed", "");
    }
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(Loaded { state: edit_state_of(&state), notes })
}

// ---- Hero names -----------------------------------------------------------------------------

pub fn game_pak() -> Option<PathBuf> {
    // A test has the installed game only in a sandbox.
    #[cfg(test)]
    held(&super::seams::HOME).as_ref()?;
    dl_game::GameInstall::discover().ok().map(|g| g.game_vpk())
}

/// The game's archive around the file `opened`, else the installed one.
pub fn game_for(opened: &Path) -> Option<PathBuf> {
    // Any folder above can hold some other pak01, such as a mod in Downloads.
    let found = dl_game::guess_game_vpk(opened).filter(|p| is_the_games(p)).or_else(|| dl_game::GameInstall::discover().ok().map(|g| g.game_vpk()));
    // As in `game_pak`.
    #[cfg(test)]
    let found = found.filter(|p| held(&super::seams::HOME).is_some() || dl_game::GameInstall::discover().map(|g| g.game_vpk()).ok().as_ref() != Some(p));
    found
}

/// Whether a `pak01_dir.vpk` is where the game keeps it.
fn is_the_games(pak: &Path) -> bool {
    pak.parent().is_some_and(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("citadel")) || d.join("gameinfo.gi").is_file())
}

/// Hero code names (`astro`) -> their names in game (`Holliday`).
#[derive(Serialize)]
pub struct HeroNames {
    /// The game's own, which its files go by.
    game: BTreeMap<String, String>,
    /// Those of now: a mod may have others.
    shown: BTreeMap<String, String>,
}

/// The heroes' names, from the text files of the game and the opened mod.
#[tauri::command]
pub async fn hero_names<R: Runtime>(app: AppHandle<R>) -> Result<HeroNames, AppError> {
    run_blocking(move || {
        let view = super::view(&app.state::<AppState>()).ok();
        let mut game = view.as_ref().map(|v| game_names(v.layers())).unwrap_or_default();
        if game.is_empty() {
            let l = &dl_data::newest().paths.localization;
            let file = game_pak().and_then(|p| std::fs::read(p.parent()?.join(&l.hero_names).join(&l.hero_names_english)).ok());
            game = file.map(|b| names_in(&b)).unwrap_or_default();
        }
        let mut shown = game.clone();
        // A rename not packed yet counts.
        shown.extend(view.and_then(|v| english_names(&v)).map(|b| names_in(&b)).unwrap_or_default());
        Ok::<_, AppError>(HeroNames { game, shown })
    })
    .await
}

// ---- Images (icons, HUD) --------------------------------------------------------------------

/// Panorama images (`.vtex_c`) under `prefix` in the opened VPK and the game.
#[tauri::command]
pub async fn image_list<R: Runtime>(app: AppHandle<R>, prefix: String) -> Result<Vec<ImageEntry>, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let layers = open_archive(&state)?;
        let edited = state.edits().tex_edits;
        Ok::<_, AppError>(images(&layers, &prefix, |p| edited.contains_key(p)))
    })
    .await
}

/// Changes not saved yet.
pub fn is_dirty(state: &AppState) -> bool {
    is_unsaved(state, &state.edits())
}

/// Whether `now` differs from what was saved last. Changes that were all undone are none.
pub fn is_unsaved(state: &AppState, now: &Edits) -> bool {
    held(&state.history.steps).dirty() && !now.is_like(&held(&state.history.clean))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{edit, error, mute, open, Files, LINE, OTHER_LINE};
    use serde_json::{json, Value};

    fn checkpoint(s: &AppState, label: &str) {
        let now = s.edits();
        held(&s.history.steps).checkpoint(label.into(), now);
    }

    #[test]
    fn a_refused_edit_that_wrote_nothing_leaves_the_mod_clean() {
        let s = AppState::default();
        checkpoint(&s, "refused");
        discard_checkpoint(&s);
        assert!(!held(&s.history.steps).dirty());
    }

    #[test]
    fn a_partial_write_before_a_failure_keeps_the_unsaved_mark() {
        let s = AppState::default();
        checkpoint(&s, "swap");
        held(&s.store).voice_edits.insert("sounds/a.vsnd_c".into(), vec![1u8].into());
        discard_checkpoint(&s);
        assert!(held(&s.history.steps).dirty());
    }

    /// The mod `one` open with `LINE` muted and saved, and where its save is.
    fn saved_once(f: &Files) -> (Harness, PathBuf) {
        let (h, path) = (Harness::new(), f.a_mod("one_dir.vpk"));
        open(&h, f, &path);
        mute(&h, LINE);
        h.call("edits_save", json!({})).ok();
        (h, save_dir_for(&path))
    }

    fn lines(dir: &Path) -> Vec<String> {
        saves::read(dir).unwrap().voice_edits.keys().cloned().collect()
    }

    #[test]
    fn a_save_that_cannot_be_brought_back_leaves_both_where_they_were() {
        let f = Files::new();
        let (_, dir) = saved_once(&f);
        let aside = saves::set_aside(&dir).unwrap();
        let (h, dir) = {
            let h = Harness::new();
            open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
            mute(&h, OTHER_LINE);
            h.call("edits_save", json!({})).ok();
            (h, dir)
        };
        let name = aside.file_name().unwrap().to_str().unwrap();
        // A file open in it keeps its folder from being renamed.
        let kept = std::fs::File::open(aside.join("manifest.json")).unwrap();
        let e = error(h.call("aside_bring_back", json!({ "name": name })));
        assert!(e.starts_with(&format!("{name} could not be brought back: ")), "{e}");
        assert_eq!((lines(&dir), lines(&aside)), (vec![OTHER_LINE.to_string()], vec![LINE.to_string()]));
        assert_eq!(saves::asides(&dir), std::slice::from_ref(&aside));
        drop(kept);
        h.call("aside_bring_back", json!({ "name": name })).ok();
        let others: Vec<_> = saves::asides(&dir).iter().map(|d| lines(d)).collect();
        assert_eq!((lines(&dir), others), (vec![LINE.to_string()], vec![vec![OTHER_LINE.to_string()]]));
    }

    #[test]
    fn a_save_that_fails_after_the_old_one_was_moved_says_where_that_is() {
        let f = Files::new();
        let (_, dir) = saved_once(&f);
        let h = Harness::new();
        open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
        mute(&h, OTHER_LINE);
        h.call("edits_start_here", json!({})).ok();
        // A number that is not finite cannot be saved.
        let settings = super::super::physics::PhysSettings { loose: f64::NAN, ..Default::default() };
        let bad = super::super::physics::PhysEdit { bytes: super::super::Blob::from_static(b"x"), settings, skipped: 0 };
        held(&h.state().store).phys_edits.insert("m/x.vmdl_c".into(), bad);
        let e = error(h.call("edits_save", json!({})));
        let aside = saves::asides(&dir).pop().unwrap();
        assert!(e.starts_with("cannot save physics edit of m/x.vmdl_c") && e.ends_with(&format!("before are in {}.", aside.display())), "{e}");
        assert_eq!(lines(&aside), [LINE]);
        let now = h.call("edit_state", json!({})).ok().clone();
        assert_eq!((&now["edits"], &now["dirty"]), (&json!(2), &json!(true)), "the changes are still here");
    }

    #[test]
    fn a_save_that_cannot_be_read_changes_nothing() {
        let f = Files::new();
        let (_, dir) = saved_once(&f);
        let h = Harness::new();
        open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
        mute(&h, OTHER_LINE);
        let blobs = dir.join("blobs");
        std::fs::rename(&blobs, dir.join("gone")).unwrap();
        let e = error(h.call("edits_load", json!({})));
        assert!(e.starts_with("blobs/"), "{e}");
        assert_eq!(h.state().edits().voice_edits.keys().collect::<Vec<_>>(), [OTHER_LINE]);
        assert_eq!(h.call("edit_state", json!({})).ok()["undo"], "voice_mute_clips");
        std::fs::rename(dir.join("gone"), &blobs).unwrap();
        h.call("edits_load", json!({})).ok();
        assert_eq!(h.state().edits().voice_edits.keys().collect::<Vec<_>>(), [LINE]);
        // What the load replaced comes back.
        assert_eq!(h.call("undo", json!({})).ok(), "load saved changes");
        assert_eq!(h.state().edits().voice_edits.keys().collect::<Vec<_>>(), [OTHER_LINE]);
    }

    #[test]
    fn undo_and_redo_name_what_they_did() {
        let f = Files::new();
        let h = Harness::new();
        assert_eq!((h.call("undo", json!({})).ok(), h.call("redo", json!({})).ok()), (&Value::Null, &Value::Null));
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        edit(&h, "voice_mute_clips", json!({ "clips": [LINE], "mute": true })).ok();
        let edits = || h.call("edit_state", json!({})).ok()["edits"].clone();
        assert_eq!((h.call("undo", json!({})).ok(), edits()), (&json!("voice_mute_clips"), json!(0)));
        assert_eq!((h.call("redo", json!({})).ok(), edits()), (&json!("voice_mute_clips"), json!(1)));
    }

    #[test]
    fn no_open_mod_is_said_as_before() {
        let h = Harness::new();
        for (cmd, args) in
            [("edits_save", json!({})), ("edits_load", json!({})), ("aside_bring_back", json!({ "name": "x" })), ("image_list", json!({ "prefix": "" }))]
        {
            assert_eq!(error(h.call(cmd, args)), "no VPK open", "{cmd}");
        }
    }
}
