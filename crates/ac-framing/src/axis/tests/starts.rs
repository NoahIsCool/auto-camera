//! Tests for how hard an axis starts: a far goal is gone to evenly, then
//! at the speed cap, and never passed; a near one as the spring goes; a
//! walker is gone after as before there was a cap, and a goal that leaps
//! under a camera that walks by what the pace allows; slowing down and the
//! walls are as they were. See "How hard it starts" in the axis's module
//! docs; the rule itself is tested with the `pickup` module, and that an
//! axis is one camera both ways, within its caps whatever it is shown, in
//! `starts/ways.rs`.

use super::*;

mod ways;

/// Thirty frames a second.
const DT: f64 = 1.0 / 30.0;

/// The width of the crop whose centre these axes are: the unit of the
/// framer's caps.
const W: f64 = 0.2;

/// A room the whole picture wide, with walls that stand.
fn open() -> Room {
    Room {
        lo: 0.0,
        hi: 1.0,
        closing: 0.0,
    }
}

/// The framer's pan caps for a crop `W` wide, picking up `pickup` crop
/// widths a second each second.
fn pan(pickup: f64) -> Caps {
    Caps {
        speed: 0.4 * W,
        pickup: pickup * W,
        with_pace: with_a_pace(pickup) * W,
    }
}

/// The framer's carry for a crop `W` wide.
fn carry() -> Carry {
    Carry {
        most: W,
        leap: LEAP * W,
        slew: PACE_SLEW * W,
        brake: WALL_BRAKE * W,
    }
}

/// What two axes are compared by.
fn whole(axis: &Axis) -> (f64, f64, f64, bool, f64) {
    (
        axis.spring.value,
        axis.spring.velocity,
        axis.goal,
        axis.moving,
        axis.carried,
    )
}

#[test]
fn a_far_goal_is_gone_to_evenly_then_at_the_speed_cap_and_never_passed() {
    // One and a half crop widths to go. A spring alone travels at its
    // speed cap from the second frame on; this axis picks up 1.25 crop
    // widths a second each second and is there after 0.32 s.
    let (from, to) = (0.2, 0.5);
    let caps = pan(1.25);
    let (cap, pickup) = (caps.speed, caps.pickup);
    let met = cap / pickup;
    assert!((met - 0.32).abs() < 1e-12);
    let mut axis = Axis::new(from, 0.45, cap, &open());
    let mut plain = axis;
    let (mut last, mut before) = (0.0, from);
    for frame in 1..=300 {
        let t = f64::from(frame) * DT;
        axis.step(Some(to), 0.08 * W, caps, None, DT, &open());
        plain.step(Some(to), 0.08 * W, only(cap), None, DT, &open());
        let (value, speed) = (axis.spring.value, axis.spring.velocity);
        if t <= met {
            // The even start, to the frame.
            assert!(
                (value - (from + pickup * t * t / 2.0)).abs() < 1e-12,
                "{frame}"
            );
            assert!((speed - pickup * t).abs() < 1e-12, "{frame}");
        } else if t < 2.0 {
            // At the cap, as far as the start and the cap take it: 0.064
            // crop widths short of a camera at the cap from the first.
            let far = cap * met / 2.0 + cap * (t - met);
            assert!((value - (from + far)).abs() < 1e-12, "{frame}: {value}");
            assert!((cap * t - far - 0.064 * W).abs() < 1e-12);
            assert_eq!(speed, cap, "{frame}");
        }
        // Never faster than the cap, never picking up more than it may,
        // never ahead of the spring alone and never past the goal.
        assert!(value - before <= cap * DT + 1e-15, "{frame}");
        assert!(speed <= cap && speed >= 0.0, "{frame}: {speed}");
        assert!(speed - last <= pickup * DT + 1e-12, "{frame}: {speed}");
        assert!(value <= plain.spring.value, "{frame}");
        assert!(value <= to, "{frame}: {value}");
        (last, before) = (speed, value);
        if frame == 2 {
            // The fault this cures: the spring alone is at its cap here,
            // and the eased axis at a fifth of it.
            assert_eq!(plain.spring.velocity, cap);
            assert!((speed - cap * 2.0 * DT / met).abs() < 1e-12);
        }
    }
    // And it arrives, as the spring alone does.
    assert!(!axis.moving && !plain.moving);
    assert!((axis.spring.value - to).abs() < 1e-6);
    assert!((plain.spring.value - to).abs() < 1e-6);
}

