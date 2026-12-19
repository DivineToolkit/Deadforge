//! A folder that stands in for every place the app writes to, and a check that nothing else changed.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Environment variables the app reads its folders from.
const MOVED: [&str; 4] = ["APPDATA", "LOCALAPPDATA", "TEMP", "TMP"];
/// Read by the disk cache instead of the two above; never set in a run.
const CLEARED: [&str; 1] = ["DEADFORGE_CACHE"];

/// `root/appdata`, `root/localappdata`, `root/temp`, `root/addons`, `root/inputs` and `root/out`.
pub struct Sandbox {
    pub root: PathBuf,
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl Sandbox {
    /// Empties `root`, points the app's folders into it and sends test-in-game to `root/addons`.
    pub fn new(root: PathBuf) -> Sandbox {
        let _ = std::fs::remove_dir_all(&root);
        let saved = MOVED.iter().chain(&CLEARED).map(|v| (*v, std::env::var_os(v))).collect();
        let sb = Sandbox { root, saved };
        sb.reset();
        std::fs::create_dir_all(sb.inputs()).unwrap();
        for (var, dir) in [("APPDATA", "appdata"), ("LOCALAPPDATA", "localappdata"), ("TEMP", "temp"), ("TMP", "temp")] {
            std::env::set_var(var, sb.root.join(dir));
        }
        for var in CLEARED {
            std::env::remove_var(var);
        }
        *crate::seams::ADDONS.lock().unwrap() = Some(sb.addons());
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

    /// The folders whose files a scenario's recording keeps.
    pub fn written(&self) -> [PathBuf; 4] {
        [self.root.join("appdata"), self.root.join("localappdata"), self.addons(), self.out()]
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        for (var, value) in &self.saved {
            match value {
                Some(v) => std::env::set_var(var, v),
                None => std::env::remove_var(var),
            }
        }
        *crate::seams::ADDONS.lock().unwrap() = None;
    }
}

/// Size and change time of every file under some folders.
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

    /// What differs from `before`: added, removed or changed files.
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
            list(&p, out);
        } else {
            out.insert(p, (m.len(), m.modified().ok()));
        }
    }
}

/// The owner's own folders the app would use without the sandbox.
pub fn real_places(game_dir: &Path) -> Vec<PathBuf> {
    let var = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let mut out = Vec::new();
    out.extend(var("APPDATA").map(|d| d.join("Deadforge")));
    out.extend(var("LOCALAPPDATA").map(|d| d.join("Deadforge")));
    out.extend(var("TEMP").map(|t| t.join("deadlock-tool-drops")));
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
        assert!(sb.written().iter().all(|d| d.is_dir()) && sb.inputs().is_dir());
        std::fs::write(sb.out().join("x.txt"), b"x").unwrap();
        sb.reset();
        assert!(!sb.out().join("x.txt").exists() && sb.out().is_dir());
    }
    assert_eq!(vars.iter().map(std::env::var_os).collect::<Vec<_>>(), before);
    assert_eq!(*crate::seams::ADDONS.lock().unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}
