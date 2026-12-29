//! Getting things out: any files as a VPK of their own, mods of the library as files or one
//! VPK, models with everything they use; and the cheap data behind thumbnails.

use super::error::AppError;
use super::images::{Ask, Source};
use super::install::{may_write, put_at};
use super::jobs::{self, run_blocking, Passes, Progress};
use super::{effect, is_same_file, open_archive, open_url, view, view_of, AppState, VpkResolver};
use dl_images::{picture, samples::Samples};
use dl_preview::ModelSession;
pub(crate) use dl_workspace::game_path;
use dl_workspace::Blob;
use s2_vpk::VpkArchive;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, Runtime, State};

/// The kind of the jobs here.
const EXTRACT: &str = "extract";

#[derive(Serialize)]
pub struct VpkOut {
    path: String,
    files: usize,
    bytes: u64,
}

/// At start: deletes what a crash left half written in the folders the app itself writes to.
pub fn clean_up() {
    let addons = super::extra::game_pak().and_then(|p| Some(p.parent()?.join("addons")));
    addons.iter().for_each(|d| dl_workspace::sweep(d));
    dl_workspace::sweep(&std::env::temp_dir());
}

/// Write `files`, of `bytes` in all, as the VPK `output`, one at a time. They tell `job` themselves; it can stop the pack until it is placed.
fn write_checked<B: Into<Blob>>(
    job: &dyn Progress,
    total: usize,
    bytes: u64,
    output: &str,
    files: impl IntoIterator<Item = Result<(String, B), AppError>>,
) -> Result<VpkOut, AppError> {
    let passes = Passes::new(job, 2, bytes);
    passes.at(0, 0, bytes);
    let mut files = files.into_iter().peekable();
    if files.peek().is_none() {
        return Err("there is nothing to put in the VPK".into());
    }
    if !output.to_lowercase().ends_with(".vpk") {
        return Err(AppError::user("the file name must end with .vpk"));
    }
    let out = Path::new(output);
    may_write(out)?;
    let mut read = 0;
    let files = files.map(|f| {
        let (p, b) = f?;
        let b: Blob = b.into();
        read += b.len() as u64;
        passes.at(0, read, bytes);
        Ok((p, b))
    });
    let files = dl_workspace::write_pack_watched(
        out,
        files,
        |done, of| {
            passes.at(1, done, of);
            job.go_on(total, total, "")
        },
        |pack, tmp| {
            drop(pack);
            passes.at(1, 1, 1);
            job.go_on(total, total, "")?;
            put_at(tmp, out)
        },
    )?;
    Ok(VpkOut { path: output.into(), files, bytes: std::fs::metadata(out).map(|m| m.len()).unwrap_or(0) })
}

fn not_opened(output: &str, state: &State<AppState>) -> Result<(), AppError> {
    if let Ok(l) = open_archive(state) {
        let out = Path::new(output);
        if is_same_file(out, l.top().dir_path()) || l.base().is_some_and(|b| is_same_file(out, b.dir_path())) {
            return Err(AppError::user("pick another file: that one is open here and would be overwritten"));
        }
    }
    Ok(())
}

/// The most `extract_vpk` puts in one VPK.
const MOST: u64 = 3_500_000_000;

/// The given files and everything under the given folders (your changes included), as a VPK.
/// `game` = the game's files in those folders too.
#[tauri::command]
pub async fn extract_vpk<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<String>,
    folders: Vec<String>,
    game: Option<bool>,
    output: String,
) -> Result<VpkOut, AppError> {
    jobs::run(app, EXTRACT, move |state, job| extract_to_vpk(state, job, paths, &folders, game == Some(true), &output)).await
}

fn extract_to_vpk(state: &State<AppState>, job: &dyn Progress, paths: Vec<String>, folders: &[String], game: bool, output: &str) -> Result<VpkOut, AppError> {
    let l = open_archive(state)?;
    not_opened(output, state)?;
    let v = view(state)?;
    let edits = v.edits();
    let mut want: BTreeMap<String, ()> = paths.into_iter().map(|p| (p, ())).collect();
    for f in folders {
        let pre = if f.is_empty() { String::new() } else { format!("{}/", f.trim_matches('/')) };
        want.extend(l.top().entries().iter().filter(|e| e.path().starts_with(&pre)).map(|e| (e.path().to_owned(), ())));
        want.extend(edits.keys().filter(|p| p.starts_with(&pre)).map(|p| (p.clone(), ())));
        if game {
            want.extend(l.entries().filter(|(_, e)| e.path().starts_with(&pre)).map(|(_, e)| (e.path().to_owned(), ())));
        }
    }
    let too_much = || AppError::user("that is more than 3.5 GB: pick less");
    let size = |p: &str| edits.get(p).map_or_else(|| l.get(p).map_or(0, |(_, e)| e.size()), |b| b.len() as u64);
    let bytes = want.keys().map(|p| size(p)).sum::<u64>();
    if bytes > MOST {
        return Err(too_much());
    }
    let (count, mut total) = (want.len(), 0u64);
    let files = want.into_keys().enumerate().map(|(i, p)| {
        job.go_on(i, count, &p)?;
        let b = v.current(&p).map_err(|e| format!("{p}: {e}"))?;
        // As in a pack: a larger Panorama image gets its drawn size.
        let b = dl_images::panorama::filled(&l, &game_path(&p), &b).map_err(String::from)?.map_or(b, Blob::from);
        total += b.len() as u64;
        if total > MOST {
            return Err(too_much());
        }
        Ok((p, b))
    });
    write_checked(job, count, bytes, output, files)
}