#[test]
fn a_near_goal_is_gone_to_as_the_spring_goes() {
    // From rest the spring picks up `y² e` at most: under a cap of 1.25 a
    // start from no further than 1.25 / y² = 0.132 crop widths is the
    // spring's own at any frame rate, and one from well beyond is held
    // back. (Just beyond, a frame is long enough for the spring's pull to
    // fall under the cap on the average, and the step is within reach.)
    let y = Spring::new(0.0, 0.45, 0.0).rate();
    assert!((1.25 / (y * y) - 0.1317).abs() < 1e-4);
    for hz in [24.0, 30.0, 60.0, 240.0] {
        for (error, same) in [(0.09, true), (0.13, true), (0.16, false), (0.5, false)] {
            let mut axis = Axis::new(0.3, 0.45, 0.4 * W, &open());
            let mut plain = axis;
            let mut differed = false;
            for _ in 0..(6.0 * hz) as usize {
                let target = Some(0.3 + error * W);
                axis.step(target, 0.08 * W, pan(1.25), None, 1.0 / hz, &open());
                plain.step(target, 0.08 * W, only(0.4 * W), None, 1.0 / hz, &open());
                differed |= whole(&axis) != whole(&plain);
            }
            assert_eq!(!differed, same, "{error} at {hz}");
            assert!(!axis.moving, "{error} at {hz}");
            assert!((axis.spring.value - (0.3 + error * W)).abs() < 1e-5 * W);
        }
    }
}

#[test]
fn an_eased_spring_is_never_ahead_of_the_spring_alone_nor_past_its_goal() {
    // With no cap on its speed an axis is a spring and nothing else, and
    // one that is held back stays behind the same spring left alone,
    // whatever the frames are: short, long, or stalled for half a second
    // (see "The rule" in the `pickup` module).
    let mut state = 29u64;
    let mut held = 0;
    for case in 0..300 {
        let from = 0.05 + 0.9 * next(&mut state);
        let to = 0.05 + 0.9 * next(&mut state);
        let way = (to - from).signum();
        let pickup = 0.02 + 0.8 * next(&mut state);
        let caps = Caps {
            speed: f64::INFINITY,
            pickup,
            with_pace: pickup,
        };
        let half_life = 0.1 + 0.8 * next(&mut state);
        let band = 0.002 + 0.02 * next(&mut state);
        let mut axis = Axis::new(from, half_life, caps.speed, &open());
        let mut plain = axis;
        let mut last = 0.0;
        let mut differed = false;
        for _ in 0..1500 {
            let dt = match next(&mut state) {
                x if x < 0.02 => 0.2 + 0.5 * next(&mut state),
                _ => 0.004 + 0.05 * next(&mut state),
            };
            axis.step(Some(to), band, caps, None, dt, &open());
            plain.step(Some(to), band, only(caps.speed), None, dt, &open());
            let (value, speed) = (axis.spring.value, axis.spring.velocity * way);
            assert!((plain.spring.value - value) * way >= -1e-12, "{case}");
            assert!((to - value) * way >= -1e-12, "{case}: past the goal");
            assert!(speed >= -1e-12, "{case}: {speed}");
            assert!(speed - last <= caps.pickup * dt + 1e-12, "{case}");
            last = speed;
            differed |= axis.spring != plain.spring;
        }
        held += usize::from(differed);
        // Inside the band there was nowhere to go; outside it both arrive.
        if (to - from).abs() > band {
            assert!(!axis.moving && !plain.moving, "{case}");
            assert!((axis.spring.value - to).abs() < band / 4.0, "{case}");
            assert!((plain.spring.value - to).abs() < band / 4.0, "{case}");
        } else {
            assert_eq!(axis.spring.value, from, "{case}");
        }
    }
    // Most of these ways were long enough for the cap to act on.
    assert!(held > 200, "{held}");
}

