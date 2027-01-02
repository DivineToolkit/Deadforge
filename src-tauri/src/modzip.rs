//! A mod in a `.zip`, as the export makes it: its `.vpk` files are unpacked to the app's folder and opened there.
//! Each content of a zip gets a folder of its own, so a copy that is open is never written over.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use dl_workspace::Scratch;
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

/// The most a zip may unpack to, all files together: what the export can make.
const MOST: u64 = u32::MAX as u64;
/// The most of a zip's list of files that is read.
const MOST_LIST: u64 = 32 << 20;
/// Names of the unpacked copies and of the folder that holds them all.
const COPY: &str = "c-";
const IMPORTS: &str = "imports";
/// Held shared while a zip is unpacked, so no start-up removes anything then.
const LOCK: &str = "lock";

/// The copies this run has opened: a folder with an open file in it cannot be renamed, so no start-up removes it.
static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());

struct Entry {
    name: String,
    method: u16,
    flags: u16,
    crc: u32,
    packed: u32,
    size: u32,
    at: u32,
}

fn u16_at(z: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(z.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(z: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(z.get(at..at + 4)?.try_into().ok()?))
}

const DAMAGED: &str = "the zip is damaged or cut off";

fn read_at(z: &mut (impl Read + Seek), at: u64, n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0; n];
    z.seek(SeekFrom::Start(at)).and_then(|_| z.read_exact(&mut b)).map_err(|_| DAMAGED)?;
    Ok(b)
}

fn entries(z: &mut (impl Read + Seek)) -> Result<Vec<Entry>, String> {
    // The end record sits before a comment of at most 64 KB.
    let len = z.seek(SeekFrom::End(0)).map_err(|_| DAMAGED)?;
    let tail = read_at(z, len.saturating_sub(0x1_0000 + 22), len.min(0x1_0000 + 22) as usize)?;
    let end = (0..=tail.len().saturating_sub(22)).rev().find(|&i| u32_at(&tail, i) == Some(0x0605_4b50)).ok_or("this is not a zip file, or it is cut off")?;
    let count = u16_at(&tail, end + 10).ok_or(DAMAGED)?;
    let (size, start) = (u32_at(&tail, end + 12).ok_or(DAMAGED)?, u32_at(&tail, end + 16).ok_or(DAMAGED)?);
    if count == u16::MAX || u64::from(start) == MOST || u64::from(size) > MOST_LIST {
        return Err("this zip is too big to open here: unzip it and open the .vpk inside".into());
    }
    let list = read_at(z, start.into(), size as usize)?;
    let (mut out, mut at) = (Vec::new(), 0);
    for _ in 0..count {
        if u32_at(&list, at) != Some(0x0201_4b50) {
            return Err(DAMAGED.into());
        }
        let field = |o| u16_at(&list, at + o).ok_or(DAMAGED);
        let long = |o| u32_at(&list, at + o).ok_or(DAMAGED);
        let n = field(28)? as usize;
        let name = list.get(at + 46..at + 46 + n).ok_or(DAMAGED)?;
        out.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            method: field(10)?,
            flags: field(8)?,
            crc: long(16)?,
            packed: long(20)?,
            size: long(24)?,
            at: long(42)?,
        });
        at += 46 + n + field(30)? as usize + field(32)? as usize;
    }
    Ok(out)
}

