//! Packing the mod, and putting it into the game to try it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dl_images::panorama;
use dl_model::phys_add;
use dl_workspace::Blob;
use s2_vpk::{Layers, VpkArchive, VpkEntry};
use serde::Serialize;
use tauri::State;

use super::effect_names::Omit;
use super::error::{AppError, ErrorKind};
use super::game::{mark, Mark};
use super::jobs::Progress;
#[cfg(test)]
use super::seams;
use super::{backups, effect_copy, effect_names, extra, held, is_same_file, is_zero, jobs, modzip, open_archive, saves, stock, AppState, EditCounts, Edits};

#[derive(Serialize)]
pub(crate) struct PackResult {
    pub(crate) path: String,
    pub(crate) files: usize,
    pub(crate) edited: usize,
    pub(crate) bytes: u64,
    /// Copies of effects in the mod that nothing starts any more.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// Effects of the mod left out because the game never plays them.
    #[serde(skip_serializing_if = "is_zero")]
    unplayed: usize,
    /// Its ability data is not the game's of today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) other_data: bool,
}

#[cfg(test)]
thread_local! {
    /// Makes the read-back check of `write_pack` fail on this thread.
    pub(crate) static FAIL_READBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Write `out` from the opened VPK's files plus the edits (edits win), or just the edits,
/// then read it back: a pack that does not open or fails its checksums is worse than none.
/// `omit` leaves out effects, or with `true` the mod's own UI images and voice (not the edits).
pub(crate) fn write_pack(
    job: &dyn Progress,
    out: &Path,
    layers: &Layers,
    edits: impl IntoIterator<Item = (String, impl Into<Blob>)>,
    only_edits: bool,
    omit: impl Into<Omit>,
) -> Result<(usize, usize, u64), AppError> {
    write_pack_noted(job, out, layers, edits, only_edits, omit, |_| (), |tmp| std::fs::rename(tmp, out).map_err(|e| format!("{}: {e}", out.display())))
}

/// `write_pack` that shows the checked pack to `note`, and moves it into place with `place`.
#[expect(clippy::too_many_arguments, reason = "each is one choice of a pack")]
fn write_pack_noted(
    job: &dyn Progress,
    out: &Path,
    layers: &Layers,
    edits: impl IntoIterator<Item = (String, impl Into<Blob>)>,
    only_edits: bool,
    omit: impl Into<Omit>,
    note: impl FnOnce(&VpkArchive),
    place: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(usize, usize, u64), AppError> {
    let omit = omit.into();
    // Edits are compared with the game's lowercase paths; spellings that differ by case merge here.
    let edits: dl_workspace::Files = edits.into_iter().map(|(p, b)| (dl_workspace::game_path(&p), b.into())).collect();
    let (edited, total) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    // `look`: only to see what there is.
    let list = |look: bool| {
        edited.set(0);
        let skip = |game: &VpkArchive, entry: VpkEntry<'_>, data: &[u8], edited: bool| stock::skip(game, entry, data, omit.media && !edited);
        let (job, edited, total, omit) = (job, &edited, &total, &omit);
        let next = move |i: usize, count: usize, path: &str| {
            total.set(count);
            if look {
                job.go_on(0, 0, path)
            } else {
                job.go_on(i, count, path)
            }
        };
        dl_workspace::mod_files(layers, &edits, only_edits, skip, next).filter_map(move |f| {
            let f = match f {
                Ok(f) => f,
                Err(e) => return Some(Err(e)),
            };
            edited.set(edited.get() + usize::from(f.edited));
            (!omit.effects.contains(&f.path)).then(|| finished(layers, f.path, f.bytes).map_err(AppError::from))
        })
    };
    if !dl_workspace::mod_fits(layers, &edits, only_edits) {
        // Files that are left out may make it fit.
        let sizes = list(true).map(|f| f.map(|(p, b)| (p, b.len() as u64))).collect::<Result<Vec<_>, _>>()?;
        dl_workspace::fits(sizes.iter().map(|(p, size)| (p.as_str(), *size)))?;
    }
    let go_on = || job.go_on(total.get(), total.get(), "");
    let count = dl_workspace::write_pack_watched(out, list(false), go_on, |pack, tmp| {
        #[cfg(test)]
        if FAIL_READBACK.with(std::cell::Cell::get) {
            return Err(AppError::from("forced read-back failure"));
        }
        // The last moment to stop: from here on the pack is noted and placed.
        go_on()?;
        note(&pack);
        drop(pack);
        #[cfg(test)]
        seams::before_rename(out);
        Ok(place(tmp)?)
    })?;
    let bytes = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    Ok((count, edited.get(), bytes))
}

/// A file as a pack holds it: a larger Panorama image gets its drawn size, and physics written by an
/// older version, which the game can't load, is repaired.
fn finished(layers: &Layers, path: String, bytes: Blob) -> Result<(String, Blob), String> {
    let better = if path.ends_with(".vmdl_c") {
        phys_add::heal(&bytes).map_err(|e| format!("Deadforge could not read the physics of {path}, so nothing was packed: {e}."))?
    } else {
        panorama::filled(layers, &path, &bytes)?
    };
    Ok((path, better.map_or(bytes, Blob::from)))
}

/// What the creator wants left out of a pack.
#[derive(Clone, Copy, Default)]
pub(crate) struct LeaveOut {
    /// The mod's own UI images and voice.
    media: bool,
    /// Effects the game never plays.
    unplayed: bool,
}

impl LeaveOut {
    fn of(media: Option<bool>, unplayed: Option<bool>) -> LeaveOut {
        LeaveOut { media: media.unwrap_or(false), unplayed: unplayed.unwrap_or(false) }
    }
}

/// What a pack of the opened mod will hold.
struct Plan {
    layers: Arc<Layers>,
    edits: dl_workspace::Files,
    only_edits: bool,
    omit: Omit,
    /// Copies of effects in the mod that nothing starts any more.
    left_out: usize,
}

impl Plan {
    /// `only_edits`: just the edits, as it always is over the game's own archive.
    fn new(layers: Arc<Layers>, store: &Edits, only_edits: bool, leave: LeaveOut) -> Result<Plan, AppError> {
        let (edits, left_out) = effect_copy::without_left_over(&layers, store);
        let only_edits = only_edits || layers.opened_game();
        if only_edits && edits.is_empty() {
            return Err("No edits to pack yet.".into());
        }
        let omit = effect_names::omitted(&layers, store, only_edits, leave.media, leave.unplayed)?;
        Ok(Plan { layers, edits, only_edits, omit, left_out })
    }

    /// Writes it to `out`: how many files it has, how many of them are edited, and its size.
    fn write(self, job: &dyn Progress, out: &Path) -> Result<(usize, usize, u64), AppError> {
        write_pack(job, out, &self.layers, self.edits, self.only_edits, self.omit)
    }
}

/// Write a VPK with the opened VPK's files plus the edits (voice and recolors; edits win), or
/// with just the edits. The result is one `*_dir.vpk` to copy into the game's addons folder.
#[tauri::command]
pub(crate) async fn pack_vpk<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    output: String,
    only_edits: bool,
    omit_bundled_media: Option<bool>,
    leave_unplayed: Option<bool>,
) -> Result<PackResult, AppError> {
    jobs::run(app, "pack", move |state, job| pack_to_vpk(state, job, output, only_edits, LeaveOut::of(omit_bundled_media, leave_unplayed))).await
}

fn pack_to_vpk(state: &State<AppState>, job: &dyn Progress, output: String, only_edits: bool, leave: LeaveOut) -> Result<PackResult, AppError> {
    let layers = open_archive(state)?;
    let out = Path::new(&output);
    if !output.to_lowercase().ends_with("_dir.vpk") {
        return Err(AppError::user("the file name must end with _dir.vpk (for example pak99_dir.vpk)"));
    }
    if is_same_file(out, &backups::opened_path(state, &layers)) || layers.base().is_some_and(|b| is_same_file(out, b.dir_path())) {
        return Err(AppError::user("Choose a different output file to avoid overwriting the mod or game archive."));
    }
    let plan = Plan::new(layers, &state.edits(), only_edits, leave)?;
    let (left_out, unplayed, other_data) = (plan.left_out, plan.omit.effects.len(), plan.omit.other_data);
    let (files, edited, bytes) = plan.write(job, out)?;
    Ok(PackResult { path: output, files, edited, bytes, left_out, unplayed, other_data })
}

#[derive(Serialize)]
pub(crate) struct DmmExport {
    pub(crate) path: String,
    pub(crate) files: usize,
    pub(crate) edited: usize,
    pub(crate) bytes: u64,
    /// Copies of effects in the mod that nothing starts any more.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// Effects of the mod left out because the game never plays them.
    #[serde(skip_serializing_if = "is_zero")]
    unplayed: usize,
    /// Its ability data is not the game's of today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) other_data: bool,
}

/// The addon name inside a mod zip: one the game mounts, `pak01_dir.vpk` when none is given.
fn dmm_pak_name(name: Option<String>) -> Result<String, String> {
    match name {
        None => Ok("pak01_dir.vpk".into()),
        Some(p) if is_pak_name(&p) => Ok(p),
        Some(p) => Err(format!("{p}: the game only mounts pak01_dir.vpk to pak99_dir.vpk")),
    }
}

/// Export the mod (opened VPK + every edit) as a .zip with one `pakNN_dir.vpk` inside, ready to share.
#[tauri::command]
pub(crate) async fn export_dmm<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    output: String,
    pak_name: Option<String>,
    omit_bundled_media: Option<bool>,
    leave_unplayed: Option<bool>,
) -> Result<DmmExport, AppError> {
    jobs::run(app, "export", move |state, job| export_zip(state, job, output, pak_name, LeaveOut::of(omit_bundled_media, leave_unplayed))).await
}

