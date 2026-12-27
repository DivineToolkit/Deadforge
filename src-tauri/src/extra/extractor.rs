//! The model extractor: models of the game, shown and saved to disk.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use dl_addons::moves;
use dl_preview::ModelSession;
use dl_workspace::{Scratch, UnpackError, View};
use s2_vpk::Layers;
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

use super::{game_pak, Preview};
use crate::error::{AppError, ErrorKind};
use crate::images::{Ask, Source};
use crate::jobs::{self, Progress};
use crate::{held, AppState, VpkResolver};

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
    /// Its name in the folder, when that is not the model's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    saved_as: Option<String>,
}

/// Save models out of the game: as `.glb` (mesh, skeleton and textures, for 3D programs)
/// and/or as the raw compiled files (the model and everything it uses). A cancel leaves the models that are done, and nothing that is there is replaced.
#[tauri::command]
pub async fn extractor_export<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<String>,
    out_dir: String,
    glb: bool,
    raw: bool,
) -> Result<Vec<ExtractResult>, AppError> {
    jobs::run(app, "extract", move |state, job| export(state, job, &paths, Path::new(&out_dir), glb, raw)).await
}

fn export(state: &AppState, job: &dyn Progress, paths: &[String], out: &Path, glb: bool, raw: bool) -> Result<Vec<ExtractResult>, AppError> {
    let l = extractor(state)?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let left = dl_workspace::left_behind(out);
    if !left.is_empty() {
        return Err(UnpackError::CutOff { to: out.to_path_buf(), left }.into());
    }
    let mut results: Vec<ExtractResult> = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        // The game has models of one name in several folders.
        let twice = paths.iter().any(|p| p != path && stem(p).eq_ignore_ascii_case(stem(path)));
        let name = if twice { path.trim_end_matches(".vmdl_c") } else { stem(path) };
        let r = job.go_on(i, paths.len(), path).and_then(|()| save(&l, job, path, out, name, glb, raw));
        if r.as_ref().is_err_and(|e| e.kind() == ErrorKind::Cancelled) {
            let done = results.iter().filter(|r| r.ok).count();
            let mut said = format!("Cancelled. {done} of {} models were extracted to {}.", paths.len(), out.display());
            if results.iter().any(|r| r.saved_as.is_some()) {
                said += " Some have another name there, so that nothing was replaced.";
            }
            return Err(AppError::new(ErrorKind::Cancelled, said));
        }
        let (path, ok) = (path.clone(), r.is_ok());
        results.push(match r {
            Ok((name, files)) => {
                let saved_as = (name != Path::new(stem(&path))).then(|| name.display().to_string());
                ExtractResult { path, ok, files, error: None, saved_as }
            }
            Err(e) => ExtractResult { path, ok, files: Vec::new(), error: Some(e.to_string()), saved_as: None },
        });
    }
    // All are there: too late to stop.
    let _ = job.step(paths.len(), paths.len(), "");
    Ok(results)
}

fn stem(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vmdl_c")
}

/// Whether a path from the game files stays inside the folder it is put in.
fn stays_inside(p: &str) -> bool {
    !p.split(['/', '\\']).any(|c| c == ".." || c.contains(':')) && !p.starts_with(['/', '\\'])
}

