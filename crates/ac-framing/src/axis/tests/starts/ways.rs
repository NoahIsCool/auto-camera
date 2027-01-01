//! Tests that an axis is one camera both ways, and within its caps
//! whatever it is shown: the mirror image of a row of targets gives the
//! mirror image of the axis, to the last bit; no step ends with the axis
//! faster than its caps allow, on top of the pace it carries and in the
//! picture; and from one frame to the next no viewer sees it pick up
//! more.

use super::*;

/// A room two pictures wide about nothing, with walls that stand far
/// from everything below: its own mirror image.
fn about() -> Room {
    Room {
        lo: -1.0,
        hi: 1.0,
        closing: 0.0,
    }
}

/// A pan's caps for a crop `W` wide that picks up `pickup` crop widths a
/// second each second on top of its pace, and `with` in the picture.
fn picking_up(pickup: f64, with: f64) -> Caps {
    Caps {
        speed: 0.4 * W,
        pickup: pickup * W,
        with_pace: with * W,
    }
}

/// The caps these tests go through: the pan's by default, under half its
/// cap, and two that no config gives (as little in the picture as on top
/// of the pace, and less).
const CAPS: [(f64, f64); 4] = [(2.5, 2.5), (1.25, 2.5), (0.4, 0.4), (3.0, 1.0)];

/// A row of `frames` targets within 0.6 of nothing, drawn from `state`:
/// walks of up to 1.2 crop widths a second either way, stands, leaps,
/// and frames on which nothing is seen; with the time each frame takes,
/// `dt` when that is given and else uneven, with a stall now and then.
fn row(state: &mut u64, frames: usize, dt: Option<f64>) -> Vec<(Option<f64>, f64)> {
    let (mut target, mut speed) = (0.1, 0.0);
    (0..frames)
        .map(|_| {
            let uneven = match next(state) {
                x if x < 0.03 => 0.2 + 0.4 * next(state),
                _ => 0.005 + 0.05 * next(state),
            };
            let dt = dt.unwrap_or(uneven);
            if next(state) < 0.05 {
                speed = match next(state) {
                    x if x < 0.25 => 0.0,
                    _ => (2.4 * next(state) - 1.2) * W,
                };
            }
            if next(state) < 0.03 {
                target = 1.2 * next(state) - 0.6;
            }
            target = (target + speed * dt).clamp(-0.6, 0.6);
            ((next(state) > 0.05).then_some(target), dt)
        })
        .collect()
}

#[test]
fn an_axis_shown_the_mirror_image_is_the_mirror_image_to_the_last_bit() {
    // Nothing in an axis knows left from right: every rule is stated the
    // way a step goes. So an axis that is shown targets on the other
    // side of nothing, with the same carry and caps, is at every step
    // where the first is, mirrored: value, speed, goal and pace carried,
    // bit for bit. (A cap that held one way only, or counted a pace the
    // other way for nothing, would show here.)
    for (pickup, with) in CAPS {
        let caps = picking_up(pickup, with);
        let mut state = 43u64;
        let mut here = Axis::new(0.1, 0.45, caps.speed, &about());
        let mut there = Axis::new(-0.1, 0.45, caps.speed, &about());
        let mut plain = here;
        let (mut forth, mut back, mut held) = (0, 0, 0);
        for (step, (target, dt)) in row(&mut state, 6000, None).into_iter().enumerate() {
            let carry = (step / 700 % 3 != 2).then(carry);
            here.step(target, 0.08 * W, caps, carry, dt, &about());
            there.step(target.map(|t| -t), 0.08 * W, caps, carry, dt, &about());
            plain.step(target, 0.08 * W, only(caps.speed), carry, dt, &about());
            let (value, speed, goal, moving, carried) = whole(&here);
            assert_eq!(
                whole(&there),
                (-value, -speed, -goal, moving, -carried),
                "{pickup} {with} at {step}"
            );
            forth += usize::from(carried > 0.0 && speed > carried);
            back += usize::from(carried < 0.0 && speed < carried);
            held += usize::from(whole(&here) != whole(&plain));
        }
        // It carried a pace both ways and gained on each, and the caps
        // made another camera of it on many of the steps.
        assert!(forth > 300 && back > 300, "{forth} {back}");
        assert!(held > 2000, "{held}");
    }
}

/// What an axis that is held under `caps` may pick up in the picture on
/// a step on which it carries `carried`: with a pace its second cap, and
/// without one its first (the two frames are one then).
fn in_the_picture(caps: Caps, carried: f64) -> f64 {
    if carried == 0.0 {
        caps.pickup
    } else {
        caps.with_pace
    }
}

