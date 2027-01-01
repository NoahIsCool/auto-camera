//! Tests for one axis: the eased approach to a wall, the goal of a subject
//! that is not seen, and that an axis without a carry is the plain spring
//! behind a dead zone it was before it could follow; how hard it starts in
//! [`starts`]. What a carry does is tested through the framer
//! (`controller/tests/follow.rs`), the walls in `controller/tests/edges.rs`.

use super::*;

mod starts;

/// The next value of a fixed pseudo-random sequence, in `0..1`.
fn next(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

/// A speed cap alone: nothing caps what the axis picks up.
fn only(speed: f64) -> Caps {
    Caps {
        speed,
        pickup: f64::INFINITY,
        with_pace: f64::INFINITY,
    }
}

/// A spring at `value` that has just moved there from `from` in `dt`
/// seconds.
fn moved(from: f64, value: f64, dt: f64) -> Spring {
    let mut spring = Spring::new(value, 0.45, f64::INFINITY);
    spring.velocity = (value - from) / dt;
    spring
}

#[test]
fn a_step_that_leaves_room_to_stop_is_left_alone() {
    let room = Room::of_centre(0.1, 0.0);
    let walls = (room.lo, room.hi);
    // 0.1 from the high wall, braking at 0.5: 0.632 s to stop from the
    // fastest approach, so 0.0709 of room must be left a tenth of a
    // second on.
    let time = (2.0f64 * 0.1 / 0.5).sqrt();
    let least = 0.5 * (time - 0.1) * (time - 0.1) / 2.0;
    assert!((least - 0.0709).abs() < 1e-4);
    for to in [0.82, 0.8, 0.75, 0.9 - least - 1e-9] {
        let mut s = moved(0.8, to, 0.1);
        let before = s;
        room.ease(walls, &mut s, 0.8, 0.5, 0.1);
        assert_eq!(s, before, "{to}");
    }
    // Further than that, the spring is put where the stop still works
    // out, travelling as fast as that stop is there.
    for to in [0.9 - least + 1e-9, 0.87, 0.9, 1.4] {
        let mut s = moved(0.8, to, 0.1);
        room.ease(walls, &mut s, 0.8, 0.5, 0.1);
        assert!((s.value - (0.9 - least)).abs() < 1e-12, "{to}");
        assert!((s.velocity - 0.5 * (time - 0.1)).abs() < 1e-12, "{to}");
    }
    // The low wall is the high one mirrored.
    let mut s = moved(0.2, 0.05, 0.1);
    room.ease(walls, &mut s, 0.2, 0.5, 0.1);
    assert!((s.value - (0.1 + least)).abs() < 1e-12);
    assert!((s.velocity + 0.5 * (time - 0.1)).abs() < 1e-12);
}

#[test]
fn a_spring_that_keeps_pressing_arrives_on_the_wall_and_stays() {
    // Each step it wants a whole unit a second more; it loses 0.5 a
    // second each second and is on the wall, exactly, when it has none
    // left: 0.632 s after it was 0.1 away.
    let room = Room::of_centre(0.1, 0.0);
    let walls = (room.lo, room.hi);
    let dt = 0.01;
    let mut at = 0.8;
    let mut speeds = Vec::new();
    for _ in 0..100 {
        let mut s = moved(at, at + 1.0 * dt, dt);
        room.ease(walls, &mut s, at, 0.5, dt);
        room.confine(&mut s);
        speeds.push((s.value - at) / dt);
        at = s.value;
    }
    assert_eq!(at, 0.9);
    let arrived = speeds.iter().position(|&v| v == 0.0).unwrap();
    assert_eq!(arrived, 64);
    for pair in speeds[..arrived - 1].windows(2) {
        assert!((pair[0] - pair[1] - 0.5 * dt).abs() < 1e-9, "{pair:?}");
    }
    // The last step before the wall takes what is left, less than a step
    // at the pace of the one before.
    assert!(speeds[arrived - 1] < speeds[arrived - 2]);
}

#[test]
fn a_wall_that_gives_way_is_followed_and_one_that_closes_in_is_waited_for() {
    let room = Room::of_centre(0.1, 0.0);
    // On the wall as it stood, the spring goes with it as far as it likes:
    // the wall itself is the limit, and that is `confine`'s.
    let mut s = moved(0.88, 0.95, 0.1);
    let before = s;
    room.ease((0.12, 0.88), &mut s, 0.88, 0.5, 0.1);
    assert_eq!(s, before);
    // Behind a wall that gives way, the approach is the one to a standing
    // wall, carried along with it.
    let time = (2.0f64 * 0.1 / 0.5).sqrt();
    let least = 0.5 * (time - 0.1) * (time - 0.1) / 2.0;
    let mut s = moved(0.78, 0.9, 0.1);
    room.ease((0.12, 0.88), &mut s, 0.78, 0.5, 0.1);
    assert!((s.value - (0.9 - least)).abs() < 1e-12);
    assert!((s.velocity - (0.5 * (time - 0.1) + 0.02 / 0.1)).abs() < 1e-12);
    // A wall that closes in faster than the spring may come to it: the
    // spring is not sent backwards, it stays where it was.
    let near = Room::of_centre(0.2, 0.0);
    let mut s = moved(0.78, 0.79, 0.1);
    near.ease((0.1, 0.9), &mut s, 0.78, 0.5, 0.1);
    assert_eq!((s.value, s.velocity), (0.78, 0.0));
    // A wall that closes in more slowly lets the spring come on, to where
    // the stop works out before the wall as it stands now. Near the end
    // of that stop the wall comes faster than the spring goes, and the
    // spring is given no speed away from it.
    let slow = Room::of_centre(0.15, 0.0);
    let time = (2.0f64 * 0.2 / 0.5).sqrt();
    let left = time - 0.8;
    assert!(left > 0.0 && 0.5 * left < 0.05 / 0.8);
    let mut s = moved(0.7, 0.9, 0.8);
    slow.ease((0.1, 0.9), &mut s, 0.7, 0.5, 0.8);
    assert!((s.value - (0.85 - 0.5 * left * left / 2.0)).abs() < 1e-12);
    assert!(s.value > 0.7);
    assert_eq!(s.velocity, 0.0);
    // A wall that gave way within a step too short to tell its speed by
    // (0.02 in 5e-324 s is past the largest number): the approach is the
    // one to a wall that stands where it stands now.
    let time = (2.0f64 * 0.1 / 0.5).sqrt();
    let mut s = Spring::new(0.9, 0.45, f64::INFINITY);
    room.ease((0.12, 0.88), &mut s, 0.78, 0.5, 5e-324);
    assert!((s.value - 0.8).abs() < 1e-12, "{s:?}");
    assert!((s.velocity - 0.5 * time).abs() < 1e-12, "{s:?}");
}

#[test]
fn the_low_wall_gives_way_and_closes_in_like_the_high_one_mirrored() {
    // Behind a low wall that gives way (from 0.12 to 0.1), the approach
    // is the one to a standing wall, carried along with it: the spring
    // keeps the wall's own speed on top of its stop's, downward.
    let room = Room::of_centre(0.1, 0.0);
    let time = (2.0f64 * 0.1 / 0.5).sqrt();
    let least = 0.5 * (time - 0.1) * (time - 0.1) / 2.0;
    let mut s = moved(0.22, 0.1, 0.1);
    room.ease((0.12, 0.88), &mut s, 0.22, 0.5, 0.1);
    assert!((s.value - (0.1 + least)).abs() < 1e-12);
    assert!((s.velocity + (0.5 * (time - 0.1) + 0.02 / 0.1)).abs() < 1e-12);
    // On the wall as it stood, the spring goes down with it.
    let mut s = moved(0.12, 0.05, 0.1);
    let before = s;
    room.ease((0.12, 0.88), &mut s, 0.12, 0.5, 0.1);
    assert_eq!(s, before);
    // One that closes in faster than the spring may come to it is waited
    // for, where the spring was.
    let near = Room::of_centre(0.2, 0.0);
    let mut s = moved(0.22, 0.21, 0.1);
    near.ease((0.1, 0.9), &mut s, 0.22, 0.5, 0.1);
    assert_eq!((s.value, s.velocity), (0.22, 0.0));
    // One that closes in more slowly lets the spring come on, and near
    // the end of the stop gives it no speed away from the wall.
    let slow = Room::of_centre(0.15, 0.0);
    let time = (2.0f64 * 0.2 / 0.5).sqrt();
    let left = time - 0.8;
    let mut s = moved(0.3, 0.1, 0.8);
    slow.ease((0.1, 0.9), &mut s, 0.3, 0.5, 0.8);
    assert!((s.value - (0.15 + 0.5 * left * left / 2.0)).abs() < 1e-12);
    assert!(s.value < 0.3);
    assert_eq!(s.velocity, 0.0);
    // A wall that gives way faster than the stop goes: the speed kept is
    // the wall's and the stop's together, never one against the other.
    let wide = Room::of_centre(0.05, 0.0);
    let mut s = moved(0.22, 0.0, 0.1);
    wide.ease((0.12, 0.88), &mut s, 0.22, 0.5, 0.1);
    assert!((s.value - (0.05 + least)).abs() < 1e-12);
    assert!((s.velocity + (0.5 * (time_of(0.1, 0.5) - 0.1) + 0.07 / 0.1)).abs() < 1e-12);
}

/// How long the gentlest stop takes from `room` away at `brake`.
fn time_of(room: f64, brake: f64) -> f64 {
    (2.0 * room / brake).sqrt()
}

#[test]
fn nothing_is_eased_without_a_brake_a_time_or_a_wall() {
    let room = Room::of_centre(0.1, 0.0);
    let walls = (room.lo, room.hi);
    for (brake, dt) in [
        (0.0, 0.1),
        (-1.0, 0.1),
        (f64::NAN, 0.1),
        (0.5, 0.0),
        (0.5, -0.1),
        (0.5, f64::NAN),
    ] {
        let mut s = moved(0.8, 0.9, 0.1);
        let before = s;
        room.ease(walls, &mut s, 0.8, brake, dt);
        assert_eq!(s, before, "{brake} {dt}");
    }
    // On a wall, or past one, there is no approach left to ease.
    for from in [0.9, 0.95] {
        let mut s = moved(from, from + 0.05, 0.1);
        let before = s;
        room.ease(walls, &mut s, from, 0.5, 0.1);
        assert_eq!(s, before);
    }
    // The zoom's room has no narrow wall.
    let zoom = Room::of_log_width(1.0);
    let mut s = moved(-1.0, -9.0, 0.1);
    let before = s;
    zoom.ease((zoom.lo, zoom.hi), &mut s, -1.0, 0.5, 0.1);
    assert_eq!(s, before);
}

/// One step of an axis as it was before it could follow: the goal, the
/// plain spring, the wall, the release.
fn plain_step(
    axis: &mut Axis,
    target: Option<f64>,
    band: f64,
    max_speed: f64,
    dt: f64,
    room: &Room,
) {
    if let Some(target) = target {
        let error = (target - axis.spring.value).abs();
        if !axis.moving && error > band {
            axis.moving = true;
        }
        if axis.moving {
            axis.goal = target;
        }
    }
    axis.spring.max_speed = max_speed;
    axis.spring.step(axis.goal, dt);
    room.confine(&mut axis.spring);
    let reachable = room.nearest(axis.goal);
    if axis.moving && (reachable - axis.spring.value).abs() < band * RELEASE_RATIO {
        axis.moving = false;
    }
}

#[test]
fn without_a_carry_every_step_is_the_plain_one_to_the_last_bit() {
    // Targets that walk, stand, leap and go missing, between walls that
    // stand, close in and give way, at changing frame times.
    let mut state = 17u64;
    for _ in 0..50 {
        let half_life = if next(&mut state) < 0.1 {
            0.0
        } else {
            0.05 + next(&mut state)
        };
        let mut axis = Axis::new(0.5, half_life, 0.4, &Room::of_centre(0.25, 0.0));
        let mut twin = axis;
        let (mut target, mut speed, mut moved) = (0.5, 0.0, 0);
        let mut last = axis.spring.value;
        for _ in 0..400 {
            let dt = 0.005 + 0.05 * next(&mut state);
            if next(&mut state) < 0.05 {
                speed = 2.0 * next(&mut state) - 1.0;
            }
            if next(&mut state) < 0.03 {
                target = next(&mut state);
            }
            target += speed * dt;
            let seen = (next(&mut state) > 0.05).then_some(target);
            let band = 0.1 * next(&mut state);
            let cap = 0.1 + next(&mut state);
            let room = Room::of_centre(0.1 + 0.3 * next(&mut state), next(&mut state) - 0.5);
            axis.step(seen, band, only(cap), None, dt, &room);
            plain_step(&mut twin, seen, band, cap, dt, &room);
            assert_eq!(
                (
                    axis.spring.value,
                    axis.spring.velocity,
                    axis.goal,
                    axis.moving
                ),
                (
                    twin.spring.value,
                    twin.spring.velocity,
                    twin.goal,
                    twin.moving
                )
            );
            assert_eq!(axis.carried, 0.0);
            moved += usize::from(axis.spring.value != last);
            last = axis.spring.value;
        }
        assert!(moved > 40, "{moved}");
    }
}

#[test]
fn the_goal_of_a_subject_not_seen_stays_with_a_spring_that_was_on_it() {
    let room = Room::of_centre(0.1, 0.0);
    let carry = Carry {
        most: 1.0,
        leap: 2.0,
        slew: 4.0,
        brake: 2.0,
    };
    let dt = 0.01;
    // On its goal, told a pace of 0.5 and going at 0.2: the goal goes on
    // further in the step than the spring does. The spring was on it, and
    // keeps it.
    let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
    (axis.carried, axis.spring.velocity) = (0.5, 0.2);
    axis.step(None, 0.02, only(0.4), Some(carry), dt, &room);
    assert!((axis.carried - 0.46).abs() < 1e-12);
    assert!(axis.spring.value > 0.5 && axis.spring.value < 0.5 + 0.46 * dt);
    assert_eq!(axis.goal, axis.spring.value);
    // Going faster than the pace told, it runs past the goal and keeps it
    // as well.
    let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
    (axis.carried, axis.spring.velocity) = (0.5, 0.8);
    axis.step(None, 0.02, only(0.4), Some(carry), dt, &room);
    assert!(axis.spring.value > 0.5 + 0.46 * dt);
    assert_eq!(axis.goal, axis.spring.value);
    // A goal ahead that the spring does not reach in the step goes on at
    // the pace told, and one behind a spring that moves away from it
    // likewise: neither was passed.
    for (goal, speed) in [(0.6, 0.5), (0.4, 0.5)] {
        let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
        (axis.goal, axis.carried, axis.spring.velocity) = (goal, 0.5, speed);
        axis.step(None, 0.02, only(0.4), Some(carry), dt, &room);
        assert!((axis.goal - (goal + 0.46 * dt)).abs() < 1e-12, "{goal}");
        assert_ne!(axis.goal, axis.spring.value);
    }
    // Seen, a goal is where the target puts it; and without a carry an
    // unseen goal stands, whatever the spring does.
    let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
    (axis.moving, axis.carried, axis.spring.velocity) = (true, 0.5, 0.8);
    axis.step(Some(0.52), 0.02, only(0.4), Some(carry), dt, &room);
    assert_eq!(axis.goal, 0.52);
    let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
    axis.spring.velocity = 0.3;
    axis.step(None, 0.02, only(0.4), None, dt, &room);
    assert!(axis.spring.value > 0.5);
    assert_eq!(axis.goal, 0.5);
}

#[test]
fn the_goal_of_a_subject_not_seen_stays_a_number_over_a_step_without_end() {
    let room = Room::of_centre(0.1, 0.0);
    let carry = Carry {
        most: 1.0,
        leap: 2.0,
        slew: 4.0,
        brake: 2.0,
    };
    for dt in [1e300, f64::MAX, f64::INFINITY] {
        // On its way to where the subject was last seen, at their pace:
        // over such a step nothing is carried any more, the goal stays
        // where it was and the spring arrives on it.
        let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
        (axis.goal, axis.moving) = (0.6, true);
        (axis.carried, axis.spring.velocity) = (0.5, 0.5);
        axis.step(None, 0.02, only(0.4), Some(carry), dt, &room);
        assert_eq!(axis.carried, 0.0, "{dt:e}");
        assert_eq!((axis.goal, axis.moving), (0.6, false), "{dt:e}");
        assert_eq!(
            (axis.spring.value, axis.spring.velocity),
            (0.6, 0.0),
            "{dt:e}"
        );
        // At rest, the same step moves nothing and leaves the goal.
        let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
        axis.step(None, 0.02, only(0.4), Some(carry), dt, &room);
        assert_eq!((axis.goal, axis.spring.value), (0.5, 0.5), "{dt:e}");
    }
    // A target that is no number is none: the step is the one of a
    // subject not seen, to the last bit.
    for none in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for moving in [true, false] {
            let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
            (axis.goal, axis.moving) = (0.6, moving);
            (axis.carried, axis.spring.velocity) = (0.5, 0.5);
            axis.pace.observe(0.5, 0.01, carry.leap);
            axis.pace.observe(0.505, 0.01, carry.leap);
            let mut unseen = axis;
            axis.step(Some(none), 0.02, only(0.4), Some(carry), 0.01, &room);
            unseen.step(None, 0.02, only(0.4), Some(carry), 0.01, &room);
            assert_eq!(format!("{axis:?}"), format!("{unseen:?}"), "{none}");
            assert!(axis.goal > 0.6 && axis.goal.is_finite(), "{none}");
        }
    }
    // A step that is no time at all changes nothing, seen or not.
    for dt in [0.0, -1.0, f64::NAN] {
        for seen in [None, Some(0.7)] {
            let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
            (axis.goal, axis.moving) = (0.6, true);
            (axis.carried, axis.spring.velocity) = (0.5, 0.5);
            axis.step(seen, 0.02, only(0.4), Some(carry), dt, &room);
            assert_eq!((axis.spring.value, axis.spring.velocity), (0.5, 0.5));
            assert_eq!(axis.carried, 0.5, "{dt} {seen:?}");
            assert_eq!(axis.goal, seen.unwrap_or(0.6), "{dt} {seen:?}");
        }
    }
}