#[test]
fn under_its_speed_cap_an_eased_axis_goes_one_way_no_harder_than_it_may_and_arrives() {
    // The same with a cap on its speed, at the frame times clocks give.
    let mut state = 37u64;
    let mut held = 0;
    for case in 0..300 {
        let from = 0.05 + 0.9 * next(&mut state);
        let to = 0.05 + 0.9 * next(&mut state);
        let way = (to - from).signum();
        let (speed, pickup) = (0.05 + 0.3 * next(&mut state), 0.02 + 0.8 * next(&mut state));
        let caps = Caps {
            speed,
            pickup,
            with_pace: pickup,
        };
        let half_life = 0.1 + 0.8 * next(&mut state);
        let band = 0.002 + 0.02 * next(&mut state);
        let mut axis = Axis::new(from, half_life, caps.speed, &open());
        let mut plain = axis;
        let (mut last, mut before) = (0.0, from);
        let mut differed = false;
        for _ in 0..1500 {
            let dt = 0.004 + 0.05 * next(&mut state);
            axis.step(Some(to), band, caps, None, dt, &open());
            plain.step(Some(to), band, only(caps.speed), None, dt, &open());
            let (value, speed) = (axis.spring.value, axis.spring.velocity * way);
            // It goes one way and not past its goal, no further in a step
            // than its speed cap lets it, and picks up no more than it
            // may.
            assert!(speed >= -1e-12, "{case}: {speed}");
            assert!((to - value) * way >= -1e-12, "{case}: past the goal");
            assert!((value - before) * way <= caps.speed * dt + 1e-12, "{case}");
            assert!(speed - last <= caps.pickup * dt + 1e-12, "{case}");
            (last, before) = (speed, value);
            differed |= axis.spring != plain.spring;
        }
        held += usize::from(differed);
        if (to - from).abs() > band {
            assert!(!axis.moving && !plain.moving, "{case}");
            assert!((axis.spring.value - to).abs() < band / 4.0, "{case}");
        } else {
            assert_eq!(axis.spring.value, from, "{case}");
        }
    }
    assert!(held > 200, "{held}");
}