#[test]
fn no_step_ends_with_the_axis_faster_than_its_caps_allow_whatever_it_is_shown() {
    // On top of the pace it carries, an axis ends no step faster, the way
    // it then goes, than it went that way (on top of that same pace) and
    // what it may pick up in the step's time. In the picture it ends none
    // faster than its velocity that way was, less than nothing when it
    // went the other way, and what it may pick up there; nor faster than
    // the step's own travel shows and half of that. And it travels no
    // further than its speed cap and the pace it carries take it.
    for (pickup, with) in CAPS {
        let caps = picking_up(pickup, with);
        let mut state = 47u64;
        let mut axis = Axis::new(0.1, 0.45, caps.speed, &about());
        let (mut on_top, mut in_picture, mut shown, mut turned) = (0, 0, 0, 0);
        for (step, (target, dt)) in row(&mut state, 8000, None).into_iter().enumerate() {
            let carry = (step / 700 % 3 != 2).then(carry);
            let (from, had) = (axis.spring.value, axis.spring.velocity);
            axis.step(target, 0.08 * W, caps, carry, dt, &about());
            let (now, carried) = (axis.spring.velocity, axis.carried);
            let case = format!("{pickup} {with} at {step}: {had} to {now} with {carried}");
            // On top of the pace.
            let (over, over_had) = (now - carried, had - carried);
            let that_way = (over_had * over.signum()).max(0.0);
            let grew = over.abs() - that_way;
            assert!(grew <= caps.pickup * dt + 1e-12, "{case}");
            on_top += usize::from(grew > caps.pickup * dt - 1e-12);
            // In the picture: against the speed it had.
            let may = in_the_picture(caps, carried);
            let most = (had * now.signum() + may * dt).max(0.0);
            assert!(now.abs() <= most + 1e-12, "{case}");
            in_picture += usize::from(carried != 0.0 && now.abs() > most - 1e-12);
            turned += usize::from(had * now < 0.0);
            // And against what the step's travel shows.
            let travel = axis.spring.value - from;
            let most = (travel / dt * now.signum()).max(0.0) + may * dt / 2.0;
            assert!(now.abs() <= most + 1e-12, "{case}: {travel}");
            shown += usize::from(now.abs() > most - 1e-12);
            assert!(
                travel.abs() <= (caps.speed + carried.abs()) * dt * (1.0 + 1e-12),
                "{case}: {travel}"
            );
        }
        // Each of the three was met on many steps, and the axis turned
        // round on some.
        assert!(on_top > 200, "{pickup} {with}: {on_top} on top of the pace");
        assert!(
            in_picture > 50,
            "{pickup} {with}: {in_picture} in the picture"
        );
        assert!(shown > 200, "{pickup} {with}: {shown} by their travel");
        assert!(turned > 20, "{pickup} {with}: {turned} turned");
    }
}

#[test]
fn from_one_frame_to_the_next_no_viewer_sees_an_axis_pick_up_more_than_it_may() {
    // What is seen of an axis is where it is on every frame. Its speed
    // over a frame, as the travel tells it, exceeds that over the frame
    // before, the way it goes (and counting a frame the other way for
    // nothing), by no more than what it may pick up in the picture
    // between the middles of the two frames: half a frame of each, at
    // what that frame was held to. That is exact, to the last digits a
    // float has for it, at any frame rate and across frames that stall,
    // whatever the targets do (`pickup`, "What a viewer sees").
    for (pickup, with) in CAPS {
        for hz in [0.0, 24.0, 30.0, 60.0] {
            let caps = picking_up(pickup, with);
            let mut state = 53u64;
            let mut axis = Axis::new(0.1, 0.45, caps.speed, &about());
            let mut plain = axis;
            // The speed over the frame before, and what that frame may
            // have left the axis above it.
            let (mut last, mut left) = (0.0f64, 0.0f64);
            let mut last_plain = 0.0f64;
            let (mut met, mut harder) = (0, 0);
            let dt = (hz > 0.0).then(|| 1.0 / hz);
            for (step, (target, dt)) in row(&mut state, 8000, dt).into_iter().enumerate() {
                let carry = (step / 700 % 3 != 2).then(carry);
                let (from, from_plain) = (axis.spring.value, plain.spring.value);
                axis.step(target, 0.08 * W, caps, carry, dt, &about());
                plain.step(target, 0.08 * W, only(caps.speed), carry, dt, &about());
                let speed = (axis.spring.value - from) / dt;
                let grew = speed.abs() - (last * speed.signum()).max(0.0);
                let half = in_the_picture(caps, axis.carried) * dt / 2.0;
                let may = left + half;
                assert!(
                    grew <= may * (1.0 + 1e-9) + 1e-12,
                    "{pickup} {with} at {hz}, frame {step}: {grew} of {may}"
                );
                met += usize::from(grew > may * (1.0 - 1e-6));
                (last, left) = (speed, half);
                // The camera without the caps does pick up more, often.
                let speed = (plain.spring.value - from_plain) / dt;
                let grew = speed.abs() - (last_plain * speed.signum()).max(0.0);
                harder += usize::from(grew > 1.5 * may);
                last_plain = speed;
            }
            assert!(met > 100, "{pickup} {with} at {hz}: {met} at the cap");
            assert!(harder > 100, "{pickup} {with} at {hz}: {harder} harder");
        }
    }
}
