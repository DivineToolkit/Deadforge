//! Pictures and ready-made models of the whole game, kept on disk so they show at once.
//!
//! Each item is kept with the game files it was made from and their checksums. It is only used
//! when those files are still the same, so a game update, a mod that replaces one of them or an
//! edit never shows an old picture.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs::File;
use std::io::Write;
use std::ops::ControlFlow;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

use dl_workspace::View;
use s2_vpk::{Layers, Origin};
use serde::{Deserialize, Serialize};

use crate::{glb_pack, FileResolver, ModelSession, ResourceSource, SessionSummary, SheetSequence};

mod load;
mod pace;
mod priority;
mod store;
#[cfg(test)]
mod tests;
use load::Load;
use pace::{Kinds, Pace, Rate, TimeLeft, DRAWINGS, MODELS, PICTURES};
use priority::{Thread, Workers};
use store::{Deps, Store, Writer};

/// Width, height, the texture's own width and height, and its sprite frames.
pub type PicMeta = (u32, u32, u32, u32, Option<Vec<SheetSequence>>);

/// What a picture's name starts with. `t:` was used while the frames had no times.
const PICTURE: &str = "t2:";
/// A model, the drawing of one, and a picture on one.
const MODEL: &str = "m16:";
const DRAWING: &str = "d14:";
const IMAGE: &str = "i3:";

#[derive(Debug)]
pub enum CacheError {
    Write(std::io::Error),
    Tidy(std::io::Error),
    /// The file or folder, and what went wrong with it.
    File(String, std::io::Error),
    Io(std::io::Error),
    Json(serde_json::Error),
    /// Another window has the files.
    Busy,
    Stopped,
    NoFolder,
    /// The new folder takes no files.
    NoWriting(std::io::Error),
    /// Bytes needed on the drive of the new folder, and those that are there.
    NoRoom(u64, u64),
    /// The folder is changed, but the old files are still there.
    Left(Box<CacheError>),
}

impl CacheError {
    fn file(what: impl fmt::Display, e: std::io::Error) -> Self {
        CacheError::File(what.to_string(), e)
    }
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CacheError::Write(e) => write!(f, "could not write the cache: {e}"),
            CacheError::Tidy(e) => write!(f, "could not tidy the cache: {e}"),
            CacheError::File(what, e) => write!(f, "{what}: {e}"),
            CacheError::Io(e) => write!(f, "{e}"),
            CacheError::Json(e) => write!(f, "{e}"),
            CacheError::Busy => write!(f, "another Deadforge window is already doing this"),
            CacheError::Stopped => write!(f, "stopped"),
            CacheError::NoFolder => write!(f, "that folder is not there"),
            CacheError::NoWriting(e) => write!(f, "Deadforge cannot write to that folder, so nothing was changed: {e}"),
            CacheError::NoRoom(needed, free) => {
                let gb = |b: &u64| *b as f64 / 1e9;
                write!(f, "there is not enough space on that drive, so nothing was changed: the preload needs {:.1} GB there with some to spare, and there are {:.1} GB", gb(needed), gb(free))
            }
            CacheError::Left(e) => write!(f, "the folder is changed, but the old files could not be deleted: {e}"),
        }
    }
}

impl std::error::Error for CacheError {}

impl From<std::io::Error> for CacheError {
    fn from(e: std::io::Error) -> Self {
        CacheError::Io(e)
    }
}

impl From<serde_json::Error> for CacheError {
    fn from(e: serde_json::Error) -> Self {
        CacheError::Json(e)
    }
}

/// The texture a compiled material shows.
type ColorTexture = fn(&[u8]) -> Option<String>;

/// What the cache asks the app for.
#[derive(Clone, Copy)]
pub struct Host {
    /// The folder of its settings.
    pub settings: fn() -> PathBuf,
    /// The folder it is in when the user picked none.
    pub folder: fn() -> PathBuf,
    pub color_texture: ColorTexture,
}

/// What the user wants kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheMode {
    Off,
    Pictures,
    All,
}

/// The room to have for it, with some to spare: as the page asks for.
fn needed(mode: Option<CacheMode>) -> u64 {
    match mode {
        Some(CacheMode::All) => 3_200_000_000,
        Some(CacheMode::Pictures) => 1_210_000_000,
        Some(CacheMode::Off) | None => 0,
    }
}

