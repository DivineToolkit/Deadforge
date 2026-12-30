//! Opening a mod over the game, and looking through its files.

use std::path::Path;
use std::sync::Arc;

use dl_workspace::{DirResult, SearchResult, UnpackError, VpkOverview};
use s2_vpk::Layers;
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::{self, run_blocking, Progress};
use super::{archive_changed, backups, clear_voice, extra, held, modzip, open_archive, AppState, Edits};

/// The kind of the job here, that of every extract.
const EXTRACT: &str = "extract";

impl From<UnpackError> for AppError {
    fn from(e: UnpackError) -> AppError {
        AppError::refused(e.to_string())
    }
}

/// One folder level, for the tree / file list.
#[tauri::command]
pub(crate) async fn list_dir<R: Runtime>(app: AppHandle<R>, dir: String, game: Option<bool>) -> Result<DirResult, AppError> {
    run_blocking(move || {
        let layers = open_archive(&app.state())?;
        Ok::<_, AppError>(dl_workspace::list_dir(&layers, &dir, game == Some(true)))
    })
    .await
}

/// What the opened mod holds: file types, biggest files and top folders.
#[tauri::command]
pub(crate) async fn vpk_overview<R: Runtime>(app: AppHandle<R>) -> Result<VpkOverview, AppError> {
    run_blocking(move || Ok::<_, AppError>(dl_workspace::overview(open_archive(&app.state())?.top()))).await
}

/// A game VPK that is the opened file itself would only duplicate it.
pub(crate) fn is_same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Open a VPK. If it is not the game's own, the game VPK is put under it so files
/// the mod does not carry (voicelines, particles, ...) still show up. `game_path`
/// picks that VPK; without it the app looks near the opened file and in Steam folders.
/// Refuses while changes are not saved, unless `discard`.
#[tauri::command]
pub(crate) async fn open_vpk<R: Runtime>(app: AppHandle<R>, path: String, game_path: Option<String>, discard: Option<bool>) -> Result<SearchResult, AppError> {
    run_blocking(move || open_mod(&app.state::<AppState>(), path, game_path, discard == Some(true))).await
}

pub(crate) const NOT_SAVED: &str = "The opened mod has changes that are not saved. Save or discard them first.";

pub(crate) fn open_mod(state: &AppState, path: String, game_path: Option<String>, discard: bool) -> Result<SearchResult, AppError> {
    // Before a zip is unpacked for nothing; asked again under the lock below.
    if extra::is_dirty(state) && !discard {
        return Err(NOT_SAVED.into());
    }
    let path = modzip::vpk_of(&path)?;
    let opened = Path::new(&path);
    let top = state.game.opened(opened)?;
    let base = match game_path.filter(|g| !is_same_file(Path::new(g), opened)) {
        Some(g) => Some(state.game.archive(Path::new(&g)).map_err(|e| format!("game VPK {g}: {e}"))?),
        None => extra::game_for(opened).and_then(|g| state.game.archive(&g).ok()),
    };
    let layers = Layers::shared(top, base);
    let result = dl_workspace::search(&layers, "", None, false);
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
#[tauri::command]
pub(crate) async fn set_game_vpk<R: Runtime>(app: AppHandle<R>, path: Option<String>) -> Result<SearchResult, AppError> {
    run_blocking(move || set_game(&app.state(), path.as_deref().map(Path::new))).await
}

fn set_game(state: &State<AppState>, path: Option<&Path>) -> Result<SearchResult, AppError> {
    let _one = held(&state.files);
    let of = state.mod_no();
    let current = open_archive(state)?;
    let opened = backups::opened_path(state, &current);
    // After an install the file is the pack: the mod under it is the backup.
    let original = held(&state.replaced).as_ref().map(|r| r.original.clone());
    if original.is_some() && !backups::in_one_file(current.top()) {
        return Err("This mod comes in several files and your pack lies over it. Open it again, then change the game files.".into());
    }
    let top = state.game.opened(original.as_deref().unwrap_or(&opened))?;
    let base = match path.filter(|g| !is_same_file(g, &opened)) {
        Some(g) => Some(state.game.archive(g).map_err(|e| format!("game VPK {}: {e}", g.display()))?),
        None => None,
    };
    let layers = Layers::shared(top, base);
    let mut result = dl_workspace::search(&layers, "", None, false);
    result.layers.mod_path = opened.display().to_string();
    {
        let _edits = state.edits_of(of)?;
        *held(&state.vpk) = Some(Arc::new(layers));
    }
    state.previews.clear();
    clear_voice(state);
    archive_changed(state);
    Ok(result)
}

/// Files whose path holds every word of `query`, or of one of `also`, of the types `exts`; `game` = the game's files too.
#[tauri::command]
pub(crate) async fn search_vpk<R: Runtime>(
    app: AppHandle<R>,
    query: String,
    also: Option<Vec<String>>,
    exts: Option<Vec<String>>,
    game: Option<bool>,
) -> Result<SearchResult, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let layers = open_archive(&state)?;
        let mut found = dl_workspace::search_either(&layers, &query, also.as_deref().unwrap_or_default(), exts.as_deref(), game == Some(true));
        found.layers.mod_path = backups::opened_path(&state, &layers).display().to_string();
        Ok::<_, AppError>(found)
    })
    .await
}

