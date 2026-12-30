//! Effects among others: the systems below one, and what every effect of the game is made of.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use s2_particle::{List, ParticleFile};
use s2_resource::FourCC;
use serde::Serialize;

use crate::info::{Child, Counts, PartState, Plays};
use crate::look::{self, Look};
use crate::open::{child, judge_drawing, lower, mark_undrawn, mark_unseen, unrun, DARK};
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
    pub look: Look,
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
    look: Look,
    /// The control points it sets for itself or for those it starts.
    sets: BTreeSet<u8>,
    /// The same for files that hold the same.
    alike: [u8; 32],
}

fn glance(path: &str, files: &dyn Files) -> Result<Glance, String> {
    let file = ParticleFile::read(&files.read(path)?).map_err(|e| format!("{path} cannot be read: {e}"))?;
    let program = Program::build(&file).map_err(|e| unrun(path, e))?;
    let mut lists = program.lists(&file, &[]);
    let drawers = program.drawers();
    let solids: Vec<usize> = program.solids().collect();
    if let Some(l) = lists.last_mut() {
        for d in &drawers {
            l.parts.iter_mut().filter(|p| p.index == d.index).for_each(|p| judge_drawing(p, d, &program));
        }
        for p in l.parts.iter_mut().filter(|p| p.class != DARK && solids.contains(&p.index)) {
            lower(p, PartState::About, "how it looks is told once the effect is open".into());
        }
        mark_unseen(&mut l.parts, &program);
        mark_undrawn(&mut l.parts, |i| program.unseen().any(|(u, _)| u == i) || solids.contains(&i) || drawers.iter().any(|d| d.index == i));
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
    let (look, sets) = look::of(&file, &program);
    let alike = blake3::hash(file.block(FourCC::DATA).unwrap_or_default()).into();
    Ok(Glance { counts, classes, draws, plays, look, sets, alike, children: file.system().children().iter().map(|c| child(c, files)).collect() })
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
    let gone = |at: Child| Node {
        at: Child { found: false, ..at },
        counts: Counts::default(),
        draws: Vec::new(),
        look: Look::default(),
        plays: Plays::Nothing,
        children: Vec::new(),
    };
    if !at.found || above.contains(&at.path) || *left == 0 {
        return (gone(at), Some(Plays::Nothing));
    }
    let Ok(g) = glance(&at.path, files) else { return (gone(at), Some(Plays::Nothing)) };
    above.push(at.path.clone());
    let below: Vec<(Node, Option<Plays>)> = g.children.into_iter().map(|c| node(c, files, above, left)).collect();
    above.pop();
    let plays = together(g.plays, below.iter().filter(|(n, _)| !n.at.disabled).map(|(_, p)| *p));
    let children: Vec<Node> = below.into_iter().map(|(n, _)| n).collect();
    let mut look = g.look;
    add_points(&mut look.points, &g.sets, children.iter().filter(|n| !n.at.disabled).flat_map(|n| &n.look.points));
    (Node { at, counts: g.counts, draws: g.draws, look, plays: plays.unwrap_or(Plays::Nothing), children }, plays)
}

/// Adds what those below need and `sets` does not have.
fn add_points<'a>(own: &mut Vec<u8>, sets: &BTreeSet<u8>, below: impl Iterator<Item = &'a u8>) {
    own.extend(below.filter(|p| !sets.contains(p)));
    own.sort_unstable();
    own.dedup();
}

/// One effect of an [`Index`]; numbers stand for places in its lists.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub path: String,
    pub classes: Vec<u16>,
    pub children: Vec<u32>,
    pub plays: Plays,
    /// `uses` is empty here: see `uses` beside it.
    pub look: Look,
    /// Places in [`Index::uses`].
    pub uses: Vec<u32>,
    /// The first file that holds the same as this one; itself when there is none before it.
    pub alike: u32,
    /// A script of the game names it: see [`crate::driving::named`].
    pub named: bool,
    /// Those from which the game starts it when no script does, the likeliest first.
    pub homes: Vec<u32>,
    /// No file of the game names it, nor any effect that starts it. That does not prove that the game never does.
    pub unnamed: bool,
}

/// What effects are made of, to search in.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Index {
    pub classes: Vec<String>,
    /// Textures, materials and models.
    pub uses: Vec<String>,
    pub files: Vec<Row>,
}

/// One file read for an [`Index`]; `None` when it cannot be read.
#[derive(Debug, Clone)]
pub struct Entry(Option<Read>);

#[derive(Debug, Clone)]
struct Read {
    classes: Vec<String>,
    plays: Option<Plays>,
    children: Vec<String>,
    /// Those of them that wait for the end.
    ends: Vec<bool>,
    look: Look,
    sets: BTreeSet<u8>,
    alike: [u8; 32],
}

impl Read {
    fn new(g: Glance) -> Read {
        let (children, ends) = g.children.into_iter().filter(|c| !c.disabled).map(|c| (c.path, c.end_cap)).unzip();
        Read { classes: g.classes, plays: g.plays, children, ends, look: g.look, sets: g.sets, alike: g.alike }
    }
}