pub(crate) fn export_zip(
    state: &State<AppState>,
    job: &dyn Progress,
    output: String,
    pak_name: Option<String>,
    leave: LeaveOut,
) -> Result<DmmExport, AppError> {
    let layers = open_archive(state)?;
    if extra::is_dirty(state) {
        return Err("Save your changes first (the Save button at the top, or Ctrl+S).".into());
    }
    let pak = dmm_pak_name(pak_name)?;
    let plan = Plan::new(layers, &state.edits(), false, leave)?;
    let (left_out, unplayed, other_data) = (plan.left_out, plan.omit.effects.len(), plan.omit.other_data);
    let scratch = dl_workspace::Scratch::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
    let tmp = scratch.path().join(&pak);
    let (files, edited, _) = plan.write(job, &tmp)?;
    let file = std::fs::File::open(&tmp).map_err(|e| e.to_string())?;
    let go_on = || if job.stopped() { Err(AppError::cancelled()) } else { Ok(()) };
    let bytes = modzip::write_watched(Path::new(&output), [Ok((pak, file))], go_on)?;
    Ok(DmmExport { path: output, files, edited, bytes, left_out, unplayed, other_data })
}

// ---------------------------------------------------------------------------------------
// Test in game: pack into the game's addons folder and start Deadlock.

