//! The mods in the addons folder.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use dl_addons::{cut_off, missing_parts, same_place, told_back, Addons, LibraryPak, Notes, Put};
use s2_vpk::VpkArchive;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use super::error::AppError;
use super::install::{arrived, may_write, not_in_game};
use super::jobs::{self, run_blocking, Passes, Progress};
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

/// No test touches the folder of a real game.
fn not_the_games(_dir: &str) {
    #[cfg(test)]
    seams::not_the_games(Path::new(_dir));
}

/// The mods in the game's addons folder, newest first. Works without an opened mod: the
/// folder comes from the game VPK path the app remembers, or from where Steam installs it.
#[tauri::command]
pub(crate) async fn library_scan<R: Runtime>(app: AppHandle<R>, game_vpk: Option<String>) -> Result<LibraryInfo, AppError> {
    run_blocking(move || Ok::<_, AppError>(scan(&app.state::<AppState>(), game_vpk))).await
}

fn scan(state: &State<AppState>, game_vpk: Option<String>) -> LibraryInfo {
    let from_game = game_vpk.map(PathBuf::from).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir());
    let from_open = || open_archive(state).ok().and_then(|l| addons_dir(&l));
    let from_steam = || {
        let here = std::env::current_dir().ok()?;
        extra::game_for(&here).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir())
    };
    let Some(dir) = from_game.or_else(from_open).or_else(from_steam) else {
        return LibraryInfo { dir: None, paks: vec![] };
    };
    let still = state.files.try_lock();
    let paks = addons(&dir).scan(still.is_ok());
    LibraryInfo { dir: Some(dir.display().to_string()), paks }
}

/// Zip an installed mod (and its `_000` parts), ready to share.
#[tauri::command]
pub(crate) async fn library_export<R: Runtime>(app: AppHandle<R>, dir: String, id: String, output: String) -> Result<u64, AppError> {
    jobs::run(app, "export", move |_, job| zip_mod(job, &dir, &id, Path::new(&output))).await
}

fn zip_mod(job: &dyn Progress, dir: &str, id: &str, output: &Path) -> Result<u64, AppError> {
    let files = addons(dir).files_of(id)?;
    if files.iter().any(|f| is_same_file(f, output)) {
        return Err(AppError::user("pick another file than the mod itself"));
    }
    may_write(output)?;
    let count = files.len();
    let bytes = files.iter().map(|f| std::fs::metadata(f).map_or(0, |m| m.len())).sum::<u64>();
    let passes = Passes::new(job, 1, bytes);
    passes.at(0, 0, bytes);
    let files = files.into_iter().enumerate().map(|(i, p)| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // A stop here is seen at the first piece of the file.
        let _ = job.step(i, count, &name);
        std::fs::File::open(&p).map_err(|e| format!("{name}: {e}")).map(|f| (name, f))
    });
    let go_on = |read: u64| {
        passes.at(0, read, bytes);
        job.still()
    };
    let size = modzip::write_watched(output, files, go_on)?;
    // The zip is there: too late to stop.
    let _ = job.step(count, count, "");
    Ok(size)
}

/// What a switch did: the mod's new library id, and which files went where.
#[derive(Serialize)]
pub(crate) struct Toggled {
    pub(crate) id: String,
    pub(crate) moved: String,
}

/// Turn a mod off (move it to addons/_disabled) or on (move it back, to its old number when
/// that is free, else the first free one). The open mod stays open.
#[tauri::command]
pub(crate) async fn library_toggle<R: Runtime>(app: AppHandle<R>, dir: String, id: String, enable: bool) -> Result<Toggled, AppError> {
    run_blocking(move || toggle(&app, dir, &id, enable)).await
}

fn toggle<R: Runtime>(app: &AppHandle<R>, dir: String, id: &str, enable: bool) -> Result<Toggled, AppError> {
    let state = app.state::<AppState>();
    not_the_games(&dir);
    let addons = addons(dir);
    let what = if enable { "on" } else { "off" };
    let _one = held(&state.files);
    let was = addons.before_switch(id, enable)?;
    // Turned on, a mod only gets a name that is free.
    if !enable {
        not_in_game(&was, "turned off", "")?;
    }
    let name = was.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let open = open_archive(&state).ok().filter(|l| same_place(&backups::opened_path(&state, l), &was));
    if open.is_some_and(|l| held(&state.replaced).is_some() && !backups::in_one_file(l.top())) {
        return Err(AppError::refused(format!(
            "{name} was not turned {what}: you have it open, it comes in several files, and your pack lies over it. Open it again, then turn it {what}."
        )));
    }
    let moved = addons.switch(id, enable)?;
    let now = &moved.now;
    if enable {
        arrived(now);
    }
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
    along.map_err(|e| format!("{name} was moved to {}, but not {e}", now.file_name().unwrap_or_default().to_string_lossy()))?;
    let later = if deadlock_running() { " Deadlock is running: it will see this after you restart it." } else { "" };
    Ok(Toggled { moved: format!("Turned {what}. {}{later}", moved.moved()), id: moved.id })
}

