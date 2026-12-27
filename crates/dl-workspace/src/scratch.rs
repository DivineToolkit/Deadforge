//! A folder for files that are not finished yet, beside the place they go to. Its name tells whose it is, so what a
//! crash left can be deleted, and a lock in it tells that it is in use.

use std::collections::HashSet;
use std::fs::{File, TryLockError};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const LOCK: &str = "lock";
/// Ending of the file that tells that what was taken out is not needed any more.
const PLACED: &str = "placed";
/// How long one without a lock is left alone.
const HOUR: Duration = Duration::from_secs(3600);

/// Gone with all it holds when dropped.
pub struct Scratch {
    dir: PathBuf,
    files: PathBuf,
    lock: Option<File>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        self.lock = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Scratch {
    /// A new one in `dir`, which is made when missing. Deletes what a crash left there.
    pub fn new(dir: &Path) -> Result<Scratch> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let at = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
        std::fs::create_dir_all(at)?;
        sweep(at);
        Scratch::numbered(at, std::iter::repeat_with(|| NEXT.fetch_add(1, Ordering::Relaxed)).take(100), File::try_lock)
    }

    /// One in `at` with the first of `numbers` that is free.
    fn numbered(at: &Path, numbers: impl IntoIterator<Item = u32>, lock: impl Fn(&File) -> std::result::Result<(), TryLockError>) -> Result<Scratch> {
        for n in numbers {
            let dir = at.join(format!("deadforge-{}-{n}.writing", std::process::id()));
            match std::fs::create_dir(&dir) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                r => r?,
            }
            let mut made = Scratch { files: dir.join("files"), dir, lock: None };
            // A killed run with the same process number may have left files under this one.
            if made.replaced().exists() || made.replaced().with_extension(PLACED).exists() {
                continue;
            }
            let file = File::create(made.dir.join(LOCK))?;
            let locked = match lock(&file) {
                // It goes on without: no other Deadforge can lock it there, so `sweep` leaves it alone.
                Err(TryLockError::Error(e)) if has_no_locks(&e) => Ok(()),
                r => r,
            };
            match locked {
                Ok(()) => {
                    made.lock = Some(file);
                    std::fs::create_dir(&made.files)?;
                    return Ok(made);
                }
                // Another Deadforge may be looking whether it is in use.
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => {
                    let said =
                        format!("Deadforge cannot write here safely, because this drive does not let it lock a file ({e}). Choose a folder on another drive");
                    return Err(Error::new(e.kind(), said));
                }
            }
        }
        Err(Error::new(ErrorKind::ResourceBusy, "other programs keep the new files here in use. Try again"))
    }

    /// Where the files go that [`Scratch::place`] takes out.
    fn replaced(&self) -> PathBuf {
        self.dir.with_extension("replaced")
    }

    /// Where the files go.
    pub fn path(&self) -> &Path {
        &self.files
    }

    /// Moves `files`, paths in [`Scratch::path`], to the same paths in `to`, over the files there: all of them, or
    /// everything there is as before.
    pub fn place(&self, files: &[PathBuf], to: &Path) -> std::result::Result<(), String> {
        self.place_by(files, to, pause)
    }

    fn place_by(&self, files: &[PathBuf], to: &Path, before: impl FnMut(u32)) -> std::result::Result<(), String> {
        // No sweep takes this name: a crash must not cost the files that were there.
        let mut placing = Placing { new: &self.files, old: self.replaced(), to, moved: Vec::new(), folders: Vec::new() };
        let mut seen = HashSet::new();
        for f in files.iter().filter(|f| seen.insert(f.to_string_lossy().to_lowercase())) {
            if let Err(e) = placing.one(f) {
                let said = format!("{}: {e}", to.join(f).display());
                return Err(if placing.undo() { said } else { format!("{said}. Files that were there are kept in {}", placing.old.display()) });
            }
        }
        clear(&placing.old, before);
        Ok(())
    }
}

struct Placing<'a> {
    new: &'a Path,
    old: PathBuf,
    to: &'a Path,
    /// Each file, whether one was there, and whether the new one is.
    moved: Vec<(&'a Path, bool, bool)>,
    folders: Vec<PathBuf>,
}

