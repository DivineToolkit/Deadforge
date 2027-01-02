//! Values the command recorder fixes; never set outside its tests.

pub static SPREAD_SEED: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);
pub static ADDONS: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
/// Held by tests that set `ADDONS` and by tests that need the real rule.
pub static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// The sandbox `%APPDATA%` lies in, while one is there.
pub static HOME: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
/// The time an install is recorded with, in ms since 1970.
pub static NOW: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// When the made-up Deadlock was started, in ms since 1970; none runs without it. Set it only while `ALONE` is held.
pub static DEADLOCK: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

type Once = Box<dyn FnOnce() + Send>;
/// Run once right before a pack or a backup goes over the file at this path.
pub static BEFORE_RENAME: std::sync::Mutex<Option<(std::path::PathBuf, Once)>> = std::sync::Mutex::new(None);

pub fn before_rename(to: &std::path::Path) {
    let f = super::held(&BEFORE_RENAME).take_if(|(at, _)| at == to);
    if let Some((_, f)) = f {
        f();
    }
}

/// Run before each file of a mod is moved and after the last one, and before each look for a file that came late.
pub static STEP: std::sync::Mutex<Option<Box<dyn FnMut() + Send>>> = std::sync::Mutex::new(None);

pub fn step() {
    if let Some(f) = super::held(&STEP).as_mut() {
        f();
    }
}

type Each = Box<dyn FnMut(&std::path::Path) + Send>;
/// Run before each try to delete a file that was replaced, in place of the wait between two.
pub static BEFORE_DELETE: std::sync::Mutex<Option<Each>> = std::sync::Mutex::new(None);

/// Whether something was run.
pub fn before_delete(p: &std::path::Path) -> bool {
    super::held(&BEFORE_DELETE).as_mut().map(|f| f(p)).is_some()
}

/// No test reads or writes the creator's own files.
pub fn in_a_sandbox(dir: &std::path::Path) {
    let ok = super::held(&HOME).as_ref().is_some_and(|h| dir.starts_with(h));
    assert!(ok, "a test would use {}: run it in a Sandbox, or put a test-saves folder beside its mod", dir.display());
}

/// No test writes to the addons folder (`dir`) of an installed game.
pub fn not_the_games(dir: &std::path::Path) {
    let game = dir.parent().and_then(std::path::Path::parent).map(|g| g.join("bin").join("win64").join(&dl_data::newest().paths.install.exe));
    assert!(!game.is_some_and(|exe| exe.exists()), "a test would write to the game's own {}", dir.display());
}

/// Tests put nothing into the creator's Recycle Bin: theirs is the folder `bin` beside the addons folder.
pub fn to_bin(file: &std::path::Path) -> std::io::Result<()> {
    let addons = file.ancestors().find(|d| d.ends_with("addons")).ok_or(std::io::ErrorKind::NotFound)?;
    let bin = addons.with_file_name("bin");
    std::fs::create_dir_all(&bin)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    dl_addons::moves::move_to_free(file, (0..).map(|n| bin.join(if n == 0 { name.to_string() } else { format!("{n}-{name}") }))).map(drop)
}
