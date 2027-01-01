//! Critically damped springs.
//!
//! A critically damped spring moves a value `x` towards a goal `g` as fast as
//! possible without overshoot. With `y = 2 ln 2 / half_life` the closed-form
//! solution for a constant goal over a step `dt` is
//!
//! ```text
//! j0 = x - g
//! j1 = v + j0 * y
//! x' = g + e^(-y dt) (j0 + j1 dt)
//! v' = e^(-y dt) (v - j1 y dt)
//! ```
//!
//! which is exact for any `dt`, so frame-rate changes do not change the motion.
//! `half_life` is the time for the remaining error to halve once the spring is
//! moving. An optional speed cap limits how far one step may move, which keeps
//! long reframes at a steady, broadcast-like pace.
//!
//! # A goal that travels
//!
//! Towards a goal that moves at a steady `u` that spring trails by
//! `2 u / y` for as long as the goal moves: 0.65 s of travel at a half-life
//! of 0.45 s (less half a step's travel in steps, each of which is handed
//! the goal where the step ends). [`Spring::follow`] is the same spring in
//! the goal's frame.
//! With `e = x - g` and `e' = v - u` the equation `e'' + 2 y e' + y^2 e = 0`
//! has the solution above in `e` and `e'`; back in the picture's frame,
//! over a step in which the goal travels `u dt` to `g`,
//!
//! ```text
//! j0 = x - (g - u dt)
//! j1 = (v - u) + j0 * y
//! x' = g + e^(-y dt) (j0 + j1 dt)
//! v' = u + e^(-y dt) ((v - u) - j1 y dt)
//! ```
//!
//! so the error answers only to the goal's *change* of pace: a goal at a
//! steady pace is met and kept, at any frame rate, and with `u = 0` every
//! term is the one above, to the last bit. A pace that is wrong by `d`
//! leaves the spring `2 d / y` behind, no worse than no pace at all while
//! the guess has the right sign and is not more than twice too large.
//!
//! The speed cap bounds the value's speed at `max_speed + |u|`, whichever
//! way it goes. Going the goal's way that is the cap *beyond the pace it
//! carries*: a reframe keeps its steady pace on top of a subject's walk.
//! Going against it the bound is the same and so the looser one: the
//! value is not held to `max_speed` across a goal that comes toward it.
//! The cap never pulls the value along (a pace that leaps does not make
//! the value leap: only the spring's damping brings its speed to the
//! goal's).
//!
//! # Steps and goals that are none
//!
//! The formulas above hold for every step, but a float does not hold
//! every term of them: over a step of `1e308` seconds `j1 dt` is past the
//! largest number while the decay has long been nothing, and nothing
//! times that is no number at all. A spring that took such a result would
//! keep it for good, since every later step starts from it. So a step
//! whose result is no finite number is taken for what the formulas tend
//! to as the step grows: the spring is at its goal, at the goal's pace.
//! A step that is no time (nothing, less, or no number) and a goal or a
//! pace that is no finite number move nothing: there is nowhere to go.
//! A cap that is no speed (less than nothing, or no number) is no cap,
//! and under a cap of nothing a value that is told no pace stays, however
//! long the step.
//!
//! **Invariant.** A spring whose value and velocity are finite has a
//! finite value and velocity after every step, whatever the step, the
//! goal, the pace, its half-life and its cap are.

use serde::{Deserialize, Serialize};

/// A one-dimensional critically damped spring.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spring {
    /// Current value.
    pub value: f64,
    /// Current velocity, in units per second.
    pub velocity: f64,
    /// Seconds for the remaining error to halve.
    pub half_life: f64,
    /// Largest speed in units per second, or `f64::INFINITY` for no cap.
    pub max_speed: f64,
}

impl Spring {
    /// A spring at rest at `value`.
    pub fn new(value: f64, half_life: f64, max_speed: f64) -> Self {
        Self {
            value,
            velocity: 0.0,
            half_life,
            max_speed,
        }
    }

    /// Advances the spring by `dt` seconds towards `goal`.
    pub fn step(&mut self, goal: f64, dt: f64) {
        self.follow(goal, 0.0, dt);
    }