#[test]
fn taking_up_a_walkers_pace_is_not_held_back_and_catching_up_with_them_is() {
    // Someone walks off from where the camera rests, at once or speeding
    // up over a second. Coming up to the pace it carries for them asks
    // more of the camera than it may pick up of its own accord (1.25),
    // and none of that is held back: until it travels as fast as the pace
    // it carries, every step is the one of a camera without the cap.
    // What is eased is the catching up after, where the spring would pull
    // harder than the cap: behind a stroll it does not, behind a walk it
    // does. What is carried is then still short of a fast walker's pace,
    // so they get a little further from the middle of their shot before
    // the camera has them: a thousandth of a crop width at 0.6 crop
    // widths a second, a fiftieth at one.
    //
    // One walker's pace is not taken up as without a cap: the fastest
    // pace carried, by someone who is off at once. It asks 2.56 of the
    // camera in the picture, which picks up 2.5 there at most.
    //
    // (The walk; the most a camera without the cap picks up behind a
    // walker who is off at once; whether the cap changes a step; and how
    // much further from the middle the walker gets, off at once and
    // speeding up over a second.)
    for (walk, asked, eased, further) in [
        (0.2, 1.47, false, [0.0, 0.0]),
        (0.35, 1.45, false, [0.0, 0.0]),
        (0.6, 1.66, true, [0.00102, 0.00047]),
        (1.0, 2.56, true, [0.02395, 0.00448]),
    ] {
        for (gain, further) in [f64::INFINITY, 1.0].into_iter().zip(further) {
            let mut axis = Axis::new(0.2, 0.45, 0.4 * W, &open());
            let mut plain = axis;
            let (mut target, mut pace) = (0.2, 0.0f64);
            let (mut last, mut most) = (0.0, 0.0f64);
            let (mut worst, mut worst_plain) = (0.0f64, 0.0f64);
            let (mut caught, mut differed, mut hard) = (false, false, false);
            for frame in 0..(0.6 / (walk * W) * 30.0) as usize {
                pace = (pace + gain * DT).min(walk);
                target += pace * W * DT;
                let had = axis.spring.velocity;
                axis.step(
                    Some(target),
                    0.08 * W,
                    pan(1.25),
                    Some(carry()),
                    DT,
                    &open(),
                );
                plain.step(
                    Some(target),
                    0.08 * W,
                    only(0.4 * W),
                    Some(carry()),
                    DT,
                    &open(),
                );
                caught |= plain.spring.velocity > plain.carried;
                if !caught {
                    let asks = (plain.spring.velocity - last) / DT / W;
                    hard |= asks > WITH_A_PACE;
                    if !hard {
                        assert_eq!(whole(&axis), whole(&plain), "{walk} {gain} at {frame}");
                    }
                    most = most.max(asks);
                }
                // In the picture it picks up no more than a camera with
                // its subject may,
                let grew = axis.spring.velocity - had;
                assert!(grew <= WITH_A_PACE * W * DT + 1e-12, "{walk} at {frame}");
                // and on top of the pace it carries no more than it may
                // of its own accord, in any step, the way it goes as the
                // step ends.
                let (over, over_had) = (axis.spring.velocity - axis.carried, had - axis.carried);
                let that_way = (over_had * over.signum()).max(0.0);
                assert!(
                    over.abs() - that_way <= 1.25 * W * DT + 1e-12,
                    "{walk} at {frame}"
                );
                differed |= whole(&axis) != whole(&plain);
                last = plain.spring.velocity;
                worst = worst.max(target - axis.spring.value);
                worst_plain = worst_plain.max(target - plain.spring.value);
                // Never ahead of the camera without the cap.
                assert!(axis.spring.value <= plain.spring.value + 1e-15, "{walk}");
            }
            assert!(caught, "{walk} {gain}");
            assert_eq!(hard, walk == 1.0 && gain.is_infinite(), "{walk} {gain}");
            if gain.is_infinite() {
                assert!((most - asked).abs() < 0.01, "{walk}: {most}");
                assert_eq!(differed, eased, "{walk}");
            }
            assert!(most > 1.25, "{walk} {gain}: {most}");
            if eased {
                let more = (worst - worst_plain) / W;
                assert!((more - further).abs() < 5e-5, "{walk} {gain}: {more}");
            } else {
                assert_eq!(worst, worst_plain, "{walk} {gain}");
            }
            // It is with the walker, and near their pace: three seconds
            // in, a camera behind the fastest walk is still closing, with
            // the cap or without.
            assert!((target - axis.spring.value).abs() < 0.03 * W, "{walk}");
            assert!((axis.spring.velocity - walk * W).abs() < 0.04 * W);
            assert!((plain.spring.velocity - walk * W).abs() < 0.04 * W);
        }
    }
}