/// Writes one file of the zip to `to`, a piece at a time, and checks its size and checksum.
fn unpack(z: &mut (impl Read + Seek), e: &Entry, to: &mut impl Write) -> Result<(), String> {
    if e.flags & 1 != 0 {
        return Err("the zip has a password: unzip it and open the .vpk inside".into());
    }
    if !matches!(e.method, 0 | 8) {
        return Err(format!("the zip is packed in a way Deadforge does not read (method {}): unzip it and open the .vpk inside", e.method));
    }
    let head = read_at(z, e.at.into(), 30)?;
    if u32_at(&head, 0) != Some(0x0403_4b50) {
        return Err(DAMAGED.into());
    }
    let skip = u16_at(&head, 26).ok_or(DAMAGED)? as u64 + u16_at(&head, 28).ok_or(DAMAGED)? as u64;
    z.seek(SeekFrom::Start(u64::from(e.at) + 30 + skip)).map_err(|_| DAMAGED)?;
    let mut packed = z.take(e.packed.into());
    let (mut input, mut output) = (vec![0; 1 << 16], vec![0; 1 << 17]);
    let (mut size, mut crc) = (0u64, crc32fast::Hasher::new());
    let mut put = |bytes: &[u8]| {
        size += bytes.len() as u64;
        crc.update(bytes);
        if size > u64::from(e.size) {
            return Err(DAMAGED.to_string());
        }
        to.write_all(bytes).map_err(|x| x.to_string())
    };
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let (mut from, mut till, mut ended) = (0, 0, e.method == 0);
    loop {
        if from == till {
            (from, till) = (0, packed.read(&mut input).map_err(|_| DAMAGED)?);
        }
        if e.method == 0 {
            if till == 0 {
                break;
            }
            put(&input[..till])?;
            from = till;
            continue;
        }
        let r = inflate(&mut state, &input[from..till], &mut output, MZFlush::None);
        from += r.bytes_consumed;
        put(&output[..r.bytes_written])?;
        match r.status {
            Ok(MZStatus::StreamEnd) => {
                ended = true;
                break;
            }
            Ok(_) if r.bytes_consumed + r.bytes_written > 0 => {}
            Err(MZError::Buf) if till > 0 && r.bytes_consumed + r.bytes_written > 0 => {}
            _ => break,
        }
    }
    if !ended || size != u64::from(e.size) || crc.finalize() != e.crc {
        return Err(DAMAGED.into());
    }
    Ok(())
}