    /// Advances the spring by `dt` seconds towards a goal that travels at
    /// `pace` units per second and is at `goal` when the step ends; see "A
    /// goal that travels" in the module docs. With a `pace` of zero this
    /// is [`step`](Self::step), bit for bit.
    pub fn follow(&mut self, goal: f64, pace: f64, dt: f64) {
        // No time, or nowhere to go; see "Steps and goals that are none".
        if dt.is_nan() || dt <= 0.0 || !goal.is_finite() || !pace.is_finite() {
            return;
        }
        if self.half_life <= 0.0 {
            self.velocity = 0.0;
            self.value = goal;
            return;
        }
        let y = self.rate();
        let j0 = self.value - (goal - pace * dt);
        let j1 = (self.velocity - pace) + j0 * y;
        let decay = (-y * dt).exp();
        let mut next = goal + decay * (j0 + j1 * dt);
        let mut next_velocity = pace + decay * ((self.velocity - pace) - j1 * y * dt);
        if !(next.is_finite() && next_velocity.is_finite()) {
            // A step that a float cannot hold the terms of: the spring is
            // where such steps tend to.
            (next, next_velocity) = (goal, pace);
        }

        // Under a bound of nothing the value stays, also over a step
        // without end.
        let most = self.bound(pace);
        let max_step = if most > 0.0 { most * dt } else { 0.0 };
        let step = next - self.value;
        if step.abs() > max_step {
            self.value += max_step.copysign(step);
            self.velocity = most.copysign(step);
        } else {
            self.value = next;
            self.velocity = next_velocity;
        }
    }

    /// The fastest the value travels on a step that is told `pace`, per
    /// second: the speed cap and the pace together; see "A goal that
    /// travels" in the module docs. A cap that is no speed (less than
    /// nothing, or no number) is none, and the bound then without end; so
    /// is that of a spring that snaps (no half-life), which is on its goal
    /// after any step, whatever its cap.
    pub(crate) fn bound(&self, pace: f64) -> f64 {
        let snaps = self.half_life <= 0.0;
        let cap = if self.max_speed >= 0.0 && !snaps {
            self.max_speed
        } else {
            f64::INFINITY
        };
        cap + pace.abs()
    }

    /// The spring's rate `y = 2 ln 2 / half_life`, per second: a spring
    /// at speed `v` whose goal is kept where the spring is comes to rest
    /// `v / (2 y)` further. Infinite for a spring that snaps (no
    /// half-life).
    pub fn rate(&self) -> f64 {
        if self.half_life <= 0.0 {
            return f64::INFINITY;
        }
        2.0 * std::f64::consts::LN_2 / self.half_life
    }

