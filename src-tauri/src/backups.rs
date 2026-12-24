//! What a pack replaced in the addons folder (`.bak`, `.bak2`, ...), and which files there are this app's own packs.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use s2_vpk::{Layers, VpkArchive, VpkEntry};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{extra, held, is_pak_name, is_same_file, moves, open_archive, stamp, AppState, EditCounts, Stamp};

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
    list(pak).unwrap_or_default()
}

fn list(pak: &Path) -> std::io::Result<Vec<PathBuf>> {
    let start = format!("{}.bak", file_name(pak)).to_ascii_lowercase();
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

fn copying(pak: &Path) -> PathBuf {
    pak.with_file_name(format!("{}.{}.copying", file_name(pak), std::process::id()))
}

/// The same for a copy that goes to `pak` itself. No process has this number: they are multiples of 4.
fn copying_back(pak: &Path) -> PathBuf {
    pak.with_file_name(format!("{}.{}.copying", file_name(pak), std::process::id() | 1))
}

/// Copies `from` to `tmp`, down to the disk.
fn copy_whole(from: &Path, tmp: &Path) -> std::io::Result<()> {
    std::fs::copy(from, tmp)?;
    // A read-only copy can't be opened for this.
    std::fs::OpenOptions::new().write(true).open(tmp).map_or(Ok(()), |f| f.sync_all())
}

/// Deletes what a crash left half made; what is an hour old is not being made any more.
fn clean_up(dir: &Path) {
    let cut = |e: &std::fs::DirEntry| {
        let n = e.file_name().to_string_lossy().into_owned();
        // A pack being written, and the name of a backup before its copy has it.
        if n.strip_suffix(".writing_dir.vpk").is_some_and(|p| is_pak_name(&format!("{p}_dir.vpk"))) {
            return true;
        }
        if n.rsplit_once(".bak").is_some_and(|(p, _)| is_pak_name(p)) {
            return e.metadata().is_ok_and(|m| m.is_file() && m.len() == 0);
        }
        let mut it = n.rsplitn(3, '.');
        let (end, id, pak) = (it.next(), it.next(), it.next());
        end == Some("copying") && id.is_some_and(|i| i.parse::<u32>().is_ok()) && pak.is_some_and(is_pak_name)
    };
    let touched = |m: std::fs::Metadata| Some(m.created().ok()?.max(m.modified().ok()?));
    let old = |e: &std::fs::DirEntry| e.metadata().ok().and_then(touched).is_some_and(|t| now() > ms(t) + 3_600_000);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| cut(e) && old(e)) {
        let _ = std::fs::remove_file(e.path());
    }
}

/// Puts a copy of `from` in place of `to`, which was `seen`; one cut short never has the name.
fn copy_over(from: &Path, to: &Path, seen: Stamp, late: &mut Vec<PathBuf>) -> Result<(), String> {
    let tmp = copying_back(to);
    let copied = copy_whole(from, &tmp).map_err(|e| e.to_string()).and_then(|()| {
        #[cfg(test)]
        super::seams::before_rename();
        put_over(&tmp, to, seen, late)
    });
    copied.inspect_err(|_| drop(std::fs::remove_file(&tmp)))
}

/// Copies `pak` to its first free backup name from number `n` on; one cut short never has such a name.
fn copy_to_free(pak: &Path, n: u32) -> std::io::Result<PathBuf> {
    let tmp = copying(pak);
    let named = copy_whole(pak, &tmp).and_then(|()| moves::move_to_free(&tmp, (n..).map(|n| named(pak, n))));
    named.inspect_err(|_| drop(std::fs::remove_file(&tmp)))
}

/// A copy of the file at `pak`: the one there is with the same bytes, or a new one, which is recorded.
pub fn keep(pak: &Path) -> Result<PathBuf, String> {
    let fail = |e: std::io::Error| format!("could not keep a copy of {}: {e}", file_name(pak));
    clean_up(pak.parent().unwrap_or(pak));
    let there = list(pak).map_err(fail)?;
    if let Some(b) = there.iter().rev().find(|b| same_bytes(pak, b).unwrap_or(false)) {
        return Ok(b.clone());
    }
    let new = copy_to_free(pak, next_no(&there)).map_err(fail)?;
    if let Some(content) = content_at(&new) {
        // One that could not be recorded is never deleted.
        let _ = Packs::change(pak, |all| {
            all.kept.retain(|p, _| Path::new(p).is_file());
            all.kept.insert(place(&new), content);
        });
    }
    Ok(new)
}

