//! Writes a pack one file at a time: memory holds the largest file and the index, never the pack.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use s2_vpk::{Layers, VpkArchive, VpkEntry, VpkError, VpkWriter};

use crate::{Blob, Files, Scratch};

/// The game looks files up by lowercase path, so every pack is written with these.
pub fn game_path(path: &str) -> String {
    path.to_ascii_lowercase()
}

/// One file on its way into a pack.
#[derive(Debug)]
pub struct PackFile {
    /// As [`game_path`] gives it.
    pub path: String,
    pub bytes: Blob,
    /// An edit made it; else it is the mod's.
    pub edited: bool,
}

#[derive(Debug)]
pub enum PackError {
    Empty,
    Name,
    Write(VpkError),
    Open(VpkError),
    Check(VpkError),
    Missing { held: usize, of: usize },
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PackError::Empty => f.write_str("Nothing to pack. No new files or changes from the game defaults."),
            PackError::Name => f.write_str("bad file name"),
            PackError::Write(e) => e.fmt(f),
            PackError::Open(e) => write!(f, "packed file does not open: {e}"),
            PackError::Check(e) => write!(f, "packed file failed its check: {e}"),
            PackError::Missing { held, of } => write!(f, "packed file holds {held} of {of} files"),
        }
    }
}

impl std::error::Error for PackError {}

impl From<PackError> for String {
    fn from(e: PackError) -> String {
        e.to_string()
    }
}

/// The mod's own files that may go into a pack with `edits`, by [`game_path`].
fn own<'a>(layers: &'a Layers, edits: &Files, only_edits: bool) -> Vec<(String, VpkEntry<'a>)> {
    if only_edits || layers.opened_game() {
        return Vec::new();
    }
    // An edit set back to the game's file still takes out the mod's.
    layers.top().entries().iter().map(|e| (game_path(e.path()), e)).filter(|(p, _)| !edits.contains_key(p)).collect()
}

/// Whether [`mod_files`] fit in one pack even if none is left out. Reads no file.
pub fn mod_fits(layers: &Layers, edits: &Files, only_edits: bool) -> bool {
    let own = own(layers, edits, only_edits);
    fits(own.iter().map(|(p, e)| (p.as_str(), e.size())).chain(edits.iter().map(|(p, b)| (p.as_str(), b.len() as u64)))).is_ok()
}

/// How many bytes [`mod_files`] reads.
pub fn mod_size(layers: &Layers, edits: &Files, only_edits: bool) -> u64 {
    let own: u64 = own(layers, edits, only_edits).iter().map(|(_, e)| e.size()).sum();
    own + edits.values().map(|b| b.len() as u64).sum::<u64>()
}

enum Source<'a> {
    Mod(VpkEntry<'a>),
    Edit(&'a Blob),
}

/// The mod's files, unless `only_edits` or the game itself is open, then `edits`, whose keys are [`game_path`]s.
/// Files equal to the game's are left out, and those `skip` (game, its entry, bytes, edited) calls equal.
/// Each file is read when it is asked for, after `next` was told its number, how many there are, the bytes read before it
/// and its path.
pub fn mod_files<'a, E: From<VpkError> + 'a>(
    layers: &'a Layers,
    edits: &'a Files,
    only_edits: bool,
    skip: impl Fn(&VpkArchive, VpkEntry<'_>, &[u8], bool) -> bool + 'a,
    next: impl Fn(usize, usize, u64, &str) -> Result<(), E> + 'a,
) -> impl Iterator<Item = Result<PackFile, E>> + 'a {
    let (top, direct) = (layers.top(), layers.opened_game());
    let game = if direct { Some(top) } else { layers.base() };
    let stock = move |f: &PackFile| -> Result<bool, VpkError> {
        let Some((game, entry)) = game.and_then(|g| Some((g, g.get(&f.path)?))) else { return Ok(false) };
        let same = entry.size() == f.bytes.len() as u64 && entry.crc() == s2_vpk::crc32(&f.bytes) && game.read(entry)? == f.bytes;
        Ok(same || skip(game, entry, &f.bytes, f.edited))
    };
    let own = own(layers, edits, only_edits);
    let count = own.len() + edits.len();
    let all = own.into_iter().map(|(p, e)| (p, Source::Mod(e))).chain(edits.iter().map(|(p, b)| (p.clone(), Source::Edit(b))));
    let mut before = 0;
    let mut read = move |(i, (path, from)): (usize, (String, Source<'a>))| -> Result<Option<PackFile>, E> {
        next(i, count, before, &path)?;
        before += match &from {
            Source::Mod(e) => e.size(),
            Source::Edit(b) => b.len() as u64,
        };
        let f = match from {
            Source::Mod(e) => PackFile { path, bytes: top.read(e)?.into(), edited: false },
            Source::Edit(b) => PackFile { path, bytes: b.clone(), edited: true },
        };
        Ok((!stock(&f)?).then_some(f))
    };
    all.enumerate().filter_map(move |f| read(f).transpose())
}

/// The engine reads the size of a file as signed 32-bit, and where one starts as unsigned.
const MOST_IN_FILE: u64 = i32::MAX as u64;
const MOST_IN_PACK: u64 = u32::MAX as u64;

/// The name of a pack that is not at its place yet.
const UNFINISHED: &str = "pack_dir.vpk";

/// Refuses files (path, size) that one pack cannot hold, as writing them would.
pub fn fits<'a>(files: impl IntoIterator<Item = (&'a str, u64)>) -> Result<(), PackError> {
    let too_large = |what: &str, size, max| Err(PackError::Write(VpkError::TooLarge { what: what.to_owned(), size, max }));
    let mut all = 0u64;
    for (path, size) in files {
        if size > MOST_IN_FILE {
            return too_large(path, size, MOST_IN_FILE);
        }
        all += size;
    }
    if all > MOST_IN_PACK {
        return too_large("the VPK data", all, MOST_IN_PACK);
    }
    Ok(())
}

