//! Tests of the hold as a whole: a spring that snaps is started evenly,
//! at any steps, and arrives; a spring eased on its way to a goal is
//! never further along than the same spring left alone; the mirror image
//! of a step is held to the mirror image; the rule for how a step ends,
//! asked for alone; where an even start meets the speed cap, to the bit;
//! and that no numbers, however absurd, leave a spring one that is none.

use super::*;

#[test]
fn a_spring_that_snaps_starts_evenly_at_any_steps_and_arrives() {
    // A spring with no half-life is on its goal after any step, at rest:
    // its own step says nothing of a speed. Held at 1.5 on its way to a
    // goal half a unit off, it is `1.5 t² / 2` on after `t`, whatever the
    // steps, keeps to no speed cap on the way (it has none of its own),
    // and is on the goal, at rest, from the step on which an even start
    // gets there: after 0.8165 s.
    let takes = (2.0 * 0.5 / 1.5f64).sqrt();
    for half_life in [0.0, -1.0] {
        for hz in [30.0, 60.0, 24.0, 0.0] {
            let mut spring = Spring::new(0.3, half_life, 0.4);
            let (mut t, mut arrived) = (0.0, None);
            for dt in steps(1.5, hz) {
                let (from, was) = (spring.value, spring.velocity);
                spring.step(0.8, dt);
                hold(&mut spring, from, was, 0.0, 1.5, dt);
                t += dt;
                let case = format!("{half_life} at {hz}, {t}: {spring:?}");
                if t < takes {
                    assert!(
                        (spring.value - 0.3 - 1.5 * t * t / 2.0).abs() < 1e-12,
                        "{case}"
                    );
                    assert!((spring.velocity - 1.5 * t).abs() < 1e-12, "{case}");
                } else {
                    assert_eq!((spring.value, spring.velocity), (0.8, 0.0), "{case}");
                    arrived.get_or_insert(t);
                }
            }
            assert!(arrived.is_some_and(|at| at < takes + 0.07), "{arrived:?}");
        }
    }
    // A spring that all but snaps is never ahead of that start, and on
    // the goal within a few frames of it: its last steps are its own,
    // slower ones.
    for hz in [30.0, 60.0, 0.0] {
        let mut spring = Spring::new(0.3, 0.001, f64::INFINITY);
        let mut t = 0.0;
        for dt in steps(1.5, hz) {
            let (from, was) = (spring.value, spring.velocity);
            spring.step(0.8, dt);
            hold(&mut spring, from, was, 0.0, 1.5, dt);
            t += dt;
            let even = (0.3 + 1.5 * t * t / 2.0).min(0.8);
            assert!(spring.value <= even + 1e-12, "{hz} {t}: {spring:?}");
            if t > takes + 0.1 {
                assert!((spring.value - 0.8).abs() < 1e-6, "{hz} {t}: {spring:?}");
            }
        }
    }
}

#[test]
fn a_spring_eased_on_its_way_to_a_goal_is_never_further_along_than_one_left_alone() {
    // Two springs that are one as they set out for a goal, at rest or on
    // their way to it already (no faster than that they would run past
    // it). One is held, under any cap; at every step, even or not, it is
    // as far along as the other or less, and never past the goal.
    let mut state = 67u64;
    let (mut behind, mut moving) = (0, 0);
    for _ in 0..800 {
        let half_life = [0.05, 0.2, 0.45, 2.0][(4.0 * next(&mut state)) as usize];
        let pickup = 0.1 + 5.0 * next(&mut state);
        let away = 0.05 + next(&mut state);
        let way = if next(&mut state) < 0.5 { 1.0 } else { -1.0 };
        let mut free = Spring::new(0.3, half_life, f64::INFINITY);
        if next(&mut state) < 0.4 {
            free.velocity = way * free.rate() * away * next(&mut state);
            moving += 1;
        }
        let mut eased = free;
        let goal = 0.3 + way * away;
        let mut most = 0.0f64;
        for step in 0..150 {
            let dt = match next(&mut state) {
                x if x < 0.03 => 0.2 + 0.5 * next(&mut state),
                _ => 0.004 + 0.06 * next(&mut state),
            };
            let (from, was) = (eased.value, eased.velocity);
            free.step(goal, dt);
            eased.step(goal, dt);
            hold(&mut eased, from, was, 0.0, pickup, dt);
            let lag = (free.value - eased.value) * way;
            let case = format!("{half_life} {pickup} {away} at {step}: {lag}");
            assert!(lag >= -1e-12, "{case}");
            assert!((goal - eased.value) * way >= -1e-12, "{case}");
            most = most.max(lag);
        }
        behind += usize::from(most > 1e-3);
    }
    // Most were held back for real, and many set out at speed.
    assert!(behind > 300 && moving > 200, "{behind} {moving}");
}

#[test]
fn the_mirror_image_of_a_step_is_held_to_the_mirror_image_to_the_last_bit() {
    // Nothing in the hold knows one way from the other: all of it is
    // counted the way the step goes. Every number of a step negated (the
    // places, the speeds and the pace), the spring it leaves is the
    // negative, bit for bit.
    let mut state = 79u64;
    let (mut cut, mut slowed) = (0, 0);
    for _ in 0..20_000 {
        let from = next(&mut state) - 0.5;
        let pace = if next(&mut state) < 0.3 {
            0.0
        } else {
            2.0 * next(&mut state) - 1.0
        };
        let was = pace + 3.0 * next(&mut state) - 1.5;
        let step = (2.0 * next(&mut state) - 1.0) * 0.2 * next(&mut state);
        let pickup = 0.05 + 4.0 * next(&mut state);
        let cap = if next(&mut state) < 0.2 {
            f64::INFINITY
        } else {
            0.05 + 1.5 * next(&mut state)
        };
        let dt = 0.004 + 0.3 * next(&mut state) * next(&mut state);
        let half_life = if next(&mut state) < 0.1 { 0.0 } else { 0.45 };
        let mut here = Spring::new(from + pace * dt + step, half_life, cap);
        here.velocity = pace + 4.0 * next(&mut state) - 2.0;
        let mut there = here;
        (there.value, there.velocity) = (-here.value, -here.velocity);
        let before = here;
        hold(&mut here, from, was, pace, pickup, dt);
        hold(&mut there, -from, -was, -pace, pickup, dt);
        assert_eq!((there.value, there.velocity), (-here.value, -here.velocity));
        cut += usize::from(here.value != before.value);
        slowed += usize::from(here.value == before.value && here != before);
    }
    assert!(cut > 3000 && slowed > 1000, "{cut} {slowed}");
}