/// The number after the newest of these backups, so the numbers stay in the order of age.
fn next_no(there: &[PathBuf]) -> u32 {
    there.last().map_or(0, |p| file_name(p).rsplit(".bak").next().and_then(|n| n.parse().ok()).unwrap_or(1)) + 1
}

/// Moves `new` to `pak`, in place of the file that was `seen` there. What another program put there since is kept, and named in `late`.
pub fn put_over(new: &Path, pak: &Path, seen: Stamp, late: &mut Vec<PathBuf>) -> Result<(), String> {
    let seen = keep_late(pak, seen, late)?;
    #[cfg(test)]
    super::seams::step();
    // The old file goes to a backup name first: a crash in between leaves it where it can be put back from.
    let mut old = None;
    let mut put = Err(ErrorKind::AlreadyExists.into());
    for _ in 0..5 {
        put = moves::move_new(new, pak);
        if !put.as_ref().is_err_and(|e| e.kind() == ErrorKind::AlreadyExists) {
            break;
        }
        match moves::move_to_free(pak, (next_no(&of(pak))..).map(|n| named(pak, n))) {
            Ok(p) if old.is_none() && stamp(&p) == seen => old = Some(p),
            Ok(p) => late.push(p),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                put = Err(e);
                break;
            }
        }
    }
    let Some(old) = old else { return put.map_err(|e| moves::why(&e)) };
    match put {
        // Its own copy was made before, where it needs one.
        Ok(()) => {
            let _ = std::fs::remove_file(&old);
            Ok(())
        }
        Err(e) => match moves::move_new(&old, pak) {
            Ok(()) => Err(moves::why(&e)),
            Err(_) => Err(format!("{}. The file that was there is {} now", moves::why(&e), old.display())),
        },
    }
}

/// Keeps copies of what another program put at `pak` since it was `seen`, and returns how it is seen now.
fn keep_late(pak: &Path, mut seen: Stamp, late: &mut Vec<PathBuf>) -> Result<Stamp, String> {
    for _ in 0..5 {
        #[cfg(test)]
        super::seams::step();
        let now = stamp(pak);
        if now == seen || now.is_none() {
            return Ok(now);
        }
        late.push(keep(pak)?);
        seen = now;
    }
    Err(format!("another program is still writing {}. Try again when it is done", file_name(pak)))
}

