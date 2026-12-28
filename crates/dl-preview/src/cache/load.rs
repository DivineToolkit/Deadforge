//! Whether other programs keep the processor busy.

/// Processor time since the computer started, of all cores together, and this program's part of it.
#[derive(Debug, Clone, Copy, Default)]
struct Times {
    all: u64,
    idle: u64,
    own: u64,
}

extern "system" {
    fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    fn GetCurrentProcess() -> isize;
    fn GetProcessTimes(process: isize, created: *mut u64, ended: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
}

impl Times {
    fn now() -> Option<Self> {
        let (mut idle, mut kernel, mut user) = (0, 0, 0);
        let (mut created, mut ended, mut own_kernel, mut own_user) = (0, 0, 0, 0);
        let ok = unsafe {
            GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0
                && GetProcessTimes(GetCurrentProcess(), &mut created, &mut ended, &mut own_kernel, &mut own_user) != 0
        };
        // The kernel's time has the idle time in it.
        ok.then(|| Times { all: kernel + user, idle, own: own_kernel + own_user })
    }

    /// The part of the processor that others had since `before`.
    fn others(self, before: Self) -> f64 {
        let since = |a: u64, b: u64| a.saturating_sub(b);
        let all = since(self.all, before.all);
        let taken = since(all, since(self.idle, before.idle) + since(self.own, before.own));
        if all == 0 {
            0.0
        } else {
            taken as f64 / all as f64
        }
    }
}

/// Looks this many back, so that a short burst does not count.
const LOOKS: usize = 6;
/// The page draws models in a process of its own, which counts as another: that takes less than this.
const MOST: f64 = 0.6;

#[derive(Default)]
pub struct Load(Vec<Times>);

impl Load {
    /// Whether others had most of the processor over the last looks.
    pub fn look(&mut self) -> bool {
        Times::now().is_some_and(|now| self.add(now))
    }

    fn add(&mut self, now: Times) -> bool {
        if self.0.len() == LOOKS {
            self.0.remove(0);
        }
        let busy = self.0.first().is_some_and(|first| now.others(*first) > MOST);
        self.0.push(now);
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_others_take_counts() {
        let run = |idle: u64, own: u64| {
            let mut load = Load::default();
            (0..4u64).map(|i| load.add(Times { all: 1000 + 100 * i, idle: 500 + idle * i, own: own * i })).collect::<Vec<_>>()
        };
        assert_eq!(run(0, 5), [false, true, true, true], "one look says nothing");
        assert_eq!(run(0, 90), [false; 4], "it is this program");
        assert_eq!(run(95, 5), [false; 4], "nobody works");
    }

    #[test]
    fn it_follows_what_changes() {
        let (mut load, mut now) = (Load::default(), Times::default());
        let mut more = |idle| {
            now = Times { all: now.all + 100, idle: now.idle + idle, own: 0 };
            load.add(now)
        };
        assert!(!(0..9).map(|_| more(90)).any(|busy| busy));
        assert!(!more(0), "a burst");
        assert!((0..9).map(|_| more(0)).last().unwrap());
        assert!(!(0..9).map(|_| more(90)).last().unwrap());
    }

    #[test]
    fn the_computer_tells_its_times() {
        let t = Times::now().unwrap();
        assert!(t.all >= t.idle && t.all > 0);
    }
}
