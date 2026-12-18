//! A mod VPK stacked on top of the game's own VPK.
//!
//! Deadlock loads mods the same way: a file in the mod wins, anything the mod
//! does not carry falls back to the game's `pak01_dir.vpk`. [`Layers`] gives
//! the tools that one view, so a model-swap mod still shows (and can edit)
//! the game's voicelines, particles and so on.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::{FolderInfo, Result, VpkArchive, VpkEntry, VpkError};

/// Which archive a file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The opened (mod) VPK.
    Mod,
    /// Filled in from the game VPK underneath.
    Game,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Mod => "mod",
            Origin::Game => "game",
        }
    }
}

/// One folder level of the merged view.
#[derive(Debug)]
pub struct LayeredListing<'a> {
    pub folders: Vec<FolderInfo>,
    pub files: Vec<(Origin, &'a VpkEntry)>,
}

#[derive(Debug)]
pub struct Layers {
    top: VpkArchive,
    base: Option<VpkArchive>,
    /// Entries of `base` that `top` does not have (indexes into `base.entries()`).
    base_only: Vec<usize>,
}

impl Layers {
    /// `top` is what the user opened. `base` is the game VPK under it, if any.
    pub fn new(top: VpkArchive, base: Option<VpkArchive>) -> Self {
        let base_only = match &base {
            Some(b) => b
                .entries()
                .iter()
                .enumerate()
                .filter(|(_, e)| top.get(&e.path).is_none())
                .map(|(i, _)| i)
                .collect(),
            None => Vec::new(),
        };
        Self { top, base, base_only }
    }

    pub fn top(&self) -> &VpkArchive {
        &self.top
    }
    pub fn base(&self) -> Option<&VpkArchive> {
        self.base.as_ref()
    }
    pub fn has_base(&self) -> bool {
        self.base.is_some()
    }

    /// Opening the installed game directly starts an empty mod. An addon can
    /// itself be named pak01_dir.vpk, so the parent directory matters.
    pub fn opened_game(&self) -> bool {
        let path = self.top.dir_path();
        path.file_name().is_some_and(|s| s.eq_ignore_ascii_case("pak01_dir.vpk"))
            && path.parent().and_then(Path::file_name).is_some_and(|s| s.eq_ignore_ascii_case("citadel"))
    }

    /// The game supplies its own unchanged files. Only compare at the same
    /// virtual path: a copy under a new name can be a required mod dependency.
    pub fn mod_files(
        &self,
        edits: BTreeMap<String, Vec<u8>>,
        only_edits: bool,
    ) -> Result<(Vec<(String, Vec<u8>)>, usize)> {
        self.mod_files_with(edits, only_edits, |_, _, _, _| false)
    }

    /// The caller can check format-specific equivalence for same-path overrides.
    /// The last argument distinguishes a pending edit from a bundled file.
    pub fn mod_files_with(
        &self,
        edits: BTreeMap<String, Vec<u8>>,
        only_edits: bool,
        skip: impl Fn(&VpkArchive, &VpkEntry, &[u8], bool) -> bool,
    ) -> Result<(Vec<(String, Vec<u8>)>, usize)> {
        let direct = self.opened_game();
        let game = if direct { Some(&self.top) } else { self.base() };
        let is_default = |path: &str, data: &[u8], edited: bool| -> Result<bool> {
            let Some(game) = game else { return Ok(false) };
            let Some(entry) = game.get(path) else { return Ok(false) };
            if entry.size() == data.len() as u64 && entry.crc == crate::crc32(data) && game.read(entry)? == data {
                return Ok(true);
            }
            Ok(skip(game, entry, data, edited))
        };

        let mut files = Vec::new();
        if !only_edits && !direct {
            for entry in self.top.entries() {
                // A reset to stock must also suppress the old mod override.
                if edits.contains_key(&entry.path) {
                    continue;
                }
                let data = self.top.read(entry)?;
                if !is_default(&entry.path, &data, false)? {
                    files.push((entry.path.clone(), data));
                }
            }
        }
        let existing = files.len();
        for (path, data) in edits {
            if !is_default(&path, &data, true)? {
                files.push((path, data));
            }
        }
        let changed = files.len() - existing;
        Ok((files, changed))
    }

    /// Same layers with a different (or no) game VPK under the opened one.
    pub fn with_base(self, base: Option<VpkArchive>) -> Self {
        Self::new(self.top, base)
    }

    /// Number of distinct files in the merged view.
    pub fn total(&self) -> usize {
        self.top.entries().len() + self.base_only.len()
    }

    /// Files only the mod has / files filled in from the game.
    pub fn counts(&self) -> (usize, usize) {
        (self.top.entries().len(), self.base_only.len())
    }

    /// The winning copy of `path`: the mod's, else the game's.
    pub fn get(&self, path: &str) -> Option<(Origin, &VpkEntry)> {
        if let Some(e) = self.top.get(path) {
            return Some((Origin::Mod, e));
        }
        self.base.as_ref()?.get(path).map(|e| (Origin::Game, e))
    }

    pub fn contains(&self, path: &str) -> bool {
        self.get(path).is_some()
    }

    pub fn origin(&self, path: &str) -> Option<Origin> {
        self.get(path).map(|(o, _)| o)
    }

