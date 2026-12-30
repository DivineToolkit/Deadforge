//! The two files of the cache: `data.bin` holds the bytes one after another, `index.txt` one line
//! of JSON for each item.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::CacheError;

/// The files an item was made from, with their checksums.
pub type Deps = Vec<(String, u32)>;

/// What older versions wrote, and made another way.
const OLD: [&str; 30] = [
    "t:", "m:", "d:", "i:", "m2:", "d2:", "i2:", "m3:", "d3:", "m4:", "d4:", "m5:", "d5:", "m6:", "m7:", "d6:", "m8:", "d7:", "m9:", "d8:", "m10:", "d9:",
    "m11:", "d10:", "m12:", "d11:", "m13:", "m14:", "m15:", "d12:",
];

/// One line of the index: name, place in the data file, length, and what it was made from.
#[derive(Serialize, Deserialize)]
struct Line {
    k: String,
    o: u64,
    l: u32,
    d: Deps,
}

/// Of the items listed since the last mark, those that end before `f` were on the drive when it was written.
#[derive(Serialize, Deserialize)]
struct Mark {
    f: u64,
}

/// A mark is written after this much data, or this long after the last one.
const MARK_BYTES: u64 = 32 << 20;
const MARK_TIME: Duration = Duration::from_secs(5);

/// Each item's place, length and what it was made from.
type Items = HashMap<String, (u64, u32, Deps)>;

#[derive(Default)]
pub struct Store {
    items: Items,
    read: Option<File>,
    /// The last mark; `None` in an index of an older version.
    safe: Option<u64>,
}

impl Store {
    /// What the index in `dir` lists; nothing when there is none.
    pub fn read(dir: &Path) -> Self {
        let (Ok(index), Ok(data)) = (File::open(dir.join("index.txt")), File::open(dir.join("data.bin"))) else { return Store::default() };
        let end = data.metadata().map_or(0, |m| m.len());
        let (mut items, mut unsure, mut safe) = (HashMap::new(), Vec::new(), None);
        for line in BufReader::new(index).split(b'\n').map_while(Result::ok) {
            // A line cut short by a crash is skipped.
            if let Ok(i) = serde_json::from_slice::<Line>(&line) {
                if i.o + u64::from(i.l) <= end && !OLD.iter().any(|o| i.k.starts_with(o)) {
                    unsure.push((i.k, (i.o, i.l, i.d)));
                }
            } else if let Ok(m) = serde_json::from_slice::<Mark>(&line) {
                items.extend(unsure.drain(..).filter(|(_, (o, l, _))| o + u64::from(*l) <= m.f));
                safe = Some(m.f.min(end));
            }
        }
        // After a power cut the data behind the last mark may be zeros.
        if safe.is_none() {
            items.extend(unsure);
        }
        Store { items, read: Some(data), safe }
    }

    pub fn deps(&self, key: &str) -> Option<&Deps> {
        self.items.get(key).map(|i| &i.2)
    }

    pub fn bytes(&self, key: &str) -> Option<Vec<u8>> {
        let (at, n, _) = self.items.get(key)?;
        read_at(self.read.as_ref()?, *at, *n as usize)
    }

    pub fn add(&mut self, key: String, at: u64, n: u32, deps: Deps) {
        self.items.insert(key, (at, n, deps));
    }

    /// After a game update much of the data may be replaced: write the files anew without it.
    fn tidy(&mut self, dir: &Path) -> Result<(), CacheError> {
        let size = std::fs::metadata(dir.join("data.bin")).map_or(0, |m| m.len());
        let used: u64 = self.items.values().map(|i| u64::from(i.1)).sum();
        if size < 50 << 20 || used * 10 > size * 7 {
            return Ok(());
        }
        let Some(old) = self.read.as_ref() else { return Ok(()) };
        let (nd, ni) = (dir.join("data.new"), dir.join("index.new"));
        let left = |e: std::io::Error| {
            let _ = std::fs::remove_file(&nd);
            let _ = std::fs::remove_file(&ni);
            CacheError::Tidy(e)
        };
        let items = copy_used(old, &self.items, &nd, &ni).map_err(left)?;
        // Windows replaces no file that is open.
        self.read = None;
        // The index goes first: without one the data is simply made again.
        let placed = std::fs::remove_file(dir.join("index.txt")).and_then(|()| std::fs::rename(&nd, dir.join("data.bin")));
        if let Err(e) = placed {
            self.read = File::open(dir.join("data.bin")).ok();
            return Err(left(e));
        }
        *self = Store { items, read: File::open(dir.join("data.bin")).ok(), safe: None };
        std::fs::rename(&ni, dir.join("index.txt")).map_err(CacheError::Tidy)
    }
}

pub struct Writer {
    data: File,
    pub(super) index: File,
    pub(super) end: u64,
    /// Where the last mark is, and when it was written.
    marked: (u64, Instant),
    /// Held so a second Deadforge does not write to the same files.
    lock: Option<File>,
}

impl Writer {
    /// Tidies the files of `store` in `dir` and opens them for writing. `lock` is that of `dir`.
    pub fn open(dir: &Path, store: &mut Store, lock: File) -> Result<Self, CacheError> {
        store.tidy(dir)?;
        let open = |n: &str| File::options().create(true).append(true).open(dir.join(n)).map_err(|e| CacheError::file(n, e));
        let (data, mut index) = (open("data.bin")?, open("index.txt")?);
        let _ = index.write_all(b"\n"); // after a line cut short
        let end = data.metadata()?.len();
        store.read = Some(File::open(dir.join("data.bin"))?);
        data.sync_data()?;
        let mut w = Writer { data, index, end, marked: (end, Instant::now()), lock: Some(lock) };
        // What the store left out must stay out.
        w.mark(store.safe.unwrap_or(end))?;
        Ok(w)
    }