#[test]
fn no_step_leaves_an_axis_a_number_that_is_none() {
    // Steps no clock gives among ordinary ones, targets that walk, leap,
    // go missing and are no number, springs that snap, walls that jump.
    let odd = [
        5e-324,
        1e-300,
        1e-12,
        1e6,
        1e300,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
        0.0,
        -1.0,
    ];
    let none = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
    let mut state = 71u64;
    let (mut odd_steps, mut moved) = (0, 0);
    for carries in [true, false] {
        for _ in 0..60 {
            let half_life = if next(&mut state) < 0.3 {
                0.0
            } else {
                0.05 + next(&mut state)
            };
            let mut axis = Axis::new(0.5, half_life, 0.4, &Room::of_centre(0.25, 0.0));
            let mut target = 0.5;
            for i in 0..400 {
                let dt = if next(&mut state) < 0.15 {
                    odd_steps += 1;
                    odd[(next(&mut state) * odd.len() as f64) as usize]
                } else {
                    0.005 + 0.05 * next(&mut state)
                };
                if next(&mut state) < 0.1 {
                    target = next(&mut state);
                }
                let seen = match (next(&mut state) * 10.0) as u32 {
                    0 | 1 => None,
                    2 => Some(none[i % 3]),
                    _ => Some(target),
                };
                let width = 0.1 + next(&mut state);
                let carry = carries.then_some(Carry {
                    most: width,
                    leap: 2.0 * width,
                    slew: 4.0 * width,
                    brake: 2.0 * width,
                });
                let room = Room::of_centre(0.1 + 0.3 * next(&mut state), next(&mut state) - 0.5);
                let was = axis.spring.value;
                axis.step(
                    seen,
                    0.1 * next(&mut state),
                    only(0.4 * width),
                    carry,
                    dt,
                    &room,
                );
                let s = axis.spring;
                let said = format!("{axis:?} after {dt:e} toward {seen:?}");
                assert!(s.value.is_finite() && s.velocity.is_finite(), "{said}");
                assert!(axis.carried.is_finite(), "{said}");
                assert!(s.value >= room.lo && s.value <= room.hi, "{said}");
                assert!(axis.goal.is_finite(), "{said}");
                moved += usize::from(s.value != was);
            }
        }
    }
    assert!(odd_steps > 5000 && moved > 20_000, "{odd_steps} {moved}");
}