/// Moves the files of a mod that lies in two places together, as `library_scan` told. Returns what was moved.
#[tauri::command]
pub(crate) async fn library_put_together<R: Runtime>(app: AppHandle<R>, dir: String, id: String) -> Result<String, AppError> {
    run_blocking(move || {
        not_the_games(&dir);
        // Its files may lie on both sides, and parts have no record of when they came.
        if deadlock_running() {
            return Err(AppError::refused("Deadlock is running and may have files of this mod open, so they were not moved. Close Deadlock first."));
        }
        let addons = addons(dir);
        let state = app.state::<AppState>();
        let _one = held(&state.files);
        Ok::<_, AppError>(addons.put_together(&addons.mod_at(&id)?)?)
    })
    .await
}

/// A mod put into addons: its library id, and the name of the file it came from.
#[derive(Serialize)]
pub(crate) struct Added {
    id: String,
    from: String,
    /// What else the creator should know of it.
    note: Option<String>,
}

/// What to know of a mod that was added. `out` takes a mod out of addons, and says whether it did.
fn note_of(put: &Put, out: impl Fn(&str) -> bool) -> Option<String> {
    let mut all = Vec::new();
    if put.changed > 0 {
        let files = if put.changed == 1 { "One file in it is".to_string() } else { format!("{} files in it are", put.changed) };
        all.push(format!("{files} not as its maker packed it. If it looks wrong in the game, download it again."));
    }
    for id in &put.broken {
        let name = id.rsplit('/').next().unwrap_or(id);
        all.push(if out(id) {
            format!("The copy you had, {name}, was not whole, so it went to the Recycle Bin.")
        } else {
            format!("The copy you had, {name}, is not whole. Remove it.")
        });
    }
    (!all.is_empty()).then(|| all.join(" "))
}

/// What is wrong with a zip, as the library says it.
fn not_added(name: &str, why: &str) -> String {
    let mut rest = why.chars();
    let first: String = rest.next().into_iter().flat_map(char::to_uppercase).collect();
    format!("{name} was not added. {first}{}.", rest.as_str().trim_end_matches('.'))
}

/// What came of adding files: the mods that are in now, and why the others are not.
#[derive(Serialize)]
pub(crate) struct AddReport {
    added: Vec<Added>,
    refused: Vec<String>,
}

/// Puts mods into addons: each a `.vpk` of any name, or a `.zip` with one in it. The picked files stay where they are.
#[tauri::command]
pub(crate) async fn library_add<R: Runtime>(app: AppHandle<R>, dir: String, files: Vec<String>) -> Result<AddReport, AppError> {
    jobs::run(app, "library", move |state, job| {
        not_the_games(&dir);
        let addons = addons(&dir);
        let _one = held(&state.files);
        let mut out = AddReport { added: vec![], refused: vec![] };
        for (i, f) in files.iter().enumerate() {
            let from = Path::new(f).file_name().unwrap_or_default().to_string_lossy().into_owned();
            // What is in already stays in.
            if job.step(i, files.len(), &from).is_break() {
                break;
            }
            let vpk = modzip::vpk_of(f).map_err(|e| not_added(&from, &e));
            let put = vpk.and_then(|vpk| addons.add(Path::new(&vpk)).map_err(|e| e.to_string()));
            super::voice::unstage(Path::new(f));
            match put {
                Ok(put) => {
                    arrived(&Path::new(&dir).join(&put.id));
                    let note = note_of(&put, |id| take_out(state, &addons, id).is_ok());
                    out.added.push(Added { id: put.id, from, note });
                }
                Err(e) => out.refused.push(e),
            }
        }
        Ok(out)
    })
    .await
}

