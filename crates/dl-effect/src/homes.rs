//! Which effect starts another one in the game, so that it plays with what that one gives it.

use std::collections::HashSet;

use crate::tree::{Node, Row};
use crate::{driving, Files};

/// Effects looked at to play one inside.
const MOST_HOMES: usize = 8;

/// Fills in the homes of every row, and whether anything names it. One that a script names plays as that says, and has no homes.
/// `begun`: of each row the children that it starts before it is told to end.
pub(crate) fn fill(rows: &mut [Row], begun: &[Vec<u32>]) {
    let (parents, begun) = (parents(rows.iter().map(|r| r.children.as_slice())), parents(begun.iter().map(Vec::as_slice)));
    let found = |i: usize| if rows[i].named { (Vec::new(), false) } else { of(i as u32, rows, &parents, &begun) };
    let all: Vec<_> = (0..rows.len()).map(found).collect();
    rows.iter_mut().zip(all).for_each(|(r, (homes, unnamed))| (r.homes, r.unnamed) = (homes, unnamed));
}

fn parents<'a>(children: impl ExactSizeIterator<Item = &'a [u32]>) -> Vec<Vec<u32>> {
    let mut parents = vec![Vec::new(); children.len()];
    for (i, own) in children.enumerate() {
        let mut seen = HashSet::new();
        for c in own.iter().map(|c| *c as usize).filter(|c| *c != i && seen.insert(*c)) {
            parents[c].push(i as u32);
        }
    }
    parents
}

/// All that `row` is below, the nearest first.
fn above(row: u32, parents: &[Vec<u32>]) -> Vec<u32> {
    let (mut seen, mut below, mut above) = (HashSet::from([row]), vec![row], Vec::new());
    while !below.is_empty() {
        below = below.iter().flat_map(|b| &parents[*b as usize]).copied().filter(|p| seen.insert(*p)).collect();
        above.extend(&below);
    }
    above
}

/// The likeliest first: those that a script names, those below no other, those with a starter of their own, those that nothing
/// names, and those for which no starter was found; each the nearest first. One with a starter of its own is in none of the
/// last two. Beside them, whether nothing names it.
fn of(row: u32, rows: &[Row], parents: &[Vec<u32>], begun: &[Vec<u32>]) -> (Vec<u32>, bool) {
    let path = |i: u32| rows[i as usize].path.as_str();
    let above = above(row, parents);
    let is_named = |p: u32| rows[p as usize].named;
    // Below another it is as that one is.
    let leads_nowhere =
        |p: u32| !is_named(p) && !driving::started(path(p)) && (driving::unnamed(path(p)) || driving::unstarted(path(p)) || !parents[p as usize].is_empty());
    let unnamed = !driving::unstarted(path(row))
        && leads_nowhere(row)
        && above.iter().all(|p| leads_nowhere(*p))
        && above.iter().chain([&row]).any(|p| driving::unnamed(path(*p)));
    let place = |p: u32| match path(p) {
        _ if is_named(p) => Some(0),
        path if driving::started(path) && !parents[p as usize].is_empty() => Some(2),
        _ if !parents[p as usize].is_empty() => None,
        path if driving::unnamed(path) => Some(3),
        path if driving::unstarted(path) => Some(4),
        _ => Some(1),
    };
    let most = if driving::started(path(row)) { 2 } else { 4 };
    let mut homes: Vec<(u8, u32)> = above.into_iter().filter_map(|p| Some((place(p).filter(|at| *at <= most)?, p))).collect();
    homes.sort_by_key(|(at, _)| *at);
    homes.truncate(MOST_HOMES);
    // That nothing starts the one it plays in says more.
    let unnamed = unnamed && {
        let plays = self::above(row, begun);
        homes.iter().find(|(_, p)| plays.contains(p)).is_none_or(|(at, _)| *at < 4)
    };
    (homes.into_iter().map(|(_, p)| p).collect(), unnamed)
}

/// The first of `homes` that plays `path`, and where.
pub fn home<'a>(path: &str, homes: &'a [String], files: &dyn Files) -> Option<(&'a str, Vec<usize>)> {
    homes.iter().find_map(|h| Some((h.as_str(), place(&crate::tree(h, files).ok()?, path)?)))
}

