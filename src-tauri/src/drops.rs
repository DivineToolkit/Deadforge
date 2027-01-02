//! Files dropped on the page: it sees what is in them but not where they lie, so they are copied to a temp folder.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::ipc::{InvokeBody, Request};

use super::error::AppError;
use super::jobs::run_blocking;

/// How long a copy is kept after its last byte came.
const KEPT: Duration = Duration::from_secs(3600);

/// Saves the bytes of a dropped file and returns the path of the copy. Header `x-ext` = its extension. A large file comes
/// in parts: with `x-to`, the file name of the reply before, the bytes go to its end, and `x-at` says how many it has by then.
#[tauri::command]
pub(crate) async fn voice_stage_file(request: Request<'_>) -> Result<String, AppError> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let header = |name: &str| request.headers().get(name).map(|v| v.to_str().unwrap_or_default().to_owned());
    let (ext, to, at) = (header("x-ext"), header("x-to"), header("x-at"));
    let bytes = bytes.clone();
    run_blocking(move || {
        let path = match to {
            Some(name) => more(&name, at.as_deref(), &bytes)?,
            None => first(&ext.unwrap_or_default(), &bytes)?,
        };
        Ok::<_, AppError>(path.to_string_lossy().into_owned())
    })
    .await
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("deadlock-tool-drops")
}

fn first(ext: &str, bytes: &[u8]) -> Result<PathBuf, AppError> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    clean(&dir, SystemTime::now());
    let ext: String = ext.chars().filter(char::is_ascii_alphanumeric).take(5).collect();
    let ext = if ext.is_empty() { "bin" } else { &ext };
    let mut n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    loop {
        let path = dir.join(format!("drop-{n}.{ext}"));
        match std::fs::File::create_new(&path) {
            // Another drop at the same moment.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
            made => {
                made.and_then(|mut f| f.write_all(bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
                return Ok(path);
            }
        }
    }
}

fn more(name: &str, at: Option<&str>, bytes: &[u8]) -> Result<PathBuf, AppError> {
    let path = staged(name).ok_or_else(|| AppError::user("the first part of the dropped file is gone: drop it again"))?;
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::File::options().append(true).open(&path).map_err(failed)?;
    let has = file.metadata().map_err(failed)?.len();
    if at.is_some_and(|at| at.parse() != Ok(has)) {
        return Err(AppError::user("the parts of the dropped file do not fit together: drop it again"));
    }
    file.write_all(bytes).map_err(failed)?;
    Ok(path)
}

/// The copy called `name`, when [`first`] made it.
fn staged(name: &str) -> Option<PathBuf> {
    let (n, ext) = name.strip_prefix("drop-")?.split_once('.')?;
    let ours = n.bytes().all(|b| b.is_ascii_digit()) && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    Some(folder().join(name)).filter(|p| ours && p.is_file())
}

/// Deletes the file at `path` when it is the copy of a dropped one.
#[cfg_attr(not(test), expect(dead_code, reason = "adding mods will call it"))]
pub(crate) fn unstage(path: &Path) {
    let ours = path.file_name().and_then(|n| staged(&n.to_string_lossy()));
    if let Some(p) = ours.filter(|p| p == path) {
        let _ = std::fs::remove_file(p);
    }
}

/// Deletes the copies nothing was written to for an hour.
fn clean(dir: &Path, now: SystemTime) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let written = e.metadata().and_then(|m| m.modified()).ok();
        if written.and_then(|t| now.duration_since(t).ok()).is_some_and(|d| d > KEPT) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{error, Files};
    use serde_json::json;

    fn send(h: &Harness, bytes: &[u8], headers: &[(&str, &str)]) -> Reply {
        h.call_bytes("voice_stage_file", bytes.to_vec(), headers)
    }
    fn path(r: Reply) -> PathBuf {
        PathBuf::from(r.ok().as_str().unwrap())
    }
    fn name(p: &Path) -> &str {
        p.file_name().unwrap().to_str().unwrap()
    }

    #[test]
    fn a_dropped_file_is_kept_with_its_ending() {
        let h = Harness::new();
        let ends = |headers: &[(&str, &str)]| {
            let p = path(send(&h, b"sound", headers));
            assert_eq!(std::fs::read(&p).unwrap(), b"sound");
            std::fs::remove_file(&p).unwrap();
            p.extension().unwrap().to_str().unwrap().to_owned()
        };
        assert_eq!(ends(&[("x-ext", "wav")]), "wav");
        assert_eq!(ends(&[("x-ext", "../M4a.exe")]), "M4aex", "only letters and digits, five at most");
        assert_eq!((ends(&[("x-ext", "..")]), ends(&[])), ("bin".into(), "bin".into()));
        assert_eq!(error(h.call("voice_stage_file", json!({}))), "expected the file's bytes");
    }

    #[test]
    fn a_large_file_comes_in_parts_that_must_fit() {
        let h = Harness::new();
        let p = path(send(&h, b"one ", &[("x-ext", "vpk")]));
        assert_eq!(path(send(&h, b"two ", &[("x-to", name(&p))])), p, "the place may be left out");
        assert_eq!(path(send(&h, b"three", &[("x-to", name(&p)), ("x-at", "8")])), p);
        for at in ["8", "14", "-1", "x", ""] {
            assert!(error(send(&h, b"again", &[("x-to", name(&p)), ("x-at", at)])).contains("do not fit together"), "{at}");
        }
        assert_eq!(std::fs::read(&p).unwrap(), b"one two three");
        unstage(&p);
        assert!(!p.exists());
        assert!(error(send(&h, b"late", &[("x-to", name(&p)), ("x-at", "13")])).contains("is gone"));
        assert!(!p.exists());
    }

    #[test]
    fn nothing_but_a_dropped_copy_is_written_or_deleted() {
        let h = Harness::new();
        let p = path(send(&h, b"mine", &[("x-ext", "vpk")]));
        let other = folder().join(format!("notes-{}.vpk", std::process::id()));
        std::fs::write(&other, "other").unwrap();
        let out = format!("../deadlock-tool-drops/{}", name(&p));
        for to in [name(&other), &out, "drop-1/../x.vpk", "drop-1.vpk", "drop-.vpk", "..", ""] {
            assert!(error(send(&h, b"x", &[("x-to", to)])).contains("is gone"), "{to}");
        }
        let f = Files::new();
        let same_name = f.0.join(name(&p));
        std::fs::write(&same_name, "theirs").unwrap();
        unstage(&same_name);
        unstage(&other);
        assert!(same_name.exists() && other.exists() && std::fs::read(&p).unwrap() == b"mine");
        std::fs::remove_file(other).unwrap();
        unstage(&p);
    }

    #[test]
    fn a_copy_still_being_written_is_not_cleaned_away() {
        let f = Files::new();
        let (slow, old) = (f.0.join("slow"), f.0.join("old"));
        let now = SystemTime::now();
        for p in [&slow, &old] {
            std::fs::write(p, "1").unwrap();
            std::fs::File::options().write(true).open(p).unwrap().set_modified(now - 2 * KEPT).unwrap();
        }
        std::fs::File::options().append(true).open(&slow).unwrap().write_all(b"2").unwrap();
        clean(&f.0, now);
        assert!(slow.exists() && !old.exists());
    }
}
