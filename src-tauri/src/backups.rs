//! What a pack replaced in the addons folder (`.bak`, `.bak2`, ...), and which files there are this app's own packs.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

pub use dl_addons::{backups_of as of, content_of, in_one_file, listing};
use dl_addons::{every_pak_name, is_pak_name, list_backups, missing_parts, moves, place, same_place, with_parts_of, DISABLED};
use s2_vpk::{Layers, VpkArchive};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::run_blocking;
use super::{extra, held, is_same_file, open_archive, stamp, AppState, EditCounts, Stamp};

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
fn copy_over(from: &Path, to: &Path, seen: Stamp, copy: Option<&Path>, late: &mut Vec<PathBuf>) -> Result<Old, String> {
    let tmp = copying_back(to);
    let copied = copy_whole(from, &tmp).map_err(|e| e.to_string()).and_then(|()| {
        #[cfg(test)]
        super::seams::before_rename(to);
        put_over(&tmp, to, seen, copy, late)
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
    let there = list_backups(pak).map_err(fail)?;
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

/// What became of a file that was replaced.
pub enum Old {
    Gone,
    /// Its backup was lost, so it is the backup now.
    Backup(PathBuf),
    /// It is still here, but it could not be deleted.
    Left(PathBuf),
}

/// Moves `new` to `pak`, in place of the file that was `seen` there. What another program put there since is kept, and named in `late`.
/// `copy` is the backup made of that file; none when it is a pack of ours that needs no copy. When the copy is
/// lost by now, the file itself is kept.
pub fn put_over(new: &Path, pak: &Path, seen: Stamp, copy: Option<&Path>, late: &mut Vec<PathBuf>) -> Result<Old, String> {
    let before = late.len();
    let seen = keep_late(pak, seen, late)?;
    // The last file that came late is the one there now.
    let came = (late.len() > before).then(|| late.len() - 1);
    let copy = came.map(|n| late[n].clone()).or(copy.map(Path::to_path_buf));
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
    let Some(old) = old else { return put.map(|()| Old::Gone).map_err(|e| moves::why(&e)) };
    match put {
        // Another window, or the creator, may have deleted the copy since. Then the file itself can have its name now.
        Ok(()) if copy.is_some_and(|c| same_place(&old, &c) || !same_bytes(&old, &c).unwrap_or(false)) => match came {
            Some(n) => {
                late[n] = old;
                Ok(Old::Gone)
            }
            None => Ok(Old::Backup(old)),
        },
        Ok(()) if remove_soon(&old) => Ok(Old::Gone),
        Ok(()) => Ok(Old::Left(old)),
        Err(e) => match moves::move_new(&old, pak) {
            Ok(()) => Err(moves::why(&e)),
            Err(_) => Err(format!("{}. The file that was there is {} now", moves::why(&e), old.display())),
        },
    }
}

/// Deletes `p`, also when a virus scanner has it open for some seconds. False when it is still there.
fn remove_soon(p: &Path) -> bool {
    (0..=50).any(|n| {
        let wait = n > 0;
        #[cfg(test)]
        let wait = !super::seams::before_delete(p) && wait;
        if wait {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        !std::fs::remove_file(p).is_err_and(|e| e.kind() != ErrorKind::NotFound)
    })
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

/// The error `e`, with where the files are that another program put there meanwhile.
pub fn with_late(e: String, late: &[PathBuf]) -> String {
    listing(late).map_or(e.clone(), |l| format!("{e}. What was put there meanwhile is kept as {l}"))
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

    /// `has`, by what is in the file now.
    pub fn made(&self, p: &Path) -> bool {
        content_at(p).is_some_and(|c| self.packs.contains_key(&c))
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

pub fn now() -> u64 {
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

/// The files of the mod `original` that are not in our pack at `pak` any more, since something changed it, and that `pack` brings back.
pub fn taken_out(pak: &Path, pack: &VpkArchive, original: &VpkArchive) -> Vec<String> {
    let Ok(there) = VpkArchive::open(pak) else { return Vec::new() };
    let paths = |v: &VpkArchive| v.entries().iter().map(|e| super::packing::game_path(e.path())).collect::<BTreeSet<_>>();
    let (left, now) = (paths(&there), paths(pack));
    let has = |v: &VpkArchive, e: &s2_vpk::VpkEntry| v.get(e.path()).is_some_and(|o| (o.size(), o.crc()) == (e.size(), e.crc()));
    // As it was installed, or another mod: nothing in it is ours.
    if Packs::read(pak).packs.contains_key(&content_of(&there)) || !there.entries().iter().any(|e| has(pack, &e) || has(original, &e)) {
        return Vec::new();
    }
    paths(original).into_iter().filter(|p| now.contains(p) && !left.contains(p)).collect()
}

/// How many of our own earlier packs are kept for each pak.
const OWN_KEPT: usize = 3;

/// What saved changes of any mod were made on, also those set aside: a mod changes its number, and its save goes along.
/// None while one of them can't be read: it may need any pack.
fn made_on(save_dir: &Path) -> Option<BTreeSet<String>> {
    let all = match std::fs::read_dir(save_dir.parent()?) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(BTreeSet::new()),
        r => r.ok()?,
    };
    let mut on = BTreeSet::new();
    for e in all {
        let d = e.ok()?.path();
        for f in ["manifest.json", INSTALLED].map(|n| d.join(n)).iter().filter(|f| f.is_file()) {
            serde_json::from_slice::<serde::de::IgnoredAny>(&std::fs::read(f).ok()?).ok()?;
        }
        on.extend(super::saves::made_on(&d).into_iter().chain(installed(&d).into_iter().map(|i| i.original)));
    }
    Some(on)
}

/// Whether saved changes were made on the file that is at `pak` now.
pub fn has_saves_on(pak: &Path) -> bool {
    content_at(pak).is_some_and(|c| made_on(&extra::save_dir_for(pak)).is_none_or(|on| on.contains(&c)))
}

/// Our own older backups of `pak`, but never what edits lie on now, and whether saved changes were made on each.
fn old_packs(state: &AppState, all: &Packs, made_on: Option<&BTreeSet<String>>, pak: &Path) -> Vec<(PathBuf, bool)> {
    // Only what is a pack of ours and was copied by us; a creator may make such a file too.
    let at = |p: &Path| content_known(state, p).filter(|c| all.kept.get(&place(p)) == Some(c)).and_then(|c| Some(all.packs.get(&c)?.at));
    let mut own: Vec<(u64, usize, PathBuf)> = of(pak).into_iter().enumerate().filter_map(|(n, p)| Some((at(&p)?, n, p))).collect();
    if own.len() <= OWN_KEPT {
        return Vec::new();
    }
    own.sort();
    let base = held(&state.replaced).as_ref().map(|r| r.original.clone());
    let needed = |p: &Path| content_known(state, p).is_none_or(|c| made_on.is_none_or(|on| on.contains(&c)));
    let old = own.len() - OWN_KEPT;
    let old = own.into_iter().take(old).map(|(_, _, p)| p).filter(|p| !base.as_ref().is_some_and(|b| is_same_file(b, p)));
    old.map(|p| (needed(&p), p)).map(|(n, p)| (p, n)).collect()
}

/// Deletes our own older backups of `pak` that nothing lies on. Returns the names of those deleted.
pub fn drop_old(state: &AppState, pak: &Path) -> Vec<String> {
    let made_on = made_on(&extra::save_dir_for(pak));
    let old = old_packs(state, &Packs::read(pak), made_on.as_ref(), pak).into_iter().filter(|(_, needed)| !needed);
    old.filter(|(p, _)| std::fs::remove_file(p).is_ok()).map(|(p, _)| file_name(&p)).collect()
}

/// Older packs of ours that are there only because saved changes were made on them.
#[derive(Serialize)]
pub struct ForSaves {
    packs: usize,
    bytes: u64,
}

fn only_for_saves(state: &AppState, dir: &Path) -> Vec<PathBuf> {
    let any = dir.join("pak01_dir.vpk");
    let (all, made_on) = (Packs::read(&any), made_on(&extra::save_dir_for(&any)));
    let paks = every_pak_name().map(|n| dir.join(n));
    paks.flat_map(|p| old_packs(state, &all, made_on.as_ref(), &p)).filter(|(_, needed)| *needed).map(|(p, _)| p).collect()
}

pub fn for_saves(state: &AppState, dir: &Path) -> Option<ForSaves> {
    let old = only_for_saves(state, dir);
    let bytes = old.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    (!old.is_empty()).then_some(ForSaves { packs: old.len(), bytes })
}

#[derive(Serialize)]
pub struct Freed {
    deleted: Vec<String>,
    /// Those that could not be deleted, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left: Vec<String>,
}

/// Deletes the packs that `for_saves` tells. The saves stay.
#[tauri::command]
pub async fn backups_free<R: Runtime>(app: AppHandle<R>) -> Result<Freed, AppError> {
    run_blocking(move || free(&app.state::<AppState>())).await
}

fn free(state: &State<AppState>) -> Result<Freed, AppError> {
    let _one = held(&state.files);
    let dir = super::addons_dir(&*open_archive(state)?).ok_or("the game's addons folder was not found")?;
    #[cfg(test)]
    super::seams::not_the_games(&dir);
    let mut freed = Freed { deleted: Vec::new(), left: Vec::new() };
    for p in only_for_saves(state, &dir) {
        match std::fs::remove_file(&p) {
            Ok(()) => freed.deleted.push(file_name(&p)),
            Err(e) => freed.left.push(format!("{} ({e})", file_name(&p))),
        }
    }
    Ok(freed)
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

/// The file of notes about packs in the save folder `dir`, when there is one.
pub fn notes_in(dir: &Path) -> Option<PathBuf> {
    Some(dir.join(INSTALLED)).filter(|f| f.is_file())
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
pub fn near(save_dir: &Path, opened: &Path) -> Vec<PathBuf> {
    let noted = installed(save_dir).into_iter().filter_map(|i| Some(i.backup.split_once(".bak")?.0.to_string()));
    let paks: BTreeSet<String> = noted.chain([file_name(opened)]).collect();
    let folders = opened.ancestors().skip(1).take(if opened.parent().is_some_and(|d| d.ends_with(DISABLED)) { 2 } else { 1 });
    let others = folders.flat_map(|d| paks.iter().map(|p| d.join(p))).filter(|p| p != opened).flat_map(|p| of(&p));
    of(opened).into_iter().chain(others).collect()
}

/// What the file at `pak` lies over when it is a pack of ours: the backups near it that are not.
pub fn under_pack(save_dir: &Path, pak: &Path) -> Vec<PathBuf> {
    let packs = Packs::read(pak);
    if !packs.made(pak) {
        return Vec::new();
    }
    let theirs = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.len() > 0) && !packs.made(p);
    near(save_dir, pak).into_iter().filter(theirs).collect()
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
    /// Where that file still is, when it could not be deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<String>,
    /// The edits lie on this other file now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    moved: bool,
    /// That file is an earlier pack of ours, so it has changes in it already.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ours: bool,
}

/// Puts a backup back in place of its pak. The pak that stood there is kept too, unless this app packed it.
#[tauri::command]
pub async fn backup_restore<R: Runtime>(app: AppHandle<R>, pak: String, backup: String) -> Result<Restored, AppError> {
    run_blocking(move || restore(&app.state::<AppState>(), &pak, &backup)).await
}

fn restore(state: &State<AppState>, pak: &str, backup: &str) -> Result<Restored, AppError> {
    let _one = held(&state.files);
    let layers = open_archive(state)?;
    let dir = super::addons_dir(&layers).ok_or("the game's addons folder was not found")?;
    let out = dir.join(pak);
    let from = of(&out).into_iter().find(|p| file_name(p) == backup).filter(|_| is_pak_name(pak));
    let from = from.ok_or_else(|| format!("{backup}: there is no such backup of {pak}"))?;
    let v = VpkArchive::open(&from).map_err(|e| format!("{backup}: {e}"))?;
    has_its_parts(&v, backup, &out)?;
    let content = content_of(&v);
    #[cfg(test)]
    super::seams::not_the_games(&dir);
    super::install::not_in_game(&out, "replaced", "")?;
    let seen = stamp(&out);
    let has_edits = EditCounts::of(&state.edits()).total() > 0;
    let lie_on_it = has_edits && held(&state.replaced).is_none() && is_same_file(&out, &opened_path(state, &layers));
    let ours = held(&state.packed).get(&out).is_some_and(|w| w.mine && w.stamp == seen) && !lie_on_it && !has_saves_on(&out);
    let kept = if out.exists() && !ours { Some(keep(&out)?) } else { None };
    let mut late = Vec::new();
    let put = copy_over(&from, &out, seen, kept.as_deref(), &mut late).map_err(|e| with_late(e, &late));
    let old = put.map_err(|e| format!("could not put {backup} back: {e}. Close Deadlock if it is running."))?;
    let (kept, left) = match old {
        Old::Gone => (kept, None),
        Old::Backup(p) => (Some(p), None),
        Old::Left(p) => (kept, Some(p.display().to_string())),
    };
    let kept: Vec<PathBuf> = kept.into_iter().collect();
    held(&state.packed).remove(&out);
    super::install::arrived(&out);
    let opened = is_same_file(&out, &opened_path(state, &layers));
    if opened {
        super::read_opened_again(state, &layers, &out)?;
    }
    let moved = opened && has_edits && content != content_of(layers.top());
    let ours = moved && Packs::read(&out).packs.contains_key(&content);
    Ok(Restored { kept: listing(if late.is_empty() { &kept } else { &late }), left, moved, ours })
}

/// Fails when the mod `v` in this `backup` would miss a numbered part at `out`.
fn has_its_parts(v: &VpkArchive, backup: &str, out: &Path) -> Result<(), String> {
    let missing = missing_parts(v, out, true);
    if missing.is_empty() {
        return Ok(());
    }
    let dir = out.parent().unwrap_or(out).display();
    if let Some(other) = with_parts_of(v, out) {
        let to = file_name(&(1..).map(|n| named(&other, n)).find(|p| !p.exists()).unwrap_or_default());
        return Err(format!(
            "{backup} was not put back: its mod comes in several files, and they belong to {} now, because the mod got another number when it was turned on. Rename {backup} to {to} in {dir}, then put it back from there.",
            file_name(&other)
        ));
    }
    Err(format!(
        "{backup} was not put back: its mod comes in several files, and these are missing in {dir}, damaged or from another mod: {}. If you turned the mod off, they are in {DISABLED}.",
        missing.join(", ")
    ))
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

    #[test]
    #[cfg(windows)]
    fn a_file_that_a_scanner_has_open_is_deleted_when_it_is_free() {
        use crate::seams;
        use std::os::windows::fs::OpenOptionsExt;
        let _alone = held(&seams::ALONE);
        let p = std::env::temp_dir().join(format!("df-soon-{}", std::process::id()));
        std::fs::write(&p, "old").unwrap();
        let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(&p).unwrap();
        assert!(std::fs::remove_file(&p).is_err());
        let (mine, mut open, mut tries) = (p.clone(), Some(open), 0);
        *held(&seams::BEFORE_DELETE) = Some(Box::new(move |at| {
            tries += u32::from(at == mine);
            if tries == 20 {
                drop(open.take());
            }
        }));
        assert!(remove_soon(&p));
        *held(&seams::BEFORE_DELETE) = None;
        assert!(!p.exists());
    }
}
