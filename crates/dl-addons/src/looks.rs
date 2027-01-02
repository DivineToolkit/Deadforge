//! What is in the mods: how much of what, which of them change the same files, and what is missing.

use std::collections::{BTreeMap, HashMap};

use s2_vpk::{VpkArchive, VpkEntry};

use crate::files::{is_cut, same_file};
use crate::torn::lacking;
use crate::Addons;

/// What is in a mod.
pub struct Looks {
    pub id: String,
    pub archive: VpkArchive,
    /// How many files of each kind it has, by their ending.
    pub kinds: BTreeMap<String, usize>,
    /// The other mods that are on and have some of its files, but not the same, and how many. The one the game takes first is first.
    pub clashes: Vec<(String, usize)>,
    /// The end of its file is missing.
    pub cut: bool,
    /// Its numbered parts that are not there, or not its own.
    pub gone: Vec<String>,
}

impl Addons<'_> {
    /// Looks into the mods with these library ids, and compares those of them that are on. One that does not open is left out.
    pub fn looks(&self, ids: &[String]) -> Vec<Looks> {
        let open = |id: &String| {
            let pak = self.mod_at(id).ok()?;
            let archive = VpkArchive::open(&pak).ok()?;
            let mut kinds = BTreeMap::new();
            for e in archive.entries().iter() {
                *kinds.entry(e.extension().to_ascii_lowercase()).or_default() += 1;
            }
            let (cut, gone) = (is_cut(&archive), lacking(&archive, &pak));
            Some(Looks { id: id.clone(), archive, kinds, clashes: Vec::new(), cut, gone })
        };
        let mut all: Vec<Looks> = ids.iter().filter_map(open).collect();
        let clashes = clashes(&all);
        for (l, c) in all.iter_mut().zip(clashes) {
            l.clashes = c;
        }
        all
    }
}

/// For each of the mods that are on, those that have another file of the same path.
fn clashes(all: &[Looks]) -> Vec<Vec<(String, usize)>> {
    let slot = |l: &Looks| dl_game::addons::parse_slot(&l.id);
    let mut on: Vec<usize> = (0..all.len()).filter(|n| slot(&all[*n]).is_some()).collect();
    on.sort_by_key(|n| slot(&all[*n]));
    let mut holders: HashMap<String, Vec<(usize, VpkEntry)>> = HashMap::new();
    for (at, n) in on.iter().enumerate() {
        for e in all[*n].archive.entries().iter() {
            let have = holders.entry(e.path().to_ascii_lowercase()).or_default();
            if have.last().is_none_or(|(other, _)| *other != at) {
                have.push((at, e));
            }
        }
    }
    let mut with = vec![BTreeMap::<usize, usize>::new(); on.len()];
    for have in holders.values() {
        for (i, (a, x)) in have.iter().enumerate() {
            for (b, y) in &have[i + 1..] {
                // Nothing is said of one that can't be read.
                if same_file((&all[on[*a]].archive, *x), (&all[on[*b]].archive, *y)) == Some(false) {
                    *with[*a].entry(*b).or_default() += 1;
                    *with[*b].entry(*a).or_default() += 1;
                }
            }
        }
    }
    let mut out = vec![Vec::new(); all.len()];
    for (n, with) in on.iter().zip(with) {
        out[*n] = with.into_iter().map(|(m, files)| (all[on[m]].id.clone(), files)).collect();
    }
    out
}