    /// Closes the files as they are, for deleting them. Returns their lock.
    pub fn abandon(mut self) -> Option<File> {
        self.lock.take()
    }

    fn mark(&mut self, safe: u64) -> Result<(), CacheError> {
        let mut text = serde_json::to_vec(&Mark { f: safe })?;
        text.push(b'\n');
        self.index.write_all(&text).map_err(CacheError::Write)?;
        self.marked = (self.end, Instant::now());
        Ok(())
    }

    /// Waits until the data is on the drive, and marks that.
    pub(super) fn settle(&mut self) -> Result<(), CacheError> {
        self.data.sync_data().map_err(CacheError::Write)?;
        self.mark(self.end)
    }

    /// Writes one item and says where it is.
    pub fn write(&mut self, key: &str, bytes: &[u8], deps: &Deps) -> Result<(u64, u32), CacheError> {
        let line = Line { k: key.to_owned(), o: self.end, l: bytes.len() as u32, d: deps.clone() };
        let mut text = serde_json::to_vec(&line)?;
        text.push(b'\n');
        self.data.write_all(bytes).and_then(|()| self.index.write_all(&text)).map_err(CacheError::Write)?;
        self.end += bytes.len() as u64;
        if self.end - self.marked.0 >= MARK_BYTES || self.marked.1.elapsed() >= MARK_TIME {
            self.settle()?;
        }
        Ok((line.o, line.l))
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if self.lock.is_some() {
            let _ = self.settle();
        }
    }
}

/// Writes `items`, which are in `old`, to a new data file and its index, and says where they are there.
fn copy_used(old: &File, items: &Items, data: &Path, index: &Path) -> std::io::Result<Items> {
    let mut data = std::io::BufWriter::new(File::create(data)?);
    let mut index = std::io::BufWriter::new(File::create(index)?);
    let (mut end, mut out) = (0, HashMap::new());
    for (k, (o, l, d)) in items {
        let Some(b) = read_at(old, *o, *l as usize) else { continue };
        data.write_all(&b)?;
        let line = Line { k: k.clone(), o: end, l: *l, d: d.clone() };
        serde_json::to_writer(&mut index, &line)?;
        index.write_all(b"\n")?;
        end += u64::from(*l);
        out.insert(line.k, (line.o, line.l, line.d));
    }
    data.flush()?;
    data.get_ref().sync_data()?;
    index.flush()?;
    Ok(out)
}

#[cfg(windows)]
fn read_at(f: &File, at: u64, n: usize) -> Option<Vec<u8>> {
    use std::os::windows::fs::FileExt;
    let mut b = vec![0; n];
    let mut got = 0;
    while got < n {
        match f.seek_read(&mut b[got..], at + got as u64) {
            Ok(0) | Err(_) => return None,
            Ok(k) => got += k,
        }
    }
    Some(b)
}

/// Only one program at a time may have this file open.
#[cfg(windows)]
pub fn lock(dir: &Path) -> Result<File, CacheError> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().create(true).truncate(false).write(true).share_mode(0).open(dir.join("in_use")).map_err(|e| {
        if e.raw_os_error() == Some(32) {
            CacheError::Busy
        } else {
            CacheError::file(dir.display(), e)
        }
    })
}

/// Deletes the files of the cache in `dir`.
pub fn delete(dir: &Path) -> Result<(), CacheError> {
    for n in ["index.txt", "data.bin", "index.new", "data.new"] {
        let f = dir.join(n);
        if f.exists() {
            std::fs::remove_file(&f).map_err(|e| CacheError::file(f.display(), e))?;
        }
    }
    Ok(())
}

/// Removes `dir` when nothing is in it. A link to a folder stays, whatever is behind it.
pub fn remove_empty(dir: &Path) {
    if std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Whether files can be made in `dir`, which need not be there yet. Leaves nothing behind.
pub fn try_writing(dir: &Path) -> std::io::Result<()> {
    let new: Vec<&Path> = dir.ancestors().take_while(|d| !d.is_dir()).collect();
    let file = dir.join("can_write");
    let write = || File::create(&file)?.write_all(b"yes");
    let tried = std::fs::create_dir_all(dir).and_then(|()| write()).and_then(|()| std::fs::remove_file(&file));
    // The innermost comes first.
    for d in new {
        remove_empty(d);
    }
    tried
}

/// `p` spelled in one way, whether it is there or not.
pub fn place(p: &Path) -> PathBuf {
    let there = p.ancestors().find_map(|a| Some((a, a.canonicalize().ok()?)));
    let full = there.map_or(p.to_owned(), |(a, full)| full.join(p.strip_prefix(a).unwrap_or(p)));
    let one: PathBuf = full.components().collect();
    one.to_string_lossy().to_lowercase().into()
}

/// The drive or share that `p` is on.
pub fn drive(p: &Path) -> Option<std::ffi::OsString> {
    place(p).components().next().map(|c| c.as_os_str().to_owned())
}

/// Bytes the files in `dir` take.
pub fn size(dir: &Path) -> u64 {
    ["data.bin", "index.txt"].iter().map(|n| std::fs::metadata(dir.join(n)).map_or(0, |m| m.len())).sum()
}

#[cfg(windows)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
    }
    // The folder may not be there yet: its drive is.
    let dir = dir.ancestors().find(|d| d.is_dir())?;
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(free)
}