#[test]
fn what_is_carried_is_never_more_than_the_step_may_carry() {
    let room = Room::of_centre(0.1, 0.0);
    let carry = |most: f64| Carry {
        most,
        leap: 2.0,
        slew: 4.0,
        brake: 2.0,
    };
    let dt = 0.01;
    for way in [1.0, -1.0] {
        // Travelling to a target and carrying 0.5, the most it may: the
        // pace is unread yet, and nothing is wanted.
        let mut axis = Axis::new(0.5, 0.45, 0.4, &room);
        (axis.moving, axis.carried) = (true, 0.5 * way);
        // A step that may carry as much lets go of it gradually.
        let mut gradual = axis;
        gradual.step(Some(0.5), 0.02, only(0.4), Some(carry(0.5)), dt, &room);
        assert!((gradual.carried - 0.46 * way).abs() < 1e-12, "{way}");
        // One that may carry a fifth of it, as when the crop has narrowed
        // (the caps are in crop widths), carries no more than that at
        // once: the cap is a cap, whatever the step before was let.
        let mut capped = axis;
        capped.step(Some(0.5), 0.02, only(0.4), Some(carry(0.1)), dt, &room);
        assert_eq!(capped.carried, 0.1 * way, "{way}");
        // The spring was told that pace and no other.
        let mut told = axis.spring;
        told.follow(0.5, 0.1 * way, dt);
        assert_eq!(capped.spring, told, "{way}");
        // A cap that falls by less than the slew changes nothing.
        let mut loose = axis;
        loose.step(Some(0.5), 0.02, only(0.4), Some(carry(0.47)), dt, &room);
        assert!((loose.carried - 0.46 * way).abs() < 1e-12, "{way}");
        // And a cap of nothing carries nothing.
        let mut none = axis;
        none.step(Some(0.5), 0.02, only(0.4), Some(carry(0.0)), dt, &room);
        assert_eq!(none.carried, 0.0, "{way}");
    }
}
