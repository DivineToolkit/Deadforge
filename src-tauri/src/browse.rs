//! Opening a mod over the game, and looking through its files.

use s2_vpk::{Layers, Origin, VpkEntry};
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

use super::{archive_changed, backups, clear_voice, extra, held, modzip, open_archive, AppState, Edits};

/// Max rows sent to the UI per query. Deadlock's pak01 has a very large file
/// count, so the UI shows a window of results and relies on search to narrow.
const MAX_ROWS: usize = 2000;

#[derive(Serialize)]
pub(crate) struct EntryInfo {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) ext: String,
    /// `mod` (in the opened VPK) or `game` (filled in from the game VPK).
    pub(crate) origin: String,
}

fn entry_info(origin: Origin, e: VpkEntry<'_>) -> EntryInfo {
    EntryInfo { path: e.path().to_owned(), size: e.size(), ext: e.extension().to_string(), origin: origin.as_str().to_string() }
}

/// What is stacked: the opened VPK and the game VPK under it.
#[derive(Serialize)]
pub(crate) struct LayerInfo {
    mod_path: String,
    pub(crate) mod_files: usize,
    pub(crate) game_path: Option<String>,
    /// Files only the game VPK has (what gets filled in).
    pub(crate) game_files: usize,
}

fn layer_info(l: &Layers) -> LayerInfo {
    let (mod_files, game_files) = l.counts();
    LayerInfo { mod_path: l.top().dir_path().display().to_string(), mod_files, game_path: l.base().map(|b| b.dir_path().display().to_string()), game_files }
}

#[derive(Serialize)]
pub(crate) struct SearchResult {
    total_files: usize,
    /// Files that match, of the asked types.
    pub(crate) matches: usize,
    /// How many files of each extension match, whatever types were asked for.
    exts: std::collections::BTreeMap<String, usize>,
    pub(crate) rows: Vec<EntryInfo>,
    pub(crate) layers: LayerInfo,
}

fn to_result(layers: &Layers, query: &str) -> SearchResult {
    to_result_with(layers, query, None, false)
}

/// Files whose path holds every word of `query`, of the types `exts`. `game` = the game's own files too, not only the opened mod's.
fn to_result_with(layers: &Layers, query: &str, exts: Option<&[String]>, game: bool) -> SearchResult {
    let mut words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    // The longest word finds the fewest files.
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    let first = words.first().cloned().unwrap_or_default();
    let mut r = SearchResult { total_files: 0, matches: 0, exts: Default::default(), rows: Vec::new(), layers: layer_info(layers) };
    let mut take = |origin: Origin, e: VpkEntry<'_>| {
        if words.len() > 1 {
            let path = e.path().to_lowercase();
            if !words[1..].iter().all(|w| path.contains(w)) {
                return;
            }
        }
        let ext = e.extension();
        match r.exts.get_mut(ext) {
            Some(n) => *n += 1,
            None => drop(r.exts.insert(ext.to_string(), 1)),
        }
        if exts.is_some_and(|x| !x.iter().any(|x| x == ext)) {
            return;
        }
        r.matches += 1;
        if r.rows.len() < MAX_ROWS {
            r.rows.push(entry_info(origin, e));
        }
    };
    if game && layers.has_base() {
        layers.search(&first).for_each(|(o, e)| take(o, e));
        r.total_files = layers.total();
    } else {
        layers.top().search(&first).for_each(|e| take(Origin::Mod, e));
        r.total_files = layers.top().entries().len();
    }
    r
}

#[derive(Serialize)]
pub(crate) struct FolderRow {
    pub(crate) name: String,
    file_count: usize,
}

#[derive(Serialize)]
pub(crate) struct DirResult {
    pub(crate) folders: Vec<FolderRow>,
    pub(crate) files: Vec<EntryInfo>,
}

/// One folder level, for the tree / file list.
#[tauri::command]
pub(crate) fn list_dir(dir: String, game: Option<bool>, state: State<AppState>) -> Result<DirResult, String> {
    let vpk = open_archive(&state)?;
    if game == Some(true) && vpk.has_base() {
        let l = vpk.read_dir(&dir);
        return Ok(DirResult {
            folders: l.folders.into_iter().map(|f| FolderRow { name: f.name, file_count: f.file_count }).collect(),
            files: l.files.into_iter().map(|(o, e)| entry_info(o, e)).collect(),
        });
    }
    let listing = vpk.top().read_dir(&dir); // the opened VPK only, not the game fill-in
    Ok(DirResult {
        folders: listing.folders.into_iter().map(|f| FolderRow { name: f.name, file_count: f.file_count }).collect(),
        files: listing.files.into_iter().map(|e| entry_info(Origin::Mod, e)).collect(),
    })
}

#[derive(Serialize)]
pub(crate) struct KindStat {
    pub(crate) ext: String,
    pub(crate) count: usize,
    pub(crate) bytes: u64,
}

#[derive(Serialize)]
pub(crate) struct VpkOverview {
    pub(crate) files: usize,
    pub(crate) bytes: u64,
    pub(crate) kinds: Vec<KindStat>,
    biggest: Vec<(String, u64)>,
    pub(crate) folders: Vec<(String, usize, u64)>,
}

