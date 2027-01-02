//! Names and files in addons.

use std::io::Read;
use std::path::{Path, PathBuf};

use s2_vpk::VpkArchive;

/// Whether the game loads a file of this name from addons.
pub fn is_pak_name(n: &str) -> bool {
    dl_game::addons::parse_slot(n).is_some()
}

pub(crate) fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Everything in `dir`, by name.
pub(crate) fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

/// The files of pak `num` in `dir`: `pakNN_dir.vpk` and any `pakNN_000.vpk` parts.
pub(crate) fn pak_files(dir: &Path, num: &str) -> Vec<PathBuf> {
    let start = format!("pak{num}_");
    let is_its = |p: &PathBuf| {
        let name = name_of(p).to_ascii_lowercase();
        name.starts_with(&start) && name.ends_with(".vpk")
    };
    files_in(dir).into_iter().filter(is_its).collect()
}

/// The backups of `pak`, oldest first.
pub fn backups_of(pak: &Path) -> Vec<PathBuf> {
    list_backups(pak).unwrap_or_default()
}

/// [`backups_of`], when the folder can be read.
pub fn list_backups(pak: &Path) -> std::io::Result<Vec<PathBuf>> {
    let start = format!("{}.bak", name_of(pak)).to_ascii_lowercase();
    let number = |n: &str| match n.to_ascii_lowercase().strip_prefix(&start)? {
        "" => Some(1),
        x => x.parse::<u32>().ok().filter(|i| *i > 1),
    };
    let mut found: Vec<(u32, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(pak.parent().unwrap_or(Path::new(".")))? {
        let e = e?;
        found.extend(number(&e.file_name().to_string_lossy()).map(|n| (n, e.path())));
    }
    found.sort();
    Ok(found.into_iter().map(|(_, p)| p).collect())
}

/// A file by its folder and name, however its path is written.
pub fn place(p: &Path) -> String {
    let dir = p.parent().and_then(|d| d.canonicalize().ok());
    dir.map_or_else(|| p.to_path_buf(), |d| d.join(name_of(p))).to_string_lossy().to_lowercase()
}

/// Whether both are the same file by folder and name; it need not be there.
pub fn same_place(a: &Path, b: &Path) -> bool {
    place(a) == place(b)
}

/// The paths as they are told, one after another.
pub fn listing(files: &[PathBuf]) -> Option<String> {
    (!files.is_empty()).then(|| files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "))
}

/// What is in an archive, whatever its name and the order of its files: every path, size and checksum.
pub fn content_of(v: &VpkArchive) -> String {
    let mut sum = 0u64;
    for e in v.entries() {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in e.path().bytes().map(|b| b.to_ascii_lowercase()).chain(e.size().to_le_bytes()).chain(e.crc().to_le_bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        sum = sum.wrapping_add(h);
    }
    format!("{}-{sum:016x}", v.entries().len())
}

/// Whether the file at `pak` ends before the data that its list `v` names in it, as a download that broke off does.
pub fn cut_off(v: &VpkArchive, pak: &Path) -> bool {
    let own = v.entries().iter().filter(|e| e.archive_index() == s2_vpk::EMBEDDED_ARCHIVE && e.length() > 0);
    let Some(end) = own.map(|e| u64::from(e.offset()) + u64::from(e.length())).max() else { return false };
    let mut head = [0; 12];
    let Ok(Ok(len)) = std::fs::File::open(pak).map(|mut f| f.read_exact(&mut head).and_then(|()| f.metadata()).map(|m| m.len())) else { return false };
    let [_, version, list] = [0, 4, 8].map(|at| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]));
    // Before its list, the second version has four more numbers.
    let start = if version == 1 { 12 } else { 28 };
    len < start + u64::from(list) + end
}

/// How many files in the archive itself are not what their checksum says. All of them are read.
pub(crate) fn changed(v: &VpkArchive) -> usize {
    // Some programs write no checksums.
    let own = v.entries().iter().filter(|e| e.archive_index() == s2_vpk::EMBEDDED_ARCHIVE && e.crc() != 0);
    own.map(|e| v.read_verified(e)).filter(Result::is_err).count()
}

/// The numbered parts of an archive go by its name, which a backup has not.
pub fn in_one_file(v: &VpkArchive) -> bool {
    v.entries().iter().all(|e| e.archive_index() == s2_vpk::EMBEDDED_ARCHIVE)
}