impl<'a> Placing<'a> {
    fn one(&mut self, f: &'a Path) -> Result<()> {
        let at = self.to.join(f);
        let parent = at.parent().unwrap_or(self.to);
        let missing: Vec<&Path> = parent.ancestors().take_while(|d| !d.exists()).collect();
        for d in missing.into_iter().rev() {
            std::fs::create_dir(d)?;
            self.folders.push(d.to_path_buf());
        }
        if at.is_dir() {
            return Err(Error::new(ErrorKind::IsADirectory, "a folder has that name"));
        }
        let there = at.symlink_metadata().is_ok();
        if there {
            let old = self.old.join(f);
            std::fs::create_dir_all(old.parent().unwrap_or(&self.old))?;
            rename(&at, &old)?;
        }
        self.moved.push((f, there, false));
        rename(&self.new.join(f), &at)?;
        if let Some(last) = self.moved.last_mut() {
            last.2 = true;
        }
        Ok(())
    }

    /// False when a file could not be put back.
    fn undo(&self) -> bool {
        let mut whole = true;
        for (f, there, placed) in self.moved.iter().rev() {
            let at = self.to.join(f);
            if *placed {
                let _ = std::fs::remove_file(&at);
            }
            if *there {
                whole &= rename(&self.old.join(f), &at).is_ok();
            }
        }
        for d in self.folders.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
        if whole {
            clear(&self.old, pause);
        }
        whole
    }
}

/// Deletes what was taken out, also when a virus scanner has it open for some seconds. `before` is called before each try
/// with its number.
fn clear(old: &Path, mut before: impl FnMut(u32)) {
    if !old.exists() {
        return;
    }
    // Beside the folder, so it is there as long as anything in it.
    let placed = old.with_extension(PLACED);
    let _ = File::create(&placed);
    let gone = (0..=50).any(|n| {
        before(n);
        is_gone(old)
    });
    if gone {
        let _ = std::fs::remove_file(placed);
    }
}

fn pause(n: u32) {
    if n > 0 {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Deletes the folder; false when some of it is still there.
fn is_gone(dir: &Path) -> bool {
    !std::fs::remove_dir_all(dir).is_err_and(|e| e.kind() != ErrorKind::NotFound)
}

/// A virus scanner may hold a new file for a moment.
fn rename(from: &Path, to: &Path) -> Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if tries < 10 && (e.kind() == ErrorKind::PermissionDenied || e.raw_os_error() == Some(SHARING_VIOLATION)) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

/// Whether a drive that knows no locks said this, as some network shares do.
fn has_no_locks(e: &Error) -> bool {
    const INVALID_FUNCTION: i32 = 1;
    const NOT_SUPPORTED: i32 = 50;
    matches!(e.raw_os_error(), Some(INVALID_FUNCTION | NOT_SUPPORTED))
}

fn number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Whether it is the name of a [`Scratch`] with this ending.
fn numbered(name: &str, ending: &str) -> bool {
    let n = name.strip_prefix("deadforge-").and_then(|n| n.strip_suffix(ending)).and_then(|n| n.split_once('-'));
    n.is_some_and(|(a, b)| number(a) && number(b))
}

fn is_ours(name: &str) -> bool {
    // The second is what earlier versions made for a zip.
    numbered(name, ".writing") || name.strip_prefix("deadforge_dmm_").is_some_and(number)
}

/// The folders in `dir` with files that were taken out by a [`Scratch::place`] that never ended.
pub fn left_behind(dir: &Path) -> Vec<PathBuf> {
    let in_use = |p: &Path| File::open(p.with_extension("writing").join(LOCK)).is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)));
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let ours = all.filter(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| numbered(n, ".replaced")));
    ours.filter(|p| !p.with_extension(PLACED).exists() && !in_use(p)).collect()
}

/// Deletes the folders in `dir` that a crash left, and those a finished [`Scratch::place`] could not delete.
pub fn sweep(dir: &Path) {
    sweep_by(dir, File::try_lock);
}