#[test]
fn a_goal_that_leaps_under_a_camera_that_walks_is_gone_to_as_under_one_that_stands() {
    // A camera with a walker at 0.4 crop widths a second, whose box is
    // then seated half a crop further on. The leap is no pace (faster
    // than anyone walks), so what is carried stays 0.4, and on top of it
    // the camera picks up 1.25 a second, evenly, as it does from rest,
    // where the spring asks for over four; at 0.4 on top of the pace it
    // is at its most.
    let walk = 0.4 * W;
    let mut axis = Axis::new(0.1, 0.45, 0.4 * W, &open());
    let mut target = 0.1;
    for _ in 0..150 {
        target += walk * DT;
        axis.step(
            Some(target),
            0.08 * W,
            pan(1.25),
            Some(carry()),
            DT,
            &open(),
        );
    }
    assert!((axis.carried - walk).abs() < 1e-3 * W);
    assert!((axis.spring.velocity - walk).abs() < 1e-3 * W);
    let mut plain = axis;
    target += 0.5 * W;
    let over = axis.spring.velocity - axis.carried;
    let mut last_plain = plain.spring.velocity;
    let mut most_plain = 0.0f64;
    for frame in 1..=60 {
        target += walk * DT;
        axis.step(
            Some(target),
            0.08 * W,
            pan(1.25),
            Some(carry()),
            DT,
            &open(),
        );
        plain.step(
            Some(target),
            0.08 * W,
            only(0.4 * W),
            Some(carry()),
            DT,
            &open(),
        );
        assert!((axis.carried - walk).abs() < 1e-3 * W, "{frame}");
        let t = f64::from(frame) * DT;
        let on_top = axis.spring.velocity - axis.carried;
        if t <= 0.3 {
            assert!(
                (on_top - over - 1.25 * W * t).abs() < 1e-5 * W,
                "{frame}: {on_top}"
            );
        }
        assert!(on_top <= 0.4 * W + 1e-12, "{frame}: {on_top}");
        most_plain = most_plain.max((plain.spring.velocity - last_plain) / DT / W);
        last_plain = plain.spring.velocity;
        assert!(axis.spring.value <= plain.spring.value + 1e-15, "{frame}");
    }
    assert!(most_plain > 4.0, "{most_plain}");
    // Two seconds on both have the walker back in the middle.
    for camera in [&axis, &plain] {
        assert!((target - camera.spring.value).abs() < 0.02 * W);
    }
}

#[test]
fn slowing_down_is_the_one_without_the_cap_step_for_step() {
    // Two cameras alike follow a walker who then stops dead. From that
    // frame on one of them is capped in what it picks up. Until they turn
    // to come back the little they ran past, both slow down alike, to the
    // last bit and harder than the cap would let either start; and the
    // way back from a walk is short enough to be the spring's own too.
    // From the fastest pace carried the camera runs a fifth of the crop
    // past: from there the way back is a start like any other, and held.
    for (walk, hard, back_alike) in [(0.3, 1.0, true), (0.6, 2.0, true), (1.0, 3.64, false)] {
        let mut axis = Axis::new(0.2, 0.45, 0.4 * W, &open());
        let mut target = 0.2;
        for _ in 0..90 {
            target += walk * W * DT;
            axis.step(
                Some(target),
                0.08 * W,
                only(0.4 * W),
                Some(carry()),
                DT,
                &open(),
            );
        }
        assert!((axis.spring.velocity - walk * W).abs() < 0.02 * W, "{walk}");
        let mut twin = axis;
        let mut hardest = 0.0f64;
        let mut last = axis.spring.velocity;
        let (mut turned, mut alike) = (false, true);
        for frame in 0..240 {
            axis.step(
                Some(target),
                0.08 * W,
                pan(1.25),
                Some(carry()),
                DT,
                &open(),
            );
            twin.step(
                Some(target),
                0.08 * W,
                only(0.4 * W),
                Some(carry()),
                DT,
                &open(),
            );
            turned |= twin.spring.velocity < 0.0;
            if !turned {
                assert_eq!(whole(&axis), whole(&twin), "{walk} at {frame}");
            }
            alike &= whole(&axis) == whole(&twin);
            hardest = hardest.max((last - axis.spring.velocity) / DT / W);
            last = axis.spring.velocity;
        }
        assert!(turned, "{walk}");
        assert_eq!(alike, back_alike, "{walk}");
        assert!(
            (hardest - hard).abs() < 0.1 && hardest > 0.75 * 1.25,
            "{walk}: {hardest}"
        );
        for camera in [&axis, &twin] {
            assert!(!camera.moving && (camera.spring.value - target).abs() < 0.02 * W);
        }
    }
}

