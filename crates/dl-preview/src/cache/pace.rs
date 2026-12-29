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
/// After so many looks a slow kind is told of too.
const LOOKS: usize = 36;
/// Looks and items a kind needs before its speed says something.
const ENOUGH: (usize, usize) = (9, 60);
/// With fewer than this in the last minute, more minutes are looked at, up to so many.
const FEW: usize = 10;
const LONG: u32 = 30;

/// What is left at the speed of the [`Rate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TimeLeft {
    pub minutes: u32,
    /// It takes longer: how long the rest takes is not known yet.
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Making {
    Pictures,
    Models,
    Drawings,
}

/// How many of a kind were made in the last `minutes`, and how many are left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rate {
    pub n: u32,
    pub minutes: u32,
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

    /// The speed of the kind that the time for what is `left` goes by.
    pub fn rate(&self, left: Kinds) -> Option<Rate> {
        let kind = self.longest(left);
        let of = [Making::Pictures, Making::Models, Making::Drawings][kind];
        let (n, minutes) = self.speed(kind)?;
        Some(Rate { n, minutes, of, left: left[kind] })
    }

    /// How many of `kind` were made in how many minutes: in the last one, or in more when those are few.
    /// None in so many minutes, once it stands still.
    fn speed(&self, kind: usize) -> Option<(u32, u32)> {
        let now = self.seen.last()?;
        // No models are made while pictures still are.
        let seen = self.seen.iter().filter(|(_, made)| kind != MODELS || made[PICTURES] == now.1[PICTURES]);
        let minutes = |t: Duration| ((now.0 - t).as_secs() / 60) as u32;
        let watched = minutes(seen.clone().next()?.0).min(LONG);
        let from = seen.clone().find(|(t, _)| now.0 - *t <= Duration::from_secs(60)).filter(|(t, _)| *t < now.0)?;
        let made = now.1[kind] - from.1[kind];
        if made >= FEW || (watched == 0 && made > 0) {
            return Some(((made as f64 * 60.0 / (now.0 - from.0).as_secs_f64()).round().max(1.0) as u32, 1));
        }
        let since = |m: u32| seen.clone().rfind(|(t, _)| minutes(*t) >= m).map_or(0, |(_, before)| now.1[kind] - before[kind]);
        let over = (1..=watched).find(|m| since(*m) >= FEW).or((watched > 0).then_some(watched))?;
        let still = minutes(seen.clone().find(|(_, made)| made[kind] == now.1[kind])?.0).min(LONG);
        Some(if still * 2 >= over { (0, still) } else { (since(over) as u32, over) })
    }

    /// The kind that is done last, as far as it is known.
    fn longest(&self, left: Kinds) -> usize {
        // The same workers make the pictures and then the models; the window draws meanwhile.
        let first = if left[PICTURES] > 0 { PICTURES } else { MODELS };
        match (self.minutes(first, left[first]), self.minutes(DRAWINGS, left[DRAWINGS])) {
            _ if left[DRAWINGS] == 0 => first,
            _ if left[first] == 0 => DRAWINGS,
            (Some(a), Some(b)) if a >= b => first,
            (_, Some(_)) => DRAWINGS,
            _ => first,
        }
    }

    /// The time for what is `left`, by the same speed and count as the rate. `None` until something can be said.
    pub fn time(&self, left: Kinds) -> Option<TimeLeft> {
        let kind = self.longest(left);
        let minutes = self.minutes(kind, left[kind])?;
        let unknown = |k: usize| k != kind && left[k] > 0 && self.minutes(k, left[k]).is_none();
        let more = [PICTURES, MODELS, DRAWINGS].into_iter().any(unknown);
        let minutes = if more { minutes.floor() } else { minutes.round().max(1.0) } as u32;
        (minutes > 0).then_some(TimeLeft { minutes, more })
    }

    /// `left` of a kind at its speed. `None` when its speed is not known or it stands still.
    fn minutes(&self, kind: usize, left: usize) -> Option<f64> {
        // From the last look before the first was made.
        let start = self.seen.iter().rposition(|(_, made)| made[kind] == 0)?;
        let looks = self.seen.len() - 1 - start;
        // Slow for so long that waiting for more says no more.
        let late = self.seen.len() > LOOKS;
        if looks < ENOUGH.0 || (self.seen.last()?.1[kind] < ENOUGH.1 && !late) {
            return None;
        }
        self.speed(kind).filter(|(n, _)| *n > 0).map(|(n, minutes)| left as f64 * f64::from(minutes) / f64::from(n))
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

    fn time(p: &Pace, left: Kinds) -> Option<(u32, bool)> {
        p.time(left).map(|t| (t.minutes, t.more))
    }

    #[test]
    fn it_says_nothing_until_it_can_know() {
        let steady = |s| [14 * s, 0, 0];
        assert_eq!(time(&after(40, steady), [25_000, 0, 0]), None, "too early");
        assert_eq!(time(&after(60, |s| [s / 2, 0, 0]), [25_000, 0, 0]), None, "too few");
        assert_eq!(time(&after(60, |s| [14 * s, 0, s / 10]), [25_000, 0, 9_000]), Some((29, true)), "too few drawings");
        assert_eq!(time(&Pace::default(), [1, 0, 0]), None);
    }

    #[test]
    fn a_late_first_look_does_not_matter() {
        // Some of each kind is there before anyone looks.
        let mut p = Pace::default();
        for s in 12..=72 {
            p.look(Duration::from_secs(s), [14 * s as usize, 0, 2 * s as usize]);
        }
        assert_eq!(time(&p, [25_200, 0, 1_200]), Some((30, false)));
    }

    #[test]
    fn a_steady_run_takes_what_its_speed_says() {
        // 25.200 at 14 a second are 30 minutes.
        assert_eq!(time(&after(60, |s| [14 * s, 0, 0]), [25_200, 0, 0]), Some((30, false)));
        assert_eq!(time(&after(60, |s| [14 * s, 0, 0]), [100, 0, 0]), Some((1, false)));
    }

    #[test]
    fn only_the_last_minute_counts() {
        // 10 a second, then 20.
        let p = after(90, |s| [10 * s.min(45) + 20 * s.saturating_sub(45), 0, 0]);
        assert_eq!(time(&p, [24_000, 0, 0]), Some((23, false)));
        // What was slow long ago no longer counts.
        let p = after(600, |s| [s.min(300) + 20 * s.saturating_sub(300), 0, 0]);
        assert_eq!(time(&p, [24_000, 0, 0]), Some((20, false)));
    }

    #[test]
    fn the_time_is_what_is_left_at_the_rate_beside_it() {
        // A quick start, then 35 a minute, as on a computer that gets busy.
        let slower = |s: usize| 40 * s.min(60) + s.saturating_sub(60) * 35 / 60;
        let pictures = after(180, |s| [slower(s), 0, 0]);
        assert_eq!(time(&pictures, [16_891, 6_660, 6_660]), Some((482, true)));
        // The pictures took a minute; then the models, quick ones first.
        let models = after(240, |s| [10 * s.min(60), slower(s.saturating_sub(60)), 0]);
        assert_eq!(time(&models, [0, 5_000, 0]), Some((143, false)));
        for (p, left) in [(&pictures, [16_891, 6_660, 6_660]), (&pictures, [16_891, 0, 0]), (&models, [0, 5_000, 0]), (&models, [0, 5_000, 5_100])] {
            let (r, (minutes, _)) = (p.rate(left).unwrap(), time(p, left).unwrap());
            assert!((f64::from(minutes) - r.left as f64 * f64::from(r.minutes) / f64::from(r.n)).abs() <= 1.0, "{minutes} minutes, {r:?}");
        }
    }

    #[test]
    fn drawings_go_on_beside_the_rest() {
        let p = after(60, |s| [10 * s, 0, 2 * s]);
        assert_eq!(time(&p, [6_000, 0, 600]), Some((10, false)), "the pictures take longer");
        assert_eq!(time(&p, [600, 0, 3_600]), Some((30, false)), "the drawings do");
        // Pictures for a minute, then models.
        let p = after(120, |s| [10 * s.min(60), 2 * s.saturating_sub(60), 0]);
        assert_eq!(time(&p, [0, 1_200, 0]), Some((10, false)));
    }

    #[test]
    fn models_that_come_later_make_it_a_least() {
        assert_eq!(time(&after(60, |s| [14 * s, 0, 0]), [25_200, 9_000, 0]), Some((30, true)));
    }

    #[test]
    fn a_slow_computer_gets_an_answer_after_a_few_minutes() {
        // As on a full processor: hardly any drawings, or none.
        for (drawings, says) in [(20, (600, false)), (usize::MAX, (30, true))] {
            let slow = |s: usize| [14 * s, 0, s / drawings];
            assert_eq!(time(&after(170, slow), [25_200, 0, 1_800]), Some((30, true)));
            assert_eq!(time(&after(240, slow), [25_200, 0, 1_800]), Some(says));
        }
        // It stands still: no number, and the files a minute say so.
        let p = after(600, |s| [14 * s.min(30), 0, 0]);
        assert_eq!((time(&p, [25_000, 0, 0]), p.speed(PICTURES)), (None, Some((0, 9))));
    }

    #[test]
    fn a_very_slow_kind_keeps_its_time() {
        // One in three minutes, or one in ten.
        for (each, from, percent) in [(180, 10, 35), (600, 40, 55)] {
            let mut p = Pace::default();
            for s in 1..=3 * 3600 {
                if !p.look(Duration::from_secs(s as u64), [0, 0, s / each]) || s < from * 60 {
                    continue;
                }
                let (minutes, more) = time(&p, [0, 0, 100]).unwrap_or_else(|| panic!("no time after {s} s"));
                let right = 100 * each as u32 / 60;
                assert!(!more && minutes.abs_diff(right) * 100 <= right * percent, "{minutes} for {right} minutes after {s} s");
                let r = p.rate([0, 0, 100]).unwrap();
                assert!((f64::from(minutes) - 100.0 * f64::from(r.minutes) / f64::from(r.n)).abs() <= 1.0, "{minutes} minutes, {r:?}");
            }
        }
    }

    #[test]
    fn files_a_minute_are_those_of_the_last_minute() {
        assert_eq!(after(4, |s| [s, 0, 0]).speed(PICTURES), None);
        let p = after(5, |s| [2 * s, 0, s]);
        assert_eq!([PICTURES, DRAWINGS].map(|k| p.speed(k)), [Some((120, 1)), Some((60, 1))]);
        for (seconds, says) in [(5, None), (55, None), (60, Some((0, 1))), (200, Some((0, 3)))] {
            assert_eq!(after(seconds, |_| [0; 3]).speed(PICTURES), says, "none in {seconds} s");
        }
        let mut p = Pace::default();
        for (s, made) in [(10, 0), (16, 1), (75, 1)] {
            p.look(Duration::from_secs(s), [made, 0, 0]);
        }
        assert_eq!(p.speed(PICTURES), Some((1, 1)), "one may have been made less than a minute ago");
        assert_eq!(after(600, |s| [s.min(540) + 5 * s.saturating_sub(540), 0, 0]).speed(PICTURES), Some((300, 1)));
        // The pictures were done half a minute ago.
        let p = after(90, |s| [10 * s.min(60), 2 * s.saturating_sub(60), 0]);
        assert_eq!(p.speed(MODELS), Some((120, 1)));
        assert_eq!(after(90, |s| [10 * s.min(60), 0, 0]).speed(MODELS), None, "none yet");
    }

    #[test]
    fn the_rate_is_of_what_the_time_goes_by() {
        // 9.400 quick pictures, and drawings at 1,5 and then 4,3 a second.
        let p = after(90, |s| [104 * s, 0, (3 * s.min(30) + s.saturating_sub(30) * 43 / 5) / 2]);
        let left = [14_140, 0, 2_850];
        assert_eq!(time(&p, left), Some((11, false)));
        let r = p.rate(left).unwrap();
        assert_eq!(r, Rate { n: 258, minutes: 1, of: Making::Drawings, left: 2_850 });
        // The pictures take longer.
        assert_eq!(p.rate([200_000, 0, 100]).unwrap(), Rate { n: 6_240, minutes: 1, of: Making::Pictures, left: 200_000 });
        assert_eq!(p.rate([10, 0, 0]).unwrap().of, Making::Pictures);
        assert_eq!(p.rate([0, 0, 10]).unwrap().of, Making::Drawings);
        // Models come later: what is told is a least, of the drawings here.
        assert_eq!(time(&p, [14_140, 900, 2_850]), Some((11, true)));
        assert_eq!(p.rate([14_140, 900, 2_850]).unwrap().of, Making::Drawings);
    }
}