#[derive(Serialize)]
pub(crate) struct AddonPak {
    pub(crate) name: String,
    pub(crate) bytes: u64,
    /// A pack this app installed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) mine: bool,
}

#[derive(Serialize)]
pub(crate) struct AddonsInfo {
    /// `.../game/citadel/addons`, if the game was found.
    pub(crate) dir: Option<String>,
    /// The game's gameinfo.gi loads the addons folder.
    pub(crate) enabled: bool,
    /// `pakNN_dir.vpk` files already there.
    pub(crate) paks: Vec<AddonPak>,
    /// Pak -> the files kept of what stood there before, the first one first.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) backups: std::collections::BTreeMap<String, Vec<backups::Backup>>,
    /// The paks whose file from before Deadforge is in no backup.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) lost: Vec<String>,
    /// Older packs that are kept only for saved changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    for_saves: Option<backups::ForSaves>,
    /// Saves of the opened mod that were set aside.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) asides: Vec<extra::Aside>,
    /// The VPK you opened, when it is one of those.
    pub(crate) opened: Option<String>,
    /// The VPK you opened.
    pub(crate) vpk: String,
    /// It is the game's own archive: only the edits are packed.
    pub(crate) game: bool,
    /// First free `pakNN_dir.vpk` name.
    pub(crate) free: Option<String>,
    /// Deadlock is running (it only reads addons when it starts).
    pub(crate) running: bool,
    #[serde(flatten)]
    pub(crate) edits: EditCounts,
}

