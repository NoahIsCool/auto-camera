//! Tests that a moving centre carries its target's pace: a steady walk, a
//! walk faster than the pan cap, the two caps, a stop, tremble, a leap, a
//! stroll and a drift, the edge of the picture, a turn, a lost subject,
//! frame rates, and the camera that carries nothing; see "Following" in
//! the controller's module docs.

use super::*;
use crate::axis::{PACE_SLEW, RELEASE_RATIO, WALL_BRAKE, WITH_A_PACE};

/// The width of the crops walked here, and so the unit of their speeds.
const W: f64 = 0.2;

/// A framer whose camera carries nothing: the camera of before.
fn plain() -> FramerConfig {
    FramerConfig {
        max_follow_speed: 0.0,
        ..FramerConfig::default()
    }
}

/// The default camera with no cap on what it picks up: where a test has
/// numbers for it beside the default's, they are the following's own, and
/// the difference is the cap's (the `starts` tests; "How hard a camera
/// starts" in the controller's module docs).
fn uncapped() -> FramerConfig {
    FramerConfig {
        max_pan_accel: 0.0,
        max_zoom_accel: 0.0,
        ..FramerConfig::default()
    }
}

/// The default camera with another cap on what its pan picks up on top of
/// a pace: half the default's (1.25) shows what that cap does by itself,
/// where the default's is as much as the camera may pick up in the
/// picture anyway.
fn capped(pan: f64) -> FramerConfig {
    FramerConfig {
        max_pan_accel: pan,
        ..FramerConfig::default()
    }
}

/// One frame of a walk: the target, the crop made of it, and the camera's
/// speed across and down since the frame before, in crop widths a second.
#[derive(Debug, Clone, Copy)]
struct Frame {
    /// The ideal crop.
    target: Composition,
    /// The framer's crop.
    crop: Composition,
    /// The camera's speed across.
    vx: f64,
    /// The camera's speed down.
    vy: f64,
}

impl Frame {
    /// How far the camera is behind its target across, in crop widths:
    /// negative when it is past it.
    fn behind(&self, direction: f64) -> f64 {
        (self.target.center.x - self.crop.center.x) / W * direction.signum()
    }
}