/// Writes `files` in a folder of its own beside `out`, reads them all back, and lets `place` move the checked pack to `out`.
/// Of two files with one path the later wins. An error, also one from `files`, leaves `out` as it was
/// and nothing beside it. Says how many files the pack holds.
pub fn write_pack<E: From<PackError>>(
    out: &Path,
    files: impl IntoIterator<Item = Result<(String, Blob), E>>,
    place: impl FnOnce(VpkArchive, &Path) -> Result<(), E>,
) -> Result<usize, E> {
    write_pack_watched(out, files, |_, _| Ok(()), place)
}

/// [`write_pack`] that tells `go_on` before each piece it reads back how many bytes it has read of all; an error from it
/// ends the pack.
pub fn write_pack_watched<E: From<PackError>>(
    out: &Path,
    files: impl IntoIterator<Item = Result<(String, Blob), E>>,
    mut go_on: impl FnMut(u64, u64) -> Result<(), E>,
    place: impl FnOnce(VpkArchive, &Path) -> Result<(), E>,
) -> Result<usize, E> {
    out.file_name().and_then(|n| n.to_str()).ok_or(PackError::Name)?;
    // The pack closes its files before the folder goes.
    let mut scratch: Option<Scratch> = None;
    let mut pack: Option<VpkWriter> = None;
    let mut paths = HashSet::new();
    for file in files {
        let (path, bytes) = file?;
        let path = game_path(&path);
        let w = match &mut pack {
            Some(w) => w,
            None => {
                let s = scratch.insert(Scratch::new(out.parent().unwrap_or(Path::new(""))).map_err(|e| PackError::Write(e.into()))?);
                pack.insert(VpkWriter::create(s.path().join(UNFINISHED)).map_err(PackError::Write)?)
            }
        };
        w.add(&path, &bytes).map_err(PackError::Write)?;
        paths.insert(path);
    }
    let (Some(scratch), Some(pack)) = (scratch, pack) else { return Err(PackError::Empty.into()) };
    let tmp = scratch.path().join(UNFINISHED);
    pack.finish().map_err(PackError::Write)?;
    let back = VpkArchive::open(&tmp).map_err(PackError::Open)?;
    if back.entries().len() != paths.len() {
        return Err(PackError::Missing { held: back.entries().len(), of: paths.len() }.into());
    }
    let all = back.entries().iter().map(|e| e.size()).sum();
    let mut before = 0;
    for e in back.entries() {
        verify(&back, e, &mut |at| go_on(before + at, all))?;
        before += e.size();
    }
    place(back, &tmp)?;
    Ok(paths.len())
}

/// How much of a file is read back at once.
const PIECE: u64 = 4 << 20;

