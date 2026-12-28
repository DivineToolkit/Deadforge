//! One effect file being edited: where it started, what was done, and the way back.

use std::sync::Arc;

use s2_kv3::{same_values, Val};
use s2_particle::validate::{validate, Report};
use s2_particle::{Format, ParticleFile};
use serde::{Deserialize, Deserializer, Serialize};

use crate::op::{is_end, is_in_path, without_leftovers, Change, On, Op, Original, END, PATH};
use crate::refusal::{Refusal, Why, NEWER, TOO_OLD};
use crate::{checks, Files};

pub type Bytes = bytes::Bytes;

/// Undo steps kept.
pub const LEVELS: usize = 200;

/// Who starts the effect: its points may get other numbers only when no code of the game knows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Starts {
    /// The game may ask for the file by its name.
    ByGame,
    /// Only as a child of other effects.
    AsChild,
}

/// The file at one moment. The bytes are the truth: the tree is always read from them.
#[derive(Debug, Clone)]
struct State {
    bytes: Bytes,
    /// Everything done since the start.
    changes: Vec<Arc<Change>>,
}

#[derive(Debug)]
pub struct Session {
    path: String,
    starts: Starts,
    start: Bytes,
    start_hash: String,
    file: ParticleFile,
    /// What the check of `file` said.
    report: Arc<Report>,
    now: State,
    /// What was done, and the state before it.
    undo: Vec<(String, State)>,
    /// What was taken back, and the state after it.
    redo: Vec<(String, State)>,
}

/// A step that passed every check and is not made yet.
#[derive(Debug)]
pub struct Planned {
    label: String,
    start: String,
    state: State,
    file: ParticleFile,
    report: Arc<Report>,
    changed: bool,
    notes: Vec<String>,
}

impl Planned {
    /// The file with the step made.
    pub fn bytes(&self) -> &Bytes {
        &self.state.bytes
    }

    /// False when everything already was as asked.
    pub fn is_change(&self) -> bool {
        self.changed
    }

    /// How many changes were made since the start, with this step.
    pub fn count(&self) -> usize {
        self.state.changes.len()
    }

    /// The changes with this step made, to keep beside the bytes.
    pub fn saved(&self) -> Saved {
        Saved { start: self.start.clone(), changes: self.state.changes.clone() }
    }

    /// Whether nothing is different from the start any more, as far as the list of changes shows.
    pub fn is_back(&self) -> bool {
        listed(&self.state.changes).is_empty()
    }

    /// What the creator should know about it.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }
}

/// The changes to a file, to keep beside its bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// BLAKE3 of the file they start from.
    start: String,
    #[serde(deserialize_with = "of_this_format")]
    changes: Vec<Arc<Change>>,
}

/// Changes that an older version of the app saved, at the names that settings have now.
fn of_this_format<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Arc<Change>>, D::Error> {
    let mut all = Vec::<Change>::deserialize(d)?;
    all.iter_mut().for_each(Change::rename_settings);
    Ok(all.into_iter().map(Arc::new).collect())
}

/// A saved change that does not fit the file any more.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lost {
    pub change: Change,
    pub why: Refusal,
}

const NOT_OPENED: &str = "This effect cannot be edited.";

