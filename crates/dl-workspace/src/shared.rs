//! A value several snapshots hold at once.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// Held by every snapshot that has it: a clone copies a pointer, and the first change after a
/// clone copies the value, so the other holders keep what they had.
#[derive(Debug, Default)]
pub struct Shared<T>(Arc<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Shared(Arc::new(value))
    }

    /// The same value, not only an equal one.
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        Arc::ptr_eq(&a.0, &b.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(Arc::clone(&self.0))
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn a_clone_is_the_same_value() {
        let a = Shared::new(BTreeMap::from([(1, "one")]));
        let b = a.clone();
        assert!(Shared::ptr_eq(&a, &b));
        assert_eq!(b.get(&1), Some(&"one"));
    }

    #[test]
    fn a_change_after_a_clone_leaves_the_clone_alone() {
        let mut a = Shared::new(BTreeMap::from([(1, "one")]));
        let b = a.clone();
        a.insert(2, "two");
        assert!(!Shared::ptr_eq(&a, &b));
        assert_eq!((a.len(), b.len()), (2, 1));
    }

    #[test]
    fn a_value_held_once_changes_in_place() {
        let mut a: Shared<Vec<u8>> = Shared::default();
        let before = Arc::as_ptr(&a.0);
        a.push(7);
        assert_eq!((Arc::as_ptr(&a.0), a.as_slice()), (before, &[7u8][..]));
    }
}