/// Where the effect plays `path` before it is told to end.
fn place(root: &Node, path: &str) -> Option<Vec<usize>> {
    root.children.iter().enumerate().filter(|(_, c)| c.at.found && !c.at.disabled && !c.at.end_cap).find_map(|(i, c)| {
        let below = if c.at.path == path { Vec::new() } else { place(c, path)? };
        Some([vec![i], below].concat())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::info::Plays;
    use crate::Look;

    fn row(path: &str, named: bool, children: &[u32]) -> Row {
        Row {
            path: format!("particles/{path}.vpcf_c"),
            classes: Vec::new(),
            children: children.to_vec(),
            plays: Plays::Nothing,
            look: Look::default(),
            uses: Vec::new(),
            alike: 0,
            named,
            homes: Vec::new(),
            unnamed: false,
        }
    }

    fn fill_all(rows: &mut [Row]) {
        let begun: Vec<_> = rows.iter().map(|r| r.children.clone()).collect();
        fill(rows, &begun);
    }

    #[test]
    fn a_script_counts_before_what_nothing_starts() {
        let row = |named: bool, children: &[u32]| row("", named, children);
        // 0 and 1 start each other; 2 is under 3, which nothing starts, and 4, which a script names and 5 starts too.
        let mut rows = [row(false, &[1]), row(false, &[0, 0]), row(false, &[0]), row(false, &[2]), row(true, &[2, 4]), row(false, &[4])];
        fill_all(&mut rows);
        let homes: Vec<&[u32]> = rows.iter().map(|r| r.homes.as_slice()).collect();
        assert_eq!(homes, [&[4, 3, 5][..], &[4, 3, 5], &[4, 3, 5], &[], &[], &[]]);
        let mut many = vec![row(false, &[])];
        many.extend((0..20).map(|_| row(false, &[0])));
        fill_all(&mut many);
        assert_eq!(many[0].homes, [1, 2, 3, 4, 5, 6, 7, 8]);
        many[1].path = "particles/abilities/warden/warden_high_alert_buff.vpcf_c".into();
        fill_all(&mut many);
        assert_eq!(many[0].homes, [2, 3, 4, 5, 6, 7, 8, 9], "the one that nothing starts comes last");
        many.truncate(2);
        fill_all(&mut many);
        assert_eq!(many[0].homes, [1], "there is no other");
        many[0].path = "particles/trooper/trooper_death_smoke.vpcf_c".into();
        fill_all(&mut many);
        assert!(many[0].homes.is_empty(), "a model starts it on its own");
    }

    #[test]
    fn nothing_names_it_only_while_nothing_above_is_named() {
        let (under, top) = ("abilities/abrams/abrams_charge_edge", "abilities/abrams/abrams_charge_dust_anime");
        let told = |rows: &mut [Row]| {
            fill_all(rows);
            rows.iter().map(|r| (r.homes.clone(), r.unnamed)).collect::<Vec<_>>()
        };
        let mut rows = [row(under, false, &[]), row(top, false, &[0, 2]), row("trooper/trooper_death_smoke", false, &[])];
        assert_eq!(told(&mut rows), [(vec![1], true), (vec![], true), (vec![], false)], "a model starts the last, so it is not inside");
        rows[2].children.push(0);
        assert_eq!(told(&mut rows)[0], (vec![2, 1], false), "what a model starts comes first");
        rows[1].children.pop();
        assert_eq!(told(&mut rows)[0], (vec![2, 1], false), "on its own too");
        rows[1].named = true;
        assert_eq!(told(&mut rows)[..2], [(vec![1, 2], false), (vec![], false)], "a script of a mod names it");
        rows[2].path = "particles/new.vpcf_c".into();
        rows[1].named = false;
        assert_eq!(told(&mut rows)[0], (vec![2, 1], false), "of an effect that the list does not know, nothing is said");
        let mut below = [row(top, false, &[1, 2]), row("new", false, &[2]), row("newer", false, &[])];
        assert_eq!(told(&mut below).iter().map(|(_, unnamed)| *unnamed).collect::<Vec<_>>(), [true; 3], "nor does anything name what only that one starts");
        below[0].path = "particles/abilities/warden/warden_high_alert_buff.vpcf_c".into();
        assert_eq!(told(&mut below).iter().map(|(_, unnamed)| *unnamed).collect::<Vec<_>>(), [false; 3], "that nothing starts it is said already");
        below[1].path = format!("particles/{under}.vpcf_c");
        assert!(!told(&mut below)[1].1, "whether it is in the list or not");
        fill(&mut below, &[vec![], vec![], vec![]]);
        assert!(below[1].unnamed, "it plays on its own when that one starts it only at the end");
    }
}
