//! Undo / save of edits, the sound library, hero names, the image (icon / HUD) list and the
//! model extractor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use dl_preview::ModelSession;
use dl_workspace::{Kind, View};
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;
use tauri::{Emitter, State};

use super::error::AppError;
use super::images::{Ask, Source};
use super::{
    backups, clear_voice, events_map, held, is_pak_name, load_saved, open_archive, rebuild_all_events, saves, view_of, AppState, Edits, VpkResolver, DISABLED,
};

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
    /// The save has no changes in it.
    empty: bool,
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
    let f = Found { other_mod: matches!(fits, Some(backups::Fits::No)), empty, own_pack };
    *known = Some((Arc::downgrade(layers), f.clone()));
    f
}

/// A save for the mod opened as `opened` that was neither loaded nor written since.
pub fn has_unloaded_save(s: &AppState, opened: &Path) -> bool {
    !s.history.save_known.load(Ordering::Relaxed) && save_dir_for(opened).join("manifest.json").is_file()
}

pub fn edit_state_of(s: &AppState) -> EditState {
    let open = held(&s.vpk).clone().map(|l| (backups::opened_path(s, &l), l));
    let saved = open.as_ref().is_some_and(|(p, _)| save_dir_for(p).join("manifest.json").is_file());
    let unloaded = open.as_ref().is_some_and(|(p, _)| has_unloaded_save(s, p));
    // While the edits lie on a backup, or were saved or loaded, there is nothing left to ask.
    let asked = s.history.save_known.load(Ordering::Relaxed) || held(&s.replaced).is_some();
    let f = open.filter(|_| !asked).map(|(p, l)| found(s, &l, &p));
    // A save with nothing in it has nothing to restore, and nothing to lose.
    let empty = f.as_ref().is_some_and(|f| f.empty);
    let unloaded_save = unloaded && !empty;
    let other_mod = unloaded_save && f.as_ref().is_some_and(|f| f.other_mod);
    let own_pack = f.and_then(|f| f.own_pack);
    let saved = saved && !empty;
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
pub fn edits_start_here(state: State<AppState>) -> EditState {
    state.history.start_here.store(true, Ordering::Relaxed);
    edit_state_of(&state)
}

#[tauri::command]
pub fn edit_state(state: State<AppState>) -> EditState {
    edit_state_of(&state)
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
pub fn undo<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Option<String> {
    let mut g = held(&state.store);
    let (label, snap) = held(&state.history.steps).undo(g.clone())?;
    *g = restored(&state, snap);
    drop(g);
    let _ = app.emit_to("viewer", "textures-changed", ());
    Some(label)
}

/// Do the last undone change again. Returns what it was.
#[tauri::command]
pub fn redo<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Option<String> {
    let mut g = held(&state.store);
    let (label, snap) = held(&state.history.steps).redo(g.clone())?;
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
pub fn save_goes_along(from: &Path, to: &Path) -> Result<(), String> {
    let (old, new) = (save_dir_for(from), save_dir_for(to));
    if old == new {
        return Ok(());
    }
    if held_elsewhere(&new) {
        return Err("another Deadforge that is running has changes saved where the mod is now, so both were left as they are".into());
    }
    let content = VpkArchive::open(to).ok().map(|v| backups::content_of(&v));
    let rank = |d: &Path| {
        let at = std::fs::metadata(d.join("manifest.json")).and_then(|m| m.modified()).ok();
        // A pack is noted beside one of the two, and the other may have been made on the mod under it.
        let about = |c: &String| backups::is_about(d, c) || [&old, &new].iter().any(|n| backups::is_under(n, d, c));
        (at.is_some() && content.as_ref().is_some_and(about), at)
    };
    let stays = new.is_dir() && rank(&new) >= rank(&old);
    if old.is_dir() {
        if new.is_dir() {
            let (gone, counts) = if stays { (&old, &new) } else { (&new, &old) };
            backups::join_notes(gone, counts)?;
            saves::move_aside(if stays { &old } else { &new }, &new)?;
        }
        if !stays {
            std::fs::rename(&old, &new).map_err(|e| e.to_string())?;
        }
    }
    for a in saves::asides(&old) {
        saves::move_aside(&a, &new)?;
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
#[tauri::command(async)]
pub fn edits_save(replace: Option<bool>, state: State<AppState>) -> Result<SavedNow, String> {
    let _one = held(&state.files);
    let (of, layers, snap) = state.now()?;
    let opened = backups::opened_path(&state, &layers);
    let dir = save_dir_for(&opened);
    hold_saves(&state, &dir, &opened)?;
    let old = edit_state_of(&state);
    if old.unloaded_save && !old.start_here && replace != Some(true) {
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
        backups::note_stays(from, &dir).map_err(|e| e.to_string())?;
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
    Ok(SavedNow { state: edit_state_of(&state), set_aside })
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
#[tauri::command(async)]
pub fn aside_bring_back(name: String, state: State<AppState>) -> Result<EditState, String> {
    let _one = held(&state.files);
    let layers = open_archive(&state)?;
    let opened = backups::opened_path(&state, &layers);
    let dir = save_dir_for(&opened);
    hold_saves(&state, &dir, &opened)?;
    let from = saves::asides(&dir).into_iter().find(|p| p.file_name().is_some_and(|n| n == name.as_str()));
    let from = from.ok_or_else(|| format!("{name}: there is no such save of this mod"))?;
    if is_dirty(&state) {
        return Err("Save your changes first (the Save button at the top, or Ctrl+S).".into());
    }
    saves::read(&from)?;
    backups::join_notes(&dir, &from)?;
    let now = if dir.exists() { Some(saves::set_aside(&dir)?) } else { None };
    if let Err(e) = std::fs::rename(&from, &dir) {
        if let Some(n) = now {
            let _ = std::fs::rename(n, &dir);
        }
        return Err(format!("{name} could not be brought back: {e}"));
    }
    state.history.save_known.store(false, Ordering::Relaxed);
    state.history.start_here.store(false, Ordering::Relaxed);
    *held(&state.history.found) = None;
    Ok(edit_state_of(&state))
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
#[tauri::command(async)]
pub fn edits_load<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Result<Loaded, String> {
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

// ---- Sound library --------------------------------------------------------------------------

fn sounds_root() -> Result<PathBuf, String> {
    let d = data_root().join("sounds");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// A path inside the library from a relative one, refusing anything that climbs out.
fn in_library(rel: &str) -> Result<PathBuf, String> {
    let root = sounds_root()?;
    let mut p = root.clone();
    for part in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
        if part == ".." || part == "." || part.contains(':') {
            return Err("bad path".into());
        }
        p.push(part);
    }
    Ok(p)
}

#[derive(Serialize)]
pub struct SoundEntry {
    /// Relative to the library, with `/`.
    path: String,
    name: String,
    dir: bool,
    size: u64,
}

#[derive(Serialize)]
pub struct SoundLibrary {
    root: String,
    entries: Vec<SoundEntry>,
}

const AUDIO_EXT: [&str; 7] = ["mp3", "wav", "ogg", "flac", "m4a", "aac", "opus"];

fn walk(root: &Path, dir: &Path, out: &mut Vec<SoundEntry>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| e.file_name().to_ascii_lowercase());
    for e in items {
        let p = e.path();
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            out.push(SoundEntry { path: rel, name, dir: true, size: 0 });
            walk(root, &p, out);
        } else {
            let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if AUDIO_EXT.contains(&ext.as_str()) {
                out.push(SoundEntry { path: rel, name, dir: false, size: e.metadata().map(|m| m.len()).unwrap_or(0) });
            }
        }
    }
}

#[tauri::command]
pub fn sounds_list() -> Result<SoundLibrary, String> {
    let root = sounds_root()?;
    let mut entries = Vec::new();
    walk(&root, &root, &mut entries);
    Ok(SoundLibrary { root: root.display().to_string(), entries })
}

#[tauri::command]
pub fn sounds_mkdir(path: String) -> Result<(), String> {
    std::fs::create_dir_all(in_library(&path)?).map_err(|e| e.to_string())
}

fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (name.to_string(), String::new()),
    };
    let mut i = 2u64;
    loop {
        let p = dir.join(format!("{stem} ({i}){ext}"));
        if !p.exists() {
            return p;
        }
        i += 1;
    }
}

#[derive(Serialize)]
pub struct Imported {
    added: usize,
    /// Files that are no sound a line can use, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refused: Vec<String>,
}

/// Puts a sound into the library folder `dir`, when a voiceline can use it.
fn add_sound(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    dl_voice::prepare(bytes).map_err(|e| format!("{name}: {e}"))?;
    let out = free_name(dir, name);
    std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(out)
}

fn import_sounds(dir: &Path, paths: &[String]) -> Imported {
    let mut r = Imported { added: 0, refused: Vec::new() };
    for p in paths {
        let src = Path::new(p);
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        match std::fs::read(src).map_err(|e| format!("{name}: {e}")).and_then(|b| add_sound(dir, &name, &b)) {
            Ok(_) => r.added += 1,
            Err(e) => r.refused.push(e),
        }
    }
    r
}

/// Copy files from disk into a library folder.
#[tauri::command(async)]
pub fn sounds_import(dir: String, paths: Vec<String>) -> Result<Imported, String> {
    let d = in_library(&dir)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(import_sounds(&d, &paths))
}

/// A file dropped from the desktop: its bytes, with `x-name` and `x-dir` (library folder) headers.
#[tauri::command]
pub fn sounds_add(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let h = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let name = h("x-name").map(|n| percent_decode(&n)).unwrap_or_else(|| "sound.mp3".into());
    let name: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    let dir = in_library(&h("x-dir").map(|n| percent_decode(&n)).unwrap_or_default())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = name.trim().trim_matches('.').to_string();
    let out = add_sound(&dir, if name.is_empty() { "sound.mp3" } else { &name }, bytes)?;
    Ok(out.display().to_string())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
pub fn sounds_delete(path: String) -> Result<(), String> {
    let p = in_library(&path)?;
    if p == sounds_root()? {
        return Err("cannot delete the library itself".into());
    }
    if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }.map_err(|e| e.to_string())
}

/// Move a sound or folder into another folder ("" = the top).
#[tauri::command]
pub fn sounds_move(path: String, to_dir: String) -> Result<(), String> {
    let from = in_library(&path)?;
    let dir = in_library(&to_dir)?;
    if dir.starts_with(&from) {
        return Err("cannot move a folder into itself".into());
    }
    let name = from.file_name().ok_or("bad path")?.to_string_lossy().into_owned();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::rename(&from, free_name(&dir, &name)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn sounds_rename(path: String, name: String) -> Result<(), String> {
    let from = in_library(&path)?;
    let name: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    if name.trim().trim_matches('.').is_empty() {
        return Err("empty name".into());
    }
    let to = from.parent().ok_or("bad path")?.join(name.trim());
    if to.exists() {
        return Err("that name is taken".into());
    }
    std::fs::rename(&from, &to).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn sounds_read(path: String) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(std::fs::read(in_library(&path)?).map_err(|e| e.to_string())?))
}

// ---- Hero names -----------------------------------------------------------------------------

pub fn game_pak() -> Option<PathBuf> {
    dl_game::GameInstall::discover().ok().map(|g| g.game_vpk())
}

/// Hero code names (`astro`) -> their names in game (`Holliday`), from the game's own text.
#[tauri::command(async)]
pub fn hero_names(state: State<AppState>) -> BTreeMap<String, String> {
    // A rename not packed yet counts.
    if let Some(m) = super::view(&state).ok().and_then(|v| crate::select::english_names(&v)).map(|b| names_in(&b)).filter(|m| !m.is_empty()) {
        return m;
    }
    let l = &dl_data::newest().paths.localization;
    let file = game_pak().and_then(|p| std::fs::read(p.parent()?.join(&l.hero_names).join(&l.hero_names_english)).ok());
    file.map(|b| names_in(&b)).unwrap_or_default()
}

/// Hero code names -> names: the tokens the game stores as `hero_<code>`, case ignored, the last value winning.
fn names_in(file: &[u8]) -> BTreeMap<String, String> {
    let Ok(f) = s2_loc::LocFile::parse(file, &s2_loc::Options::default()) else { return BTreeMap::new() };
    let mut out = BTreeMap::new();
    for t in f.tokens() {
        let name = t.name.to_ascii_lowercase();
        let Some(code) = name.strip_prefix("hero_") else { continue };
        if !code.contains(':') && !code.ends_with("_search") && !code.ends_with("_sort") && !t.value.is_empty() {
            out.insert(code.to_string(), t.value.into_owned());
        }
    }
    out
}

// ---- Images (icons, HUD) --------------------------------------------------------------------

#[derive(Serialize)]
pub struct ImageEntry {
    path: String,
    size: u64,
    /// `mod` when the opened VPK has it.
    origin: String,
    edited: bool,
}

/// Panorama images (`.vtex_c`) under `prefix` in the opened VPK and the game.
#[tauri::command(async)]
pub fn image_list(prefix: String, state: State<AppState>) -> Result<Vec<ImageEntry>, String> {
    let layers = open_archive(&state)?;
    let edited = state.edits().tex_edits;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut add = |v: &VpkArchive, origin: &str| {
        for e in v.entries() {
            if e.path().starts_with(&prefix) && e.path().ends_with(".vtex_c") && seen.insert(e.path().to_owned()) {
                out.push(ImageEntry { path: e.path().to_owned(), size: e.size(), origin: origin.into(), edited: edited.contains_key(e.path()) });
            }
        }
    };
    add(layers.top(), if layers.opened_game() { "game" } else { "mod" });
    if let Some(b) = layers.base() {
        add(b, "game");
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

// ---- Model extractor ------------------------------------------------------------------------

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

    #[test]
    fn my_sounds_takes_sounds_only() {
        let d = std::env::temp_dir().join(format!("df-my-sounds-{}", std::process::id()));
        let lib = d.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(d.join("tone.wav"), dl_voice::testdata::wav(44100, 1, 4410)).unwrap();
        std::fs::write(d.join("text.mp3"), b"this is a text file, not a sound").unwrap();
        let paths = ["tone.wav", "text.mp3", "gone.mp3"].map(|n| d.join(n).display().to_string());
        let r = import_sounds(&lib, &paths);
        assert_eq!(r.added, 1);
        assert!(r.refused.len() == 2 && r.refused[0].starts_with("text.mp3: ") && r.refused[1].starts_with("gone.mp3: "), "{:?}", r.refused);
        assert!(add_sound(&lib, "drop.mp3", b"text").is_err());
        let there: Vec<String> = std::fs::read_dir(&lib).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(there, ["tone.wav"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hero_names_are_the_tokens_of_the_name_file() {
        let file = "\u{feff}\"lang\"\r\n{\r\n\t\"Language\"\t\"english\"\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// \"hero_fake:n\" \"Nobody\"\r\n\t\t\"hero_Astro:n\" \"Holliday\"\r\n\t\t\"hero_astro_search:n\" \"Holliday\"\r\n\t\t\"hero_bull:n\"\r\n\t\t\t\"Ab\\\"rams\"\r\n\t\t\"hero_empty:n\" \"\"\r\n\t}\r\n}\r\n";
        let want = BTreeMap::from([("astro".to_string(), "Holliday".to_string()), ("bull".to_string(), "Ab\"rams".to_string())]);
        assert_eq!(names_in(file.as_bytes()), want);
        assert!(names_in(b"\"lang\" {").is_empty());
    }

    #[test]
    fn hero_names_are_the_stored_tokens_last_one_winning() {
        let file = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"hero_astro:n\" \"Old\"\r\n\t\t\"HERO_ASTRO:n\" \"Holliday\"\r\n\t\t\"hero_bull\" \"A\\tb\"\r\n\t\t\"hero_bull:f\" \"Not a name\"\r\n\t\t\"Steam_RP_hero_bull\" \"Playing\"\r\n\t}\r\n}\r\n";
        let want = BTreeMap::from([("astro".to_string(), "Holliday".to_string()), ("bull".to_string(), "A\\tb".to_string())]);
        assert_eq!(names_in(file.as_bytes()), want);
    }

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
}
