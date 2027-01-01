//! Tests for the cap on what an axis picks up: the even start and where
//! the speed cap ends it, at any frame rate; what is left alone (a step
//! within reach, slowing down, a cap, a time or a pace that is none); the
//! frame of a goal that travels, in which taking up its pace is slowing
//! down, and the picture's, in which it is picking up; a step within
//! which the axis turns round; that a step is only ever held back; and
//! that no step of a real spring picks up more than it may. How a step
//! ends against its own travel, and what is seen of a held spring from
//! one step to the next, is in `tests/shown.rs`; springs that snap, the
//! mirror image, numbers that are none and a spring left alone beside
//! one that is held in `tests/whole.rs`.

use super::*;

mod shown;
mod whole;

/// The next value of a fixed pseudo-random sequence, in `0..1`.
fn next(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

/// [`hold_back`] in a frame that travels at `pace`, under the bound that
/// `spring` has beside that pace: the frame of a goal whose pace the
/// spring was told.
fn hold(spring: &mut Spring, from: f64, was: f64, pace: f64, pickup: f64, dt: f64) {
    let bound = spring.bound(pace);
    hold_back(spring, from, was, pace, bound, pickup, dt);
}

/// A spring with a speed cap of `most` and a goal that stands, which
/// travelled at `was` and was put `step` on from `from` by its own step of
/// `dt` seconds, which it ended pulling as hard as ever (faster than any
/// start here is), then held back under `pickup`.
fn held(from: f64, was: f64, step: f64, pickup: f64, most: f64, dt: f64) -> Spring {
    let mut spring = Spring::new(from + step, 0.45, most);
    spring.velocity = 1e3_f64.copysign(step);
    hold(&mut spring, from, was, 0.0, pickup, dt);
    spring
}

/// Takes `spring`, whose goal stands, through steps of the lengths
/// `steps`, each of which its own spring would have made `pull` long had
/// its speed cap let it (as [`Spring::follow`] cuts a step, and says it
/// travels at the cap then), and returns the seconds gone.
fn pulled(spring: &mut Spring, steps: &[f64], pull: f64, pickup: f64) -> f64 {
    let most = spring.max_speed;
    let mut seconds = 0.0;
    for &dt in steps {
        let (from, was) = (spring.value, spring.velocity);
        if pull.abs() > most * dt {
            spring.value = from + (most * dt).copysign(pull);
            spring.velocity = most.copysign(pull);
        } else {
            spring.value = from + pull;
            spring.velocity = pull / dt;
        }
        hold(spring, from, was, 0.0, pickup, dt);
        seconds += dt;
    }
    seconds
}

/// Step lengths that add up to `seconds`: `hz` a second, or uneven ones
/// when `hz` is zero.
fn steps(seconds: f64, hz: f64) -> Vec<f64> {
    if hz > 0.0 {
        return vec![1.0 / hz; (seconds * hz).round() as usize];
    }
    let mut state = 5u64;
    let mut out = Vec::new();
    let mut left = seconds;
    while left > 0.0 {
        let dt = (0.004 + 0.06 * next(&mut state)).min(left);
        out.push(dt);
        left -= dt;
    }
    out
}

/// An even start by itself, which every hold is measured against: how far
/// it gets and how fast it travels then, on both sides of the place where
/// it reaches its most. (A hold asks for the end speed again against the
/// speed the axis had, so only a step longer than a second shows a wrong
/// one there; here it is read where it is made.)
#[test]
fn an_even_start_gets_as_far_and_as_fast_as_its_arithmetic_says() {
    let same = |got: (f64, f64), far: f64, speed: f64| {
        assert!((got.0 - far).abs() < 1e-12, "{got:?}, not {far} far");
        assert!((got.1 - speed).abs() < 1e-12, "{got:?}, not {speed} fast");
    };
    // From rest, a tenth of a second at half a unit a second, each second:
    // a speed of 0.05, and half of that on average over the tenth.
    same(reach(0.0, 0.5, 10.0, 0.1), 0.0025, 0.05);
    // From a speed of its own.
    same(reach(1.0, 0.5, 10.0, 0.1), 0.1025, 1.05);
    // Over a step of four seconds, and of a quarter of one.
    same(reach(0.0, 2.5, 100.0, 4.0), 20.0, 10.0);
    same(reach(0.0, 2.5, 100.0, 0.25), 0.078_125, 0.625);
    // From a speed the other way it stands until that is lost (0.04 s
    // here), and sets off over what is left of the step.
    same(reach(-0.02, 0.5, 10.0, 0.1), 0.0009, 0.03);
    // One that is not lost within the step leaves it standing.
    same(reach(-1.0, 0.5, 10.0, 0.1), 0.0, 0.0);
    // Getting to its most within the step (after 0.04 s here), it travels
    // at that from there on.
    same(reach(0.0, 0.5, 0.02, 0.1), 0.0004 + 0.0012, 0.02);
    // And after standing first: 0.04 s lost, 0.04 s to its most, 0.12 s
    // at it.
    same(reach(-0.02, 0.5, 0.02, 0.2), 0.0004 + 0.0024, 0.02);
    // Where it gets there as the step ends, both accounts say the same.
    same(reach(0.0, 0.5, 0.05, 0.1), 0.0025, 0.05);
    // A most without end is never reached.
    same(reach(0.25, 2.0, f64::INFINITY, 0.5), 0.375, 1.25);
    // Numbers at which the start does not count as there within the step
    // and the speed it picked up rounds to a hair past its most: the
    // speed is the most, to the last bit.
    for (pickup, most, dt) in [
        (
            0.841_362_077_270_363_2,
            0.028_045_402_575_678_77,
            1.0 / 30.0,
        ),
        (
            4.557_907_974_003_442_5,
            0.075_965_132_900_057_37,
            1.0 / 60.0,
        ),
        (
            1.383_286_930_224_750_8,
            0.057_636_955_426_031_276,
            1.0 / 24.0,
        ),
    ] {
        assert!(
            (most - 0.0) / pickup >= dt && pickup * dt > most,
            "{pickup}"
        );
        assert_eq!(reach(0.0, pickup, most, dt).1, most);
    }
}

#[test]
fn a_hard_pull_from_rest_is_an_even_start_at_any_frame_rate() {
    // The spring would go a whole unit every step; the axis picks up 1.5 a
    // second each second instead, and is `1.5 t² / 2` on after `t`.
    for hz in [24.0, 30.0, 60.0, 240.0, 0.0] {
        let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
        let t = pulled(&mut spring, &steps(0.5, hz), 1.0, 1.5);
        assert!((t - 0.5).abs() < 1e-12, "{hz}: {t}");
        assert!(
            (spring.value - (0.2 + 1.5 * t * t / 2.0)).abs() < 1e-12,
            "{hz}: {}",
            spring.value
        );
        assert!((spring.velocity - 1.5 * t).abs() < 1e-12, "{hz}");
    }
    // The other way it is the same start, mirrored.
    let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
    pulled(&mut spring, &steps(0.5, 30.0), -1.0, 1.5);
    assert!((spring.value - (0.2 - 1.5 * 0.125)).abs() < 1e-12);
    assert!((spring.velocity + 0.75).abs() < 1e-12);
}

#[test]
fn the_speed_cap_ends_the_start_where_an_even_start_meets_it() {
    // At 1.5 a second each second a cap of 0.4 is met after 0.2667 s and
    // 0.0533 of travel; from then on the axis travels at the cap.
    let (pickup, most) = (1.5, 0.4);
    let met = most / pickup;
    for hz in [24.0, 30.0, 60.0, 240.0, 0.0] {
        // Before the cap is met: the even start.
        let mut spring = Spring::new(0.0, 0.45, most);
        let t = pulled(&mut spring, &steps(0.25, hz), 1.0, pickup);
        assert!((spring.value - pickup * t * t / 2.0).abs() < 1e-12, "{hz}");
        assert!((spring.velocity - pickup * t).abs() < 1e-12, "{hz}");
        // After it, also where one step holds the moment it is met: as far
        // as the start and the cap take it, to the step.
        let t = t + pulled(&mut spring, &steps(0.75, hz), 1.0, pickup);
        let far = most * met / 2.0 + most * (t - met);
        assert!((spring.value - far).abs() < 1e-12, "{hz}: {}", spring.value);
        assert_eq!(spring.velocity, most, "{hz}");
    }
    // One long step over the whole of it.
    let spring = held(0.0, 0.0, 0.4, pickup, most, 1.0);
    assert!((spring.value - (most * met / 2.0 + most * (1.0 - met))).abs() < 1e-15);
    assert_eq!(spring.velocity, most);
    // A step that ends on the very moment: both accounts give the same.
    let spring = held(0.0, 0.0, 0.1, pickup, most, met);
    assert!((spring.value - most * met / 2.0).abs() < 1e-15);
    assert!((spring.velocity - most).abs() < 1e-15);
}

#[test]
fn a_start_goes_on_from_the_speed_the_axis_had() {
    // Travelling at 0.1 already, a tenth of a second at 1.5: 0.1 * 0.1 +
    // 1.5 * 0.01 / 2 further, at 0.25.
    let spring = held(0.3, 0.1, 0.5, 1.5, f64::INFINITY, 0.1);
    assert!((spring.value - (0.3 + 0.01 + 0.0075)).abs() < 1e-15);
    assert!((spring.velocity - 0.25).abs() < 1e-15);
    // Mirrored.
    let spring = held(0.3, -0.1, -0.5, 1.5, f64::INFINITY, 0.1);
    assert!((spring.value - (0.3 - 0.01 - 0.0075)).abs() < 1e-15);
    assert!((spring.velocity + 0.25).abs() < 1e-15);
}

#[test]
fn in_a_frame_that_stands_a_speed_the_other_way_is_lost_before_the_start() {
    // At 1.5 a second each second, a speed of 0.1 the other way takes
    // 0.0667 s to lose. The axis stands for that long and starts evenly
    // in the 0.0333 s that are left of a tenth of a second: 1.5 / 2 of
    // their square on, at 0.05. (How fast it went the other way; how far
    // the step gets, and how fast it ends.)
    let third = 0.1 / 3.0;
    for (was, far, speed) in [
        (-0.1, 1.5 * third * third / 2.0, 0.05),
        (-0.03, 1.5 * 0.08 * 0.08 / 2.0, 0.12),
        // All of the step, or more, to lose it: it stands.
        (-0.15, 0.0, 0.0),
        (-3.0, 0.0, 0.0),
        (f64::NEG_INFINITY, 0.0, 0.0),
    ] {
        for sign in [1.0, -1.0] {
            let spring = held(0.3, sign * was, sign * 0.5, 1.5, f64::INFINITY, 0.1);
            let case = format!("{was} {sign}");
            assert!((spring.value - (0.3 + sign * far)).abs() < 1e-15, "{case}");
            assert!((spring.velocity - sign * speed).abs() < 1e-15, "{case}");
        }
    }
    // Under a speed cap that the start meets within the step as well: a
    // second, of which 0.0667 s standing, 0.2 s up to a cap of 0.3 and
    // the rest at it.
    let spring = held(0.0, -0.1, 0.9, 1.5, 0.3, 1.0);
    let far = 0.3 * 0.2 / 2.0 + 0.3 * (1.0 - 0.1 / 1.5 - 0.2);
    assert!((spring.value - far).abs() < 1e-15, "{}", spring.value);
    assert_eq!(spring.velocity, 0.3);
}

#[test]
fn in_a_frame_that_travels_a_speed_the_other_way_counts_for_nothing() {
    // On top of a pace of 0.3 the same axis, 0.1 or 3 short of the pace
    // and pulled ahead of its goal, starts as from rest there: the pace
    // of such a frame is another on every step, and what the axis has
    // "the other way" in it is in part that change (the module docs, "A
    // step that turns the axis round").
    for pace in [0.3, -0.3, 1e-9] {
        for short in [0.1, 3.0] {
            for sign in [1.0, -1.0] {
                let (from, dt) = (0.3, 0.1);
                let mut spring = Spring::new(from + pace * dt + sign * 0.5, 0.45, f64::INFINITY);
                spring.velocity = pace + sign * 1e3;
                hold(&mut spring, from, pace - sign * short, pace, 1.5, dt);
                let gained = spring.value - from - pace * dt;
                let case = format!("{pace} {short} {sign}");
                assert!((gained - sign * 0.0075).abs() < 1e-15, "{case}");
                assert!(
                    (spring.velocity - pace - sign * 0.15).abs() < 1e-12,
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn a_step_within_reach_is_the_springs_own_to_the_last_bit() {
    // From 0.1 a second, a tenth of a second at 1.5 reaches 0.0175, and
    // 0.25 a second. A step that got less far shows less speed than
    // that start, and may end 0.075 above what it shows (`tests/shown.rs`).
    // (How far the step went, and the fastest it may end the way it went.)
    let reach = 0.1 * 0.1 + 1.5 * 0.01 / 2.0;
    for (step, most) in [
        (0.0, 0.075),
        (1e-9, 0.075 + 1e-8),
        (0.01, 0.175),
        (reach - 1e-12, 0.25 - 1e-11),
    ] {
        for sign in [1.0, -1.0] {
            // With any speed that it may have picked up by then, or
            // slowed to: the other way, what is left of a step's start
            // (0.15) once the 0.1 it had is lost.
            for own in [most - 1e-12, 0.07, 0.0, -0.03, -0.05] {
                let mut spring = Spring::new(0.3 + sign * step, 0.45, 0.4);
                spring.velocity = sign * own;
                let before = spring;
                hold(&mut spring, 0.3, sign * 0.1, 0.0, 1.5, 0.1);
                assert_eq!(spring, before, "{step} {sign} {own}");
            }
            // One that ended faster is left where the spring put it, and
            // slowed to that.
            for (own, left) in [
                (7.0, most),
                (most + 0.01, most),
                (-0.06, -0.05),
                (-7.0, -0.05),
            ] {
                let mut spring = Spring::new(0.3 + sign * step, 0.45, 0.4);
                spring.velocity = sign * own;
                hold(&mut spring, 0.3, sign * 0.1, 0.0, 1.5, 0.1);
                assert_eq!(spring.value, 0.3 + sign * step, "{step} {sign}");
                assert!(
                    (spring.velocity - sign * left).abs() < 1e-13,
                    "{step} {sign} {own}: {}",
                    spring.velocity
                );
            }
        }
    }
    // A hair further, and it is cut.
    let spring = held(0.3, 0.1, reach + 1e-9, 1.5, f64::INFINITY, 0.1);
    assert!((spring.value - (0.3 + reach)).abs() < 1e-15);
    assert!((spring.velocity - 0.25).abs() < 1e-15);
}

#[test]
fn a_step_that_is_cut_ends_no_faster_than_a_spring_that_far_behind_may() {
    // From rest, a tenth of a second at 1.5 reaches 0.0075 and 0.15 a
    // second. A spring whose own step went 0.05 is cut 0.0425 short of
    // where it put itself, and may end the step faster than its own did
    // by that, times its rate (3.08 a second at a half-life of 0.45 s,
    // so 0.131): that far behind, a spring that much faster is never
    // ahead of one left alone. That is less than the even start's speed
    // only where the spring's own step ended all but standing. A spring
    // that ended on its way back, or with a speed that is no number,
    // counts as one that stood. (How far the spring's own step went and
    // how fast it ended; how fast the held step ends.)
    let rate = 2.0 * std::f64::consts::LN_2 / 0.45;
    for (step, own, left) in [
        (0.05, 0.1, 0.15),
        (0.05, 0.15, 0.15),
        (0.05, 1e9, 0.15),
        (0.05, 0.02, 0.15),
        (0.05, 0.01, 0.01 + rate * 0.0425),
        (0.05, 0.0, rate * 0.0425),
        (0.05, -0.3, rate * 0.0425),
        (0.05, f64::NAN, rate * 0.0425),
        // Cut by little, it is the spring's own speed and little more.
        (0.0085, 0.1, 0.1 + rate * 0.001),
        (0.0085, 0.0, rate * 0.001),
        (0.0085, 0.2, 0.15),
    ] {
        for sign in [1.0, -1.0] {
            let mut spring = Spring::new(0.3 + sign * step, 0.45, f64::INFINITY);
            spring.velocity = sign * own;
            hold(&mut spring, 0.3, 0.0, 0.0, 1.5, 0.1);
            assert!((spring.value - (0.3 + sign * 0.0075)).abs() < 1e-15);
            assert!(
                (spring.velocity - sign * left).abs() < 1e-12,
                "{step} {own} {sign}: {}",
                spring.velocity
            );
        }
    }
    // The rate is the spring's own. One that snaps (no half-life, or one
    // that is no number) has no speed of its own after any step, and any
    // cut leaves it the even start's; one that never moves of itself (a
    // half-life without end) keeps to the speed its own step ended with.
    for (half_life, own, left) in [
        (0.0, 0.0, 0.15),
        (-1.0, 0.0, 0.15),
        (f64::NAN, 0.0, 0.15),
        (f64::INFINITY, 0.0, 0.0),
        (f64::INFINITY, 0.1, 0.1),
        (f64::INFINITY, 0.4, 0.15),
    ] {
        let mut spring = Spring::new(0.35, half_life, f64::INFINITY);
        spring.velocity = own;
        hold(&mut spring, 0.3, 0.0, 0.0, 1.5, 0.1);
        assert!((spring.value - 0.3075).abs() < 1e-15, "{half_life}");
        assert!(
            (spring.velocity - left).abs() < 1e-15,
            "{half_life} {own}: {}",
            spring.velocity
        );
    }
}

#[test]
fn slowing_down_is_never_held_back() {
    // Whatever speed the axis had on its goal, a step that gains less on
    // it than that speed would have, and ends slower than the step as a
    // whole went (as one does over which the axis slowed all through),
    // is left alone, under the smallest cap there is. (`tests/shown.rs`
    // has the same of real springs.)
    let mut state = 11u64;
    for _ in 0..2000 {
        let pace = if next(&mut state) < 0.3 {
            0.0
        } else {
            2.0 * next(&mut state) - 1.0
        };
        let was = pace + 4.0 * next(&mut state) - 2.0;
        let dt = 0.002 + 0.1 * next(&mut state);
        let step = (was - pace) * dt * next(&mut state);
        let most = 0.1 + 3.0 * next(&mut state);
        let mut spring = Spring::new(0.5 + pace * dt + step, 0.45, most);
        // Slower on its goal than it was, the way it went, and than
        // the step shows it went on the whole.
        spring.velocity = pace + step / dt * next(&mut state);
        let before = spring;
        hold(&mut spring, 0.5, was, pace, 1e-9, dt);
        assert_eq!(spring, before, "{was} {pace} {dt} {step}");
    }
}

#[test]
fn an_axis_that_turns_round_in_a_frame_that_stands_first_loses_the_speed_it_had() {
    // An axis that travels away from a goal a unit off. The spring pulls
    // it about within the one step (9.5 a second each second, that far
    // off) and would have it coming at nearly the speed it was going
    // at: more than it may pick up in a step. Held at 1.25, the speed it
    // had the other way is lost first, at that rate, and the start is
    // what is left of the step. (How fast it went away; whether the
    // spring's own step came out nearer the goal on the whole; how far
    // the held step gets that way, and how fast it ends.)
    let dt = 1.0 / 30.0;
    let left = dt - 0.02 / 1.25;
    for (away, nearer, far, speed) in [
        (0.02, true, 1.25 * left * left / 2.0, 1.25 * dt - 0.02),
        (0.1, true, 0.0, 0.0),
        (0.17, false, 0.0, 0.0),
        (0.32, false, 0.0, 0.0),
    ] {
        for way in [1.0, -1.0] {
            let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
            spring.velocity = -away * way;
            spring.follow(0.2 + way, 0.0, dt);
            let own = spring;
            let gained = |s: &Spring| (s.value - 0.2) * way;
            let case = format!("{away} {way}");
            // (Coming, as its own step ends: barely, from the fastest.)
            assert!(own.velocity * way > 0.0, "{case}");
            assert!(away > 0.3 || own.velocity * way > 3.0 * 1.25 * dt, "{case}");
            hold(&mut spring, 0.2, -away * way, 0.0, 1.25, dt);
            if nearer {
                // Cut to the start that is left: none, where losing the
                // speed takes the whole step.
                assert!(gained(&own) > far + 1e-3, "{case}");
                assert!((gained(&spring) - far).abs() < 1e-15, "{case}");
            } else {
                // Away on the whole: slowing down, and the spring's own.
                assert!(gained(&own) < 0.0, "{case}");
                assert_eq!(spring.value, own.value, "{case}");
            }
            assert!(
                (spring.velocity * way - speed).abs() < 1e-15,
                "{case}: {}",
                spring.velocity
            );
        }
    }
    // One that a weak pull turns, and that ends the step within what is
    // left of its start, is the spring's own; so is every one without a
    // cap.
    for (away, off, pickup) in [(0.01, 0.05, 1.25), (0.32, 1.0, f64::INFINITY)] {
        let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
        spring.velocity = -away;
        spring.follow(0.2 + off, 0.0, dt);
        let own = spring;
        assert!(own.velocity > 0.0, "{away}");
        hold(&mut spring, 0.2, -away, 0.0, pickup, dt);
        assert_eq!(spring, own, "{away}");
    }
}

#[test]
fn an_axis_that_turns_round_on_top_of_a_pace_starts_as_from_rest_there() {
    // An axis that loses ground on a goal a unit ahead of it, which
    // travels. The spring pulls it about within the one step, and would
    // have it gaining by nearly what it was losing as the step ends. In
    // a frame that travels, what the axis was losing counts for nothing:
    // the step is an even start from rest on top of the pace. (How fast
    // it was losing ground, and what comes of the step: cut, since it
    // gained ground on the whole; and slowed to the speed an even start
    // from rest has come to, since the spring ended faster. With neither
    // the step is the spring's own.)
    let dt = 1.0 / 30.0;
    let even = 1.25 * dt;
    for (losing, cut, slowed) in [(0.1, true, true), (0.17, false, true), (0.32, false, false)] {
        for pace in [0.3, -0.7] {
            for way in [1.0, -1.0] {
                let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
                spring.velocity = pace - losing * way;
                let was = spring.velocity;
                spring.follow(0.2 + pace * dt + way, pace, dt);
                let own = spring;
                let gained = |s: &Spring| (s.value - 0.2 - pace * dt) * way;
                let over = |s: &Spring| (s.velocity - pace) * way;
                let case = format!("{losing} {pace} {way}");
                assert!(over(&own) > 0.0, "{case}");
                hold(&mut spring, 0.2, was, pace, 1.25, dt);
                if cut {
                    assert!(gained(&own) > even * dt / 2.0, "{case}");
                    assert!((gained(&spring) - even * dt / 2.0).abs() < 1e-15, "{case}");
                } else {
                    assert!(gained(&own) < 0.0, "{case}");
                    assert_eq!(spring.value, own.value, "{case}");
                }
                if slowed {
                    assert!(over(&own) > 3.0 * even, "{case}: {}", over(&own));
                    assert!((over(&spring) - even).abs() < 1e-15, "{case}");
                } else {
                    assert!(over(&own) < even, "{case}: {}", over(&own));
                    assert_eq!(spring, own, "{case}");
                }
            }
        }
    }
    // Under a smaller cap the last of them is slowed as well, and with no
    // cap none is touched.
    let pace = 0.3;
    let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
    spring.velocity = pace - 0.32;
    spring.follow(1.2 + pace * dt, pace, dt);
    let own = spring;
    hold(&mut spring, 0.2, pace - 0.32, pace, 0.3, dt);
    assert_eq!(spring.value, own.value);
    assert!((spring.velocity - pace - 0.3 * dt).abs() < 1e-15);
    let mut spring = own;
    hold(&mut spring, 0.2, pace - 0.32, pace, f64::INFINITY, dt);
    assert_eq!(spring, own);
}

#[test]
fn taking_up_a_pace_is_not_held_back() {
    // A spring slower than the goal it is told travels, whose own step
    // took it anywhere between going on as it was and going as fast as
    // the goal: however hard that picks up speed in the picture, seen
    // from the goal it is falling behind more slowly, and it is left
    // alone under the smallest cap there is.
    let mut state = 13u64;
    let mut hard = 0;
    for _ in 0..2000 {
        let pace = (0.05 + next(&mut state)) * if next(&mut state) < 0.5 { 1.0 } else { -1.0 };
        let was = pace * next(&mut state);
        let dt = 0.002 + 0.1 * next(&mut state);
        let taken = was + (pace - was) * next(&mut state);
        let mut spring = Spring::new(0.5 + taken * dt, 0.45, f64::INFINITY);
        spring.velocity = was + (pace - was) * next(&mut state);
        let before = spring;
        hold(&mut spring, 0.5, was, pace, 1e-9, dt);
        assert_eq!(spring, before, "{was} {pace} {dt} {taken}");
        // Told no pace, the same step is a start, and cut.
        hold(&mut spring, 0.5, was, 0.0, 1e-9, dt);
        hard += usize::from(spring != before);
    }
    assert!(hard > 1900, "{hard}");
}

#[test]
fn the_cap_is_counted_in_the_frame_of_the_goal() {
    // A spring that has its goal's pace and is pulled half a unit ahead of
    // the goal, or back: the even start it makes from rest, on top of the
    // pace.
    for pace in [0.0, 0.3, -0.3, 1.0] {
        for sign in [1.0, -1.0] {
            let (from, dt) = (0.3, 0.1);
            let mut spring = Spring::new(from + pace * dt + sign * 0.5, 0.45, f64::INFINITY);
            spring.velocity = pace + sign * 1e3;
            hold(&mut spring, from, pace, pace, 1.5, dt);
            let gained = spring.value - from - pace * dt;
            assert!((gained - sign * 0.0075).abs() < 1e-15, "{pace} {sign}");
            assert!((spring.velocity - pace - sign * 0.15).abs() < 1e-12);
        }
    }
    // It goes on from the speed it had on top of the pace: 0.1 more than
    // a pace of 0.3, so 0.0175 gained and 0.25 on top after the step.
    let mut spring = Spring::new(0.3 + 0.03 + 0.5, 0.45, f64::INFINITY);
    spring.velocity = 1e3;
    hold(&mut spring, 0.3, 0.4, 0.3, 1.5, 0.1);
    assert!((spring.value - (0.3 + 0.03 + 0.0175)).abs() < 1e-15);
    assert!((spring.velocity - 0.55).abs() < 1e-12);
    // A speed short of the pace is none the way of a step that gains.
    let mut spring = Spring::new(0.3 + 0.03 + 0.5, 0.45, f64::INFINITY);
    spring.velocity = 1e3;
    hold(&mut spring, 0.3, 0.1, 0.3, 1.5, 0.1);
    assert!((spring.value - (0.3 + 0.03 + 0.0075)).abs() < 1e-15);
    assert!((spring.velocity - 0.45).abs() < 1e-12);
}

#[test]
fn on_top_of_a_pace_the_most_is_what_the_springs_bound_leaves_that_way() {
    // A speed cap of 0.4 and a pace of 0.3: the spring travels at 0.7 at
    // most, either way. Gaining on its goal that is 0.4 on top of the
    // pace; falling back, a whole unit. One second from the goal's pace,
    // pulled as far as the bound lets the spring go: the even start at 1.5
    // meets that most after `most / 1.5` seconds and goes on at it.
    for (pace, sign, most) in [
        (0.3, 1.0, 0.4),
        (0.3, -1.0, 1.0),
        (-0.3, -1.0, 0.4),
        (-0.3, 1.0, 1.0),
    ] {
        let mut spring = Spring::new(sign * 0.7, 0.45, 0.4);
        spring.velocity = sign * 0.7;
        hold(&mut spring, 0.0, pace, pace, 1.5, 1.0);
        let met = most / 1.5;
        let far = most * met / 2.0 + most * (1.0 - met);
        assert!(
            (spring.value - (pace + sign * far)).abs() < 1e-15,
            "{pace} {sign}"
        );
        // In the picture that is the bound itself, which the spring said
        // it travelled at.
        assert!(
            (spring.velocity - sign * 0.7).abs() < 1e-15,
            "{pace} {sign}"
        );
    }
}

#[test]
fn at_its_most_already_the_step_is_the_springs() {
    // The spring's own cap has cut this step to 0.4 a second; an axis that
    // travelled that fast, or faster, picks nothing up on it.
    for was in [0.4, 0.5, 40.0] {
        let mut spring = Spring::new(0.3 + 0.4 * 0.1, 0.45, 0.4);
        spring.velocity = 0.4;
        let before = spring;
        hold(&mut spring, 0.3, was, 0.0, 1.5, 0.1);
        assert_eq!(spring, before, "{was}");
    }
    // The same on top of a pace of 0.3, where the spring's own cap cuts
    // the step to 0.7 a second.
    for was in [0.7, 0.8] {
        let mut spring = Spring::new(0.3 + 0.7 * 0.1, 0.45, 0.4);
        spring.velocity = 0.7;
        let before = spring;
        hold(&mut spring, 0.3, was, 0.3, 1.5, 0.1);
        assert_eq!(spring, before, "{was}");
    }
    // Under a most of nothing, nothing moves to be held.
    let mut spring = Spring::new(0.3, 0.45, 0.0);
    let before = spring;
    hold(&mut spring, 0.3, 0.0, 0.0, 1.5, 0.1);
    assert_eq!(spring, before);
}

#[test]
fn no_cap_no_time_no_pace_and_a_time_without_end_touch_nothing() {
    let taken = |pace: f64, pickup: f64, dt: f64| {
        let mut spring = Spring::new(0.9, 0.45, f64::INFINITY);
        spring.velocity = 6.0;
        let before = spring;
        hold(&mut spring, 0.3, 0.0, pace, pickup, dt);
        (spring, before)
    };
    // The same step under a cap is cut, so the cases below say something.
    let (cut, before) = taken(0.0, 1.5, 0.1);
    assert_ne!(cut, before);
    for pickup in [0.0, -1.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let (spring, before) = taken(0.0, pickup, 0.1);
        assert_eq!(spring, before, "pickup {pickup}");
    }
    for dt in [0.0, -0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let (spring, before) = taken(0.0, 1.5, dt);
        assert_eq!(spring, before, "dt {dt}");
    }
    // Beside a pace that is no finite number the spring took no step.
    for pace in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let (spring, before) = taken(pace, 1.5, 0.1);
        assert_eq!(spring, before, "pace {pace}");
    }
    // Over a time longer than a float can square, anything is within reach.
    let (spring, before) = taken(0.0, 1.5, 1e200);
    assert_eq!(spring, before);
    // A speed that is no number counts as none had, and a speed cap that
    // is no number as none: the even start from rest either way.
    for (was, cap) in [(f64::NAN, f64::INFINITY), (0.0, f64::NAN)] {
        let mut spring = Spring::new(0.9, 0.45, cap);
        spring.velocity = 6.0;
        hold(&mut spring, 0.3, was, 0.0, 1.5, 0.1);
        assert!((spring.value - (0.3 + 0.0075)).abs() < 1e-15, "{was} {cap}");
        assert!((spring.velocity - 0.15).abs() < 1e-15, "{was} {cap}");
    }
}

#[test]
fn a_step_is_held_back_and_never_pushed_on_or_turned_round() {
    let mut state = 23u64;
    let (mut cut, mut left, mut slowed) = (0, 0, 0);
    let (mut evenly, mut stood, mut shown) = (0, 0, 0);
    for _ in 0..20_000 {
        let from = next(&mut state);
        let pace = if next(&mut state) < 0.3 {
            0.0
        } else {
            2.0 * next(&mut state) - 1.0
        };
        let was = pace + 3.0 * next(&mut state) - 1.5;
        // What the spring's own step gained on its goal.
        let step = (2.0 * next(&mut state) - 1.0) * 0.2 * next(&mut state);
        let pickup = 0.05 + 4.0 * next(&mut state);
        let cap = if next(&mut state) < 0.2 {
            f64::INFINITY
        } else {
            0.05 + 1.5 * next(&mut state)
        };
        // Frames as clocks give them, a stall now and then, and a step
        // almost too short to be one.
        let dt = match next(&mut state) {
            x if x < 0.05 => 1e-9,
            x if x < 0.15 => 0.2 + next(&mut state),
            _ => 0.004 + 0.06 * next(&mut state),
        };
        let mut spring = Spring::new(from + pace * dt + step, 0.45, cap);
        // The way it gained: which the spring's step is read to have
        // gone, also where rounding made nothing of the gain.
        let way = (spring.value - from - pace * dt).signum();
        // How fast the spring's own step ended on top of the pace, that
        // way: on its way back, now and then.
        let own = 4.0 * next(&mut state) - 1.0;
        spring.velocity = pace + own * way;
        let before = spring;
        hold(&mut spring, from, was, pace, pickup, dt);
        assert!(spring.value.is_finite() && spring.velocity.is_finite());
        // The speed it had a way, as its frame counts that: less than
        // nothing the other way in a frame that stands, nothing then in
        // one that travels.
        let along = |way: f64| {
            let had = (was - pace) * way;
            if pace == 0.0 { had } else { had.max(0.0) }
        };
        if spring.value == before.value {
            // Not cut: the spring's own step, but for a speed that it
            // picked up beyond what it may, the way it ended; and, in a
            // frame that stands, for one beyond what the step's travel
            // shows that way and half a step's start.
            let own = before.velocity - pace;
            let mut may = (along(own.signum()) + pickup * dt).max(0.0);
            if pace == 0.0 {
                // (Where the step ended is known to the last place of
                // that number: the rounding is given.)
                let travel = ((before.value - from) * own.signum()).max(0.0);
                let told = (travel + before.value.abs() * f64::EPSILON) / dt;
                let by_travel = told + pickup * dt / 2.0;
                shown += usize::from(by_travel < may && own.abs() > by_travel);
                may = may.min(by_travel);
            }
            if own.abs() > may {
                let now = spring.velocity - pace;
                assert!(now * own >= 0.0, "turned back: {now} of {own}");
                assert!((now.abs() - may).abs() <= 1e-12, "{now} of {own}");
                slowed += 1;
            } else {
                assert_eq!(spring, before);
            }
            left += 1;
            continue;
        }
        cut += 1;
        // Between where the goal's own travel put it and where the spring
        // did.
        let gone = spring.value - from - pace * dt;
        let gain = before.value - from - pace * dt;
        assert!(gone * way >= -1e-15, "turned round: {gone} of {gain}");
        assert!(gone.abs() <= gain.abs(), "pushed on: {gone} of {gain}");
        // On top of the pace it travels the way the step went, or not
        // at all: no faster than it may, than the cap allows faster than
        // it did, and than the spring's own step ended and what the cut
        // leaves it behind that, times the spring's rate. The lesser of
        // those two it is, to the bit.
        let had = along(way);
        let most = spring.bound(pace) - pace * way;
        let speed = (spring.velocity - pace) * way;
        let even = (had + pickup * dt).max(0.0).min(most);
        let behind = gain.abs() - gone.abs();
        let kept = own.max(0.0) + 2.0 * std::f64::consts::LN_2 / 0.45 * behind;
        assert!(speed >= 0.0 && speed <= most + 1e-12, "{speed} of {most}");
        assert!(
            (speed - even.min(kept)).abs() <= 1e-12,
            "{speed} for {even} and {kept}"
        );
        evenly += usize::from(even <= kept);
        // And it got as far as its start takes it, no less: after the
        // time it stood to lose a speed the other way, the mean of its
        // two speeds over the rest of the step, when the cap on speed
        // was not met.
        if had + pickup * dt < most {
            let rest = dt - (-had / pickup).clamp(0.0, dt);
            let far = (had.max(0.0) + pickup * rest / 2.0) * rest;
            assert!((gone.abs() - far).abs() <= 1e-12 * (1.0 + far), "{gone}");
            stood += usize::from(had < 0.0);
        }
        // In the picture its speed is within the spring's bound.
        assert!(spring.velocity.abs() <= spring.bound(pace) + 1e-12);
    }
    assert!(cut > 2000 && left > 2000, "{cut} cut, {left} left");
    assert!(slowed > 500, "{slowed} slowed");
    assert!(shown > 200, "{shown} slowed to what their travel shows");
    // Most cut steps end at the even start's speed, some at less; and
    // some started late, for a speed the other way.
    assert!(evenly > 1000 && cut - evenly > 200, "{evenly} of {cut}");
    assert!(stood > 200, "{stood} stood");
}

#[test]
fn in_the_pictures_frame_taking_up_a_pace_is_picking_up() {
    // A spring at rest that is told its goal travels at 0.6. On the goal
    // it only loses ground more slowly, which the hold in the goal's
    // frame leaves alone. In the picture it starts, 3.4 units a second
    // each second hard, and the hold in the picture's frame makes an even
    // start of that.
    let dt = 1.0 / 30.0;
    for way in [1.0, -1.0] {
        let pace = 0.6 * way;
        let mut spring = Spring::new(0.3, 0.45, 0.4);
        spring.follow(0.3 + pace * dt, pace, dt);
        let own = spring;
        let asked = own.velocity * way / dt;
        assert!(asked > 3.3 && asked < 3.5, "{asked}");
        let bound = spring.bound(pace);
        hold_back(&mut spring, 0.3, 0.0, pace, bound, 1.25, dt);
        assert_eq!(spring, own, "{way}");
        hold_back(&mut spring, 0.3, 0.0, 0.0, bound, 2.5, dt);
        let gone = (spring.value - 0.3) * way;
        assert!((gone - 2.5 * dt * dt / 2.0).abs() < 1e-15, "{way}: {gone}");
        assert!((spring.velocity * way - 2.5 * dt).abs() < 1e-15, "{way}");
        assert!(gone < (own.value - 0.3) * way);
        // Under a cap the step does not need, it is the spring's.
        let mut spring = own;
        hold_back(&mut spring, 0.3, 0.0, 0.0, bound, 4.0, dt);
        assert_eq!(spring, own, "{way}");
    }
}

#[test]
fn the_most_in_a_frame_is_what_the_bound_in_the_picture_leaves_there() {
    // A spring that travels at most 1.0 in the picture (0.4 of its own
    // and a pace of 0.6), sent far: its own step is at that bound. From
    // rest in the picture, a second at 2.5 would reach 1.25 a second, so
    // an even start is at the bound after 0.4 s and travels at it for the
    // rest: 0.2 + 0.6 on. In the frame of its goal the most is the 0.4
    // that is its own on top of the pace: an even start on the goal is at
    // that after 0.16 s, 0.032 on, and gains 0.4 a second for the rest.
    for way in [1.0, -1.0] {
        let pace = 0.6 * way;
        let mut spring = Spring::new(0.3, 0.45, 0.4);
        spring.follow(0.3 + 50.0 * way, pace, 1.0);
        let own = spring;
        assert!((own.value - (0.3 + way)).abs() < 1e-12 && own.velocity == way);
        let bound = spring.bound(pace);
        assert_eq!(bound, 1.0);
        hold_back(&mut spring, 0.3, 0.0, 0.0, bound, 2.5, 1.0);
        assert!(((spring.value - 0.3) * way - 0.8).abs() < 1e-12, "{way}");
        assert_eq!(spring.velocity, way);
        let mut spring = own;
        hold_back(&mut spring, 0.3, 0.0, pace, bound, 2.5, 1.0);
        assert!(((spring.value - 0.3 - pace) * way - (0.032 + 0.4 * 0.84)).abs() < 1e-12);
        assert!((spring.velocity - way).abs() < 1e-12);
    }
}

#[test]
fn no_step_of_a_spring_picks_up_more_than_it_may_on_top_of_its_pace() {
    // Springs anywhere, at any speed their bound allows, sent anywhere
    // beside any pace, over frames as clocks give them and a stall now
    // and then. Whatever comes of the step (cut, turned round, or the
    // spring's own): on top of the pace, and the way the axis goes as the
    // step ends, it travels no faster than it did that way and what it
    // may pick up in the step's time. Nothing in the hold makes that so
    // for a step it leaves alone: a spring that pulls an axis on pulls
    // hardest as the step begins.
    let mut state = 29u64;
    let (mut held, mut alone, mut quicker) = (0, 0, 0);
    for case in 0..20_000 {
        let pace = if next(&mut state) < 0.3 {
            0.0
        } else {
            2.0 * next(&mut state) - 1.0
        };
        let cap = if next(&mut state) < 0.2 {
            f64::INFINITY
        } else {
            0.05 + 1.5 * next(&mut state)
        };
        let pickup = 0.1 + 3.0 * next(&mut state);
        let mut spring = Spring::new(next(&mut state), 0.45, cap);
        spring.velocity = pace + (2.0 * next(&mut state) - 1.0) * cap.min(2.0);
        let goal = spring.value + 3.0 * next(&mut state) - 1.5;
        let dt = match next(&mut state) {
            x if x < 0.1 => 0.2 + next(&mut state),
            _ => 0.004 + 0.06 * next(&mut state),
        };
        let (from, was) = (spring.value, spring.velocity);
        spring.follow(goal, pace, dt);
        let own = spring;
        hold(&mut spring, from, was, pace, pickup, dt);
        if spring == own {
            alone += 1;
        } else {
            held += 1;
        }
        let over = spring.velocity - pace;
        // (In a frame that stands, a speed the other way is less than
        // nothing; in one that travels, nothing.)
        let had = (was - pace) * over.signum();
        let had = if pace == 0.0 { had } else { had.max(0.0) };
        assert!(
            over.abs() <= (had + pickup * dt).max(0.0) + 1e-12,
            "case {case}: {over} from {had} under {pickup} over {dt}"
        );
        // And it is no further along than the spring alone, nor faster
        // the way the spring ended than a spring that far behind may be.
        let way = (own.value - from - pace * dt).signum();
        let behind = (own.value - spring.value) * way;
        assert!(behind >= 0.0, "case {case}");
        let faster = (spring.velocity - own.velocity) * (own.velocity - pace).signum();
        assert!(
            faster <= spring.rate() * behind + 1e-12,
            "case {case}: {faster}"
        );
        quicker += usize::from(faster > 1e-9);
    }
    assert!(held > 3000 && alone > 3000, "{held} held, {alone} alone");
    assert!(quicker > 300, "{quicker} quicker");
}
