//! Copies of what stood in the addons folder before a pack went over it, and the mod under an installed pack.
//! A copy is never written over: the first is `pakNN_dir.vpk.bak`, later ones `.bak2`, `.bak3`.

use std::io::Read;
use std::path::{Path, PathBuf};

use s2_vpk::{Layers, VpkArchive};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{held, is_pak_name, is_same_file, open_archive, stamp, AppState};

/// The opened file, once a pack of it with its edits went over it.
#[derive(Clone)]
pub struct Replaced {
    pub opened: PathBuf,
    /// The backup with the mod as it was: what the edits lie on.
    pub original: PathBuf,
}

/// The file the creator opened: also while the edits lie on its backup.
pub fn opened_path(state: &AppState, layers: &Layers) -> PathBuf {
    held(&state.replaced).as_ref().map_or_else(|| layers.top().dir_path().to_path_buf(), |r| r.opened.clone())
}

fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn named(pak: &Path, n: u32) -> PathBuf {
    pak.with_file_name(format!("{}.bak{}", file_name(pak), if n == 1 { String::new() } else { n.to_string() }))
}

/// The backups of `pak`, oldest first.
pub fn of(pak: &Path) -> Vec<PathBuf> {
    let start = format!("{}.bak", file_name(pak)).to_ascii_lowercase();
    let number = |n: &str| match n.to_ascii_lowercase().strip_prefix(&start)? {
        "" => Some(1),
        x => x.parse::<u32>().ok().filter(|i| *i > 1),
    };
    let dir = pak.parent().and_then(|d| std::fs::read_dir(d).ok());
    let mut found: Vec<(u32, PathBuf)> =
        dir.into_iter().flatten().flatten().filter_map(|e| Some((number(&e.file_name().to_string_lossy())?, e.path()))).collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Copies `from` to `to` through a file beside it, so a copy cut short never has the name.
fn copy_whole(from: &Path, to: &Path) -> std::io::Result<()> {
    let tmp = to.with_file_name(format!("{}.copying", file_name(to)));
    let r = std::fs::copy(from, &tmp).and_then(|_| std::fs::rename(&tmp, to));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// A copy of the file at `pak`: the one there is with the same bytes, or a new one.
pub fn keep(pak: &Path) -> Result<PathBuf, String> {
    let there = of(pak);
    if let Some(b) = there.iter().rev().find(|b| same_bytes(pak, b).unwrap_or(false)) {
        return Ok(b.clone());
    }
    // After the newest one, so the numbers stay in the order of age.
    let last = there.last().map_or(0, |p| file_name(p).rsplit(".bak").next().and_then(|n| n.parse().ok()).unwrap_or(1));
    let to = named(pak, last + 1);
    copy_whole(pak, &to).map_err(|e| format!("could not keep a copy of {}: {e}", file_name(pak)))?;
    Ok(to)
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

/// Beside the save of a mod: what was installed over it, so the next session finds the mod under the pack.
#[derive(Serialize, Deserialize)]
struct Installed {
    pack: String,
    original: String,
    backup: String,
}

const INSTALLED: &str = "installed.json";

pub fn note_installed(save_dir: &Path, pack: &Path, original: &VpkArchive, backup: &Path) -> Result<(), String> {
    let pack = content_of(&VpkArchive::open(pack).map_err(|e| e.to_string())?);
    let i = Installed { pack, original: content_of(original), backup: file_name(backup) };
    std::fs::create_dir_all(save_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_vec_pretty(&i).map_err(|e| e.to_string())?;
    std::fs::write(save_dir.join(INSTALLED), text).map_err(|e| e.to_string())
}

/// What a save made on the mod `saved` finds in the file that is open now.
pub enum Fits {
    Yes,
    /// The opened file is that mod with its changes packed over it; the mod itself is this backup.
    Under(PathBuf),
    No,
}

pub fn fits(save_dir: &Path, saved: &str, top: &VpkArchive, opened: &Path) -> Fits {
    let now = content_of(top);
    if now == saved {
        return Fits::Yes;
    }
    let read = || serde_json::from_slice::<Installed>(&std::fs::read(save_dir.join(INSTALLED)).ok()?).ok();
    let Some(i) = read().filter(|i| i.pack == now && i.original == saved) else { return Fits::No };
    let whole = |p: &PathBuf| {
        let v = VpkArchive::open(p).ok();
        // The numbered parts of an archive go by its name, which a backup has not.
        v.is_some_and(|v| content_of(&v) == saved && v.entries().iter().all(|e| e.archive_index() == s2_vpk::EMBEDDED_ARCHIVE))
    };
    let mut found = of(opened);
    found.sort_by_key(|p| file_name(p) != i.backup);
    found.into_iter().find(whole).map_or(Fits::No, Fits::Under)
}

/// The opened file holds the pack that was opened as `pack`, made by this app in an earlier session: it needs no copy.
pub fn known_pack(state: &AppState, layers: &Layers, pack: &VpkArchive, r: &Replaced) {
    let out = super::addons_dir(layers).map(|d| d.join(file_name(&r.opened))).filter(|p| is_same_file(p, &r.opened));
    let at = stamp(&r.opened);
    if let Some(out) = out.filter(|p| VpkArchive::open(p).is_ok_and(|v| content_of(&v) == content_of(pack))) {
        held(&state.packed).insert(out, super::Packed { stamp: at, mine: true, backup: Some(r.original.display().to_string()) });
    }
}

#[derive(Serialize)]
pub struct Backup {
    name: String,
    bytes: u64,
}

/// The backups of the pak at `pak`, for the page: the first is the oldest.
pub fn listed(pak: &Path) -> Vec<Backup> {
    of(pak).iter().map(|p| Backup { name: file_name(p), bytes: std::fs::metadata(p).map_or(0, |m| m.len()) }).collect()
}

#[derive(Serialize)]
pub struct Restored {
    /// Where the file that stood there is kept now.
    kept: Option<String>,
}

/// Puts a backup back in place of its pak. The pak that stood there is kept too, unless this app packed it.
#[tauri::command(async)]
pub fn backup_restore(pak: String, backup: String, state: State<AppState>) -> Result<Restored, String> {
    let layers = open_archive(&state)?;
    let dir = super::addons_dir(&layers).ok_or("the game's addons folder was not found")?;
    let out = dir.join(&pak);
    let from = of(&out).into_iter().find(|p| file_name(p) == backup).filter(|_| is_pak_name(&pak));
    let from = from.ok_or_else(|| format!("{backup}: there is no such backup of {pak}"))?;
    VpkArchive::open(&from).map_err(|e| format!("{backup}: {e}"))?;
    let ours = held(&state.packed).get(&out).is_some_and(|w| w.mine && w.stamp == stamp(&out));
    let kept = if out.exists() && !ours { Some(keep(&out)?.display().to_string()) } else { None };
    copy_whole(&from, &out).map_err(|e| format!("could not put {backup} back: {e}. Close Deadlock if it is running."))?;
    held(&state.packed).remove(&out);
    if is_same_file(&out, &opened_path(&state, &layers)) {
        super::read_opened_again(&state, &layers, &out)?;
    }
    Ok(Restored { kept })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_is_never_written_over_and_the_numbers_go_by_age() {
        let d = std::env::temp_dir().join(format!("df-backups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let pak = d.join("pak05_dir.vpk");
        let names = || of(&pak).iter().map(|p| file_name(p)).collect::<Vec<_>>();
        for (bytes, kept) in [("one", ".bak"), ("two", ".bak2"), ("one", ".bak"), ("two", ".bak2"), ("three", ".bak3")] {
            std::fs::write(&pak, bytes).unwrap();
            assert_eq!(file_name(&keep(&pak).unwrap()), format!("pak05_dir.vpk{kept}"));
        }
        assert_eq!(names(), ["pak05_dir.vpk.bak", "pak05_dir.vpk.bak2", "pak05_dir.vpk.bak3"]);
        // One deleted by the creator leaves a gap: a new one is still the newest. Other files are not backups.
        std::fs::remove_file(d.join("pak05_dir.vpk.bak2")).unwrap();
        for other in ["pak05_dir.vpk.bakery", "pak05_dir.vpk.bak1", "pak06_dir.vpk.bak", "pak05_dir.vpk.bak3.copying"] {
            std::fs::write(d.join(other), "x").unwrap();
        }
        for i in 4..=11 {
            std::fs::write(&pak, format!("pack {i}")).unwrap();
            keep(&pak).unwrap();
        }
        assert_eq!((names().len(), names().last().unwrap().as_str()), (10, "pak05_dir.vpk.bak11"));
        assert_eq!(std::fs::read(d.join("pak05_dir.vpk.bak")).unwrap(), b"one");
        // A copy that fails leaves nothing that looks like a backup.
        std::fs::remove_file(&pak).unwrap();
        assert!(keep(&pak).is_err());
        assert_eq!(names().len(), 10);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
