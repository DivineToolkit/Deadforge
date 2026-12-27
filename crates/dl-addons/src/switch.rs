//! Turning a mod on and off, by moving its files.

use std::path::{Path, PathBuf};

use crate::files::{listing, name_of, pak_files};
use crate::{is_pak_name, moves, torn, Addons, AddonsError, Notes, DISABLED};

/// Moves all `files`, each from its first path to its second, or none of them. `what` was to be done, for the error.
pub(crate) fn move_all(files: &[(PathBuf, PathBuf)], notes: &dyn Notes, what: impl FnOnce() -> String) -> Result<(), AddonsError> {
    for (n, (from, to)) in files.iter().enumerate() {
        notes.step();
        if let Err(why) = moves::move_new(from, to) {
            return Err(AddonsError::Move { what: what(), file: name_of(from), why, stay: move_back(&files[..n]) });
        }
    }
    notes.step();
    Ok(())
}

/// Takes the move of `files` back. Returns those that could not be moved back, where they are now.
fn move_back(files: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    files.iter().rev().filter(|(from, to)| moves::move_new(to, from).is_err()).map(|(_, to)| to.clone()).collect()
}

/// Where a mod is after its move was taken back, but for `stay`.
pub fn told_back(stay: &[PathBuf]) -> String {
    let Some(stay) = listing(stay) else { return "The mod is where it was".into() };
    format!("These files were moved already and could not be moved back: {stay}. Close the program that has them open, then look at the mod in the Library: it says what lies where")
}

/// A mod that was turned on or off.
pub struct Switched {
    /// Its new library id.
    pub id: String,
    pub was: PathBuf,
    pub now: PathBuf,
    files: Vec<(PathBuf, PathBuf)>,
}

impl Switched {
    /// Takes the switch back. Returns the files that could not be moved back, where they are now.
    pub fn undo(&self) -> Vec<PathBuf> {
        move_back(&self.files)
    }

    /// Which files went where.
    pub fn moved(&self) -> String {
        torn::moved(&self.files)
    }
}

impl Addons<'_> {
    /// Where the mod with this library id is before a switch that turns it on or off.
    pub fn before_switch(&self, id: &str, enable: bool) -> Result<PathBuf, AddonsError> {
        let name = id.rsplit('/').next().unwrap_or(id);
        if !is_pak_name(name) {
            return Err(AddonsError::NotAPak(name.into()));
        }
        let [on, off] = self.folders();
        let was = if enable { off } else { on }.join(name);
        // The page may show a mod that another program took away since.
        if !was.is_file() {
            return Err(AddonsError::NotFound(id.into()));
        }
        Ok(was)
    }

    /// Turns a mod off (its files go to `_disabled`) or on (back to its old number when that is free, else to the first free one).
    pub fn switch(&self, id: &str, enable: bool) -> Result<Switched, AddonsError> {
        let was = self.before_switch(id, enable)?;
        let (name, what) = (name_of(&was), if enable { "on" } else { "off" });
        let [on, off] = self.folders();
        let (from, to) = if enable { (off, on) } else { (on, off) };
        std::fs::create_dir_all(&to).map_err(|e| AddonsError::Folder(to.clone(), e))?;
        let refused = |why: String| AddonsError::Refused(format!("{name} was not turned {what}. {why}"));
        if let Some(t) = self.look(&was) {
            return Err(refused(t.with_way_out()));
        }
        let theirs = self.parts_of_others(&was, true).map_err(|e| refused(format!("{e}.")))?;
        // Also by a part alone: it may belong to a backup.
        let is_free = |n: &String| pak_files(&to, n).is_empty();
        let num = name[3..5].to_string();
        let every = (1..=99).map(|n| format!("{n:02}"));
        let new = std::iter::once(num.clone()).chain(every).find(is_free).ok_or(AddonsError::Full)?;
        let own = pak_files(&from, &num).into_iter().filter(|f| !theirs.contains(f));
        let files: Vec<_> = own.map(|f| (f.clone(), to.join(format!("pak{new}{}", &name_of(&f)[5..])))).collect();
        move_all(&files, self.notes, || format!("{name} was not turned {what}"))?;
        let name = format!("pak{new}_dir.vpk");
        let now = to.join(&name);
        Ok(Switched { id: if enable { name } else { format!("{DISABLED}/{name}") }, was, now, files })
    }

    /// Moves the parts of the mod at `pak` beside it, when all of them are certain. Returns what was done.
    pub fn put_together(&self, pak: &Path) -> Result<String, AddonsError> {
        let Some(t) = self.look(pak) else { return Ok(format!("The files of {} lie together.", torn::shown(pak))) };
        if !t.ready {
            return Err(AddonsError::Refused(t.text));
        }
        move_all(&t.moves, self.notes, || format!("The files of {} were not put together", torn::shown(pak)))?;
        Ok(format!("The mod is in one place again. {}", torn::moved(&t.moves)))
    }
}