/// Every file under some folders, on disk.
#[tauri::command]
pub async fn extract_folder<R: Runtime>(app: AppHandle<R>, dir: String, out_dir: String, game: Option<bool>) -> Result<usize, AppError> {
    jobs::run(app, EXTRACT, move |state, job| extract_to_folder(state, job, &dir, Path::new(&out_dir), game == Some(true))).await
}

fn extract_to_folder(state: &State<AppState>, job: &dyn Progress, dir: &str, out_dir: &Path, game: bool) -> Result<usize, AppError> {
    let l = open_archive(state)?;
    let pre = if dir.is_empty() { String::new() } else { format!("{}/", dir.trim_matches('/')) };
    let list: Vec<String> = if game {
        l.entries().filter(|(_, e)| e.path().starts_with(&pre)).map(|(_, e)| e.path().to_owned()).collect()
    } else {
        l.top().entries().iter().filter(|e| e.path().starts_with(&pre)).map(|e| e.path().to_owned()).collect()
    };
    dl_workspace::unpack(&list, out_dir, out_dir, |done, total, p| job.go_on(done, total, p), |i, to| l.extract(&list[i], to))?;
    Ok(list.len())
}

/// Every changed file, for the list of what would be packed.
#[tauri::command]
pub async fn edited_paths<R: Runtime>(app: AppHandle<R>) -> Result<Vec<String>, AppError> {
    // Without a mod nothing is changed.
    run_blocking(move || Ok::<_, AppError>(view(&app.state::<AppState>()).map(|v| v.edits().into_keys().collect()).unwrap_or_default())).await
}

pub(crate) fn library_pak(dir: &str, id: &str) -> Result<PathBuf, String> {
    let file = Path::new(dir).join(id);
    if id.contains("..") || id.contains(':') || !file.is_file() {
        return Err(format!("{id}: not found in the addons folder"));
    }
    Ok(file)
}

#[derive(Serialize)]
pub struct FilesOut {
    path: String,
    files: usize,
}

/// Unpack a mod of the library into a new folder `name` in `out_dir`.
#[tauri::command]
pub async fn library_extract<R: Runtime>(app: AppHandle<R>, dir: String, id: String, out_dir: String, name: String) -> Result<FilesOut, AppError> {
    jobs::run(app, EXTRACT, move |_, job| unpack_mod(job, &dir, &id, Path::new(&out_dir), &name)).await
}

fn unpack_mod(job: &dyn Progress, dir: &str, id: &str, out_dir: &Path, name: &str) -> Result<FilesOut, AppError> {
    let v = VpkArchive::open(library_pak(dir, id)?)?;
    let clean: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let base = out_dir.join(if clean.is_empty() { "mod" } else { clean });
    let mut out = base.clone();
    let mut i = 2;
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    while let Err(e) = std::fs::create_dir(&out) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.to_string().into());
        }
        out = base.with_file_name(format!("{} ({i})", base.file_name().unwrap_or_default().to_string_lossy()));
        i += 1;
    }
    let entries: Vec<_> = v.entries().iter().collect();
    let list: Vec<String> = entries.iter().map(|e| e.path().to_owned()).collect();
    // The new folder is empty until all of it is there.
    dl_workspace::unpack(&list, out_dir, &out, |done, total, p| job.go_on(done, total, p), |i, to| v.extract(entries[i], to))
        .inspect_err(|_: &AppError| drop(std::fs::remove_dir(&out)))?;
    Ok(FilesOut { path: out.display().to_string(), files: list.len() })
}

/// A mod of the library (its `_000` parts too) as one VPK file.
#[tauri::command]
pub async fn library_vpk<R: Runtime>(app: AppHandle<R>, dir: String, id: String, output: String) -> Result<VpkOut, AppError> {
    jobs::run(app, EXTRACT, move |_, job| mod_to_vpk(job, &dir, &id, &output)).await
}

fn mod_to_vpk(job: &dyn Progress, dir: &str, id: &str, output: &str) -> Result<VpkOut, AppError> {
    let src = library_pak(dir, id)?;
    if is_same_file(&src, Path::new(output)) {
        return Err(AppError::user("pick another file than the mod itself"));
    }
    let v = VpkArchive::open(&src)?;
    dl_workspace::fits(v.entries().iter().map(|e| (e.path(), e.size())))?;
    let count = v.entries().len();
    let files = v.entries().iter().enumerate().map(|(i, e)| {
        job.go_on(i, count, e.path())?;
        Ok((e.path().to_owned(), v.read(e).map_err(|x| format!("{}: {x}", e.path()))?))
    });
    write_checked(job, count, v.entries().iter().map(|e| e.size()).sum(), output, files)
}

#[tauri::command]
pub async fn library_reveal(dir: String, id: String) -> Result<(), AppError> {
    run_blocking(move || reveal(&library_pak(&dir, &id)?)).await
}