/// Reads a file of `pack` and checks its checksum, telling `go_on` before each piece where it starts.
fn verify<E: From<PackError>>(pack: &VpkArchive, e: VpkEntry<'_>, go_on: &mut impl FnMut(u64) -> Result<(), E>) -> Result<(), E> {
    let mut sum = crc32fast::Hasher::new();
    for at in (0..e.size().max(1)).step_by(PIECE as usize) {
        go_on(at)?;
        sum.update(&pack.read_range(e, at, PIECE).map_err(PackError::Check)?);
    }
    let actual = sum.finalize();
    if actual != e.crc() {
        return Err(PackError::Check(VpkError::CrcMismatch { path: e.path().to_owned(), expected: e.crc(), actual }).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Dir {
        fn new(tag: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("dl_workspace_pack_{tag}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }

        fn vpk(&self, name: &str, files: &[(&str, &[u8])]) -> VpkArchive {
            let files: Vec<_> = files.iter().map(|(p, b)| ((*p).to_string(), b.to_vec())).collect();
            s2_vpk::write_vpk(self.0.join(name), &files).unwrap();
            VpkArchive::open(self.0.join(name)).unwrap()
        }

        fn names(&self) -> Vec<String> {
            let mut n: Vec<_> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            n.sort();
            n
        }
    }

    fn file(path: &str, bytes: &'static [u8]) -> Result<(String, Blob), String> {
        Ok((path.to_string(), Blob::from_static(bytes)))
    }

    fn move_to(out: &Path) -> impl FnOnce(VpkArchive, &Path) -> Result<(), String> + '_ {
        move |pack, tmp| {
            drop(pack);
            std::fs::rename(tmp, out).map_err(|e| e.to_string())
        }
    }

    fn listed(l: &Layers, edits: &Files, only: bool) -> Vec<(String, Vec<u8>, bool)> {
        let files = mod_files(l, edits, only, |_, _, b, _| b == b"as good as stock", |_, _, _, _| Ok::<_, VpkError>(()));
        files.map(|f| f.map(|f| (f.path, f.bytes.to_vec(), f.edited)).unwrap()).collect()
    }

    fn layers(d: &Dir) -> Layers {
        let game = d.vpk("game_dir.vpk", &[("a.txt", b"game a"), ("b.txt", b"game b"), ("c.txt", b"game c"), ("d.txt", b"game d")]);
        let top = d.vpk("mod_dir.vpk", &[("a.txt", b"mod a"), ("b.txt", b"game b"), ("c.txt", b"as good as stock"), ("e.txt", b"as good as stock")]);
        Layers::new(top, Some(game))
    }

    #[test]
    fn the_mod_goes_first_without_what_the_game_has() {
        let d = Dir::new("list");
        let l = layers(&d);
        let own = |p: &str, b: &[u8]| (p.to_string(), b.to_vec(), false);
        let edit = |p: &str, b: &[u8]| (p.to_string(), b.to_vec(), true);
        assert_eq!(listed(&l, &Files::new(), false), [own("a.txt", b"mod a"), own("e.txt", b"as good as stock")]);
        let edits: Files = [("a.txt", &b"game a"[..]), ("d.txt", b"new d")].map(|(p, b)| (p.to_string(), Blob::from_static(b))).into();
        // The edit of `a` is the game's file again: neither it nor the mod's goes in.
        assert_eq!(listed(&l, &edits, false), [own("e.txt", b"as good as stock"), edit("d.txt", b"new d")]);
        assert_eq!(listed(&l, &edits, true), [edit("d.txt", b"new d")]);
    }

    #[test]
    fn every_file_is_told_before_it_is_read_and_can_be_the_last() {
        let d = Dir::new("told");
        let l = layers(&d);
        let edits: Files = [("d.txt".to_string(), Blob::from_static(b"new d"))].into();
        let told = std::cell::RefCell::new(Vec::new());
        let next = |i: usize, of: usize, read: u64, p: &str| {
            told.borrow_mut().push((i, of, read, p.to_string()));
            if i == 3 {
                Err(VpkError::Truncated)
            } else {
                Ok(())
            }
        };
        let files: Vec<_> = mod_files(&l, &edits, false, |_, _, _, _| false, next).collect();
        // `b` is the game's: told, but not packed.
        assert!(matches!(&files[..], [Ok(a), Ok(c), Err(VpkError::Truncated), Ok(_)] if a.path == "a.txt" && c.path == "c.txt"));
        assert_eq!(
            told.into_inner(),
            [(0, 5, 0, "a.txt"), (1, 5, 5, "b.txt"), (2, 5, 11, "c.txt"), (3, 5, 27, "e.txt"), (4, 5, 27, "d.txt")].map(|(i, n, read, p)| (
                i,
                n,
                read,
                p.to_string()
            ))
        );
        assert_eq!(mod_size(&l, &edits, false), 5 + 6 + 16 + 16 + 5);
        assert!(mod_fits(&l, &edits, false));
    }

    #[test]
    fn a_file_is_let_go_before_the_next_is_read() {
        let d = Dir::new("lazy");
        let out = d.0.join("pak01_dir.vpk");
        let last = Cell::new(None::<Blob>);
        let files = (0..20u8).map(|i| {
            assert!(last.take().is_none_or(|b| b.is_unique()), "file {i} is asked for while an earlier one is held");
            let b = Blob::from(vec![i; 100]);
            last.set(Some(b.clone()));
            Ok::<_, String>((format!("f{i}.txt"), b))
        });
        assert_eq!(write_pack(&out, files, move_to(&out)), Ok(20));
    }

    #[test]
    fn the_later_of_two_files_with_one_path_wins() {
        let d = Dir::new("twice");
        let out = d.0.join("pak01_dir.vpk");
        assert_eq!(write_pack(&out, [file("Models/X.txt", b"1"), file("models/x.txt", b"2")], move_to(&out)), Ok(1));
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.read(v.get("models/x.txt").unwrap()).unwrap(), b"2");
        assert_eq!(d.names(), ["pak01_dir.vpk"]);
    }

    #[test]
    fn a_pack_that_would_be_too_large_is_told_by_its_sizes() {
        let said = |files: &[(&str, u64)]| fits(files.iter().copied()).map_err(|e| e.to_string());
        let g = 1 << 30;
        assert_eq!(said(&[("a", 2 * g - 1), ("b", 2 * g - 1), ("c", 1)]), Ok(()));
        assert_eq!(said(&[("a", 2 * g)]).unwrap_err(), "a is 2147483648 bytes, the game reads at most 2147483647");
        assert_eq!(said(&[("a", g), ("b", g), ("c", g), ("d", g)]).unwrap_err(), "the VPK data is 4294967296 bytes, the game reads at most 4294967295");
    }

    #[test]
    fn what_a_kill_left_goes_with_the_next_pack() {
        let d = Dir::new("killed");
        let out = d.0.join("pak01_dir.vpk");
        let left = d.0.join("deadforge-7-0.writing");
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join("lock"), "").unwrap();
        std::fs::write(left.join(".tmpAbC123"), "half a pack").unwrap();
        assert_eq!(write_pack(&out, [file("a.txt", b"1")], move_to(&out)), Ok(1));
        assert_eq!(d.names(), ["pak01_dir.vpk"]);
    }

    #[test]
    fn a_pack_can_be_stopped_at_each_piece_that_is_read_back() {
        let d = Dir::new("back");
        let out = d.0.join("pak01_dir.vpk");
        std::fs::write(&out, b"old").unwrap();
        // Three pieces, one, and one for the empty file.
        let files = || [("a.bin", vec![7; 2 * PIECE as usize + 1]), ("b.txt", vec![1]), ("c.txt", vec![])].map(|(p, b)| Ok((p.to_string(), Blob::from(b))));
        let pack = |stop: usize| {
            let mut asked = Vec::new();
            let go_on = |done: u64, of: u64| {
                asked.push((done, of));
                if asked.len() > stop {
                    Err("stopped".to_string())
                } else {
                    Ok(())
                }
            };
            let made = write_pack_watched(&out, files(), go_on, move_to(&out));
            (made, asked)
        };
        for stop in 0..5 {
            let (made, asked) = pack(stop);
            assert_eq!((made, asked.len()), (Err("stopped".into()), stop + 1));
            assert_eq!((std::fs::read(&out).unwrap(), d.names()), (b"old".to_vec(), vec!["pak01_dir.vpk".to_string()]));
        }
        let all = 2 * PIECE + 2;
        assert_eq!(pack(5), (Ok(3), [0, PIECE, 2 * PIECE, all - 1, all].map(|done| (done, all)).to_vec()));
    }

    #[test]
    fn a_changed_byte_is_found_when_it_is_read_back() {
        let d = Dir::new("changed");
        let mut bytes = vec![0; PIECE as usize + 9];
        bytes[PIECE as usize..].copy_from_slice(b"last ones");
        drop(d.vpk("x_dir.vpk", &[("a.bin", &bytes[..])]));
        let at = d.0.join("x_dir.vpk");
        let check = || {
            let pack = VpkArchive::open(&at).unwrap();
            let made = verify(&pack, pack.get("a.bin").unwrap(), &mut |_| Ok::<_, PackError>(()));
            made.map_err(|e| e.to_string())
        };
        assert_eq!(check(), Ok(()));
        let mut file = std::fs::read(&at).unwrap();
        let n = file.windows(9).position(|w| w == b"last ones").unwrap();
        file[n] = b'L';
        std::fs::write(&at, file).unwrap();
        assert!(check().unwrap_err().starts_with("packed file failed its check: crc mismatch for a.bin"));
    }

    #[test]
    fn any_failure_leaves_the_old_file_alone() {
        let d = Dir::new("fail");
        let out = d.0.join("pak01_dir.vpk");
        std::fs::write(&out, b"old").unwrap();
        let fail = |files: Vec<Result<(String, Blob), String>>| write_pack(&out, files, |_, _| Err("no place".to_string())).unwrap_err();
        assert_eq!(fail(vec![]), PackError::Empty.to_string());
        assert_eq!(fail(vec![file("a.txt", b"1"), Err("stopped".into())]), "stopped");
        assert_eq!(fail(vec![file("a.txt", b"1")]), "no place");
        assert!(fail(vec![file("a.txt", b"1"), file("../b.txt", b"1")]).contains("../b.txt"));
        assert_eq!(std::fs::read(&out).unwrap(), b"old");
        assert_eq!(d.names(), ["pak01_dir.vpk"]);
    }
}
