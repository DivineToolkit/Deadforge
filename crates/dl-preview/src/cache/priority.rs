//! The workers give way to everything else on the computer, until they are to end.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use super::held;

extern "system" {
    fn GetCurrentThread() -> isize;
    fn GetCurrentThreadId() -> u32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> isize;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

const LOWEST: i32 = -2;
const NORMAL: i32 = 0;
const SET_PRIORITY: u32 = 0x0400;

/// The threads that work at the lowest priority.
#[derive(Default)]
pub struct Workers(Mutex<Vec<u32>>);

impl Workers {
    /// Lets everything else go before this thread, unless `stop` is set already.
    pub fn step_back(&self, stop: &AtomicBool) -> Worker<'_> {
        let mut ids = held(&self.0);
        // Under the lock: a stop asked for from here on finds this thread.
        if !stop.load(Relaxed) {
            unsafe {
                ids.push(GetCurrentThreadId());
                SetThreadPriority(GetCurrentThread(), LOWEST);
            }
        }
        Worker(self)
    }

    /// Back to normal for all of them, so that they get to see the stop.
    pub fn hurry(&self) {
        // A thread leaves the list before it ends, so each number is still its own.
        for &id in held(&self.0).iter() {
            unsafe {
                let thread = OpenThread(SET_PRIORITY, 0, id);
                if thread != 0 {
                    SetThreadPriority(thread, NORMAL);
                    CloseHandle(thread);
                }
            }
        }
    }
}

/// A thread in the list, until dropped.
pub struct Worker<'a>(&'a Workers);

impl Drop for Worker<'_> {
    fn drop(&mut self) {
        // First: it must not be starved while it has the lock.
        let id = unsafe {
            SetThreadPriority(GetCurrentThread(), NORMAL);
            GetCurrentThreadId()
        };
        held(&self.0 .0).retain(|x| *x != id);
    }
}
