//! How far back the view has to stand so that what fades or moves near the camera is seen.

/// What a renderer does near the camera.
#[derive(Clone, Copy, Default)]
pub(crate) struct Near {
    /// Radius over distance at which it starts to fade, and at which it is gone.
    pub start: f32,
    pub end: f32,
    /// How far before its place it is drawn.
    pub bias: f32,
}

/// This much is seen well enough to stay.
const ENOUGH: f32 = 0.5;
/// Whoever steps back does so until this much is seen.
const MOST: f32 = 0.75;
/// Steps of an eighth of a power of two, up to 16,384 inches.
const STEPS: usize = 14 * 8;

fn at(step: usize) -> f32 {
    (step as f32 / 8.0).exp2()
}

/// How much of all that is drawn is seen from each step.
pub(crate) struct Seen {
    all: f32,
    /// What comes to be seen with each step.
    more: [f32; STEPS + 1],
}

impl Default for Seen {
    fn default() -> Self {
        Self { all: 0.0, more: [0.0; STEPS + 1] }
    }
}

impl Seen {
    pub fn add(&mut self, radius: f32, weight: f32, near: Near) {
        if !(weight > 0.0 && weight.is_finite()) {
            return;
        }
        self.all += weight;
        // A depth bias must not reach past the camera.
        let clear = near.bias * 1.2;
        let fades = near.start > 0.0;
        let share = |d: f32| {
            let wide = radius / d;
            if d < clear {
                0.0
            } else if !fades || wide <= near.start {
                1.0
            } else {
                ((near.end - wide) / (near.end - near.start)).max(0.0)
            }
        };
        // Nothing is seen before this step.
        let first = clear.max(if fades { radius / near.end } else { 0.0 }).max(1.0).log2() * 8.0;
        let mut before = 0.0;
        for (step, more) in self.more.iter_mut().enumerate().skip(first as usize) {
            let now = share(at(step));
            *more += weight * (now - before);
            before = now;
            if now >= 1.0 {
                break;
            }
        }
    }

    /// `distance`, or where to stand instead when too little is seen from there.
    pub fn stand(&self, distance: f32) -> f32 {
        let mut sum = 0.0;
        let mut here = true;
        for (step, more) in self.more.iter().enumerate() {
            sum += more;
            if at(step) < distance {
                continue;
            }
            if std::mem::take(&mut here) && sum >= self.all * ENOUGH {
                return distance;
            }
            if sum >= self.all * MOST {
                return at(step);
            }
        }
        distance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FADES: Near = Near { start: 0.1, end: 0.2, bias: 0.0 };

    fn seen(all: &[(f32, f32, Near)]) -> Seen {
        let mut s = Seen::default();
        all.iter().for_each(|(radius, weight, near)| s.add(*radius, *weight, *near));
        s
    }

    #[test]
    fn the_view_steps_back_only_as_far_as_it_must() {
        let wide = seen(&[(25.0, 1.0, FADES)]);
        // Gone at 125, whole at 250.
        let to = wide.stand(78.0);
        assert!((190.0..220.0).contains(&to), "{to}");
        assert_eq!(wide.stand(180.0), 180.0, "more than half is seen");
        assert_eq!(seen(&[(25.0, 1.0, Near::default())]).stand(78.0), 78.0);
    }

    #[test]
    fn a_small_part_does_not_move_the_view() {
        let near = seen(&[(5.0, 6.0, Near::default()), (25.0, 4.0, FADES)]);
        assert_eq!(near.stand(78.0), 78.0);
    }

    #[test]
    fn a_depth_bias_does_not_reach_past_the_camera() {
        let far = |bias| seen(&[(2.0, 1.0, Near { bias, ..Near::default() })]).stand(28.0);
        assert_eq!(far(10.0), 28.0);
        assert!((48.0..53.0).contains(&far(40.0)));
        assert!(far(5000.0) > 6000.0);
        assert_eq!(far(1e9), 28.0, "nowhere is it seen");
        assert_eq!(Seen::default().stand(28.0), 28.0);
    }
}
