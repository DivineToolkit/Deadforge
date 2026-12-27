//! The app's log: one file a day in a folder of its own, kept for seven days, never sent anywhere.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tracing_appender::rolling::{RollingFileAppender, Rotation};

const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const PREFIX: &str = "deadforge";
const SUFFIX: &str = "log";
/// Past this a day's file takes no more.
const MOST: u64 = 5 * 1024 * 1024;

/// Logs to `dir` from here on, panics included. Without the folder the app runs without a log.
pub fn start(dir: &Path) {
    sweep(dir, SystemTime::now());
    let Some(log) = subscriber(dir, MOST) else { return };
    if tracing::subscriber::set_global_default(log).is_err() {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        tracing::error!("{p}");
        before(p);
    }));
    tracing::info!("Deadforge {} started", env!("CARGO_PKG_VERSION"));
}

/// What writes today's file in `dir`, up to `most` bytes.
fn subscriber(dir: &Path, most: u64) -> Option<impl tracing::Subscriber + Send + Sync> {
    let file = RollingFileAppender::builder().rotation(Rotation::DAILY).filename_prefix(PREFIX).filename_suffix(SUFFIX).build(dir).ok()?;
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let out = Kept { file, dir: dir.to_path_buf(), home, most };
    Some(tracing_subscriber::fmt().with_writer(Mutex::new(out)).with_ansi(false).with_max_level(tracing::Level::INFO).finish())
}

/// What `f` writes to a log of its own.
#[cfg(test)]
pub fn heard(f: impl FnOnce()) -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("df-heard-{}-{n}", std::process::id()));
    tracing::subscriber::with_default(subscriber(&dir, MOST).unwrap(), f);
    let text = std::fs::read_dir(&dir).unwrap().filter_map(|e| std::fs::read_to_string(e.ok()?.path()).ok()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    text
}

/// The log's file, which takes lines without the user's folder and only so many a day.
struct Kept {
    file: RollingFileAppender,
    dir: PathBuf,
    home: String,
    most: u64,
}

impl Write for Kept {
    /// One whole line at a time.
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let size = today_size(&self.dir, SystemTime::now());
        if size <= self.most {
            let text = short(line, &self.home);
            self.file.write_all(&text)?;
            if size + text.len() as u64 > self.most {
                self.file.write_all(b"The log of today is full.\n")?;
            }
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn is_ours(name: &OsStr) -> bool {
    name.to_str().and_then(|n| n.strip_prefix(PREFIX)?.strip_prefix('.')?.strip_suffix(SUFFIX)?.strip_suffix('.')).is_some()
}

/// The size of the file that was written on the day of `now`, if any was. Another window writes it too.
fn today_size(dir: &Path, now: SystemTime) -> u64 {
    let day = |t: SystemTime| t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400);
    let newest = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| is_ours(&e.file_name())).max_by_key(|e| e.file_name());
    // Asked of the file itself: a folder's listing can be behind an open file.
    let of = newest.and_then(|e| std::fs::metadata(e.path()).ok());
    of.filter(|m| m.modified().is_ok_and(|t| day(t) == day(now))).map_or(0, |m| m.len())
}

fn is_sep(c: &u8) -> bool {
    matches!(c, b'\\' | b'/')
}

/// Where `parts`, with any separators between them, end when they stand at `at`.
fn path_at(text: &[u8], mut at: usize, parts: &[&str]) -> Option<usize> {
    for (n, part) in parts.iter().enumerate() {
        if n > 0 {
            let seps = text[at..].iter().take_while(|c| is_sep(c)).count();
            if seps == 0 {
                return None;
            }
            at += seps;
        }
        let end = at + part.len();
        if !text.get(at..end)?.eq_ignore_ascii_case(part.as_bytes()) {
            return None;
        }
        at = end;
    }
    Some(at)
}

/// Whether the name before `rest` is longer than what was matched.
fn name_goes_on(rest: &[u8]) -> bool {
    let of_name = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'~') || !c.is_ascii();
    match rest {
        [b'.', c, ..] | [c, ..] => of_name(c),
        [] => false,
    }
}

