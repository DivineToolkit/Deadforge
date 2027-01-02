//! Putting a mod into addons. It is copied, and nothing that is there is moved, written over or deleted.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use s2_vpk::VpkArchive;

use crate::files::{changed, files_in, in_one_file, is_cut, listing, name_of, same_mod};
use crate::slots::free_number;
use crate::switch::move_all;
use crate::torn::{lacking, parts_beside};
use crate::{is_pak_name, Addons, AddonsError, DISABLED};

/// How the names of the copies begin before they have their number: the game loads none of them.
const COPY: &str = ".adding-";
/// A copy nothing was written to for so long was left by a crash.
const LEFT: Duration = Duration::from_secs(3600);

/// A mod whose files are copied into addons, but that is not there for the game yet. Without [`Addons::put`] they are deleted.
pub struct Incoming {
    /// What the creator calls it.
    name: String,
    /// The copies, the list last, and how their names end.
    files: Vec<(PathBuf, String)>,
    /// How many of its files are not what their checksum says.
    changed: usize,
}

impl Drop for Incoming {
    fn drop(&mut self) {
        for (copy, _) in &self.files {
            let _ = std::fs::remove_file(copy);
        }
    }
}

/// A mod that was put into addons.
#[derive(Debug)]
pub struct Put {
    /// Its library id.
    pub id: String,
    /// How many of its files are not what their checksum says. The game does not look at those, so it may work all the same.
    pub changed: usize,
    /// Copies of this mod that are not whole, by library id.
    pub broken: Vec<String>,
}

fn refused(name: &str, why: &str) -> AddonsError {
    AddonsError::Refused(format!("{name} was not added. {why}"))
}

/// Why the file at `from` does not open.
fn no_vpk(from: &Path, e: &s2_vpk::VpkError) -> String {
    let mut start = Vec::new();
    match File::open(from).and_then(|f| f.take(4).read_to_end(&mut start)) {
        Ok(0) => "The file is empty.".into(),
        Ok(_) if start != s2_vpk::VPK_SIGNATURE.to_le_bytes() => "It is no VPK file, it only has the name of one.".into(),
        Ok(_) => format!("It is cut off or damaged, so it does not open ({e}). Download it again."),
        Err(_) => format!("It does not open: {e}."),
    }
}

/// Deletes the copies in `dir` that a crash left.
fn clean_up(dir: &Path) {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let ours = |name: &str| {
        let Some((ids, end)) = name.strip_prefix(COPY).and_then(|n| n.strip_suffix(".vpk")?.split_once('_')) else { return false };
        ids.split_once('-').is_some_and(|(a, b)| number(a) && number(b)) && (end == "dir" || (end.len() >= 3 && number(end)))
    };
    let old = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|d| d > LEFT));
    for p in files_in(dir).into_iter().filter(|p| ours(&name_of(p)) && old(p)) {
        let _ = std::fs::remove_file(p);
    }
}

/// Copies `from` to the new file `to`, down to the disk. False when `go_on` said to stop.
fn copy(from: &Path, to: &Path, go_on: &dyn Fn() -> bool) -> std::io::Result<bool> {
    let (mut from, mut to) = (File::open(from)?, File::create_new(to)?);
    let was = from.metadata()?;
    let (mut piece, mut size) = (vec![0; 1 << 20], 0);
    loop {
        if !go_on() {
            return Ok(false);
        }
        let n = from.read(&mut piece)?;
        if n == 0 {
            break;
        }
        to.write_all(&piece[..n])?;
        size += n as u64;
    }
    let now = from.metadata()?;
    if size != now.len() || was.modified().ok() != now.modified().ok() {
        return Err(std::io::Error::other("another program is still writing to it"));
    }
    to.sync_all()?;
    Ok(true)
}

impl Incoming {
    fn open(&self) -> Result<VpkArchive, AddonsError> {
        let list = self.files.last().map_or(Path::new(""), |(p, _)| p);
        VpkArchive::open(list).map_err(|e| refused(&self.name, &format!("Its copy does not open: {e}.")))
    }
}

