//! Pictures and ready-made models of the whole game, kept on disk so they show at once.
//!
//! Two files: `data.bin` holds the bytes one after another, `index.txt` one line of JSON for each
//! item saying where it is and which game files it was made from (with their checksums). An item
//! is only used when those files are still the same, so a game update, a mod that replaces one of
//! them or an edit never shows an old picture.

use super::{held, material_color_texture, AppState, VpkResolver};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use dl_preview::{glb_pack, FileResolver, ModelSession, ResourceSource, SessionSummary, SheetSequence};
use dl_workspace::View;
use s2_vpk::Layers;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;
use tauri::{Emitter, State};

type Deps = Vec<(String, u32)>;
/// Width, height, the texture's own width and height, and its sprite frames.
pub type PicMeta = (u32, u32, u32, u32, Option<Vec<SheetSequence>>);

/// What a picture's name starts with. `t:` was used while the frames had no times.
const PICTURE: &str = "t2:";
/// A model, the drawing of one, and a picture on one.
const MODEL: &str = "m9:";
const DRAWING: &str = "d8:";
const IMAGE: &str = "i3:";
/// What older versions wrote, and made another way.
const OLD: [&str; 18] = ["t:", "m:", "d:", "i:", "m2:", "d2:", "i2:", "m3:", "d3:", "m4:", "d4:", "m5:", "d5:", "m6:", "m7:", "d6:", "m8:", "d7:"];

/// One line of the index: name, place in the data file, length, and what it was made from.
#[derive(Serialize, Deserialize)]
struct Line {
    k: String,
    o: u64,
    l: u32,
    d: Deps,
}

/// Each item's place, length and what it was made from.
type Items = HashMap<String, (u64, u32, Deps)>;

#[derive(Default)]
struct Store {
    items: Items,
    read: Option<File>,
}

struct Writer {
    data: File,
    index: File,
    end: u64,
    /// Held so a second Deadforge does not write to the same files.
    _lock: File,
}

impl Writer {
    fn write(&mut self, line: &Line, bytes: &[u8]) -> Result<(), String> {
        let mut text = serde_json::to_vec(line).map_err(|e| e.to_string())?;
        text.push(b'\n');
        let full = |e: std::io::Error| format!("could not write the cache: {e}");
        self.data.write_all(bytes).and_then(|()| self.index.write_all(&text)).map_err(full)?;
        self.end += bytes.len() as u64;
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Config {
    /// What the user chose: `off`, `pictures` or `all`. Missing: not asked yet.
    mode: Option<String>,
    /// The folder it is in, when the user picked one.
    folder: Option<PathBuf>,
}

#[derive(Default)]
pub struct Cache {
    config: Mutex<Option<Config>>,
    store: RwLock<Store>,
    loaded: Mutex<bool>,
    writer: Mutex<Option<Writer>>,
    /// Being filled right now.
    running: Mutex<bool>,
    /// Rung with `running` when that ends, when it should stop, and when the last item is done.
    bell: Condvar,
    stop: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    error: Mutex<Option<String>>,
    /// Models still to be drawn (the window does that, it has the graphics card), and what the
    /// ones it is drawing were made from.
    to_draw: Mutex<VecDeque<String>>,
    drawing: Mutex<HashMap<String, Deps>>,
    game: Mutex<Option<Arc<Layers>>>,
}

fn reading<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(PoisonError::into_inner)
}

fn writing<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(PoisonError::into_inner)
}

/// Pictures of model and material textures leave out the alpha channel: it is mostly a mask.
pub fn opaque(path: &str) -> bool {
    path.starts_with("materials/") || path.starts_with("models/")
}

/// Where the settings and the cache are. `DEADFORGE_CACHE` moves both (for tests).
fn home(var: &str) -> PathBuf {
    moved_to(std::env::var_os("DEADFORGE_CACHE")).unwrap_or_else(|| super::app_folder(var))
}

fn moved_to(var: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let p = var.map(PathBuf::from);
    // Only one inside its sandbox counts for a test, not that of the shell it runs in.
    #[cfg(test)]
    let p = p.filter(|p| held(&super::seams::HOME).as_ref().is_some_and(|h| p.starts_with(h)));
    p
}

/// A checksum that stays the same between versions (names pictures by what is in them).
pub(crate) fn fnv(b: &[u8]) -> u64 {
    b.chunks(8).fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
        let mut w = [0; 8];
        w[..c.len()].copy_from_slice(c);
        let h = (h ^ u64::from_le_bytes(w)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^ (h >> 29)
    })
}

fn listed(mut names: Vec<String>) -> u32 {
    names.sort();
    fnv(names.join("\n").as_bytes()) as u32
}

/// The checksum of a file, or of which files a folder has (`L:dir|suffix`). 0 when not there.
fn checksum(l: &Arc<Layers>, path: &str) -> u32 {
    match path.strip_prefix("L:").and_then(|p| p.split_once('|')) {
        Some((dir, suffix)) => listed(View::new(l.clone()).list_files(dir, suffix)),
        None => l.get(path).map_or(0, |(_, e)| e.crc().max(1)),
    }
}

