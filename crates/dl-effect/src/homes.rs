//! Which effect starts another one in the game, so that it plays with what that one gives it.

use std::collections::HashSet;

use crate::tree::{Node, Row};
use crate::{driving, Files};

/// Effects looked at to play one inside.
const MOST_HOMES: usize = 8;

/// Fills in the homes of every row. One that a script names plays as that says, and has none.
pub(crate) fn fill(rows: &mut [Row]) {
    let mut parents = vec![Vec::new(); rows.len()];
    for (i, row) in rows.iter().enumerate() {
        let mut seen = HashSet::new();
        for c in row.children.iter().map(|c| *c as usize).filter(|c| *c != i && seen.insert(*c)) {
            parents[c].push(i as u32);
        }
    }
    let homes: Vec<_> = (0..rows.len()).map(|i| if rows[i].named { Vec::new() } else { of(i as u32, rows, &parents) }).collect();
    rows.iter_mut().zip(homes).for_each(|(r, h)| r.homes = h);
}

/// The likeliest first: those that a script names, then those below no other, of these last the ones for which no starter was
/// found; each the nearest first. One with a starter of its own is not played inside the latter.
fn of(row: u32, rows: &[Row], parents: &[Vec<u32>]) -> Vec<u32> {
    let (mut seen, mut below) = (HashSet::from([row]), vec![row]);
    let (mut named, mut tops, mut unstarted) = (Vec::new(), Vec::new(), Vec::new());
    while !below.is_empty() {
        below = below.iter().flat_map(|b| &parents[*b as usize]).copied().filter(|p| seen.insert(*p)).collect();
        for p in &below {
            if rows[*p as usize].named {
                named.push(*p);
            } else if parents[*p as usize].is_empty() {
                if driving::unstarted(&rows[*p as usize].path) { &mut unstarted } else { &mut tops }.push(*p);
            }
        }
    }
    if driving::started(&rows[row as usize].path) {
        unstarted.clear();
    }
    named.extend(tops.into_iter().chain(unstarted));
    named.truncate(MOST_HOMES);
    named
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

    #[test]
    fn a_script_counts_before_what_nothing_starts() {
        let row = |named: bool, children: &[u32]| Row {
            path: String::new(),
            classes: Vec::new(),
            children: children.to_vec(),
            plays: Plays::Nothing,
            look: Look::default(),
            uses: Vec::new(),
            alike: 0,
            named,
            homes: Vec::new(),
        };
        // 0 and 1 start each other; 2 is under 3, which nothing starts, and 4, which a script names and 5 starts too.
        let mut rows = [row(false, &[1]), row(false, &[0, 0]), row(false, &[0]), row(false, &[2]), row(true, &[2, 4]), row(false, &[4])];
        fill(&mut rows);
        let homes: Vec<&[u32]> = rows.iter().map(|r| r.homes.as_slice()).collect();
        assert_eq!(homes, [&[4, 3, 5][..], &[4, 3, 5], &[4, 3, 5], &[], &[], &[]]);
        let mut many = vec![row(false, &[])];
        many.extend((0..20).map(|_| row(false, &[0])));
        fill(&mut many);
        assert_eq!(many[0].homes, [1, 2, 3, 4, 5, 6, 7, 8]);
        many[1].path = "particles/abilities/warden/warden_high_alert_buff.vpcf_c".into();
        fill(&mut many);
        assert_eq!(many[0].homes, [2, 3, 4, 5, 6, 7, 8, 9], "the one that nothing starts comes last");
        many.truncate(2);
        fill(&mut many);
        assert_eq!(many[0].homes, [1], "there is no other");
        many[0].path = "particles/trooper/trooper_death_smoke.vpcf_c".into();
        fill(&mut many);
        assert!(many[0].homes.is_empty(), "a model starts it on its own");
    }
}