/// Takes a mod out of addons: its files go to the Recycle Bin.
#[tauri::command]
pub(crate) async fn library_remove<R: Runtime>(app: AppHandle<R>, dir: String, id: String) -> Result<(), AppError> {
    run_blocking(move || {
        not_the_games(&dir);
        let state = app.state::<AppState>();
        let _one = held(&state.files);
        take_out(&state, &addons(dir), &id)
    })
    .await
}

/// Moves the mod with this library id to the Recycle Bin, unless it is open here or in the game.
fn take_out(state: &State<AppState>, addons: &Addons, id: &str) -> Result<(), AppError> {
    let pak = addons.mod_at(id)?;
    let name = pak.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if open_archive(state).is_ok_and(|l| same_place(&backups::opened_path(state, &l), &pak)) {
        return Err(AppError::refused(format!("{name} is the mod you have open, so it was not removed. Open another one first.")));
    }
    not_in_game(&pak, "removed", "")?;
    Ok(addons.remove(id)?)
}

/// What a mod in the library is about.
#[derive(Serialize)]
pub(crate) struct ModLooks {
    id: String,
    /// The heroes it changes, by their code names.
    heroes: Vec<String>,
    files: usize,
    /// How many files of each kind it has, by their ending.
    kinds: BTreeMap<String, usize>,
    /// The other mods that are on and have some of its files too, but not the same: the game takes each from one mod only.
    clashes: Vec<Clash>,
    /// The end of its file is missing.
    cut: bool,
    /// Its numbered parts that are not there, or not its own.
    gone: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct Clash {
    id: String,
    files: usize,
}

/// Looks into the mods with these library ids. `known`: the code names of the heroes there are.
#[tauri::command]
pub(crate) async fn library_looks(dir: String, ids: Vec<String>, known: Vec<String>) -> Result<Vec<ModLooks>, AppError> {
    run_blocking(move || Ok::<_, AppError>(looks(&addons(dir), &ids, &known))).await
}

fn looks(addons: &Addons, ids: &[String], known: &[String]) -> Vec<ModLooks> {
    // Nothing is said of one that cannot be read.
    let mods: Vec<(&String, VpkArchive)> = ids.iter().filter_map(|id| Some((id, VpkArchive::open(addons.mod_at(id).ok()?).ok()?))).collect();
    let on = |id: &str| !id.contains('/');
    let mut holders: HashMap<&str, Vec<(usize, u32)>> = HashMap::new();
    for (n, (_, v)) in mods.iter().enumerate().filter(|(_, (id, _))| on(id)) {
        for e in v.entries().iter() {
            holders.entry(e.path()).or_default().push((n, e.crc()));
        }
    }
    let look = |(n, (id, v)): (usize, &(&String, VpkArchive))| {
        let pak = addons.mod_at(id).ok();
        let mut kinds = BTreeMap::new();
        let mut with = BTreeMap::new();
        for e in v.entries().iter() {
            let leaf = e.path().rsplit('/').next().unwrap_or_default();
            *kinds.entry(leaf.rsplit_once('.').map_or("", |(_, x)| x).to_string()).or_default() += 1;
            for &(m, _) in holders.get(e.path()).into_iter().flatten().filter(|(m, crc)| *m != n && on(id) && *crc != e.crc()) {
                *with.entry(m).or_default() += 1;
            }
        }
        ModLooks {
            id: (*id).clone(),
            heroes: dl_voice::detect_heroes(v.entries().iter().map(|e| e.path()), known),
            files: v.entries().len(),
            kinds,
            clashes: with.into_iter().map(|(m, files)| Clash { id: mods[m].0.clone(), files }).collect(),
            cut: pak.as_ref().is_some_and(|p| cut_off(v, p)),
            gone: pak.map(|p| missing_parts(v, &p, false)).unwrap_or_default(),
        }
    };
    mods.iter().enumerate().map(look).collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{error, Files};
    use crate::packing::tests::{ended, job_of, names, StopAt};
    use serde_json::json;
    use std::ops::ControlFlow;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stops the work after it was asked this often.
    struct StopAfter(AtomicUsize);

    impl Progress for StopAfter {
        fn step(&self, _: usize, _: usize, _: &str) -> ControlFlow<()> {
            ControlFlow::Continue(())
        }

        fn stopped(&self) -> bool {
            self.0.fetch_sub(1, Ordering::Relaxed) == 0
        }
    }

    #[test]
    fn a_split_mod_is_as_large_as_its_files_together() {
        let f = Files::new();
        let on = f.addons();
        s2_vpk::write_vpk(on.join("pak07_dir.vpk"), &[("a.txt".into(), vec![1; 10])]).unwrap();
        std::fs::write(on.join("pak07_000.vpk"), vec![2; 1000]).unwrap();
        std::fs::write(on.join("pak08_000.vpk"), vec![3; 500]).unwrap();
        let list = std::fs::metadata(on.join("pak07_dir.vpk")).unwrap().len();
        let reply = Harness::new().call("library_scan", json!({ "gameVpk": on.parent().unwrap().join("pak01_dir.vpk") }));
        let got = reply.ok();
        let paks = got["paks"].as_array().unwrap();
        assert_eq!((paks.len(), paks[0]["bytes"].as_u64()), (1, Some(list + 1000)));

        // A part left in the other folder is counted too; a list of the same number there has its own.
        let off = on.join("_disabled");
        std::fs::create_dir_all(&off).unwrap();
        std::fs::write(off.join("pak07_001.vpk"), vec![4; 200]).unwrap();
        let size = |of: &str| {
            let reply = Harness::new().call("library_scan", json!({ "gameVpk": on.parent().unwrap().join("pak01_dir.vpk") }));
            reply.ok()["paks"].as_array().unwrap().iter().find(|p| p["id"] == of).and_then(|p| p["bytes"].as_u64())
        };
        assert_eq!(size("pak07_dir.vpk"), Some(list + 1200));
        s2_vpk::write_vpk(off.join("pak07_dir.vpk"), &[("b.txt".into(), vec![1; 10])]).unwrap();
        let theirs = std::fs::metadata(off.join("pak07_dir.vpk")).unwrap().len();
        assert_eq!((size("pak07_dir.vpk"), size("_disabled/pak07_dir.vpk")), (Some(list + 1000), Some(theirs + 200)));
    }

    #[test]
    fn a_mod_is_zipped_as_a_job() {
        let f = Files::new();
        let (on, out) = (f.addons(), f.0.join("out"));
        std::fs::create_dir_all(&out).unwrap();
        s2_vpk::write_vpk(on.join("pak07_dir.vpk"), &[("a.txt".into(), vec![1; 10])]).unwrap();
        std::fs::write(on.join("pak07_000.vpk"), vec![2; 3 << 20]).unwrap();
        let zip = out.join("mod.zip");
        std::fs::write(&zip, "old").unwrap();
        let h = Harness::new();
        let args = json!({ "dir": on, "id": "pak07_dir.vpk", "output": zip });

        let (r, events) = job_of(&h, "library_export", args.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", (0, 2, "cancelled")));
        // In each piece of both files: 3 MB and the list, and the look for more after each.
        for n in 0..6 {
            let e = zip_mod(&StopAfter(n.into()), on.to_str().unwrap(), "pak07_dir.vpk", &zip).unwrap_err();
            assert_eq!(e, AppError::cancelled(), "after {n}");
        }
        assert_eq!((std::fs::read(&zip).unwrap(), names(&out)), (b"old".to_vec(), vec!["mod.zip".to_string()]));

        let (r, events) = job_of(&h, "library_export", args, false);
        assert_eq!((events[0]["kind"].as_str(), events[0]["item"].as_str()), (Some("export"), Some("pak07_000.vpk")));
        assert_eq!((r.ok().as_u64().unwrap(), ended(&events)), (std::fs::metadata(&zip).unwrap().len(), (2, 2, "done")));
        let bytes = events.last().unwrap()["bytes"].clone();
        assert!(bytes[0].as_u64() > Some(0) && bytes[0] == bytes[1], "{bytes}");
        // Once it is there, a stop comes too late.
        assert!(zip_mod(&StopAt(2), on.to_str().unwrap(), "pak07_dir.vpk", &zip).is_ok());
        assert_eq!(names(&out), ["mod.zip"]);
    }

    #[test]
    fn mods_are_added_and_taken_out() {
        let f = Files::new();
        let (on, dl) = (f.addons(), f.0.join("dl"));
        std::fs::create_dir_all(&dl).unwrap();
        s2_vpk::write_vpk(dl.join("Hat.vpk"), &[("a.txt".into(), vec![1; 1000])]).unwrap();
        std::fs::write(dl.join("notes.vpk"), "no mod").unwrap();
        let h = Harness::new();
        let r = h.call("library_add", json!({ "dir": on, "files": [dl.join("notes.vpk"), dl.join("Hat.vpk")] }));
        let got = r.ok().clone();
        assert_eq!(got["added"], json!([{ "id": "pak01_dir.vpk", "from": "Hat.vpk", "note": null }]));
        assert!(got["refused"][0].as_str().unwrap().starts_with("notes.vpk was not added."), "{got}");
        assert!(on.join("pak01_dir.vpk").is_file() && dl.join("Hat.vpk").is_file());
        std::fs::write(dl.join("old.zip"), "no zip").unwrap();
        let bad = h.call("library_add", json!({ "dir": on, "files": [dl.join("old.zip")] })).ok().clone();
        assert!(bad["refused"][0].as_str().unwrap().starts_with("old.zip was not added. "), "{bad}");
        // Its copy in the library is cut off: the whole one takes its place.
        let whole = std::fs::read(dl.join("Hat.vpk")).unwrap();
        std::fs::write(on.join("pak01_dir.vpk"), &whole[..whole.len() - 500]).unwrap();
        let looks = h.call("library_looks", json!({ "dir": on, "ids": ["pak01_dir.vpk"], "known": [] })).ok().clone();
        assert_eq!(looks[0]["cut"], json!(true));
        let again = h.call("library_add", json!({ "dir": on, "files": [dl.join("Hat.vpk")] })).ok().clone();
        let note = "The copy you had, pak01_dir.vpk, was not whole, so it went to the Recycle Bin.";
        assert_eq!(again["added"], json!([{ "id": "pak02_dir.vpk", "from": "Hat.vpk", "note": note }]));
        assert!(!on.join("pak01_dir.vpk").exists());
        std::fs::rename(on.join("pak02_dir.vpk"), on.join("pak01_dir.vpk")).unwrap();
        h.call("library_remove", json!({ "dir": on, "id": "pak01_dir.vpk" })).ok();
        assert!(!on.join("pak01_dir.vpk").exists());
        assert_eq!(error(h.call("library_remove", json!({ "dir": on, "id": "pak01_dir.vpk" }))), "pak01_dir.vpk: not found in the addons folder");
    }

    #[test]
    fn a_mod_is_looked_into_for_its_heroes_and_what_others_have_too() {
        let f = Files::new();
        let on = f.addons();
        let put = |name: &str, files: &[(&str, u8)]| {
            let files: Vec<_> = files.iter().map(|(p, b)| (p.to_string(), vec![*b; 9])).collect();
            std::fs::create_dir_all(on.join(name).parent().unwrap()).unwrap();
            s2_vpk::write_vpk(on.join(name), &files).unwrap();
        };
        put("pak01_dir.vpk", &[("models/heroes_staging/astro/astro.vmdl_c", 1), ("a/b.vtex_c", 1), ("a/c.vtex_c", 1)]);
        put("pak02_dir.vpk", &[("a/b.vtex_c", 2), ("a/c.vtex_c", 1)]);
        put("_disabled/pak03_dir.vpk", &[("a/b.vtex_c", 3)]);
        let ids = ["pak01_dir.vpk", "pak02_dir.vpk", "_disabled/pak03_dir.vpk", "pak09_dir.vpk"];
        let got = Harness::new().call("library_looks", json!({ "dir": on, "ids": ids, "known": ["astro", "haze"] })).ok().clone();
        let one = json!({ "id": ids[0], "heroes": ["astro"], "files": 3, "kinds": { "vmdl_c": 1, "vtex_c": 2 }, "clashes": [{ "id": ids[1], "files": 1 }], "cut": false, "gone": [] });
        assert_eq!(got[0], one, "the picture that is the same in both is no clash");
        assert_eq!(got[1]["clashes"], json!([{ "id": ids[0], "files": 1 }]));
        assert_eq!((&got[2]["clashes"], got.as_array().unwrap().len()), (&json!([]), 3), "one that is off clashes with none, one that is gone is left out");
    }

    #[test]
    fn a_zip_is_only_made_of_a_pak_the_game_mounts() {
        let f = Files::new();
        for n in ["mod_dir.vpk", "pak00_dir.vpk"] {
            std::fs::write(f.addons().join(n), b"x").unwrap();
            let r = Harness::new().call("library_export", json!({ "dir": f.addons(), "id": n, "output": f.0.join("out.zip") }));
            assert_eq!(error(r), format!("{n}: not a pakNN_dir.vpk the game mounts"));
        }
        assert!(!f.0.join("out.zip").exists());
    }
}
