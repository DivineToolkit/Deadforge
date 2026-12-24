//! Effects among others: the systems below one, and what every effect of the game is made of.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use s2_particle::{List, ParticleFile};
use serde::Serialize;

use crate::info::{Child, Counts, PartState, Plays};
use crate::open::{child, judge_drawing, lower, mark_undrawn, DARK};
use crate::sim::Program;
use crate::Files;

/// More than any effect of the game has.
const MOST_SYSTEMS: usize = 200;

/// One system of an effect with those it starts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Node {
    #[serde(flatten)]
    pub at: Child,
    pub counts: Counts,
    /// Classes of its renderers.
    pub draws: Vec<String>,
    /// This system with everything below it.
    pub plays: Plays,
    pub children: Vec<Node>,
}

/// What one file says on its own.
struct Glance {
    counts: Counts,
    classes: Vec<String>,
    draws: Vec<String>,
    /// `None` when nothing is missing and nothing is drawn: it only starts others.
    plays: Option<Plays>,
    children: Vec<Child>,
}

fn glance(path: &str, files: &dyn Files) -> Result<Glance, String> {
    let file = ParticleFile::read(&files.read(path)?).map_err(|e| format!("{path} cannot be read: {e}"))?;
    let program = Program::build(&file).map_err(|e| format!("{path} cannot be run: {e}"))?;
    let mut lists = program.lists(&file);
    let drawers = program.drawers();
    let solids: Vec<usize> = program.solids().collect();
    if let Some(l) = lists.last_mut() {
        for d in &drawers {
            l.parts.iter_mut().filter(|p| p.index == d.index).for_each(|p| judge_drawing(p, d, &program));
        }
        for p in l.parts.iter_mut().filter(|p| p.class != DARK && solids.contains(&p.index)) {
            lower(p, PartState::About, "how it looks is told once the effect is open".into());
        }
        mark_undrawn(&mut l.parts, |i| solids.contains(&i) || drawers.iter().any(|d| d.index == i));
    }
    let counts = Counts::of(&lists);
    let runs = |l: List| lists.iter().filter(move |x| x.key == l.key()).flat_map(|x| &x.parts).any(|p| !matches!(p.state, PartState::Missing | PartState::Off));
    let draws: Vec<String> = file.system().functions(List::Renderers).into_iter().filter_map(|e| Some(e.function()?.class().to_owned())).collect();
    let plays = match (counts.missing, runs(List::Emitters) && runs(List::Renderers)) {
        (0, false) if draws.is_empty() => None,
        (0, true) if counts.about + counts.unsure == 0 => Some(Plays::Alike),
        (0, true) => Some(Plays::Fully),
        (_, true) => Some(Plays::Partly),
        (_, false) => Some(Plays::Nothing),
    };
    let classes = lists.iter().flat_map(|l| &l.parts).map(|p| p.class.clone()).collect();
    Ok(Glance { counts, classes, draws, plays, children: file.system().children().iter().map(|c| child(c, files)).collect() })
}

/// What a system and those it starts make together.
fn together(own: Option<Plays>, below: impl Iterator<Item = Option<Plays>>) -> Option<Plays> {
    let all: Vec<Plays> = own.into_iter().chain(below.flatten()).collect();
    let first = *all.first()?;
    let whole = |p: &Plays| matches!(p, Plays::Alike | Plays::Fully);
    Some(match () {
        () if all.iter().all(|p| *p == first) => first,
        () if all.iter().all(whole) => Plays::Fully,
        () => Plays::Partly,
    })
}

/// The systems of the effect at `path`.
pub fn tree(path: &str, files: &dyn Files) -> Result<Node, String> {
    let root = Child { path: path.to_owned(), found: true, disabled: false, end_cap: false, delay: 0.0 };
    let mut left = MOST_SYSTEMS;
    // The effect itself must be readable; a child that is not is shown as such.
    glance(path, files)?;
    Ok(node(root, files, &mut Vec::new(), &mut left).0)
}