/// The paths as they are told, one after another.
pub fn listing(files: &[PathBuf]) -> Option<String> {
    (!files.is_empty()).then(|| files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "))
}

/// The error `e`, with where the files are that another program put there meanwhile.
pub fn with_late(e: String, late: &[PathBuf]) -> String {
    listing(late).map_or(e.clone(), |l| format!("{e}. What was put there meanwhile is kept as {l}"))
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

fn content_at(p: &Path) -> Option<String> {
    VpkArchive::open(p).ok().map(|v| content_of(&v))
}

/// `content_at`, read once for each state of the file.
fn content_known(state: &AppState, p: &Path) -> Option<String> {
    let now = stamp(p);
    if let Some((_, c)) = held(&state.contents).get(p).filter(|(at, _)| *at == now) {
        return c.clone();
    }
    let c = content_at(p);
    held(&state.contents).insert(p.to_path_buf(), (now, c.clone()));
    c
}

/// A pack this app installed.
#[derive(Clone, Serialize, Deserialize)]
struct Pack {
    /// When, in ms since 1970.
    at: u64,
    /// The mod it was packed from.
    from: String,
}

/// What this app did in addons. A file that is not in it is never called ours, and never deleted.
#[derive(Default, Serialize, Deserialize)]
pub struct Packs {
    /// Every pack it installed, by its content.
    packs: BTreeMap<String, Pack>,
    /// The backups it made, and what is in each.
    #[serde(default)]
    kept: BTreeMap<String, String>,
    /// When the record began, in ms since 1970: a file older than that may be a pack of an earlier version.
    since: Option<u64>,
    /// No Deadforge ran here before it.
    #[serde(default)]
    first: bool,
    /// What was at each pak before our first pack there; none where it was free, or where that is not sure.
    #[serde(default)]
    before: BTreeMap<String, Option<String>>,
}

/// A file by its folder and name, however its path is written.
fn place(p: &Path) -> String {
    let dir = p.parent().and_then(|d| d.canonicalize().ok());
    dir.map_or_else(|| p.to_path_buf(), |d| d.join(file_name(p))).to_string_lossy().to_lowercase()
}

/// Whether both are the same file by folder and name; it need not be there.
pub fn same_place(a: &Path, b: &Path) -> bool {
    place(a) == place(b)
}

fn packs_file(pak: &Path) -> PathBuf {
    extra::data_for(pak).join("packs.json")
}

impl Packs {
    /// The record; `pak` is any file in addons.
    pub fn read(pak: &Path) -> Packs {
        Self::load(pak).unwrap_or_default()
    }

    fn load(pak: &Path) -> std::io::Result<Packs> {
        match std::fs::read(packs_file(pak)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Packs::default()),
            r => Ok(serde_json::from_slice(&r?)?),
        }
    }

    /// Changes the record. A damaged one is put away and a new one begins; one that can't be read now stays as it is.
    fn change(pak: &Path, how: impl FnOnce(&mut Packs)) -> Result<(), String> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = held(&ONE);
        let to = packs_file(pak);
        let mut all = match Self::load(pak) {
            Err(e) if matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::UnexpectedEof) => {
                std::fs::rename(&to, to.with_extension("json.damaged")).map_err(|e| e.to_string())?;
                Packs::default()
            }
            r => r.map_err(|e| format!("{}: {e}", to.display()))?,
        };
        all.since.get_or_insert_with(now);
        how(&mut all);
        write_whole(&to, &serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?)
    }

    pub fn has(&self, state: &AppState, p: &Path) -> bool {
        self.of(state, p).is_some()
    }

    fn of(&self, state: &AppState, p: &Path) -> Option<&Pack> {
        self.packs.get(&content_known(state, p)?)
    }

    /// Whether a file of this age that is not in the record is no pack of an earlier version.
    fn proves(&self, written: u64) -> bool {
        self.first || self.since.is_some_and(|s| written >= s)
    }

    /// What was at `pak` before Deadforge is known, and is neither there nor in its backups.
    pub fn lost(&self, state: &AppState, pak: &Path, backups: &[Backup]) -> bool {
        let Some(Some(before)) = self.before.get(&place(pak)) else { return false };
        !backups.iter().any(|b| b.from == Some(BEFORE)) && content_known(state, pak).as_ref() != Some(before)
    }
}

const BEFORE: &str = "before";
const EARLIER: &str = "earlier";

/// Begins the record when there is none. `first`: no Deadforge ran here before.
pub fn begin(pak: &Path, first: bool) {
    if !packs_file(pak).exists() {
        let _ = Packs::change(pak, |all| all.first = first);
    }
}

fn now() -> u64 {
    #[cfg(test)]
    if let Some(t) = *held(&super::seams::NOW) {
        return t;
    }
    ms(std::time::SystemTime::now())
}

fn ms(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn written(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).map_or(0, ms)
}

/// Writes a whole file or none of it, also when the power goes.
fn write_whole(to: &Path, text: &[u8]) -> Result<(), String> {
    let tmp = to.with_extension("json.writing");
    let write = || {
        std::fs::create_dir_all(to.parent().unwrap_or(to))?;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, to)
    };
    write().map_err(|e| format!("{}: {e}", to.display()))
}

/// Records `content`, about to be put at `pak`, as a pack of ours, made from the mod `top` that was opened as `opened`.
pub fn remember(content: String, pak: &Path, top: &VpkArchive, opened: &Path) -> Result<(), String> {
    // With nothing changed it is still that mod, and the mod is not ours.
    let same = content_of(top) == content || of(pak).iter().any(|b| content_at(b).as_ref() == Some(&content));
    let there = content_at(pak);
    let only = of(pak).iter().all(|b| content_at(b) == there);
    Packs::change(pak, |all| {
        if !all.before.contains_key(&place(pak)) {
            let sure = all.first || (only && all.proves(written(pak)));
            all.before.insert(place(pak), there.filter(|c| sure && !all.packs.contains_key(c)));
        }
        if !same || all.packs.contains_key(&content) {
            all.packs.insert(content, Pack { at: now(), from: opened.display().to_string() });
        }
    })
}

