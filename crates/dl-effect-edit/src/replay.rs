//! Saved changes made again on another version of the file.

use s2_kv3::{same_values, NodeRef, Val};
use s2_particle::{List, ParticleFile};

use crate::op::{At, Change, On, Op, Step};
use crate::refusal::{Refusal, Why};
use crate::session::{read, Lost, Saved};
use crate::{Bytes, Files, Session, Starts};

const NOT_AGAIN: &str = "Your changes were not made again.";
const ELSEWHERE: &str = "The new version of the file does not have it, or has another number of them, so it is not sure which one is meant.";
const LONGER: &str = "The list has another length in the new version of the file, so it is not sure which entry is meant.";

/// A part or child as stored: its class or file, and its settings.
struct Row<'a> {
    name: String,
    fields: Vec<(&'a str, NodeRef<'a>)>,
}

impl Row<'_> {
    fn is(&self, other: &Row) -> bool {
        let has = |(k, v): &(&str, NodeRef)| other.fields.iter().any(|(l, w)| k == l && same_values(*v, *w));
        self.name == other.name && self.fields.len() == other.fields.len() && self.fields.iter().all(has)
    }

    fn get(&self, setting: &str) -> Option<NodeRef<'_>> {
        self.fields.iter().find(|(k, _)| *k == setting).map(|(_, v)| *v)
    }

    /// How many settings are not the same in both, or only in one: those that say what it works on, then the others.
    fn apart(&self, other: &Row) -> (usize, usize) {
        let only = other.fields.iter().map(|(k, _)| *k).filter(|k| self.get(k).is_none());
        let (mut on, mut rest) = (0, 0);
        for k in self.fields.iter().map(|(k, _)| *k).chain(only) {
            let both = self.get(k).zip(other.get(k));
            if both.is_some_and(|(a, b)| same_values(a, b)) {
                continue;
            }
            let is_on = match () {
                () if is_path(k) => ends(&self.name, self.get(k)) != ends(&other.name, other.get(k)),
                () if is_place(k) => both.is_none_or(|(a, b)| point(a) != point(b)),
                () => says_on_what(k),
            };
            *(if is_on { &mut on } else { &mut rest }) += 1;
        }
        (on, rest)
    }
}

/// Settings that name an attribute or a control point.
fn says_on_what(setting: &str) -> bool {
    setting.starts_with("m_n") && ["Field", "Attribute", "ControlPoint", "CP"].iter().any(|n| setting.contains(n))
}

/// Settings with a control point inside.
fn is_place(setting: &str) -> bool {
    setting.contains("Transform") || setting.contains("transform")
}

/// Settings that lead from one control point to another.
fn is_path(setting: &str) -> bool {
    setting == "m_PathParams" || setting == "m_PathParameters"
}

/// The control points where the path of a part starts, bends and ends: 0, none and 0 when not stored, but lightning
/// without a path ends at 1.
fn ends(class: &str, path: Option<NodeRef>) -> [i64; 3] {
    let stored = |name: &str| match path?.value {
        Val::Object(m) => m.iter().find(|(k, _)| k == name).and_then(|(_, v)| NodeRef::from(v).as_i64()),
        _ => None,
    };
    let end = i64::from(path.is_none() && class == "C_OP_LightningSnapshotGenerator");
    [("m_nStartControlPointNumber", 0), ("m_nMidControlPointNumber", -1), ("m_nEndControlPointNumber", end)].map(|(k, unset)| stored(k).unwrap_or(unset))
}

/// The control point of a place, 0 when it names none. Old files hold the number alone.
fn point(place: NodeRef) -> i64 {
    let of = match place.value {
        Val::Object(m) => m.iter().find(|(k, _)| k == "m_nControlPoint").and_then(|(_, v)| NodeRef::from(v).as_i64()),
        _ => place.as_i64(),
    };
    of.unwrap_or(0)
}

/// What stands in the list of parts or children that `on` is about; an empty place is `None`.
fn rows<'a>(file: &'a ParticleFile, on: &On) -> Vec<Option<Row<'a>>> {
    match on {
        On::System => Vec::new(),
        On::Part { list, .. } => parts(file, *list),
        On::Child { .. } => children(file),
    }
}