    /// Every file in the merged view: the mod's first, then the game-only ones.
    pub fn entries(&self) -> impl Iterator<Item = (Origin, &VpkEntry)> + '_ {
        let base = self.base.as_ref();
        self.top.entries().iter().map(|e| (Origin::Mod, e)).chain(
            self.base_only
                .iter()
                .filter_map(move |&i| base.map(|b| (Origin::Game, &b.entries()[i]))),
        )
    }

    /// Case-insensitive substring search over merged paths.
    pub fn search<'a>(&'a self, query: &str) -> impl Iterator<Item = (Origin, &'a VpkEntry)> + 'a {
        let q = query.to_lowercase();
        self.entries()
            .filter(move |(_, e)| q.is_empty() || e.path.to_lowercase().contains(&q))
    }

    /// One folder level of the merged view.
    pub fn read_dir(&self, dir: &str) -> LayeredListing<'_> {
        let top = self.top.read_dir(dir);
        let mut folders: BTreeMap<String, usize> = BTreeMap::new();
        for f in top.folders {
            *folders.entry(f.name).or_insert(0) += f.file_count;
        }
        let mut files: Vec<(Origin, &VpkEntry)> = top.files.into_iter().map(|e| (Origin::Mod, e)).collect();
        if let Some(base) = &self.base {
            let seen: HashSet<&str> = files.iter().map(|(_, e)| e.path.as_str()).collect();
            let BaseListing { folders: bf, files: bfiles } = self.base_level(base, dir);
            let extra: Vec<&VpkEntry> = bfiles.into_iter().filter(|e| !seen.contains(e.path.as_str())).collect();
            files.extend(extra.into_iter().map(|e| (Origin::Game, e)));
            for (name, n) in bf {
                // counts of base-only files below each folder
                *folders.entry(name).or_insert(0) += n;
            }
        }
        files.sort_by(|a, b| a.1.path.cmp(&b.1.path));
        LayeredListing {
            folders: folders.into_iter().map(|(name, file_count)| FolderInfo { name, file_count }).collect(),
            files,
        }
    }

    /// Game-only files at one level, and per-folder counts of game-only files below.
    fn base_level<'a>(&'a self, base: &'a VpkArchive, dir: &str) -> BaseListing<'a> {
        let dir = dir.trim_matches('/');
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut folders: BTreeMap<String, usize> = BTreeMap::new();
        let mut files = Vec::new();
        for &i in &self.base_only {
            let e = &base.entries()[i];
            let Some(rest) = e.path.strip_prefix(prefix.as_str()) else { continue };
            match rest.split_once('/') {
                Some((name, _)) => *folders.entry(name.to_string()).or_insert(0) += 1,
                None => files.push(e),
            }
        }
        BaseListing { folders, files }
    }

    /// Read the winning copy of `path`.
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        match self.get(path) {
            Some((Origin::Mod, e)) => self.top.read(e),
            Some((Origin::Game, e)) => self.base.as_ref().expect("game entry needs base").read(e),
            None => Err(VpkError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("not in archive: {path}"),
            ))),
        }
    }

    /// Write the winning copy of `path` under `out_dir`, keeping folders.
    pub fn extract(&self, path: &str, out_dir: impl AsRef<Path>) -> Result<PathBuf> {
        match self.get(path) {
            Some((Origin::Mod, e)) => self.top.extract(e, out_dir),
            Some((Origin::Game, e)) => self.base.as_ref().expect("game entry needs base").extract(e, out_dir),
            None => Err(VpkError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("not in archive: {path}"),
            ))),
        }
    }
}

struct BaseListing<'a> {
    folders: BTreeMap<String, usize>,
    files: Vec<&'a VpkEntry>,
}

/// Look for the game's `pak01_dir.vpk` near an opened VPK or in the usual Steam
/// folders. Returns `None` when `opened` is itself that file or nothing is found.
pub fn guess_game_vpk(opened: &Path) -> Option<PathBuf> {
    let same = |p: &Path| match (p.canonicalize(), opened.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => p == opened,
    };
    let mut candidates: Vec<PathBuf> = Vec::new();
    // A mod usually sits in <game>/citadel/addons or a mod-manager folder under it.
    for dir in opened.ancestors().skip(1) {
        candidates.push(dir.join("pak01_dir.vpk"));
        candidates.push(dir.join("game").join("citadel").join("pak01_dir.vpk"));
    }
    let steam_tail = ["steamapps", "common", "Deadlock", "game", "citadel", "pak01_dir.vpk"];
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(v) = std::env::var_os(var) {
            roots.push(PathBuf::from(v).join("Steam"));
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        roots.push(h.join(".steam").join("steam"));
        roots.push(h.join(".local").join("share").join("Steam"));
    }
    for drive in ["C", "D", "E", "F"] {
        roots.push(PathBuf::from(format!("{drive}:\\Steam")));
        roots.push(PathBuf::from(format!("{drive}:\\SteamLibrary")));
        roots.push(PathBuf::from(format!("{drive}:\\Program Files (x86)\\Steam")));
    }
    for r in roots {
        candidates.push(steam_tail.iter().fold(r, |p, s| p.join(s)));
    }
    candidates.into_iter().find(|p| p.is_file() && !same(p))
}