/// Whether the install around `dir` (its `game/citadel/addons`) mounts it as a `GAME` search path.
fn reads_addons(dir: &Path) -> bool {
    let root = dir.parent().and_then(Path::parent).and_then(Path::parent);
    let install = root.and_then(|r| dl_game::GameInstall::at(r).ok());
    install.is_some_and(|g| g.reads_addons(&dl_game::gameinfo::Settings::default()).unwrap_or(false))
}

pub(crate) fn addons_dir(layers: &Layers) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(d) = seams::ADDONS.lock().ok().and_then(|g| g.clone()) {
        return Some(d);
    }
    // The game VPK lives in game/citadel; the opened mod may already sit in game/citadel/addons.
    let from_base = layers.base().and_then(|b| b.dir_path().parent()).map(|d| d.join("addons"));
    let from_top =
        layers.top().dir_path().parent().filter(|d| d.file_name().map(|n| n.eq_ignore_ascii_case("addons")).unwrap_or(false)).map(|d| d.to_path_buf());
    let own = layers.opened_game().then(|| layers.top().dir_path().parent().map(|d| d.join("addons"))).flatten();
    own.or(from_base).filter(|d| d.is_dir()).or(from_top)
}

/// The order the game searches addon paks in: on NTFS the lower number first.
fn in_search_order(paks: &mut [AddonPak]) {
    paks.sort_by_key(|p| dl_game::addons::parse_slot(&p.name));
}

pub(crate) fn is_pak_name(n: &str) -> bool {
    dl_game::addons::parse_slot(n).is_some()
}

/// The author's Ko-fi page, in the default browser. A fixed address: the page can't open others.
#[tauri::command]
pub(crate) fn open_kofi() -> Result<(), String> {
    std::process::Command::new("explorer").arg("https://ko-fi.com/ceerel").spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Opens a web page or a `steam://` link as Windows does by itself.
pub(crate) fn open_url(url: &str) -> std::io::Result<()> {
    std::process::Command::new("explorer").arg(url).spawn().map(drop)
}

/// Asks Steam to start Deadlock.
fn play() -> std::io::Result<()> {
    open_url(&format!("steam://rungameid/{}", dl_game::APP_ID))
}

/// Start Deadlock through Steam. `Ok(false)` when it is already running.
#[tauri::command]
pub(crate) async fn start_game() -> Result<bool, AppError> {
    jobs::run_blocking(|| {
        if deadlock_running() {
            return Ok(false);
        }
        play().map_err(|e| format!("could not start Steam: {e}"))?;
        Ok::<_, String>(true)
    })
    .await
}

pub(crate) fn deadlock_running() -> bool {
    runs(&dl_data::newest().paths.install.exe)
}

/// Whether a program of this file name runs, in any case of letters.
#[cfg(windows)]
fn runs(exe: &str) -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    #[repr(C)]
    struct Entry {
        size: u32,
        usage: u32,
        id: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }
    extern "system" {
        fn CreateToolhelp32Snapshot(what: u32, id: u32) -> RawHandle;
        fn Process32FirstW(list: RawHandle, entry: *mut Entry) -> i32;
        fn Process32NextW(list: RawHandle, entry: *mut Entry) -> i32;
    }
    const PROCESSES: u32 = 2;
    let list = unsafe { CreateToolhelp32Snapshot(PROCESSES, 0) };
    if list as isize == -1 {
        return false;
    }
    let list = unsafe { OwnedHandle::from_raw_handle(list) };
    let size = std::mem::size_of::<Entry>() as u32;
    let mut e = Entry { size, usage: 0, id: 0, heap: 0, module: 0, threads: 0, parent: 0, priority: 0, flags: 0, exe: [0; 260] };
    let mut more = unsafe { Process32FirstW(list.as_raw_handle(), &mut e) };
    while more != 0 {
        let name = e.exe.split(|c| *c == 0).next().unwrap_or_default();
        if String::from_utf16_lossy(name).eq_ignore_ascii_case(exe) {
            return true;
        }
        more = unsafe { Process32NextW(list.as_raw_handle(), &mut e) };
    }
    false
}