pub(crate) fn read(bytes: &[u8]) -> Result<ParticleFile, Why> {
    let why = |e: s2_particle::Error| {
        let said = match e {
            s2_particle::Error::Unconvertible(Format::Unknown(_)) => NEWER,
            s2_particle::Error::Unconvertible(_) => TOO_OLD,
            _ => "Its file is damaged.",
        };
        Why::detailed(said, e)
    };
    let mut f = ParticleFile::read(bytes).map_err(why)?;
    f.upgrade().map_err(why)?;
    Ok(f)
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// The bytes of a tree, once they read back as the same values.
pub(crate) fn write(file: &ParticleFile) -> Result<(Bytes, ParticleFile), Why> {
    let bytes = file.write().map_err(|e| Why::detailed("The changed effect cannot be written.", e))?;
    let back = read(&bytes)?;
    match s2_kv3::first_difference(&file.document().root, &back.document().root) {
        None => Ok((bytes.into(), back)),
        Some(at) => Err(Why::detailed("The changed effect does not read back as it was written.", format_args!("different at {at}"))),
    }
}

impl Session {
    /// Starts at the file `bytes`, whose compiled path is `path`.
    pub fn open(path: &str, bytes: Bytes, starts: Starts) -> Result<Session, Refusal> {
        let file = read(&bytes).map_err(|w| w.refuse(NOT_OPENED))?;
        // One the game does not load as it is cannot be judged after a change either.
        let report = checks::loads(&file).map_err(|w| w.refuse(NOT_OPENED))?.into();
        let now = State { bytes: bytes.clone(), changes: Vec::new() };
        Ok(Session { path: path.to_owned(), starts, start_hash: hash(&bytes), start: bytes, file, report, now, undo: Vec::new(), redo: Vec::new() })
    }

    /// Goes on where a session left off: `saved` turned `start` into `now`. Steps from before cannot be undone here.
    pub fn resume(path: &str, start: Bytes, now: Bytes, starts: Starts, saved: &Saved) -> Result<Session, Refusal> {
        let mut s = Session::open(path, start, starts)?;
        if !saved.starts_from(&s.start) {
            return Err(Why::plain("The list of changes belongs to another file.").refuse(NOT_OPENED));
        }
        s.file = read(&now).map_err(|w| w.refuse(NOT_OPENED))?;
        s.report = checks::loads(&s.file).map_err(|w| w.refuse(NOT_OPENED))?.into();
        s.now = State { bytes: now, changes: saved.changes.clone() };
        Ok(s)
    }

    /// Works out one step: every change or none. The session stays as it is until [`Session::commit`].
    pub fn plan(&self, label: &str, ops: Vec<Op>, files: &dyn Files) -> Result<Planned, Refusal> {
        let several = ops.len() > 1;
        let whole = |mut r: Refusal| {
            if several {
                r.said.push_str(" The other changes of this step were not made either.");
            }
            r
        };
        let mut file = self.file.clone();
        let mut made = Vec::with_capacity(ops.len());
        let lead = match ops.as_slice() {
            [one] => one.lead(),
            _ => "Nothing was changed.".into(),
        };
        for op in ops {
            let op = self.resetting(op);
            let was = op.apply(&mut file, self.starts).map_err(whole)?;
            made.push(Change::new(op, was));
        }
        self.finish(label, file, made, files).map_err(|w| w.refuse(&lead))
    }

    /// A reset in the path of a part leads back to what the file had: unset means another point there than without a path.
    fn resetting(&self, op: Op) -> Op {
        let Op::Reset { at } = &op else { return op };
        let before = || self.changes().into_iter().find(|c| is_in_path(at) && c.op.value_at() == op.value_at())?.was;
        match before() {
            Some(Original::Stored { value }) => Op::Set { at: at.clone(), value: *value },
            None if is_end(at) && self.began_without_path(&at.on) => Op::Set { at: at.clone(), value: END },
            _ => op,
        }
    }

    /// Whether a part had no path where it came from: the file at the start, or what was put in.
    pub(crate) fn began_without_path(&self, on: &On) -> bool {
        let On::Part { list, index, .. } = on else { return false };
        let of = |f: &ParticleFile| f.system().functions(*list).iter().map(|e| e.function().is_some_and(|f| f.get(PATH).is_none())).collect::<Vec<_>>();
        let Ok(start) = read(&self.start) else { return false };
        let mut all = of(&start);
        for c in &self.now.changes {
            match &c.op {
                Op::Insert { list: l, index, part } if l == list => {
                    let has = matches!(&part.0.node().value, Val::Object(m) if m.iter().any(|(k, _)| k == PATH));
                    all.insert((*index).min(all.len()), !has);
                }
                Op::Duplicate { target: On::Part { list: l, index, .. } } if l == list && *index < all.len() => all.insert(index + 1, all[*index]),
                Op::Remove { target: On::Part { list: l, index, .. } } if l == list && *index < all.len() => drop(all.remove(*index)),
                Op::Move { target: On::Part { list: l, index, .. }, to } if l == list && *index < all.len() => {
                    let one = all.remove(*index);
                    all.insert((*to).min(all.len()), one);
                }
                Op::Replace { file, .. } => all = read(&file.0).map(|f| of(&f)).unwrap_or_default(),
                _ => {}
            }
        }
        all.get(*index).copied().unwrap_or(false)
    }

    pub(crate) fn finish(&self, label: &str, file: ParticleFile, made: Vec<Change>, files: &dyn Files) -> Result<Planned, Why> {
        if same_values(&self.file.document().root, &file.document().root) {
            let (state, file, report) = (self.now.clone(), self.file.clone(), self.report.clone());
            return Ok(Planned { label: label.to_owned(), start: self.start_hash.clone(), state, file, report, changed: false, notes: Vec::new() });
        }
        let report = checks::file(&self.report, &file)?.into();
        let mut notes = checks::between(&self.path, &self.file, &file, files)?;
        if made.iter().any(|c| c.op.moves_children(&self.file)) {
            notes.extend(checks::by_position(&file));
        }
        if made.iter().any(|c| matches!(c.op.value_at(), Some((On::System, path)) if checks::is_configuration(path.first()))) {
            notes.extend(checks::overwritten(&file));
        }
        let (bytes, file) = write(&file)?;
        let (state, file) = match self.back_at_start(&file) {
            Some(start) => (State { bytes: self.start.clone(), changes: Vec::new() }, start),
            None => {
                let mut changes = self.now.changes.clone();
                changes.extend(made.into_iter().map(Arc::new));
                (State { bytes, changes }, file)
            }
        };
        Ok(Planned { label: label.to_owned(), start: self.start_hash.clone(), state, file, report, changed: true, notes })
    }

    /// The file it started from, when `file` differs from it at most in what changes nothing.
    fn back_at_start(&self, file: &ParticleFile) -> Option<ParticleFile> {
        let start = read(&self.start).ok()?;
        let [a, b] = [&start, file].map(|f| without_leftovers(f.clone()));
        same_values(&a.ok()?.document().root, &b.ok()?.document().root).then_some(start)
    }

    /// Makes a planned step. It must be the last one planned from the state there is now.
    pub fn commit(&mut self, p: Planned) {
        if !p.changed {
            return;
        }
        self.undo.push((p.label, std::mem::replace(&mut self.now, p.state)));
        if self.undo.len() > LEVELS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.file = p.file;
        self.report = p.report;
    }

    /// Plans and makes a step; gives what the creator should know about it.
    pub fn apply(&mut self, label: &str, ops: Vec<Op>, files: &dyn Files) -> Result<Vec<String>, Refusal> {
        let p = self.plan(label, ops, files)?;
        let notes = p.notes.clone();
        self.commit(p);
        Ok(notes)
    }

    /// Goes back one step and gives its label; `None` when there is none.
    pub fn undo(&mut self) -> Result<Option<String>, Refusal> {
        self.go(true)
    }

    /// Makes the step again that was taken back last.
    pub fn redo(&mut self) -> Result<Option<String>, Refusal> {
        self.go(false)
    }

    fn go(&mut self, back: bool) -> Result<Option<String>, Refusal> {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((label, state)) = from.last() else { return Ok(None) };
        let file = read(&state.bytes).map_err(|w| w.refuse(if back { "The step was not taken back." } else { "The step was not made again." }))?;
        let label = label.clone();
        if let Some((_, state)) = from.pop() {
            to.push((label.clone(), std::mem::replace(&mut self.now, state)));
        }
        self.report = validate(&file, None).into();
        self.file = file;
        Ok(Some(label))
    }

    /// Goes to the nearest step whose file is `bytes`, after the app's own undo. False when something else changed the file.
    pub fn follow(&mut self, bytes: &[u8]) -> Result<bool, Refusal> {
        if self.now.bytes == bytes {
            return Ok(true);
        }
        let away = |steps: &[(String, State)]| steps.iter().rev().position(|(_, s)| s.bytes == bytes).map(|i| i + 1);
        let (back, on) = (away(&self.undo), away(&self.redo));
        let is_back = match (back, on) {
            (None, None) => return Ok(false),
            (Some(b), Some(o)) => b <= o,
            (b, _) => b.is_some(),
        };
        for _ in 0..if is_back { back } else { on }.unwrap_or(0) {
            self.go(is_back)?;
        }
        Ok(true)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// The tree as it is now.
    pub fn file(&self) -> &ParticleFile {
        &self.file
    }

    /// The file as it is now.
    pub fn bytes(&self) -> &Bytes {
        &self.now.bytes
    }

    /// The file it started from.
    pub fn start(&self) -> &Bytes {
        &self.start
    }

    pub fn is_changed(&self) -> bool {
        self.now.bytes != self.start
    }

    pub fn next_undo(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }

    pub fn next_redo(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }

    /// Everything done since the start, in order.
    pub fn saved(&self) -> Saved {
        Saved { start: self.start_hash.clone(), changes: self.now.changes.clone() }
    }

    /// The same, to look through.
    pub(crate) fn done(&self) -> Vec<&Change> {
        self.now.changes.iter().map(|c| &**c).collect()
    }

    /// What is different now, for a creator: a value changed twice is one change, and one that is back is none.
    pub fn changes(&self) -> Vec<Change> {
        listed(&self.now.changes)
    }

    pub(crate) fn report(&self) -> &Report {
        &self.report
    }
}

fn listed(all: &[Arc<Change>]) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    // Positions before a part came, went or moved mean other parts.
    let mut settled = 0;
    for c in all {
        let Some(at) = c.op.value_at() else {
            out.push((**c).clone());
            settled = out.len();
            continue;
        };
        match out.iter().skip(settled).position(|o| o.op.value_at() == Some(at)).map(|i| i + settled) {
            Some(i) => {
                let was = out.remove(i).was;
                if !was.as_ref().is_some_and(|w| c.op.restores(w)) {
                    out.insert(i, Change::new(c.op.clone(), was));
                }
            }
            None if c.was.as_ref().is_some_and(|w: &Original| c.op.restores(w)) => {}
            None => out.push((**c).clone()),
        }
    }
    out
}

/// Whether both files hold the same effect, however they are written.
pub fn same_effect(a: &[u8], b: &[u8]) -> bool {
    a == b || matches!((read(a), read(b)), (Ok(a), Ok(b)) if same_values(&a.document().root, &b.document().root))
}

impl Saved {
    /// No changes yet to the file `start`.
    pub fn none(start: &[u8]) -> Saved {
        Saved { start: hash(start), changes: Vec::new() }
    }

    pub(crate) fn into_changes(self) -> impl Iterator<Item = Change> {
        self.changes.into_iter().map(Arc::unwrap_or_clone)
    }

    /// Whether they were made on this very file.
    pub fn starts_from(&self, bytes: &[u8]) -> bool {
        self.start == hash(bytes)
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }

    /// How many of them a creator sees: none for a value set back.
    pub fn listed(&self) -> usize {
        listed(&self.changes).len()
    }

    /// How many of them a creator made by hand: not the effect put here nor the end it came with.
    pub fn by_hand(&self) -> usize {
        let all = listed(&self.changes);
        let put = usize::from(all.first().is_some_and(|c| matches!(c.op, Op::Replace { .. })));
        // One added by hand has its place in the list.
        let ends = all.get(put).is_some_and(|c| c.part_class.as_deref() == Some(crate::ending::ENDS) && matches!(c.op, Op::Insert { index: usize::MAX, .. }));
        all.len() - put - usize::from(ends)
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// The name of the effect that was put in the place of this one.
    pub fn replaced_by(&self) -> Option<&str> {
        self.changes.iter().rev().find_map(|c| if let Op::Replace { name, .. } = &c.op { Some(name.as_str()) } else { None })
    }
}