#[test]
fn the_rule_for_how_a_step_ends_changes_no_value_and_is_done_in_one() {
    // Asked for alone (as an axis does after its second hold): the place
    // is the spring's, the speed is only ever less, the way it went, and
    // asking again changes nothing.
    let mut state = 71u64;
    let mut slowed = 0;
    for _ in 0..5000 {
        let from = next(&mut state);
        let pace = if next(&mut state) < 0.3 {
            0.0
        } else {
            2.0 * next(&mut state) - 1.0
        };
        let was = pace + 3.0 * next(&mut state) - 1.5;
        let pickup = 0.05 + 4.0 * next(&mut state);
        let dt = 0.004 + 0.1 * next(&mut state);
        let gain = (2.0 * next(&mut state) - 1.0) * 0.1;
        let mut spring = Spring::new(from + pace * dt + gain, 0.45, 0.4);
        spring.velocity = pace + 4.0 * next(&mut state) - 2.0;
        let before = spring;
        no_faster(&mut spring, from, was, pace, pickup, dt);
        assert_eq!(spring.value, before.value);
        let (now, own) = (spring.velocity - pace, before.velocity - pace);
        assert!(now * own >= 0.0, "turned: {now} of {own}");
        assert!(now.abs() <= own.abs() + 1e-15, "faster: {now} of {own}");
        let once = spring;
        no_faster(&mut spring, from, was, pace, pickup, dt);
        assert_eq!(spring, once);
        slowed += usize::from(spring != before);
    }
    assert!(slowed > 1500 && slowed < 4500, "{slowed}");
    // Under no cap, over no time or one without end, and beside a pace
    // that is none, it asks nothing.
    for (pickup, pace, dt) in [
        (0.0, 0.0, 0.1),
        (-1.5, 0.0, 0.1),
        (f64::NAN, 0.0, 0.1),
        (f64::INFINITY, 0.0, 0.1),
        (1.5, f64::NAN, 0.1),
        (1.5, f64::INFINITY, 0.1),
        (1.5, 0.0, 0.0),
        (1.5, 0.0, -0.1),
        (1.5, 0.0, f64::NAN),
        (1.5, 0.0, f64::INFINITY),
    ] {
        let mut spring = Spring::new(0.9, 0.45, 0.4);
        spring.velocity = 7.0;
        let before = spring;
        no_faster(&mut spring, 0.3, 0.0, pace, pickup, dt);
        assert_eq!(spring, before, "{pickup} {pace} {dt}");
    }
}

#[test]
fn where_an_even_start_meets_the_speed_cap_rounding_does_not_put_it_past() {
    // Steps that end just as an even start reaches the cap on speed: as
    // floats add it up, the start is a bit past the cap there.
    for (was, pickup, most, dt) in [
        (0.0, 0.6, 0.7, 0.7 / 0.6),
        (0.1, 1.5, 0.3, 0.13333333333333333),
    ] {
        assert!(was + pickup * dt > most, "{was} {pickup} {most}");
        for sign in [1.0, -1.0] {
            let spring = held(0.3, sign * was, sign * 5.0, pickup, most, dt);
            assert_eq!(spring.velocity, sign * most, "{was} {pickup} {most}");
        }
    }
}

#[test]
fn whatever_it_is_handed_a_hold_leaves_a_finite_spring_finite() {
    /// What a speed, a pace, a cap or a time may be handed as: ordinary
    /// numbers, the ends of what a float holds, and none.
    const ANY: [f64; 14] = [
        0.0,
        -0.0,
        5e-324,
        1e-12,
        1.0 / 30.0,
        1.0,
        -1.0,
        5.0,
        1e150,
        f64::MAX,
        -f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ];
    let mut held = 0u64;
    for value in [0.3, 0.3 + 1e-9, -1.0, f64::MAX, -f64::MAX] {
        for velocity in [0.0, 1.0, -1e3, f64::MAX, -f64::MAX] {
            for was in [0.0, 1.0, f64::MAX, -f64::MAX] {
                for half_life in [0.45, 0.0, f64::NAN] {
                    for bound in [0.4, f64::INFINITY, f64::NAN] {
                        for pace in ANY {
                            for pickup in ANY {
                                for dt in ANY {
                                    let mut spring = Spring::new(value, half_life, 0.4);
                                    spring.velocity = velocity;
                                    let before = spring;
                                    hold_back(&mut spring, 0.3, was, pace, bound, pickup, dt);
                                    no_faster(&mut spring, 0.3, was, pace, pickup, dt);
                                    assert!(
                                        spring.value.is_finite() && spring.velocity.is_finite(),
                                        "{before:?} {was} {bound} {pace} {pickup} {dt}: {spring:?}"
                                    );
                                    held += u64::from(spring.value != before.value);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // Among them are steps that were cut.
    assert!(held > 10_000, "{held}");
}