/// The files of the mod `original` that another program took out of our pack at `pak`, and that `pack` brings back.
pub fn taken_out(pak: &Path, pack: &VpkArchive, original: &VpkArchive) -> Vec<String> {
    let Ok(there) = VpkArchive::open(pak) else { return Vec::new() };
    let paths = |v: &VpkArchive| v.entries().iter().map(|e| super::packing::game_path(e.path())).collect::<BTreeSet<_>>();
    let (left, now) = (paths(&there), paths(pack));
    // As it was installed, or another mod.
    if Packs::read(pak).packs.contains_key(&content_of(&there)) || !left.is_subset(&now) {
        return Vec::new();
    }
    paths(original).into_iter().filter(|p| now.contains(p) && !left.contains(p)).collect()
}

/// How many of our own earlier packs are kept for each pak.
const OWN_KEPT: usize = 3;

/// What saved changes of any mod were made on, also those set aside: a mod changes its number, and its save goes along.
fn made_on(save_dir: &Path) -> BTreeSet<String> {
    let of = |d: PathBuf| super::saves::made_on(&d).into_iter().chain(installed(&d).into_iter().map(|i| i.original));
    save_dir.parent().map(files_in).unwrap_or_default().into_iter().flat_map(of).collect()
}

/// Whether saved changes were made on the file that is at `pak` now.
pub fn has_saves_on(pak: &Path) -> bool {
    content_at(pak).is_some_and(|c| made_on(&extra::save_dir_for(pak)).contains(&c))
}

/// Deletes our own older backups of `pak`, but never what edits lie on. Returns the names of those deleted.
pub fn drop_old(state: &AppState, pak: &Path) -> Vec<String> {
    let all = Packs::read(pak);
    // Only what is a pack of ours and was copied by us; a creator may make such a file too.
    let at = |p: &Path| content_at(p).filter(|c| all.kept.get(&place(p)) == Some(c)).and_then(|c| Some(all.packs.get(&c)?.at));
    let mut own: Vec<(u64, usize, PathBuf)> = of(pak).into_iter().enumerate().filter_map(|(n, p)| Some((at(&p)?, n, p))).collect();
    if own.len() <= OWN_KEPT {
        return Vec::new();
    }
    own.sort();
    let base = held(&state.replaced).as_ref().map(|r| r.original.clone());
    let made_on = made_on(&extra::save_dir_for(pak));
    let needed = |p: &Path| base.as_ref().is_some_and(|b| is_same_file(b, p)) || content_at(p).is_some_and(|c| made_on.contains(&c));
    let old = own.len() - OWN_KEPT;
    let old = own.into_iter().take(old).map(|(_, _, p)| p).filter(|p| !needed(p));
    old.filter(|p| std::fs::remove_file(p).is_ok()).map(|p| file_name(&p)).collect()
}

/// Beside the save of a mod: a pack made of it, so the next session finds the mod under the pack.
#[derive(Serialize, Deserialize)]
struct Installed {
    pack: String,
    original: String,
    backup: String,
    /// Checksum of the save the pack was made with.
    save: Option<u32>,
}

