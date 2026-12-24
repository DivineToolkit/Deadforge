//! Moving files in the game's addons folder: never over a file that is there.

use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

/// Moves `from` to `to`, and fails when something is there.
#[cfg(windows)]
pub fn move_new(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    // The whole path of the folder also takes long names.
    let wide = |p: &Path| -> Vec<u16> {
        let dir = p.parent().and_then(|d| d.canonicalize().ok());
        let whole = dir.zip(p.file_name()).map_or_else(|| p.to_path_buf(), |(d, n)| d.join(n));
        whole.as_os_str().encode_wide().chain([0]).collect()
    };
    let (from, to) = (wide(from), wide(to));
    // Without the flag to replace.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn move_new(from: &Path, to: &Path) -> Result<()> {
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
}

/// Moves `from` to the first of `names` that is free.
pub fn move_to_free(from: &Path, names: impl Iterator<Item = PathBuf>) -> Result<PathBuf> {
    for to in names {
        match move_new(from, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Why a move failed, for the creator.
pub fn why(e: &Error) -> String {
    if e.kind() == ErrorKind::AlreadyExists {
        return "another file has that name there now".into();
    }
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_never_replaces_a_file() {
        let d = std::env::temp_dir().join(format!("df-moves-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let [a, b, c] = ["a", "b", "c"].map(|n| d.join(n));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert_eq!(move_new(&a, &b).unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (b"a".to_vec(), b"b".to_vec()));
        assert_eq!(move_to_free(&a, [b.clone(), c.clone()].into_iter()).unwrap(), c);
        assert_eq!((a.exists(), std::fs::read(&b).unwrap(), std::fs::read(&c).unwrap()), (false, b"b".to_vec(), b"a".to_vec()));
        assert_eq!(move_new(&a, &d.join("e")).unwrap_err().kind(), ErrorKind::NotFound);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