#[cfg(test)]
mod running_tests {
    #[test]
    fn a_running_program_is_found_by_its_whole_name() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(super::runs(&me) && super::runs(&me.to_ascii_uppercase()));
        assert!(!super::runs(me.trim_end_matches(".exe")) && !super::runs(&me[1..]) && !super::runs(""));
    }
}

#[tauri::command(async)]
pub(crate) fn game_addons(state: State<AppState>) -> Result<AddonsInfo, String> {
    let layers = open_archive(&state)?;
    let opened = backups::opened_path(&state, &layers);
    let mut info = AddonsInfo {
        dir: None,
        enabled: false,
        paks: vec![],
        backups: Default::default(),
        lost: vec![],
        for_saves: None,
        asides: extra::asides(&opened),
        opened: None,
        vpk: opened.display().to_string(),
        game: layers.opened_game(),
        free: None,
        running: deadlock_running(),
        edits: EditCounts::of(&state.edits()),
    };
    let Some(dir) = addons_dir(&layers) else { return Ok(info) };
    info.enabled = reads_addons(&dir);
    let packs = backups::Packs::read(&dir.join("pak01_dir.vpk"));
    info.paks = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            is_pak_name(&name).then(|| AddonPak { bytes: e.metadata().map(|m| m.len()).unwrap_or(0), name, mine: packs.has(&state, &e.path()) })
        })
        .collect();
    in_search_order(&mut info.paks);
    info.opened = info.paks.iter().find(|p| is_same_file(&dir.join(&p.name), &opened)).map(|p| p.name.clone());
    let every = || (1..=99).map(|n| format!("pak{n:02}_dir.vpk"));
    info.free = every().find(|n| !info.paks.iter().any(|p| p.name.eq_ignore_ascii_case(n)));
    // Also of a pak that is gone.
    info.backups = every().map(|n| (backups::listed(&state, &packs, &dir.join(&n)), n)).filter(|(b, _)| !b.is_empty()).map(|(b, n)| (n, b)).collect();
    info.lost = info.backups.iter().filter(|(n, b)| packs.lost(&state, &dir.join(n), b)).map(|(n, _)| n.clone()).collect();
    info.for_saves = backups::for_saves(&state, &dir);
    info.dir = Some(dir.display().to_string());
    Ok(info)
}

/// Tells whether a file is still the one that was written.
pub(crate) type Stamp = Option<Mark>;

pub(crate) fn stamp(p: &Path) -> Stamp {
    mark(p)
}

/// A file in addons as this app last left it, and the backup of what was there first.
#[derive(Clone)]
pub(crate) struct Packed {
    pub(crate) stamp: Stamp,
    /// This app wrote it.
    pub(crate) mine: bool,
    pub(crate) backup: Option<String>,
}

/// Keeps a copy of the file at `out` before it is replaced. This session's own pack needs none, unless edits lie on it: these (`base`) or saved ones.
pub(crate) fn keep_backup(state: &AppState, out: &Path, base: bool) -> Result<Option<String>, String> {
    if !out.exists() {
        return Ok(None);
    }
    let known = held(&state.packed).get(out).filter(|w| w.stamp == stamp(out)).cloned();
    if let Some(w) = known.filter(|w| !(w.mine && (base || backups::has_saves_on(out)))) {
        let there = w.backup.filter(|b| Path::new(b).is_file());
        if w.mine || there.is_some() {
            return Ok(there);
        }
    }
    let backup = Some(backups::keep(out)?.display().to_string());
    held(&state.packed).insert(out.to_path_buf(), Packed { stamp: stamp(out), mine: false, backup: backup.clone() });
    Ok(backup)
}