/// What the opened mod holds: file types, biggest files and top folders.
#[tauri::command(async)]
pub(crate) fn vpk_overview(state: State<AppState>) -> Result<VpkOverview, String> {
    let l = open_archive(&state)?;
    let mut kinds: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
    let mut folders: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
    let mut all: Vec<(String, u64)> = Vec::new();
    let (mut files, mut bytes) = (0usize, 0u64);
    for e in l.top().entries() {
        let size = e.size();
        files += 1;
        bytes += size;
        let ext = e.path().rsplit_once('.').map(|x| x.1.to_string()).unwrap_or_default();
        let k = kinds.entry(ext).or_default();
        k.0 += 1;
        k.1 += size;
        let top: Vec<&str> = e.path().splitn(3, '/').collect();
        let f = if top.len() > 2 { format!("{}/{}", top[0], top[1]) } else { top[0].to_string() };
        let fo = folders.entry(f).or_default();
        fo.0 += 1;
        fo.1 += size;
        all.push((e.path().to_owned(), size));
    }
    all.sort_by(|a, b| b.1.cmp(&a.1));
    all.truncate(8);
    let mut kinds: Vec<KindStat> = kinds.into_iter().map(|(ext, (count, bytes))| KindStat { ext, count, bytes }).collect();
    kinds.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    let mut folders: Vec<(String, usize, u64)> = folders.into_iter().map(|(k, (c, b))| (k, c, b)).collect();
    folders.sort_by(|a, b| b.2.cmp(&a.2));
    folders.truncate(8);
    Ok(VpkOverview { files, bytes, kinds, biggest: all, folders })
}

/// A game VPK that is the opened file itself would only duplicate it.
pub(crate) fn is_same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Open a VPK. If it is not the game's own, the game VPK is put under it so files
/// the mod does not carry (voicelines, particles, ...) still show up. `game_path`
/// picks that VPK; without it the app looks near the opened file and in Steam folders.
/// Refuses while changes are not saved, unless `discard`.
#[tauri::command(async)]
pub(crate) fn open_vpk(path: String, game_path: Option<String>, discard: Option<bool>, state: State<AppState>) -> Result<SearchResult, String> {
    open_mod(&state, path, game_path, discard == Some(true))
}

pub(crate) const NOT_SAVED: &str = "The opened mod has changes that are not saved. Save or discard them first.";

pub(crate) fn open_mod(state: &AppState, path: String, game_path: Option<String>, discard: bool) -> Result<SearchResult, String> {
    // Before a zip is unpacked for nothing; asked again under the lock below.
    if extra::is_dirty(state) && !discard {
        return Err(NOT_SAVED.into());
    }
    let path = modzip::vpk_of(&path)?;
    let opened = std::path::Path::new(&path);
    let top = state.game.opened(opened).map_err(|e| e.to_string())?;
    let base = match game_path.filter(|g| !is_same_file(std::path::Path::new(g), opened)) {
        Some(g) => Some(state.game.archive(std::path::Path::new(&g)).map_err(|e| format!("game VPK {g}: {e}"))?),
        None => dl_game::guess_game_vpk(opened).and_then(|g| state.game.archive(&g).ok()),
    };
    let layers = Layers::shared(top, base);
    let result = to_result(&layers, "");
    extra::save_catches_up(state, opened, layers.top());
    // One step under the store's lock, so an edit lands before it or not at all.
    let mut edits = held(&state.store);
    if extra::is_unsaved(state, &edits) && !discard {
        return Err(NOT_SAVED.into());
    }
    state.mod_no.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    *held(&state.vpk) = Some(Arc::new(layers));
    clear_voice(state); // index belongs to the old archive
    *edits = Edits::default(); // edits belong to the old VPK
    state.previews.clear();
    extra::clear_history(state);
    *held(&state.replaced) = None;
    Ok(result)
}

/// Attach, change or (with `None`) remove the game VPK under the open VPK.
#[tauri::command(async)]
pub(crate) fn set_game_vpk(path: Option<String>, state: State<AppState>) -> Result<SearchResult, String> {
    let _one = held(&state.files);
    let of = state.mod_no();
    let current = open_archive(&state)?;
    let opened = backups::opened_path(&state, &current);
    // After an install the file is the pack: the mod under it is the backup.
    let original = held(&state.replaced).as_ref().map(|r| r.original.clone());
    if original.is_some() && !backups::in_one_file(current.top()) {
        return Err("This mod comes in several files and your pack lies over it. Open it again, then change the game files.".into());
    }
    let top = state.game.opened(original.as_deref().unwrap_or(&opened)).map_err(|e| e.to_string())?;
    let base = match path.as_ref().filter(|g| !is_same_file(std::path::Path::new(g.as_str()), &opened)) {
        Some(g) => Some(state.game.archive(std::path::Path::new(g)).map_err(|e| format!("game VPK {g}: {e}"))?),
        None => None,
    };
    let layers = Layers::shared(top, base);
    let mut result = to_result(&layers, "");
    result.layers.mod_path = opened.display().to_string();
    {
        let _edits = state.edits_of(of)?;
        *held(&state.vpk) = Some(Arc::new(layers));
    }
    state.previews.clear();
    clear_voice(&state);
    archive_changed(&state);
    Ok(result)
}

#[tauri::command]
pub(crate) fn search_vpk(query: String, exts: Option<Vec<String>>, game: Option<bool>, state: State<AppState>) -> Result<SearchResult, String> {
    let vpk = open_archive(&state)?;
    let mut r = to_result_with(&vpk, &query, exts.as_deref(), game == Some(true));
    r.layers.mod_path = backups::opened_path(&state, &vpk).display().to_string();
    Ok(r)
}

/// Extract the given entry paths into `out_dir`. Returns how many were written.
#[tauri::command]
pub(crate) fn extract_entries(paths: Vec<String>, out_dir: String, state: State<AppState>) -> Result<usize, String> {
    let vpk = open_archive(&state)?;
    let mut n = 0;
    for p in &paths {
        vpk.extract(p, &out_dir).map_err(|e| format!("{p}: {e}"))?;
        n += 1;
    }
    Ok(n)
}
