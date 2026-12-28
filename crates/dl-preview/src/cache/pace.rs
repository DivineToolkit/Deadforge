//! How long the rest of a filling takes, by how fast this one has been so far.

use std::time::Duration;

use serde::Serialize;

/// Pictures, models, and drawings of models: each has its own speed.
pub type Kinds = [usize; 3];
pub const PICTURES: usize = 0;
pub const MODELS: usize = 1;
pub const DRAWINGS: usize = 2;

/// Between two looks at the counts.
const STEP: Duration = Duration::from_secs(5);
/// Only the last looks count: files get bigger and smaller on the way.
const LOOKS: usize = 36;
/// Looks and items a kind needs before its speed says something.
const ENOUGH: (usize, usize) = (9, 60);

/// In minutes, by the fastest and the slowest it has been lately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TimeLeft {
    pub least: u32,
    /// `null` when there is no telling.
    pub most: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Making {
    Pictures,
    Models,
    Drawings,
}

/// How many of a kind are made in a minute, and how many are left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rate {
    pub n: u32,
    pub of: Making,
    pub left: usize,
}

pub struct Pace {
    seen: Vec<(Duration, Kinds)>,
}

impl Default for Pace {
    /// Nothing is made at the start; the first look can come late on a busy computer.
    fn default() -> Self {
        Pace { seen: vec![(Duration::ZERO, [0; 3])] }
    }
}

impl Pace {
    /// `made` after `at` since the start. Whether it was time for a look.
    pub fn look(&mut self, at: Duration, made: Kinds) -> bool {
        let due = self.seen.last().is_none_or(|(t, _)| at >= *t + STEP);
        if due {
            self.seen.push((at, made));
        }
        due
    }

    /// The files a minute of the kind that the time for what is `left` goes by.
    pub fn rate(&self, left: Kinds) -> Option<Rate> {
        let kind = self.longest(left);
        let of = [Making::Pictures, Making::Models, Making::Drawings][kind];
        Some(Rate { n: self.a_minute(kind)?, of, left: left[kind] })
    }

    /// Of `kind` over the last minute, or as much as there was. Zero only once a whole minute brought none.
    fn a_minute(&self, kind: usize) -> Option<u32> {
        let now = self.seen.last()?;
        // No models are made while pictures still are.
        let mut seen = self.seen.iter().filter(|(_, made)| kind != MODELS || made[PICTURES] == now.1[PICTURES]);
        let from = seen.clone().find(|(t, _)| now.0 - *t <= Duration::from_secs(60)).filter(|(t, _)| *t < now.0)?;
        let made = now.1[kind] - from.1[kind];
        if made == 0 {
            let before = seen.rfind(|(t, _)| now.0 - *t >= Duration::from_secs(60))?;
            return (before.1[kind] == now.1[kind]).then_some(0);
        }
        Some((made as f64 * 60.0 / (now.0 - from.0).as_secs_f64()).round().max(1.0) as u32)
    }

    /// The kind that is done last, as far as it is known.
    fn longest(&self, left: Kinds) -> usize {
        let first = if left[PICTURES] > 0 { PICTURES } else { MODELS };
        if left[DRAWINGS] == 0 || left[first] == 0 {
            return if left[DRAWINGS] == 0 { first } else { DRAWINGS };
        }
        let (Some(a), Some(b)) = (self.seconds(first, left[first]), self.seconds(DRAWINGS, left[DRAWINGS])) else { return first };
        // Without an end to compare, the time that is told is the least.
        let open = first == PICTURES && left[MODELS] > 0 || a[1].is_infinite() || b[1].is_infinite();
        let by = usize::from(!open);
        if b[by] > a[by] {
            DRAWINGS
        } else {
            first
        }
    }

    /// The time for what is `left`. `None` until something can be said.
    pub fn time(&self, left: Kinds) -> Option<TimeLeft> {
        // The same workers make the pictures and then the models; the window draws meanwhile.
        let pictures = self.seconds(PICTURES, left[PICTURES])?;
        let later = left[PICTURES] > 0 && left[MODELS] > 0;
        let models = if later { [0.0, f64::INFINITY] } else { self.seconds(MODELS, left[MODELS])? };
        let drawings = self.seconds(DRAWINGS, left[DRAWINGS])?;
        let [least, most] = [0, 1].map(|i| (pictures[i] + models[i]).max(drawings[i]) / 60.0);
        let time = TimeLeft { least: least.floor() as u32, most: most.is_finite().then(|| most.ceil().max(1.0) as u32) };
        (time.least > 0 || time.most.is_some()).then_some(time)
    }

