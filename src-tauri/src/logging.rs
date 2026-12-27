//! The app's log: one file a day in a folder of its own, kept for seven days, never sent anywhere.

use std::path::Path;
use std::time::{Duration, SystemTime};

use tracing_appender::rolling::{RollingFileAppender, Rotation};

const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const PREFIX: &str = "deadforge";
const SUFFIX: &str = "log";

/// Logs to `dir` from here on, panics included. Without the folder the app runs without a log.
pub fn start(dir: &Path) {
    sweep(dir, SystemTime::now());
    let Some(log) = subscriber(dir) else { return };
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

/// What writes today's file in `dir`.
fn subscriber(dir: &Path) -> Option<impl tracing::Subscriber + Send + Sync> {
    let file = RollingFileAppender::builder().rotation(Rotation::DAILY).filename_prefix(PREFIX).filename_suffix(SUFFIX).build(dir).ok()?;
    Some(tracing_subscriber::fmt().with_writer(file).with_ansi(false).with_max_level(tracing::Level::INFO).finish())
}

/// Removes the log files last written over seven days before `now`. Other files stay.
fn sweep(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name.to_str().and_then(|n| n.strip_prefix(PREFIX)?.strip_prefix('.')?.strip_suffix(SUFFIX)?.strip_suffix('.')).is_some();
        let old = ours && entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > KEPT));
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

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
        let log = subscriber(&d.0).unwrap();
        tracing::subscriber::with_default(log, || tracing::warn!("a line of the log"));
        let names = d.names();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("deadforge.") && names[0].ends_with(".log"), "{names:?}");
        let text = std::fs::read_to_string(d.0.join(&names[0])).unwrap();
        assert!(text.contains("WARN") && text.contains("a line of the log"), "{text}");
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