/// Steps `f` at `hz` for `seconds` towards a target that starts at `from`
/// and travels at `v` crop widths a second across and down. A target that
/// would leave the picture stops at its edge, as composed crops do.
fn walk(f: &mut ShotFramer, from: Composition, v: (f64, f64), seconds: f64, hz: f64) -> Vec<Frame> {
    let dt = 1.0 / hz;
    let half = from.width / 2.0;
    let mut target = from;
    let mut last = f.current();
    (0..(seconds * hz).round() as usize)
        .map(|_| {
            target.center.x = (target.center.x + v.0 * W * dt).clamp(half, 1.0 - half);
            target.center.y = (target.center.y + v.1 * W * dt).clamp(half, 1.0 - half);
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

/// The largest change of the camera's speed across from one frame of
/// `frames` to the next, in crop widths a second each second at `hz`.
fn hardest(frames: &[Frame], hz: f64) -> f64 {
    frames
        .windows(2)
        .map(|w| (w[1].vx - w[0].vx).abs() * hz)
        .fold(0.0, f64::max)
}

/// How far a plain spring of the default half-life ends a frame behind a
/// goal at one crop width a second, at `hz`; see [`crate::spring`].
fn plain_trail(hz: f64) -> f64 {
    let y = 2.0 * std::f64::consts::LN_2 / FramerConfig::default().pan_half_life;
    2.0 / y - 0.5 / hz
}

#[test]
fn a_steady_walk_is_followed_without_falling_behind() {
    for speed in [0.2, -0.2, 0.35] {
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let frames = walk(&mut f, start, (speed, 0.0), 4.0, 30.0);
        // The camera waits for the walker to leave its dead zone, and has
        // them back in the middle before long.
        let worst = frames.iter().map(|x| x.behind(speed)).fold(0.0, f64::max);
        assert!(worst > 0.08 && worst < 0.12, "{speed}: {worst}");
        for x in &frames[90..] {
            assert!(
                x.behind(speed).abs() < 0.005,
                "{speed}: {}",
                x.behind(speed)
            );
        }
        // The camera of before stays 0.63 s of the walk behind for as
        // long as the walk lasts: an eighth of the crop at a fifth of the
        // crop a second, on the side the walker is heading for.
        let mut f = ShotFramer::new(plain(), start, A, A);
        let frames = walk(&mut f, start, (speed, 0.0), 4.0, 30.0);
        let trail = speed.abs() * plain_trail(30.0);
        for x in &frames[90..] {
            assert!((x.behind(speed) - trail).abs() < 2e-3, "{speed}");
        }
    }
    assert!((0.2 * plain_trail(30.0) - 0.127).abs() < 5e-4);
}

#[test]
fn a_walk_faster_than_the_pan_cap_stays_in_its_shot() {
    // 0.7 crop widths a second, against a cap of 0.4: three crop widths
    // across the picture in a little over four seconds.
    let start = at(0.15, 0.5, W);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let frames = walk(&mut f, start, (0.7, 0.0), 4.2, 30.0);
    let worst = frames.iter().map(|x| x.behind(1.0)).fold(0.0, f64::max);
    assert!(worst < 0.25, "{worst}");
    for x in &frames[60..] {
        assert!(x.behind(1.0).abs() < 0.03, "{}", x.behind(1.0));
    }
    // The camera of before loses a crop width every 3.3 s: by the end the
    // walker is more than a whole crop ahead of their shot.
    let mut f = ShotFramer::new(plain(), start, A, A);
    let frames = walk(&mut f, start, (0.7, 0.0), 4.2, 30.0);
    assert!(frames.last().unwrap().behind(1.0) > 1.2);
    assert!(frames.iter().all(|x| x.vx <= 0.4 + 1e-9));
}

#[test]
fn a_walk_faster_than_the_follow_cap_gets_what_both_caps_allow() {
    // 1.2 a second: 1.0 is carried, 0.2 is the spring's own, trailing as a
    // spring trails a goal at 0.2. The camera that is capped in what it
    // picks up closes on the walker more gently, and has a little more
    // speed to lose by the end of this walk: a thousandth of a crop width
    // a second by default, a hundredth under half that cap. (How far the
    // camera's speed is over the walk's then: more than, and under.)
    let start = at(0.15, 0.5, W);
    for (config, over) in [
        (uncapped(), (0.004, 0.005)),
        (FramerConfig::default(), (0.005, 0.007)),
        (capped(1.25), (0.012, 0.015)),
    ] {
        let mut f = ShotFramer::new(config, start, A, A);
        let frames = walk(&mut f, start, (1.2, 0.0), 2.9, 30.0);
        let last = frames.last().unwrap();
        assert!((last.behind(1.0) - 0.2 * plain_trail(30.0)).abs() < 0.01);
        assert!(
            last.vx - 1.2 > over.0 && last.vx - 1.2 < over.1,
            "{}",
            last.vx
        );
        // Catching up, the camera travelled at both caps together and no
        // faster.
        let top = frames.iter().map(|x| x.vx).fold(0.0, f64::max);
        assert!((top - 1.4).abs() < 1e-9, "{top}");
    }
    // Past both caps nothing keeps up, as nothing did past the one.
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let frames = walk(&mut f, start, (1.9, 0.0), 2.0, 30.0);
    assert!(frames.last().unwrap().behind(1.0) > 0.5);
    assert!(frames.iter().all(|x| x.vx <= 1.4 + 1e-9));
}

#[test]
fn the_camera_never_travels_faster_than_both_caps_together() {
    // Targets that walk, stand, turn and leap, across and down, at a few
    // frame rates. Their width is the crop's, so no wall moves.
    let config = FramerConfig::default();
    let most = config.max_pan_speed + config.max_follow_speed;
    let mut state = 5u64;
    let mut fastest = 0.0f64;
    for hz in [24.0, 30.0, 60.0] {
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(config, start, A, A);
        let mut from = start;
        for _ in 0..300 {
            if draw(&mut state) < 0.2 {
                from.center.x = 0.1 + 0.8 * draw(&mut state);
                from.center.y = 0.1 + 0.8 * draw(&mut state);
            }
            let v = (4.0 * draw(&mut state) - 2.0, 4.0 * draw(&mut state) - 2.0);
            let frames = walk(&mut f, from, v, 0.1 + draw(&mut state), hz);
            for x in &frames {
                assert!(x.vx.abs() <= most + 1e-9 && x.vy.abs() <= most + 1e-9);
                fastest = fastest.max(x.vx.abs()).max(x.vy.abs());
            }
            from = frames.last().unwrap().target;
        }
    }
    assert!(fastest > most - 1e-6, "{fastest}");
}

#[test]
fn a_stop_is_overshot_by_what_the_camera_needs_to_stop_and_settled() {
    // Someone who stands still within one frame: the pace is let go of
    // in about a tenth of a second, and what is carried falls by
    // `PACE_SLEW` a second at most, so the camera runs on, further the
    // faster it went, and comes back. From a stroll that is less than the
    // 0.08 it lets a subject sway without moving; from the fastest pace
    // it carries, a fifth of the crop. Each line: the pace walked at, how
    // far the camera runs on, and how hard it slows at most (never as
    // hard as `PACE_SLEW`: the reading is let go of gradually too).
    for (speed, ran_on, slowing) in [
        (0.3, 0.055, 1.0),
        (0.6, 0.110, 2.0),
        (0.8, 0.151, 2.8),
        (1.0, 0.198, 3.5),
    ] {
        let start = at(0.15, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let walked = walk(&mut f, start, (speed, 0.0), 3.0, 30.0);
        let stop = walked.last().unwrap().target;
        assert!(walked.last().unwrap().behind(1.0).abs() < 0.005, "{speed}");
        let frames = walk(&mut f, stop, (0.0, 0.0), 4.0, 30.0);
        let past = frames.iter().map(|x| -x.behind(1.0)).fold(0.0, f64::max);
        assert!((past - ran_on).abs() < 0.005, "{speed}: {past}");
        // Never further than the walk of 0.15 s and the way it takes to
        // lose the pace at `PACE_SLEW`.
        assert!(past < 0.15 * speed + speed * speed / (2.0 * PACE_SLEW));
        let hard = hardest(&frames, 30.0);
        assert!((hard - slowing).abs() < 0.1, "{speed}: {hard}");
        assert!(hard < PACE_SLEW);
        // It comes to rest, within a quarter of the dead zone as ever.
        assert!(!f.x.moving && f.x.carried == 0.0, "{speed}");
        let last = frames.last().unwrap();
        assert!(last.behind(1.0).abs() < 0.08 * RELEASE_RATIO && last.vx.abs() < 1e-3);
    }
}

#[test]
fn tremble_keeps_a_static_shot() {
    // A standing subject's box trembles three thousandths of the crop
    // either way, every frame, across and down. Read as a speed that is a
    // stroll; the shot does not move for it, and carries nothing.
    let start = at(0.5, 0.5, W);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let mut state = 9u64;
    for _ in 0..600 {
        let mut target = start;
        target.center.x += 0.003 * W * (2.0 * draw(&mut state) - 1.0);
        target.center.y += 0.003 * W * (2.0 * draw(&mut state) - 1.0);
        assert_eq!(f.step(Some(target), 1.0 / 30.0), start);
        assert_eq!((f.x.carried, f.y.carried), (0.0, 0.0));
    }
}

#[test]
fn a_leap_is_reframed_as_before_and_not_chased() {
    // A box re-seated within one frame, then still: a place to go to at
    // the camera's own pace. Every crop on the way is the plain camera's,
    // to the last bit, from the smallest leap that leaves the dead zone
    // (0.085 crop widths in a thirtieth of a second, 2.5 a second) up.
    for leap in [0.085, 0.13, 0.3] {
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let mut p = ShotFramer::new(plain(), start, A, A);
        walk(&mut f, start, (0.0, 0.0), 1.0, 30.0);
        walk(&mut p, start, (0.0, 0.0), 1.0, 30.0);
        let landed = at(0.5 + leap * W, 0.5, W);
        let (a, b) = (
            walk(&mut f, landed, (0.0, 0.0), 4.0, 30.0),
            walk(&mut p, landed, (0.0, 0.0), 4.0, 30.0),
        );
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.crop, y.crop, "{leap}");
        }
        assert!(a.iter().any(|x| x.vx > 0.01), "{leap}");
        assert!(a.iter().all(|x| x.vx <= 0.4 + 1e-9), "{leap}");
        assert!(a.last().unwrap().behind(1.0).abs() < 0.08 * RELEASE_RATIO);
    }
}

/// Frames 10 s to 40 s of a walk across at `v` crop widths a second, shot
/// at 30 frames a second by a framer with `config` that rested on the
/// walker's first place: after the walk out of the dead zone, before the
/// edge of the picture.
fn long_walk(v: f64, config: FramerConfig) -> Vec<Frame> {
    let start = at(0.3, 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    walk(&mut f, start, (v, 0.0), 40.0, 30.0).split_off(300)
}

/// How many of `frames` the camera stood on (slower across than 0.002
/// crop widths a second), and how many times it started to move.
fn stands(frames: &[Frame]) -> (usize, usize) {
    let still = |x: &Frame| x.vx.abs() < 0.002;
    let starts = frames.windows(2).filter(|w| still(&w[0]) && !still(&w[1]));
    (frames.iter().filter(|x| still(x)).count(), starts.count())
}

#[test]
fn a_stroll_is_stayed_with_and_a_drift_is_followed_in_steps() {
    // The line between the two is the pace a spring alone trails by a
    // quarter of the dead zone, 0.031 crop widths a second. Whoever
    // strolls faster is met and stayed with: on no frame is the camera
    // slower or faster than they are, or anywhere but on them.
    for v in [0.035, 0.04, 0.06] {
        let frames = long_walk(v, FramerConfig::default());
        assert!(frames.iter().all(|x| (x.vx - v).abs() < 1e-3 * v), "{v}");
        assert!(frames.iter().all(|x| x.behind(1.0).abs() < 1e-3), "{v}");
    }
    // A drift slower than that is followed as it always was, in steps:
    // the camera stands most of the time, a dead zone behind at most, and
    // moves up a few times in the half minute.
    for v in [0.01, 0.02] {
        let frames = long_walk(v, FramerConfig::default());
        let (still, starts) = stands(&frames);
        assert!(still * 2 > frames.len(), "{v}: {still}");
        assert!((3..=8).contains(&starts), "{v}: {starts}");
        let behind = frames.iter().map(|x| x.behind(1.0)).fold(0.0, f64::max);
        assert!(behind > 0.07 && behind < 0.085, "{v}: {behind}");
    }
}

#[test]
fn a_camera_that_may_carry_little_still_does_not_stop_behind_a_walker() {
    // It is the walker's pace that keeps a camera from coming to rest, not
    // what the camera may carry of it. Carrying a quarter of a stroll, it
    // trails the walker by less than the quarter of the dead zone (0.02)
    // inside which a camera rests on someone who stands, and goes on at
    // their pace.
    let config = FramerConfig {
        max_follow_speed: 0.01,
        ..FramerConfig::default()
    };
    let frames = long_walk(0.04, config);
    assert_eq!(stands(&frames), (0, 0));
    assert!(frames.iter().all(|x| (x.vx - 0.04).abs() < 1e-4));
    let behind = frames.iter().map(|x| x.behind(1.0)).fold(0.0, f64::max);
    assert!(behind > 0.018 && behind < 0.02, "{behind}");
}

#[test]
fn pacing_back_and_forth_is_followed_without_a_lurch() {
    // Three seconds one way, three the other, at 0.3 crop widths a second.
    let start = at(0.5, 0.5, W);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let mut from = start;
    let mut all = Vec::new();
    for leg in 0..8 {
        let speed = if leg % 2 == 0 { 0.3 } else { -0.3 };
        let frames = walk(&mut f, from, (speed, 0.0), 3.0, 30.0);
        from = frames.last().unwrap().target;
        // At each turn the camera runs on, then comes after: never as far
        // off as the plain camera is all the way (0.19).
        for x in &frames {
            assert!(x.behind(speed).abs() < 0.16, "{}", x.behind(speed));
        }
        assert!(frames.last().unwrap().behind(speed).abs() < 0.02);
        all.extend(frames);
    }
    assert!(hardest(&all, 30.0) < 2.0, "{}", hardest(&all, 30.0));
    assert!((0.3 * plain_trail(30.0) - 0.19).abs() < 1e-3);
}

#[test]
fn a_diagonal_walk_is_followed_on_both_axes() {
    for v in [(0.25, 0.15), (0.0, -0.2), (-0.3, 0.2)] {
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let frames = walk(&mut f, start, v, 4.0, 30.0);
        let last = frames.last().unwrap();
        let off = (
            (last.target.center.x - last.crop.center.x) / W,
            (last.target.center.y - last.crop.center.y) / W,
        );
        assert!(off.0.abs() < 0.005 && off.1.abs() < 0.005, "{v:?}: {off:?}");
        assert!((last.vx - v.0).abs() < 0.01 && (last.vy - v.1).abs() < 0.01);
    }
}

#[test]
fn a_crop_of_another_shape_follows_down_in_crop_widths_too() {
    // A square output cut from a 16:9 picture: a crop a tenth of the
    // picture wide is 0.178 of it high. The pan cap and what is carried
    // are in crop widths a second on both axes (a tenth of the picture's
    // height a second, down, for each crop width a second); only the dead
    // zone down is a share of the crop's height.
    let (wide, ratio) = (0.1, 16.0 / 9.0);
    let config = FramerConfig::default();
    let down = |v: f64, seconds: f64| {
        let start = at(0.5, 0.15, wide);
        let mut f = ShotFramer::new(config, start, A, 1.0);
        let (mut target, mut last) = (start, start);
        let frames: Vec<(f64, f64)> = (0..(seconds * 30.0) as usize)
            .map(|_| {
                target.center.y += v * wide / 30.0;
                let crop = f.step(Some(target), 1.0 / 30.0);
                let speed = (crop.center.y - last.center.y) * 30.0 / wide;
                last = crop;
                (speed, (target.center.y - crop.center.y) / wide)
            })
            .collect();
        (frames, f)
    };
    // A walk down at half a crop width a second is stayed with.
    let (frames, _) = down(0.5, 4.0);
    let (speed, behind) = *frames.last().unwrap();
    assert!(
        (speed - 0.5).abs() < 1e-3 && behind.abs() < 0.005,
        "{speed} {behind}"
    );
    // One faster than both caps together is followed at the two caps,
    // counted in crop widths.
    let most = config.max_pan_speed + config.max_follow_speed;
    let (frames, _) = down(1.6, 4.0);
    let fastest = frames.iter().map(|x| x.0).fold(0.0, f64::max);
    assert!((fastest - most).abs() < 1e-6, "{fastest}");
    // A step down inside the dead zone, 0.05 of the crop's height, moves
    // nothing; the same step would have left a dead zone counted in the
    // crop's width.
    let step = 0.8 * config.dead_zone_y * wide * ratio;
    assert!(step > config.dead_zone_y * wide);
    let start = at(0.5, 0.5, wide);
    let mut f = ShotFramer::new(config, start, A, 1.0);
    let mut target = start;
    target.center.y += step;
    for _ in 0..90 {
        assert_eq!(f.step(Some(target), 1.0 / 30.0).center, start.center);
    }
    target.center.y = start.center.y + 1.2 * config.dead_zone_y * wide * ratio;
    assert_ne!(f.step(Some(target), 1.0 / 30.0).center, start.center);
}

#[test]
fn following_gives_the_same_shot_at_any_frame_rate() {
    let at_the_end = |hz: f64| {
        let start = at(0.3, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let frames = walk(&mut f, start, (0.3, 0.0), 1.5, hz);
        frames.last().unwrap().crop.center.x
    };
    // Still catching up after a second and a half; frame rates differ by
    // the frame on which the dead zone was left.
    for hz in [24.0, 60.0, 120.0] {
        assert!(
            ((at_the_end(hz) - at_the_end(30.0)) / W).abs() < 3e-3,
            "{hz}"
        );
    }
}

#[test]
fn a_camera_that_carries_nothing_is_the_camera_of_before() {
    // No follow speed, or none that is a positive number: the pan cap is
    // the cap, a walk is trailed as a plain spring trails it, and the
    // three cameras agree to the last bit.
    let start = at(0.3, 0.5, W);
    let paths: Vec<Vec<Frame>> = [0.0, -1.0, f64::NAN]
        .into_iter()
        .map(|none| {
            let config = FramerConfig {
                max_follow_speed: none,
                ..FramerConfig::default()
            };
            let mut f = ShotFramer::new(config, start, A, A);
            let mut frames = walk(&mut f, start, (0.3, 0.0), 3.0, 30.0);
            frames.extend(walk(&mut f, at(0.8, 0.3, W), (0.0, 0.0), 3.0, 30.0));
            assert_eq!((f.x.carried, f.y.carried), (0.0, 0.0));
            frames
        })
        .collect();
    for x in &paths[0] {
        assert!(x.vx.abs() <= 0.4 + 1e-9 && x.vy.abs() <= 0.4 + 1e-9);
    }
    let walked = paths[0][89];
    assert!((walked.behind(1.0) - 0.3 * plain_trail(30.0)).abs() < 2e-3);
    for other in &paths[1..] {
        for (x, y) in paths[0].iter().zip(other) {
            assert_eq!(x.crop, y.crop);
        }
    }
}

#[test]
fn what_is_carried_changes_gradually_and_a_wall_is_never_come_upon_at_speed() {
    // Over walks, stops, leaps and losses near and far from the edges of
    // the picture: the pace handed to each spring is within its cap and
    // changes by at most the slew, and no step toward an edge ends nearer
    // to it than leaves room to stop.
    let config = FramerConfig::default();
    let mut state = 21u64;
    let start = at(0.5, 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    let dt = 1.0 / 30.0;
    let half = W / 2.0;
    let brake = WALL_BRAKE * W;
    let mut target = start;
    let (mut v, mut eased, mut slewed, mut arrived) = ((0.0, 0.0), 0, 0, 0);
    for i in 0..20_000 {
        if i % 20 == 0 {
            v = (3.0 * draw(&mut state) - 1.5, 3.0 * draw(&mut state) - 1.5);
            if draw(&mut state) < 0.3 {
                v = (0.0, 0.0);
            }
            if draw(&mut state) < 0.2 {
                target.center.x = half + (1.0 - W) * draw(&mut state);
            }
        }
        target.center.x = (target.center.x + v.0 * W * dt).clamp(half, 1.0 - half);
        target.center.y = (target.center.y + v.1 * W * dt).clamp(half, 1.0 - half);
        let before = (f.x, f.y);
        f.step((i % 97 != 0).then_some(target), dt);
        for (was, now) in [(before.0, f.x), (before.1, f.y)] {
            assert!(now.carried.abs() <= config.max_follow_speed * W + 1e-12);
            let change = (now.carried - was.carried).abs();
            assert!(change <= PACE_SLEW * W * dt + 1e-12, "frame {i}: {change}");
            slewed += usize::from(change > PACE_SLEW * W * dt - 1e-12);
            // The room to the wall the spring went toward, before and after.
            let (from, to) = (was.spring.value, now.spring.value);
            let (room, left) = if to > from {
                (1.0 - half - from, 1.0 - half - to)
            } else {
                (from - half, to - half)
            };
            let time = (2.0 * room / brake).sqrt();
            if to != from && dt < time {
                let least = brake * (time - dt) * (time - dt) / 2.0;
                assert!(left >= least - 1e-12, "frame {i}: {left} of {least}");
                eased += usize::from(left < least + 1e-12);
            } else if to != from && left == 0.0 {
                arrived += 1;
            }
        }
    }
    assert!(
        eased > 100 && slewed > 200 && arrived > 5,
        "{eased} {slewed} {arrived}"
    );
}

mod edge;
mod lost;
mod noise;
mod slow;