#[test]
fn in_the_picture_a_centre_may_pick_up_what_the_fastest_pace_asks_or_its_cap_if_more() {
    // However low the cap on top of the pace: what taking up the fastest
    // pace asks.
    for cap in [1e-9, 0.3, 1.25, 2.5] {
        assert_eq!(with_a_pace(cap), WITH_A_PACE, "{cap}");
    }
    assert_eq!(WITH_A_PACE, 2.5);
    // A cap that is more holds in the picture too.
    assert_eq!(with_a_pace(2.6), 2.6);
    assert_eq!(with_a_pace(40.0), 40.0);
    // And no cap on top of the pace is none in the picture: each of these
    // reads as no cap to `hold_back`.
    for none in [0.0, -0.0, -1.25, f64::NAN, f64::NEG_INFINITY] {
        assert_eq!(with_a_pace(none), 0.0, "{none}");
    }
    assert_eq!(with_a_pace(f64::INFINITY), f64::INFINITY);
}

#[test]
fn a_wall_that_closes_in_moves_the_axis_whatever_it_may_pick_up() {
    // At rest on the low wall of a crop that then grows: the wall comes in
    // at one and a half units a second, and an axis that may pick up next
    // to nothing goes with it all the same.
    let before = Room::of_centre(0.25, 0.0);
    let mut axis = Axis::new(0.25, 0.45, 0.08, &before);
    let after = Room::of_centre(0.3, 1.5);
    let caps = Caps {
        speed: 0.08,
        pickup: 1e-6,
        with_pace: 1e-6,
    };
    axis.step(Some(0.25), 0.016, caps, Some(carry()), DT, &after);
    assert_eq!(axis.spring.value, 0.3);
    assert_eq!(axis.spring.velocity, 1.5);
    // Of its own it would have gone nowhere: its target is where it was.
    assert!(!axis.moving);
}

#[test]
fn a_cap_that_is_none_leaves_every_step_to_the_speed_cap_alone() {
    // Targets that walk, stand, leap and go missing, with and without a
    // carry, at changing frame times: no cap, a cap of nothing, less than
    // nothing and no number are one camera, to the last bit, also where
    // the pace it carries would add to a cap.
    for none in [0.0, -1.25, f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
        let mut state = 31u64;
        let mut axis = Axis::new(0.5, 0.45, 0.4 * W, &open());
        let mut plain = axis;
        let (mut target, mut speed) = (0.5, 0.0);
        let (mut moved, mut carried) = (0, 0);
        for step in 0..3000 {
            let dt = 0.005 + 0.05 * next(&mut state);
            if next(&mut state) < 0.05 {
                speed = (2.0 * next(&mut state) - 1.0) * W;
            }
            if next(&mut state) < 0.03 {
                target = 0.1 + 0.8 * next(&mut state);
            }
            target = (target + speed * dt).clamp(0.05, 0.95);
            let seen = (next(&mut state) > 0.05).then_some(target);
            let with = (step / 500 % 2 == 0).then(carry);
            let caps = Caps {
                speed: 0.4 * W,
                pickup: none,
                with_pace: with_a_pace(none) * W,
            };
            let from = axis.spring.value;
            axis.step(seen, 0.08 * W, caps, with, dt, &open());
            plain.step(seen, 0.08 * W, only(0.4 * W), with, dt, &open());
            assert_eq!(whole(&axis), whole(&plain), "{none} at {step}");
            moved += usize::from(axis.spring.value != from);
            carried += usize::from(axis.carried != 0.0);
        }
        assert!(moved > 1000 && carried > 300, "{moved} {carried}");
    }
    // The same targets under a cap are another camera, so the above says
    // something.
    let mut state = 31u64;
    let mut axis = Axis::new(0.5, 0.45, 0.4 * W, &open());
    let mut plain = axis;
    let mut differed = false;
    for _ in 0..300 {
        let target = Some(0.1 + 0.8 * next(&mut state));
        for _ in 0..10 {
            axis.step(target, 0.08 * W, pan(1.25), Some(carry()), DT, &open());
            plain.step(target, 0.08 * W, only(0.4 * W), Some(carry()), DT, &open());
            differed |= whole(&axis) != whole(&plain);
        }
    }
    assert!(differed);
}