fn parts(file: &ParticleFile, list: List) -> Vec<Option<Row<'_>>> {
    file.system().functions(list).iter().map(|e| e.function().map(|f| Row { name: f.class().to_owned(), fields: f.fields().collect() })).collect()
}

fn children(file: &ParticleFile) -> Vec<Option<Row<'_>>> {
    file.system().children().iter().map(|c| Some(Row { name: c.name().unwrap_or_default().to_owned(), fields: c.fields().collect() })).collect()
}

/// Where the one at `i` of the old list stands in the new one, when sure: the unchanged ones first, then the least different.
fn moved(old: &[Option<Row>], new: &[Option<Row>], i: usize) -> Option<usize> {
    let name = &old.get(i)?.as_ref()?.name;
    let of_name = |l: &[Option<Row>]| -> Vec<usize> { (0..l.len()).filter(|i| l.get(*i).and_then(Option::as_ref).is_some_and(|r| r.name == *name)).collect() };
    let (was, mut free) = (of_name(old), of_name(new));
    if was.len() != free.len() {
        return None;
    }
    let same = |a: usize, b: usize| matches!((old.get(a), new.get(b)), (Some(Some(a)), Some(Some(b))) if a.is(b));
    let (mut kept, mut rest) = (Vec::new(), Vec::new());
    for a in was {
        match free.iter().position(|b| same(a, *b)) {
            Some(n) => kept.push((a, free.remove(n))),
            None => rest.push(a),
        }
    }
    if let Some((_, b)) = kept.iter().find(|(a, _)| *a == i) {
        return Some(*b);
    }
    let apart = |a: usize, b: usize| Some(old.get(a)?.as_ref()?.apart(new.get(b)?.as_ref()?));
    let least = free.iter().filter_map(|b| apart(i, *b)).min()?;
    // One that works on something else is another part.
    if least.0 > 0 {
        return None;
    }
    let near: Vec<usize> = free.into_iter().filter(|b| apart(i, *b) == Some(least)).collect();
    let first = *near.first()?;
    let rivals: Vec<usize> = rest.into_iter().filter(|a| apart(*a, first) <= Some(least)).collect();
    // Only twins may be as near, on either side: those go by order.
    let twins = |l: &[Option<Row>], of: &[usize], one: usize| of.iter().all(|n| matches!((l.get(*n), l.get(one)), (Some(Some(a)), Some(Some(b))) if a.is(b)));
    if near.len() != rivals.len() || !twins(new, &near, first) || !twins(old, &rivals, i) {
        return None;
    }
    let to = *near.get(rivals.iter().position(|a| *a == i)?)?;
    kept.iter().all(|(a, b)| (*a < i) == (*b < to)).then_some(to)
}

/// The place in the new list for something put at `i` of the old one: before the same neighbour.
fn spot(old: &[Option<Row>], new: &[Option<Row>], i: usize) -> usize {
    if i >= old.len() {
        new.len()
    } else {
        moved(old, new, i).unwrap_or(i.min(new.len()))
    }
}

fn on(target: &On, old: &ParticleFile, new: &ParticleFile) -> Result<On, Why> {
    let to = |i: usize| moved(&rows(old, target), &rows(new, target), i).ok_or_else(|| Why::detailed(ELSEWHERE, format_args!("{target:?}")));
    Ok(match target {
        On::System => On::System,
        On::Part { list, index, class } => On::Part { list: *list, index: to(*index)?, class: class.clone() },
        On::Child { index, name } => On::Child { index: to(*index)?, name: name.clone() },
    })
}