/// The file name alone, so nothing is written outside the folder.
fn leaf(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The mod's archive among the zip's files: its index file first, then the numbered parts beside it.
fn the_mod(all: &[Entry]) -> Result<Vec<&Entry>, String> {
    let vpks: Vec<&Entry> = all.iter().filter(|e| leaf(&e.name).to_ascii_lowercase().ends_with(".vpk") && !e.name.starts_with("__MACOSX/")).collect();
    let dirs: Vec<&&Entry> = vpks.iter().filter(|e| e.name.to_ascii_lowercase().ends_with("_dir.vpk")).collect();
    let index = match (dirs.as_slice(), vpks.as_slice()) {
        ([one], _) => **one,
        ([], [one]) => *one,
        (_, []) => return Err("this zip holds no mod: there is no .vpk file in it".into()),
        _ => {
            let names: Vec<&str> = vpks.iter().map(|e| e.name.as_str()).take(6).collect();
            return Err(format!("this zip holds more than one mod ({}): unzip it and open the one you want", names.join(", ")));
        }
    };
    let name = leaf(&index.name);
    if name.contains(':') {
        return Err(DAMAGED.into());
    }
    let folder = &index.name[..index.name.len() - name.len()];
    let stem = name.to_ascii_lowercase().strip_suffix("_dir.vpk").map(str::to_string);
    let part = |other: &str| {
        let number = stem.as_ref().and_then(|s| other.to_ascii_lowercase().strip_prefix(&format!("{s}_"))?.strip_suffix(".vpk").map(str::to_string));
        number.is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut files = vec![index];
    files.extend(vpks.iter().copied().filter(|e| e.name.strip_prefix(folder).is_some_and(part)));
    let total: u64 = files.iter().map(|e| u64::from(e.size)).sum();
    if total > MOST {
        return Err("this zip unpacks to more than 4 GB, which is too big to open here".into());
    }
    Ok(files)
}

/// Where the copies of this zip's mod are unpacked, one folder for each content it had.
pub fn folder_of(zip: &Path) -> PathBuf {
    let full = zip.canonicalize().unwrap_or_else(|_| zip.to_path_buf());
    let stem: String = zip.file_stem().unwrap_or_default().to_string_lossy().chars().take(40).collect();
    let id = crc32fast::hash(full.to_string_lossy().to_lowercase().as_bytes());
    super::extra::data_for(zip).join(IMPORTS).join(format!("{stem}_{id:08x}"))
}

/// The path a copy's changes are saved under: the same for every content of its zip.
pub fn stable(path: &Path) -> PathBuf {
    let found = || {
        let (copy, name) = (path.parent()?, path.file_name()?);
        let key = copy.parent()?;
        let ours = copy.file_name()?.to_str()?.starts_with(COPY) && key.parent()?.file_name()? == IMPORTS;
        ours.then(|| key.join(name))
    };
    found().unwrap_or_else(|| path.to_path_buf())
}

/// Unpacks `files` into a new folder under `key`, checks that the mod opens, and only then gives it its name.
fn place(z: &mut File, files: &[&Entry], key: &Path) -> Result<PathBuf, String> {
    static N: AtomicU32 = AtomicU32::new(0);
    let what: String = files.iter().map(|e| format!("{}:{:08x}:{};", leaf(&e.name), e.crc, e.size)).collect();
    let id = format!("{COPY}{:08x}", crc32fast::hash(what.as_bytes()));
    let there = |dir: &Path| files.iter().all(|e| std::fs::metadata(dir.join(leaf(&e.name))).is_ok_and(|m| m.len() == u64::from(e.size)));
    // A folder of this name whose files are not these is left alone.
    let mut names = (0..).map(|n| key.join(if n == 0 { id.clone() } else { format!("{id}-{n}") }));
    let to = names.find(|d| !d.exists() || there(d)).ok_or(DAMAGED)?;
    if to.exists() {
        return Ok(to);
    }
    let new = key.join(format!(".new-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let done = (|| {
        let at = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        std::fs::create_dir_all(&new).map_err(|e| at(&new, e))?;
        for e in files {
            let p = new.join(leaf(&e.name));
            let mut f = std::io::BufWriter::new(File::create(&p).map_err(|x| at(&p, x))?);
            unpack(z, e, &mut f)?;
            f.into_inner().map_err(|x| at(&p, x.into_error()))?.sync_all().map_err(|x| at(&p, x))?;
        }
        s2_vpk::VpkArchive::open(new.join(leaf(&files[0].name)))
            .map_err(|e| format!("the .vpk in this zip does not open: it is damaged, or something else with that name ({e})"))?;
        std::fs::rename(&new, &to).map_err(|e| at(&to, e))
    })();
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&new);
    }
    done.map(|()| to)
}

/// The file to open for `path`: itself, or for a `.zip` the mod unpacked from it.
pub fn vpk_of(path: &str) -> Result<String, String> {
    let zip = Path::new(path);
    if !zip.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) {
        return Ok(path.to_string());
    }
    let mut z = File::open(zip).map_err(|e| format!("{path}: {e}"))?;
    let all = entries(&mut z)?;
    let files = the_mod(&all)?;
    let key = folder_of(zip);
    let at = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    std::fs::create_dir_all(&key).map_err(|e| at(&key, e))?;
    let lock = key.with_file_name(LOCK);
    let unpacking = lock_file(&lock).and_then(|f| f.lock_shared().map(|()| f)).map_err(|e| at(&lock, e))?;
    let copy = place(&mut z, &files, &key)?;
    let hold = copy.join("in-use");
    super::held(&HELD).push(lock_file(&hold).map_err(|e| at(&hold, e))?);
    drop(unpacking);
    Ok(copy.join(leaf(&files[0].name)).display().to_string())
}

fn lock_file(p: &Path) -> std::io::Result<File> {
    File::options().read(true).create(true).append(true).open(p)
}

/// A file or folder of its own: not a link, a junction or any other reparse point.
fn plain(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(m) & 0x400 != 0 {
        return false;
    }
    !m.file_type().is_symlink()
}

/// The plain files and folders in `dir`, with their names. Links are left out, so nothing follows one.
fn inside(dir: &Path) -> Vec<(PathBuf, String, bool)> {
    let entry = |e: std::fs::DirEntry| {
        let m = e.metadata().ok().filter(plain)?;
        Some((e.path(), e.file_name().into_string().ok()?, m.is_dir()))
    };
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(entry).collect()
}

