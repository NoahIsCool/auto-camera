//! Tests for how a step ends in a frame that stands: no faster than its
//! own travel shows and half of what a step picks up; what that is for
//! (from one step to the next, what is seen of a held spring picks up no
//! more than it may, whatever the spring); and where it is not asked (a
//! frame that travels) or asks nothing (a step that is cut, and one over
//! which the spring slows all through).

use super::*;

#[test]
fn in_a_frame_that_stands_a_step_ends_no_faster_than_its_travel_shows_and_half_a_start() {
    // A tenth of a second under a cap of 1.5: a step picks up 0.15, and
    // half of that is 0.075. (The speed the axis had; how far the step
    // went; the speed the spring's own step ended with; what is left of
    // that.)
    for (was, step, own, left) in [
        // From rest, a step that went nowhere: half a step's start.
        (0.0, 0.0, 0.15, 0.075),
        (0.0, 0.0, 7.0, 0.075),
        (0.0, 0.0, 0.075, 0.075),
        (0.0, 0.0, 0.05, 0.05),
        // One that went a third as far as a start does shows 0.025.
        (0.0, 0.0025, 0.15, 0.1),
        // A whole start (0.0075) shows 0.075, and ends at its 0.15.
        (0.0, 0.0075, 0.15, 0.15),
        // At 0.1 already, a step that shows 0.1 ends at 0.175: not at
        // the 0.25 which the speed it had would let it.
        (0.1, 0.01, 0.25, 0.175),
        (0.1, 0.01, 0.17, 0.17),
        // One that shows all of a start from there (0.175) ends at 0.25.
        (0.1, 0.0175, 0.25, 0.25),
        // It lost ground over the step (0.002, going at 0.05) and ends
        // it coming on: its travel shows nothing that way, and the speed
        // it had would let it 0.1.
        (-0.05, -0.002, 0.1, 0.075),
        (-0.1, -0.002, 0.1, 0.05),
        // Slowing down all through, it ends slower than it shows.
        (0.5, 0.04, 0.3, 0.3),
    ] {
        for sign in [1.0, -1.0] {
            let mut spring = Spring::new(0.3 + sign * step, 0.45, f64::INFINITY);
            spring.velocity = sign * own;
            hold(&mut spring, 0.3, sign * was, 0.0, 1.5, 0.1);
            let case = format!("{was} {step} {own} {sign}: {}", spring.velocity);
            assert_eq!(spring.value, 0.3 + sign * step, "{case}");
            assert!((spring.velocity - sign * left).abs() < 1e-13, "{case}");
        }
    }
}

#[test]
fn in_a_frame_that_travels_a_step_is_not_held_to_what_its_travel_shows() {
    // The same steps on top of a pace: what the axis gained on such a
    // frame over one step says nothing of the next, whose frame is
    // another (the module docs, "How a step ends"). Only the speed it had
    // there counts.
    for pace in [0.3, -0.3, 1e-9] {
        for (was, step, own) in [
            (0.0, 0.0, 0.15),
            (0.0, 0.0025, 0.15),
            (0.1, 0.01, 0.25),
            (-0.05, -0.002, 0.15),
        ] {
            for sign in [1.0, -1.0] {
                let (from, dt) = (0.3, 0.1);
                let mut spring = Spring::new(from + pace * dt + sign * step, 0.45, f64::INFINITY);
                spring.velocity = pace + sign * own;
                let before = spring;
                hold(&mut spring, from, pace + sign * was, pace, 1.5, dt);
                assert_eq!(spring, before, "{pace} {was} {step} {own} {sign}");
            }
        }
    }
}

#[test]
fn a_step_that_is_cut_ends_within_what_its_travel_shows_of_itself() {
    // Cut to an even start (after standing for a speed the other way,
    // and up to a speed cap, where there is one), a step ends no faster
    // than what it then shows and half a step's start: the even start
    // keeps to that by what it is, so the speed a cut leaves is the even
    // start's own, or the spring's where that is less.
    let mut state = 73u64;
    let (mut met, mut stood, mut capped) = (0, 0, 0);
    for _ in 0..5000 {
        let was = 2.0 * next(&mut state) - 1.0;
        let pickup = 0.05 + 4.0 * next(&mut state);
        let most = if next(&mut state) < 0.5 {
            f64::INFINITY
        } else {
            0.05 + 1.5 * next(&mut state)
        };
        let dt = 0.004 + 0.3 * next(&mut state);
        let spring = held(0.3, was, 50.0, pickup, most, dt);
        if was >= most {
            continue;
        }
        let shown = (spring.value - 0.3) / dt;
        // The even start: at the speed cap, or what is left of the step
        // after the speed the other way is lost.
        let even = (was + pickup * dt).max(0.0).min(most);
        let case = format!("{was} {pickup} {most} {dt}");
        assert!((spring.velocity - even).abs() < 1e-12, "{case}");
        assert!(
            spring.velocity <= shown + pickup * dt / 2.0 + 1e-12,
            "{case}"
        );
        met += usize::from(spring.velocity > shown + pickup * dt / 2.0 - 1e-12);
        stood += usize::from(was < 0.0 && even > 0.0);
        capped += usize::from(even == most);
    }
    // Exactly met by a start from a speed the step's way, under no speed
    // cap; less after standing, and at a speed cap.
    assert!(
        met > 800 && stood > 500 && capped > 200,
        "{met} {stood} {capped}"
    );
}

