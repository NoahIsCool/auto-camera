//! A camera that follows, at the edges of the picture: it is slowed
//! before a wall it would be stopped by ([`Room::ease`](crate::axis::Room)),
//! whether a walker's pace or a reframe takes it there, and rides a wall
//! it is on like the camera that carries nothing.

use super::*;

#[test]
fn a_shot_made_on_the_edges_rides_them_from_its_first_step() {
    // A crop as large as the picture is on all four walls. Zooming in
    // toward a corner its centres press on two of them, which give way at
    // the zoom's pace: there is no approach to ease, and every crop on
    // the way is the plain camera's, to the last bit.
    let (from, to) = (at(0.5, 0.5, 1.0), at(0.875, 0.875, 0.25));
    let mut f = ShotFramer::new(FramerConfig::default(), from, A, A);
    let mut p = ShotFramer::new(plain(), from, A, A);
    for frame in 0..900 {
        let (a, b) = (f.step(Some(to), 1.0 / 60.0), p.step(Some(to), 1.0 / 60.0));
        assert_eq!(a, b, "frame {frame}");
    }
    let end = f.current();
    assert!((end.center.x - 0.875).abs() < 1e-6 && (end.center.y - 0.875).abs() < 1e-6);
}

#[test]
fn a_walker_reaching_the_edge_of_the_picture_is_slowed_to_a_stop_there() {
    // The ideal crop of someone walking out of the picture stops dead at
    // its edge, at walking pace, and the camera is right behind it. The
    // wall alone would stop it within one frame (15 crop widths a second
    // each second at this pace and 30 frames a second, twice that at 60).
    // It slows down by two a second each second instead, whatever the
    // frame rate, loses a sixtieth of the crop on its subject doing so,
    // and stops on the edge exactly.
    for hz in [30.0, 60.0, 120.0] {
        let start = at(0.5, 0.5, W);
        let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
        let frames = walk(&mut f, start, (0.5, 0.0), 7.0, hz);
        // The target is on the edge after four seconds.
        let near = &frames[(3.0 * hz) as usize..];
        let hard = hardest(near, hz);
        assert!((hard - WALL_BRAKE).abs() < 1e-6, "{hz}: {hard}");
        let behind = near.iter().map(|x| x.behind(1.0)).fold(0.0, f64::max);
        assert!(
            (behind - 0.5 * 0.5 / (8.0 * WALL_BRAKE)).abs() < 2e-3,
            "{hz}: {behind}"
        );
        for x in &frames {
            assert!(x.crop.rect(A, A).right() <= 1.0 + 1e-12);
            assert!(x.vx >= 0.0);
        }
        let last = frames.last().unwrap();
        assert_eq!((last.crop.center.x, last.vx), (0.9, 0.0), "{hz}");
        assert!(!f.x.moving && f.x.carried == 0.0);
    }
}

#[test]
fn someone_who_stops_short_of_the_edge_is_not_run_past_into_it() {
    // A stop from a brisk walk is overshot by a tenth of the crop. With
    // less room than that to the edge, the camera is slowed on its way
    // there instead of being stopped by the wall.
    let start = at(0.3, 0.5, W);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, A);
    let walked = walk(&mut f, start, (0.6, 0.0), (0.89 - 0.3) / (0.6 * W), 60.0);
    let stop = walked.last().unwrap().target;
    assert!((stop.center.x - 0.89).abs() < 1e-9);
    let frames = walk(&mut f, stop, (0.0, 0.0), 3.0, 60.0);
    let past = frames.iter().map(|x| -x.behind(1.0)).fold(0.0, f64::max);
    assert!(past > 0.04 && past <= 0.05 + 1e-9, "{past}");
    assert!(
        hardest(&frames, 60.0) < WALL_BRAKE + 1.0,
        "{}",
        hardest(&frames, 60.0)
    );
    assert!(frames.last().unwrap().behind(1.0).abs() < 0.08 * RELEASE_RATIO);
}

/// The hardest the camera's speed across is lost from one frame to the
/// next, in crop widths a second each second and whichever way it pans,
/// while a framer made at `from` reframes to `to` for 15 seconds at `hz`;
/// and whether the crop ends on `to`.
fn hardest_stop(config: FramerConfig, from: Composition, to: Composition, hz: f64) -> (f64, bool) {
    let dt = 1.0 / hz;
    let mut f = ShotFramer::new(config, from, 16.0 / 9.0, 16.0 / 9.0);
    let (mut last, mut speed, mut hardest) = (f.current(), 0.0_f64, 0.0_f64);
    for _ in 0..(15.0 * hz) as usize {
        let crop = f.step(Some(to), dt);
        let width = (crop.width * last.width).sqrt();
        let now = (crop.center.x - last.center.x) / dt / width;
        hardest = hardest.max((speed.abs() - now.abs()) * hz);
        (last, speed) = (crop, now);
    }
    let there = (last.center.x - to.center.x).abs() < 1e-6 && (last.width - to.width).abs() < 1e-6;
    (hardest, there)
}

#[test]
fn a_reframe_that_reaches_an_edge_is_slowed_before_it_and_not_stopped_by_it() {
    // From a loose crop to a tight one that hugs the right edge: the pan
    // is where the tight crop belongs long before the zoom has made the
    // crop tight, and comes upon the wall at its speed cap (0.4), the wall
    // giving way at the zoom's pace (0.125).
    // The same to the left edge, mirrored: a wall that gives way the
    // other way.
    for (from, to) in [
        (at(0.45, 0.5, 0.9), at(0.9, 0.5, 0.2)),
        (at(0.55, 0.5, 0.9), at(0.1, 0.5, 0.2)),
    ] {
        for hz in [30.0, 60.0, 120.0] {
            // The camera that carries nothing loses the difference within
            // a frame or two: the faster the frames, the harder.
            let (stopped, there) = hardest_stop(plain(), from, to, hz);
            assert!(there, "{hz}");
            assert!(stopped > 0.1 * hz, "{hz}: {stopped}");
            // The camera that follows is slowed to the wall's pace on its
            // way in, by its brake and no harder, whatever the frame rate.
            let (eased, there) = hardest_stop(FramerConfig::default(), from, to, hz);
            assert!(there, "{hz}");
            assert!(
                eased > 0.9 * WALL_BRAKE && eased < 1.1 * WALL_BRAKE,
                "{hz} to {}: {eased}",
                to.center.x
            );
        }
    }
}