/// Show a file in Windows Explorer.
fn reveal(f: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let p = f.display().to_string().replace('/', "\\");
    std::process::Command::new("explorer").raw_arg(format!("/select,\"{p}\"")).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// The web pages the app can open. Fixed addresses: the page can't open others.
#[tauri::command]
pub async fn open_link(which: String) -> Result<(), AppError> {
    let url = match which.as_str() {
        "deadlocker" => "https://deadlocker.net",
        "divineskins" => "https://divineskins.gg",
        _ => return Err("unknown link".into()),
    };
    run_blocking(move || open_url(url).map_err(|e| e.to_string())).await
}

/// Game models and everything they use, as one VPK (from the Extractor's game files).
#[tauri::command]
pub async fn extractor_vpk<R: Runtime>(app: AppHandle<R>, paths: Vec<String>, output: String) -> Result<VpkOut, AppError> {
    jobs::run(app, EXTRACT, move |state, job| models_to_vpk(state, job, &paths, &output)).await
}

fn models_to_vpk(state: &State<AppState>, job: &dyn Progress, paths: &[String], output: &str) -> Result<VpkOut, AppError> {
    not_opened(output, state)?;
    let l = super::extra::extractor(state)?;
    if is_same_file(Path::new(output), l.top().dir_path()) {
        return Err(AppError::user("pick another file: that is the game's own"));
    }
    // First only which files, one model at a time; what several use goes in once.
    let mut seen = HashSet::new();
    let mut list: Vec<(String, u64)> = Vec::new();
    for p in paths {
        let gathered = dl_model::model_swap::gather(p, p, |x| job.go_on(0, 0, x).ok().and_then(|()| l.read(x).ok()));
        // Stopped: what it gathered is not all.
        job.go_on(0, 0, p)?;
        let files = gathered.map_err(|e| format!("{p}: {e}"))?.files.into_iter();
        list.extend(files.map(|(f, b)| (f, b.len() as u64)).filter(|(f, _)| seen.insert(f.clone())));
    }
    dl_workspace::fits(list.iter().map(|(p, size)| (p.as_str(), *size)))?;
    let files = list.iter().enumerate().map(|(i, (p, _))| {
        job.go_on(i, list.len(), p)?;
        Ok((p.clone(), l.read(p).map_err(|e| format!("{p}: {e}"))?))
    });
    write_checked(job, list.len(), list.iter().map(|f| f.1).sum(), output, files)
}

// ---- Thumbnails -----------------------------------------------------------------------------

/// A model with small textures, for its thumbnail. Does not push models out of the viewer's cache.
#[tauri::command]
pub async fn model_thumb_glb<R: Runtime>(app: AppHandle<R>, path: String) -> Result<tauri::ipc::Response, AppError> {
    jobs::thumbnails().run(move || small_model(&app.state(), &path)).await
}

fn small_model(state: &State<AppState>, path: &str) -> Result<tauri::ipc::Response, AppError> {
    if let Some(p) = state.previews.get(path) {
        return Ok(tauri::ipc::Response::new(p.glb.clone()));
    }
    // Without a mod it is the game's.
    let (layers, edits) = effect::layers(state)?;
    let v = view_of(layers, &edits);
    let bytes = v.current(path)?;
    let src = VpkResolver(v);
    let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(s.glb(&src, 256).map_err(|e| e.to_string())?))
}

/// For each folder in `dir`, a few files to picture it with: its main model, else pictures.
#[tauri::command]
pub async fn dir_samples<R: Runtime>(app: AppHandle<R>, dir: String, game: Option<bool>) -> Result<HashMap<String, Vec<String>>, AppError> {
    run_blocking(move || samples_in(&app.state(), &dir, game == Some(true))).await
}

fn samples_in(state: &State<AppState>, dir: &str, game: bool) -> Result<HashMap<String, Vec<String>>, AppError> {
    let l = open_archive(state)?;
    let mut samples = Samples::of(dir);
    for e in l.top().entries() {
        samples.see(e.path(), e.size());
    }
    if game {
        for (_, e) in l.entries() {
            samples.see(e.path(), e.size());
        }
    }
    Ok(samples.into_map())
}

/// Where the page finds an image of the opened mod at `max` size. `original` = without your changes.
#[tauri::command]
pub async fn image_png<R: Runtime>(app: AppHandle<R>, path: String, original: bool, max: Option<u32>) -> Result<String, AppError> {
    let source = if original { Source::Below } else { Source::Mod };
    let ask = Ask { source, path, max: max.unwrap_or(4096), opaque: false };
    jobs::thumbnails().run_first(move || ask.ready(&app.state::<AppState>())).await
}

/// Save one image as a PNG file.
#[tauri::command]
pub async fn image_save<R: Runtime>(app: AppHandle<R>, path: String, out: String) -> Result<(), AppError> {
    run_blocking(move || {
        let bytes = view(&app.state::<AppState>())?.current(&path)?;
        picture::save(&path, &bytes, &out).map_err(|e| AppError::from(e.to_string()))
    })
    .await
}