#[test]
fn a_spring_that_slows_all_through_a_step_is_left_alone_under_any_cap() {
    // Real steps of real springs toward a goal that stands. Whenever the
    // spring went one way and its speed fell all through the step (its
    // pull was against it at both ends, and a critically damped spring's
    // pull changes sides once at most), the hold changes nothing, under
    // the smallest cap there is: slowing down is the spring's own.
    let mut state = 59u64;
    let mut slowed = 0;
    for _ in 0..6000 {
        let half_life = [0.05, 0.2, 0.45, 2.0][(4.0 * next(&mut state)) as usize];
        let dt = 0.004 + 0.1 * next(&mut state);
        let mut spring = Spring::new(next(&mut state), half_life, f64::INFINITY);
        spring.velocity = 2.0 * next(&mut state) - 1.0;
        let goal = spring.value + (2.0 * next(&mut state) - 1.0) * 0.3;
        let y = spring.rate();
        let pull = |s: &Spring| -(2.0 * y * s.velocity + y * y * (s.value - goal));
        let (from, was, first) = (spring.value, spring.velocity, pull(&spring));
        spring.step(goal, dt);
        let one_way = was * spring.velocity > 0.0;
        if !(one_way && first * was < 0.0 && pull(&spring) * was < 0.0) {
            continue;
        }
        slowed += 1;
        let before = spring;
        hold(&mut spring, from, was, 0.0, 1e-9, dt);
        assert_eq!(spring, before, "{half_life} {dt} {was}");
    }
    assert!(slowed > 1500, "{slowed}");
}

#[test]
fn from_one_step_to_the_next_what_is_seen_of_a_held_spring_picks_up_no_more_than_it_may() {
    // What is seen of a spring is where it is after each step. The speed
    // its travel shows over a step exceeds the speed over the step
    // before, the way it goes (a step the other way counts for nothing),
    // by no more than it may pick up between the middles of the two
    // steps: half of each, at the cap. To the last digits, with any
    // spring (one that snaps, stiff ones, the pan's, a slow one), with
    // and without a cap on its speed, over steps as clocks give them and
    // ones that stall, after a goal that leaps about and wanders.
    // (The spring's half-life, and how often at least it was held at its
    // cap here: a slow spring seldom pulls harder than it may pick up.)
    let mut state = 61u64;
    for (half_life, least) in [
        (0.0, 5000),
        (0.001, 5000),
        (0.05, 4000),
        (0.45, 2000),
        (2.0, 10),
    ] {
        let mut met = 0;
        for cap in [f64::INFINITY, 0.4] {
            for pickup in [0.3, 1.25, 6.0] {
                let mut spring = Spring::new(0.5, half_life, cap);
                let (mut goal, mut drift) = (0.5, 0.0);
                let (mut last, mut left) = (0.0f64, 0.0f64);
                for step in 0..4000 {
                    let dt = match next(&mut state) {
                        x if x < 0.03 => 0.2 + 0.5 * next(&mut state),
                        _ => 0.004 + 0.06 * next(&mut state),
                    };
                    if next(&mut state) < 0.04 {
                        goal = next(&mut state);
                    }
                    if next(&mut state) < 0.04 {
                        drift = 1.6 * next(&mut state) - 0.8;
                    }
                    goal = (goal + drift * dt).clamp(0.0, 1.0);
                    let (from, was) = (spring.value, spring.velocity);
                    spring.step(goal, dt);
                    hold(&mut spring, from, was, 0.0, pickup, dt);
                    let speed = (spring.value - from) / dt;
                    let grew = speed.abs() - (last * speed.signum()).max(0.0);
                    let half = pickup * dt / 2.0;
                    let may = left + half;
                    assert!(
                        grew <= may * (1.0 + 1e-9) + 1e-12,
                        "{half_life} {cap} {pickup} at {step}: {grew} of {may}"
                    );
                    met += usize::from(grew > may * (1.0 - 1e-6));
                    (last, left) = (speed, half);
                }
            }
        }
        assert!(met > least, "{half_life}: {met}");
    }
}