/// Saves one model into `out` as `name`. Gives the name it got and what was saved.
fn save(l: &Arc<Layers>, job: &dyn Progress, path: &str, out: &Path, name: &str, glb: bool, raw: bool) -> Result<(PathBuf, Vec<String>), AppError> {
    if !stays_inside(name) {
        return Err(format!("{path}: not a path of the game files").into());
    }
    let mesh = if glb {
        let bytes = l.read(path).map_err(|e| e.to_string())?;
        let src = VpkResolver(View::new(l.clone()));
        let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
        Some(s.glb(&src, 2048).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let parts = if raw {
        let gathered = dl_model::model_swap::gather(path, path, |p| if job.stopped() { None } else { l.read(p).ok() });
        // Stopped: what it gathered is not all.
        job.still()?;
        Some(gathered?.files)
    } else {
        None
    };
    put(job, out, Path::new(name), mesh, parts)
}

/// Puts what was made of one model into `out`, all of it or nothing: `<name>.glb` and the folder `<name>_files`.
/// Where one of them is there already, both get a number.
fn put(job: &dyn Progress, out: &Path, name: &Path, glb: Option<Vec<u8>>, raw: Option<BTreeMap<String, Vec<u8>>>) -> Result<(PathBuf, Vec<String>), AppError> {
    let new = Scratch::new(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let write = |f: PathBuf, bytes: &[u8]| -> Result<(), AppError> {
        job.still()?;
        let at = new.path().join(f);
        std::fs::create_dir_all(at.parent().unwrap_or(out)).and_then(|()| std::fs::write(&at, bytes)).map_err(|e| e.to_string())?;
        Ok(())
    };
    let mut endings = Vec::new();
    if let Some(files) = &raw {
        for (p, b) in files.iter().filter(|f| stays_inside(f.0)) {
            write(Path::new(FILES).join(p), b)?;
        }
        endings.push(FILES);
    }
    if let Some(glb) = &glb {
        write(GLB.into(), glb)?;
        endings.push(GLB);
    }
    job.still()?;
    let name = move_in(new.path(), &endings, out, name, moves::move_new)?;
    let said = endings.iter().rev().map(|end| out.join(ending(&name, end)).display().to_string()).collect();
    Ok((name, said))
}

const GLB: &str = ".glb";
const FILES: &str = "_files";

fn ending(name: &Path, end: &str) -> PathBuf {
    let mut n = name.as_os_str().to_owned();
    n.push(end);
    PathBuf::from(n)
}

/// Moves each of `endings` in `new`, a file or a whole folder, into `out` as `<name><ending>`, all under the first
/// number that is free for them. Gives the name.
fn move_in(new: &Path, endings: &[&str], out: &Path, name: &Path, move_new: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<PathBuf, AppError> {
    let plain: PathBuf = name.components().collect();
    let said = |e: io::Error| format!("{}: {e}", out.join(&plain).display());
    std::fs::create_dir_all(out.join(&plain).parent().unwrap_or(out)).map_err(said)?;
    for n in 1..10_000 {
        let name = if n == 1 { plain.clone() } else { ending(&plain, &format!(" ({n})")) };
        let parts: Vec<_> = endings.iter().map(|end| (new.join(end), out.join(ending(&name, end)))).collect();
        match move_all(&parts, &move_new) {
            Ok(()) => return Ok(name),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(said(e).into()),
        }
    }
    Err(said(io::ErrorKind::AlreadyExists.into()).into())
}

/// Moves every part to its place, or none when one of the places is taken.
fn move_all(parts: &[(PathBuf, PathBuf)], move_new: &impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    if parts.iter().any(|(_, to)| to.symlink_metadata().is_ok()) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    for (i, (from, to)) in parts.iter().enumerate() {
        let Err(e) = patiently(|| move_new(from, to)) else { continue };
        for (from, to) in &parts[..i] {
            patiently(|| move_new(to, from)).map_err(|back| io::Error::other(format!("{e}. {} is there without the rest: {back}", to.display())))?;
        }
        return Err(e);
    }
    Ok(())
}

/// A folder cannot be moved while a virus scanner has a new file in it open.
fn patiently(mut go: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    let mut tries = 0;
    loop {
        match go() {
            Err(e) if tries < 60 && (e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(SHARING_VIOLATION)) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            r => return r,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{error, Files};
    use crate::packing::tests::{compiled, ended, job_of, names, StopAt};
    use serde_json::json;

    #[test]
    fn a_cancelled_list_of_models_keeps_those_that_are_done() {
        let f = Files::new();
        let out = f.0.join("out");
        let model = |n: &str| (format!("models/{n}.vmdl_c"), compiled(&["materials/x.vmat"]));
        f.game(vec![model("a"), model("b"), ("materials/x.vmat_c".into(), compiled(&[]))]);
        let h = Harness::new();
        h.call("extractor_open", json!({ "path": f.game_vpk() })).ok();
        let paths = ["a", "none", "b"].map(|n| format!("models/{n}.vmdl_c"));
        let args = json!({ "paths": paths, "outDir": out, "glb": false, "raw": true });
        let said = |n: usize| format!("Cancelled. {n} of 3 models were extracted to {}.", out.display());

        let (r, events) = job_of(&h, "extractor_export", args.clone(), true);
        assert_eq!((error(r), ended(&events), &events[0]["kind"]), (said(0), (0, 3, "cancelled"), &json!("extract")));
        assert!(names(&out).is_empty());
        // The second was not there to extract.
        let e = export(&h.state(), &StopAt(2), &paths, &out, false, true).err().unwrap();
        assert_eq!((e.to_string(), e.kind()), (said(1), ErrorKind::Cancelled));
        assert_eq!(names(&out), ["a_files"]);

        let (r, events) = job_of(&h, "extractor_export", args, false);
        let made = r.ok().as_array().unwrap();
        assert_eq!(made.iter().map(|m| m["ok"] == true).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!((ended(&events), &events[0]["item"]), ((3, 3, "done"), &json!(paths[0])));
        assert_eq!(names(&out), ["a (2)_files", "a_files", "b_files"]);
        assert_eq!((&made[0]["saved_as"], made[2].get("saved_as")), (&json!("a (2)"), None));
        assert_eq!(std::fs::read(out.join("b_files/models/b.vmdl_c")).unwrap(), compiled(&["materials/x.vmat"]));
        assert_eq!(names(&out.join("b_files/materials")), ["x.vmat_c"]);
    }

    /// Is told to stop at the `n`th time it is asked.
    struct StopStill(std::sync::atomic::AtomicUsize);

    impl Progress for StopStill {
        fn step(&self, _: usize, _: usize, _: &str) -> std::ops::ControlFlow<()> {
            std::ops::ControlFlow::Continue(())
        }

        fn stopped(&self) -> bool {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed) == 0
        }
    }

    #[test]
    fn a_model_is_there_with_its_mesh_and_its_files_or_not_at_all() {
        let f = Files::new();
        let out = f.0.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let put_one = |job: &dyn Progress| {
            let raw = ["models/a.vmdl_c", "../out.txt", "materials/x.vmat_c"].map(|p| (p.to_string(), p.as_bytes().to_vec()));
            put(job, &out, Path::new("a"), Some(b"mesh".to_vec()), Some(raw.into()))
        };
        // Before each of the three files, and before they are placed.
        for n in 0..4 {
            assert_eq!(put_one(&StopStill(n.into())), Err(AppError::cancelled()), "{n}");
            assert!(names(&out).is_empty(), "{n}");
        }
        let (name, files) = put_one(&StopStill(4.into())).unwrap();
        assert_eq!((name, files), ("a".into(), ["a.glb", "a_files"].map(|n| out.join(n).display().to_string()).to_vec()));
        assert_eq!((names(&out), names(&out.join("a_files"))), (vec!["a.glb".into(), "a_files".into()], vec!["materials".into(), "models".to_string()]));

        // Only one of the two is taken: both get the number.
        std::fs::remove_dir_all(out.join("a_files")).unwrap();
        std::fs::write(out.join("a.glb"), "edited").unwrap();
        std::fs::write(out.join("a (2).glb"), "too").unwrap();
        assert_eq!(put_one(&()).unwrap().0, PathBuf::from("a (3)"));
        assert_eq!(names(&out), ["a (2).glb", "a (3).glb", "a (3)_files", "a.glb"]);
        assert_eq!(std::fs::read(out.join("a.glb")).unwrap(), b"edited");
    }

    #[test]
    fn a_name_taken_at_the_last_moment_is_left_to_the_other() {
        let f = Files::new();
        let (new, out) = (f.0.join("new"), f.0.join("out"));
        for taken in [FILES, GLB] {
            let _ = std::fs::remove_dir_all(&out);
            std::fs::create_dir_all(new.join(FILES).join("models")).unwrap();
            std::fs::write(new.join(FILES).join("models/a.vmdl_c"), "raw").unwrap();
            std::fs::write(new.join(GLB), "mesh").unwrap();
            let theirs = out.join(format!("a{taken}"));
            // Another program is there first, right before the move.
            let late = |from: &Path, to: &Path| {
                if to == theirs {
                    std::fs::write(to, "theirs")?;
                }
                moves::move_new(from, to)
            };
            assert_eq!(move_in(&new, &[FILES, GLB], &out, Path::new("a"), late).unwrap(), PathBuf::from("a (2)"));
            assert_eq!(names(&out), ["a (2).glb".to_string(), "a (2)_files".into(), format!("a{taken}")]);
            assert_eq!(std::fs::read(&theirs).unwrap(), b"theirs");
            assert_eq!(std::fs::read(out.join("a (2)_files/models/a.vmdl_c")).unwrap(), b"raw");
            assert!(names(&new).is_empty());
        }
    }

    #[test]
    fn raw_files_are_there_as_one_folder_and_what_a_crash_left_goes() {
        let f = Files::new();
        let out = f.0.join("out");
        // Cut off while the files were written: they are not under the model's name.
        let left = out.join("deadforge-7-0.writing");
        std::fs::create_dir_all(left.join("files").join(FILES)).unwrap();
        std::fs::write(left.join("files").join(FILES).join("half.vmat_c"), "ha").unwrap();
        std::fs::write(left.join("lock"), "").unwrap();
        let raw = ["models/a.vmdl_c", "materials/x.vmat_c"].map(|p| (p.to_string(), vec![1]));
        assert_eq!(put(&(), &out, Path::new("a"), None, Some(raw.into())).unwrap().0, PathBuf::from("a"));
        assert_eq!(names(&out), ["a_files"]);

        let new = f.0.join("new");
        std::fs::create_dir_all(new.join(FILES)).unwrap();
        for n in ["1", "2"] {
            std::fs::write(new.join(FILES).join(n), n).unwrap();
        }
        let moved = std::cell::RefCell::new(Vec::new());
        let one = |from: &Path, to: &Path| {
            moved.borrow_mut().push(names(from));
            moves::move_new(from, to)
        };
        move_in(&new, &[FILES], &out, Path::new("b"), one).unwrap();
        assert_eq!(moved.into_inner(), [["1", "2"]], "one move for all of it");
    }

    #[test]
    fn models_of_one_name_are_all_kept() {
        let f = Files::new();
        let out = f.0.join("out");
        let paths = ["models/heroes_staging/w/w.vmdl_c", "models/heroes_wip/w/w.vmdl_c", "models/b.vmdl_c"].map(String::from);
        let bytes = |i: usize| compiled(&[&format!("materials/{i}.vmat")]);
        f.game(paths.iter().enumerate().map(|(i, p)| (p.clone(), bytes(i))).collect());
        let h = Harness::new();
        h.call("extractor_open", json!({ "path": f.game_vpk() })).ok();
        let save_all = |paths: &[String]| export(&h.state(), &(), paths, &out, false, true).unwrap();
        let own = |p: &str| p.replace('/', std::path::MAIN_SEPARATOR_STR);

        let made = save_all(&paths);
        let staging = own("models/heroes_staging/w/w");
        assert_eq!(made.iter().map(|m| m.saved_as.clone()).collect::<Vec<_>>(), [Some(staging.clone()), Some(own("models/heroes_wip/w/w")), None]);
        for (i, m) in made.iter().enumerate() {
            assert_eq!(std::fs::read(Path::new(&m.files[0]).join(&paths[i])).unwrap(), bytes(i));
        }
        // Again, and alone: nothing is replaced.
        assert_eq!(save_all(&paths)[0].saved_as, Some(format!("{staging} (2)")));
        assert_eq!(save_all(&paths[..1])[0].saved_as, None);
        assert_eq!(save_all(&paths[1..2])[0].saved_as.as_deref(), Some("w (2)"));
        assert_eq!(names(&out), ["b (2)_files", "b_files", "models", "w (2)_files", "w_files"]);

        let e = export(&h.state(), &StopAt(1), &paths, &out, false, true).err().unwrap().to_string();
        assert!(e.starts_with("Cancelled. 1 of 3 models") && e.ends_with("Some have another name there, so that nothing was replaced."), "{e}");
    }
}
