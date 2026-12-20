//! Undo and redo over whole snapshots.

use std::collections::VecDeque;

/// Undo steps kept by default.
pub const LEVELS: usize = 30;

/// Undo and redo steps, each a label and the snapshot from before it, and whether anything
/// changed since the last save.
#[derive(Debug)]
pub struct History<S> {
    undo: VecDeque<(String, S)>,
    redo: Vec<(String, S)>,
    dirty: bool,
    /// `dirty` from before the last checkpoint, while that checkpoint can still be discarded.
    before: Option<bool>,
    levels: usize,
}

impl<S> Default for History<S> {
    fn default() -> Self {
        Self::new(LEVELS)
    }
}

impl<S> History<S> {
    /// Keeps the last `levels` undo steps.
    pub fn new(levels: usize) -> Self {
        History { undo: VecDeque::new(), redo: Vec::new(), dirty: false, before: None, levels }
    }

    /// Before an edit: remembers `now` under `label`, forgets what could be redone.
    pub fn checkpoint(&mut self, label: String, now: S) {
        self.before = Some(self.dirty);
        self.undo.push_back((label, now));
        while self.undo.len() > self.levels {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.dirty = true;
    }

    /// The edit after the last checkpoint failed: forget the checkpoint, and the unsaved mark it set.
    pub fn discard(&mut self) {
        if self.undo.pop_back().is_some() {
            if let Some(d) = self.before.take() {
                self.dirty = d;
            }
        }
    }

    /// The snapshot to go back to, with its label; `now` becomes the redo step.
    pub fn undo(&mut self, now: S) -> Option<(String, S)> {
        let (label, then) = self.undo.pop_back()?;
        self.redo.push((label.clone(), now));
        self.changed();
        Some((label, then))
    }

    /// The snapshot an undo left, with its label; `now` becomes the undo step.
    pub fn redo(&mut self, now: S) -> Option<(String, S)> {
        let (label, then) = self.redo.pop()?;
        self.undo.push_back((label.clone(), now));
        self.changed();
        Some((label, then))
    }

    /// An undo step that is not an edit (loading a save): what could be redone stays.
    pub fn push(&mut self, label: String, now: S) {
        self.undo.push_back((label, now));
        self.before = None;
    }

    /// Everything is saved.
    pub fn saved(&mut self) {
        self.dirty = false;
        self.before = None;
    }

    /// A new mod: no steps, nothing unsaved.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.saved();
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn next_undo(&self) -> Option<&str> {
        self.undo.back().map(|(l, _)| l.as_str())
    }

    pub fn next_redo(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.before = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(h: &History<u32>) -> (Option<&str>, Option<&str>, bool) {
        (h.next_undo(), h.next_redo(), h.dirty())
    }

    #[test]
    fn undo_gives_back_the_snapshot_and_redo_takes_it_again() {
        let mut h = History::new(30);
        h.checkpoint("one".into(), 0);
        assert_eq!(labels(&h), (Some("one"), None, true));
        assert_eq!(h.undo(1), Some(("one".to_string(), 0)));
        assert_eq!(labels(&h), (None, Some("one"), true));
        assert_eq!(h.redo(0), Some(("one".to_string(), 1)));
        assert_eq!(labels(&h), (Some("one"), None, true));
        assert_eq!(h.redo(1), None);
    }

    #[test]
    fn a_new_checkpoint_drops_the_redo_steps() {
        let mut h = History::new(30);
        h.checkpoint("one".into(), 0);
        h.undo(1);
        h.checkpoint("two".into(), 0);
        assert_eq!(labels(&h), (Some("two"), None, true));
    }

    #[test]
    fn only_the_last_levels_are_kept() {
        let mut h = History::new(2);
        for i in 0..3 {
            h.checkpoint(format!("step {i}"), i);
        }
        assert_eq!(h.undo(9), Some(("step 2".to_string(), 2)));
        assert_eq!(h.undo(9), Some(("step 1".to_string(), 1)));
        assert_eq!(h.undo(9), None);
    }

    #[test]
    fn discarding_puts_back_the_unsaved_mark() {
        let mut h = History::new(30);
        h.checkpoint("refused".into(), 0);
        h.discard();
        assert_eq!(labels(&h), (None, None, false));
        h.checkpoint("kept".into(), 0);
        h.checkpoint("refused".into(), 1);
        h.discard();
        assert_eq!(labels(&h), (Some("kept"), None, true));
        h.discard();
        assert_eq!(labels(&h), (None, None, true));
    }

    #[test]
    fn saving_and_clearing() {
        let mut h = History::new(30);
        h.checkpoint("one".into(), 0);
        h.saved();
        assert_eq!(labels(&h), (Some("one"), None, false));
        h.push("load".into(), 1);
        assert_eq!(labels(&h), (Some("load"), None, false));
        h.clear();
        assert_eq!(labels(&h), (None, None, false));
        assert_eq!(History::<u32>::default().levels, LEVELS);
    }
}
