//! A mod in several files that do not lie together: a crash in the middle of a move leaves it so. Nothing is moved unasked.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use s2_vpk::{VpkArchive, VpkEntry};
use serde::Serialize;

use super::{is_pak_name, DISABLED};

/// How well a numbered part fits the files a mod lists for it.
enum Fit {
    /// Every file in it has a checksum, and they are right.
    Proven,
    /// Nothing speaks against it, but the mod lists no checksums.
    Maybe,
    No,
    Unread(String),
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
fn fit(part: &Path, files: &[VpkEntry], every: bool) -> Fit {
    let read = || -> std::io::Result<Fit> {
        let mut f = std::fs::File::open(part)?;
        let mut fit = Fit::Proven;
        for e in files.iter().take(if every { usize::MAX } else { 1 }) {
            let mut data = vec![0; e.length() as usize];
            f.seek(SeekFrom::Start(e.offset().into()))?;
            f.read_exact(&mut data)?;
            let mut sum = crc32fast::Hasher::new();
            sum.update(e.preload());
            sum.update(&data);
            // Some programs write no checksums.
            if e.crc() == 0 {
                fit = Fit::Maybe;
            } else if sum.finalize() != e.crc() {
                return Ok(Fit::No);
            }
        }
        Ok(fit)
    };
    read().unwrap_or_else(|e| match e.kind() {
        ErrorKind::NotFound | ErrorKind::UnexpectedEof => Fit::No,
        _ => Fit::Unread(e.to_string()),
    })
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn part_name(pak: &Path, n: u16) -> String {
    let name = name_of(pak);
    format!("{}_{n:03}.vpk", name.strip_suffix("_dir.vpk").unwrap_or(&name))
}

/// The numbered parts of the mod `v` that are not beside `pak`, or are not its own. Without `every`, one file is read of each part.
pub fn missing_parts(v: &VpkArchive, pak: &Path, every: bool) -> Vec<String> {
    let named = parts_of(v).into_iter().map(|(n, files)| (part_name(pak, n), files));
    let bad = |part: &str, files: &[VpkEntry]| matches!(fit(&pak.with_file_name(part), files, every), Fit::No | Fit::Unread(_));
    named.filter(|(part, files)| bad(part, files)).map(|(part, _)| part).collect()
}

/// A numbered part in addons or among the mods that are off.
struct Part {
    at: PathBuf,
    n: u16,
    /// The name of the list it goes by.
    list: String,
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

fn folders(addons: &Path) -> [PathBuf; 2] {
    [addons.to_path_buf(), addons.join(DISABLED)]
}

fn parts_in(addons: &Path) -> Vec<Part> {
    let one = |at: PathBuf| {
        let name = name_of(&at).to_ascii_lowercase();
        let (pak, n) = name.strip_suffix(".vpk")?.rsplit_once('_')?;
        let (n, list) = (n.parse().ok()?, format!("{pak}_dir.vpk"));
        is_pak_name(&list).then_some(Part { at, n, list })
    };
    folders(addons).iter().flat_map(|d| files_in(d)).filter_map(one).collect()
}

/// Whether the mod at `pak` lists this part, and it could be the one. Without `every`, one file of it is read.
fn lists(pak: &Path, part: &Part, every: bool) -> Option<Fit> {
    let v = VpkArchive::open(pak).ok()?;
    let parts = parts_of(&v);
    Some(fit(&part.at, parts.get(&part.n)?, every)).filter(|f| !matches!(f, Fit::No))
}

/// The lists of the part's number in the other folder that miss it there: our backups, or those that another program renamed.
fn lists_away(addons: &Path, part: &Part, backup: bool) -> Vec<PathBuf> {
    let other = folders(addons).into_iter().find(|d| part.at.parent() != Some(d)).unwrap_or_default();
    let there = Part { at: other.join(name_of(&part.at)), n: part.n, list: part.list.clone() };
    let backups = super::backups::of(&other.join(&part.list));
    let found = files_in(&other).into_iter().filter(|p| {
        let name = name_of(p).to_ascii_lowercase();
        name.contains(&part.list) && name != part.list && backups.contains(p) == backup
    });
    found.filter(|p| lists(p, part, true).is_some() && lists(p, &there, false).is_none()).collect()
}

/// What else a part may belong to.
enum Owner {
    Nobody,
    /// The mod beside it uses it.
    Sure,
    /// This file may need it.
    Perhaps(PathBuf),
}

fn owner(addons: &Path, part: &Part, pak: &Path) -> Owner {
    let dir = part.at.parent().unwrap_or(addons);
    if lists(&dir.join(&part.list), part, false).is_some() {
        return Owner::Sure;
    }
    // Other programs turn a mod off by giving its list another name, and our backups are lists too.
    let named = |p: &PathBuf| VpkArchive::open(p).map_or(true, |v| parts_of(&v).contains_key(&part.n));
    let beside = files_in(dir).into_iter().find(|p| name_of(p).to_ascii_lowercase().contains(&part.list) && named(p));
    // A mod under our pack can have its backup under another number.
    let packed = dir.join(&part.list);
    let under = || super::backups::near(&super::extra::save_dir_for(&packed), &packed).into_iter().find(|p| lists(p, part, false).is_some());
    // The mod of that number in the other folder may be torn as well.
    let away = || folders(addons).map(|d| d.join(&part.list)).into_iter().find(|p| !super::backups::same_place(p, pak) && misses(p, part));
    let named_else = || [false, true].into_iter().flat_map(|b| lists_away(addons, part, b)).next();
    beside.or_else(under).or_else(away).or_else(named_else).map_or(Owner::Nobody, Owner::Perhaps)
}

/// Whether the mod at `pak` has no such part of its own, and this one could be it.
fn misses(pak: &Path, part: &Part) -> bool {
    lists(pak, part, false).is_some() && VpkArchive::open(pak).is_ok_and(|v| missing_parts(&v, pak, false).contains(&part_name(pak, part.n)))
}

/// A mod whose files do not lie together.
#[derive(Serialize)]
pub struct Torn {
    /// What lies where, for the creator.
    pub text: String,
    /// Every missing part is found for certain, and its place is free.
    pub ready: bool,
    #[serde(skip)]
    moves: Vec<(PathBuf, PathBuf)>,
}

/// `addons`, or `addons\_disabled`.
fn folder(p: &Path) -> &'static str {
    if p.parent().is_some_and(|d| d.ends_with(DISABLED)) {
        "addons\\_disabled"
    } else {
        "addons"
    }
}

fn shown(p: &Path) -> String {
    format!("{}\\{}", folder(p), name_of(p))
}

/// What lies where of the mod at `pak`, when a missing part of it, or what may be one, lies elsewhere.
pub fn look(addons: &Path, pak: &Path) -> Option<Torn> {
    let all = parts_in(addons);
    if all.is_empty() {
        return None;
    }
    let v = VpkArchive::open(pak).ok()?;
    let (mut moves, mut found, mut open, mut to_be) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut any = false;
    for (n, files) in parts_of(&v) {
        let to = pak.with_file_name(part_name(pak, n));
        if !matches!(fit(&to, &files, false), Fit::No) {
            continue;
        }
        let others = all.iter().filter(|p| p.n == n && p.at != to);
        let mut may: Vec<_> = others
            .filter_map(|p| match (fit(&p.at, &files, true), owner(addons, p, pak)) {
                (Fit::No, _) | (_, Owner::Sure) => None,
                (Fit::Proven, Owner::Nobody) => Some((0, p, String::new())),
                (Fit::Proven, Owner::Perhaps(o)) => Some((1, p, format!("{} belongs to it, but {} may need it too", shown(&p.at), shown(&o)))),
                (Fit::Unread(e), _) => Some((2, p, format!("{} was found, but could not be read ({e})", shown(&p.at)))),
                (Fit::Maybe, _) => Some((3, p, format!("{} may belong to it, but the mod lists no checksums to prove it", shown(&p.at)))),
            })
            .collect();
        // Of those that fit as well, the one with the name of the mod.
        may.sort_by_key(|m| (m.0, name_of(&m.1.at) != name_of(&to)));
        any |= !may.is_empty();
        to_be.push(to.clone());
        match may.into_iter().next() {
            None => open.push(format!("{} was not found", name_of(&to))),
            Some((0, p, _)) if to.exists() => open.push(format!("{} belongs to it, but another file has its place, {}", shown(&p.at), shown(&to))),
            Some((0, p, _)) => {
                found.push(shown(&p.at));
                moves.push((p.at.clone(), to));
            }
            Some((_, _, why)) => open.push(why),
        }
    }
    if !any {
        return None;
    }
    let ready = open.is_empty();
    let text = if ready {
        format!("This mod's files do not lie together, so the game can't load all of it: {} needs {} beside it.", shown(pak), found.join(" and "))
    } else {
        open.extend(moves.iter().map(|(from, _)| format!("{} belongs to it", shown(from))));
        let misses = to_be.iter().map(|p| name_of(p)).collect::<Vec<_>>().join(" and ");
        format!(
            "This mod's files do not lie together, so the game can't load all of it: {} needs {misses} beside it. {}. Deadforge moves nothing while that is so; you can move the file yourself.",
            shown(pak),
            open.join(". ")
        )
    };
    Some(Torn { text, ready, moves })
}

/// Moves the parts of the mod at `pak` beside it, when all of them are certain. Returns what was done.
pub fn put_together(addons: &Path, pak: &Path) -> Result<String, String> {
    let Some(t) = look(addons, pak) else { return Ok(format!("The files of {} lie together.", shown(pak))) };
    if !t.ready {
        return Err(t.text);
    }
    #[cfg(test)]
    super::seams::not_the_games(addons);
    super::move_all(&t.moves).map_err(|e| format!("The files of {} were not put together: Deadforge {e}.", shown(pak)))?;
    Ok(format!("The mod is in one place again. {}", moved(&t.moves)))
}

/// The numbered parts beside the mod at `pak` that go by its number but are another mod's. Fails when that can't be told.
/// With `moves`, also when a part of its own is used by another one too: that one would lose it.
pub fn parts_of_others(addons: &Path, pak: &Path, moves: bool) -> Result<Vec<PathBuf>, String> {
    let (list, dir) = (name_of(pak).to_ascii_lowercase(), pak.parent().unwrap_or(addons));
    let v = VpkArchive::open(pak).ok();
    let named = v.as_ref().map(parts_of).unwrap_or_default();
    let mut theirs = Vec::new();
    for part in parts_in(addons).into_iter().filter(|p| p.list == list && p.at.parent() == Some(dir)) {
        let backups = super::backups::of(pak);
        // A list that another program renamed still uses what is beside it.
        let renamed = files_in(dir).into_iter().filter(|p| name_of(p).to_ascii_lowercase().contains(&list) && !super::backups::same_place(p, pak));
        let renamed = renamed.filter(|p| !backups.contains(p) && lists(p, &part, false).is_some());
        let mods = folders(addons).into_iter().flat_map(|d| files_in(&d)).filter(|p| is_pak_name(&name_of(p)) && !super::backups::same_place(p, pak));
        let beside: Vec<PathBuf> = renamed.collect();
        let mut need: Vec<PathBuf> = beside.iter().cloned().chain(lists_away(addons, &part, false)).chain(mods.filter(|p| misses(p, &part))).collect();
        // Two versions of a mod can have the same first file, so all of them are read.
        need.retain(|p| lists(p, &part, true).is_some());
        if need.is_empty() {
            continue;
        }
        let own = named.get(&part.n).map(|files| fit(&part.at, files, true));
        // A part of the mod that our pack lies over goes with the pack.
        let near = || super::backups::near(&super::extra::save_dir_for(pak), pak).into_iter().chain(lists_away(addons, &part, true));
        let under = || near().find_map(|p| lists(&p, &part, true));
        let own = if matches!(own, Some(Fit::Proven)) { own } else { under().or(own) };
        let proven = need.iter().find(|p| matches!(lists(p, &part, true), Some(Fit::Proven)));
        let same = need.iter().find(|p| name_of(p).to_ascii_lowercase().contains(&list));
        // A list that can't be read may name it.
        let unread = own.is_none() && v.is_none();
        let stays = own.is_none() || (matches!(own, Some(Fit::No)) && proven.is_some());
        // A copy of the list is no other mod.
        let content = v.as_ref().map(super::backups::content_of);
        let other = |p: &PathBuf| VpkArchive::open(p).ok().map(|v| super::backups::content_of(&v)) != content;
        let shared = need.iter().find(|p| moves && beside.contains(p) && other(p));
        if let (Some(Fit::Proven), Some(other)) = (&own, shared) {
            return Err(format!(
                "{} belongs to it, but {other} may need it too. If you do not need {other}, move it to another folder, then try again",
                shown(&part.at),
                other = shown(other)
            ));
        }
        let doubt = match own {
            None if unread => need.first(),
            Some(Fit::No) if proven.is_none() => same,
            Some(Fit::Maybe | Fit::Unread(_)) => proven.or(need.iter().find(|p| beside.contains(p))),
            _ => None,
        };
        if let Some(other) = doubt {
            return Err(format!(
                "{} has the name of a part of it, but may belong to {other}. If you know that it belongs to {}, move {other} to another folder, then try again",
                shown(&part.at),
                shown(pak),
                other = shown(other)
            ));
        }
        if stays {
            theirs.push(part.at);
        }
    }
    Ok(theirs)
}

/// Which files went where.
pub fn moved(files: &[(PathBuf, PathBuf)]) -> String {
    format!("Moved {}.", files.iter().map(|(from, to)| format!("{} to {}", shown(from), shown(to))).collect::<Vec<_>>().join(", "))
}

/// The pak beside `pak` that the numbered parts of the mod `v` go by now.
pub fn with_parts_of(v: &VpkArchive, pak: &Path) -> Option<PathBuf> {
    files_in(pak.parent()?).into_iter().filter(|p| p != pak && is_pak_name(&name_of(p))).find(|p| missing_parts(v, p, true).is_empty())
}