    /// Puts the spring at rest at `value`.
    pub fn reset(&mut self, value: f64) {
        self.value = value;
        self.velocity = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_halves_after_one_half_life_from_rest_roughly() {
        let mut s = Spring::new(0.0, 0.5, f64::INFINITY);
        for _ in 0..30 {
            s.step(1.0, 1.0 / 60.0);
        }
        // From rest a critically damped spring starts slowly, so after one
        // half-life the error is between 50% and 80% of the original.
        let error = 1.0 - s.value;
        assert!(error > 0.3 && error < 0.8, "error {error}");
    }

    #[test]
    fn never_overshoots_a_constant_goal() {
        let mut s = Spring::new(0.0, 0.3, f64::INFINITY);
        for _ in 0..600 {
            s.step(1.0, 1.0 / 60.0);
            assert!(s.value <= 1.0 + 1e-12);
        }
        assert!((s.value - 1.0).abs() < 1e-6);
    }

    #[test]
    fn result_does_not_depend_on_frame_rate() {
        let mut a = Spring::new(0.0, 0.4, f64::INFINITY);
        let mut b = a;
        for _ in 0..30 {
            a.step(1.0, 1.0 / 30.0);
        }
        for _ in 0..60 {
            b.step(1.0, 1.0 / 60.0);
        }
        assert!((a.value - b.value).abs() < 1e-9);
    }

    #[test]
    fn speed_cap_limits_each_step() {
        let mut s = Spring::new(0.0, 0.05, 0.5);
        s.step(10.0, 0.1);
        assert!((s.value - 0.05).abs() < 1e-12);
        assert!((s.velocity - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_half_life_that_is_no_number_keeps_the_speed_cap() {
        // Such a spring is at its goal after any step that its cap lets
        // it make ("Steps and goals that are none"): it is not one that
        // snaps, which keeps to no cap.
        let mut s = Spring::new(0.0, f64::NAN, 0.5);
        assert_eq!(s.bound(0.25), 0.75);
        s.step(10.0, 0.1);
        assert!((s.value - 0.05).abs() < 1e-12);
        assert_eq!(s.velocity, 0.5);
        for snaps in [0.0, -1.0, f64::NEG_INFINITY] {
            let mut s = Spring::new(0.0, snaps, 0.5);
            assert_eq!(s.bound(0.25), f64::INFINITY);
            s.step(10.0, 0.1);
            assert_eq!((s.value, s.velocity), (10.0, 0.0));
        }
    }

    #[test]
    fn zero_half_life_snaps_to_goal() {
        let mut s = Spring::new(0.0, 0.0, f64::INFINITY);
        s.step(3.0, 0.01);
        assert_eq!(s.value, 3.0);
        s.follow(4.0, 2.0, 0.01);
        assert_eq!((s.value, s.velocity), (4.0, 0.0));
        assert_eq!(s.rate(), f64::INFINITY);
        // Whatever speed it had is gone with the snap.
        s.velocity = 7.0;
        s.step(5.0, 0.01);
        assert_eq!((s.value, s.velocity), (5.0, 0.0));
    }

    /// Steps `spring` for `seconds` at `hz` towards a goal that starts at
    /// `from` and travels at `pace`, telling the spring `told` of that pace.
    /// Returns where the goal ended.
    fn chase(spring: &mut Spring, from: f64, pace: f64, told: f64, seconds: f64, hz: f64) -> f64 {
        let dt = 1.0 / hz;
        let mut goal = from;
        for _ in 0..(seconds * hz).round() as usize {
            goal += pace * dt;
            spring.follow(goal, told, dt);
        }
        goal
    }

    /// How far a spring of rate `y` ends a step behind a goal it is told
    /// nothing of, per unit of the goal's pace, at `hz` steps a second: two
    /// over the rate, less half a step's travel (a step is handed the goal
    /// where the step ends).
    fn trail(y: f64, hz: f64) -> f64 {
        2.0 / y - 0.5 / hz
    }

    #[test]
    fn a_goal_at_a_steady_pace_is_trailed_by_two_paces_over_the_rate() {
        for hz in [30.0, 60.0, 240.0] {
            let mut s = Spring::new(0.0, 0.45, f64::INFINITY);
            let goal = chase(&mut s, 0.0, 0.3, 0.0, 8.0, hz);
            let behind = 0.3 * trail(s.rate(), hz);
            assert!(
                (goal - s.value - behind).abs() < 1e-5,
                "{hz}: {}",
                goal - s.value
            );
        }
        // 0.65 s of travel at the framer's half-life, as the module says.
        let s = Spring::new(0.0, 0.45, f64::INFINITY);
        assert!((2.0 / s.rate() - 0.649).abs() < 0.001);
    }

    #[test]
    fn told_the_pace_the_spring_meets_the_goal_and_keeps_it() {
        let mut s = Spring::new(0.0, 0.45, f64::INFINITY);
        let goal = chase(&mut s, 0.1, 0.3, 0.3, 8.0, 60.0);
        assert!((goal - s.value).abs() < 1e-9, "{}", goal - s.value);
        assert!((s.velocity - 0.3).abs() < 1e-9);
        // From the goal, at its pace, nothing moves the spring off it.
        let goal = chase(&mut s, goal, 0.3, 0.3, 1.0, 60.0);
        assert!((goal - s.value).abs() < 1e-9);
    }

    #[test]
    fn a_pace_that_is_wrong_leaves_the_spring_behind_by_what_is_wrong() {
        for told in [0.1, 0.5] {
            let mut s = Spring::new(0.0, 0.45, f64::INFINITY);
            let goal = chase(&mut s, 0.0, 0.3, told, 8.0, 60.0);
            let behind = (0.3 - told) * trail(s.rate(), 60.0);
            assert!((goal - s.value - behind).abs() < 1e-5, "told {told}");
        }
    }

    #[test]
    fn with_no_pace_follow_is_the_plain_step_to_the_last_bit() {
        let mut state = 7u64;
        let mut next = || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..500 {
            let (value, velocity, goal) = (next() - 0.5, next() - 0.5, next() - 0.5);
            let (half_life, dt, cap) = (0.05 + next(), 0.001 + 0.1 * next(), 0.2 + next());
            let mut s = Spring::new(value, half_life, cap);
            s.velocity = velocity;
            s.follow(goal, 0.0, dt);
            // The closed form of the module docs for a goal that stands.
            let y = 2.0 * std::f64::consts::LN_2 / half_life;
            let j0 = value - goal;
            let j1 = velocity + j0 * y;
            let decay = (-y * dt).exp();
            let to = goal + decay * (j0 + j1 * dt);
            let expected = if (to - value).abs() > cap * dt {
                (
                    value + (cap * dt).copysign(to - value),
                    cap.copysign(to - value),
                )
            } else {
                (to, decay * (velocity - j1 * y * dt))
            };
            assert_eq!((s.value, s.velocity), expected);
        }
    }

    #[test]
    fn following_a_goal_at_its_pace_does_not_depend_on_frame_rate() {
        let mut a = Spring::new(0.0, 0.45, f64::INFINITY);
        a.velocity = -0.1;
        let mut b = a;
        chase(&mut a, 0.2, 0.3, 0.3, 0.5, 30.0);
        chase(&mut b, 0.2, 0.3, 0.3, 0.5, 120.0);
        assert!((a.value - b.value).abs() < 1e-12);
        assert!((a.velocity - b.velocity).abs() < 1e-12);
        // Still on its way: the agreement is not that of two springs at rest.
        assert!((0.2 + 0.3 * 0.5 - a.value).abs() > 0.05);
    }

    #[test]
    fn the_cap_is_the_cap_beyond_the_pace_carried() {
        // Far behind a goal that walks at 0.5: 0.4 of its own on top.
        let mut s = Spring::new(0.0, 0.45, 0.4);
        let dt = 1.0 / 60.0;
        let mut goal = 10.0;
        let mut top = 0.0f64;
        for _ in 0..240 {
            let before = s.value;
            goal += 0.5 * dt;
            s.follow(goal, 0.5, dt);
            top = top.max((s.value - before) / dt);
        }
        assert!((top - 0.9).abs() < 1e-9, "{top}");
        assert!((s.velocity - 0.9).abs() < 1e-12);
        // A goal that comes towards the spring: the same bound, never more.
        let mut s = Spring::new(0.0, 0.45, 0.4);
        let mut goal = 10.0;
        for _ in 0..240 {
            let before = s.value;
            goal -= 0.5 * dt;
            s.follow(goal, -0.5, dt);
            assert!((s.value - before).abs() / dt <= 0.9 + 1e-9);
        }
    }

    #[test]
    fn a_pace_that_leaps_does_not_make_the_value_leap() {
        // At rest on the goal; then told the goal runs. One step moves the
        // value by half the damping's pull times the step squared, not by
        // the pace times the step.
        let mut s = Spring::new(1.0, 0.45, f64::INFINITY);
        let dt = 1.0 / 60.0;
        s.follow(1.0, 5.0, dt);
        let pull = 2.0 * s.rate() * 5.0;
        assert!((s.value - 1.0).abs() < 0.5 * pull * dt * dt);
        assert!((s.value - 1.0).abs() < 0.1 * 5.0 * dt);
        assert!(s.velocity > 0.0 && s.velocity < pull * dt);
    }

    /// What a step, a goal, a pace, a half-life or a cap may be handed as:
    /// ordinary numbers, the ends of what a float holds, and none.
    const ANY: [f64; 14] = [
        0.0,
        5e-324,
        1e-12,
        1.0 / 30.0,
        0.45,
        1.0,
        -1.0,
        1e6,
        1e150,
        f64::MAX,
        -f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ];

    #[test]
    fn a_finite_spring_is_finite_after_any_step_whatsoever() {
        let mut steps = 0;
        for value in [0.0, 0.5, -1e6, 1e150, f64::MAX, -f64::MAX] {
            for velocity in [0.0, -0.3, 1e6, f64::MAX, -f64::MAX] {
                for (goal, pace) in ANY.iter().flat_map(|g| ANY.iter().map(move |p| (*g, *p))) {
                    for (half_life, cap) in
                        ANY.iter().flat_map(|h| ANY.iter().map(move |c| (*h, *c)))
                    {
                        for dt in ANY {
                            let mut s = Spring {
                                value,
                                velocity,
                                half_life,
                                max_speed: cap,
                            };
                            s.follow(goal, pace, dt);
                            assert!(
                                s.value.is_finite() && s.velocity.is_finite(),
                                "{s:?} from {value:e} at {velocity:e}, to {goal:e} at {pace:e}, in {dt:e}"
                            );
                            steps += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(steps, 6 * 5 * 14usize.pow(5));
    }

    #[test]
    fn a_step_too_long_for_a_float_ends_on_the_goal_at_the_goals_pace() {
        // 1e300 s is still computed; past it a term is no number.
        for dt in [1e300, f64::MAX, f64::INFINITY] {
            for cap in [f64::INFINITY, 0.4] {
                for (velocity, pace) in [(0.0, 0.0), (-0.3, 0.0), (0.2, 0.5), (1e10, -0.5)] {
                    let mut s = Spring::new(0.25, 0.45, cap);
                    s.velocity = velocity;
                    s.follow(0.75, pace, dt);
                    assert_eq!(
                        (s.value, s.velocity),
                        (0.75, pace),
                        "{dt:e}, cap {cap}, from {velocity}"
                    );
                }
            }
        }
        // And a spring it took there goes on as any other.
        let mut s = Spring::new(0.25, 0.45, 0.4);
        s.step(0.75, f64::MAX);
        let mut fresh = Spring::new(0.75, 0.45, 0.4);
        for _ in 0..30 {
            s.step(0.5, 1.0 / 30.0);
            fresh.step(0.5, 1.0 / 30.0);
        }
        assert_eq!(s, fresh);
        assert!(s.value < 0.7 && s.value > 0.5);
    }

    #[test]
    fn no_time_and_no_place_to_go_move_nothing() {
        let at = Spring {
            value: 0.25,
            velocity: -0.1,
            half_life: 0.45,
            max_speed: 0.4,
        };
        let snaps = Spring {
            half_life: 0.0,
            ..at
        };
        for spring in [at, snaps] {
            for dt in [0.0, -0.0, -1.0, f64::NEG_INFINITY, f64::NAN] {
                let mut s = spring;
                s.follow(0.75, 0.2, dt);
                assert_eq!(s, spring, "{dt}");
            }
            for none in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                for dt in [1.0 / 30.0, f64::MAX, f64::INFINITY] {
                    let mut s = spring;
                    s.follow(none, 0.2, dt);
                    assert_eq!(s, spring, "to {none} in {dt:e}");
                    s.follow(0.75, none, dt);
                    assert_eq!(s, spring, "at {none} in {dt:e}");
                }
            }
        }
    }

    #[test]
    fn a_cap_of_nothing_holds_the_value_and_one_that_is_no_speed_is_none() {
        for dt in [1.0 / 30.0, 1.0, 1e300, f64::MAX, f64::INFINITY] {
            let mut held = Spring::new(0.25, 0.45, 0.0);
            held.velocity = 0.3;
            held.step(0.75, dt);
            assert_eq!((held.value, held.velocity), (0.25, 0.0), "{dt:e}");
            let mut free = Spring::new(0.25, 0.45, f64::INFINITY);
            free.step(0.75, dt);
            assert!(free.value > 0.25, "{dt:e}");
            for cap in [-0.4, f64::NEG_INFINITY, f64::NAN] {
                let mut s = Spring::new(0.25, 0.45, cap);
                s.step(0.75, dt);
                assert_eq!(
                    (s.value, s.velocity),
                    (free.value, free.velocity),
                    "{cap} {dt:e}"
                );
            }
        }
        // A pace carried is speed allowed on top of any cap, also on top
        // of a cap of nothing.
        let mut s = Spring::new(0.25, 0.45, 0.0);
        s.follow(10.0, 0.5, 0.1);
        assert!((s.value - 0.3).abs() < 1e-15 && s.velocity == 0.5, "{s:?}");
    }

    #[test]
    fn reset_puts_a_moving_spring_at_rest_where_it_is_told() {
        let mut s = Spring::new(0.0, 0.4, 2.0);
        for _ in 0..10 {
            s.step(1.0, 1.0 / 60.0);
        }
        assert!(s.value > 0.0 && s.velocity > 0.0, "{s:?}");
        s.reset(0.7);
        // At rest there, and the same spring otherwise.
        assert_eq!(s, Spring::new(0.7, 0.4, 2.0));
        // At rest on its goal it stays.
        s.step(0.7, 1.0 / 60.0);
        assert_eq!((s.value, s.velocity), (0.7, 0.0));
    }
}