fn node(at: Child, files: &dyn Files, above: &mut Vec<String>, left: &mut usize) -> (Node, Option<Plays>) {
    *left = left.saturating_sub(1);
    let gone = |at: Child| Node { at: Child { found: false, ..at }, counts: Counts::default(), draws: Vec::new(), plays: Plays::Nothing, children: Vec::new() };
    if !at.found || above.contains(&at.path) || *left == 0 {
        return (gone(at), Some(Plays::Nothing));
    }
    let Ok(g) = glance(&at.path, files) else { return (gone(at), Some(Plays::Nothing)) };
    above.push(at.path.clone());
    let below: Vec<(Node, Option<Plays>)> = g.children.into_iter().map(|c| node(c, files, above, left)).collect();
    above.pop();
    let plays = together(g.plays, below.iter().filter(|(n, _)| !n.at.disabled).map(|(_, p)| *p));
    let children = below.into_iter().map(|(n, _)| n).collect();
    (Node { at, counts: g.counts, draws: g.draws, plays: plays.unwrap_or(Plays::Nothing), children }, plays)
}

/// One effect of an [`Index`]; numbers stand for places in its lists.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub path: String,
    pub classes: Vec<u16>,
    pub children: Vec<u32>,
    pub plays: Plays,
}

/// What effects are made of, to search in.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Index {
    pub classes: Vec<String>,
    pub files: Vec<Row>,
}

/// One file read for an [`Index`]; `None` when it cannot be read.
#[derive(Debug, Clone)]
pub struct Entry(Option<(Vec<String>, Option<Plays>, Vec<String>)>);

/// Reads `paths` on several threads, in their order.
pub fn read_entries(paths: &[String], files: &dyn Files) -> Vec<Entry> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2)).max(1);
    let (next, done) = (AtomicUsize::new(0), Mutex::new(vec![Entry(None); paths.len()]));
    let work = || {
        let mut mine = Vec::new();
        while let Some((i, path)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, paths.get(i)?))) {
            let read = glance(path, files).ok();
            mine.push((i, Entry(read.map(|g| (g.classes, g.plays, g.children.into_iter().filter(|c| !c.disabled).map(|c| c.path).collect())))));
        }
        let mut done = done.lock().unwrap_or_else(|e| e.into_inner());
        for (i, e) in mine {
            if let Some(slot) = done.get_mut(i) {
                *slot = e;
            }
        }
    };
    std::thread::scope(|s| (0..threads).for_each(|_| drop(s.spawn(work))));
    done.into_inner().unwrap_or_else(|e| e.into_inner())
}

impl Index {
    pub fn new(all: Vec<(String, Entry)>) -> Index {
        let numbers: HashMap<&str, u32> = all.iter().enumerate().map(|(i, (p, _))| (p.as_str(), i as u32)).collect();
        let names: BTreeMap<&str, ()> = all.iter().filter_map(|(_, e)| e.0.as_ref()).flat_map(|(c, ..)| c).map(|c| (c.as_str(), ())).collect();
        let classes: Vec<&str> = names.into_keys().collect();
        let mut rows = Vec::with_capacity(all.len());
        let mut own = Vec::with_capacity(all.len());
        for (path, Entry(e)) in &all {
            let (mut used, plays, children) = e.as_ref().map_or((Vec::new(), Some(Plays::Nothing), Vec::new()), |(c, plays, kids)| {
                let used = c.iter().filter_map(|c| classes.binary_search(&c.as_str()).ok().map(|i| i as u16)).collect();
                (used, *plays, kids.iter().filter_map(|k| numbers.get(k.as_str()).copied()).collect())
            });
            used.sort_unstable();
            used.dedup();
            own.push(plays);
            rows.push(Row { path: path.clone(), classes: used, children, plays: Plays::Nothing });
        }
        let whole: Vec<Option<Plays>> = (0..rows.len()).map(|i| below(i, &rows, &own, 0)).collect();
        rows.iter_mut().zip(whole).for_each(|(r, p)| r.plays = p.unwrap_or(Plays::Nothing));
        Index { classes: classes.into_iter().map(str::to_owned).collect(), files: rows }
    }
}

fn below(i: usize, rows: &[Row], own: &[Option<Plays>], depth: usize) -> Option<Plays> {
    // Deeper only when files name each other in a circle.
    let children = rows.get(i).filter(|_| depth < 8).map_or(&[][..], |r| &r.children);
    together(own.get(i).copied().flatten(), children.iter().map(|c| below(*c as usize, rows, own, depth + 1)))
}