/// Where it goes when the user picks `folder`, which can be one that was made for it.
fn home_in(folder: &Path) -> PathBuf {
    let named = |p: &Path, name: &str| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
    match folder.parent() {
        _ if named(folder, "Deadforge") => folder.to_owned(),
        Some(up) if named(folder, "game cache") && named(up, "Deadforge") => up.to_owned(),
        _ => folder.join("Deadforge"),
    }
}

/// A word this version does not know counts as not asked yet, and the folder stays.
fn known<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<CacheMode>, D::Error> {
    let word = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(word).ok())
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Config {
    /// Missing: not asked yet.
    #[serde(default, deserialize_with = "known")]
    mode: Option<CacheMode>,
    /// The folder it is in, when the user picked one.
    folder: Option<PathBuf>,
    /// That folder was not there before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ours: bool,
    /// The user paused it: it goes on only when asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    paused: bool,
    /// What was done, and of how many, when it was paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    counted: Option<(usize, usize)>,
}

impl Config {
    fn pause(&mut self, (done, total): (usize, usize)) {
        self.paused = true;
        self.counted = (total > 0).then_some((done, total));
    }
    fn go_on(&mut self) {
        self.paused = false;
        self.counted = None;
    }
}

pub struct Cache {
    host: Host,
    config: Mutex<Option<Config>>,
    store: RwLock<Store>,
    loaded: Mutex<bool>,
    writer: Mutex<Option<Writer>>,
    /// Being filled right now.
    running: Mutex<bool>,
    /// Rung with `running` when that ends, when it should stop, and when the last item is done.
    bell: Condvar,
    stop: AtomicBool,
    workers: Workers,
    done: AtomicUsize,
    total: AtomicUsize,
    /// Of the kinds, what this filling has made.
    made: [AtomicUsize; 3],
    speed: Mutex<Speed>,
    error: Mutex<Option<String>>,
    /// Models still to be drawn (the window does that, it has the graphics card), and what the
    /// ones it is drawing were made from.
    to_draw: Mutex<VecDeque<String>>,
    drawing: Mutex<HashMap<String, Deps>>,
    game: Mutex<Option<Arc<Layers>>>,
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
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

/// A checksum that stays the same between versions (names pictures by what is in them).
pub fn fnv(b: &[u8]) -> u64 {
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
struct Recorder<'a> {
    files: View,
    /// Once set nothing more is read, so what is being made ends soon and is not kept.
    stop: Option<&'a AtomicBool>,
    seen: Mutex<BTreeMap<String, u32>>,
    /// A file was not what its archive lists: the game was updated meanwhile.
    torn: AtomicBool,
}

impl<'a> Recorder<'a> {
    fn new(l: &Arc<Layers>) -> Self {
        Self { files: View::new(l.clone()), stop: None, seen: Default::default(), torn: Default::default() }
    }
    fn until(l: &Arc<Layers>, stop: &'a AtomicBool) -> Self {
        Self { stop: Some(stop), ..Self::new(l) }
    }
    fn note(&self, path: &str) {
        if !held(&self.seen).contains_key(path) {
            let c = checksum(self.files.layers(), path);
            held(&self.seen).insert(path.to_string(), c);
        }
    }
    /// Whether to leave off here; what is being made is then not kept.
    fn stopped(&self) -> bool {
        let stop = self.stop.is_some_and(|s| s.load(Relaxed));
        if stop {
            self.torn.store(true, Relaxed);
        }
        stop
    }
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if self.stopped() {
            return None;
        }
        let l = self.files.layers();
        let (from, entry) = l.get(path)?;
        let pack = match from {
            Origin::Mod => l.top(),
            Origin::Game => l.base()?,
        };
        pack.read_verified(entry).inspect_err(|_| self.torn.store(true, Relaxed)).ok()
    }
    /// `None` when what was made of the files must not be kept.
    fn deps(self) -> Option<Deps> {
        let seen = self.seen.into_inner().unwrap_or_else(PoisonError::into_inner);
        (!self.torn.into_inner()).then(|| seen.into_iter().collect())
    }
}

impl FileResolver for Recorder<'_> {
    fn resolve(&self, path: &str) -> Option<Vec<u8>> {
        self.note(path);
        self.read(path)
    }
}

