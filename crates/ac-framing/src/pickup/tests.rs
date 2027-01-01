//! Tests for the cap on what an axis picks up: the even start and where
//! the speed cap ends it, at any frame rate; what is left alone (a step
//! within reach, slowing down, a cap, a time or a pace that is none); the
//! frame of a goal that travels, in which taking up its pace is slowing
//! down, and the picture's, in which it is picking up; a step within
//! which the axis turns round; that a step is only ever held back; and
//! that no step of a real spring picks up more than it may.

use super::*;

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
    // The speed it had the other way counts for nothing: the step starts
    // from rest, as slowing down is free.
    for was in [-0.1, -3.0] {
        let spring = held(0.3, was, 0.5, 1.5, f64::INFINITY, 0.1);
        assert!((spring.value - (0.3 + 0.0075)).abs() < 1e-15, "{was}");
        assert!((spring.velocity - 0.15).abs() < 1e-15, "{was}");
    }
    // Mirrored.
    let spring = held(0.3, -0.1, -0.5, 1.5, f64::INFINITY, 0.1);
    assert!((spring.value - (0.3 - 0.01 - 0.0075)).abs() < 1e-15);
    assert!((spring.velocity + 0.25).abs() < 1e-15);
}

#[test]
fn a_step_within_reach_is_the_springs_own_to_the_last_bit() {
    // From 0.1 a second, a tenth of a second at 1.5 reaches 0.0175, and
    // 0.25 a second.
    let reach = 0.1 * 0.1 + 1.5 * 0.01 / 2.0;
    for step in [0.0, 1e-9, 0.01, reach - 1e-12] {
        for sign in [1.0, -1.0] {
            // With any speed that it may have picked up by then, or
            // slowed to: the other way, what an even start from rest
            // comes to (0.15).
            for own in [0.25, 0.2, 0.1, 0.0, -0.1, -0.15] {
                let mut spring = Spring::new(0.3 + sign * step, 0.45, 0.4);
                spring.velocity = sign * own;
                let before = spring;
                hold(&mut spring, 0.3, sign * 0.1, 0.0, 1.5, 0.1);
                assert_eq!(spring, before, "{step} {sign} {own}");
            }
            // One that ended faster is left where the spring put it, and
            // slowed to that.
            for (own, left) in [(7.0, 0.25), (0.26, 0.25), (-7.0, -0.15)] {
                let mut spring = Spring::new(0.3 + sign * step, 0.45, 0.4);
                spring.velocity = sign * own;
                hold(&mut spring, 0.3, sign * 0.1, 0.0, 1.5, 0.1);
                assert_eq!(spring.value, 0.3 + sign * step, "{step} {sign}");
                assert!(
                    (spring.velocity - sign * left).abs() < 1e-15,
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
fn a_step_that_is_cut_ends_no_faster_than_the_springs_own_did() {
    // From rest, a tenth of a second at 1.5 reaches 0.0075 and 0.15 a
    // second. A spring whose own step went further but ended slower than
    // that (its pull fell under the cap on the way, or it had all but
    // arrived) keeps the speed it ended with; one that ended faster gets
    // the even start's; one that ended on its way back, or with a speed
    // that is no number, stands.
    for (own, left) in [
        (0.1, 0.1),
        (0.15, 0.15),
        (0.2, 0.15),
        (1e9, 0.15),
        (0.0, 0.0),
        (-0.3, 0.0),
        (f64::NAN, 0.0),
    ] {
        for sign in [1.0, -1.0] {
            let mut spring = Spring::new(0.3 + sign * 0.05, 0.45, f64::INFINITY);
            spring.velocity = sign * own;
            hold(&mut spring, 0.3, 0.0, 0.0, 1.5, 0.1);
            assert!((spring.value - (0.3 + sign * 0.0075)).abs() < 1e-15);
            assert!(
                (spring.velocity - sign * left).abs() < 1e-15,
                "{own} {sign}: {}",
                spring.velocity
            );
        }
    }
}

#[test]
fn slowing_down_is_never_held_back() {
    // Whatever speed the axis had on its goal, a step that gains less on
    // it than that speed would have is left alone, under the smallest cap
    // there is.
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
        // Slower on its goal than it was, the way it went.
        spring.velocity = pace + (was - pace) * next(&mut state);
        let before = spring;
        hold(&mut spring, 0.5, was, pace, 1e-9, dt);
        assert_eq!(spring, before, "{was} {pace} {dt} {step}");
    }
}

#[test]
fn an_axis_that_turns_round_within_a_step_ends_it_no_faster_than_an_even_start() {
    // An axis that loses ground on a goal a unit ahead of it. The spring
    // pulls it about within the one step, and would have it gaining by
    // nearly what it was losing as the step ends: more than it may pick
    // up in a step. (How fast it was losing ground, and what comes of the
    // step: cut, since it gained ground on the whole; and slowed to the
    // speed an even start from rest has come to, since the spring ended
    // faster. With neither the step is the spring's own.)
    let dt = 1.0 / 30.0;
    let even = 1.25 * dt;
    for (losing, cut, slowed) in [(0.1, true, true), (0.17, false, true), (0.32, false, false)] {
        for pace in [0.0, 0.3, -0.7] {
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
    let mut spring = Spring::new(0.2, 0.45, f64::INFINITY);
    spring.velocity = -0.32;
    spring.follow(1.2, 0.0, dt);
    let own = spring;
    hold(&mut spring, 0.2, -0.32, 0.0, 0.3, dt);
    assert_eq!(spring.value, own.value);
    assert!((spring.velocity - 0.3 * dt).abs() < 1e-15);
    let mut spring = own;
    hold(&mut spring, 0.2, -0.32, 0.0, f64::INFINITY, dt);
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
        if spring.value == before.value {
            // Not cut: the spring's own step, but for a speed that it
            // picked up beyond what it may, the way it ended.
            let (had, own) = (was - pace, before.velocity - pace);
            let may = (had * own.signum()).max(0.0) + pickup * dt;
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
        // On top of the pace it travels the way the step went: no faster
        // than it may, no more than the cap allows faster than it did,
        // and no faster than the spring's own step ended.
        let had = ((was - pace) * way).max(0.0);
        let most = spring.bound(pace) - pace * way;
        let speed = (spring.velocity - pace) * way;
        let even = (had + pickup * dt).min(most);
        assert!(speed >= 0.0 && speed <= most + 1e-12, "{speed} of {most}");
        assert!(speed <= even + 1e-12, "{speed} from {had}");
        assert!(
            speed <= own.max(0.0) + 1e-12,
            "{speed} of the spring's {own}"
        );
        // The even start's own speed, where the spring ended faster.
        if own >= even {
            assert!((speed - even).abs() <= 1e-12, "{speed} for {even}");
        }
        // And it got as far as the even start takes it, no less: the mean
        // of its two speeds over the step, when the cap on speed was not
        // met.
        if had + pickup * dt < most {
            let far = (had + pickup * dt / 2.0) * dt;
            assert!((gone.abs() - far).abs() <= 1e-12 * (1.0 + far), "{gone}");
        }
        // In the picture its speed is within the spring's bound.
        assert!(spring.velocity.abs() <= spring.bound(pace) + 1e-12);
    }
    assert!(cut > 2000 && left > 2000, "{cut} cut, {left} left");
    assert!(slowed > 500, "{slowed} slowed");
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
    let (mut held, mut alone) = (0, 0);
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
        let had = ((was - pace) * over.signum()).max(0.0);
        assert!(
            over.abs() <= had + pickup * dt + 1e-12,
            "case {case}: {over} from {had} under {pickup} over {dt}"
        );
        // And it is no further along than the spring alone, nor faster
        // the way the spring ended.
        let way = (own.value - from - pace * dt).signum();
        assert!((spring.value - own.value) * way <= 0.0, "case {case}");
        let faster = (spring.velocity - own.velocity) * (own.velocity - pace).signum();
        assert!(faster <= 1e-12, "case {case}: {faster}");
    }
    assert!(held > 3000 && alone > 3000, "{held} held, {alone} alone");
}