/// How long the lists are that `at` picks an item of; with `last` also the one it ends at.
fn lengths(file: &ParticleFile, at: &At, last: bool) -> Vec<usize> {
    let of = |i: usize| rows(file, &at.on).into_iter().nth(i).flatten().map(|r| r.fields);
    let fields = match &at.on {
        On::System => Some(file.system().members().collect()),
        On::Part { index, .. } | On::Child { index, .. } => of(*index),
    };
    let (fields, mut node, mut out): (Vec<(&str, NodeRef)>, Option<NodeRef>, _) = (fields.unwrap_or_default(), None, Vec::new());
    for (n, step) in at.path.iter().enumerate() {
        node = match (step, node) {
            (Step::Field(k), None) if n == 0 => fields.iter().find(|(x, _)| x == k).map(|(_, v)| *v),
            (Step::Field(k), Some(NodeRef { value: Val::Object(m), .. })) => m.iter().find(|(x, _)| x == k).map(|(_, v)| v.into()),
            (Step::Field(_), _) => None,
            (Step::Item(i), list) => {
                out.push(list.map_or(0, |l| l.items().count()));
                list.and_then(|l| l.items().nth(*i))
            }
        };
    }
    if last {
        out.push(node.map_or(0, |l| l.items().count()));
    }
    out
}

/// `at` in the new file. An item is sure only where the lists are as long as they were.
fn place(at: &At, last: bool, old: &ParticleFile, new: &ParticleFile) -> Result<At, Why> {
    let to = At { on: on(&at.on, old, new)?, path: at.path.clone() };
    if lengths(old, at, last) == lengths(new, &to, last) {
        Ok(to)
    } else {
        Err(Why::detailed(LONGER, format_args!("{at:?}")))
    }
}

/// The change as the new file needs it: made to the same part, wherever that stands now.
fn aligned(op: &Op, old: &ParticleFile, new: &ParticleFile) -> Result<Op, Why> {
    let mut op = op.clone();
    match &mut op {
        Op::Set { at, .. } | Op::Reset { at } => *at = place(at, false, old, new)?,
        Op::AddItem { at, index, .. } => {
            // One put at the end goes to the end.
            let is_last = lengths(old, at, true).last() == Some(index);
            *at = place(at, !is_last, old, new)?;
            if is_last {
                *index = lengths(new, at, true).last().copied().unwrap_or(*index);
            }
        }
        Op::RemoveItem { at, .. } | Op::MoveItem { at, .. } => *at = place(at, true, old, new)?,
        Op::Turn { target: o, .. } | Op::Duplicate { target: o } | Op::Remove { target: o } => *o = on(o, old, new)?,
        Op::Move { target, to } => {
            let (was, now) = (rows(old, target), rows(new, target));
            // The last place stays the last.
            *to = if *to + 1 >= was.len() { now.len().saturating_sub(1) } else { spot(&was, &now, *to) };
            *target = on(target, old, new)?;
        }
        Op::Insert { list, index, .. } => *index = spot(&parts(old, *list), &parts(new, *list), *index),
        Op::InsertChild { index, .. } | Op::AddChild { index, .. } => *index = spot(&children(old), &children(new), *index),
        Op::Renumber { .. } | Op::Replace { .. } => {}
    }
    Ok(op)
}

impl Session {
    /// Makes the changes `saved` on `old` again on `new`, as one step, and tells those that do not fit.
    pub fn replay(path: &str, old: &[u8], new: Bytes, starts: Starts, saved: Saved, files: &dyn Files) -> Result<(Session, Vec<Lost>), Refusal> {
        if !saved.starts_from(old) {
            return Err(Why::plain("The list of changes belongs to another file.").refuse(NOT_AGAIN));
        }
        let mut s = Session::open(path, new, starts)?;
        let old = read(old).map_err(|w| w.refuse(NOT_AGAIN))?;
        let changes: Vec<Change> = saved.into_changes().collect();
        // Most often all that fit are fine together. Else each is judged alone, to find those that are not.
        let (file, made, lost) = s.again(&old, &changes, starts, None);
        let (plan, lost) = match s.finish("your changes on the new file", file, made, files) {
            Ok(p) => (p, lost),
            Err(_) => {
                let (file, made, lost) = s.again(&old, &changes, starts, Some(files));
                (s.finish("your changes on the new file", file, made, files).map_err(|w| w.refuse(NOT_AGAIN))?, lost)
            }
        };
        s.commit(plan);
        Ok((s, lost))
    }

