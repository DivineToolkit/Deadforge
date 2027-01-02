//! A mod in several files that do not lie together: a crash in the middle of a move leaves it so. Nothing is moved unasked.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use s2_vpk::{VpkArchive, VpkEntry};
use serde::Serialize;

use crate::files::{backups_of, content_of, files_in, name_of, same_place};
use crate::{is_pak_name, Addons, DISABLED};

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

/// The numbered parts of the mod `v` that are not beside `pak`, end too early or are not its own.
pub(crate) fn lacking(v: &VpkArchive, pak: &Path) -> Vec<String> {
    let mut all = missing_parts(v, pak, false);
    let short = v.data_missing().unwrap_or_default().into_iter().filter(|n| *n != s2_vpk::EMBEDDED_ARCHIVE);
    all.extend(short.map(|n| part_name(pak, n)));
    all.sort();
    all.dedup();
    all
}

/// The numbered parts of the mod `v` by number, and where they lie beside `pak`.
pub(crate) fn parts_beside(v: &VpkArchive, pak: &Path) -> Vec<(u16, PathBuf)> {
    parts_of(v).into_keys().map(|n| (n, pak.with_file_name(part_name(pak, n)))).collect()
}

/// Whether `beside` is not the part of the mod at `pak` that its name says, but `away`, of the same name, is.
pub(crate) fn only_away_fits(pak: &Path, beside: &Path, away: &Path) -> bool {
    let name = name_of(beside).to_ascii_lowercase();
    let n = name.strip_suffix(".vpk").and_then(|s| s.rsplit_once('_')?.1.parse::<u16>().ok());
    let Ok(v) = VpkArchive::open(pak) else { return false };
    let Some(files) = n.and_then(|n| parts_of(&v).remove(&n)) else { return false };
    matches!(fit(beside, &files, false), Fit::No) && matches!(fit(away, &files, false), Fit::Proven | Fit::Maybe)
}

/// A numbered part in addons or among the mods that are off.
struct Part {
    at: PathBuf,
    n: u16,
    /// The name of the list it goes by.
    list: String,
}

/// Whether the mod at `pak` lists this part, and it could be the one. Without `every`, one file of it is read.
fn lists(pak: &Path, part: &Part, every: bool) -> Option<Fit> {
    let v = VpkArchive::open(pak).ok()?;
    let parts = parts_of(&v);
    Some(fit(&part.at, parts.get(&part.n)?, every)).filter(|f| !matches!(f, Fit::No))
}

/// What else a part may belong to.
enum Owner {
    Nobody,
    /// The mod beside it uses it.
    Sure,
    /// This file may need it.
    Perhaps(PathBuf),
}

/// Whether the mod at `pak` has no such part of its own, and this one could be it.
fn misses(pak: &Path, part: &Part) -> bool {
    lists(pak, part, false).is_some() && VpkArchive::open(pak).is_ok_and(|v| missing_parts(&v, pak, false).contains(&part_name(pak, part.n)))
}

/// Whether the list `p` may need the file at `part`. One that can't be read may.
fn may_need(p: &Path, part: &Part) -> bool {
    match VpkArchive::open(p) {
        Ok(_) => lists(p, part, true).is_some(),
        Err(_) => std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() > 0),
    }
}

/// A mod whose files do not lie together.
#[derive(Serialize)]
pub struct Torn {
    /// What lies where, for the creator.
    pub text: String,
    /// Every missing part is found for certain, and its place is free.
    pub ready: bool,
    #[serde(skip)]
    pub(crate) moves: Vec<(PathBuf, PathBuf)>,
    /// Files that may belong to it, and why they are not moved.
    #[serde(skip)]
    pub(crate) doubts: Vec<String>,
}

impl Torn {
    /// `text`, with what to press when that helps.
    pub(crate) fn with_way_out(&self) -> String {
        format!("{}{}", self.text, if self.ready { " Press \"Put it together\" on the mod first." } else { "" })
    }
}

/// `addons`, or `addons\_disabled`.
fn folder(p: &Path) -> &'static str {
    if p.parent().is_some_and(|d| d.ends_with(DISABLED)) {
        "addons\\_disabled"
    } else {
        "addons"
    }
}

pub(crate) fn shown(p: &Path) -> String {
    format!("{}\\{}", folder(p), name_of(p))
}