/// Extract the given entry paths into `out_dir`, all or none. Returns how many were written.
#[tauri::command]
pub(crate) async fn extract_entries<R: Runtime>(app: AppHandle<R>, paths: Vec<String>, out_dir: String) -> Result<usize, AppError> {
    jobs::run(app, EXTRACT, move |state, job| extract(state, job, &paths, Path::new(&out_dir))).await
}

fn extract(state: &State<AppState>, job: &dyn Progress, paths: &[String], out_dir: &Path) -> Result<usize, AppError> {
    let layers = open_archive(state)?;
    dl_workspace::unpack(paths, out_dir, out_dir, |done, total, p| job.go_on(done, total, p), |i, to| layers.extract(&paths[i], to))?;
    Ok(paths.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{error, open, open_with, Files};
    use serde_json::{json, Value};
    use std::sync::Mutex;
    use tauri::Listener;

    /// A mod of `a/b/one.txt` and `two.txt`, and a game that has `a/three.vtex_c` besides.
    fn small(f: &Files) -> std::path::PathBuf {
        let own = f.0.join("mods").join("small_dir.vpk");
        s2_vpk::write_vpk(&own, &[("a/b/one.txt".to_string(), b"one".to_vec()), ("two.txt".into(), b"second".to_vec())]).unwrap();
        f.game(vec![("a/three.vtex_c".into(), b"game".to_vec())]);
        own
    }

    #[test]
    fn the_page_sees_what_the_mod_and_the_game_hold() {
        let f = Files::new();
        let own = small(&f);
        let h = Harness::new();
        let one = json!({ "path": "a/b/one.txt", "size": 3, "ext": "txt", "origin": "mod" });
        let two = json!({ "path": "two.txt", "size": 6, "ext": "txt", "origin": "mod" });
        let three = json!({ "path": "a/three.vtex_c", "size": 4, "ext": "vtex_c", "origin": "game" });
        let layers = json!({ "mod_path": own, "mod_files": 2, "game_path": f.game_vpk(), "game_files": 1 });
        let all = json!({ "total_files": 2, "matches": 2, "exts": { "txt": 2 }, "rows": [two, one], "layers": layers });
        assert_eq!(open_with(&h, &f, &own, json!({})).ok(), &all);
        assert_eq!(h.call("search_vpk", json!({ "query": "" })).ok(), &all);
        let found = h.call("search_vpk", json!({ "query": "a/", "game": true, "exts": ["vtex_c"] }));
        assert_eq!(found.ok(), &json!({ "total_files": 3, "matches": 1, "exts": { "txt": 1, "vtex_c": 1 }, "rows": [three], "layers": layers }));

        let folder = |name: &str, n: usize| json!({ "name": name, "file_count": n });
        assert_eq!(h.call("list_dir", json!({ "dir": "" })).ok(), &json!({ "folders": [folder("a", 1)], "files": [two] }));
        assert_eq!(h.call("list_dir", json!({ "dir": "a", "game": true })).ok(), &json!({ "folders": [folder("b", 1)], "files": [three] }));
        let sums = json!({ "files": 2, "bytes": 9, "kinds": [{ "ext": "txt", "count": 2, "bytes": 9 }],
            "biggest": [["two.txt", 6], ["a/b/one.txt", 3]], "folders": [["two.txt", 1, 6], ["a/b", 1, 3]] });
        assert_eq!(h.call("vpk_overview", json!({})).ok(), &sums);

        let bare = h.call("set_game_vpk", json!({ "path": null })).ok().clone();
        assert_eq!(bare["layers"], json!({ "mod_path": own, "mod_files": 2, "game_path": null, "game_files": 0 }));
        assert_eq!(h.call("set_game_vpk", json!({ "path": f.game_vpk() })).ok()["layers"], layers);
    }

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        let own = small(&f);
        let h = Harness::new();
        let calls = [
            ("list_dir", json!({ "dir": "" })),
            ("vpk_overview", json!({})),
            ("search_vpk", json!({ "query": "" })),
            ("set_game_vpk", json!({ "path": null })),
            ("extract_entries", json!({ "paths": ["two.txt"], "outDir": f.0.join("out") })),
        ];
        for (cmd, args) in calls {
            assert_eq!(error(h.call(cmd, args)), "no VPK open", "{cmd}");
        }
        assert!(!f.0.join("out").exists());
        let gone = f.0.join("gone_dir.vpk");
        let why = s2_vpk::VpkArchive::open(&gone).err().unwrap().to_string();
        assert_eq!(error(open_with(&h, &f, &gone, json!({}))), why);
        let no_game = format!("game VPK {}: {why}", gone.display());
        assert_eq!(error(open_with(&h, &f, &own, json!({ "gamePath": gone }))), no_game);
        open(&h, &f, &own);
        assert_eq!(error(h.call("set_game_vpk", json!({ "path": gone }))), no_game);
        assert_eq!(h.call("search_vpk", json!({ "query": "" })).ok()["layers"]["game_files"], 1, "the game stays under it");
    }

    /// Extracts as the page does and gives the reply and the job's last event; with `cancel` the page cancels at the first.
    fn extracted(h: &Harness, args: Value, cancel: bool) -> (Reply, Value) {
        let last: Arc<Mutex<Value>> = Arc::default();
        let (sink, app) = (last.clone(), h.window());
        let id = h.window().listen_any("job", move |e| {
            let e: Value = serde_json::from_str(e.payload()).unwrap();
            if cancel {
                app.state::<jobs::Jobs>().cancel(e["id"].as_u64().unwrap());
            }
            *held(&sink) = e;
        });
        let reply = h.call("extract_entries", args);
        h.window().unlisten(id);
        let last = held(&last).clone();
        assert_eq!((&last["kind"], &last["over"]), (&json!("extract"), &json!(true)));
        (reply, last)
    }

    #[test]
    fn files_are_extracted_as_a_job_all_or_none() {
        let f = Files::new();
        let own = small(&f);
        let out = f.0.join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("two.txt"), "there before").unwrap();
        let h = Harness::new();
        open(&h, &f, &own);
        let args = |paths: &[&str]| json!({ "paths": paths, "outDir": out });
        let untouched = || {
            assert_eq!(std::fs::read(out.join("two.txt")).unwrap(), b"there before");
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
        };

        let (r, last) = extracted(&h, args(&["two.txt", "a/three.vtex_c"]), true);
        assert!(matches!(&r, Reply::Err(e) if e["job"] == last["id"]), "the error names its job: {r:?}");
        assert_eq!((error(r).as_str(), &last["outcome"]), ("Cancelled.", &json!("cancelled")));
        untouched();
        let (r, last) = extracted(&h, args(&["two.txt", "none.txt"]), false);
        assert_eq!(last["outcome"], "failed");
        assert!(error(r).starts_with("none.txt: "));
        untouched();
        assert_eq!(extracted(&h, args(&[]), false).0.ok(), &json!(0));

        let (r, last) = extracted(&h, args(&["two.txt", "a/three.vtex_c"]), false);
        assert_eq!((r.ok(), &last["done"], &last["total"], &last["outcome"]), (&json!(2), &json!(2), &json!(2), &json!("done")));
        assert_eq!(std::fs::read(out.join("two.txt")).unwrap(), b"second");
        assert_eq!(std::fs::read(out.join("a/three.vtex_c")).unwrap(), b"game");
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2);
    }
}