#[derive(Serialize)]
pub(crate) struct TestResult {
    pub(crate) path: String,
    pub(crate) files: usize,
    pub(crate) edited: usize,
    pub(crate) bytes: u64,
    /// Copies of effects in the mod that nothing starts any more.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// Effects of the mod left out because the game never plays them.
    #[serde(skip_serializing_if = "is_zero")]
    unplayed: usize,
    /// Its ability data is not the game's of today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) other_data: bool,
    /// Where the old file was kept, when one was replaced.
    pub(crate) backup: Option<String>,
    /// Where the files are kept that another program put there while this was packed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) late: Option<String>,
    /// Files that were not in our pack any more, because something had changed it, and that are in it again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    put_back: Vec<String>,
    /// Older packs of ours that were deleted from the backups.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) dropped: Vec<String>,
    /// Why the pack could not be recorded as ours.
    #[serde(skip_serializing_if = "Option::is_none")]
    unrecorded: Option<String>,
    launched: bool,
}

/// Packs the opened mod with every edit into addons as `name`; over the opened file, the edits stay on the mod as it was.
#[tauri::command]
pub(crate) async fn test_in_game<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    name: String,
    launch: bool,
    omit_bundled_media: Option<bool>,
    leave_unplayed: Option<bool>,
) -> Result<TestResult, AppError> {
    jobs::run(app, "test", move |state, job| pack_into_addons(state, job, &name, launch, LeaveOut::of(omit_bundled_media, leave_unplayed))).await
}

/// Where a test pack goes, as it was found before anything is written.
struct Place {
    out: PathBuf,
    /// The file that is at `out`.
    seen: Stamp,
    /// The mod that is open.
    opened: PathBuf,
    /// It is the file at `out`.
    over_opened: bool,
    /// The edits lie on the file at `out` itself: its backup becomes what they lie on.
    base: bool,
    save_dir: PathBuf,
    save: Option<u32>,
    /// The pack is noted beside the save: a save that was not restored keeps its own note.
    noted: bool,
}

impl Place {
    fn find(state: &State<AppState>, layers: &Layers, name: &str, leave: LeaveOut) -> Result<Place, AppError> {
        if !is_pak_name(name) {
            return Err(AppError::user("the name must look like pak05_dir.vpk (the game only loads pak01..pak99 from addons)"));
        }
        let dir = addons_dir(layers).ok_or("the game's addons folder was not found: open the game VPK too (Browser page)")?;
        #[cfg(test)]
        seams::not_the_games(&dir);
        let out = dir.join(name);
        let opened = backups::opened_path(state, layers);
        let over_opened = is_same_file(&out, &opened);
        if leave.media && over_opened {
            // The opened mod would lose those files, and packing twice would lose its backup too.
            return Err("Leaving out voice and UI files would remove them from the mod you have open. Choose another pak name.".into());
        }
        let save_dir = extra::save_dir_for(&opened);
        Ok(Place {
            seen: stamp(&out),
            over_opened,
            base: over_opened && held(&state.replaced).is_none(),
            save: saves::sum(&save_dir),
            save_dir,
            noted: over_opened && !extra::has_unloaded_save(state, &opened),
            out,
            opened,
        })
    }

    /// Notes `pack`, about to be put there, as ours. Before it is there: a pack nobody noted could get its changes twice.
    fn note(&self, pack: &VpkArchive, top: &VpkArchive, original: Option<&PathBuf>) -> Result<(), String> {
        let content = backups::content_of(pack);
        let on = original.filter(|_| self.noted);
        let noted = on.map_or(Ok(()), |b| backups::note_installed(&self.save_dir, content.clone(), &self.out, top, b, self.save));
        noted.and(backups::remember(content, &self.out, top, &self.opened))
    }
}