/// How many files are read between two words about it.
const TOLD: usize = 100;

/// Reads `paths` on several threads, in their order. `told` hears how many are read now and then.
pub fn read_entries(paths: &[String], files: &dyn Files, told: &(dyn Fn(usize) + Sync)) -> Vec<Entry> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2)).max(1);
    let (next, done) = (AtomicUsize::new(0), Mutex::new(vec![Entry(None); paths.len()]));
    let count = AtomicUsize::new(0);
    let work = || {
        let mut mine = Vec::new();
        while let Some((i, path)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, paths.get(i)?))) {
            let read = glance(path, files).ok();
            mine.push((i, Entry(read.map(Read::new))));
            let n = count.fetch_add(1, Ordering::Relaxed) + 1;
            if n.is_multiple_of(TOLD) {
                told(n);
            }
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
    /// `named`: the effects that the scripts of the game name.
    pub fn new(all: Vec<(String, Entry)>, named: &BTreeSet<String>) -> Index {
        let numbers: HashMap<&str, u32> = all.iter().enumerate().map(|(i, (p, _))| (p.as_str(), i as u32)).collect();
        let read = || all.iter().filter_map(|(_, e)| e.0.as_ref());
        let classes: Vec<&str> = read().flat_map(|r| &r.classes).map(String::as_str).collect::<BTreeSet<_>>().into_iter().collect();
        let uses: Vec<&str> = read().flat_map(|r| &r.look.uses).map(String::as_str).collect::<BTreeSet<_>>().into_iter().collect();
        let place = |of: &[&str], name: &String| of.binary_search(&name.as_str()).ok();
        let (mut rows, mut own) = (Vec::with_capacity(all.len()), Vec::with_capacity(all.len()));
        let mut first: HashMap<[u8; 32], u32> = HashMap::new();
        for (i, (path, Entry(e))) in all.iter().enumerate() {
            let mut row = Row {
                path: path.clone(),
                classes: Vec::new(),
                children: Vec::new(),
                plays: Plays::Nothing,
                look: Look::default(),
                uses: Vec::new(),
                alike: i as u32,
                named: named.contains(path),
                homes: Vec::new(),
                unnamed: false,
            };
            own.push(e.as_ref().map_or(Some(Plays::Nothing), |r| r.plays));
            if let Some(r) = e {
                row.classes = r.classes.iter().filter_map(|c| place(&classes, c).map(|i| i as u16)).collect();
                row.classes.sort_unstable();
                row.classes.dedup();
                row.children = r.children.iter().filter_map(|k| numbers.get(k.as_str()).copied()).collect();
                row.uses = r.look.uses.iter().filter_map(|u| place(&uses, u).map(|i| i as u32)).collect();
                row.look = Look { uses: Vec::new(), ..r.look.clone() };
                row.alike = *first.entry(r.alike).or_insert(i as u32);
            }
            rows.push(row);
        }
        let whole: Vec<Option<Plays>> = (0..rows.len()).map(|i| below(i, &rows, &own, 0)).collect();
        let sets: Vec<Option<&BTreeSet<u8>>> = all.iter().map(|(_, e)| e.0.as_ref().map(|r| &r.sets)).collect();
        let points: Vec<Vec<u8>> = (0..rows.len()).map(|i| needed(i, &rows, &sets, 0)).collect();
        for ((r, p), n) in rows.iter_mut().zip(whole).zip(points) {
            r.plays = p.unwrap_or(Plays::Nothing);
            r.look.points = n;
        }
        let begun = |r: &Read| r.children.iter().zip(&r.ends).filter(|(_, end)| !**end).filter_map(|(k, _)| numbers.get(k.as_str()).copied()).collect();
        let begun: Vec<Vec<u32>> = all.iter().map(|(_, e)| e.0.as_ref().map_or_else(Vec::new, begun)).collect();
        crate::homes::fill(&mut rows, &begun);
        let owned = |all: Vec<&str>| all.into_iter().map(str::to_owned).collect();
        Index { classes: owned(classes), uses: owned(uses), files: rows }
    }
}

/// The control points a file and those it starts need from outside.
fn needed(i: usize, rows: &[Row], sets: &[Option<&BTreeSet<u8>>], depth: usize) -> Vec<u8> {
    let Some((row, Some(set))) = rows.get(i).zip(sets.get(i).copied()) else { return Vec::new() };
    let mut own = row.look.points.clone();
    // Deeper only when files name each other in a circle.
    let children: BTreeSet<u32> = row.children.iter().copied().filter(|_| depth < 8).collect();
    let below: Vec<u8> = children.into_iter().flat_map(|c| needed(c as usize, rows, sets, depth + 1)).collect();
    add_points(&mut own, set, below.iter());
    own
}

fn below(i: usize, rows: &[Row], own: &[Option<Plays>], depth: usize) -> Option<Plays> {
    // Deeper only when files name each other in a circle.
    let children = rows.get(i).filter(|_| depth < 8).map_or(&[][..], |r| &r.children);
    together(own.get(i).copied().flatten(), children.iter().map(|c| below(*c as usize, rows, own, depth + 1)))
}