#[test]
fn a_pace_and_a_leap_together_are_picked_up_no_harder_than_the_picture_allows() {
    // Someone is off at once at a crop width a second, and a fifth of a
    // second on (or sooner, or later) their box is seated half a crop
    // further along, or a third. The camera without a cap is at its speed
    // cap on the way there while the pace it carries comes up four crop
    // widths a second each second, and picks all of that up in the
    // picture: four to six and a half crop widths a second, each second.
    // Held, it picks up 2.5 in the picture and 1.25 on top of the pace,
    // on no step more, and is with them a little later.
    //
    // (Per run: the most it picked up in a step in the picture, and on top
    // of the pace it carried; the fastest it travelled; and how far behind
    // them it was after two and a half seconds; all in crop widths.)
    let run = |caps: Caps, at: usize, leap: f64| {
        let mut axis = Axis::new(0.2, 0.45, 0.4 * W, &open());
        let mut target = 0.2;
        let mut out = [0.0f64; 4];
        for frame in 0..75 {
            target += W * DT;
            if frame == at {
                target += leap * W;
            }
            let had = axis.spring.velocity;
            axis.step(Some(target), 0.08 * W, caps, Some(carry()), DT, &open());
            let v = axis.spring.velocity;
            let (over, over_had) = (v - axis.carried, had - axis.carried);
            out = [
                out[0].max((v.abs() - (had * v.signum()).max(0.0)) / DT / W),
                out[1].max((over.abs() - (over_had * over.signum()).max(0.0)) / DT / W),
                out[2].max(v.abs() / W),
                (target - axis.spring.value) / W,
            ];
        }
        out
    };
    for at in [3, 6, 9, 15] {
        for leap in [0.3, 0.5] {
            let case = format!("{leap} at {at}");
            let [hardest, on_top, top, behind] = run(only(0.4 * W), at, leap);
            assert!(hardest > 3.9 && hardest < 6.6, "{case}: {hardest}");
            assert!(on_top > 3.9, "{case}: {on_top}");
            assert!(top > 1.37 && top < 1.4, "{case}: {top}");
            let [held, held_on_top, held_top, held_behind] = run(pan(1.25), at, leap);
            assert!((held - 2.5).abs() < 1e-9, "{case}: {held}");
            assert!((held_on_top - 1.25).abs() < 1e-9, "{case}: {held_on_top}");
            // Both caps on its speed together, as without a cap.
            assert!(held_top > 1.39 && held_top < 1.4, "{case}: {held_top}");
            let later = held_behind - behind;
            assert!(later > 0.01 && later < 0.13, "{case}: {later}");
        }
        // Seated half a crop behind them instead, the box is gone back
        // to against their way: there the camera without a cap picks up
        // what the fastest walk alone asks.
        let [hardest, ..] = run(only(0.4 * W), at, -0.5);
        assert!(hardest > 2.5 && hardest < 2.56, "{at}: {hardest}");
        let [held, held_on_top, ..] = run(pan(1.25), at, -0.5);
        assert!(held <= 2.5 + 1e-9 && held_on_top <= 1.25 + 1e-9, "{at}");
    }
}