    /// The least and the most seconds of a kind; the most is endless when it stood still at times.
    fn seconds(&self, kind: usize, left: usize) -> Option<[f64; 2]> {
        if left == 0 {
            return Some([0.0; 2]);
        }
        // From the last look before the first was made.
        let start = self.seen.iter().rposition(|(_, made)| made[kind] == 0)?;
        let looks = self.seen.len() - 1 - start;
        // Slow for so long that waiting for more says no more.
        let late = self.seen.len() > LOOKS;
        let made = self.seen.last()?.1[kind];
        if made == 0 {
            return late.then_some([0.0, f64::INFINITY]);
        }
        if looks < ENOUGH.0 || (made < ENOUGH.1 && !late) {
            return None;
        }
        let seen = &self.seen[start.max(self.seen.len().saturating_sub(LOOKS + 1))..];
        // It stays between the slowest and the fastest third of them.
        let third = (seen.len() - 1) / 3;
        let [slow, fast] = (0..3).fold([f64::MAX, 0f64], |[slow, fast], i| {
            let (a, b) = (seen[i * third], seen[(i + 1) * third]);
            let speed = (b.1[kind] - a.1[kind]) as f64 / (b.0 - a.0).as_secs_f64();
            [slow.min(speed), fast.max(speed)]
        });
        if fast == 0.0 {
            return Some([0.0, f64::INFINITY]);
        }
        Some([left as f64 / fast, left as f64 / slow])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every five seconds at what `made` says of the second.
    fn after(seconds: u64, made: impl Fn(usize) -> Kinds) -> Pace {
        let mut p = Pace::default();
        for s in 1..=seconds {
            assert_eq!(p.look(Duration::from_secs(s), made(s as usize)), s % 5 == 0);
        }
        p
    }

    fn time(p: &Pace, left: Kinds) -> Option<(u32, Option<u32>)> {
        p.time(left).map(|t| (t.least, t.most))
    }

    #[test]
    fn it_says_nothing_until_it_can_know() {
        let steady = |s| [14 * s, 0, 0];
        assert_eq!(time(&after(40, steady), [25_000, 0, 0]), None, "too early");
        assert_eq!(time(&after(60, |s| [s / 2, 0, 0]), [25_000, 0, 0]), None, "too few");
        assert_eq!(time(&after(60, |s| [14 * s, 0, s / 10]), [25_000, 0, 9_000]), None, "too few drawings");
        assert_eq!(time(&Pace::default(), [1, 0, 0]), None);
    }

    #[test]
    fn a_late_first_look_does_not_matter() {
        // Some of each kind is there before anyone looks.
        let mut p = Pace::default();
        for s in 12..=72 {
            p.look(Duration::from_secs(s), [14 * s as usize, 0, 2 * s as usize]);
        }
        assert_eq!(time(&p, [25_200, 0, 1_200]), Some((30, Some(30))));
    }

    #[test]
    fn a_steady_run_takes_what_its_speed_says() {
        // 25.200 at 14 a second are 30 minutes.
        assert_eq!(time(&after(60, |s| [14 * s, 0, 0]), [25_200, 0, 0]), Some((30, Some(30))));
        assert_eq!(time(&after(60, |s| [14 * s, 0, 0]), [100, 0, 0]), Some((0, Some(1))));
    }

    #[test]
    fn an_uneven_run_gives_a_range() {
        // 10 a second, then 20.
        let p = after(90, |s| [10 * s.min(45) + 20 * s.saturating_sub(45), 0, 0]);
        assert_eq!(time(&p, [24_000, 0, 0]), Some((20, Some(40))));
        // 10 a second, then hardly any, then none.
        let p = after(90, |s| [10 * s.min(45) + s.saturating_sub(45) / 5, 0, 0]);
        assert_eq!(time(&p, [24_000, 0, 0]), Some((40, Some(2000))));
        let p = after(90, |s| [10 * s.min(45), 0, 0]);
        assert_eq!(time(&p, [24_000, 0, 0]), Some((40, None)));
        // What was slow long ago no longer counts.
        let p = after(600, |s| [s.min(300) + 20 * s.saturating_sub(300), 0, 0]);
        assert_eq!(time(&p, [24_000, 0, 0]), Some((20, Some(20))));
    }

    #[test]
    fn drawings_go_on_beside_the_rest() {
        let p = after(60, |s| [10 * s, 0, 2 * s]);
        assert_eq!(time(&p, [6_000, 0, 600]), Some((10, Some(10))), "the pictures take longer");
        assert_eq!(time(&p, [600, 0, 3_600]), Some((30, Some(30))), "the drawings do");
        // Pictures for a minute, then models.
        let p = after(120, |s| [10 * s.min(60), 2 * s.saturating_sub(60), 0]);
        assert_eq!(time(&p, [0, 1_200, 0]), Some((10, Some(10))));
    }

    #[test]
    fn models_that_come_later_make_it_a_least() {
        assert_eq!(time(&after(60, |s| [14 * s, 0, 0]), [25_200, 9_000, 0]), Some((30, None)));
    }

    #[test]
    fn a_slow_computer_gets_an_answer_after_a_few_minutes() {
        // As on a full processor: hardly any drawings, or none.
        for (drawings, most) in [(20, Some(600)), (usize::MAX, None)] {
            let slow = |s: usize| [14 * s, 0, s / drawings];
            assert_eq!(time(&after(170, slow), [25_200, 0, 1_800]), None);
            let (least, highest) = time(&after(240, slow), [25_200, 0, 1_800]).unwrap();
            assert!(least >= 30 && highest == most, "{least} {highest:?}");
        }
        // It stands still: no number, and the files a minute say so.
        let p = after(600, |s| [14 * s.min(30), 0, 0]);
        assert_eq!((time(&p, [25_000, 0, 0]), p.a_minute(PICTURES)), (None, Some(0)));
    }

    #[test]
    fn files_a_minute_are_those_of_the_last_minute() {
        assert_eq!(after(4, |s| [s, 0, 0]).a_minute(PICTURES), None);
        let p = after(5, |s| [2 * s, 0, s]);
        assert_eq!([PICTURES, DRAWINGS].map(|k| p.a_minute(k)), [Some(120), Some(60)]);
        for (seconds, says) in [(5, None), (55, None), (60, Some(0))] {
            assert_eq!(after(seconds, |_| [0; 3]).a_minute(PICTURES), says, "none in {seconds} s");
        }
        let mut p = Pace::default();
        for (s, made) in [(10, 0), (16, 1), (75, 1)] {
            p.look(Duration::from_secs(s), [made, 0, 0]);
        }
        assert_eq!(p.a_minute(PICTURES), None, "one may have been made less than a minute ago");
        assert_eq!(after(600, |s| [s.min(540) + 5 * s.saturating_sub(540), 0, 0]).a_minute(PICTURES), Some(300));
        // The pictures were done half a minute ago.
        let p = after(90, |s| [10 * s.min(60), 2 * s.saturating_sub(60), 0]);
        assert_eq!(p.a_minute(MODELS), Some(120));
        assert_eq!(after(90, |s| [10 * s.min(60), 0, 0]).a_minute(MODELS), None, "none yet");
    }

    #[test]
    fn the_rate_is_of_what_the_time_goes_by() {
        // 9.400 quick pictures, and drawings at 1,5 and then 4,3 a second.
        let p = after(90, |s| [104 * s, 0, (3 * s.min(30) + s.saturating_sub(30) * 43 / 5) / 2]);
        let left = [14_140, 0, 2_850];
        let (least, most) = time(&p, left).unwrap();
        assert_eq!((least, most), (11, Some(32)));
        let r = p.rate(left).unwrap();
        assert_eq!(r, Rate { n: 258, of: Making::Drawings, left: 2_850 });
        assert!((least..=32).contains(&(r.left as u32 / r.n)), "the two agree");
        // The pictures take longer.
        assert_eq!(p.rate([200_000, 0, 100]).unwrap(), Rate { n: 6_240, of: Making::Pictures, left: 200_000 });
        assert_eq!(p.rate([10, 0, 0]).unwrap().of, Making::Pictures);
        assert_eq!(p.rate([0, 0, 10]).unwrap().of, Making::Drawings);
        // Models come later: what is told is a least, of the drawings here.
        assert_eq!(time(&p, [14_140, 900, 2_850]), Some((11, None)));
        assert_eq!(p.rate([14_140, 900, 2_850]).unwrap().of, Making::Drawings);
    }
}
