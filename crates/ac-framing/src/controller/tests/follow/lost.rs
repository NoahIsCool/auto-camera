//! A camera that follows, when its subject is no longer seen: it glides
//! to a stop along their way and does not go back to where they were.

use super::*;

#[test]
fn a_camera_at_full_pace_that_loses_its_subject_glides_to_a_stop() {
    // What it carried, a whole crop width a second, is taken away at the
    // slew and no faster. The camera's speed never falls harder than
    // that, and it never turns back: it comes to rest a quarter of a crop
    // width past the place its subject was last seen at, at any frame
    // rate.
    for hz in [30.0, 60.0, 120.0] {
        let start = at(0.2, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let frames = walk(&mut f, start, (1.0, 0.0), 2.0, hz);
        let seen = frames.last().unwrap().target.center.x;
        let mut speed = frames.last().unwrap().vx;
        assert!(speed > 1.0 && speed < 1.4, "{hz}: {speed}");
        let (mut last, mut hardest) = (f.current(), 0.0_f64);
        for _ in 0..(4.0 * hz) as usize {
            let crop = f.step(None, 1.0 / hz);
            let now = (crop.center.x - last.center.x) * hz / W;
            assert!(now > -1e-9, "{hz}: {now}");
            hardest = hardest.max((speed - now) * hz);
            (last, speed) = (crop, now);
        }
        assert!((hardest - PACE_SLEW).abs() < 0.05, "{hz}: {hardest}");
        assert!(speed < 1e-3, "{hz}: {speed}");
        let past = (last.center.x - seen) / W;
        assert!(past > 0.22 && past < 0.245, "{hz}: {past}");
    }
}

#[test]
fn a_subject_lost_on_the_way_is_not_gone_back_for() {
    // Lost at a walk, the camera has its own speed to lose: it glides on
    // a twentieth of the crop past the place they were last seen at, and
    // stays there. It does not turn round.
    let start = at(0.3, 0.5, W);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let seen = walk(&mut f, start, (0.3, 0.0), 3.0, 30.0)
        .last()
        .unwrap()
        .target;
    let dt = 1.0 / 30.0;
    let mut last = f.current();
    for i in 0..120 {
        let crop = f.step(None, dt);
        let speed = (crop.center.x - last.center.x) / dt / W;
        assert!(speed > -1e-9, "frame {i}: {speed}");
        // What was carried is let go of within a tenth of a second.
        assert!(i < 3 || f.x.carried == 0.0, "frame {i}: {}", f.x.carried);
        if i == 119 {
            assert!(speed < 1e-3, "{speed}");
        }
        last = crop;
    }
    let past = (last.center.x - seen.center.x) / W;
    assert!(past > 0.04 && past < 0.055, "{past}");
    assert!(!f.x.moving && f.x.goal == last.center.x);
    // Seen again elsewhere, they are a first sight: the step from where
    // they were lost is no pace.
    let again = at(seen.center.x + 0.5 * W, 0.5, W);
    f.step(Some(again), dt);
    assert_eq!(f.x.carried, 0.0);
    assert!(f.x.moving && f.x.goal == again.center.x);
}

#[test]
fn a_subject_lost_behind_the_camera_s_goal_is_gone_to_and_no_further() {
    // A camera that carries nothing trails its walker. When it loses
    // them it goes on to where they were last seen, as it always did, and
    // rests there: nothing takes its goal along.
    let start = at(0.3, 0.5, W);
    let mut f = ShotFramer::new(plain(), start, A, A);
    let seen = walk(&mut f, start, (0.3, 0.0), 3.0, 30.0)
        .last()
        .unwrap()
        .target;
    let behind = (seen.center.x - f.current().center.x) / W;
    assert!(behind > 0.15, "{behind}");
    for _ in 0..240 {
        f.step(None, 1.0 / 30.0);
        assert_eq!(f.x.goal, seen.center.x);
    }
    assert!((f.current().center.x - seen.center.x).abs() / W < 1e-3);
    // And a camera that follows, lost while it is still catching up at a
    // walk's start, first closes on the place and then glides past it.
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let frames = walk(&mut f, start, (0.5, 0.0), 0.5, 30.0);
    let seen = frames.last().unwrap().target;
    let behind = frames.last().unwrap().behind(1.0);
    assert!(behind > 0.1, "{behind}");
    let mut last = f.current();
    for i in 0..240 {
        let crop = f.step(None, 1.0 / 30.0);
        assert!(crop.center.x >= last.center.x, "frame {i}");
        last = crop;
    }
    let past = (last.center.x - seen.center.x) / W;
    assert!(past > 0.0 && past < 0.1, "{past}");
}

#[test]
fn a_last_sight_behind_a_camera_on_the_move_is_turned_round_for() {
    // Someone walks to the right, and on the last frame they are seen
    // their box is re-seated 0.3 crop widths to the left of the camera.
    // That place was not passed: the camera slows down, turns and goes
    // to it, as a camera that carries nothing does.
    //
    // The re-seat itself takes from the pace: a leap of 0.3 against it
    // leaves less than half of it read, so what is carried has fallen for
    // a frame already when they are lost.
    let slowed = 0.5 - PACE_SLEW / 30.0;
    for (config, v) in [(FramerConfig::default(), slowed), (plain(), 0.0)] {
        let coast = v * v / (2.0 * PACE_SLEW);
        let start = at(0.3, 0.5, W);
        let mut f = ShotFramer::new(config, start, A, A);
        walk(&mut f, start, (0.5, 0.0), 2.0, 30.0);
        let seen = at(f.current().center.x - 0.3 * W, 0.5, W);
        f.step(Some(seen), 1.0 / 30.0);
        let (mut right, mut left) = (f64::NEG_INFINITY, f64::INFINITY);
        for _ in 0..240 {
            let x = f.step(None, 1.0 / 30.0).center.x;
            (right, left) = (right.max(x), left.min(x));
        }
        // The place itself goes on at the pace still carried when they
        // were lost (`v * v / (2 * slew)`, less the frames' rounding), and
        // no further: the camera never passed it.
        let goal = (f.x.goal - seen.center.x) / W;
        assert!(goal >= 0.0 && goal <= coast, "{goal}");
        assert!(goal >= coast - v / 30.0, "{goal}");
        // The camera ran on a little, came back all the way and did not
        // pass the place by more than a hair.
        let end = f.current().center.x;
        assert!((right - seen.center.x) / W > 0.3, "{right}");
        assert!((end - f.x.goal).abs() / W < 2e-3, "{end}");
        assert!((left - f.x.goal) / W > -2e-3, "{left}");
    }
}