/// The newest one last.
fn installed(save_dir: &Path) -> Vec<Installed> {
    std::fs::read(save_dir.join(INSTALLED)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

const INSTALLED: &str = "installed.json";

/// Notes that `pack` is about to be put at `pak`. The packs that are still there keep their notes.
pub fn note_installed(save_dir: &Path, pack: String, pak: &Path, original: &VpkArchive, backup: &Path, save: Option<u32>) -> Result<(), String> {
    let there: Vec<String> = of(pak).iter().map(PathBuf::as_path).chain([pak]).filter_map(content_at).collect();
    let mut all = installed(save_dir);
    // The same pack again, from an earlier pack put back under the edits: they were still made on the mod.
    let on = super::saves::made_on(save_dir);
    let known = all.iter().position(|i| i.pack == pack && Some(&i.original) == on.as_ref()).map(|n| all.remove(n));
    all.retain(|i| i.pack != pack && there.contains(&i.pack));
    let (original, backup) = known.map_or_else(|| (content_of(original), file_name(backup)), |i| (i.original, i.backup));
    all.push(Installed { pack, original, backup, save });
    write_whole(&save_dir.join(INSTALLED), &serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?)
}

/// Whether the save in `dir` belongs to a file with this content: it was made on it, or its changes were packed into it.
pub fn is_about(dir: &Path, content: &str) -> bool {
    super::saves::made_on(dir).as_deref() == Some(content) || installed(dir).iter().any(|i| i.pack == content)
}

/// Whether the save in `dir` was made on the mod that lies under the pack with this content, by the notes in `notes`.
pub fn is_under(notes: &Path, dir: &Path, content: &str) -> bool {
    super::saves::made_on(dir).is_some_and(|m| installed(notes).iter().any(|i| i.pack == content && i.original == m))
}

/// Adds what is noted beside the save in `from` to the notes in `to`: the packs are still there, whichever save counts.
pub fn join_notes(from: &Path, to: &Path) -> Result<(), String> {
    let mut all = installed(to);
    let more: Vec<Installed> = installed(from).into_iter().filter(|i| !all.iter().any(|a| a.pack == i.pack)).collect();
    if more.is_empty() {
        return Ok(());
    }
    all.extend(more);
    write_whole(&to.join(INSTALLED), &serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?)
}

/// The save in `from` was moved from `to`: what is noted about the pack stays with the mod.
pub fn note_stays(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.join(INSTALLED).is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    std::fs::copy(from.join(INSTALLED), to.join(INSTALLED)).map(drop)
}

/// What a save made on the mod `saved` finds in the file that is open now.
pub enum Fits {
    Yes,
    /// The opened file is that mod with its changes packed over it; the mod itself is this backup.
    Under(PathBuf),
    /// The opened file is another pack of ours, or lies over a backup; the file it was made on is still there, here.
    Beside(PathBuf),
    /// The same, but that mod comes in several files: its changes go on it once it is put back.
    InParts,
    /// The same, but no whole copy of that mod is left.
    Bare,
    No,
}

/// The backups of `opened`, and those of the numbers it had: a mod that was turned off or moved left them there.
fn near(save_dir: &Path, opened: &Path) -> Vec<PathBuf> {
    let noted = installed(save_dir).into_iter().filter_map(|i| Some(i.backup.split_once(".bak")?.0.to_string()));
    let paks: BTreeSet<String> = noted.chain([file_name(opened)]).collect();
    let folders = opened.ancestors().skip(1).take(if opened.parent().is_some_and(|d| d.ends_with(super::DISABLED)) { 2 } else { 1 });
    let others = folders.flat_map(|d| paks.iter().map(|p| d.join(p))).filter(|p| p != opened).flat_map(|p| of(&p));
    of(opened).into_iter().chain(others).collect()
}

pub fn fits(save_dir: &Path, saved: &str, top: &VpkArchive, opened: &Path) -> Fits {
    let now = content_of(top);
    if now == saved {
        return Fits::Yes;
    }
    // A mod that changed under saved edits was installed without a new save: then the save is the very same.
    let save = super::saves::sum(save_dir);
    let made_with = |i: &Installed| i.original == saved || i.save == save;
    let note = installed(save_dir).into_iter().find(|i| i.pack == now && made_with(i));
    let mut found = near(save_dir, opened);
    let holds = |p: &PathBuf, content: &str| VpkArchive::open(p).ok().filter(|v| content_of(v) == content);
    // Without a note, the files themselves tell: something else in it makes it somebody else's.
    let ours = note.is_some() || found.iter().find_map(|p| holds(p, saved)).is_some_and(|o| super::saves::packed_in(save_dir, top, &o));
    if !ours {
        let ours = !is_same_file(top.dir_path(), opened) || Packs::read(opened).packs.contains_key(&now);
        let that = |p: &PathBuf| holds(p, saved).is_some_and(|v| p == opened || in_one_file(&v));
        let made_on = ours.then(|| std::iter::once(opened.to_path_buf()).chain(found).find(that));
        return made_on.flatten().map_or(Fits::No, Fits::Beside);
    }
    let (original, backup) = note.map_or_else(|| (saved.to_string(), String::new()), |i| (i.original, i.backup));
    let whole = |p: &&PathBuf| holds(p, &original).is_some_and(|v| in_one_file(&v));
    found.sort_by_key(|p| file_name(p) != backup);
    if let Some(p) = found.iter().find(whole) {
        return Fits::Under(p.clone());
    }
    let there = found.iter().filter_map(|p| holds(p, &original)).any(|v| missing_parts(&v, opened, false).is_empty());
    if there {
        Fits::InParts
    } else {
        Fits::Bare
    }
}

/// The files of the mod `v` in each of its numbered parts. An empty file needs no part.
fn parts_of(v: &VpkArchive) -> BTreeMap<u16, Vec<VpkEntry<'_>>> {
    let mut parts: BTreeMap<u16, Vec<VpkEntry>> = BTreeMap::new();
    for e in v.entries().iter().filter(|e| e.archive_index() != s2_vpk::EMBEDDED_ARCHIVE && e.length() > 0) {
        parts.entry(e.archive_index()).or_default().push(e);
    }
    parts
}

/// Whether the file `part` holds `files`. Without `every`, one of them is read.
fn is_part(part: &Path, files: &[VpkEntry], every: bool) -> bool {
    let read = || -> std::io::Result<bool> {
        let mut f = std::fs::File::open(part)?;
        for e in files.iter().take(if every { usize::MAX } else { 1 }) {
            let mut data = vec![0; e.length() as usize];
            f.seek(SeekFrom::Start(e.offset().into()))?;
            f.read_exact(&mut data)?;
            let mut sum = crc32fast::Hasher::new();
            sum.update(e.preload());
            sum.update(&data);
            // Some programs write no checksums.
            if e.crc() != 0 && sum.finalize() != e.crc() {
                return Ok(false);
            }
        }
        Ok(true)
    };
    read().unwrap_or(false)
}

/// Whether the checksums can prove that a part holds `files`.
fn proven(files: &[VpkEntry]) -> bool {
    files.iter().all(|e| e.crc() != 0)
}

fn part_name(pak: &Path, n: u16) -> String {
    let name = file_name(pak);
    format!("{}_{n:03}.vpk", name.strip_suffix("_dir.vpk").unwrap_or(&name))
}

/// The numbered parts of the mod `v` that are not beside `pak`, or are not its own. Without `every`, one file is read of each part.
fn missing_parts(v: &VpkArchive, pak: &Path, every: bool) -> Vec<String> {
    let named = parts_of(v).into_iter().map(|(n, files)| (part_name(pak, n), files));
    named.filter(|(part, files)| !is_part(&pak.with_file_name(part), files, every)).map(|(part, _)| part).collect()
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

/// The numbered parts in addons, and among the mods that are off, without a mod beside them.
fn parts_alone(addons: &Path) -> Vec<PathBuf> {
    let alone_in = |d: &PathBuf| {
        let all = files_in(d);
        let names: Vec<String> = all.iter().map(|p| file_name(p).to_ascii_lowercase()).collect();
        let alone = |n: &String| {
            let pak = n.strip_suffix(".vpk").and_then(|n| n.rsplit_once('_')).filter(|(_, x)| x.parse::<u16>().is_ok());
            // Other programs turn a mod off by giving its list another name, and our backups are lists too.
            pak.map(|(pak, _)| format!("{pak}_dir.vpk")).is_some_and(|d| is_pak_name(&d) && !names.iter().any(|n| n.contains(&d)))
        };
        all.iter().zip(&names).filter(|(_, n)| alone(n)).map(|(p, _)| p.clone()).collect::<Vec<_>>()
    };
    [addons.to_path_buf(), addons.join(super::DISABLED)].iter().flat_map(alone_in).collect()
}

/// A crash in the middle of a move tears a mod in several files: the parts that lie alone somewhere come back beside `pak`.
pub fn put_together(addons: &Path, pak: &Path) -> Result<(), String> {
    let Ok(v) = VpkArchive::open(pak) else { return Ok(()) };
    let missing: Vec<_> = parts_of(&v).into_iter().filter(|(n, files)| !is_part(&pak.with_file_name(part_name(pak, *n)), files, false)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    let alone = parts_alone(addons);
    let from = |n: u16, files: &[VpkEntry]| {
        alone.iter().find(|p| file_name(p).to_ascii_lowercase().ends_with(&format!("_{n:03}.vpk")) && proven(files) && is_part(p, files, true))
    };
    let found = missing.iter().map(|(n, files)| Some((from(*n, files)?.clone(), pak.with_file_name(part_name(pak, *n))))).collect::<Option<Vec<_>>>();
    let Some(found) = found.filter(|f| !f.iter().any(|(_, to)| to.exists())) else { return Ok(()) };
    #[cfg(test)]
    super::seams::not_the_games(addons);
    super::move_all(&found)
}

/// The same for every mod in addons and those that are off.
pub fn put_all_together(addons: &Path) {
    if parts_alone(addons).is_empty() {
        return;
    }
    for d in [addons.to_path_buf(), addons.join(super::DISABLED)] {
        for p in files_in(&d).iter().filter(|p| is_pak_name(&file_name(p))) {
            // What can't be moved now is tried again.
            let _ = put_together(addons, p);
        }
    }
}

/// The pak beside `pak` that the numbered parts of the mod `v` go by now.
fn with_parts_of(v: &VpkArchive, pak: &Path) -> Option<PathBuf> {
    let all = std::fs::read_dir(pak.parent()?).ok()?.flatten().map(|e| e.path());
    all.filter(|p| p != pak && is_pak_name(&file_name(p))).find(|p| missing_parts(v, p, true).is_empty())
}

/// The numbered parts of an archive go by its name, which a backup has not.
pub fn in_one_file(v: &VpkArchive) -> bool {
    v.entries().iter().all(|e| e.archive_index() == s2_vpk::EMBEDDED_ARCHIVE)
}

/// The opened file is a pack this app installed: it has changes in it already.
#[derive(Clone, Serialize)]
pub struct OwnPack {
    /// When it was installed, in ms since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<u64>,
    /// The mod it was packed from, when that is another file.
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    /// The saved changes are in it.
    has_saved: bool,
    /// Changes that were saved are in it, but the save has none now: they were set aside.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    emptied: bool,
    /// The file as it was before them, or the one they were made on, is still there.
    base: bool,
    /// It is there, but in several files: it has to be put back first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    parts: bool,
    /// More was saved after it was installed.
    newer: bool,
}

/// What a creator is told of the file open now; `fits` is what its save finds in it, when there is one. `empty`: that save has no changes.
pub fn own_pack(save_dir: &Path, fits: Option<&Fits>, empty: bool, top: &VpkArchive, opened: &Path) -> Option<OwnPack> {
    let packed = matches!(fits, Some(Fits::Under(_) | Fits::InParts | Fits::Bare));
    let has_saved = packed && !empty;
    let known = Packs::read(opened).packs.remove(&content_of(top));
    // Saved changes made on this very pack go on top of it as they were.
    if matches!(fits, Some(Fits::Yes)) || (known.is_none() && !packed) {
        return None;
    }
    let now = content_of(top);
    let noted: Vec<Installed> = installed(save_dir).into_iter().filter(|i| i.pack == now).collect();
    let save = super::saves::sum(save_dir);
    let all_in = if noted.is_empty() { super::saves::all_in(save_dir, top) } else { noted.iter().all(|i| i.save == save) };
    let newer = has_saved && !all_in;
    let from = known.as_ref().map(|k| k.from.clone()).filter(|f| !is_same_file(Path::new(f), opened));
    Some(OwnPack {
        at: known.map(|k| k.at),
        from,
        has_saved,
        emptied: packed && empty,
        base: matches!(fits, Some(Fits::Under(_) | Fits::Beside(_))),
        parts: matches!(fits, Some(Fits::InParts)),
        newer,
    })
}

#[derive(Serialize)]
pub struct Backup {
    name: String,
    bytes: u64,
    /// A pack this app installed.
    ours: bool,
    /// Of a file that is not: "before" = what was there before Deadforge, "earlier" = it is not known whose it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<&'static str>,
    /// When it was installed, else when the file was last written; ms since 1970.
    at: u64,
    /// The edits lie on it now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    base: bool,
}

/// The backups of the pak at `pak`, for the page: the first is the oldest.
pub fn listed(state: &AppState, packs: &Packs, pak: &Path) -> Vec<Backup> {
    let base = held(&state.replaced).as_ref().map(|r| r.original.clone());
    let before = packs.before.get(&place(pak)).and_then(Option::as_ref);
    let one = |p: PathBuf| {
        let m = std::fs::metadata(&p).ok().filter(|m| m.len() > 0)?;
        let own = packs.of(state, &p);
        let at = own.map_or_else(|| written(&p), |k| k.at);
        let from = match before {
            _ if own.is_some() => None,
            Some(b) if content_known(state, &p).as_ref() == Some(b) => Some(BEFORE),
            _ => (!packs.proves(at)).then_some(EARLIER),
        };
        Some(Backup { name: file_name(&p), bytes: m.len(), ours: own.is_some(), from, at, base: base.as_ref().is_some_and(|b| is_same_file(b, &p)) })
    };
    of(pak).into_iter().filter_map(one).collect()
}

#[derive(Serialize)]
pub struct Restored {
    /// Where the file that stood there is kept now, or those that came while this was done.
    kept: Option<String>,
    /// The edits lie on this other file now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    moved: bool,
    /// That file is an earlier pack of ours, so it has changes in it already.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ours: bool,
}

/// Puts a backup back in place of its pak. The pak that stood there is kept too, unless this app packed it.
#[tauri::command(async)]
pub fn backup_restore(pak: String, backup: String, state: State<AppState>) -> Result<Restored, String> {
    let _one = held(&state.files);
    let layers = open_archive(&state)?;
    let dir = super::addons_dir(&layers).ok_or("the game's addons folder was not found")?;
    let out = dir.join(&pak);
    let from = of(&out).into_iter().find(|p| file_name(p) == backup).filter(|_| is_pak_name(&pak));
    let from = from.ok_or_else(|| format!("{backup}: there is no such backup of {pak}"))?;
    let v = VpkArchive::open(&from).map_err(|e| format!("{backup}: {e}"))?;
    let missing = missing_parts(&v, &out, true);
    if !missing.is_empty() {
        if let Some(other) = with_parts_of(&v, &out) {
            let to = file_name(&(1..).map(|n| named(&other, n)).find(|p| !p.exists()).unwrap_or_default());
            return Err(format!(
                "{backup} was not put back: its mod comes in several files, and they belong to {} now, because the mod got another number when it was turned on. Rename {backup} to {to} in {}, then put it back from there.",
                file_name(&other),
                dir.display()
            ));
        }
        let missing = missing.join(", ");
        return Err(format!(
            "{backup} was not put back: its mod comes in several files, and these are missing in {}, damaged or from another mod: {missing}. If you turned the mod off, they are in {}.",
            dir.display(),
            super::DISABLED
        ));
    }
    let content = content_of(&v);
    #[cfg(test)]
    super::seams::not_the_games(&dir);
    let seen = stamp(&out);
    let has_edits = EditCounts::of(&state.edits()).total() > 0;
    let lie_on_it = has_edits && held(&state.replaced).is_none() && is_same_file(&out, &opened_path(&state, &layers));
    let ours = held(&state.packed).get(&out).is_some_and(|w| w.mine && w.stamp == seen) && !lie_on_it && !has_saves_on(&out);
    let kept = if out.exists() && !ours { vec![keep(&out)?] } else { Vec::new() };
    let mut late = Vec::new();
    let put = copy_over(&from, &out, seen, &mut late).map_err(|e| with_late(e, &late));
    put.map_err(|e| format!("could not put {backup} back: {e}. Close Deadlock if it is running."))?;
    held(&state.packed).remove(&out);
    let opened = is_same_file(&out, &opened_path(&state, &layers));
    if opened {
        super::read_opened_again(&state, &layers, &out)?;
    }
    let moved = opened && has_edits && content != content_of(layers.top());
    Ok(Restored { kept: listing(if late.is_empty() { &kept } else { &late }), moved, ours: moved && Packs::read(&out).packs.contains_key(&content) })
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
        for other in ["pak05_dir.vpk.bakery", "pak05_dir.vpk.bak1", "pak06_dir.vpk.bak", "pak05_dir.vpk.9.copying"] {
            std::fs::write(d.join(other), "x").unwrap();
        }
        for i in 4..=11 {
            std::fs::write(&pak, format!("pack {i}")).unwrap();
            keep(&pak).unwrap();
        }
        assert_eq!((names().len(), names().last().unwrap().as_str()), (10, "pak05_dir.vpk.bak11"));
        assert_eq!(std::fs::read(d.join("pak05_dir.vpk.bak")).unwrap(), b"one");
        // A name somebody else took meanwhile is left alone.
        std::fs::write(&pak, "late").unwrap();
        std::fs::write(d.join("pak05_dir.vpk.bak12"), "theirs").unwrap();
        assert_eq!(file_name(&copy_to_free(&pak, 12).unwrap()), "pak05_dir.vpk.bak13");
        assert_eq!(std::fs::read(d.join("pak05_dir.vpk.bak12")).unwrap(), b"theirs");
        // A copy that fails leaves nothing that looks like a backup.
        std::fs::remove_file(&pak).unwrap();
        assert!(keep(&pak).is_err());
        assert_eq!(names().len(), 12);
        assert!(keep(&d.join("gone").join("pak05_dir.vpk")).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
