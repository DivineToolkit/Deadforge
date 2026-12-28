//! How long the rest of a filling takes, by how fast this one has been so far.

use std::time::Duration;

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

#[derive(Default)]
pub struct Pace {
    seen: Vec<(Duration, Kinds)>,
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

    /// The least and the most minutes for what is `left`. `None` until that can be known.
    pub fn minutes(&self, left: Kinds) -> Option<[u32; 2]> {
        // The same workers make the pictures and then the models; the window draws meanwhile.
        let [pictures, models, drawings] = [PICTURES, MODELS, DRAWINGS].map(|k| self.seconds(k, left[k]));
        let (p, m, d) = (pictures?, models?, drawings?);
        let [least, most] = [0, 1].map(|i| (p[i] + m[i]).max(d[i]) / 60.0);
        let (least, most) = (least.floor() as u32, most.ceil().max(1.0) as u32);
        // Further apart it says nothing.
        (most <= 3 * least.max(2)).then_some([least, most])
    }

    fn seconds(&self, kind: usize, left: usize) -> Option<[f64; 2]> {
        if left == 0 {
            return Some([0.0; 2]);
        }
        // From the last look before the first was made.
        let start = self.seen.iter().rposition(|(_, made)| made[kind] == 0)?;
        let seen = &self.seen[start.max(self.seen.len().saturating_sub(LOOKS + 1))..];
        let speed = |part: &[(Duration, Kinds)]| {
            let (a, b) = (part.first()?, part.last()?);
            Some((b.1[kind] - a.1[kind]) as f64 / (b.0 - a.0).as_secs_f64())
        };
        if seen.len() <= ENOUGH.0 || seen.last()?.1[kind] < ENOUGH.1 {
            return None;
        }
        // It stays between the slowest and the fastest third of them.
        let third = (seen.len() - 1) / 3;
        let speeds: Option<Vec<f64>> = (0..3).map(|i| speed(&seen[i * third..=(i + 1) * third])).collect();
        let (slow, fast) = speeds?.into_iter().fold((f64::MAX, 0f64), |(a, b), s| (a.min(s), b.max(s)));
        (slow > 0.0).then(|| [left as f64 / fast, left as f64 / slow])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every five seconds at what `made` says of the second.
    fn after(seconds: u64, made: impl Fn(usize) -> Kinds) -> Pace {
        let mut p = Pace::default();
        for s in 0..=seconds {
            assert_eq!(p.look(Duration::from_secs(s), made(s as usize)), s % 5 == 0);
        }
        p
    }

    #[test]
    fn it_says_nothing_until_it_can_know() {
        let steady = |s| [14 * s, 0, 0];
        assert_eq!(after(40, steady).minutes([25_000, 0, 0]), None, "too early");
        assert_eq!(after(60, |s| [s / 2, 0, 0]).minutes([25_000, 0, 0]), None, "too few");
        assert_eq!(after(600, |s| [14 * s.min(30), 0, 0]).minutes([25_000, 0, 0]), None, "it stands still");
        // The models come after the pictures, so how long they take is not known yet.
        assert_eq!(after(60, steady).minutes([25_000, 9_000, 0]), None);
        assert_eq!(Pace::default().minutes([1, 0, 0]), None);
    }

    #[test]
    fn a_steady_run_takes_what_its_speed_says() {
        // 25.200 at 14 a second are 30 minutes.
        assert_eq!(after(60, |s| [14 * s, 0, 0]).minutes([25_200, 0, 0]), Some([30, 30]));
        assert_eq!(after(60, |s| [14 * s, 0, 0]).minutes([100, 0, 0]), Some([0, 1]));
    }

    #[test]
    fn an_uneven_run_gives_a_range() {
        // 10 a second, then 20.
        let p = after(90, |s| [10 * s.min(45) + 20 * s.saturating_sub(45), 0, 0]);
        assert_eq!(p.minutes([24_000, 0, 0]), Some([20, 40]));
        // 10 a second, then hardly any: anything between 40 minutes and a day.
        let p = after(90, |s| [10 * s.min(45) + s.saturating_sub(45) / 5, 0, 0]);
        assert_eq!(p.minutes([24_000, 0, 0]), None);
        assert_eq!(p.minutes([24, 0, 0]), Some([0, 2]));
        // What was slow long ago no longer counts.
        let p = after(600, |s| [s.min(300) + 20 * s.saturating_sub(300), 0, 0]);
        assert_eq!(p.minutes([24_000, 0, 0]), Some([20, 20]));
    }

    #[test]
    fn drawings_go_on_beside_the_rest() {
        let p = after(60, |s| [10 * s, 0, 2 * s]);
        assert_eq!(p.minutes([6_000, 0, 600]), Some([10, 10]), "the pictures take longer");
        assert_eq!(p.minutes([600, 0, 3_600]), Some([30, 30]), "the drawings do");
        // Pictures for a minute, then models.
        let p = after(120, |s| [10 * s.min(60), 2 * s.saturating_sub(60), 0]);
        assert_eq!(p.minutes([0, 1_200, 0]), Some([10, 10]));
    }
}