/// The copy of what was at a place, made before a pack goes there.
struct Kept {
    backup: Option<String>,
    /// It was made just now.
    new: bool,
    /// What was known of the place before.
    known: Option<Packed>,
}

impl Kept {
    fn make(state: &AppState, at: &Place) -> Result<Kept, String> {
        let (there, known) = (backups::of(&at.out), held(&state.packed).get(&at.out).cloned());
        let backup = keep_backup(state, &at.out, at.base)?;
        let new = backup.as_ref().is_some_and(|b| !there.iter().any(|t| t == Path::new(b)));
        Ok(Kept { backup, new, known })
    }

    /// The pack was stopped: while the file is still there, the copy just made of it is one too many.
    fn take_back(&self, state: &AppState, at: &Place) {
        let Some(copy) = self.backup.as_ref().filter(|_| self.new && at.seen.is_some() && stamp(&at.out) == at.seen) else { return };
        if std::fs::remove_file(copy).is_ok() {
            let mut packed = held(&state.packed);
            match &self.known {
                Some(w) => packed.insert(at.out.clone(), w.clone()),
                None => packed.remove(&at.out),
            };
        }
    }
}

fn pack_into_addons(state: &State<AppState>, job: &dyn Progress, name: &str, launch: bool, leave: LeaveOut) -> Result<TestResult, AppError> {
    let _one = held(&state.files);
    let (of, layers, store) = state.now()?;
    let at = Place::find(state, &layers, name, leave)?;
    let plan = Plan::new(layers.clone(), &store, false, leave)?;
    let (left_out, unplayed, other_data) = (plan.left_out, plan.omit.effects.len(), plan.omit.other_data);
    let kept = Kept::make(state, &at)?;
    let original = if at.base { kept.backup.clone().map(PathBuf::from) } else { held(&state.replaced).as_ref().map(|r| r.original.clone()) };

    let (mut put_back, mut unrecorded, mut late) = (Vec::new(), None, Vec::new());
    let note = |pack: &VpkArchive| {
        if at.over_opened && !at.base {
            put_back = backups::taken_out(&at.out, pack, layers.top());
        }
        unrecorded = at.note(pack, layers.top(), original.as_ref()).err();
    };
    let place = |tmp: &Path| backups::put_over(tmp, &at.out, at.seen, &mut late).map_err(|e| format!("{}: {e}", at.out.display()));
    let wrote = write_pack_noted(job, &at.out, &layers, plan.edits, plan.only_edits, plan.omit, note, place);
    if wrote.as_ref().is_err_and(|e| e.kind() == ErrorKind::Cancelled) {
        kept.take_back(state, &at);
    }
    let (files, edited, bytes) = wrote.map_err(|e| if late.is_empty() { e } else { backups::with_late(e.into(), &late).into() })?;

    pack_is_there(state, of, &at, kept.backup.as_ref());
    let dropped = backups::drop_old(state, &at.out);
    let launched = launch && play().is_ok();
    Ok(TestResult {
        path: at.out.display().to_string(),
        files,
        edited,
        bytes,
        left_out,
        unplayed,
        other_data,
        backup: kept.backup,
        late: backups::listing(&late),
        put_back,
        dropped,
        unrecorded,
        launched,
    })
}

/// Remembers the pack at its place as ours; from now on the edits of mod number `of` lie on the `backup`, when they lay on the file there.
fn pack_is_there(state: &AppState, of: u64, at: &Place, backup: Option<&String>) {
    held(&state.packed).insert(at.out.clone(), Packed { stamp: stamp(&at.out), mine: true, backup: backup.cloned() });
    let Some(backup) = backup.filter(|_| at.base) else { return };
    let _edits = held(&state.store);
    let mut replaced = held(&state.replaced);
    if state.mod_no() == of {
        *replaced = Some(backups::Replaced { opened: at.opened.clone(), original: backup.into() });
    }
}