impl Addons<'_> {
    /// The copies here of the mod `v` that are not whole. Fails, with the reason, when a whole one is here.
    fn copies_of(&self, v: &VpkArchive) -> Result<Vec<String>, String> {
        let [on, off] = self.folders();
        let mut broken = Vec::new();
        for (dir, before, state) in [(&on, String::new(), ""), (&off, format!("{DISABLED}/"), ", turned off")] {
            for p in files_in(dir).into_iter().filter(|p| is_pak_name(&name_of(p))) {
                let Some(there) = VpkArchive::open(&p).ok().filter(|w| same_mod(w, v)) else { continue };
                let here = format!("It is in your library already, as {}{state}.", name_of(&p));
                match self.look(&p) {
                    Some(t) if t.ready => return Err(format!("{here} {}", t.with_way_out())),
                    None if !is_cut(&there) && lacking(&there, &p).is_empty() => return Err(here),
                    _ => broken.push(format!("{before}{}", name_of(&p))),
                }
            }
        }
        Ok(broken)
    }

    /// Copies the mod at `from`, whatever its name, and its numbered parts into addons, under names the game does not load.
    /// `name`: what the creator calls it. `go_on` is asked between two pieces of a file.
    pub fn bring(&self, from: &Path, name: &str, go_on: &dyn Fn() -> bool) -> Result<Incoming, AddonsError> {
        static N: AtomicU32 = AtomicU32::new(0);
        let refused = |why: &str| refused(name, why);
        clean_up(&self.dir);
        let parts = {
            let v = VpkArchive::open(from).map_err(|e| refused(&no_vpk(from, &e)))?;
            if v.entries().is_empty() {
                return Err(refused("There is nothing in it."));
            }
            if !in_one_file(&v) && !name_of(from).to_ascii_lowercase().ends_with("_dir.vpk") {
                return Err(refused("It comes in several files, and they are only found when its name ends in _dir.vpk. Give it the name it had."));
            }
            let gone = lacking(&v, from);
            if !gone.is_empty() {
                return Err(refused(&format!("It comes in several files, and these are not beside it or damaged: {}.", gone.join(", "))));
            }
            if is_cut(&v) {
                return Err(refused("The end of the file is missing. Download it again."));
            }
            self.copies_of(&v).map_err(|e| refused(&e))?;
            parts_beside(&v, from)
        };
        let all = parts.into_iter().map(|(n, p)| (p, format!("_{n:03}.vpk"))).chain([(from.to_path_buf(), "_dir.vpk".to_string())]);
        let start = format!("{COPY}{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let mut new = Incoming { name: name.into(), files: Vec::new(), changed: 0 };
        for (p, end) in all {
            let to = self.dir.join(format!("{start}{end}"));
            new.files.push((to.clone(), end));
            match copy(&p, &to, go_on) {
                Ok(true) => {}
                Ok(false) => return Err(AddonsError::Stopped),
                Err(e) => return Err(refused(&format!("{} could not be copied: {e}.", name_of(&p)))),
            }
        }
        new.changed = changed(&new.open()?);
        Ok(new)
    }

    /// Gives the copies the first free number, the list last, so the game sees the whole mod or nothing of it.
    pub fn put(&self, new: Incoming) -> Result<Put, AddonsError> {
        let refused = |why: String| refused(&new.name, &why);
        // Another one may have come since.
        let broken = self.copies_of(&new.open()?).map_err(refused)?;
        let mut tries = 0..5;
        loop {
            let num = self.number_for_new().ok_or_else(|| refused("Every number from 01 to 99 is taken. Remove a mod first.".into()))?;
            let moves: Vec<_> = new.files.iter().map(|(copy, end)| (copy.clone(), self.dir.join(format!("pak{num}{end}")))).collect();
            match move_all(&moves, self.notes, String::new) {
                Ok(()) => return Ok(Put { id: format!("pak{num}_dir.vpk"), changed: new.changed, broken }),
                // Somebody took the number just now.
                Err(AddonsError::Move { why, stay, .. }) if why.kind() == ErrorKind::AlreadyExists && stay.is_empty() && tries.next().is_some() => {}
                Err(AddonsError::Move { why, stay, .. }) => {
                    let left = listing(&stay).map_or(String::new(), |l| format!(" These copies could not be deleted again: {l}."));
                    return Err(refused(format!("Its files could not get their names: {}.{left}", crate::moves::why(&why))));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The first number with nothing of any mod, also none that is renamed, a backup, or kept for it elsewhere. Else one without a pak.
    fn number_for_new(&self) -> Option<String> {
        let dirs = self.folders();
        let names: Vec<String> = dirs.iter().flat_map(|d| files_in(d)).map(|p| name_of(&p).to_ascii_lowercase()).collect();
        let dirs = [dirs[0].as_path(), dirs[1].as_path()];
        let used = |n: &str| {
            let list = format!("pak{n}_dir.vpk");
            names.iter().any(|f| f.contains(&list)) || dirs.iter().any(|d| self.notes.keeps(&d.join(&list)))
        };
        free_number(&dirs, None, used).or_else(|| free_number(&dirs, None, |_| false))
    }
}