/// Reads game files and writes down which ones were asked for.
struct Recorder {
    files: VpkResolver,
    seen: Mutex<BTreeMap<String, u32>>,
}
impl Recorder {
    fn new(l: &Arc<Layers>) -> Self {
        Self { files: VpkResolver(View::new(l.clone())), seen: Default::default() }
    }
    fn note(&self, path: &str) {
        if !held(&self.seen).contains_key(path) {
            let c = checksum(self.files.0.layers(), path);
            held(&self.seen).insert(path.to_string(), c);
        }
    }
    fn deps(self) -> Deps {
        self.seen.into_inner().unwrap_or_else(PoisonError::into_inner).into_iter().collect()
    }
}
impl FileResolver for Recorder {
    fn resolve(&self, path: &str) -> Option<Vec<u8>> {
        self.note(path);
        self.files.resolve(path)
    }
}
impl ResourceSource for Recorder {
    fn list_files(&self, dir: &str, suffix: &str) -> Vec<String> {
        self.note(&format!("L:{dir}|{suffix}"));
        self.files.list_files(dir, suffix)
    }
    fn contains(&self, path: &str) -> bool {
        self.note(path);
        self.files.contains(path)
    }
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
fn lock(dir: &Path) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().create(true).truncate(false).write(true).share_mode(0).open(dir.join("in_use")).map_err(|e| {
        if e.raw_os_error() == Some(32) {
            "another Deadforge window is already doing this".into()
        } else {
            format!("{}: {e}", dir.display())
        }
    })
}

/// Let everything else on the computer go first.
#[cfg(windows)]
fn step_back() {
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    unsafe { SetThreadPriority(GetCurrentThread(), -2) };
}

