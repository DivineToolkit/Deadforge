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

/// Fails when another program has `file` open so that it can't be moved.
#[cfg(windows)]
pub fn can_go(file: &Path) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x1_0000;
    std::fs::OpenOptions::new().access_mode(DELETE).share_mode(7).open(file).map(drop)
}

#[cfg(not(windows))]
pub fn can_go(file: &Path) -> Result<()> {
    std::fs::symlink_metadata(file).map(drop)
}

/// Moves `file` to the Recycle Bin. Windows asks before it deletes one for good that does not fit in there.
#[cfg(windows)]
pub fn recycle(file: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct Operation {
        window: isize,
        what: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        stopped: i32,
        names: *mut std::ffi::c_void,
        title: *const u16,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHFileOperationW(op: *mut Operation) -> i32;
    }
    const DELETE: u32 = 3;
    // Silent, without a question, to the bin, no error windows, but a question before a file is gone for good.
    const FLAGS: u16 = 0x4 | 0x10 | 0x40 | 0x400 | 0x4000;
    const MAX_PATH: usize = 260;
    // It takes a list of paths: each ends with a zero, and the list with one more.
    let from: Vec<u16> = std::path::absolute(file)?.as_os_str().encode_wide().chain([0, 0]).collect();
    if from.len() > MAX_PATH {
        return Err(Error::other("its path is too long for the Recycle Bin"));
    }
    let (names, none) = (std::ptr::null_mut(), std::ptr::null());
    let mut op = Operation { window: 0, what: DELETE, from: from.as_ptr(), to: none, flags: FLAGS, stopped: 0, names, title: none };
    let code = unsafe { SHFileOperationW(&mut op) };
    if op.stopped != 0 {
        return Err(Error::other("it was stopped"));
    }
    if code != 0 || std::fs::symlink_metadata(file).is_ok() {
        return Err(Error::other(format!("Windows refused it (code {code})")));
    }
    Ok(())
}

/// Nothing is deleted where there is no Recycle Bin.
#[cfg(not(windows))]
pub fn recycle(_file: &Path) -> Result<()> {
    Err(ErrorKind::Unsupported.into())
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

    #[cfg(windows)]
    #[test]
    fn a_recycled_file_lies_in_the_bin() {
        let d = std::env::temp_dir().join(format!("df-recycle-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (file, bytes) = (d.join("pak05_dir.vpk"), format!("df-recycle {} {:?}", std::process::id(), std::time::SystemTime::now()));
        std::fs::write(&file, &bytes).unwrap();
        can_go(&file).unwrap();
        recycle(&file).unwrap();
        assert!(!file.exists() && can_go(&file).is_err() && recycle(&file).is_err());
        let bin = d.canonicalize().unwrap().ancestors().last().unwrap().join("$Recycle.Bin");
        let all = std::fs::read_dir(bin).unwrap().flatten().flat_map(|u| std::fs::read_dir(u.path()).into_iter().flatten().flatten());
        let same = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(p).is_ok_and(|b| b == bytes.as_bytes());
        let found: Vec<PathBuf> = all.map(|e| e.path()).filter(same).collect();
        assert_eq!(found.len(), 1, "it is gone for good");
        // The file and the note of where it was.
        let name = found[0].file_name().unwrap().to_str().unwrap().replacen("$R", "$I", 1);
        std::fs::remove_file(found[0].with_file_name(name)).unwrap();
        std::fs::remove_file(&found[0]).unwrap();

        let long = d.join("x".repeat(250));
        assert!(recycle(&long).unwrap_err().to_string().contains("too long"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