    /// The file with every change that fits it, those, and the others. With `judge` each must leave a file the game takes.
    fn again(&self, old: &ParticleFile, changes: &[Change], starts: Starts, judge: Option<&dyn Files>) -> (ParticleFile, Vec<Change>, Vec<Lost>) {
        let (mut old, mut file) = (old.clone(), self.file().clone());
        let (mut made, mut lost) = (Vec::new(), Vec::new());
        for change in changes {
            let lead = change.op.lead();
            let step = aligned(&change.op, &old, &file).map_err(|w| w.refuse(&lead)).and_then(|op| {
                let mut next = file.clone();
                // Another version of the file may have held another value.
                let was =
                    op.apply(&mut next, starts).map_err(|r| if r.reopen { Why::detailed(ELSEWHERE, r.detail.unwrap_or_default()).refuse(&lead) } else { r })?;
                if let Some(files) = judge {
                    self.finish("", next.clone(), Vec::new(), files).map_err(|w| w.refuse(&lead))?;
                }
                Ok((next, Change::new(op, was)))
            });
            match step {
                Ok((next, change)) => {
                    file = next;
                    made.push(change);
                }
                Err(why) => lost.push(Lost { change: change.clone(), why }),
            }
            // On the file it was made on it fits.
            let mut next = old.clone();
            if change.op.apply(&mut next, starts).is_ok() {
                old = next;
            }
        }
        (file, made, lost)
    }
}

#[cfg(test)]
mod tests {
    use s2_kv3::{Node, WireType};
    use s2_testkit::Corpus;
    use s2_vpk::VpkArchive;

    use super::*;

    fn copy<'a>(l: &[Option<Row<'a>>]) -> Vec<Option<Row<'a>>> {
        l.iter().map(|r| r.as_ref().map(|r| Row { name: r.name.clone(), fields: r.fields.clone() })).collect()
    }

    /// An update changes one setting in both parts of a pair, for every pair and value of both that differs in the game's files.
    #[test]
    #[ignore = "reads the installed game"]
    fn pairs_of_game_parts_that_a_change_of_both_leaves_unsure() {
        let pack = VpkArchive::open(Corpus::open().unwrap().install().game_vpk()).unwrap();
        let values = [1.0e30, 2.0e30].map(|v| Node::new(WireType::Double, Val::Double(v)));
        let (mut files, mut cases, mut lost, mut in_files, mut wrong) = (0, 0, 0, 0, 0);
        for entry in pack.entries().iter().filter(|e| e.path().to_string().ends_with(".vpcf_c")) {
            let Ok(file) = ParticleFile::read(&pack.read(entry).unwrap()) else { continue };
            files += 1;
            let before = lost;
            for old in List::ALL.iter().map(|l| parts(&file, *l)) {
                for (a, b) in (0..old.len()).flat_map(|b| (0..b).map(move |a| (a, b))) {
                    let (Some(Some(one)), Some(Some(two))) = (old.get(a), old.get(b)) else { continue };
                    if one.name != two.name {
                        continue;
                    }
                    for (key, value) in &one.fields {
                        if says_on_what(key) || is_place(key) || is_path(key) || two.fields.iter().all(|(k, v)| k != key || v.to_value() == value.to_value()) {
                            continue;
                        }
                        let mut new = copy(&old);
                        for (at, value) in [a, b].into_iter().zip(&values) {
                            let row = new.get_mut(at).unwrap().as_mut().unwrap();
                            row.fields.retain(|(k, _)| k != key);
                            row.fields.push((*key, value.into()));
                        }
                        cases += 1;
                        let to = [a, b].map(|i| moved(&old, &new, i));
                        lost += usize::from(to.contains(&None));
                        // Of twins either one is right.
                        let twin = |to: usize, i: usize| old.get(to).zip(old.get(i)).is_some_and(|(a, b)| matches!((a, b), (Some(a), Some(b)) if a.is(b)));
                        wrong += usize::from(to.iter().zip([a, b]).any(|(to, i)| to.is_some_and(|to| to != i && !twin(to, i))));
                    }
                }
            }
            in_files += usize::from(lost > before);
        }
        println!("{files} files, {cases} changes of both: {lost} unsure in {in_files} files, {wrong} wrong");
        assert!(files > 15_000 && wrong == 0 && in_files < files / 10);
    }
}