#[cfg(windows)]
fn free_space(dir: &Path) -> Option<u64> {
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

fn with_head(head: &impl Serialize, body: &[u8]) -> Option<Vec<u8>> {
    let h = serde_json::to_vec(head).ok()?;
    let mut out = (h.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&h);
    out.extend_from_slice(body);
    Some(out)
}
fn cut_head<T: serde::de::DeserializeOwned>(b: &[u8]) -> Option<(T, &[u8])> {
    let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
    Some((serde_json::from_slice(b.get(4..4 + n)?).ok()?, &b[4 + n..]))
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
    index.flush()?;
    Ok(out)
}

impl Cache {
    fn config(&self) -> Config {
        let mut c = held(&self.config);
        c.get_or_insert_with(|| std::fs::read(home("APPDATA").join("cache.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
            .clone()
    }
    fn set_config(&self, f: impl FnOnce(&mut Config)) -> Result<(), String> {
        let mut c = self.config();
        f(&mut c);
        let dir = home("APPDATA");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("cache.json"), serde_json::to_vec_pretty(&c).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        *held(&self.config) = Some(c);
        Ok(())
    }
    fn dir(&self) -> PathBuf {
        self.config().folder.unwrap_or_else(|| home("LOCALAPPDATA")).join("game cache")
    }

    /// Read the index, once.
    fn load(&self) {
        let mut loaded = held(&self.loaded);
        if *loaded {
            return;
        }
        *loaded = true;
        let dir = self.dir();
        let (Ok(index), Ok(data)) = (File::open(dir.join("index.txt")), File::open(dir.join("data.bin"))) else { return };
        let end = data.metadata().map_or(0, |m| m.len());
        let mut items = HashMap::new();
        for line in BufReader::new(index).split(b'\n').map_while(Result::ok) {
            // A line cut short by a crash is skipped.
            let Ok(i) = serde_json::from_slice::<Line>(&line) else { continue };
            if i.o + u64::from(i.l) <= end && !OLD.iter().any(|o| i.k.starts_with(o)) {
                items.insert(i.k, (i.o, i.l, i.d));
            }
        }
        *writing(&self.store) = Store { items, read: Some(data) };
    }

    /// Whether `key` is there and was made from the files as they are now.
    fn fresh(&self, key: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<(u64, u32)> {
        let s = reading(&self.store);
        let (o, n, deps) = s.items.get(key)?;
        deps.iter().all(|(p, c)| checksum(l, p) == *c && !edited(p)).then_some((*o, *n))
    }
    fn bytes(&self, at: (u64, u32)) -> Option<Vec<u8>> {
        read_at(reading(&self.store).read.as_ref()?, at.0, at.1 as usize)
    }
    /// An item, unless it is old. Empty: making it failed, so there is nothing to show.
    fn get(&self, key: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<Vec<u8>> {
        self.load();
        self.bytes(self.fresh(key, l, edited)?)
    }

    /// A texture's (or a material's) small picture, as a data URL.
    pub fn picture(&self, path: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<(PicMeta, String)> {
        let b = self.get(&format!("{PICTURE}{path}"), l, edited)?;
        let (meta, img) = cut_head(&b)?;
        let kind = if img.starts_with(&[0xff, 0xd8]) { "jpeg" } else { "png" };
        Some((meta, format!("data:image/{kind};base64,{}", STANDARD.encode(img))))
    }

    /// A model's details and its textured mesh.
    pub fn model(&self, path: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<(SessionSummary, Vec<u8>)> {
        let b = self.get(&format!("{MODEL}{path}"), l, edited)?;
        let (summary, packed) = cut_head(&b)?;
        let glb = glb_pack::join(packed, |name| {
            let at = reading(&self.store).items.get(name).map(|i| (i.0, i.1))?;
            self.bytes(at)
        })?;
        Some((summary, glb))
    }

    fn put(&self, key: String, bytes: &[u8], deps: Deps) -> Result<(), String> {
        let mut writer = held(&self.writer);
        let w = writer.as_mut().ok_or("stopped")?;
        let line = Line { k: key, o: w.end, l: bytes.len() as u32, d: deps };
        if let Err(e) = w.write(&line, bytes) {
            // The files may hold part of it, so nothing more is written after it.
            *writer = None;
            self.fail(e.clone());
            return Err(e);
        }
        writing(&self.store).items.insert(line.k, (line.o, line.l, line.d));
        Ok(())
    }

    /// Keep a picture of a model, named by what is in it, so models sharing it keep it once.
    fn put_picture(&self, p: &glb_pack::Picture) -> Option<(String, usize, bool)> {
        let name = format!("{IMAGE}{:016x}{:08x}{:x}{}", fnv(p.png), crc32fast::hash(p.png), p.png.len(), u8::from(p.alpha));
        let at = reading(&self.store).items.get(&name).map(|i| (i.0, i.1));
        if let Some(b) = at.and_then(|at| self.bytes(at)) {
            return Some(glb_pack::stored(name, &b));
        }
        let b = glb_pack::shrink(p);
        self.put(name.clone(), &b, Vec::new()).ok()?;
        Some(glb_pack::stored(name, &b))
    }

    /// Open the files for writing.
    fn open_writer(&self) -> Result<(), String> {
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let lock = lock(&dir)?;
        // Another window may have filled it since this one read the index.
        *held(&self.loaded) = false;
        self.load();
        self.tidy(&dir)?;
        let open = |n: &str| File::options().create(true).append(true).open(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let (data, mut index) = (open("data.bin")?, open("index.txt")?);
        let _ = index.write_all(b"\n"); // after a line cut short
        let end = data.metadata().map_err(|e| e.to_string())?.len();
        writing(&self.store).read = Some(File::open(dir.join("data.bin")).map_err(|e| e.to_string())?);
        *held(&self.writer) = Some(Writer { data, index, end, _lock: lock });
        Ok(())
    }

    /// After a game update much of the data may be replaced: write the files anew without it.
    fn tidy(&self, dir: &Path) -> Result<(), String> {
        let size = std::fs::metadata(dir.join("data.bin")).map_or(0, |m| m.len());
        let mut s = writing(&self.store);
        let used: u64 = s.items.values().map(|i| u64::from(i.1)).sum();
        if size < 50 << 20 || used * 10 > size * 7 {
            return Ok(());
        }
        let err = |e: std::io::Error| format!("could not tidy the cache: {e}");
        let Some(old) = s.read.as_ref() else { return Ok(()) };
        let (nd, ni) = (dir.join("data.new"), dir.join("index.new"));
        let left = |e: std::io::Error| {
            let _ = std::fs::remove_file(&nd);
            let _ = std::fs::remove_file(&ni);
            err(e)
        };
        let items = copy_used(old, &s.items, &nd, &ni).map_err(&left)?;
        // Windows replaces no file that is open.
        s.read = None;
        // The index goes first: without one the data is simply made again.
        let placed = std::fs::remove_file(dir.join("index.txt")).and_then(|()| std::fs::rename(&nd, dir.join("data.bin")));
        if let Err(e) = placed {
            s.read = File::open(dir.join("data.bin")).ok();
            return Err(left(e));
        }
        *s = Store { items, read: File::open(dir.join("data.bin")).ok() };
        std::fs::rename(&ni, dir.join("index.txt")).map_err(err)
    }

    fn make_picture(&self, l: &Arc<Layers>, path: &str) -> Result<(), String> {
        let src = Recorder::new(l);
        let made = (|| {
            let mut bytes = src.resolve(path)?;
            if path.ends_with(".vmat_c") {
                bytes = src.resolve(&material_color_texture(&bytes)?)?;
            }
            let (p, _) = dl_preview::texture_small(&bytes, 256, opaque(path)).ok()?;
            let meta: PicMeta = (p.width, p.height, p.source_width, p.source_height, dl_preview::sprite_sheet(&bytes));
            with_head(&meta, &p.png)
        })();
        self.put(format!("{PICTURE}{path}"), &made.unwrap_or_default(), src.deps())
    }

    fn make_model(&self, l: &Arc<Layers>, path: &str) -> Result<(), String> {
        let src = Recorder::new(l);
        let made = (|| {
            let s = ModelSession::open_with(&src.resolve(path)?, path, &src, Some(dl_vfx::PARALLEL_MAX_HEAP)).ok()?;
            let glb = s.glb(&src, 1024).ok()?;
            with_head(&s.summary(&src), &glb_pack::split(&glb, |p| self.put_picture(p))?)
        })();
        self.put(format!("{MODEL}{path}"), &made.unwrap_or_default(), src.deps())
    }

    fn fail(&self, e: String) {
        if !self.stop.swap(true, Relaxed) {
            *held(&self.error) = Some(e);
        }
        self.bell.notify_all();
    }

    fn one_done(&self) {
        self.done.fetch_add(1, Relaxed);
        if self.over() {
            self.bell.notify_all();
        }
    }

    fn over(&self) -> bool {
        self.stop.load(Relaxed) || self.done.load(Relaxed) >= self.total.load(Relaxed)
    }

    /// Says that a filling runs, unless one does already. A stop from here on ends it.
    fn begin(&self) -> bool {
        let mut running = held(&self.running);
        if *running {
            return false;
        }
        *running = true;
        self.stop.store(false, Relaxed);
        true
    }

    fn ended(&self) {
        *held(&self.running) = false;
        self.bell.notify_all();
    }

    /// What is missing or old: pictures, models to draw, and models to keep ready.
    fn missing(&self, l: &Arc<Layers>, all: bool) -> (Vec<String>, Vec<String>, Vec<String>) {
        let none = |_: &str| false;
        let (mut pics, mut draw, mut models) = (vec![], vec![], vec![]);
        for e in l.top().entries() {
            let p = e.path();
            if p.ends_with(".vtex_c") || p.ends_with(".vmat_c") {
                if self.fresh(&format!("{PICTURE}{p}"), l, &none).is_none() {
                    pics.push(p.to_owned());
                }
            } else if p.ends_with(".vmdl_c") {
                if self.fresh(&format!("{DRAWING}{p}"), l, &none).is_none() {
                    draw.push(p.to_owned());
                }
                if all && self.fresh(&format!("{MODEL}{p}"), l, &none).is_none() {
                    models.push(p.to_owned());
                }
            }
        }
        // Heroes first: they are looked at most.
        let hero = |p: &String| !(p.contains("/heroes") || p.contains("/hero"));
        draw.sort_by_key(hero);
        models.sort_by_key(hero);
        pics.sort_by_key(|p| !p.starts_with("panorama/"));
        (pics, draw, models)
    }

    /// Make everything that is missing. Returns once it is done or stopped.
    fn fill(&self, l: &Arc<Layers>, all: bool, progress: &(dyn Fn() + Sync)) {
        let (pics, draw, models) = self.missing(l, all);
        let every =
            l.top()
                .entries()
                .iter()
                .map(|e| {
                    if e.path().ends_with(".vmdl_c") {
                        1 + usize::from(all)
                    } else {
                        usize::from(e.path().ends_with(".vtex_c") || e.path().ends_with(".vmat_c"))
                    }
                })
                .sum::<usize>();
        self.done.store(every - (pics.len() + draw.len() + models.len()), Relaxed);
        self.total.store(every, Relaxed);
        // A model that is being made is drawn after that, from what was made: much quicker.
        let coming: std::collections::HashSet<&String> = models.iter().collect();
        let (later, now): (Vec<_>, Vec<_>) = draw.into_iter().partition(|p| coming.contains(p));
        let later: std::collections::HashSet<_> = later.into_iter().collect();
        *held(&self.to_draw) = now.into();
        progress();
        let next = AtomicUsize::new(0);
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|s| {
            for _ in 0..(cores * 2 / 3).clamp(1, 12) {
                s.spawn(|| {
                    step_back();
                    while !self.stop.load(Relaxed) {
                        let i = next.fetch_add(1, Relaxed);
                        // One broken file must not end it all.
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match i.checked_sub(pics.len()) {
                            None => Some(self.make_picture(l, &pics[i])),
                            Some(m) => models.get(m).map(|p| self.make_model(l, p)),
                        }));
                        if let Some(p) = i.checked_sub(pics.len()).and_then(|m| models.get(m)).filter(|p| later.contains(*p)) {
                            held(&self.to_draw).push_back(p.clone());
                        }
                        match r {
                            Ok(None) => break,
                            Ok(Some(Err(e))) => self.fail(e),
                            _ => self.one_done(),
                        }
                    }
                });
            }
            // Report while it works, and wait for the models the window draws.
            s.spawn(|| loop {
                drop(self.bell.wait_timeout_while(held(&self.running), Duration::from_millis(400), |_| !self.over()));
                progress();
                if self.over() {
                    break;
                }
            });
        });
    }
}

#[derive(Serialize, Clone)]
pub struct CacheInfo {
    /// `null` when the user was not asked yet.
    mode: Option<String>,
    folder: String,
    /// Bytes it takes now, and bytes free on that drive.
    bytes: u64,
    free: Option<u64>,
    /// Whether the game was found.
    game: bool,
    running: bool,
    done: usize,
    total: usize,
    error: Option<String>,
}

fn info(c: &Cache) -> CacheInfo {
    let dir = c.dir();
    let size = |n: &str| std::fs::metadata(dir.join(n)).map_or(0, |m| m.len());
    CacheInfo {
        mode: c.config().mode,
        bytes: size("data.bin") + size("index.txt"),
        free: free_space(&dir),
        folder: dir.display().to_string(),
        game: super::extra::game_pak().is_some(),
        running: *held(&c.running),
        done: c.done.load(Relaxed),
        total: c.total.load(Relaxed),
        error: held(&c.error).clone(),
    }
}

#[tauri::command(async)]
pub fn cache_info(state: State<AppState>) -> CacheInfo {
    info(&state.cache)
}

/// Choose what to keep (`off`, `pictures` or `all`; nothing = as chosen before) and make what is
/// missing in the background. Sends `game-cache` with a [`CacheInfo`] as it goes.
#[tauri::command(async)]
pub fn cache_start<R: tauri::Runtime>(app: tauri::AppHandle<R>, mode: Option<String>, state: State<AppState>) -> Result<CacheInfo, String> {
    let c = state.cache.clone();
    if let Some(m) = mode {
        if !["off", "pictures", "all"].contains(&m.as_str()) {
            return Err(format!("unknown choice: {m}"));
        }
        c.set_config(|x| x.mode = Some(m))?;
    }
    let all = match c.config().mode.as_deref() {
        Some("all") => true,
        Some("pictures") => false,
        _ => return Ok(info(&c)),
    };
    if !c.begin() {
        return Ok(info(&c));
    }
    let ready = (|| {
        let pak = super::extra::game_pak().ok_or("Deadlock was not found on this computer")?;
        let l = state.game.alone(&pak).map_err(|e| format!("{}: {e}", pak.display()))?;
        c.done.store(0, Relaxed);
        c.total.store(0, Relaxed);
        *held(&c.error) = None;
        c.open_writer()?;
        Ok(l)
    })();
    let l = match ready {
        Ok(l) => l,
        Err(e) => {
            c.ended();
            return Err(e);
        }
    };
    *held(&c.game) = Some(l.clone());
    let now = info(&c);
    std::thread::spawn(move || {
        let filling = Filling(&c);
        c.fill(&l, all, &|| {
            let _ = app.emit("game-cache", info(&c));
        });
        drop(filling);
        let _ = app.emit("game-cache", info(&c));
    });
    Ok(now)
}

/// The cache while it is filled; no longer so when dropped, after a panic too.
struct Filling<'a>(&'a Cache);
impl Drop for Filling<'_> {
    fn drop(&mut self) {
        held(&self.0.to_draw).clear();
        held(&self.0.drawing).clear();
        *held(&self.0.writer) = None;
        *held(&self.0.game) = None;
        self.0.ended();
    }
}

fn halt(c: &Cache) {
    let running = held(&c.running);
    c.stop.store(true, Relaxed);
    c.bell.notify_all();
    drop(c.bell.wait_timeout_while(running, Duration::from_secs(60), |running| *running));
}

/// Stop for now. What is done stays; it goes on from there next time.
#[tauri::command(async)]
pub fn cache_stop(state: State<AppState>) -> CacheInfo {
    halt(&state.cache);
    info(&state.cache)
}

fn wipe(c: &Cache) -> Result<(), String> {
    halt(c);
    let dir = c.dir();
    let _ours = if dir.is_dir() { Some(lock(&dir)?) } else { None };
    *writing(&c.store) = Store::default();
    *held(&c.loaded) = false;
    for n in ["index.txt", "data.bin", "index.new", "data.new"] {
        let f = dir.join(n);
        if f.exists() {
            std::fs::remove_file(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        }
    }
    drop(_ours);
    let _ = std::fs::remove_file(dir.join("in_use"));
    let _ = std::fs::remove_dir(&dir); // only when nothing else is in it
    c.done.store(0, Relaxed);
    c.total.store(0, Relaxed);
    Ok(())
}

/// Delete everything kept, and don't make it again until asked.
#[tauri::command(async)]
pub fn cache_delete(state: State<AppState>) -> Result<CacheInfo, String> {
    wipe(&state.cache)?;
    state.cache.set_config(|c| c.mode = Some("off".into()))?;
    Ok(info(&state.cache))
}

/// Keep it in another folder (nothing = the usual place). What was in the old one is deleted.
#[tauri::command(async)]
pub fn cache_folder(folder: Option<PathBuf>, state: State<AppState>) -> Result<CacheInfo, String> {
    if folder.as_ref().is_some_and(|f| !f.is_dir()) {
        return Err("that folder is not there".into());
    }
    wipe(&state.cache)?;
    state.cache.set_config(|c| c.folder = folder.map(|f| f.join("Deadforge")))?;
    Ok(info(&state.cache))
}

fn to_window(c: &Cache, path: String, deps: Deps, glb: &[u8]) -> tauri::ipc::Response {
    let mut out = (path.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(path.as_bytes());
    out.extend_from_slice(glb);
    held(&c.drawing).insert(path, deps);
    tauri::ipc::Response::new(out)
}

/// The next model the window should draw: `u32 LE length`, its path, then its mesh. Empty when
/// there is none waiting.
#[tauri::command(async)]
pub fn cache_model_next(state: State<AppState>) -> tauri::ipc::Response {
    let c = &state.cache;
    let Some(l) = held(&c.game).clone() else { return tauri::ipc::Response::new(vec![]) };
    while !c.stop.load(Relaxed) {
        let Some(path) = held(&c.to_draw).pop_front() else { break };
        let key = format!("{MODEL}{path}");
        if c.fresh(&key, &l, &|_| false).is_some() {
            let deps = reading(&c.store).items[&key].2.clone();
            if let Some((_, glb)) = c.model(&path, &l, &|_| false) {
                return to_window(c, path, deps, &glb);
            }
        }
        let src = Recorder::new(&l);
        let glb = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let s = ModelSession::open(&src.resolve(&path)?, &path, &src).ok()?;
            s.glb(&src, 256).ok()
        }));
        let deps = src.deps();
        if let Ok(Some(glb)) = glb {
            return to_window(c, path, deps, &glb);
        }
        if let Err(e) = c.put(format!("{DRAWING}{path}"), &[], deps) {
            c.fail(e);
        }
        c.one_done();
    }
    tauri::ipc::Response::new(vec![])
}

/// Keep the picture the window drew of `path` (a data URL; empty when it has nothing to show).
#[tauri::command(async)]
pub fn cache_model_put(path: String, picture: String, state: State<AppState>) {
    let c = &state.cache;
    let Some(deps) = held(&c.drawing).remove(&path) else { return };
    if let Err(e) = c.put(format!("{DRAWING}{path}"), picture.as_bytes(), deps) {
        c.fail(e);
    }
    c.one_done();
}

/// The kept picture of a model (a data URL, empty when it has nothing to show), if there is one.
#[tauri::command(async)]
pub fn model_thumb_kept(path: String, state: State<AppState>) -> Option<String> {
    let v = super::view(&state).ok()?;
    let b = state.cache.get(&format!("{DRAWING}{path}"), v.layers(), &|p| super::edited(&v, p))?;
    String::from_utf8(b).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_vpk::VpkArchive;
    use std::time::Instant;

    fn vpk(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> VpkArchive {
        let p = dir.join(name);
        let files: Vec<(String, Vec<u8>)> = files.iter().map(|(a, b)| (a.to_string(), b.to_vec())).collect();
        s2_vpk::write_vpk(&p, &files).unwrap();
        VpkArchive::open(&p).unwrap()
    }
    fn cache_in(dir: &Path) -> Cache {
        let c = Cache::default();
        *c.config.lock().unwrap() = Some(Config { mode: Some("all".into()), folder: Some(dir.to_path_buf()) });
        c
    }
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_test_ignores_the_cache_folder_of_the_shell() {
        assert_eq!(moved_to(Some("C:/Users/me/AppData/Local/Deadforge".into())), None);
    }

    #[test]
    fn keeps_items_and_notices_changes() {
        let d = scratch("df_cache_test");
        let none = |_: &str| false;
        let game = || vpk(&d, "game_dir.vpk", &[("a/x.vtex_c", b"one"), ("a/y.vtex_c", b"two")]);
        let l = Arc::new(Layers::new(game(), None));
        let c = cache_in(&d);
        c.open_writer().unwrap();
        let src = Recorder::new(&l);
        src.resolve("a/x.vtex_c");
        src.resolve("a/gone.vtex_c");
        src.list_files("a", ".vtex_c");
        c.put("k".into(), b"hello", src.deps()).unwrap();
        c.put("p".into(), b"plain", vec![]).unwrap();
        assert_eq!(c.get("k", &l, &none).unwrap(), b"hello");
        assert!(c.get("k", &l, &|p| p == "a/x.vtex_c").is_none(), "an edited file");
        assert!(cache_in(&d).open_writer().is_err(), "a second window");
        *c.writer.lock().unwrap() = None;

        // A crash in the middle of a line, then more items.
        File::options().append(true).open(d.join("game cache/index.txt")).unwrap().write_all(b"{\"k\":\"br").unwrap();
        let c = cache_in(&d);
        c.open_writer().unwrap();
        c.put("z".into(), b"more", vec![]).unwrap();
        *c.writer.lock().unwrap() = None;
        let c = cache_in(&d);
        for (k, v) in [("k", "hello"), ("p", "plain"), ("z", "more")] {
            assert_eq!(c.get(k, &l, &none).unwrap(), v.as_bytes());
        }
        // A mod that replaces the file, adds the missing one, or adds one to the folder.
        for f in ["a/x.vtex_c", "a/gone.vtex_c", "a/new.vtex_c"] {
            let l = Arc::new(Layers::new(vpk(&d, "mod_dir.vpk", &[(f, b"mod")]), Some(game())));
            assert!(c.get("k", &l, &none).is_none(), "{f}");
            assert!(c.get("p", &l, &none).is_some());
        }
        // What an older version kept is made again.
        let old = ["t:a/x.vtex_c", "m:a/x.vmdl_c", "d:a/x.vmdl_c", "i:00", "m2:a/x.vmdl_c", "d2:a/x.vmdl_c", "i2:00", "m3:a/x.vmdl_c", "d3:a/x.vmdl_c"];
        c.open_writer().unwrap();
        for k in old {
            c.put(k.into(), b"old", vec![]).unwrap();
        }
        *c.writer.lock().unwrap() = None;
        let c = cache_in(&d);
        assert!(old.iter().all(|k| c.get(k, &l, &none).is_none()) && c.get("p", &l, &none).is_some());
        assert_eq!(c.missing(&l, true).0.len(), 2);
        wipe(&c).unwrap();
        assert!(!d.join("game cache").exists());
    }

    #[test]
    fn a_stop_waits_until_the_filling_has_ended() {
        let d = scratch("df_cache_stop");
        // A model only the window can draw, and there is none: without a stop this never ends.
        let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model")]), None));
        let c = cache_in(&d);
        c.open_writer().unwrap();
        *held(&c.running) = true;
        let (told, tell) = std::sync::mpsc::channel();
        let told = Mutex::new(told);
        std::thread::scope(|s| {
            s.spawn(|| {
                let _filling = Filling(&c);
                c.fill(&l, false, &|| {
                    let _ = held(&told).send(());
                });
            });
            tell.recv().unwrap();
            halt(&c);
            assert!(!*held(&c.running) && held(&c.writer).is_none());
        });
        assert_eq!((c.done.load(Relaxed), c.total.load(Relaxed)), (0, 1));
        drop(l);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_stop_while_the_filling_starts_is_not_lost() {
        let d = scratch("df_cache_early_stop");
        // Without a stop this never ends: only the window can draw the model.
        let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model")]), None));
        let c = cache_in(&d);
        assert!(c.begin() && !c.begin());
        std::thread::scope(|s| {
            let stopping = s.spawn(|| {
                let t = Instant::now();
                halt(&c);
                t.elapsed()
            });
            while !c.stop.load(Relaxed) {
                std::thread::yield_now();
            }
            // The game is open only now.
            c.open_writer().unwrap();
            let filling = Filling(&c);
            c.fill(&l, false, &|| {});
            drop(filling);
            assert!(stopping.join().unwrap() < Duration::from_secs(30));
        });
        assert!(c.begin() && !c.stop.load(Relaxed), "it can start again");
        drop((c, l));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_tidy_that_fails_leaves_the_cache_as_it_was() {
        let d = scratch("df_cache_tidy");
        let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a", b"one")]), None));
        let get = |c: &Cache| c.get("k", &l, &|_| false);
        let c = cache_in(&d);
        c.open_writer().unwrap();
        c.put("k".into(), b"hello", vec![]).unwrap();
        *held(&c.writer) = None;
        // Mostly old data, so it is to be tidied.
        let folder = d.join("game cache");
        File::options().write(true).open(folder.join("data.bin")).unwrap().set_len(60 << 20).unwrap();
        for blocked in ["data.new", "index.new"] {
            std::fs::create_dir(folder.join(blocked)).unwrap();
            let c = cache_in(&d);
            let e = c.open_writer().unwrap_err();
            assert!(e.starts_with("could not tidy the cache"), "{e}");
            assert_eq!(get(&c).unwrap(), b"hello");
            std::fs::remove_dir(folder.join(blocked)).unwrap();
            assert!(!folder.join("data.new").exists() && !folder.join("index.new").exists());
        }
        // The next time it goes through.
        let c = cache_in(&d);
        c.open_writer().unwrap();
        assert_eq!((get(&c).unwrap(), std::fs::metadata(folder.join("data.bin")).unwrap().len()), (b"hello".to_vec(), 5));
        drop(c);
        let c = cache_in(&d);
        assert_eq!(get(&c).unwrap(), b"hello");
        drop((c, l));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nothing_is_written_after_a_failed_write() {
        let d = scratch("df_cache_full");
        let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a", b"one")]), None));
        let get = |c: &Cache, k: &str| c.get(k, &l, &|_| false);
        let c = cache_in(&d);
        c.open_writer().unwrap();
        c.put("before".into(), b"here", vec![]).unwrap();
        // The bytes go in, the line of the index does not.
        held(&c.writer).as_mut().unwrap().index = File::open(d.join("game cache/index.txt")).unwrap();
        let e = c.put("cut".into(), b"half", vec![]).unwrap_err();
        assert!(e.starts_with("could not write the cache"), "{e}");
        assert_eq!(c.put("after".into(), b"lost", vec![]).unwrap_err(), "stopped");
        assert_eq!(held(&c.error).as_ref(), Some(&e), "the reason stays");
        let c = cache_in(&d);
        c.open_writer().unwrap();
        c.put("next".into(), b"right", vec![]).unwrap();
        assert_eq!((get(&c, "before").unwrap(), get(&c, "next").unwrap()), (b"here".to_vec(), b"right".to_vec()));
        assert!(get(&c, "cut").is_none() && get(&c, "after").is_none());
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Small pictures made the quick way look like the ones made from the full texture.
    /// `DF_GAME=1`, reads the game.
    #[test]
    fn quick_pictures_look_the_same() {
        if std::env::var_os("DF_GAME").is_none() {
            return;
        }
        let v = VpkArchive::open(super::super::extra::game_pak().unwrap()).unwrap();
        let l = Arc::new(Layers::new(v, None));
        let (mut quick, mut slow, mut n, mut off) = (0f64, 0f64, 0, vec![]);
        for p in l.top().entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vtex_c")).step_by(61) {
            let b = l.read(p).unwrap();
            let t = Instant::now();
            let a = dl_preview::texture_small(&b, 256, opaque(p));
            quick += t.elapsed().as_secs_f64();
            let t = Instant::now();
            let z = if opaque(p) { dl_preview::texture_to_png_opaque(&b, 256) } else { dl_preview::texture_to_png(&b, 256) };
            slow += t.elapsed().as_secs_f64();
            let (Ok((a, _)), Ok(z)) = (a, z) else { continue };
            assert_eq!((a.source_width, a.source_height), (z.source_width, z.source_height), "{p}");
            let d = dl_preview::picture_difference(&a.png, &z.png).unwrap();
            n += 1;
            if d > 6.0 {
                if let Some(dir) = std::env::var_os("DF_DUMP").map(PathBuf::from) {
                    std::fs::write(dir.join(format!("{}_quick.png", off.len())), &a.png).unwrap();
                    std::fs::write(dir.join(format!("{}_full.png", off.len())), &z.png).unwrap();
                }
                off.push((d, p.to_owned()));
            }
        }
        off.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!(
            "{n} pictures, quick {:.1} ms, full {:.1} ms, {} differ: {:?}",
            quick / n as f64 * 1e3,
            slow / n as f64 * 1e3,
            off.len(),
            &off[..off.len().min(8)]
        );
        assert!(off.len() * 50 < n, "too many look different");
    }

    /// The whole game, or every `DF_CACHE_STEP`th file of it, into the folder `DF_CACHE_FILL`.
    #[test]
    fn fills_from_the_game() {
        let Some(dir) = std::env::var_os("DF_CACHE_FILL").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let v = VpkArchive::open(super::super::extra::game_pak().unwrap()).unwrap();
        let l = Arc::new(Layers::new(v, None));
        let c = cache_in(&dir);
        c.open_writer().unwrap();
        let t = Instant::now();
        let (pics, _, models) = c.missing(&l, true);
        println!("{} pictures and {} models missing ({:?} to see)", pics.len(), models.len(), t.elapsed());
        let step: usize = std::env::var("DF_CACHE_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        for (what, list) in [("pictures", &pics), ("models", &models)] {
            let t = Instant::now();
            let from = c.writer.lock().unwrap().as_ref().unwrap().end;
            let next = AtomicUsize::new(0);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        step_back();
                        while let Some(p) = list.get(next.fetch_add(step, Relaxed)) {
                            if what == "models" { c.make_model(&l, p) } else { c.make_picture(&l, p) }.unwrap();
                        }
                    });
                }
            });
            let end = c.writer.lock().unwrap().as_ref().unwrap().end;
            println!("{what}: {:.2} GB in {:?}", (end - from) as f64 / 1e9, t.elapsed());
        }
        let (mut ok, mut empty, mut live, mut kept, mut worst) = (0, 0, 0f64, 0f64, 0f64);
        for p in l.top().entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vmdl_c")).step_by(97) {
            if c.fresh(&format!("{MODEL}{p}"), &l, &|_| false).is_none() {
                continue;
            }
            let t = Instant::now();
            let Some((sum, glb)) = c.model(p, &l, &|_| false) else {
                empty += 1;
                continue;
            };
            let k = t.elapsed().as_secs_f64();
            (kept, worst) = (kept + k, worst.max(k));
            let t = Instant::now();
            let src = VpkResolver(View::new(l.clone()));
            let s = ModelSession::open(&l.read(p).unwrap(), p, &src).unwrap();
            let (sum2, glb2) = (s.summary(&src), s.glb(&src, 1024).unwrap());
            live += t.elapsed().as_secs_f64();
            assert_eq!(serde_json::to_string(&sum).unwrap(), serde_json::to_string(&sum2).unwrap(), "{p}");
            assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
            assert!(glb.len() <= glb2.len() + 4096, "{p}: {} {}", glb.len(), glb2.len());
            ok += 1;
        }
        println!(
            "{ok} models checked, {empty} empty; made live {:.0} ms, kept {:.1} ms (slowest {:.0} ms)",
            live / ok as f64 * 1e3,
            kept / ok as f64 * 1e3,
            worst * 1e3
        );
    }
}