impl ResourceSource for Recorder<'_> {
    fn list_files(&self, dir: &str, suffix: &str) -> Vec<String> {
        self.note(&format!("L:{dir}|{suffix}"));
        self.files.list_files(dir, suffix)
    }
    fn contains(&self, path: &str) -> bool {
        self.note(path);
        self.files.contains(path)
    }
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

fn image_name(p: &glb_pack::Picture) -> String {
    format!("{IMAGE}{:016x}{:08x}{:x}{}", fnv(p.png), crc32fast::hash(p.png), p.png.len(), u8::from(p.alpha))
}

/// Whether `key` is there and was made from the files as they are now.
fn is_fresh(s: &Store, key: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> bool {
    s.deps(key).is_some_and(|deps| deps.iter().all(|(p, c)| checksum(l, p) == *c && !edited(p)))
}

/// A kept model's details, its mesh and what it was made from.
fn model_in(s: &Store, path: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<(SessionSummary, Vec<u8>, Deps)> {
    let key = format!("{MODEL}{path}");
    if !is_fresh(s, &key, l, edited) {
        return None;
    }
    let b = s.bytes(&key)?;
    let (summary, packed) = cut_head(&b)?;
    Some((summary, glb_pack::join(packed, |name| s.bytes(name))?, s.deps(&key)?.clone()))
}

/// How fast a filling goes.
#[derive(Clone, Copy, Default)]
struct Speed {
    time: Option<TimeLeft>,
    a_minute: Option<Rate>,
    busy: bool,
}

/// How a filling ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    Stopped,
    Failed(String),
}

#[derive(Serialize, Clone)]
pub struct CacheInfo {
    /// `null` when the user was not asked yet.
    mode: Option<CacheMode>,
    folder: String,
    /// Bytes it takes now, and bytes free on that drive.
    bytes: u64,
    free: Option<u64>,
    /// Whether the game was found.
    game: bool,
    running: bool,
    done: usize,
    total: usize,
    /// `null` while that is being worked out.
    time: Option<TimeLeft>,
    /// How fast what takes longest goes now.
    a_minute: Option<Rate>,
    /// Other programs have most of the processor.
    busy: bool,
    error: Option<String>,
}

/// A model for the window to draw.
pub struct ToDraw {
    pub path: String,
    pub glb: Vec<u8>,
}

impl Cache {
    pub fn new(host: Host) -> Self {
        Cache {
            host,
            config: Default::default(),
            store: Default::default(),
            loaded: Default::default(),
            writer: Default::default(),
            running: Default::default(),
            bell: Default::default(),
            stop: Default::default(),
            workers: Default::default(),
            done: Default::default(),
            total: Default::default(),
            made: Default::default(),
            speed: Default::default(),
            error: Default::default(),
            to_draw: Default::default(),
            drawing: Default::default(),
            game: Default::default(),
        }
    }

    fn config(&self) -> Config {
        let read = || std::fs::read((self.host.settings)().join("cache.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        held(&self.config).get_or_insert_with(|| read().unwrap_or_default()).clone()
    }

    fn set_config(&self, f: impl FnOnce(&mut Config)) -> Result<(), CacheError> {
        let mut c = self.config();
        f(&mut c);
        let dir = (self.host.settings)();
        std::fs::create_dir_all(&dir)?;
        // Beside it first: one cut short would lose the choice and the folder.
        let part = dir.join("cache.json.part");
        let mut f = std::fs::File::create(&part)?;
        f.write_all(&serde_json::to_vec_pretty(&c)?)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&part, dir.join("cache.json"))?;
        *held(&self.config) = Some(c);
        Ok(())
    }

    fn dir(&self) -> PathBuf {
        self.config().folder.unwrap_or_else(self.host.folder).join("game cache")
    }

    /// `game`: whether the game was found.
    pub fn info(&self, game: bool) -> CacheInfo {
        let dir = self.dir();
        let mode = self.config().mode;
        let (done, total) = self.counts();
        let speed = *held(&self.speed);
        CacheInfo {
            mode,
            bytes: store::size(&dir),
            free: store::free_space(&dir),
            folder: dir.display().to_string(),
            game,
            running: *held(&self.running),
            done,
            total,
            time: speed.time,
            a_minute: speed.a_minute,
            busy: speed.busy,
            error: held(&self.error).clone(),
        }
    }

    /// How many are done, and of how many. 0 of 0 until they are counted.
    fn counts(&self) -> (usize, usize) {
        let config = self.config();
        match self.total.load(Relaxed) {
            // After a delete the workers may still be ending.
            _ if config.mode == Some(CacheMode::Off) => (0, 0),
            0 => config.counted.unwrap_or_default(),
            total => (self.done.load(Relaxed), total),
        }
    }

    /// Choose what to keep. `Off` ends a filling; what is made stays and is still used.
    pub fn choose(&self, mode: CacheMode) -> Result<(), CacheError> {
        let off = mode == CacheMode::Off;
        // Also when the choice cannot be saved.
        if off {
            self.ask_stop();
        }
        let saved = self.set_config(|c| {
            c.mode = Some(mode);
            if off {
                c.go_on();
            }
        });
        if off {
            self.halt();
        }
        saved
    }

    /// Read the index, once.
    fn load(&self) {
        let mut loaded = held(&self.loaded);
        if !*loaded {
            *loaded = true;
            *writing(&self.store) = Store::read(&self.dir());
        }
    }

    /// An item, unless it is old. Empty: making it failed, so there is nothing to show.
    fn get(&self, key: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<Vec<u8>> {
        self.load();
        // One lock for both: a tidy in between would move the bytes.
        let s = reading(&self.store);
        is_fresh(&s, key, l, edited).then(|| s.bytes(key))?
    }

    /// A texture's (or a material's) small picture: a PNG or a JPEG.
    pub fn picture(&self, path: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<(PicMeta, Vec<u8>)> {
        let mut b = self.get(&format!("{PICTURE}{path}"), l, edited)?;
        let (meta, img) = cut_head(&b)?;
        let head = b.len() - img.len();
        b.drain(..head);
        Some((meta, b))
    }

    /// A model's details and its textured mesh.
    pub fn model(&self, path: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<(SessionSummary, Vec<u8>)> {
        self.load();
        model_in(&reading(&self.store), path, l, edited).map(|(summary, glb, _)| (summary, glb))
    }

    /// The picture the window drew of a model (a data URL, empty when it has nothing to show).
    pub fn drawing(&self, path: &str, l: &Arc<Layers>, edited: &dyn Fn(&str) -> bool) -> Option<String> {
        String::from_utf8(self.get(&format!("{DRAWING}{path}"), l, edited)?).ok()
    }

    fn put(&self, key: String, bytes: &[u8], deps: Deps) -> Result<(), CacheError> {
        let mut writer = held(&self.writer);
        let w = writer.as_mut().ok_or(CacheError::Stopped)?;
        match w.write(&key, bytes, &deps) {
            Ok((at, n)) => {
                writing(&self.store).add(key, at, n, deps);
                Ok(())
            }
            Err(e) => {
                // The files may hold part of it, so nothing more is written after it.
                *writer = None;
                self.fail(&e);
                Err(e)
            }
        }
    }

    /// Keeps what was made from the files `src` read, empty when that failed.
    fn put_made(&self, key: String, made: Option<Vec<u8>>, src: Recorder) -> Result<(), CacheError> {
        match src.deps() {
            Some(deps) => self.put(key, &made.unwrap_or_default(), deps),
            None if self.stop.load(Relaxed) => Err(CacheError::Stopped),
            None => Ok(()),
        }
    }

    /// Keep a picture of a model, named by what is in it, so models sharing it keep it once.
    fn put_picture(&self, p: &glb_pack::Picture, src: &Recorder) -> Option<(String, usize, bool)> {
        // A model can have dozens, and each takes a while.
        if src.stopped() {
            return None;
        }
        let name = image_name(p);
        let kept = reading(&self.store).bytes(&name);
        if let Some(b) = kept {
            return Some(glb_pack::stored(name, &b));
        }
        let b = glb_pack::shrink(p);
        self.put(name.clone(), &b, Vec::new()).ok()?;
        Some(glb_pack::stored(name, &b))
    }

    /// Open the files for writing.
    fn open_writer(&self) -> Result<(), CacheError> {
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|e| CacheError::file(dir.display(), e))?;
        let lock = store::lock(&dir)?;
        // Another window may have filled it since this one read the index.
        *held(&self.loaded) = false;
        self.load();
        let w = Writer::open(&dir, &mut writing(&self.store), lock)?;
        *held(&self.writer) = Some(w);
        Ok(())
    }

    fn make_picture(&self, l: &Arc<Layers>, path: &str) -> Result<(), CacheError> {
        let src = Recorder::until(l, &self.stop);
        let made = (|| {
            let mut bytes = src.resolve(path)?;
            if path.ends_with(".vmat_c") {
                bytes = src.resolve(&(self.host.color_texture)(&bytes)?)?;
            }
            let (p, _) = crate::texture_small(&bytes, 256, opaque(path)).ok()?;
            let meta: PicMeta = (p.width, p.height, p.source_width, p.source_height, crate::sprite_sheet(&bytes));
            with_head(&meta, &p.png)
        })();
        self.put_made(format!("{PICTURE}{path}"), made, src)
    }

    fn make_model(&self, l: &Arc<Layers>, path: &str) -> Result<(), CacheError> {
        let src = Recorder::until(l, &self.stop);
        let made = (|| {
            let s = ModelSession::open_with(&src.resolve(path)?, path, &src, Some(dl_vfx::PARALLEL_MAX_HEAP)).ok()?;
            let glb = s.glb(&src, 1024).ok()?;
            with_head(&s.summary(&src), &glb_pack::split(&glb, |p| self.put_picture(p, &src))?)
        })();
        self.put_made(format!("{MODEL}{path}"), made, src)
    }

    fn fail(&self, e: &CacheError) {
        if !self.stop.swap(true, Relaxed) {
            *held(&self.error) = Some(e.to_string());
        }
        self.ask_stop();
    }

    /// Asks the workers to end, and lets them at the processor so they get to it on a busy computer.
    fn ask_stop(&self) {
        self.stop.store(true, Relaxed);
        self.workers.hurry();
        self.bell.notify_all();
    }

    fn one_done(&self, kind: usize) {
        self.made[kind].fetch_add(1, Relaxed);
        self.done.fetch_add(1, Relaxed);
        if self.over() {
            self.bell.notify_all();
        }
    }

    fn all_done(&self) -> bool {
        self.done.load(Relaxed) >= self.total.load(Relaxed)
    }

    fn over(&self) -> bool {
        self.stop.load(Relaxed) || self.all_done()
    }

    /// Says that a filling runs, unless one does already; one that is stopping is waited for. A stop from here on ends it.
    fn begin(self: &Arc<Self>) -> Option<Running> {
        let stopping = |running: &mut bool| *running && self.stop.load(Relaxed);
        let waited = self.bell.wait_timeout_while(held(&self.running), Duration::from_secs(60), stopping);
        let (mut running, _) = waited.unwrap_or_else(PoisonError::into_inner);
        if *running {
            return None;
        }
        *running = true;
        self.stop.store(false, Relaxed);
        Some(Running(self.clone()))
    }

    /// Whether the models are kept too. `None` when the user wants no cache.
    fn all(&self) -> Option<bool> {
        match self.config().mode? {
            CacheMode::All => Some(true),
            CacheMode::Pictures => Some(false),
            CacheMode::Off => None,
        }
    }

    /// Whether the user paused it, maybe before a restart.
    pub fn is_paused(&self) -> bool {
        self.config().paused
    }

    /// Stops the filling until the user asks for it again.
    pub fn pause(&self) -> Result<(), CacheError> {
        let ran = *held(&self.running);
        self.ask_stop();
        let left = || self.total.load(Relaxed) == 0 || !self.all_done();
        // Before the wait: the app may be closed during it.
        if ran && left() {
            let counts = self.counts();
            drop(self.set_config(|c| c.pause(counts)));
        }
        self.halt();
        // The last piece may have been made meanwhile, or the write failed.
        if ran && self.all().is_some() && self.is_paused() != left() {
            let counts = self.counts();
            self.set_config(|c| if left() { c.pause(counts) } else { c.go_on() })?;
        }
        Ok(())
    }

    /// Counts what is done and what is left, and makes nothing.
    pub fn count(&self, l: &Arc<Layers>) {
        let Some(all) = self.all() else { return };
        self.load();
        let (pics, draw, models) = self.missing(l, all);
        let every = every_item(l, all);
        let running = held(&self.running);
        // A filling counts for itself.
        if !*running && self.all() == Some(all) {
            self.done.store(every - (pics.len() + draw.len() + models.len()), Relaxed);
            self.total.store(every, Relaxed);
        }
    }

    /// Gets ready to make what is missing, with the game that `open` gives. `None` when the user
    /// wants no cache, or when it is being filled already.
    pub fn start<E: From<CacheError>>(self: &Arc<Self>, open: impl FnOnce() -> Result<Arc<Layers>, E>) -> Result<Option<Filling>, E> {
        let Some(all) = self.all() else { return Ok(None) };
        if self.is_paused() {
            self.set_config(Config::go_on)?;
        }
        let Some(running) = self.begin() else { return Ok(None) };
        let game = open()?;
        self.done.store(0, Relaxed);
        self.total.store(0, Relaxed);
        *held(&self.error) = None;
        self.open_writer()?;
        *held(&self.game) = Some(game.clone());
        Ok(Some(Filling { running, game, all }))
    }

    /// Stops the filling and waits until it has ended. What is done stays.
    pub fn halt(&self) {
        let running = held(&self.running);
        self.ask_stop();
        drop(self.bell.wait_timeout_while(running, Duration::from_secs(60), |running| *running));
    }

    /// Stops the filling and takes its files, without a wait for what it is making: that is kept nowhere.
    fn take_writer(&self) -> Option<Writer> {
        let mut running = held(&self.running);
        self.ask_stop();
        loop {
            // None while it still starts, or ends.
            let writer = held(&self.writer).take();
            if writer.is_some() || !*running {
                return writer;
            }
            running = self.bell.wait_timeout(running, Duration::from_millis(20)).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Stops the filling, and takes the lock of the files in `dir` when there is such a folder.
    fn seize(&self, dir: &Path) -> Result<Option<File>, CacheError> {
        match self.take_writer().and_then(Writer::abandon) {
            None if dir.is_dir() => store::lock(dir).map(Some),
            lock => Ok(lock),
        }
    }

    /// Forgets what is kept, and deletes the files in `dir`, whose lock is `ours`.
    fn clear(&self, dir: &Path, ours: Option<File>) -> Result<(), CacheError> {
        *writing(&self.store) = Store::default();
        *held(&self.loaded) = false;
        store::delete(dir)?;
        drop(ours);
        let _ = std::fs::remove_file(dir.join("in_use"));
        let _ = std::fs::remove_dir(dir); // only when nothing else is in it
        Ok(())
    }

    fn wipe(&self) -> Result<(), CacheError> {
        let dir = self.dir();
        let ours = self.seize(&dir)?;
        self.clear(&dir, ours)?;
        // A filling that still ends goes by them.
        if !*held(&self.running) {
            self.done.store(0, Relaxed);
            self.total.store(0, Relaxed);
        }
        Ok(())
    }

    /// Delete everything kept, and don't make it again until asked.
    pub fn delete(&self) -> Result<(), CacheError> {
        self.wipe()?;
        self.set_config(|c| {
            c.mode = Some(CacheMode::Off);
            c.go_on();
        })
    }

    /// Whether `dir` takes files, and has room for `needed` bytes once the old ones are gone.
    fn check(&self, dir: &Path, needed: u64) -> Result<(), CacheError> {
        store::try_writing(dir).map_err(CacheError::NoWriting)?;
        let old = self.dir();
        let gone = if store::drive(&old) == store::drive(dir) { store::size(&old) } else { 0 };
        match store::free_space(dir).map(|free| free + gone + store::size(dir)) {
            Some(free) if free < needed => Err(CacheError::NoRoom(needed, free)),
            _ => Ok(()),
        }
    }

    /// Keep it in another folder (nothing = the usual place). What was in the old one is deleted, once the new one is set.
    pub fn move_to(&self, folder: Option<&Path>) -> Result<(), CacheError> {
        if folder.is_some_and(|f| !f.is_dir()) {
            return Err(CacheError::NoFolder);
        }
        let old = self.dir();
        let new = folder.map(home_in);
        let home = new.clone().unwrap_or_else(self.host.folder);
        // The one it is in may be picked by any of the folders down to its files.
        let picked = folder.map(|f| [f.to_owned(), f.join("game cache"), f.join("Deadforge").join("game cache")]);
        if picked.into_iter().flatten().chain([home.join("game cache")]).any(|f| store::place(&f) == store::place(&old)) {
            return Ok(());
        }
        self.check(&home.join("game cache"), needed(self.config().mode))?;
        self.halt();
        let (_, total) = self.counts();
        let before = self.config();
        let made = new.is_some() && !home.exists();
        let ours = self.seize(&old)?;
        self.set_config(|c| {
            c.folder = new;
            c.ours = made;
            c.counted = c.counted.map(|(_, total)| (0, total));
        })?;
        let cleared = self.clear(&old, ours);
        // Only when it is empty; one the user had stays.
        if let (true, Some(up)) = (before.ours || before.folder.is_none(), old.parent()) {
            let _ = std::fs::remove_dir(up);
        }
        // All of it is to be made again there.
        if !*held(&self.running) {
            self.done.store(0, Relaxed);
            self.total.store(total, Relaxed);
        }
        cleared.map_err(|e| CacheError::Left(Box::new(e)))
    }

    /// What is missing or old: pictures, models to draw, and models to keep ready.
    fn missing(&self, l: &Arc<Layers>, all: bool) -> (Vec<String>, Vec<String>, Vec<String>) {
        let s = reading(&self.store);
        let old = |kind: &str, p: &str| !is_fresh(&s, &format!("{kind}{p}"), l, &|_| false);
        let (mut pics, mut draw, mut models) = (vec![], vec![], vec![]);
        for e in l.top().entries() {
            let p = e.path();
            if p.ends_with(".vtex_c") || p.ends_with(".vmat_c") {
                if old(PICTURE, p) {
                    pics.push(p.to_owned());
                }
            } else if p.ends_with(".vmdl_c") {
                if old(DRAWING, p) {
                    draw.push(p.to_owned());
                }
                if all && old(MODEL, p) {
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
    fn fill(&self, l: &Arc<Layers>, all: bool, progress: Told) {
        let (pics, draw, models) = self.missing(l, all);
        let every = every_item(l, all);
        self.done.store(every - (pics.len() + draw.len() + models.len()), Relaxed);
        self.total.store(every, Relaxed);
        self.made.iter().for_each(|m| m.store(0, Relaxed));
        let todo: Kinds = [pics.len(), models.len(), draw.len()];
        // A model that is being made is drawn after that, from what was made: much quicker.
        let coming: HashSet<&String> = models.iter().collect();
        let (later, now): (Vec<_>, Vec<_>) = draw.into_iter().partition(|p| coming.contains(p));
        let later: HashSet<_> = later.into_iter().collect();
        *held(&self.to_draw) = now.into();
        self.tell(progress);
        let next = AtomicUsize::new(0);
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let (tell, told) = std::sync::mpsc::channel();
        let started = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..(cores * 2 / 3).clamp(1, 12) {
                let tell = tell.clone();
                let (pics, models, later, next) = (&pics, &models, &later, &next);
                s.spawn(move || {
                    let _ = tell.send(Thread::this());
                    drop(tell);
                    self.make(l, pics, models, later, next);
                });
            }
            drop(tell);
            self.workers.step_back(told.iter().collect(), &self.stop);
            // Report while it works, and wait for the models the window draws.
            let (mut pace, mut load) = (Pace::default(), Load::default());
            s.spawn(move || loop {
                let made: Kinds = std::array::from_fn(|k| self.made[k].load(Relaxed));
                if pace.look(started.elapsed(), made) {
                    let left = std::array::from_fn(|k| todo[k].saturating_sub(made[k]));
                    *held(&self.speed) = Speed { time: pace.time(left), a_minute: pace.rate(left), busy: load.look() };
                }
                drop(self.bell.wait_timeout_while(held(&self.running), Duration::from_millis(400), |_| !self.over()));
                self.tell(progress);
                if self.over() {
                    break;
                }
            });
        });
    }

    fn tell(&self, progress: Told) {
        if progress(self.done.load(Relaxed), self.total.load(Relaxed)).is_break() && !self.all_done() {
            self.ask_stop();
        }
    }

    /// One worker: takes the next picture or model until none is left.
    fn make(&self, l: &Arc<Layers>, pics: &[String], models: &[String], later: &HashSet<String>, next: &AtomicUsize) {
        while !self.stop.load(Relaxed) {
            let i = next.fetch_add(1, Relaxed);
            let model = i.checked_sub(pics.len()).map(|m| models.get(m));
            if model == Some(None) {
                break;
            }
            // One broken file must not end it all.
            let made = catch_unwind(AssertUnwindSafe(|| match model.flatten() {
                Some(p) => self.make_model(l, p),
                None => self.make_picture(l, &pics[i]),
            }));
            if let Some(p) = model.flatten().filter(|p| later.contains(*p)) {
                held(&self.to_draw).push_back(p.clone());
            }
            match made {
                Ok(Err(e)) => self.fail(&e),
                _ => self.one_done(if model.is_some() { MODELS } else { PICTURES }),
            }
        }
    }

    /// The next model the window should draw, or `None` when there is none waiting.
    pub fn next_to_draw(&self) -> Option<ToDraw> {
        let l = held(&self.game).clone()?;
        while !self.stop.load(Relaxed) {
            let path = held(&self.to_draw).pop_front()?;
            let kept = model_in(&reading(&self.store), &path, &l, &|_| false);
            if let Some((_, glb, deps)) = kept {
                return Some(self.hand_out(path, deps, glb));
            }
            let src = Recorder::new(&l);
            let glb = catch_unwind(AssertUnwindSafe(|| {
                let s = ModelSession::open(&src.resolve(&path)?, &path, &src).ok()?;
                s.glb(&src, 256).ok()
            }));
            let Some(deps) = src.deps() else {
                self.one_done(DRAWINGS);
                continue;
            };
            if let Ok(Some(glb)) = glb {
                return Some(self.hand_out(path, deps, glb));
            }
            self.keep_drawing(&path, "", deps);
        }
        None
    }

    fn hand_out(&self, path: String, deps: Deps, glb: Vec<u8>) -> ToDraw {
        held(&self.drawing).insert(path.clone(), deps);
        ToDraw { path, glb }
    }

    /// Keep the picture the window drew of `path` (a data URL; empty when it has nothing to show).
    pub fn put_drawing(&self, path: &str, picture: &str) {
        let deps = held(&self.drawing).remove(path);
        if let Some(deps) = deps {
            self.keep_drawing(path, picture, deps);
        }
    }

    fn keep_drawing(&self, path: &str, picture: &str, deps: Deps) {
        if let Err(e) = self.put(format!("{DRAWING}{path}"), picture.as_bytes(), deps) {
            self.fail(&e);
        }
        self.one_done(DRAWINGS);
    }
}

/// Hears how many items are done, and of how many. `Break` stops the filling.
type Told<'a> = &'a (dyn Fn(usize, usize) -> ControlFlow<()> + Sync);

/// How many items the cache keeps of a file.
fn items_of(path: &str, all: bool) -> usize {
    if path.ends_with(".vmdl_c") {
        1 + usize::from(all)
    } else {
        usize::from(path.ends_with(".vtex_c") || path.ends_with(".vmat_c"))
    }
}

fn every_item(l: &Layers, all: bool) -> usize {
    l.top().entries().iter().map(|e| items_of(e.path(), all)).sum()
}

/// The cache while it is filled; no longer so when dropped, after a panic too.
struct Running(Arc<Cache>);

impl Drop for Running {
    fn drop(&mut self) {
        let c = &self.0;
        held(&c.to_draw).clear();
        held(&c.drawing).clear();
        c.workers.clear();
        *held(&c.speed) = Speed::default();
        *held(&c.writer) = None;
        *held(&c.game) = None;
        *held(&c.running) = false;
        c.bell.notify_all();
    }
}

/// A filling that is ready to run.
pub struct Filling {
    running: Running,
    game: Arc<Layers>,
    all: bool,
}

impl Filling {
    /// Makes what is missing, until it is done, stopped or `progress` breaks it off.
    pub fn run(self, progress: Told) -> Ended {
        let c = self.running.0.clone();
        c.fill(&self.game, self.all, progress);
        let error = held(&c.error).clone();
        match error {
            Some(e) => Ended::Failed(e),
            None if c.all_done() => Ended::Done,
            None => Ended::Stopped,
        }
    }
}
