//! The workers give way to everything else on the computer, until they are to end.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use super::held;

extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> isize;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

const LOWEST: i32 = -2;
const NORMAL: i32 = 0;
const SET_PRIORITY: u32 = 0x0400;

/// A thread, also after it has ended.
pub struct Thread(isize);

impl Thread {
    pub fn this() -> Self {
        Thread(unsafe { OpenThread(SET_PRIORITY, 0, GetCurrentThreadId()) })
    }

    fn set(&self, priority: i32) {
        unsafe { SetThreadPriority(self.0, priority) };
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// The threads at the lowest priority. They never take this lock themselves: on a busy computer a
/// stop would wait for the one that has it.
#[derive(Default)]
pub struct Workers(pub(super) Mutex<Vec<Thread>>);

impl Workers {
    /// Lets everything else go before `threads`, unless `stop` is set already. Not for the threads to call.
    pub fn step_back(&self, threads: Vec<Thread>, stop: &AtomicBool) {
        let mut low = held(&self.0);
        // Under the lock: a stop asked for from here on finds them.
        if !stop.load(Relaxed) {
            threads.iter().for_each(|t| t.set(LOWEST));
            low.extend(threads);
        }
    }

    /// Back to normal for all of them, so that they get to see the stop.
    pub fn hurry(&self) {
        held(&self.0).iter().for_each(|t| t.set(NORMAL));
    }

    /// Once they have ended.
    pub fn clear(&self) {
        held(&self.0).clear();
    }
}