impl Addons<'_> {
    fn parts_in(&self) -> Vec<Part> {
        let one = |at: PathBuf| {
            let name = name_of(&at).to_ascii_lowercase();
            let (pak, n) = name.strip_suffix(".vpk")?.rsplit_once('_')?;
            let (n, list) = (n.parse().ok()?, format!("{pak}_dir.vpk"));
            is_pak_name(&list).then_some(Part { at, n, list })
        };
        self.folders().iter().flat_map(|d| files_in(d)).filter_map(one).collect()
    }

    /// The lists of the part's number in the other folder that miss it there: our backups, or those that another program renamed.
    fn lists_away(&self, part: &Part, backup: bool) -> Vec<PathBuf> {
        let other = self.folders().into_iter().find(|d| part.at.parent() != Some(d)).unwrap_or_default();
        let there = Part { at: other.join(name_of(&part.at)), n: part.n, list: part.list.clone() };
        let backups = backups_of(&other.join(&part.list));
        let found = files_in(&other).into_iter().filter(|p| {
            let name = name_of(p).to_ascii_lowercase();
            name.contains(&part.list) && name != part.list && backups.contains(p) == backup
        });
        found.filter(|p| lists(p, part, true).is_some() && lists(p, &there, false).is_none()).collect()
    }

    fn owner(&self, part: &Part, pak: &Path) -> Owner {
        let dir = part.at.parent().unwrap_or(&self.dir);
        if lists(&dir.join(&part.list), part, false).is_some() {
            return Owner::Sure;
        }
        // Other programs turn a mod off by giving its list another name, and our backups are lists too.
        let named = |p: &PathBuf| VpkArchive::open(p).map_or(true, |v| parts_of(&v).contains_key(&part.n));
        let beside = files_in(dir).into_iter().find(|p| name_of(p).to_ascii_lowercase().contains(&part.list) && named(p));
        // A mod under our pack can have its backup under another number.
        let packed = dir.join(&part.list);
        let under = || self.notes.under(&packed).into_iter().find(|p| lists(p, part, false).is_some());
        // The mod of that number in the other folder may be torn as well.
        let away = || self.folders().map(|d| d.join(&part.list)).into_iter().find(|p| !same_place(p, pak) && misses(p, part));
        let named_else = || [false, true].into_iter().flat_map(|b| self.lists_away(part, b)).next();
        beside.or_else(under).or_else(away).or_else(named_else).map_or(Owner::Nobody, Owner::Perhaps)
    }

    /// What lies where of the mod at `pak`, when a missing part of it, or what may be one, lies elsewhere.
    pub(crate) fn look(&self, pak: &Path) -> Option<Torn> {
        let all = self.parts_in();
        if all.is_empty() {
            return None;
        }
        let v = VpkArchive::open(pak).ok()?;
        let (mut moves, mut found, mut open, mut to_be, mut doubts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut any = false;
        for (n, files) in parts_of(&v) {
            let to = pak.with_file_name(part_name(pak, n));
            if !matches!(fit(&to, &files, false), Fit::No) {
                continue;
            }
            let others = all.iter().filter(|p| p.n == n && p.at != to);
            let mut may: Vec<_> = others
                .filter_map(|p| match (fit(&p.at, &files, true), self.owner(p, pak)) {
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
            let told = doubts.len();
            match may.into_iter().next() {
                None => open.push(format!("{} was not found", name_of(&to))),
                Some((0, p, _)) if to.exists() => doubts.push(format!("{} belongs to it, but another file has its place, {}", shown(&p.at), shown(&to))),
                Some((0, p, _)) => {
                    found.push(shown(&p.at));
                    moves.push((p.at.clone(), to));
                }
                Some((_, _, why)) => doubts.push(why),
            }
            open.extend(doubts.iter().skip(told).cloned());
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
        Some(Torn { text, ready, moves, doubts })
    }

    /// The numbered parts beside the mod at `pak` that go by its number but are another mod's. Fails when that can't be told.
    /// With `moves`, also when a part of its own is used by another one too: that one would lose it.
    pub(crate) fn parts_of_others(&self, pak: &Path, moves: bool) -> Result<Vec<PathBuf>, String> {
        let (list, dir) = (name_of(pak).to_ascii_lowercase(), pak.parent().unwrap_or(&self.dir));
        let v = VpkArchive::open(pak).ok();
        let named = v.as_ref().map(parts_of).unwrap_or_default();
        let mut theirs = Vec::new();
        for part in self.parts_in().into_iter().filter(|p| p.list == list && p.at.parent() == Some(dir)) {
            let backups = backups_of(pak);
            // A list that another program renamed still uses what is beside it.
            let renamed = files_in(dir).into_iter().filter(|p| name_of(p).to_ascii_lowercase().contains(&list) && !same_place(p, pak));
            let renamed = renamed.filter(|p| !backups.contains(p) && lists(p, &part, false).is_some());
            let mods = self.folders().into_iter().flat_map(|d| files_in(&d)).filter(|p| is_pak_name(&name_of(p)) && !same_place(p, pak));
            let beside: Vec<PathBuf> = renamed.collect();
            let mut need: Vec<PathBuf> = beside.iter().cloned().chain(self.lists_away(&part, false)).chain(mods.filter(|p| misses(p, &part))).collect();
            // Two versions of a mod can have the same first file, so all of them are read.
            need.retain(|p| lists(p, &part, true).is_some());
            if need.is_empty() {
                continue;
            }
            let own = named.get(&part.n).map(|files| fit(&part.at, files, true));
            // A part of the mod that our pack lies over goes with the pack.
            let near = || self.notes.under(pak).into_iter().chain(self.lists_away(&part, true));
            let under = || near().find_map(|p| lists(&p, &part, true));
            let own = if matches!(own, Some(Fit::Proven)) { own } else { under().or(own) };
            let proven = need.iter().find(|p| matches!(lists(p, &part, true), Some(Fit::Proven)));
            let same = need.iter().find(|p| name_of(p).to_ascii_lowercase().contains(&list));
            // A list that can't be read may name it.
            let unread = own.is_none() && v.is_none();
            let stays = own.is_none() || (matches!(own, Some(Fit::No)) && proven.is_some());
            // A copy of the list is no other mod.
            let content = v.as_ref().map(content_of);
            let other = |p: &PathBuf| VpkArchive::open(p).ok().map(|v| content_of(&v)) != content;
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

    /// Another list than the one at `pak` that may need `part`: a mod, one that is renamed, or a backup.
    fn needed_by(&self, part: &Part, pak: &Path) -> Option<PathBuf> {
        let dir = part.at.parent().unwrap_or(&self.dir);
        let beside = files_in(dir).into_iter().filter(|p| name_of(p).to_ascii_lowercase().contains(&part.list) && may_need(p, part));
        let away = || [false, true].into_iter().flat_map(|b| self.lists_away(part, b));
        let under = || self.notes.under(pak).into_iter().filter(|p| may_need(p, part));
        let mods = || self.folders().into_iter().flat_map(|d| files_in(&d)).filter(|p| is_pak_name(&name_of(p)) && misses(p, part));
        let all = beside.chain(std::iter::once_with(away).flatten()).chain(std::iter::once_with(under).flatten());
        all.chain(std::iter::once_with(mods).flatten()).find(|p| !same_place(p, pak))
    }

    /// The numbered parts that go with the mod at `pak` when it is removed: those that are its own for certain and that nothing
    /// else may need. And what may be its own but stays, with the reason. Fails when whose a part is can't be told.
    pub(crate) fn parts_to_take(&self, pak: &Path) -> Result<(Vec<PathBuf>, Vec<String>), String> {
        let (list, dir) = (name_of(pak).to_ascii_lowercase(), pak.parent().unwrap_or(&self.dir));
        let all = self.parts_in();
        let beside = || all.iter().filter(|p| p.list == list && p.at.parent() == Some(dir));
        let Ok(v) = VpkArchive::open(pak) else {
            return Ok((Vec::new(), beside().map(|p| format!("{} (the mod is damaged, so whose it is can't be told)", shown(&p.at))).collect()));
        };
        let theirs = self.parts_of_others(pak, true)?;
        let named = parts_of(&v);
        let (mut take, mut stay) = (Vec::new(), Vec::new());
        let mut sort = |part: &Part, its_name: bool| {
            let files = named.get(&part.n).filter(|_| its_name);
            let end = files.iter().flat_map(|f| f.iter()).map(|e| u64::from(e.offset()) + u64::from(e.length())).max();
            let not_its_own = match files.map(|files| fit(&part.at, files, true)) {
                Some(Fit::Unread(e)) => return Err(format!("{} could not be read ({e})", shown(&part.at))),
                Some(Fit::Proven) if std::fs::metadata(&part.at).is_ok_and(|m| Some(m.len()) == end) => None,
                Some(Fit::Proven) => Some("there is more in it than the mod lists"),
                Some(Fit::Maybe) => Some("the mod lists no checksums to prove that it is its own"),
                Some(Fit::No) => Some("it is damaged, or not what the mod lists"),
                None => Some("the mod does not list it"),
            };
            match (not_its_own, self.needed_by(part, pak)) {
                (None, None) => take.push(part.at.clone()),
                (None, Some(other)) => stay.push(format!("{} ({} may need it too)", shown(&part.at), shown(&other))),
                (Some(why), None) => stay.push(format!("{} ({why})", shown(&part.at))),
                // It is that one's.
                (Some(_), Some(_)) => {}
            }
            Ok(())
        };
        for part in beside().filter(|p| !theirs.contains(&p.at)) {
            sort(part, name_of(&part.at).eq_ignore_ascii_case(&part_name(pak, part.n)))?;
        }
        if let Some(t) = self.look(pak) {
            for part in t.moves.iter().filter_map(|(from, _)| all.iter().find(|p| p.at == *from)) {
                sort(part, true)?;
            }
            stay.extend(t.doubts);
        }
        Ok((take, stay))
    }
}

/// Which files went where.
pub(crate) fn moved(files: &[(PathBuf, PathBuf)]) -> String {
    format!("Moved {}.", files.iter().map(|(from, to)| format!("{} to {}", shown(from), shown(to))).collect::<Vec<_>>().join(", "))
}

/// The pak beside `pak` that the numbered parts of the mod `v` go by now.
pub fn with_parts_of(v: &VpkArchive, pak: &Path) -> Option<PathBuf> {
    files_in(pak.parent()?).into_iter().filter(|p| p != pak && is_pak_name(&name_of(p))).find(|p| missing_parts(v, p, true).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;
    impl crate::Notes for Nothing {
        fn under(&self, _: &Path) -> Vec<PathBuf> {
            Vec::new()
        }
    }

    /// The list of a mod whose one file, `data`, is in its second part.
    fn list(data: &[u8]) -> Vec<u8> {
        let mut tree = b"txt\0a\0b\0".to_vec();
        tree.extend(crc32fast::hash(data).to_le_bytes());
        tree.extend([0, 0, 1, 0]);
        tree.extend(0u32.to_le_bytes());
        tree.extend((data.len() as u32).to_le_bytes());
        tree.extend([0xff, 0xff, 0, 0, 0]);
        let mut all = [0x55aa_1234u32, 1, tree.len() as u32].map(u32::to_le_bytes).concat();
        all.extend(tree);
        all
    }

    #[test]
    fn the_size_leaves_out_a_file_that_only_has_the_name_of_a_part() {
        let on = std::env::temp_dir().join(format!("df_addons_size_{}", std::process::id()));
        let off = on.join(DISABLED);
        std::fs::create_dir_all(&off).unwrap();
        let data = [7; 1000];
        let list = list(&data);
        std::fs::write(on.join("pak05_dir.vpk"), &list).unwrap();
        let own = list.len() as u64 + 1000;
        let (foreign, long) = (b"another mod's".as_slice(), [1; 1500].as_slice());
        // Its part is in the other folder, beside it, or a copy is in both.
        for (beside, away) in [
            (None, Some(&data[..])),
            (Some(foreign), Some(&data[..])),
            (Some(long), Some(&data[..])),
            (Some(&data[..]), Some(foreign)),
            (Some(&data[..]), Some(&data[..])),
        ] {
            for (dir, bytes) in [(&on, beside), (&off, away)] {
                let part = dir.join("pak05_001.vpk");
                let _ = std::fs::remove_file(&part);
                if let Some(b) = bytes {
                    std::fs::write(&part, b).unwrap();
                }
            }
            for torn in [true, false] {
                let paks = Addons::new(&on, &Nothing).scan(torn);
                let what = [beside, away].map(|b| b.map(<[u8]>::len));
                assert_eq!(paks.iter().map(|p| p.bytes).collect::<Vec<_>>(), [own], "{what:?}");
            }
        }
        std::fs::remove_dir_all(&on).unwrap();
    }
}