#[cfg(test)]
mod gameinfo_tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    const GAMEINFO: &str = "\"GameInfo\"\r\n{\r\n\tFileSystem\r\n\t{\r\n\t\tSearchPaths\r\n\t\t{\r\n\t\t\tGame_LowViolence\tcitadel_lv\r\n\t\t\tGame\t\t\t\tCitadel/Addons\r\n\t\t\tGame\t\t\t\tcitadel\r\n\t\t}\r\n\t}\r\n}\r\n";

    /// A fake install with these gameinfo files: does it read its addons folder?
    fn mounts(gameinfo: &str, branch: Option<&str>) -> bool {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!("df-gameinfo-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let citadel = root.join("game").join("citadel");
        std::fs::create_dir_all(citadel.join("addons")).unwrap();
        std::fs::write(citadel.join("pak01_dir.vpk"), b"x").unwrap();
        std::fs::write(citadel.join("gameinfo.gi"), gameinfo).unwrap();
        if let Some(b) = branch {
            std::fs::write(citadel.join("gameinfo_branchspecific.gi"), b).unwrap();
        }
        let got = super::reads_addons(&citadel.join("addons"));
        let _ = std::fs::remove_dir_all(&root);
        got
    }

    #[test]
    fn the_addons_path_is_a_game_search_path() {
        assert!(mounts(GAMEINFO, None));
        let off = [
            GAMEINFO.replace("\t\t\tGame\t\t\t\tCitadel/Addons", "\t\t\t// Game\t\t\t\tcitadel/addons"),
            GAMEINFO.replace("Citadel/Addons", "citadel/addons_old"),
            GAMEINFO.replace("Game\t\t\t\tCitadel", "Write\t\t\t\tCitadel"),
            GAMEINFO.replace("\t\tSearchPaths", "\t\t// paths\\\n\t\tSearchPaths"),
        ];
        for gi in off {
            assert!(!mounts(&gi, None), "{gi}");
        }
        assert!(!mounts("\"GameInfo\" {", None));
    }

    #[test]
    fn the_addons_path_is_mounted_as_the_engine_reads_gameinfo() {
        let on = [GAMEINFO.replace("Citadel/Addons", "citadel\\addons"), GAMEINFO.replace("Citadel/Addons", "./citadel//addons/")];
        for gi in on {
            assert!(mounts(&gi, None), "{gi}");
        }
        let off = GAMEINFO.replace("Citadel/Addons", "citadel/addons [$LINUX]");
        assert!(!mounts(&off, None), "{off}");
        let branch = "\"GameInfo\" { FileSystem { SearchPaths { Game citadel } } }";
        assert!(!mounts(GAMEINFO, Some(branch)), "the branch file's search paths replace the main ones");
    }

    #[test]
    fn addon_paks_are_listed_in_the_order_the_game_searches_them() {
        let mut paks: Vec<super::AddonPak> =
            ["pak10_dir.vpk", "PAK05_dir.vpk", "pak04_dir.vpk"].map(|n| super::AddonPak { name: n.into(), bytes: 0, mine: false }).into_iter().collect();
        super::in_search_order(&mut paks);
        assert_eq!(paks.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["pak04_dir.vpk", "PAK05_dir.vpk", "pak10_dir.vpk"]);
    }

    #[test]
    fn a_mod_manager_zip_holds_a_pak_the_game_mounts() {
        assert_eq!(super::dmm_pak_name(Some("pak42_dir.vpk".into())).unwrap(), "pak42_dir.vpk");
        assert_eq!(super::dmm_pak_name(None).unwrap(), "pak01_dir.vpk");
        for bad in ["pak00_dir.vpk", "pak123_dir.vpk", "pakxx_dir.vpk"] {
            assert!(super::dmm_pak_name(Some(bad.into())).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_the_paks_the_engine_mounts_are_addons() {
        for good in ["pak01_dir.vpk", "PAK99_DIR.VPK"] {
            assert!(super::is_pak_name(good), "{good}");
        }
        for bad in ["pak00_dir.vpk", "pak1_dir.vpk", "pak001_dir.vpk", "pak01_000.vpk", "pak0a_dir.vpk"] {
            assert!(!super::is_pak_name(bad), "{bad}");
        }
    }
}