/// Save images as PNG files in a folder. Returns how many were saved.
#[tauri::command]
pub async fn images_save<R: Runtime>(app: AppHandle<R>, paths: Vec<String>, dir: String) -> Result<usize, AppError> {
    run_blocking(move || {
        let v = view(&app.state::<AppState>())?;
        // The list names the file itself.
        let said = |e: s2_vpk::VpkError| if crate::error::not_held(&e).is_some() { format!("it {}", crate::error::NOT_HELD) } else { e.to_string() };
        picture::save_all(&paths, &dir, |path| v.current(path).map_err(said)).map_err(|e| AppError::from(e.to_string()))
    })
    .await
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{error, open, Files};
    use crate::held;
    use serde_json::{json, Value};
    use std::ops::ControlFlow;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tauri::Listener;

    /// Stops the work when this many files are done.
    pub(crate) struct StopAt(pub(crate) usize);

    impl Progress for StopAt {
        fn step(&self, done: usize, _: usize, _: &str) -> ControlFlow<()> {
            if done == self.0 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        }
    }

    /// Stops the work after it was asked this often with every file done.
    struct StopBack(AtomicUsize);

    impl Progress for StopBack {
        fn step(&self, done: usize, total: usize, _: &str) -> ControlFlow<()> {
            if total == 0 || done < total || self.0.fetch_sub(1, Ordering::Relaxed) > 0 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        }
    }

    /// Stops where there is nothing new to tell: at the zip.
    struct StopZip;

    impl Progress for StopZip {
        fn step(&self, _: usize, _: usize, _: &str) -> ControlFlow<()> {
            ControlFlow::Continue(())
        }

        fn stopped(&self) -> bool {
            true
        }
    }

    /// Calls `cmd` and gives its reply and the `job` events of it; with `cancel` the page cancels at the first.
    pub(crate) fn job_of(h: &Harness, cmd: &str, args: Value, cancel: bool) -> (Reply, Vec<Value>) {
        let events: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (sink, app) = (events.clone(), h.window());
        let id = h.window().listen_any("job", move |e| {
            let e: Value = serde_json::from_str(e.payload()).unwrap();
            if cancel {
                app.state::<jobs::Jobs>().cancel(e["id"].as_u64().unwrap());
            }
            held(&sink).push(e);
        });
        let reply = h.call(cmd, args);
        h.window().unlisten(id);
        let events = std::mem::take(&mut *held(&events));
        assert!(events.iter().all(|e| e["kind"] == events[0]["kind"] && e["id"] == events[0]["id"]), "{events:?}");
        assert_eq!(events.iter().filter(|e| e["over"] == true).count(), 1);
        (reply, events)
    }

    /// The last event as (done, total, outcome).
    pub(crate) fn ended(events: &[Value]) -> (u64, u64, &str) {
        let e = events.last().unwrap();
        assert_eq!(e["over"], true);
        (e["done"].as_u64().unwrap(), e["total"].as_u64().unwrap(), e["outcome"].as_str().unwrap())
    }

    pub(crate) fn names(d: &Path) -> Vec<String> {
        let mut n: Vec<_> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n
    }

    /// A mod of `n` files, `d/0.txt` and so on.
    fn mod_of(p: &Path, n: usize) {
        s2_vpk::write_vpk(p, &(0..n).map(|i| (format!("d/{i}.txt"), vec![i as u8; 10])).collect::<Vec<_>>()).unwrap();
    }

    /// Makes every file of the VPK `p` claim to be as large as one can be.
    fn claim_most(p: &Path) {
        let mut b = std::fs::read(p).unwrap();
        for i in 0..b.len() - 12 {
            if b[i..i + 2] == [0xff, 0x7f] && b[i + 10..i + 12] == [0xff, 0xff] {
                b[i + 6..i + 10].copy_from_slice(&i32::MAX.to_le_bytes());
            }
        }
        std::fs::write(p, b).unwrap();
    }

    #[test]
    fn files_go_into_a_vpk_as_a_job() {
        let f = Files::new();
        let (mods, out) = (f.0.join("mods"), f.0.join("out"));
        std::fs::create_dir_all(&out).unwrap();
        mod_of(&mods.join("five_dir.vpk"), 5);
        let h = Harness::new();
        open(&h, &f, &mods.join("five_dir.vpk"));
        let to = out.join("x_dir.vpk");
        std::fs::write(&to, "old").unwrap();
        let args = json!({ "paths": [], "folders": ["d"], "game": false, "output": to });

        let (r, events) = job_of(&h, "extract_vpk", args.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 5, "cancelled")));
        for n in 1..=5 {
            let e = extract_to_vpk(&h.state(), &StopAt(n), vec![], &["d".into()], false, to.to_str().unwrap()).err().unwrap();
            assert_eq!(e, AppError::cancelled(), "after {n}");
        }
        // While each of the five is read back, and just before the pack is placed.
        for n in 0..=5 {
            let e = extract_to_vpk(&h.state(), &StopBack(n.into()), vec![], &["d".into()], false, to.to_str().unwrap()).err().unwrap();
            assert_eq!(e, AppError::cancelled(), "read back {n}");
        }
        assert_eq!((std::fs::read(&to).unwrap(), names(&out)), (b"old".to_vec(), vec!["x_dir.vpk".to_string()]));

        let (r, events) = job_of(&h, "extract_vpk", args, false);
        assert_eq!(r.ok(), &json!({ "path": to, "files": 5, "bytes": std::fs::metadata(&to).unwrap().len() }));
        assert_eq!(events[0]["item"], "d/0.txt");
        assert_eq!(events.last().unwrap()["bytes"], json!([50, 50]));
        assert_eq!(ended(&events), (5, 5, "done"));
        assert_eq!(names(&out), ["x_dir.vpk"]);
    }

    #[test]
    fn a_folder_is_extracted_whole_or_not_at_all() {
        let f = Files::new();
        let (five, out) = (f.0.join("mods").join("five_dir.vpk"), f.0.join("out"));
        mod_of(&five, 5);
        std::fs::create_dir_all(out.join("d")).unwrap();
        std::fs::write(out.join("d/1.txt"), "there before").unwrap();
        let h = Harness::new();
        open(&h, &f, &five);
        let args = json!({ "dir": "d", "outDir": out, "game": false });

        let (r, events) = job_of(&h, "extract_folder", args.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 5, "cancelled")));
        for n in 1..=5 {
            assert_eq!(extract_to_folder(&h.state(), &StopAt(n), "d", &out, false), Err(AppError::cancelled()), "after {n}");
        }
        assert_eq!((names(&out), names(&out.join("d"))), (vec!["d".to_string()], vec!["1.txt".to_string()]));
        assert_eq!(std::fs::read(out.join("d/1.txt")).unwrap(), b"there before");

        let (r, events) = job_of(&h, "extract_folder", args, false);
        assert_eq!((r.ok(), ended(&events)), (&json!(5), (5, 5, "done")));
        assert_eq!((names(&out), names(&out.join("d")).len()), (vec!["d".to_string()], 5));
        assert_eq!(std::fs::read(out.join("d/1.txt")).unwrap(), [1; 10]);
    }

    #[test]
    fn an_extract_that_was_cut_off_is_told_at_the_next_one() {
        let f = Files::new();
        let (five, out) = (f.0.join("mods").join("five_dir.vpk"), f.0.join("out"));
        mod_of(&five, 5);
        let left = out.join("deadforge-7-0.replaced");
        std::fs::create_dir_all(left.join("d")).unwrap();
        std::fs::write(left.join("d/1.txt"), "the only copy").unwrap();
        let h = Harness::new();
        open(&h, &f, &five);
        let args = json!({ "dir": "d", "outDir": out, "game": false });
        let e = error(h.call("extract_folder", args.clone()));
        assert!(e.contains("was cut off") && e.contains(&left.display().to_string()), "{e}");
        assert_eq!(std::fs::read(left.join("d/1.txt")).unwrap(), b"the only copy");
        assert_eq!(names(&out), ["deadforge-7-0.replaced"]);
        std::fs::rename(&left, out.join("mine")).unwrap();
        assert_eq!(h.call("extract_folder", args).ok(), &json!(5));
    }

    #[test]
    fn a_mod_of_the_library_is_unpacked_whole_or_not_at_all() {
        let f = Files::new();
        let (addons, out) = (f.addons(), f.0.join("out"));
        std::fs::create_dir_all(out.join("Hat")).unwrap();
        mod_of(&addons.join("pak07_dir.vpk"), 5);
        let h = Harness::new();
        let args = json!({ "dir": addons, "id": "pak07_dir.vpk", "outDir": out, "name": "Hat" });

        let (r, events) = job_of(&h, "library_extract", args.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 5, "cancelled")));
        for n in 1..=5 {
            let e = unpack_mod(&StopAt(n), addons.to_str().unwrap(), "pak07_dir.vpk", &out, "Hat").err().unwrap();
            assert_eq!(e, AppError::cancelled(), "after {n}");
        }
        assert_eq!((names(&out), names(&out.join("Hat")).len()), (vec!["Hat".to_string()], 0));

        let (r, events) = job_of(&h, "library_extract", args, false);
        assert_eq!((r.ok(), ended(&events)), (&json!({ "path": out.join("Hat (2)"), "files": 5 }), (5, 5, "done")));
        assert_eq!((names(&out).len(), names(&out.join("Hat (2)").join("d")).len()), (2, 5));
    }

    #[test]
    fn a_mod_of_the_library_goes_into_one_vpk_as_a_job() {
        let f = Files::new();
        let (addons, out) = (f.addons(), f.0.join("out"));
        std::fs::create_dir_all(&out).unwrap();
        mod_of(&addons.join("pak07_dir.vpk"), 5);
        let to = out.join("x.vpk");
        std::fs::write(&to, "old").unwrap();
        let h = Harness::new();
        let args = json!({ "dir": addons, "id": "pak07_dir.vpk", "output": to });

        let (r, events) = job_of(&h, "library_vpk", args.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 5, "cancelled")));
        for n in 1..=5 {
            let e = mod_to_vpk(&StopAt(n), addons.to_str().unwrap(), "pak07_dir.vpk", to.to_str().unwrap()).err().unwrap();
            assert_eq!(e, AppError::cancelled(), "after {n}");
        }
        assert_eq!((std::fs::read(&to).unwrap(), names(&out)), (b"old".to_vec(), vec!["x.vpk".to_string()]));

        let (r, events) = job_of(&h, "library_vpk", args.clone(), false);
        assert_eq!((&r.ok()["files"], ended(&events)), (&json!(5), (5, 5, "done")));

        let made = std::fs::read(&to).unwrap();
        claim_most(&addons.join("pak07_dir.vpk"));
        let (r, events) = job_of(&h, "library_vpk", args, false);
        assert_eq!(error(r), format!("the VPK data is {} bytes, the game reads at most {}", 5 * i64::from(i32::MAX), u32::MAX));
        assert_eq!(ended(&events), (0, 0, "failed"), "no file was read");
        assert_eq!((std::fs::read(&to).unwrap(), names(&out)), (made, vec!["x.vpk".to_string()]));
    }

    /// A compiled file that names `uses`.
    pub(crate) fn compiled(uses: &[&str]) -> Vec<u8> {
        use s2_resource::{rerl, FourCC, ResourceBuf};
        let mut buf = ResourceBuf::new(0);
        buf.push(FourCC::RERL, rerl::write(&uses.iter().map(|n| rerl::ExtRef::named(n)).collect::<Vec<_>>())).unwrap();
        buf.push(FourCC::DATA, vec![0u8; 8]).unwrap();
        buf.encode()
    }

    #[test]
    fn game_models_go_into_a_vpk_with_what_they_use() {
        let f = Files::new();
        let out = f.0.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let model = |n: &str| (format!("models/{n}.vmdl_c"), compiled(&["materials/x.vmat"]));
        f.game(vec![model("a"), model("b"), ("materials/x.vmat_c".into(), compiled(&["materials/x.vtex"])), ("materials/x.vtex_c".into(), compiled(&[]))]);
        let h = Harness::new();
        h.call("extractor_open", json!({ "path": f.game_vpk() })).ok();
        let (to, both) = (out.join("x_dir.vpk"), ["models/a.vmdl_c", "models/b.vmdl_c"].map(String::from));
        let args = |paths: &[String]| json!({ "paths": paths, "output": to });

        // The first event comes while the files are gathered.
        let (r, events) = job_of(&h, "extractor_vpk", args(&both), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 0, "cancelled")));
        for n in 0..=4 {
            let e = models_to_vpk(&h.state(), &StopAt(n), &both, to.to_str().unwrap()).err().unwrap();
            assert_eq!(e, AppError::cancelled(), "after {n}");
        }
        let missing = [both[0].clone(), "models/none.vmdl_c".into()];
        let (r, _) = job_of(&h, "extractor_vpk", args(&missing), false);
        assert_eq!(error(r), "models/none.vmdl_c: models/none.vmdl_c: not found in the source");
        assert!(names(&out).is_empty());

        let (r, events) = job_of(&h, "extractor_vpk", args(&both), false);
        assert_eq!((&r.ok()["files"], ended(&events)), (&json!(4), (4, 4, "done")));
        assert!(events.iter().any(|e| e["done"] == 0 && e["total"] == 4), "told once it is known: {events:?}");
        assert_eq!(names(&out), ["x_dir.vpk"]);
    }

    #[test]
    fn a_pack_of_the_mod_that_is_stopped_leaves_the_older_one() {
        let _alone = held(&crate::seams::ALONE);
        let f = Files::new();
        let five = f.0.join("mods").join("five_dir.vpk");
        mod_of(&five, 5);
        let h = Harness::new();
        open(&h, &f, &five);
        let out = f.0.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let (vpk, zip, pak) = (out.join("x_dir.vpk"), out.join("x.zip"), f.addons().join("pak05_dir.vpk"));
        let all = [
            ("pack", "pack_vpk", json!({ "output": vpk, "onlyEdits": false }), &vpk),
            ("export", "export_dmm", json!({ "output": zip }), &zip),
            ("test", "test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false }), &pak),
        ];
        for (kind, cmd, args, to) in all {
            mod_of(to, 2);
            let old = std::fs::read(to).unwrap();
            let (r, events) = job_of(&h, cmd, args.clone(), true);
            assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 5, "cancelled")), "{cmd}");
            assert_eq!(events[0]["kind"], kind);
            assert_eq!(std::fs::read(to).unwrap(), old, "{cmd}");
            assert!(leftovers(to.parent().unwrap()).is_empty(), "{cmd}");
            // The copy stays: another window may count on it.
            let copies: Vec<_> = crate::backups::of(to).iter().map(|b| std::fs::read(b).unwrap()).collect();
            assert_eq!(copies, if cmd == "test_in_game" { vec![old.clone()] } else { vec![] }, "{cmd}");
            let (r, events) = job_of(&h, cmd, args, false);
            assert_eq!((&r.ok()["files"], ended(&events)), (&json!(5), (5, 5, "done")), "{cmd}");
            let bytes: Vec<_> = events.iter().map(|e| (e["bytes"][0].as_u64().unwrap(), &e["bytes"][1])).collect();
            assert!(bytes.is_sorted_by_key(|b| b.0) && bytes.iter().all(|b| b.1 == 50), "{cmd}: {bytes:?}");
            assert_eq!((bytes[0].0, bytes.last().unwrap().0), (0, 50), "{cmd}");
            assert_ne!(std::fs::read(to).unwrap(), old, "{cmd}");
            assert!(leftovers(to.parent().unwrap()).is_empty(), "{cmd}");
        }
        // A copy that was there before the stopped one stays.
        let pak = f.addons().join("pak06_dir.vpk");
        mod_of(&pak, 3);
        let copy = pak.with_file_name("pak06_dir.vpk.bak");
        std::fs::copy(&pak, &copy).unwrap();
        let (r, _) = job_of(&h, "test_in_game", json!({ "name": "pak06_dir.vpk", "launch": false }), true);
        assert_eq!((error(r).as_str(), crate::backups::of(&pak)), ("Cancelled.", vec![copy]));

        let old = std::fs::read(&zip).unwrap();
        let e = crate::install::export_zip(&h.state(), &StopZip, zip.display().to_string(), None, Default::default()).err().unwrap();
        assert_eq!((e, std::fs::read(&zip).unwrap() == old), (AppError::cancelled(), true));

        let layers = open_archive(&h.state()).unwrap();
        std::fs::write(&vpk, "old").unwrap();
        for n in 0..=5 {
            let e = crate::write_pack(&StopBack(n.into()), &vpk, &layers, dl_workspace::Files::new(), false, false).unwrap_err();
            assert_eq!((e, std::fs::read(&vpk).unwrap()), (AppError::cancelled(), b"old".to_vec()), "read back {n}");
        }
        for n in 0..=5 {
            let e = crate::write_pack(&StopAt(n), &vpk, &layers, dl_workspace::Files::new(), false, false).unwrap_err();
            assert_eq!(e, AppError::cancelled(), "after {n}");
            assert_eq!((std::fs::read(&vpk).unwrap(), leftovers(&out)), (b"old".to_vec(), vec![]));
        }
    }

    /// A plain texture, 4 by 2.
    fn texture() -> Vec<u8> {
        let mut data = vec![1, 0, 0, 0];
        data.extend([0; 16]);
        data.extend([4u16, 2, 1].iter().flat_map(|n| n.to_le_bytes()));
        data.extend([4, 1, 0, 0, 0, 0]);
        data.extend([0; 8]);
        let mut b = s2_resource::ResourceBuf::new(1);
        b.push(s2_resource::FourCC::DATA, data).unwrap();
        b.set_tail([9, 9, 9, 255].repeat(8));
        b.encode()
    }

    #[test]
    fn small_commands_answer_as_before() {
        let f = Files::new();
        let (own, out) = (f.0.join("mods").join("x_dir.vpk"), f.0.join("out"));
        std::fs::create_dir_all(&out).unwrap();
        let (tex, none) = ("panorama/images/a_psd.vtex_c", "panorama/images/none.vtex_c");
        s2_vpk::write_vpk(&own, &[(tex.to_string(), texture())]).unwrap();
        let h = Harness::new();
        assert_eq!(h.call("edited_paths", json!({})).ok(), &json!([]), "no mod is open");
        open(&h, &f, &own);
        assert_eq!(h.call("edited_paths", json!({})).ok(), &json!([]));
        assert_eq!(h.call("dir_samples", json!({ "dir": "panorama", "game": false })).ok(), &json!({ "images": [tex] }));
        // Over 256, so no kept picture is looked for.
        assert!(h.call("image_png", json!({ "path": tex, "original": false, "max": 300 })).ok().as_str().unwrap().contains("a_psd"));
        assert_eq!(h.call("image_save", json!({ "path": tex, "out": out.join("one.png") })).ok(), &Value::Null);
        assert_eq!(h.call("images_save", json!({ "paths": [tex, none], "dir": out })).ok(), &json!(1));
        assert_eq!(names(&out), ["a.png", "one.png"]);

        let not_held = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";
        let said = format!("{none} {not_held}");
        assert_eq!(error(h.call("image_png", json!({ "path": none, "original": false }))), said);
        assert_eq!(error(h.call("image_save", json!({ "path": none, "out": out.join("two.png") }))), said);
        assert_eq!(error(h.call("images_save", json!({ "paths": [none], "dir": out }))), format!("{none}: it {not_held}"));
        assert_eq!(error(h.call("picture_url", json!({ "path": none, "max": 256, "opaque": false }))), said);
        let clip = "sounds/vo/none.vsnd_c";
        assert_eq!(error(h.call("voice_audio", json!({ "clip": clip }))), format!("{clip} {not_held}"));
        assert_eq!(error(h.call("model_thumb_glb", json!({ "path": none }))), said);
    }

    #[test]
    fn too_much_for_a_vpk_is_refused_before_a_file_is_read() {
        let f = Files::new();
        let big = f.0.join("mods").join("big_dir.vpk");
        mod_of(&big, 3);
        claim_most(&big);
        let h = Harness::new();
        open(&h, &f, &big);
        let to = f.0.join("x_dir.vpk");
        let (r, events) = job_of(&h, "extract_vpk", json!({ "paths": [], "folders": [""], "game": false, "output": to }), false);
        assert_eq!((error(r).as_str(), ended(&events)), ("that is more than 3.5 GB: pick less", (0, 0, "failed")));
    }

    #[test]
    fn vpk_goes_out_and_comes_back() {
        let d = std::env::temp_dir().join(format!("df_packing_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let dir = d.display().to_string();
        let files = vec![("models/a/b.vmdl_c".to_string(), vec![1u8; 5000]), ("sounds/x.vsnd_c".to_string(), vec![2, 3])];
        let o = write_checked(&(), 2, 0, &format!("{dir}/pak07_dir.vpk"), files.into_iter().map(Ok)).unwrap();
        assert_eq!(o.files, 2);
        // A mod of the library: as one VPK, and as files.
        let c = mod_to_vpk(&(), &dir, "pak07_dir.vpk", &format!("{dir}/copy.vpk")).unwrap();
        assert_eq!(c.files, 2);
        let out = unpack_mod(&(), &dir, "pak07_dir.vpk", &d, "My: mod?").unwrap();
        assert_eq!(std::fs::read(Path::new(&out.path).join("models/a/b.vmdl_c")).unwrap(), vec![1u8; 5000]);
        let again = unpack_mod(&(), &dir, "pak07_dir.vpk", &d, "My: mod?").unwrap();
        assert_ne!(out.path, again.path, "never into a folder that exists");
        assert!(unpack_mod(&(), &dir, "../pak07_dir.vpk", &d, "x").is_err());
        assert!(mod_to_vpk(&(), &dir, "pak07_dir.vpk", &format!("{dir}/pak07_dir.vpk")).is_err());
        assert!(tauri::async_runtime::block_on(open_link("https://example.com".into())).is_err());
        assert!(write_checked(&(), 0, 0, &format!("{dir}/none.vpk"), std::iter::empty::<Result<(String, Blob), AppError>>()).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn uppercase_paths_are_written_lowercase() {
        let d = std::env::temp_dir().join(format!("df_packing_case_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let out = d.join("pak08_dir.vpk");
        let o = write_checked(&(), 1, 0, &out.display().to_string(), [Ok(("Models/A/B.vmdl_c".to_string(), vec![7u8, 8, 9]))]).unwrap();
        assert_eq!(o.files, 1);
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 1);
        let e = v.entries().iter().next().unwrap();
        assert_eq!(e.path(), "models/a/b.vmdl_c");
        assert_eq!(v.read(e).unwrap(), vec![7u8, 8, 9]);
        drop(v);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn write_pack_lowercases_paths() {
        let d = std::env::temp_dir().join(format!("df_packing_pack_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let seed = d.join("pak01_dir.vpk");
        s2_vpk::write_vpk(&seed, &[("a/seed.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&seed).unwrap(), None);
        let edits = BTreeMap::from([("Models/A/B.vmdl_c".to_string(), vec![7u8, 8, 9])]);
        let out = d.join("pak02_dir.vpk");
        let (count, _, _) = crate::write_pack(&(), &out, &layers, edits, true, false).unwrap();
        assert_eq!(count, 1);
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 1);
        let e = v.entries().iter().next().unwrap();
        assert_eq!(e.path(), "models/a/b.vmdl_c");
        assert_eq!(v.read(e).unwrap(), vec![7u8, 8, 9]);
        drop((v, layers));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn paths_differing_by_case_merge_and_the_later_wins() {
        let d = std::env::temp_dir().join(format!("df_packing_merge_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // write_checked: the later file wins and the count is the archive's.
        let out = d.join("pak03_dir.vpk");
        let files = [Ok(("Models/X.vmdl_c".to_string(), vec![1u8])), Ok(("models/x.vmdl_c".to_string(), vec![2u8]))];
        let o = write_checked(&(), 2, 0, &out.display().to_string(), files).unwrap();
        assert_eq!(o.files, 1);
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 1);
        assert_eq!(v.read(v.entries().iter().next().unwrap()).unwrap(), vec![2u8]);
        drop(v);
        // write_pack: edits come in sorted order, so "Models" precedes "models".
        let seed = d.join("pak01_dir.vpk");
        s2_vpk::write_vpk(&seed, &[("a/seed.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&seed).unwrap(), None);
        let edits = BTreeMap::from([("Models/X.vmdl_c".to_string(), vec![1u8]), ("models/x.vmdl_c".to_string(), vec![2u8])]);
        let out = d.join("pak04_dir.vpk");
        let (count, _, _) = crate::write_pack(&(), &out, &layers, edits, true, false).unwrap();
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(count, v.entries().len());
        assert_eq!(count, 1);
        assert_eq!(v.read(v.entries().iter().next().unwrap()).unwrap(), vec![2u8]);
        drop((v, layers));
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn leftovers(d: &Path) -> Vec<String> {
        let names = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|n| n.contains("writing") || n.contains("tmp")).collect()
    }

    #[test]
    fn failed_read_back_removes_the_temporary_file_and_keeps_the_target() {
        let d = std::env::temp_dir().join(format!("df_packing_fail_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let seed = d.join("pak01_dir.vpk");
        s2_vpk::write_vpk(&seed, &[("a/seed.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&seed).unwrap(), None);
        let out = d.join("pak05_dir.vpk");
        std::fs::write(&out, b"old pack").unwrap();
        crate::FAIL_READBACK.with(|f| f.set(true));
        let r = crate::write_pack(&(), &out, &layers, BTreeMap::from([("a/b.txt".to_string(), vec![1u8])]), true, false);
        crate::FAIL_READBACK.with(|f| f.set(false));
        assert!(r.is_err());
        assert!(leftovers(&d).is_empty(), "{:?}", leftovers(&d));
        assert_eq!(std::fs::read(&out).unwrap(), b"old pack");
        drop(layers);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn uppercase_edit_identical_to_the_game_is_skipped_like_a_lowercase_one() {
        let d = std::env::temp_dir().join(format!("df_packing_stock_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (game, top) = (d.join("pak01_dir.vpk"), d.join("mod_dir.vpk"));
        let files = [("models/x.vmdl_c", vec![1u8, 2]), ("models/y.vmdl_c", vec![3u8]), ("models/z.vmdl_c", vec![4u8])];
        s2_vpk::write_vpk(&game, &files.map(|(p, b)| (p.to_string(), b))).unwrap();
        s2_vpk::write_vpk(&top, &[("a/mod.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&top).unwrap(), Some(VpkArchive::open(&game).unwrap()));
        let edits = BTreeMap::from([
            ("Models/X.vmdl_c".to_string(), vec![1u8, 2]),
            ("Models/Y.vmdl_c".to_string(), vec![9u8]),
            ("Models/Z.vmdl_c".to_string(), vec![8u8]),
            ("models/z.vmdl_c".to_string(), vec![7u8]),
        ]);
        let out = d.join("pak06_dir.vpk");
        let (count, edited, _) = crate::write_pack(&(), &out, &layers, edits, true, false).unwrap();
        let v = VpkArchive::open(&out).unwrap();
        let mut got: Vec<_> = v.entries().iter().map(|e| (e.path().to_owned(), v.read(e).unwrap())).collect();
        got.sort();
        assert_eq!(got, [("models/y.vmdl_c".to_string(), vec![9u8]), ("models/z.vmdl_c".to_string(), vec![7u8])]);
        assert_eq!((count, edited), (2, 2));
        drop((v, layers));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
