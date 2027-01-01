//! Tests that a box that will not keep still does not take the camera
//! with it: one that flickers after a walk, over the leap line and under
//! it, one that creeps and is re-seated, and one re-seated once in a
//! walk; and what that costs a walk that goes on under a flicker, or
//! starts against a leap. See "Leaps" in [`crate::pace`] and "Following"
//! in the controller's module docs.

use super::*;

/// Steps `f` at `hz` through `places`, the centres across of the targets
/// of as many frames, each of them `from` otherwise; see [`walk`].
pub(super) fn along(f: &mut ShotFramer, from: Composition, places: &[f64], hz: f64) -> Vec<Frame> {
    let dt = 1.0 / hz;
    let mut last = f.current();
    places
        .iter()
        .map(|&x| {
            let mut target = from;
            target.center.x = x;
            let crop = f.step(Some(target), dt);
            let vx = (crop.center.x - last.center.x) / dt / W;
            let vy = (crop.center.y - last.center.y) / dt / W;
            last = crop;
            Frame {
                target,
                crop,
                vx,
                vy,
            }
        })
        .collect()
}

/// The places across of a target that starts at `from` and takes the
/// next of `steps`, in crop widths, on every frame.
pub(super) fn row(from: f64, steps: impl IntoIterator<Item = f64>) -> Vec<f64> {
    let mut at = from;
    steps
        .into_iter()
        .map(|step| {
            at += step * W;
            at
        })
        .collect()
}

/// The steps of `seconds` of a walk at `speed` crop widths a second, at
/// 30 frames a second.
pub(super) fn steady(speed: f64, seconds: f64) -> impl Iterator<Item = f64> {
    std::iter::repeat_n(speed / 30.0, (seconds * 30.0).round() as usize)
}

/// The steps of `seconds` of a box that goes `size` crop widths forth on
/// one frame and back on the next, at 30 frames a second.
fn flicker(size: f64, seconds: f64) -> impl Iterator<Item = f64> {
    (0..(seconds * 30.0).round() as usize).map(move |k| if k % 2 == 0 { size } else { -size })
}

/// The steps of `seconds` of a box that creeps `size` crop widths in
/// `frames` frames and is put back on the next, at 30 frames a second.
fn creep(size: f64, frames: usize, seconds: f64) -> impl Iterator<Item = f64> {
    (0..(seconds * 30.0).round() as usize).map(move |k| {
        if k % (frames + 1) == frames {
            -size
        } else {
            size / frames as f64
        }
    })
}