fn hex8(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A zip's folder, as `folder_of` names it.
fn is_key(name: &str) -> bool {
    name.rsplit_once('_').is_some_and(|(_, id)| hex8(id))
}

/// A copy or an unfinished one, as `place` names them.
fn is_copy(name: &str) -> bool {
    if let Some(new) = name.strip_prefix(".new-") {
        return new.split_once('-').is_some_and(|(a, b)| number(a) && number(b));
    }
    name.strip_prefix(COPY).is_some_and(|c| {
        let (id, n) = c.split_once('-').map_or((c, None), |(id, n)| (id, Some(n)));
        hex8(id) && n.is_none_or(number)
    })
}

/// Removes plain files and folders only; a folder that holds a link stays, and so does the link.
fn remove(dir: &Path) {
    for (p, _, is_dir) in inside(dir) {
        if is_dir {
            remove(&p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Removes the copies no running Deadforge has open. The next opening of a zip unpacks it again.
fn clean(imports: &Path) {
    if !std::fs::symlink_metadata(imports).is_ok_and(|m| plain(&m) && m.is_dir()) {
        return;
    }
    // Somebody is unpacking: the next start cleans.
    let Ok(lock) = lock_file(&imports.join(LOCK)) else { return };
    if lock.try_lock().is_err() {
        return;
    }
    for (key, _, _) in inside(imports).into_iter().filter(|(_, name, is_dir)| *is_dir && is_key(name)) {
        for (p, name, is_dir) in inside(&key) {
            if !is_dir {
                // Unpacked straight into the zip's folder, before copies had their own.
                if name.to_ascii_lowercase().ends_with(".vpk") {
                    let _ = std::fs::remove_file(p);
                }
            } else if name.strip_prefix(".gone-").is_some_and(is_copy) {
                remove(&p);
            } else if is_copy(&name) {
                // The rename fails while a file inside is open.
                let gone = key.join(format!(".gone-{name}"));
                if std::fs::rename(&p, &gone).is_ok() {
                    remove(&gone);
                }
            }
        }
    }
}

/// Writes `files` (name, content) into the zip `out` as they are, a piece at a time: VPK data barely compresses.
/// Gives the size of the zip.
#[cfg(test)]
pub fn write<R: Read>(out: &Path, files: impl IntoIterator<Item = Result<(String, R), String>>) -> Result<u64, String> {
    write_watched(out, files, |_| Ok(()))
}

/// [`write`] that tells `go_on` before each piece how many bytes of the files it has read; an error from it ends the zip.
pub fn write_watched<R: Read, E: From<String>>(
    out: &Path,
    files: impl IntoIterator<Item = Result<(String, R), String>>,
    go_on: impl FnMut(u64) -> Result<(), E>,
) -> Result<u64, E> {
    let said = |e: std::io::Error| format!("{}: {e}", out.display());
    // What an earlier version left of this zip when it was cut off.
    let _ = std::fs::remove_file(out.with_file_name(format!("{}.writing", out.file_name().unwrap_or_default().to_string_lossy())));
    // An older zip of that name stays whole until the new one is, and two at once never write to one file.
    let scratch = Scratch::new(out.parent().unwrap_or(Path::new(""))).map_err(said)?;
    let tmp = scratch.path().join("new.zip");
    let mut z = std::io::BufWriter::new(File::create(&tmp).map_err(said)?);
    let size = store(&mut z, files, MOST, said, go_on)?;
    z.flush().map_err(said)?;
    drop(z);
    std::fs::rename(&tmp, out).map_err(said)?;
    Ok(size)
}

fn store<R: Read, E: From<String>>(
    z: &mut (impl Write + Seek),
    files: impl IntoIterator<Item = Result<(String, R), String>>,
    most: u64,
    said: impl Fn(std::io::Error) -> String,
    mut go_on: impl FnMut(u64) -> Result<(), E>,
) -> Result<u64, E> {
    let (mut list, mut count, mut at) = (Vec::new(), 0u16, 0u64);
    let mut piece = vec![0; 1 << 20];
    let mut read = 0;
    for file in files {
        let (name, mut from) = file?;
        let head = at;
        // Version 2.0, UTF-8 names, not compressed, 2026-01-01 00:00; checksum and sizes follow once they are known.
        let mut same = Vec::new();
        for v in [20u16, 0x0800, 0, 0, (2026 - 1980) << 9 | 1 << 5 | 1] {
            same.extend(v.to_le_bytes());
        }
        let long = u16::try_from(name.len()).map_err(|_| format!("{name}: the name is too long for a zip"))?.to_le_bytes();
        z.write_all(&[&0x0403_4b50u32.to_le_bytes()[..], &same, &[0; 12], &long, &[0; 2], name.as_bytes()].concat()).map_err(&said)?;
        at += 30 + name.len() as u64;
        let (mut size, mut crc) = (0u64, crc32fast::Hasher::new());
        loop {
            go_on(read)?;
            let n = match from.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("{name}: {e}").into()),
            };
            size += n as u64;
            read += n as u64;
            if at + size >= most {
                return Err("the mod is too big for a zip (over 4 GB)".to_string().into());
            }
            crc.update(&piece[..n]);
            z.write_all(&piece[..n]).map_err(&said)?;
        }
        at += size;
        let size = (size as u32).to_le_bytes();
        let sums = [crc.finalize().to_le_bytes(), size, size].concat();
        z.seek(SeekFrom::Start(head + 14)).and_then(|_| z.write_all(&sums)).and_then(|()| z.seek(SeekFrom::Start(at))).map_err(&said)?;
        let head = (head as u32).to_le_bytes();
        list.extend([&0x0201_4b50u32.to_le_bytes()[..], &20u16.to_le_bytes(), &same, &sums, &long, &[0; 12], &head, name.as_bytes()].concat());
        count = count.checked_add(1).ok_or_else(|| "the mod has too many files for a zip".to_string())?;
    }
    let (count, size, start) = (count.to_le_bytes(), (list.len() as u32).to_le_bytes(), (at as u32).to_le_bytes());
    let end = [&0x0605_4b50u32.to_le_bytes()[..], &[0; 4], &count, &count, &size, &start, &[0; 2]].concat();
    z.write_all(&list).and_then(|()| z.write_all(&end)).map_err(&said)?;
    Ok(at + (list.len() + end.len()) as u64)
}

/// At start, before anything is open here.
pub fn clean_up() {
    clean(&super::extra::data_for(Path::new("")).join(IMPORTS));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{error, mute, open, open_with, Files, LINE, OTHER_LINE};
    use serde_json::json;
    use std::io::Cursor;

    fn zip_of(f: &Files, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let p = f.0.join("mods").join(name);
        write(&p, files.iter().map(|(n, b)| Ok((n.to_string(), *b)))).unwrap();
        p
    }

    fn unpacks_to_test_saves(zip: &Path) {
        std::fs::create_dir_all(folder_of(zip).join("test-saves")).unwrap();
    }

    fn vpk(f: &Files, content: &[u8]) -> Vec<u8> {
        let p = f.0.join("made_dir.vpk");
        s2_vpk::write_vpk(&p, &[("a.txt".to_string(), content.to_vec())]).unwrap();
        std::fs::read(p).unwrap()
    }

    fn opened(h: &Harness) -> (PathBuf, Vec<u8>) {
        let l = crate::open_archive(&h.state()).unwrap();
        (l.top().dir_path().to_path_buf(), l.read("a.txt").unwrap())
    }

    #[test]
    fn a_zip_is_written_byte_for_byte_as_before() {
        let files: [(&str, &[u8]); 2] = [("pak01_dir.vpk", b"hello vpk"), ("p\u{e4}k02_dir.vpk", b"")];
        let mut z = Cursor::new(Vec::new());
        let n = store(&mut z, files.map(|(n, b)| Ok((n.to_string(), b))), MOST, |e| e.to_string(), |_| Ok::<_, String>(())).unwrap();
        let z = z.into_inner();
        assert_eq!((n, z.len(), crc32fast::hash(&z)), (z.len() as u64, 237, 0x1ee0_ae34));
    }

    #[test]
    fn a_zip_over_its_limit_or_with_an_unreadable_file_is_refused() {
        let put = |files: Vec<Result<(String, &[u8]), String>>| store(&mut Cursor::new(Vec::new()), files, 100, |e| e.to_string(), |_| Ok::<_, String>(()));
        assert!(put(vec![Ok(("a".into(), &[1; 50]))]).is_ok());
        assert_eq!(put(vec![Ok(("a".into(), &[1; 50])), Ok(("b".into(), &[1; 50]))]).unwrap_err(), "the mod is too big for a zip (over 4 GB)");
        assert_eq!(put(vec![Ok(("a".into(), &[1; 5])), Err("gone".into())]).unwrap_err(), "gone");
    }

    #[test]
    fn a_zip_that_cannot_be_written_leaves_the_old_one() {
        let d = std::env::temp_dir().join(format!("df-zip-{}", std::process::id()));
        std::fs::create_dir_all(d.join("folder.zip/full")).unwrap();
        let p = d.join("mod.zip");
        std::fs::write(&p, b"the old zip").unwrap();
        // An earlier version was cut off here.
        std::fs::write(d.join("mod.zip.writing"), b"half").unwrap();
        let big = vec![7; 3 << 20];
        let files = || [Ok(("pak01_dir.vpk".to_string(), &big[..]))];
        assert!(write(&d.join("folder.zip"), files()).is_err(), "a folder has its name");
        assert_eq!(write(&p, [Ok(("a".to_string(), &b"x"[..])), Err("gone".to_string())]).unwrap_err(), "gone");
        // Three pieces and the end of the file.
        for stop in 0..4 {
            let mut asked = 0;
            let go_on = |read: u64| {
                assert_eq!(read, asked << 20);
                asked += 1;
                if asked > stop {
                    Err("stopped".to_string())
                } else {
                    Ok(())
                }
            };
            assert_eq!(write_watched(&p, files(), go_on).unwrap_err(), "stopped");
        }
        assert_eq!(std::fs::read(&p).unwrap(), b"the old zip");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        assert_eq!(write(&p, files()).unwrap(), std::fs::metadata(&p).unwrap().len());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn two_writes_of_one_zip_at_once_leave_a_whole_one() {
        let d = std::env::temp_dir().join(format!("df-zip-two-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("mod.zip");
        // The second begins and ends while the first is at its second file.
        let first = [1u8, 2].map(|n| (format!("{n}.txt"), n)).into_iter().map(|(name, n)| {
            if n == 2 {
                write(&p, [Ok(("other.txt".to_string(), &b"other"[..]))])?;
            }
            Ok((name, Cursor::new(vec![n; 9])))
        });
        write(&p, first).unwrap();
        let mut z = File::open(&p).unwrap();
        let all = entries(&mut z).unwrap();
        assert_eq!(all.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["1.txt", "2.txt"]);
        for (e, n) in all.iter().zip([1u8, 2]) {
            let mut b = Vec::new();
            unpack(&mut z, e, &mut b).unwrap();
            assert_eq!(b, [n; 9]);
        }
        drop(z);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_exported_zip_opens_as_the_mod_it_holds() {
        let f = Files::new();
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        mute(&h, LINE);
        h.call("edits_save", json!({})).ok();
        let zip = f.0.join("mods").join("out.zip");
        h.call("export_dmm", json!({ "output": zip })).ok();
        unpacks_to_test_saves(&zip);
        let h = Harness::new();
        let r = open_with(&h, &f, &zip, json!({})).ok().clone();
        let vpk = PathBuf::from(r["layers"]["mod_path"].as_str().unwrap());
        assert_eq!((vpk.file_name().unwrap().to_str(), vpk.parent().unwrap().parent()), (Some("pak01_dir.vpk"), Some(folder_of(&zip).as_path())));
        let v = s2_vpk::VpkArchive::open(&vpk).unwrap();
        assert!(v.get(LINE).is_some() && v.get("one_dir.vpk.txt").is_some() && v.get(OTHER_LINE).is_none());
        // Again, with the copy there already.
        assert_eq!(open_with(&h, &f, &zip, json!({})).ok()["layers"]["mod_path"], r["layers"]["mod_path"]);
    }

    #[test]
    fn a_changed_zip_never_touches_the_open_copy() {
        let f = Files::new();
        let zip = zip_of(&f, "x.zip", &[("pak01_dir.vpk", &vpk(&f, b"kept"))]);
        unpacks_to_test_saves(&zip);
        let h = Harness::new();
        open_with(&h, &f, &zip, json!({})).ok();
        let (first, _) = opened(&h);
        mute(&h, LINE);
        zip_of(&f, "x.zip", &[("pak01_dir.vpk", &vpk(&f, b"nnnn"))]);
        assert!(error(open_with(&h, &f, &zip, json!({}))).contains("not saved"));
        assert_eq!(opened(&h), (first.clone(), b"kept".to_vec()));

        zip_of(&f, "x.zip", &[("pak01_dir.vpk", b"junk, not an archive")]);
        assert!(error(open_with(&h, &f, &zip, json!({ "discard": true }))).contains("does not open: it is damaged"));
        assert_eq!(opened(&h), (first.clone(), b"kept".to_vec()));
        assert!(std::fs::read_dir(folder_of(&zip)).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));

        // What was saved for the zip is offered for its next content too.
        h.call("edits_save", json!({})).ok();
        zip_of(&f, "x.zip", &[("pak01_dir.vpk", &vpk(&f, b"nnnn"))]);
        open_with(&h, &f, &zip, json!({})).ok();
        assert_eq!(opened(&h).1, b"nnnn");
        assert_ne!(opened(&h).0, first);
        assert_eq!(h.call("edit_state", json!({})).ok()["unloaded_save"], true);
    }

    #[test]
    fn start_removes_the_copies_that_are_not_open() {
        let f = Files::new();
        let zip = zip_of(&f, "old.zip", &[("pak01_dir.vpk", &vpk(&f, b"old"))]);
        unpacks_to_test_saves(&zip);
        let open_one = PathBuf::from(vpk_of(zip.to_str().unwrap()).unwrap());
        let key = folder_of(&zip);
        let closed = ["c-0123abcd", "c-0123abcd-1", ".new-12-0", ".gone-c-0123abcd"];
        for name in closed {
            put(&key.join(name).join("pak01_dir.vpk"));
        }
        // From before copies had folders of their own.
        put(&key.join("pak01_dir.vpk"));
        clean(key.parent().unwrap());
        assert!(open_one.is_file() && closed.iter().all(|n| !key.join(n).exists()));
        assert!(!key.join("pak01_dir.vpk").exists() && key.join("test-saves").is_dir());
    }

    fn put(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    #[cfg(windows)]
    fn junction(link: &Path, to: &Path) {
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(to).output().unwrap();
        assert!(made.status.success(), "{made:?}");
    }

    #[cfg(windows)]
    #[test]
    fn start_never_follows_a_link_and_takes_only_its_own_names() {
        let f = Files::new();
        let (imports, other) = (f.0.join("imports"), f.0.join("other"));
        let theirs =
            [other.join("c-0123abcd").join("a"), other.join(".git").join("HEAD"), other.join("x.vpk"), other.join("x_0123abcd").join("c-0123abcd").join("a")];
        theirs.iter().for_each(|p| put(p));
        // In the place of a zip's folder, of a copy, and inside a copy.
        junction(&imports.join("linked_0123abcd"), &other);
        junction(&imports.join("real_0123abcd").join("c-11111111"), &other);
        junction(&imports.join("real_0123abcd").join("c-22222222").join("in"), &other);
        put(&imports.join("real_0123abcd").join(".git").join("HEAD"));
        put(&imports.join("real_0123abcd").join("c-mine").join("a"));
        put(&imports.join("notes").join("c-0123abcd").join("a"));
        clean(&imports);
        assert!(theirs.iter().all(|p| p.is_file()));
        for kept in [
            "linked_0123abcd",
            "real_0123abcd/c-11111111",
            "real_0123abcd/.gone-c-22222222/in",
            "real_0123abcd/.git/HEAD",
            "real_0123abcd/c-mine/a",
            "notes/c-0123abcd/a",
        ] {
            assert!(imports.join(kept).exists(), "{kept}");
        }
        // The folder of all imports being a link stops the whole clean-up.
        junction(&f.0.join("by-link"), &other);
        clean(&f.0.join("by-link"));
        assert!(theirs.iter().all(|p| p.is_file()) && !other.join(LOCK).exists());
    }

    #[test]
    fn nothing_is_removed_while_a_zip_is_being_unpacked() {
        let f = Files::new();
        let copy = f.0.join("imports").join("a_0123abcd").join(".new-1-0").join("a");
        put(&copy);
        let unpacking = lock_file(&f.0.join("imports").join(LOCK)).unwrap();
        unpacking.lock_shared().unwrap();
        clean(&f.0.join("imports"));
        assert!(copy.is_file());
        drop(unpacking);
        clean(&f.0.join("imports"));
        assert!(!copy.exists());
    }

    #[test]
    fn a_zip_without_a_mod_says_so() {
        let f = Files::new();
        let h = Harness::new();
        for (name, files, said) in [
            ("text.zip", vec![("readme.txt", &b"hi"[..])], "holds no mod"),
            ("two.zip", vec![("a_dir.vpk", &b"1"[..]), ("b_dir.vpk", &b"2"[..])], "more than one mod"),
        ] {
            let zip = zip_of(&f, name, &files);
            let e = error(open_with(&h, &f, &zip, json!({})));
            assert!(e.contains(said), "{e}");
        }
        let junk = f.0.join("mods").join("junk.zip");
        std::fs::write(&junk, b"not a zip at all, only some words").unwrap();
        assert!(error(open_with(&h, &f, &junk, json!({}))).contains("not a zip"));
    }

    #[test]
    fn a_deflated_file_is_unpacked_in_pieces_and_damage_is_found() {
        let body: Vec<u8> = (0..400_000u32).map(|i| (i / 7 % 251) as u8).collect();
        let packed = miniz_oxide::deflate::compress_to_vec(&body, 6);
        let e = Entry { name: "x".into(), method: 8, flags: 0, crc: crc32fast::hash(&body), packed: packed.len() as u32, size: 400_000, at: 0 };
        let mut z = 0x0403_4b50u32.to_le_bytes().to_vec();
        z.resize(30, 0);
        z.extend_from_slice(&packed);
        let mut z = Cursor::new(z);
        let mut out = Vec::new();
        unpack(&mut z, &e, &mut out).unwrap();
        assert_eq!(out, body);
        for bad in [Entry { crc: 1, name: "x".into(), ..e }, Entry { size: 10, name: "x".into(), ..e }, Entry { packed: 40, name: "x".into(), ..e }] {
            assert!(unpack(&mut z, &bad, &mut Vec::new()).is_err());
        }
    }

    #[test]
    fn the_parts_beside_the_index_are_taken_and_the_sum_is_limited() {
        let entry = |name: &str, size: u32| Entry { name: name.into(), method: 0, flags: 0, crc: 0, packed: size, size, at: 0 };
        let all = [entry("m/pak02_dir.vpk", 1), entry("m/pak02_000.vpk", 1), entry("m/notes.txt", 1), entry("../pak02_001.vpk", 1)];
        let names: Vec<&str> = the_mod(&all).unwrap().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["m/pak02_dir.vpk", "m/pak02_000.vpk"]);
        let big = [entry("pak02_dir.vpk", 3 << 30), entry("pak02_000.vpk", 3 << 30)];
        assert!(the_mod(&big).err().unwrap().contains("more than 4 GB"));
    }
}