fn sweep_by(dir: &Path, try_lock: impl Fn(&File) -> std::result::Result<(), TryLockError>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_str().is_some_and(|n| numbered(n, ".placed")) {
            if is_gone(&e.path().with_extension("replaced")) {
                let _ = std::fs::remove_file(e.path());
            }
            continue;
        }
        if !e.file_type().is_ok_and(|t| t.is_dir()) || !e.file_name().to_str().is_some_and(is_ours) {
            continue;
        }
        let unused = match File::open(e.path().join(LOCK)) {
            Ok(lock) => try_lock(&lock).is_ok(),
            // Just being made, or of an earlier version.
            Err(_) => e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > HOUR)),
        };
        if unused {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Dir {
        fn new(tag: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("dl_workspace_scratch_{tag}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }

        fn names(&self) -> Vec<String> {
            let mut n: Vec<_> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            n.sort();
            n
        }
    }

    #[test]
    fn only_what_a_crash_left_is_swept() {
        let d = Dir::new("sweep");
        let live = Scratch::new(&d.0).unwrap();
        let name = live.dir.file_name().unwrap().to_str().unwrap().to_string();
        let dead = d.0.join("deadforge-7-0.writing");
        std::fs::create_dir(&dead).unwrap();
        std::fs::write(dead.join(LOCK), "").unwrap();
        std::fs::write(dead.join(".tmpAbC123"), "half a pack").unwrap();
        // No lock yet: another one may be making it now.
        let others = ["deadforge-8-0.writing", "deadforge-7-0.replaced", "deadforge-x-0.writing", "deadforge_dmm_mine", "mine.writing"];
        for o in others {
            std::fs::create_dir(d.0.join(o)).unwrap();
        }
        sweep(&d.0);
        let mut left = [&others.map(String::from)[..], &[name]].concat();
        left.sort();
        assert_eq!(d.names(), left);
        assert!(is_ours("deadforge_dmm_42"));
        drop(live);
        assert_eq!(d.names().len(), others.len());
    }

    #[test]
    fn a_drive_without_locks_is_written_to_all_the_same() {
        for code in [1, 50] {
            let d = Dir::new(&format!("no_locks_{code}"));
            let none = |_: &File| Err(TryLockError::Error(Error::from_raw_os_error(code)));
            let s = Scratch::numbered(&d.0, 0.., none).unwrap();
            std::fs::write(s.path().join("a.txt"), "new").unwrap();
            sweep_by(&d.0, none);
            s.place(&["a.txt".into()], &d.0).unwrap();
            drop(s);
            assert_eq!(std::fs::read(d.0.join("a.txt")).unwrap(), b"new");
            assert_eq!(d.names(), ["a.txt"]);
        }
    }

    #[test]
    fn a_lock_that_fails_is_refused_and_a_busy_one_given_up() {
        let d = Dir::new("lock");
        // Access denied.
        let e = Scratch::numbered(&d.0, 0.., |_| Err(TryLockError::Error(Error::from_raw_os_error(5)))).err().unwrap();
        assert!(e.to_string().starts_with("Deadforge cannot write here safely"), "{e}");
        let e = Scratch::numbered(&d.0, 0..3, |_| Err(TryLockError::WouldBlock)).err().unwrap();
        assert_eq!(e.kind(), ErrorKind::ResourceBusy);
        assert!(d.names().is_empty());
    }

    #[test]
    fn a_number_with_files_left_under_it_is_not_used_again() {
        let d = Dir::new("number");
        let left = d.0.join(format!("deadforge-{}-5.replaced", std::process::id()));
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join("a.txt"), "the only copy").unwrap();
        let s = Scratch::numbered(&d.0, 5.., File::try_lock).unwrap();
        assert!(s.dir.ends_with(format!("deadforge-{}-6.writing", std::process::id())));
        drop(s);
        assert_eq!(std::fs::read(left.join("a.txt")).unwrap(), b"the only copy");
        assert_eq!(d.names().len(), 1);
    }

    #[test]
    fn what_a_cut_off_move_took_out_is_found() {
        let d = Dir::new("left");
        let live = Scratch::new(&d.0).unwrap();
        let left = d.0.join("deadforge-7-0.replaced");
        for p in [&left, &live.replaced(), &d.0.join("mine.replaced")] {
            std::fs::create_dir(p).unwrap();
        }
        assert_eq!(left_behind(&d.0), [left]);
    }

    #[test]
    fn files_are_placed_over_others_or_not_at_all() {
        let d = Dir::new("place");
        let to = d.0.join("to");
        std::fs::create_dir(&to).unwrap();
        std::fs::write(to.join("a.txt"), "old a").unwrap();
        std::fs::write(to.join("mine.txt"), "mine").unwrap();
        let files = ["a.txt", "x/y/b.txt", "c.txt"].map(PathBuf::from);
        let made = || {
            let s = Scratch::new(&d.0).unwrap();
            std::fs::create_dir_all(s.path().join("x/y")).unwrap();
            files.iter().for_each(|f| std::fs::write(s.path().join(f), "new").unwrap());
            s
        };
        // The last one cannot go there: a folder has its name.
        std::fs::create_dir(to.join("c.txt")).unwrap();
        let e = made().place(&files, &to).unwrap_err();
        assert!(e.contains("c.txt"), "{e}");
        assert_eq!(std::fs::read(to.join("a.txt")).unwrap(), b"old a");
        assert!(!to.join("x").exists());
        assert_eq!(d.names(), ["to"]);

        std::fs::remove_dir(to.join("c.txt")).unwrap();
        // The same file under two spellings goes there once.
        let twice = [&files[..], &[PathBuf::from("A.txt")]].concat();
        made().place(&twice, &to).unwrap();
        for f in &files {
            assert_eq!(std::fs::read(to.join(f)).unwrap(), b"new");
        }
        assert_eq!(std::fs::read(to.join("mine.txt")).unwrap(), b"mine");
        assert_eq!(d.names(), ["to"]);
    }

    /// Places a new `a.txt` over the one in `d`, whose old one a scanner opens; it lets go before try number `free`.
    #[cfg(windows)]
    fn place_scanned(d: &Dir, free: u32) -> (u32, Option<File>) {
        use std::os::windows::fs::OpenOptionsExt;
        let s = Scratch::new(&d.0).unwrap();
        std::fs::write(d.0.join("a.txt"), "old").unwrap();
        std::fs::write(s.path().join("a.txt"), "new").unwrap();
        let (mut open, mut tries) = (None, 0);
        let scan = |n| {
            tries += 1;
            if n == 0 {
                open = Some(File::options().read(true).share_mode(1).open(s.replaced().join("a.txt")).unwrap());
            } else if n == free {
                open = None;
            }
        };
        s.place_by(&["a.txt".into()], &d.0, scan).unwrap();
        assert_eq!(std::fs::read(d.0.join("a.txt")).unwrap(), b"new");
        (tries, open)
    }

    #[test]
    #[cfg(windows)]
    fn what_a_scanner_has_open_is_deleted_when_it_is_free() {
        let d = Dir::new("scanned");
        let (tries, _) = place_scanned(&d, 20);
        assert_eq!((tries, d.names()), (21, vec!["a.txt".to_string()]));
    }

    #[test]
    #[cfg(windows)]
    fn what_a_finished_move_could_not_delete_is_no_cut_off_one() {
        let d = Dir::new("held");
        let (_, open) = place_scanned(&d, u32::MAX);
        assert!(open.is_some() && d.names().iter().any(|n| n.ends_with(".replaced")), "{:?}", d.names());
        let again = || {
            let files = ["a.txt".to_string()];
            let one = |_: usize, to: &Path| {
                std::fs::write(to.join("a.txt"), "newer")?;
                Ok::<_, s2_vpk::VpkError>(to.join("a.txt"))
            };
            crate::unpack::<crate::UnpackError>(&files, &d.0, &d.0, |_, _, _| Ok(()), one)
        };
        // Also while it is still open.
        assert_eq!(again().map_err(|e| e.to_string()), Ok(()));
        drop(open);
        assert_eq!(again().map_err(|e| e.to_string()), Ok(()));
        assert_eq!((std::fs::read(d.0.join("a.txt")).unwrap(), d.names()), (b"newer".to_vec(), vec!["a.txt".to_string()]));
    }

    #[test]
    fn a_number_whose_mark_is_left_is_not_used_again() {
        let d = Dir::new("mark");
        std::fs::write(d.0.join(format!("deadforge-{}-5.placed", std::process::id())), "").unwrap();
        let s = Scratch::numbered(&d.0, 5.., File::try_lock).unwrap();
        assert!(s.dir.ends_with(format!("deadforge-{}-6.writing", std::process::id())));
        drop(s);
        sweep(&d.0);
        assert!(d.names().is_empty());
    }
}