/// A framer of `config` at the first of `places`, stepped through them
/// at 30 frames a second: the frames, and the framer as it ends.
pub(super) fn shown(config: FramerConfig, places: &[f64]) -> (Vec<Frame>, ShotFramer) {
    let start = at(places[0], 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    let frames = along(&mut f, start, places, 30.0);
    (frames, f)
}

/// How many of the frames from `since` on a framer of `config` shown
/// `places` is travelling to its target across.
fn travelling(config: FramerConfig, places: &[f64], since: usize) -> usize {
    let start = at(places[0], 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    let mut count = 0;
    for (k, &place) in places.iter().enumerate() {
        along(&mut f, start, &[place], 30.0);
        count += usize::from(k >= since && f.x.moving);
    }
    count
}

#[test]
fn a_box_that_flickers_after_a_walk_does_not_leave_the_camera_ahead_of_it() {
    // A walk, and then a box that leaps a tenth of the crop forth and
    // back on every frame, about a place a twentieth past the walk's
    // end. No step of that is a sample, and a pace that only leaves leaps
    // out goes on reading the walk: its camera stands 0.6 s of the walk
    // ahead of the box (0.3 of the crop from half a crop a second) for as
    // long as the flicker lasts.
    //
    // (The walk's pace, and between which parts of it the camera runs on
    // at most: with no cap on what it picks up, by default, and under
    // half the default's cap. Falling back from a pace it still carries
    // is picking up speed in the frame of its goal, and held: the default
    // camera runs on as far as the one with no cap, and under half its
    // cap a fourteenth further from the fastest pace.)
    for (speed, config, ran_on) in [
        (0.5, uncapped(), (0.25, 0.30)),
        (1.0, uncapped(), (0.28, 0.31)),
        (0.5, FramerConfig::default(), (0.25, 0.30)),
        (1.0, FramerConfig::default(), (0.28, 0.31)),
        (0.5, capped(1.25), (0.25, 0.30)),
        (1.0, capped(1.25), (0.31, 0.33)),
    ] {
        let places = row(0.15, steady(speed, 1.5).chain(flicker(0.1, 4.0)));
        let middle = places[44] + 0.05 * W;
        let (frames, f) = shown(config, &places);
        let ahead: Vec<f64> = frames
            .iter()
            .map(|x| (x.crop.center.x - middle) / W)
            .collect();
        // Every leap against the walk takes from the pace: the camera
        // runs on half as far again as past a clean stop, and is back in
        // the middle of the flicker before long.
        let most = ahead.iter().cloned().fold(0.0, f64::max);
        assert!(
            most > ran_on.0 * speed && most < ran_on.1 * speed,
            "{speed}: {most}"
        );
        for (second, within) in [(2, 0.11), (3, 0.025), (4, 0.006)] {
            let then = ahead[44 + 30 * second];
            assert!(then > 0.0 && then < within * speed, "{speed}: {then}");
        }
        assert!(f.x.carried.abs() < 1e-6, "{}", f.x.carried);
        // Which is where the camera that carries nothing comes to rest.
        let (frames, _) = shown(plain(), &places);
        let rest = (frames.last().unwrap().crop.center.x - middle) / W;
        assert!(rest.abs() < 0.005, "{speed}: {rest}");
    }
}

#[test]
fn a_box_that_flickers_under_the_leap_line_lets_the_camera_rest() {
    // After a walk, a twentieth of the crop forth and back on every
    // frame: 1.5 a second, every step a sample. Both averages swing
    // through nothing on every frame; where they agree in between, a
    // pace that reads the smaller of the two is one way on this frame
    // and the other way on the next, never slow, and its camera never
    // comes to rest.
    let places = row(0.15, steady(0.5, 1.5).chain(flicker(0.05, 4.0)));
    let start = at(places[0], 0.5, W);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    for (k, &place) in places.iter().enumerate() {
        let frame = along(&mut f, start, &[place], 30.0)[0];
        // A second after the walk the camera has let go, as the camera
        // that carries nothing has, and its spring settles.
        if k >= 44 + 33 {
            assert!(!f.x.moving, "frame {k}");
            assert_eq!(f.x.carried, 0.0, "frame {k}");
        }
        if k >= 44 + 60 {
            assert!(frame.vx.abs() < 2e-3, "frame {k}: {}", frame.vx);
        }
    }
    // Within the box's reach: it goes from the walk's end to a twentieth
    // past it.
    let rest = (f.current().center.x - places[44]) / W;
    assert!(rest > -0.03 && rest < 0.08, "{rest}");
}

#[test]
fn a_box_that_creeps_and_is_re_seated_does_not_drag_the_camera_along() {
    // A tenth of the crop forward in six frames, half a crop a second,
    // and back on the seventh, over and over. The averages read the
    // creep and never the way back: a camera carrying that stands a
    // third of the crop ahead of a box that goes nowhere.
    let places = row(0.4, creep(0.1, 6, 6.0));
    let (frames, f) = shown(FramerConfig::default(), &places);
    let ahead: Vec<f64> = frames[60..].iter().map(|x| -x.behind(1.0)).collect();
    let mean = ahead.iter().sum::<f64>() / ahead.len() as f64;
    assert!(mean > 0.0 && mean < 0.03, "{mean}");
    assert!(ahead.iter().all(|&a| a < 0.12));
    // The crop sits over the middle of the creep.
    let rest = (f.current().center.x - 0.4) / W;
    assert!((rest - 0.05).abs() < 0.01, "{rest}");
    // A slower creep, as of a tracker that slides off its subject for
    // two seconds until a look of the detector puts it back: fast enough
    // to read as a walk (0.075 and 0.05 a second, past the 0.031 a camera
    // is let go under), so that a camera that believed it would travel
    // all the time. As a whole it is none, and the camera rests as much
    // as the one that carries nothing: about half the time when the
    // creep leaves its dead zone, all the time when it does not.
    let [wide, narrow] = [0.15, 0.1].map(|size| {
        let places = row(0.4, creep(size, 60, 12.0));
        [FramerConfig::default(), plain()].map(|config| travelling(config, &places, 120))
    });
    assert!(wide[0] <= wide[1] + 6 && wide[1] < 130, "{wide:?}");
    assert!(narrow[0] <= 3 && narrow[1] > 30, "{narrow:?}");
}

#[test]
fn a_box_re_seated_in_a_walk_is_met_without_a_turn() {
    // Someone walks, and on one frame their box is put back from where
    // the walk would have had it. The leap is no sample, but the whole
    // is short of it: the pace reads less, the camera slows down to let
    // them come and does not turn. Each line: the walk's pace, how far
    // back, the slowest the camera goes, and the furthest it is ahead.
    for (speed, seat, slowest, ahead) in [
        (0.5, -0.1, 0.34, 0.082),
        (0.8, -0.1, 0.647, 0.072),
        (0.5, -0.05, 0.379, 0.032),
    ] {
        let steps = steady(speed, 2.0)
            .chain([seat + speed / 30.0])
            .chain(steady(speed, 2.0));
        let (frames, _) = shown(FramerConfig::default(), &row(0.15, steps));
        let after = &frames[60..];
        let lo = after.iter().map(|x| x.vx).fold(f64::INFINITY, f64::min);
        let hi = after.iter().map(|x| x.vx).fold(0.0, f64::max);
        assert!((lo - slowest).abs() < 0.01, "{speed} {seat}: {lo}");
        assert!(hi < speed + 0.04, "{speed} {seat}: {hi}");
        let most = after.iter().map(|x| -x.behind(1.0)).fold(0.0, f64::max);
        assert!((most - ahead).abs() < 0.005, "{speed} {seat}: {most}");
    }
    // Put ahead instead, the box is caught up with by the spring alone,
    // as a leap always was: the pace is what it was, and the camera
    // never slower than the walk.
    let steps = steady(0.5, 2.0)
        .chain([0.1 + 0.5 / 30.0])
        .chain(steady(0.5, 2.0));
    let (frames, f) = shown(FramerConfig::default(), &row(0.15, steps));
    let after = &frames[60..];
    assert!(after.iter().all(|x| x.vx > 0.5 && x.vx < 0.65));
    assert!(after[59].behind(1.0).abs() < 0.005);
    assert!((f.x.carried / W - 0.5).abs() < 1e-3);
}

#[test]
fn a_re_seat_backward_costs_a_walk_a_little_of_its_pace_for_a_while() {
    // What a leap took is given back to the pace over a second or so,
    // and the spring makes the distance good besides: two seconds after
    // a box was put a tenth back, the camera is a seventieth of the crop
    // behind it, carrying all but a fortieth of the pace.
    let steps = steady(0.5, 2.0)
        .chain([-0.1 + 0.5 / 30.0])
        .chain(steady(0.5, 2.0));
    let (frames, f) = shown(FramerConfig::default(), &row(0.15, steps));
    let behind = frames.last().unwrap().behind(1.0);
    assert!(behind > 0.008 && behind < 0.02, "{behind}");
    let carried = f.x.carried / W;
    assert!(carried > 0.483 && carried < 0.493, "{carried}");
    // A box put 0.3 back, most of the way to the crop's edge, is turned
    // round for: its place is behind the camera. The walk is picked up
    // again from nothing, and two seconds on the camera is a twentieth
    // behind.
    let steps = steady(0.3, 2.0)
        .chain([-0.3 + 0.3 / 30.0])
        .chain(steady(0.3, 2.0));
    let (frames, f) = shown(FramerConfig::default(), &row(0.15, steps));
    let lo = frames[60..].iter().map(|x| x.vx).fold(0.0, f64::min);
    assert!(lo < -0.15 && lo > -0.25, "{lo}");
    let behind = frames.last().unwrap().behind(1.0);
    assert!(behind > 0.035 && behind < 0.055, "{behind}");
    let carried = f.x.carried / W;
    assert!(carried > 0.25 && carried < 0.27, "{carried}");
}

#[test]
fn a_walk_that_goes_on_under_a_flicker_is_followed_as_by_the_plain_camera() {
    // The price of not being led on by a flicker: a walker at half a crop
    // width a second whose box is a tenth further on on every other
    // frame is, after a second or two, followed by the spring alone. At
    // its 0.4 a second the camera falls behind for as long as that goes
    // on, a second and a half later than the plain camera would.
    let trailing = |config: FramerConfig| {
        let start = at(0.1, 0.5, W);
        let mut f = ShotFramer::new(config, start, A, A);
        let (mut walker, mut behind) = (0.1, Vec::new());
        for k in 0..165 {
            walker += 0.5 * W / 30.0;
            let flick = if k >= 45 && k % 2 == 0 { 0.1 * W } else { 0.0 };
            let x = along(&mut f, start, &[walker + flick], 30.0)[0]
                .crop
                .center
                .x;
            if k >= 45 && (k - 45) % 30 == 29 {
                behind.push((walker - x) / W);
            }
        }
        (behind, f.x.carried / W)
    };
    let (behind, carried) = trailing(FramerConfig::default());
    let (plain_behind, _) = trailing(plain());
    for (k, wanted) in [0.088, 0.208, 0.292, 0.388].into_iter().enumerate() {
        assert!((behind[k] - wanted).abs() < 0.01, "{behind:?}");
        assert!(behind[k] < plain_behind[k] - 0.3, "{plain_behind:?}");
    }
    assert!(carried < 0.01, "{carried}");
}

#[test]
fn a_walk_that_starts_against_a_leap_is_picked_up_a_little_later() {
    // A standing box re-seated 0.3 crop widths to the right, and half a
    // second later its subject walks off to the left at 0.3 a second:
    // the leap is still held against the walk, and the camera is 0.04
    // further behind a second into it, and 0.03 after two. (The crop
    // behind the walker 1, 2 and 3 s into the walk.) By default that is
    // the camera with no cap on what it picks up, to the fourth decimal.
    // Under half the default's cap the camera had gone after the re-seat
    // less hard, and is 0.02 less far behind a second into the walk.
    let trailing = |config: FramerConfig, seat: f64| {
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(config, start, A, A);
        let (mut state, mut place) = (5u64, 0.5);
        let mut behind = Vec::new();
        for k in 0..136 {
            if k < 30 {
                place = 0.5 + 0.002 * W * (2.0 * draw(&mut state) - 1.0);
            } else if k < 46 {
                place = 0.5 + seat * W;
            } else {
                place -= 0.3 * W / 30.0;
            }
            let x = along(&mut f, start, &[place], 30.0)[0].crop.center.x;
            if [75, 105, 135].contains(&k) {
                behind.push((x - place) / W);
            }
        }
        behind
    };
    for (config, with) in [
        (FramerConfig::default(), [0.1115, 0.0416, 0.0134]),
        (uncapped(), [0.1115, 0.0416, 0.0134]),
        (capped(1.25), [0.0900, 0.0390, 0.0132]),
    ] {
        let (plain, seated) = (trailing(config, 0.0), trailing(config, 0.3));
        for (k, wanted) in [0.0701, 0.0111, 0.0011].into_iter().enumerate() {
            assert!((plain[k] - wanted).abs() < 2e-4, "{plain:?}");
            assert!((seated[k] - with[k]).abs() < 2e-4, "{seated:?}");
        }
    }
}

#[test]
fn no_row_of_targets_takes_the_camera_past_its_caps_or_out_of_its_picture() {
    // Targets that walk, stay for a few frames as from a slower source,
    // flicker, leap and are lost for a frame, at three frame rates. Their
    // width is the crop's, so no wall moves.
    let config = FramerConfig::default();
    let most = config.max_pan_speed + config.max_follow_speed;
    let (lo, hi) = (W / 2.0, 1.0 - W / 2.0);
    let mut state = 77u64;
    let (mut stayed, mut flickered, mut fastest) = (0, 0, 0.0f64);
    // What the crop picks up in the picture, with its subject or without.
    let pickup = config.max_pan_accel.max(WITH_A_PACE);
    let mut evenly = 0;
    for hz in [24.0, 30.0, 60.0] {
        let dt = 1.0 / hz;
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(config, start, A, A);
        let mut twin = ShotFramer::new(config, start, A, A);
        let mut target = start;
        // What the target does for the next `left` frames: it walks at
        // `v`, stays put for all but every `beat`-th frame, and flickers
        // by `flicker` forth and back.
        let (mut v, mut beat, mut flicker, mut left) = (0.0, 1usize, 0.0, 0usize);
        let mut walked = target.center.x;
        let mut last_speed = 0.0f64;
        for i in 0..8_000 {
            if left == 0 {
                left = 5 + (40.0 * draw(&mut state)) as usize;
                v = match draw(&mut state) {
                    r if r < 0.3 => 0.0,
                    _ => 3.0 * draw(&mut state) - 1.5,
                };
                beat = 1 + (4.0 * draw(&mut state) * draw(&mut state)) as usize;
                flicker = match draw(&mut state) {
                    r if r < 0.25 => 0.15 * draw(&mut state),
                    _ => 0.0,
                };
                if draw(&mut state) < 0.15 {
                    walked = lo + (hi - lo) * draw(&mut state);
                }
            }
            left -= 1;
            walked = (walked + v * W * dt).clamp(lo, hi);
            let last = target.center.x;
            if i % beat == 0 {
                let swing = if i % 2 == 0 { flicker } else { 0.0 };
                target.center.x = (walked + swing * W).clamp(lo, hi);
            }
            let shown = (draw(&mut state) >= 0.01).then_some(target);
            let (before, was) = (f.x, f.current());
            let crop = f.step(shown, dt);
            // The same targets at the same times give the same shot.
            assert_eq!(crop, twin.step(shown, dt), "frame {i}");
            // Within both caps together, and what is carried within its
            // own and changing gradually.
            let speed = (crop.center.x - was.center.x).abs() / dt / W;
            assert!(speed <= most + 1e-9, "frame {i}: {speed}");
            // From one frame to the next the crop's speed grows, the way
            // it goes, by no more than it may pick up: what a viewer
            // sees of the cap, kept to the last digits a float has for
            // it whatever the targets do (no wall moves here).
            let signed = (crop.center.x - was.center.x) / dt / W;
            let grew = (signed.abs() - (last_speed * signed.signum()).max(0.0)) / dt;
            assert!(grew <= pickup + 1e-9, "frame {i}: {grew}");
            evenly += usize::from(grew > pickup - 1e-6);
            last_speed = signed;
            assert!(f.x.carried.abs() <= config.max_follow_speed * W + 1e-12);
            let change = (f.x.carried - before.carried).abs();
            assert!(change <= PACE_SLEW * W * dt + 1e-12, "frame {i}: {change}");
            // In the picture, and the pace a number.
            assert!(crop.center.x >= lo - 1e-12 && crop.center.x <= hi + 1e-12);
            assert!(f.x.pace.get().is_finite(), "frame {i}");
            fastest = fastest.max(speed);
            stayed += usize::from(f.x.moving && target.center.x == last);
            flickered += usize::from(f.x.moving && flicker > 0.0);
        }
    }
    // The rows did what they were made for.
    assert!(fastest > 1.39, "{fastest}");
    assert!(stayed > 4_000 && flickered > 2_500, "{stayed} {flickered}");
    assert!(evenly > 300, "{evenly} frames at the cap");
}
