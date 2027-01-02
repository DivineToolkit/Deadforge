//! The mods in the game's addons folder: which there are, which files each is made of, and moving them so that
//! none is torn and no file is written over.

mod add;
mod error;
mod files;
mod looks;
pub mod moves;
mod remove;
mod slots;
mod switch;
mod torn;

use std::path::{Path, PathBuf};

use serde::Serialize;

pub use add::{Incoming, Put};
pub use error::AddonsError;
pub use files::{backups_of, content_of, in_one_file, is_pak_name, list_backups, listing, place, same_place};
pub use looks::Looks;
pub use remove::Removal;
pub use slots::{every_pak_name, first_free, mounted, reads_addons};
pub use switch::{told_back, Switched};
pub use torn::{missing_parts, with_parts_of, Torn};

/// Turned-off mods wait here, inside addons: the game only loads `pakNN_dir.vpk` files that sit in addons itself.
pub const DISABLED: &str = "_disabled";

/// What the program that uses this knows of the mods.
pub trait Notes {
    /// The backups that may hold the mod under a pack at `pak`.
    fn under(&self, pak: &Path) -> Vec<PathBuf>;

    /// When the file at `pak` is a pack of that program: the backups near it that are not.
    fn over(&self, _pak: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Whether something is kept for a mod at `pak`, where there need be none now.
    fn keeps(&self, _pak: &Path) -> bool {
        false
    }

    /// Moves a file of a mod to the Recycle Bin.
    fn to_bin(&self, file: &Path) -> std::io::Result<()> {
        moves::recycle(file)
    }

    /// Called before each file is moved and after the last one.
    fn step(&self) {}
}

/// The addons folder of a game.
pub struct Addons<'a> {
    dir: PathBuf,
    notes: &'a dyn Notes,
}

impl<'a> Addons<'a> {
    pub fn new(dir: impl Into<PathBuf>, notes: &'a dyn Notes) -> Addons<'a> {
        Addons { dir: dir.into(), notes }
    }

    fn folders(&self) -> [PathBuf; 2] {
        [self.dir.clone(), self.dir.join(DISABLED)]
    }

    /// The mods there, newest first. Without `torn`, none is told as torn: while one is moved, its files are in two places anyway.
    pub fn scan(&self, torn: bool) -> Vec<LibraryPak> {
        let mut paks: Vec<_> = self.folders().iter().zip([true, false]).flat_map(|(d, on)| self.scan_one(d, on, torn)).collect();
        paks.sort_by_key(|p| std::cmp::Reverse(p.modified));
        paks
    }

    fn scan_one(&self, dir: &Path, enabled: bool, torn: bool) -> Vec<LibraryPak> {
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
        let one = |e: std::fs::DirEntry| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_pak_name(&name) {
                return None;
            }
            let m = e.metadata().ok()?;
            let since = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            let id = if enabled { name.clone() } else { format!("{DISABLED}/{name}") };
            let torn = torn.then(|| self.look(&e.path())).flatten();
            // A split mod is as large as its list and its parts together.
            let mut parts = files::pak_files(dir, &name[3..5]);
            // Parts in the other folder are this one's when no list of the same number is there.
            for other in self.folders().iter().filter(|d| *d != dir && !d.join(&name).exists()) {
                for part in files::pak_files(other, &name[3..5]) {
                    match parts.iter_mut().find(|p| files::name_of(p).eq_ignore_ascii_case(&files::name_of(&part))) {
                        // Only one of the two is its own.
                        Some(beside) if torn::only_away_fits(&e.path(), beside, &part) => *beside = part,
                        Some(_) => {}
                        None => parts.push(part),
                    }
                }
            }
            let bytes = parts.iter().map(|f| std::fs::metadata(f).map_or(0, |m| m.len())).sum();
            Some(LibraryPak { id, enabled, name, bytes, modified: since.map_or(0, |d| d.as_millis() as u64), torn })
        };
        files.filter_map(one).collect()
    }

    /// The file of the mod with this library id.
    pub fn mod_at(&self, id: &str) -> Result<PathBuf, AddonsError> {
        let file = self.dir.join(id);
        if id.contains("..") || id.contains(':') || !file.is_file() {
            return Err(AddonsError::NotFound(id.into()));
        }
        Ok(file)
    }

    /// Every file of the mod with this library id, to copy: its list and its numbered parts.
    pub fn files_of(&self, id: &str) -> Result<Vec<PathBuf>, AddonsError> {
        let pak = self.mod_at(id)?;
        let name = files::name_of(&pak);
        let slot = dl_game::addons::parse_slot(&name).ok_or_else(|| AddonsError::NotMounted(name.clone()))?;
        let refused = |why: String| AddonsError::Refused(format!("{name} was not zipped. {why}"));
        if let Some(t) = self.look(&pak) {
            return Err(refused(t.with_way_out()));
        }
        let theirs = self.parts_of_others(&pak, false).map_err(|e| refused(format!("{e}.")))?;
        let mut all = files::pak_files(pak.parent().unwrap_or(&self.dir), &format!("{slot:02}"));
        all.retain(|p| !theirs.contains(p));
        all.sort();
        Ok(all)
    }
}

/// A mod in the addons folder.
#[derive(Serialize)]
pub struct LibraryPak {
    /// Where it is in addons: `pak05_dir.vpk`, or `_disabled/pak05_dir.vpk` when turned off.
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub bytes: u64,
    /// Last written, ms since 1970.
    pub modified: u64,
    /// Its files do not lie together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torn: Option<Torn>,
}
