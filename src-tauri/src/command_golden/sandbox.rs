//! A folder that stands in for every place the app writes to, and a check that nothing else changed.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

/// Environment variables the app reads its folders from.
const MOVED: [&str; 4] = ["APPDATA", "LOCALAPPDATA", "TEMP", "TMP"];
/// Read by the disk cache instead of the two above; never set in a run.
const CLEARED: [&str; 1] = ["DEADFORGE_CACHE"];

/// One sandbox at a time: the environment is process-wide.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// `root/appdata`, `root/localappdata`, `root/temp`, `root/addons`, `root/inputs` and `root/out`.
pub struct Sandbox {
    pub root: PathBuf,
    saved: Vec<(&'static str, Option<OsString>)>,
    // Last field: released after the environment is restored.
    _guard: MutexGuard<'static, ()>,
}

impl Sandbox {
    /// Empties `root`, points the app's folders into it and sends test-in-game to `root/addons`.
    pub fn new(root: PathBuf) -> Sandbox {
        let guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::remove_dir_all(&root);
        let saved = MOVED.iter().chain(&CLEARED).map(|v| (*v, std::env::var_os(v))).collect();
        let sb = Sandbox { root, saved, _guard: guard };
        ACTIVE.store(true, Ordering::SeqCst);
        sb.reset();
        std::fs::create_dir_all(sb.inputs()).unwrap();
        for (var, dir) in [("APPDATA", "appdata"), ("LOCALAPPDATA", "localappdata"), ("TEMP", "temp"), ("TMP", "temp")] {
            std::env::set_var(var, sb.root.join(dir));
        }
        for var in CLEARED {
            std::env::remove_var(var);
        }
        *crate::seams::ADDONS.lock().unwrap_or_else(|e| e.into_inner()) = Some(sb.addons());
        *crate::seams::HOME.lock().unwrap_or_else(|e| e.into_inner()) = Some(sb.root.clone());
        *crate::held(&crate::seams::NOW) = Some(1_767_225_600_000);
        sb
    }

    pub fn inputs(&self) -> PathBuf {
        self.root.join("inputs")
    }
    pub fn out(&self) -> PathBuf {
        self.root.join("out")
    }
    pub fn addons(&self) -> PathBuf {
        self.root.join("addons")
    }

    /// Everything a scenario may write, emptied.
    pub fn reset(&self) {
        for d in ["appdata", "localappdata", "temp", "addons", "out"] {
            let p = self.root.join(d);
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
        }
    }

    /// The folders whose files a scenario's recording keeps, with the drop folder once something was staged.
    pub fn written(&self) -> Vec<PathBuf> {
        let mut out = vec![self.root.join("appdata"), self.root.join("localappdata"), self.addons(), self.out()];
        out.extend(Some(self.drops()).filter(|d| d.is_dir()));
        out
    }

