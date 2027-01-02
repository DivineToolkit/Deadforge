//! Taking a mod out of addons: only what is surely its own, and only to the Recycle Bin.

use std::path::{Path, PathBuf};

use crate::files::{backups_of, listing, name_of};
use crate::{is_pak_name, moves, torn, Addons, AddonsError, DISABLED};

/// What goes when a mod is removed. Nothing has moved yet.
#[derive(Debug)]
pub struct Removal {
    /// Its list, and then its parts.
    files: Vec<PathBuf>,
    /// What stays, and why.
    stay: Vec<String>,
}

fn refused(name: &str, why: &str) -> AddonsError {
    AddonsError::Refused(format!("{name} was not removed. {why}"))
}

impl Removal {
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Whether some of its files lie in the other folder.
    pub fn is_torn(&self) -> bool {
        self.files.iter().any(|f| f.parent() != self.files[0].parent())
    }
}

impl Addons<'_> {
    /// Looks what belongs to the mod with this library id. Fails when another mod may need some of it.
    pub fn removal(&self, id: &str) -> Result<Removal, AddonsError> {
        let name = id.strip_prefix(DISABLED).and_then(|n| n.strip_prefix('/')).unwrap_or(id);
        if !is_pak_name(name) {
            return Err(AddonsError::NotMounted(name.into()));
        }
        let pak = self.mod_at(id)?;
        let (here, away): (Vec<PathBuf>, Vec<PathBuf>) = self.notes.over(&pak).into_iter().partition(|b| backups_of(&pak).contains(b));
        if let Some(kept) = listing(&here) {
            let way_out = "Press \"Put back\" on that file first: it is under Backups in Test in game. Then you can remove the mod";
            return Err(refused(name, &format!("It is a pack of yours over another mod, which is kept as {kept}. {way_out}.")));
        }
        let (parts, mut stay) = self.parts_to_take(&pak).map_err(|e| refused(name, &format!("{e}.")))?;
        stay.extend(listing(&away).map(|l| format!("{l} (it may be the mod that was under this pack)")));
        Ok(Removal { files: std::iter::once(pak).chain(parts).collect(), stay })
    }

    /// Moves the files of `it` to the Recycle Bin, the list first, so no list is ever left without its parts.
    /// Returns what stayed, for the creator.
    pub fn remove(&self, it: Removal) -> Result<Option<String>, AddonsError> {
        let Removal { files, mut stay } = it;
        let name = name_of(&files[0]);
        let failed = |f: &Path, e: std::io::Error| format!("Deadforge could not move {} to the Recycle Bin: {e}.", torn::shown(f));
        // One that is open would stay behind.
        for f in &files {
            moves::can_go(f).map_err(|e| refused(&name, &format!("{} Close the program that has it open, then try again.", failed(f, e))))?;
        }
        for (n, f) in files.iter().enumerate() {
            self.notes.step();
            match self.notes.to_bin(f) {
                Ok(()) => {}
                Err(e) if n == 0 => return Err(refused(&name, &failed(f, e))),
                Err(e) => stay.push(format!("{} ({e})", torn::shown(f))),
            }
        }
        Ok((!stay.is_empty()).then(|| format!("{name} is in the Recycle Bin, but these files stayed where they are: {}.", stay.join(", "))))
    }
}