/// The line with the home folder as `~`, and no account's name in any other user folder.
fn short(line: &[u8], home: &str) -> Vec<u8> {
    let home: Vec<&str> = home.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    let mut out = Vec::with_capacity(line.len());
    let mut at = 0;
    while at < line.len() {
        // A home of one part is a drive or a root: nothing to hide in it.
        let own = (home.len() > 1).then(|| path_at(line, at, &home)).flatten();
        if let Some(end) = own.filter(|&end| !name_goes_on(&line[end..])) {
            out.push(b'~');
            at = end;
            continue;
        }
        if let Some(name) = path_at(line, at, &[":", "users", ""]) {
            let len = line[name..].iter().take_while(|c| !is_sep(c) && !matches!(c, b'"' | b':' | b';' | b',' | b')' | b'\n')).count();
            if len > 0 {
                out.extend_from_slice(&line[at..name]);
                out.push(b'~');
                at = name + len;
                continue;
            }
        }
        out.push(line[at]);
        at += 1;
    }
    out
}

/// Removes the log files last written over seven days before `now`. Other files stay.
fn sweep(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = is_ours(&entry.file_name()) && entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > KEPT));
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("df-log-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            Dir(d)
        }

        fn names(&self) -> Vec<String> {
            let mut n: Vec<_> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            n.sort();
            n
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn writes_one_file_of_the_day_in_the_given_folder() {
        let d = Dir::new("write");
        let log = subscriber(&d.0, MOST).unwrap();
        tracing::subscriber::with_default(log, || tracing::warn!("a line of the log"));
        let names = d.names();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("deadforge.") && names[0].ends_with(".log"), "{names:?}");
        let text = std::fs::read_to_string(d.0.join(&names[0])).unwrap();
        assert!(text.contains("WARN") && text.contains("a line of the log"), "{text}");
    }

    #[test]
    fn a_full_file_takes_no_more_lines() {
        let d = Dir::new("full");
        let log = subscriber(&d.0, 300).unwrap();
        tracing::subscriber::with_default(log, || (0..20).for_each(|_| tracing::warn!("a line of the log")));
        let text = std::fs::read_to_string(d.0.join(&d.names()[0])).unwrap();
        assert!(text.len() < 500, "{text}");
        assert!(text.ends_with("The log of today is full.\n") && text.matches("is full").count() == 1, "{text}");
    }

    #[test]
    fn paths_lose_the_users_folder_and_name() {
        let said = |line: &str| String::from_utf8(short(line.as_bytes(), r"C:\Users\Jo Bloggs")).unwrap();
        assert_eq!(said(r"C:\Users\Jo Bloggs\AppData\x: gone"), r"~\AppData\x: gone");
        assert_eq!(said(r#"cause="c:\\users\\jo bloggs\\a""#), r#"cause="~\\a""#);
        assert_eq!(said("c:/Users/Jo Bloggs/a"), "~/a");
        assert_eq!(said(r"D:\Users\JOBLOG~1\a and E:\users\other"), r"D:\Users\~\a and E:\users\~");
        assert_eq!(said("models/heroes/users/a.vmdl_c"), "models/heroes/users/a.vmdl_c");
    }

    #[test]
    fn only_old_log_files_are_removed() {
        let d = Dir::new("sweep");
        std::fs::create_dir_all(&d.0).unwrap();
        let now = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        for (name, days) in [("deadforge.2000-01-01.log", 8), ("deadforge.2000-01-02.log", 6), ("notes.txt", 30), ("other.2000-01-01.log", 30)] {
            let f = std::fs::File::create(d.0.join(name)).unwrap();
            f.set_modified(now - day * days).unwrap();
        }
        sweep(&d.0, now);
        assert_eq!(d.names(), ["deadforge.2000-01-02.log", "notes.txt", "other.2000-01-01.log"]);
    }

    #[test]
    fn a_folder_that_is_not_there_is_fine() {
        sweep(&Dir::new("gone").0, SystemTime::now());
    }
}