    /// Where `voice_stage_file` puts dropped files.
    pub fn drops(&self) -> PathBuf {
        self.root.join("temp").join("deadlock-tool-drops")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        *crate::held(&crate::seams::NOW) = None;
        // Before the real folders are back.
        *crate::seams::HOME.lock().unwrap_or_else(|e| e.into_inner()) = None;
        for (var, value) in &self.saved {
            match value {
                Some(v) => std::env::set_var(var, v),
                None => std::env::remove_var(var),
            }
        }
        *crate::seams::ADDONS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Size and change time of every file, and every folder, under some folders.
#[derive(Debug, PartialEq, Eq)]
pub struct Listing(BTreeMap<PathBuf, (u64, Option<SystemTime>)>);

impl Listing {
    pub fn of(dirs: &[PathBuf]) -> Listing {
        let mut out = BTreeMap::new();
        for d in dirs {
            list(d, &mut out);
        }
        Listing(out)
    }

    /// What differs from `before`: added, removed or changed files and folders.
    pub fn changes(&self, before: &Listing) -> Vec<String> {
        let mut out = Vec::new();
        for (p, v) in &self.0 {
            match before.0.get(p) {
                None => out.push(format!("added {}", p.display())),
                Some(w) if w != v => out.push(format!("changed {}", p.display())),
                _ => {}
            }
        }
        out.extend(before.0.keys().filter(|p| !self.0.contains_key(*p)).map(|p| format!("removed {}", p.display())));
        out
    }
}

fn list(dir: &Path, out: &mut BTreeMap<PathBuf, (u64, Option<SystemTime>)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            out.insert(p.clone(), (0, None));
            list(&p, out);
        } else {
            out.insert(p, (m.len(), m.modified().ok()));
        }
    }
}

/// The owner's own folders the app would use without the sandbox.
pub fn real_places(game_dir: &Path) -> Vec<PathBuf> {
    assert!(!ACTIVE.load(Ordering::SeqCst), "real_places read the environment while a sandbox is active; call it before Sandbox::new");
    let var = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let mut out = Vec::new();
    out.extend(var("APPDATA").map(|d| d.join("Deadforge")));
    out.extend(var("LOCALAPPDATA").map(|d| d.join("Deadforge")));
    out.push(std::env::temp_dir().join("deadlock-tool-drops"));
    out.push(game_dir.join("game").join("citadel").join("addons"));
    out
}

#[test]
fn listing_reports_added_changed_and_removed_files() {
    let d = std::env::temp_dir().join(format!("df-listing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("a.txt"), b"a").unwrap();
    std::fs::write(d.join("sub").join("b.txt"), b"b").unwrap();
    let before = Listing::of(std::slice::from_ref(&d));
    assert!(Listing::of(std::slice::from_ref(&d)).changes(&before).is_empty());
    std::fs::write(d.join("a.txt"), b"aa").unwrap();
    std::fs::remove_file(d.join("sub").join("b.txt")).unwrap();
    std::fs::write(d.join("c.txt"), b"c").unwrap();
    let mut got = Listing::of(std::slice::from_ref(&d)).changes(&before);
    got.sort();
    let show = |what: &str, f: &Path| format!("{what} {}", d.join(f).display());
    assert_eq!(got, [show("added", Path::new("c.txt")), show("changed", Path::new("a.txt")), show("removed", &Path::new("sub").join("b.txt"))]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn real_places_are_the_app_folders_and_the_game_addons() {
    let got = real_places(Path::new(r"D:\Steam\Deadlock"));
    assert_eq!(got.last(), Some(&Path::new(r"D:\Steam\Deadlock").join("game").join("citadel").join("addons")));
    assert!(got.iter().filter(|p| p.ends_with("Deadforge")).count() == 2, "{got:?}");
}

#[test]
#[ignore = "changes this process's environment; run alone"]
fn the_sandbox_moves_the_app_folders_and_puts_them_back() {
    let vars: Vec<&str> = MOVED.iter().chain(&CLEARED).copied().collect();
    let before: Vec<Option<OsString>> = vars.iter().map(std::env::var_os).collect();
    let root = std::env::temp_dir().join(format!("df-sandbox-{}", std::process::id()));
    {
        let sb = Sandbox::new(root.clone());
        assert_eq!(std::env::temp_dir(), root.join("temp"));
        assert_eq!(std::env::var_os("APPDATA"), Some(root.join("appdata").into_os_string()));
        assert_eq!(std::env::var_os("LOCALAPPDATA"), Some(root.join("localappdata").into_os_string()));
        assert_eq!(std::env::var_os("DEADFORGE_CACHE"), None);
        assert_eq!(*crate::seams::ADDONS.lock().unwrap(), Some(sb.addons()));
        assert!(sb.written().iter().all(|d| d.is_dir()) && sb.written().len() == 4 && sb.inputs().is_dir());
        std::fs::create_dir_all(sb.drops()).unwrap();
        assert_eq!(sb.written().last(), Some(&root.join("temp").join("deadlock-tool-drops")));
        std::fs::write(sb.out().join("x.txt"), b"x").unwrap();
        sb.reset();
        assert!(!sb.out().join("x.txt").exists() && sb.out().is_dir());
    }
    assert_eq!(vars.iter().map(std::env::var_os).collect::<Vec<_>>(), before);
    assert_eq!(*crate::seams::ADDONS.lock().unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn listing_reports_added_and_removed_folders() {
    let d = std::env::temp_dir().join(format!("df-listing-dirs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("keep")).unwrap();
    std::fs::create_dir_all(d.join("gone")).unwrap();
    let before = Listing::of(std::slice::from_ref(&d));
    std::fs::create_dir_all(d.join("new").join("inner")).unwrap();
    std::fs::remove_dir(d.join("gone")).unwrap();
    std::fs::write(d.join("keep").join("f.txt"), b"f").unwrap();
    let mut got = Listing::of(std::slice::from_ref(&d)).changes(&before);
    got.sort();
    let show = |what: &str, f: &Path| format!("{what} {}", d.join(f).display());
    assert_eq!(
        got,
        [
            show("added", &Path::new("keep").join("f.txt")),
            show("added", Path::new("new")),
            show("added", &Path::new("new").join("inner")),
            show("removed", Path::new("gone"))
        ]
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[ignore = "changes this process's environment; run alone"]
fn a_second_sandbox_waits_for_the_first_and_restores_the_real_values() {
    let before: Vec<Option<OsString>> = MOVED.iter().chain(&CLEARED).map(std::env::var_os).collect();
    let base = std::env::temp_dir().join(format!("df-sandbox-two-{}", std::process::id()));
    let a = Sandbox::new(base.join("a"));
    let (tx, rx) = std::sync::mpsc::channel();
    let b_root = base.join("b");
    let t = std::thread::spawn(move || {
        let b = Sandbox::new(b_root);
        tx.send(std::env::var_os("APPDATA")).unwrap();
        drop(b);
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(rx.try_recv().is_err(), "the second sandbox started while the first was alive");
    assert_eq!(std::env::var_os("APPDATA"), Some(base.join("a").join("appdata").into_os_string()));
    drop(a);
    t.join().unwrap();
    assert_eq!(rx.recv().unwrap(), Some(base.join("b").join("appdata").into_os_string()));
    assert_eq!(MOVED.iter().chain(&CLEARED).map(std::env::var_os).collect::<Vec<_>>(), before);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
#[ignore = "changes this process's environment; run alone"]
#[should_panic(expected = "sandbox is active")]
fn real_places_refuses_to_run_inside_a_sandbox() {
    let _sb = Sandbox::new(std::env::temp_dir().join(format!("df-sandbox-places-{}", std::process::id())));
    let _ = real_places(Path::new(r"D:\Steam\Deadlock"));
}

#[test]
#[ignore = "changes this process's environment; run alone"]
fn real_places_takes_the_drop_folder_from_the_temp_dir_the_app_uses() {
    let (temp, tmp) = (std::env::var_os("TEMP"), std::env::var_os("TMP"));
    std::env::set_var("TEMP", r"C:\df-test-temp");
    std::env::set_var("TMP", r"C:\df-test-tmp");
    let got = real_places(Path::new(r"D:\Steam\Deadlock"));
    for (v, old) in [("TEMP", temp), ("TMP", tmp)] {
        match old {
            Some(o) => std::env::set_var(v, o),
            None => std::env::remove_var(v),
        }
    }
    assert!(got.contains(&Path::new(r"C:\df-test-tmp").join("deadlock-tool-drops")), "{got:?}");
}

#[test]
#[ignore = "changes this process's environment; run alone"]
fn dropping_a_sandbox_survives_a_poisoned_addons_lock() {
    let before: Vec<Option<OsString>> = MOVED.iter().chain(&CLEARED).map(std::env::var_os).collect();
    let root = std::env::temp_dir().join(format!("df-sandbox-poison-{}", std::process::id()));
    let sb = Sandbox::new(root.clone());
    let _ = std::thread::spawn(|| {
        let _held = crate::seams::ADDONS.lock().unwrap();
        panic!("poison the addons lock");
    })
    .join();
    assert!(crate::seams::ADDONS.is_poisoned());
    drop(sb);
    assert_eq!(MOVED.iter().chain(&CLEARED).map(std::env::var_os).collect::<Vec<_>>(), before);
    crate::seams::ADDONS.clear_poison();
    assert_eq!(*crate::seams::ADDONS.lock().unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}
