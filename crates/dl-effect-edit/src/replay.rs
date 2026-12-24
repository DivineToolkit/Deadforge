//! Saved changes made again on another version of the file.

use s2_particle::{List, ParticleFile};

use crate::op::{At, Change, On, Op};
use crate::refusal::{Refusal, Why};
use crate::session::{read, Lost, Saved};
use crate::{Bytes, Files, Session, Starts};

const NOT_AGAIN: &str = "Your changes were not made again.";
const ELSEWHERE: &str = "The new version of the file does not have it, or has another number of them, so it is not sure which one is meant.";

/// What stands in the list of parts or children that `on` is about; an empty place is `None`.
fn names(file: &ParticleFile, on: &On) -> Vec<Option<String>> {
    match on {
        On::System => Vec::new(),
        On::Part { list, .. } => classes(file, *list),
        On::Child { .. } => children(file),
    }
}

fn classes(file: &ParticleFile, list: List) -> Vec<Option<String>> {
    file.system().functions(list).iter().map(|e| e.function().map(|f| f.class().to_owned())).collect()
}

fn children(file: &ParticleFile) -> Vec<Option<String>> {
    file.system().children().iter().map(|c| Some(c.name().unwrap_or_default().to_owned())).collect()
}

/// Where the one at `i` of the old list stands in the new one, when that is sure: both have as many like it.
fn moved(old: &[Option<String>], new: &[Option<String>], i: usize) -> Option<usize> {
    let name = old.get(i)?.as_ref()?;
    let places = |l: &[Option<String>]| -> Vec<usize> { (0..l.len()).filter(|i| l.get(*i).and_then(Option::as_ref) == Some(name)).collect() };
    let (was, now) = (places(old), places(new));
    if was.len() != now.len() {
        return None;
    }
    now.get(was.iter().position(|x| *x == i)?).copied()
}

/// The place in the new list for something put at `i` of the old one: before the same neighbour.
fn spot(old: &[Option<String>], new: &[Option<String>], i: usize) -> usize {
    if i >= old.len() {
        new.len()
    } else {
        moved(old, new, i).unwrap_or(i.min(new.len()))
    }
}

fn on(target: &On, old: &ParticleFile, new: &ParticleFile) -> Result<On, Why> {
    let to = |i: usize| moved(&names(old, target), &names(new, target), i).ok_or_else(|| Why::detailed(ELSEWHERE, format_args!("{target:?}")));
    Ok(match target {
        On::System => On::System,
        On::Part { list, index, class } => On::Part { list: *list, index: to(*index)?, class: class.clone() },
        On::Child { index, name } => On::Child { index: to(*index)?, name: name.clone() },
    })
}

/// The change as the new file needs it: made to the same part, wherever that stands now.
fn aligned(op: &Op, old: &ParticleFile, new: &ParticleFile) -> Result<Op, Why> {
    let mut op = op.clone();
    match &mut op {
        Op::Set { at: At { on: o, .. }, .. }
        | Op::Reset { at: At { on: o, .. } }
        | Op::AddItem { at: At { on: o, .. }, .. }
        | Op::RemoveItem { at: At { on: o, .. }, .. }
        | Op::MoveItem { at: At { on: o, .. }, .. }
        | Op::Turn { target: o, .. }
        | Op::Duplicate { target: o }
        | Op::Remove { target: o } => *o = on(o, old, new)?,
        Op::Move { target, to } => {
            let (was, now) = (names(old, target), names(new, target));
            // The last place stays the last.
            *to = if *to + 1 >= was.len() { now.len().saturating_sub(1) } else { spot(&was, &now, *to) };
            *target = on(target, old, new)?;
        }
        Op::Insert { list, index, .. } => *index = spot(&classes(old, *list), &classes(new, *list), *index),
        Op::InsertChild { index, .. } | Op::AddChild { index, .. } => *index = spot(&children(old), &children(new), *index),
        Op::Renumber { .. } => {}
    }
    Ok(op)
}

impl Session {
    /// Makes the changes `saved`, which were made on `old`, again on `new`, another version of the file. Those that do not
    /// fit it are left out and told. They count as one step.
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
