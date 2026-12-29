//! A creator's own sounds: a folder of files, sorted into folders. Paths in it are relative, with `/`.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;

/// Why the library was not read or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LibraryError {
    /// The library will not do it.
    Refused(&'static str),
    /// These bytes are no sound a line can use.
    Sound(String),
    /// A file or folder could not be read or written.
    File(String),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::Refused(t) => f.write_str(t),
            LibraryError::Sound(t) | LibraryError::File(t) => f.write_str(t),
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<std::io::Error> for LibraryError {
    fn from(e: std::io::Error) -> Self {
        LibraryError::File(e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SoundEntry {
    /// Relative to the library, with `/`.
    pub path: String,
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SoundLibrary {
    pub root: String,
    pub entries: Vec<SoundEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Imported {
    pub added: usize,
    /// Files that are no sound a line can use, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<String>,
}

const AUDIO_EXT: [&str; 7] = ["mp3", "wav", "ogg", "flac", "m4a", "aac", "opus"];
const BAD_PATH: LibraryError = LibraryError::Refused("bad path");

/// Says why a file's bytes are no sound to keep.
pub type Check<'a> = &'a dyn Fn(&[u8]) -> Result<(), String>;

/// Held while a name is looked for and taken, so no two changes take the same one.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `name` without what a file name cannot have.
fn plain(name: &str) -> String {
    name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect()
}

pub struct Library {
    root: PathBuf,
}

impl Library {
    /// The library in the folder `root`, made when it is not there.
    pub fn open(root: PathBuf) -> Result<Library, LibraryError> {
        std::fs::create_dir_all(&root)?;
        Ok(Library { root })
    }

    /// The place of a relative path, refusing anything that leads out.
    fn at(&self, rel: &str) -> Result<PathBuf, LibraryError> {
        let mut p = self.root.clone();
        for part in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
            // Windows drops dots and spaces at the end of a name: `...` is the folder itself.
            if part.contains(':') || part.trim_end_matches(['.', ' ']).is_empty() {
                return Err(BAD_PATH);
            }
            p.push(part);
        }
        Ok(p)
    }

    /// As [`Library::at`], for something in the library, not the library itself.
    fn inside(&self, rel: &str, refused: &'static str) -> Result<PathBuf, LibraryError> {
        let p = self.at(rel)?;
        if p == self.root {
            return Err(LibraryError::Refused(refused));
        }
        Ok(p)
    }

    /// Its folders and sounds, each folder before what is in it.
    pub fn list(&self) -> SoundLibrary {
        let mut entries = Vec::new();
        self.walk(&self.root, &mut entries);
        SoundLibrary { root: self.root.display().to_string(), entries }
    }

    fn walk(&self, dir: &Path, out: &mut Vec<SoundEntry>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name().to_ascii_lowercase());
        for e in items {
            let p = e.path();
            let path = p.strip_prefix(&self.root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                out.push(SoundEntry { path, name, dir: true, size: 0 });
                self.walk(&p, out);
            } else {
                let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if AUDIO_EXT.contains(&ext.as_str()) {
                    out.push(SoundEntry { path, name, dir: false, size: e.metadata().map_or(0, |m| m.len()) });
                }
            }
        }
    }

    pub fn make_folder(&self, path: &str) -> Result<(), LibraryError> {
        Ok(std::fs::create_dir_all(self.at(path)?)?)
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, LibraryError> {
        Ok(std::fs::read(self.at(path)?)?)
    }

    /// Copies files from disk into the folder `dir`; those that `check` refuses are left out, with why.
    pub fn import(&self, dir: &str, paths: &[String], check: Check) -> Result<Imported, LibraryError> {
        let dir = self.at(dir)?;
        std::fs::create_dir_all(&dir)?;
        let mut done = Imported::default();
        for src in paths.iter().map(Path::new) {
            let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            let bytes = std::fs::read(src).map_err(|e| LibraryError::File(format!("{name}: {e}")));
            match bytes.and_then(|b| add(&dir, &name, &b, check)) {
                Ok(_) => done.added += 1,
                Err(e) => done.refused.push(e.to_string()),
            }
        }
        Ok(done)
    }

    /// Puts a sound called `name` into the folder `dir`. Returns where it is.
    pub fn add(&self, dir: &str, name: &str, bytes: &[u8], check: Check) -> Result<PathBuf, LibraryError> {
        let name = plain(name);
        let dir = self.at(dir)?;
        std::fs::create_dir_all(&dir)?;
        let name = name.trim().trim_matches('.');
        add(&dir, if name.is_empty() { "sound.mp3" } else { name }, bytes, check)
    }

    pub fn delete(&self, path: &str) -> Result<(), LibraryError> {
        let p = self.inside(path, "cannot delete the library itself")?;
        let _one = one_at_a_time();
        Ok(if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }?)
    }

    /// Moves a sound or folder into another folder ("" = the top), under a free name.
    pub fn move_into(&self, path: &str, to_dir: &str) -> Result<(), LibraryError> {
        let (from, dir) = (self.at(path)?, self.at(to_dir)?);
        if dir.starts_with(&from) {
            return Err(LibraryError::Refused("cannot move a folder into itself"));
        }
        let name = from.file_name().ok_or(BAD_PATH)?.to_string_lossy().into_owned();
        std::fs::create_dir_all(&dir)?;
        let _one = one_at_a_time();
        Ok(std::fs::rename(&from, free_name(&dir, &name))?)
    }

    pub fn rename(&self, path: &str, name: &str) -> Result<(), LibraryError> {
        let from = self.inside(path, "bad path")?;
        let name = plain(name);
        if name.trim().trim_matches('.').is_empty() {
            return Err(LibraryError::Refused("empty name"));
        }
        let to = from.parent().ok_or(BAD_PATH)?.join(name.trim());
        let _one = one_at_a_time();
        if to.exists() {
            return Err(LibraryError::Refused("that name is taken"));
        }
        Ok(std::fs::rename(&from, &to)?)
    }
}

/// `name` in `dir`, numbered when it is taken.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (name, String::new()),
    };
    let mut i = 2u64;
    loop {
        let p = dir.join(format!("{stem} ({i}){ext}"));
        if !p.exists() {
            return p;
        }
        i += 1;
    }
}

fn add(dir: &Path, name: &str, bytes: &[u8], check: Check) -> Result<PathBuf, LibraryError> {
    check(bytes).map_err(|e| LibraryError::Sound(format!("{name}: {e}")))?;
    let _one = one_at_a_time();
    let out = free_name(dir, name);
    let fail = |e: std::io::Error| LibraryError::File(format!("{}: {e}", out.display()));
    // Never over a file that came there meanwhile.
    let mut f = std::fs::File::options().write(true).create_new(true).open(&out).map_err(fail)?;
    if let Err(e) = f.write_all(bytes) {
        drop(f);
        // Half a sound is none.
        let _ = std::fs::remove_file(&out);
        return Err(fail(e));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// `parent/lib` with a file beside it that no command may reach.
    fn library(test: &str) -> (Temp, Library) {
        let t = Temp(std::env::temp_dir().join(format!("dl-audio-library-{test}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&t.0);
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::write(t.0.join("beside.mp3"), b"beside").unwrap();
        let l = Library::open(t.0.join("lib")).unwrap();
        (t, l)
    }

    /// Bytes that start with `x` are no sound.
    fn check(b: &[u8]) -> Result<(), String> {
        if b.starts_with(b"x") {
            Err("not a sound".into())
        } else {
            Ok(())
        }
    }

    fn add(l: &Library, dir: &str, name: &str, bytes: &[u8]) -> Result<String, LibraryError> {
        let p = l.add(dir, name, bytes, &check)?;
        Ok(p.strip_prefix(&l.root).unwrap().to_string_lossy().replace('\\', "/"))
    }

    /// Every sound with its bytes, and every folder.
    fn all(l: &Library) -> Vec<(String, String)> {
        let entries = l.list().entries.into_iter();
        entries.map(|e| (e.path.clone(), if e.dir { "/".into() } else { String::from_utf8(l.read(&e.path).unwrap()).unwrap() })).collect()
    }

    fn is(l: &Library, want: &[(&str, &str)]) {
        assert_eq!(all(l), want.iter().map(|(p, b)| (p.to_string(), b.to_string())).collect::<Vec<_>>());
    }

    fn refused<T: fmt::Debug>(r: Result<T, LibraryError>) -> String {
        match r.unwrap_err() {
            LibraryError::Refused(t) => t.into(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_sound_never_goes_over_another() {
        let (_t, l) = library("names");
        assert_eq!(add(&l, "", "a.mp3", b"1").unwrap(), "a.mp3");
        assert_eq!(add(&l, "", "a.mp3", b"2").unwrap(), "a (2).mp3");
        assert_eq!(add(&l, "Sub", "a.mp3", b"3").unwrap(), "Sub/a.mp3");
        l.move_into("a.mp3", "Sub").unwrap();
        is(&l, &[("a (2).mp3", "2"), ("Sub", "/"), ("Sub/a (2).mp3", "1"), ("Sub/a.mp3", "3")]);
        assert_eq!(refused(l.rename("Sub/a.mp3", "a (2).mp3")), "that name is taken");
        l.rename("Sub/a.mp3", " b?.mp3 ").unwrap();
        l.move_into("Sub/b.mp3", "").unwrap();
        is(&l, &[("a (2).mp3", "2"), ("b.mp3", "3"), ("Sub", "/"), ("Sub/a (2).mp3", "1")]);
    }

    #[test]
    fn sounds_added_at_once_all_stay() {
        let (_t, l) = library("at-once");
        std::thread::scope(|s| {
            for n in 0..8 {
                let l = &l;
                s.spawn(move || add(l, "", "a.mp3", n.to_string().as_bytes()).unwrap());
            }
        });
        let mut kept: Vec<String> = all(&l).into_iter().map(|(_, b)| b).collect();
        kept.sort();
        assert_eq!(kept, (0..8).map(|n| n.to_string()).collect::<Vec<_>>());
        // And moved into one folder at once.
        for n in 0..8 {
            add(&l, &format!("d{n}"), "same.mp3", b"s").unwrap();
        }
        std::thread::scope(|s| {
            for n in 0..8 {
                let l = &l;
                s.spawn(move || l.move_into(&format!("d{n}/same.mp3"), "all").unwrap());
            }
        });
        assert_eq!(all(&l).iter().filter(|(p, b)| p.starts_with("all/") && b == "s").count(), 8);
    }

    #[test]
    fn nothing_outside_the_library_is_reached() {
        let (t, l) = library("outside");
        add(&l, "", "a.mp3", b"1").unwrap();
        for bad in ["../beside.mp3", "a/../../beside.mp3", "..\\beside.mp3", "C:\\x", ".", "...", ".. /beside.mp3", "a/ ."] {
            assert_eq!(refused(l.delete(bad)), "bad path", "{bad}");
            assert_eq!(refused(l.read(bad)), "bad path", "{bad}");
            assert_eq!(refused(l.rename(bad, "x.mp3")), "bad path", "{bad}");
            assert_eq!(refused(l.move_into(bad, "")), "bad path", "{bad}");
            assert_eq!(refused(l.move_into("a.mp3", bad)), "bad path", "{bad}");
            assert_eq!(refused(l.make_folder(bad)), "bad path", "{bad}");
            assert_eq!(refused(add(&l, bad, "x.mp3", b"1")), "bad path", "{bad}");
        }
        assert_eq!(add(&l, "", "../../beside.mp3", b"2").unwrap(), "beside.mp3");
        assert_eq!(std::fs::read(t.0.join("beside.mp3")).unwrap(), b"beside");
        is(&l, &[("a.mp3", "1"), ("beside.mp3", "2")]);
    }

    #[test]
    fn the_library_itself_stays() {
        let (_t, l) = library("itself");
        add(&l, "Sub/Deep", "a.mp3", b"1").unwrap();
        for top in ["", "/", "\\"] {
            assert_eq!(refused(l.delete(top)), "cannot delete the library itself");
            assert_eq!(refused(l.rename(top, "x")), "bad path");
            assert_eq!(refused(l.move_into(top, "Sub")), "cannot move a folder into itself");
        }
        assert_eq!(refused(l.move_into("Sub", "Sub/Deep")), "cannot move a folder into itself");
        assert_eq!(refused(l.rename("Sub", " .. ")), "empty name");
        is(&l, &[("Sub", "/"), ("Sub/Deep", "/"), ("Sub/Deep/a.mp3", "1")]);
        l.delete("Sub/Deep/a.mp3").unwrap();
        is(&l, &[("Sub", "/"), ("Sub/Deep", "/")]);
        l.delete("Sub").unwrap();
        is(&l, &[]);
    }

    #[test]
    fn what_is_no_sound_is_left_out() {
        let (t, l) = library("import");
        std::fs::write(t.0.join("text.mp3"), b"x text").unwrap();
        let paths = ["beside.mp3", "text.mp3", "gone.mp3"].map(|n| t.0.join(n).display().to_string());
        let r = l.import("In", &paths, &check).unwrap();
        assert_eq!((r.added, r.refused.len(), r.refused[0].as_str()), (1, 2, "text.mp3: not a sound"));
        assert!(r.refused[1].starts_with("gone.mp3: "), "{:?}", r.refused);
        assert_eq!(add(&l, "", "drop.mp3", b"x").unwrap_err().to_string(), "drop.mp3: not a sound");
        assert_eq!(add(&l, "", " .. ", b"1").unwrap(), "sound.mp3");
        is(&l, &[("In", "/"), ("In/beside.mp3", "beside"), ("sound.mp3", "1")]);
        assert_eq!(std::fs::read(t.0.join("beside.mp3")).unwrap(), b"beside", "a copy, not a move");
    }
}
