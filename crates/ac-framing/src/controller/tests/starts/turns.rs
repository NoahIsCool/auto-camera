//! Tests for what the caps on a camera's starts cost and keep, through
//! the framer: shots sent and walked the other way round are the mirror
//! image; someone who walks off is followed as without a cap up to a
//! brisk walk; someone who turns round at a run is followed a little
//! worse and someone who paces is not, until their pacing asks more than
//! the cap;
//! and a camera whose springs snap is started evenly too, and arrives.
//! The numbers are measured, and stated for the camera with no cap, the
//! default one and one under half the default's cap.

use super::*;

/// The width of the crops walked here, and so the unit of their speeds.
const W: f64 = 0.2;

/// The three cameras a cost is stated for: with no cap on what it picks
/// up, the default, and under half the default's cap on the pan.
fn cameras() -> [FramerConfig; 3] {
    [
        picking_up(0.0, 0.0),
        FramerConfig::default(),
        picking_up(1.25, 0.8),
    ]
}

/// Where a shot of `config` is framed across while its target is shown at
/// `places`, one a frame at `hz`, starting on the first of them.
fn through(config: FramerConfig, places: &[f64], hz: f64) -> Vec<f64> {
    let start = at(places[0], 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    places
        .iter()
        .map(|&x| {
            let mut target = start;
            target.center.x = x;
            f.step(Some(target), 1.0 / hz).center.x
        })
        .collect()
}

/// The furthest the shot of `config` is from `places` from the frame
/// `since` on, in crop widths, and for how many frames it is more than a
/// quarter of a crop off.
fn off(config: FramerConfig, places: &[f64], since: usize) -> (f64, usize) {
    let crops = through(config, places, 30.0);
    let off = crops.iter().zip(places).skip(since);
    let off: Vec<f64> = off.map(|(x, p)| ((p - x) / W).abs()).collect();
    (
        off.iter().cloned().fold(0.0, f64::max),
        off.iter().filter(|e| **e > 0.25).count(),
    )
}

#[test]
fn sent_and_walked_the_other_way_round_a_shot_is_the_mirror_image() {
    // A subject who walks off across and down, whose box is seated anew
    // ahead of them and later behind, who is lost for some frames, turns
    // round, and is zoomed out on: shown that and its mirror image (left
    // for right, up for down), two framers frame mirror images, under
    // every setting of the caps.
    let mut state = 41u64;
    for config in cameras().into_iter().chain([picking_up(0.6, 0.3)]) {
        let (mut here, mut there) = (at(0.25, 0.3, W), at(0.75, 0.7, W));
        let mut f = ShotFramer::new(config, here, A, A);
        let mut g = ShotFramer::new(config, there, A, A);
        let (mut vx, mut vy) = (0.0, 0.0);
        let mut moved = 0.0f64;
        for frame in 0..900 {
            // Now and then: another walk, a leap, another width.
            if frame % 45 == 0 {
                vx = 2.4 * draw(&mut state) - 1.0;
                vy = 1.2 * draw(&mut state) - 0.5;
            }
            let (mut dx, mut dy) = (vx * W / 30.0, vy * W / 30.0);
            if frame % 70 == 20 {
                dx += (draw(&mut state) - 0.4) * W;
                dy += (draw(&mut state) - 0.5) * 0.5 * W;
            }
            if frame % 200 == 150 {
                let width = 0.15 + 0.2 * draw(&mut state);
                (here.width, there.width) = (width, width);
            }
            let half = here.width / 2.0;
            here.center.x = (here.center.x + dx).clamp(half, 1.0 - half);
            here.center.y = (here.center.y + dy).clamp(half, 1.0 - half);
            there.center.x = 1.0 - here.center.x;
            there.center.y = 1.0 - here.center.y;
            let seen = frame % 90 < 84;
            let dt = if frame % 50 == 7 { 0.3 } else { 1.0 / 30.0 };
            let was = f.current();
            let a = f.step(seen.then_some(here), dt);
            let b = g.step(seen.then_some(there), dt);
            let case = format!("frame {frame}: {a:?} against {b:?}");
            assert!((a.center.x + b.center.x - 1.0).abs() < 1e-9, "{case}");
            assert!((a.center.y + b.center.y - 1.0).abs() < 1e-9, "{case}");
            assert!((a.width - b.width).abs() < 1e-9, "{case}");
            moved += (a.center.x - was.center.x).abs() + (a.center.y - was.center.y).abs();
        }
        // The shot was sent about, both ways on both axes.
        assert!(moved > 3.0, "{moved}");
    }
}

#[test]
fn someone_who_walks_off_is_followed_as_without_a_cap_up_to_a_brisk_walk() {
    // At rest on someone who is off at once, for two and a half seconds.
    // Coming up to their pace asks 2.5 crop widths a second each second
    // of a camera at the fastest pace carried and less below it, so at up
    // to 0.8 crop widths a second the default camera is the one without a
    // cap, to the last bit. Behind someone faster it has ground to make
    // good while they still pull away, and the even catching up lets them
    // a little further: 0.006 of the crop at the fastest pace carried,
    // and 0.024 behind a run past it. (Their pace; how far they are from
    // the middle of their shot at worst, without a cap, by default and
    // under half the default's cap.)
    for (walk, worst) in [
        (0.3, [0.1059, 0.1059, 0.1059]),
        (0.5, [0.1501, 0.1501, 0.1501]),
        (0.8, [0.2223, 0.2223, 0.2289]),
        (0.9, [0.2509, 0.2509, 0.2628]),
        (1.0, [0.2798, 0.2856, 0.3027]),
        (1.2, [0.3263, 0.3500, 0.3743]),
    ] {
        for way in [1.0, -1.0] {
            let places: Vec<f64> = (0..76)
                .map(|k| 0.5 - way * 0.35 + way * walk * W * f64::from(k) / 30.0)
                .collect();
            let case = format!("{walk} {way}");
            let free = through(picking_up(0.0, 0.0), &places, 30.0);
            let default = through(FramerConfig::default(), &places, 30.0);
            assert_eq!(default == free, walk < 0.85, "{case}");
            for (config, wanted) in cameras().into_iter().zip(worst) {
                let (most, _) = off(config, &places, 0);
                assert!((most - wanted).abs() < 2e-4, "{case}: {most}");
            }
        }
    }
}

#[test]
fn someone_who_turns_round_at_a_run_is_followed_a_little_worse() {
    // Three seconds one way and straight back, at once or after standing
    // for half a second. The pace the camera carries turns round at four
    // crop widths a second each second, and the camera picks up 2.5 the
    // new way in the picture: more than a walk asks when it turns, so up
    // to 0.6 crop widths a second the default camera is the one without a
    // cap, to the last bit, and to the fourth decimal it is that behind
    // anyone who stands before they come back. Behind someone who turns
    // at once and faster, it is
    // further from the middle of their shot at worst: by 0.04 of the crop
    // at 0.8 a second, and by 0.09 at the fastest pace carried, where
    // they are outside a quarter of the crop for a quarter of a second
    // longer. (The walk, and the stand; how far the subject is from the
    // middle at worst after the turn, without a cap, by default and under
    // half the default's cap, and for how many frames more than a quarter
    // of the crop by default.)
    for (walk, stand, worst, frames) in [
        (0.3, 0, [0.1461, 0.1461, 0.1461], 0),
        (0.5, 0, [0.2511, 0.2511, 0.2676], 3),
        (0.6, 0, [0.3064, 0.3064, 0.3410], 18),
        (0.8, 0, [0.4217, 0.4572, 0.4997], 35),
        (1.0, 0, [0.5449, 0.6332, 0.6705], 52),
        (0.8, 15, [0.3097, 0.3097, 0.3514], 19),
        (1.0, 15, [0.39265, 0.39265, 0.4882], 29),
    ] {
        for way in [1.0, -1.0] {
            let mut x = 0.5 - 1.75 * walk * W * way;
            let mut places = vec![x];
            for k in 0..180 + stand {
                let step = match k {
                    k if k < 90 => 1.0,
                    k if k < 90 + stand => 0.0,
                    _ => -1.0,
                };
                x += step * way * walk * W / 30.0;
                places.push(x);
            }
            let case = format!("{walk} {stand} {way}");
            let free = through(picking_up(0.0, 0.0), &places, 30.0);
            let default = through(FramerConfig::default(), &places, 30.0);
            // (After a stand the two differ in the fifth decimal.)
            assert_eq!(default == free, walk < 0.7 && stand == 0, "{case}");
            for (config, wanted) in cameras().into_iter().zip(worst) {
                let (most, _) = off(config, &places, 91);
                assert!((most - wanted).abs() < 2e-4, "{case}: {most}");
            }
            let (_, over) = off(FramerConfig::default(), &places, 91);
            assert_eq!(over, frames, "{case}");
        }
    }
}

#[test]
fn someone_who_paces_is_followed_as_without_a_cap_until_they_ask_more_than_it() {
    // To and fro as a pendulum goes, a minute of it. At its turns such a
    // walk changes its pace by `peak * 2 pi / period` a second at most.
    // While that is under what the camera may pick up, the default camera
    // is the one without a cap to the fourth decimal; pacing that turns
    // harder (a crop width a second, to and fro every two seconds: 3.1
    // crop widths a second each second) leaves it a seventieth of the
    // crop further behind at worst. Under half the default's cap the same
    // begins at half the hardness. (The fastest the walk goes, and how
    // long one to and fro takes; the furthest from the middle of the shot
    // from the second to and fro on, without a cap, by default and under
    // half the default's cap.)
    for (peak, period, worst) in [
        (0.5, 4.0, [0.1537, 0.1537, 0.1537]),
        (0.8, 4.0, [0.2459, 0.2459, 0.2491]),
        (1.0, 6.0, [0.2456, 0.2456, 0.2456]),
        (1.0, 4.0, [0.3074, 0.3074, 0.4024]),
        (1.0, 3.0, [0.3367, 0.3368, 0.3554]),
        (1.0, 2.0, [0.2992, 0.3136, 0.3071]),
    ] {
        let turn = 2.0 * std::f64::consts::PI / period;
        let swing = peak * W / turn;
        let places: Vec<f64> = (0..1800)
            .map(|k| 0.5 + swing * (turn * f64::from(k) / 30.0).sin())
            .collect();
        for (config, wanted) in cameras().into_iter().zip(worst) {
            let (most, _) = off(config, &places, (period * 30.0) as usize);
            assert!(
                (most - wanted).abs() < 2e-4,
                "{peak} {period}: {most} for {wanted}"
            );
        }
        // What the pacing asks, against what the default camera may pick
        // up: the one line on which it asks more is the one that costs.
        assert_eq!(peak * turn > 2.5, worst[1] - worst[0] > 1e-3, "{peak}");
    }
}

#[test]
fn a_camera_that_snaps_is_started_evenly_too_and_arrives() {
    // Springs with no half-life are on their goal after any step. Sent
    // half a crop width across, such a camera picks up 2.5 crop widths a
    // second each second all the way (a spring that snaps keeps to no
    // speed cap), is there after the 0.63 s that takes, at 30 frames a
    // second as at 60, and stops dead on the place. (A fault this pins:
    // held to the speed its own step ended with, which for such a spring
    // is none, it began every step from rest and crawled there in 23 s.)
    let (from, to) = (at(0.3, 0.5, W), at(0.4, 0.5, W));
    let takes = (2.0 * 0.5 / 2.5f64).sqrt();
    assert!((takes - 0.6325).abs() < 1e-4);
    for (pan, cap) in [(0.0, 0.4), (-1.0, 0.4), (0.001, 100.0)] {
        for hz in [30.0, 60.0] {
            let config = FramerConfig {
                pan_half_life: pan,
                zoom_half_life: pan.min(0.0) + 0.8,
                max_pan_speed: cap,
                ..FramerConfig::default()
            };
            let case = format!("{pan} at {hz}");
            let mut f = ShotFramer::new(config, from, A, A);
            let (mut last, mut arrived) = (0.3, None);
            for frame in 1..=(2.0 * hz) as usize {
                let t = frame as f64 / hz;
                let x = f.step(Some(to), 1.0 / hz).center.x;
                if arrived.is_none() && t < takes {
                    // The even start, to the frame.
                    let even = 0.3 + 2.5 * W * t * t / 2.0;
                    assert!((x - even).abs() < 1e-9, "{case}: frame {frame}");
                } else {
                    // There from the first frame after it, and at rest.
                    arrived.get_or_insert(t);
                    assert!((x - 0.4).abs() < 1e-6 * W, "{case}: frame {frame}");
                }
                assert!(x >= last - 1e-12 && x <= 0.4 + 1e-6 * W, "{case}");
                last = x;
            }
            let arrived = arrived.expect("it arrives");
            assert!(arrived >= takes && arrived < takes + 1.0 / hz, "{case}");
        }
    }
    // A spring that all but snaps, under the pan's own speed cap: an even
    // start up to the cap, 0.16 s and 0.032 crop widths, and the rest of
    // the way at it.
    let config = FramerConfig {
        pan_half_life: 0.001,
        ..FramerConfig::default()
    };
    let crops = through(config, &[vec![0.3], vec![0.4; 59]].concat(), 30.0);
    let takes = 0.16 + (0.5 - 0.032) / 0.4;
    for (frame, x) in crops.iter().enumerate().skip(1) {
        let t = frame as f64 / 30.0;
        let far = match t {
            t if t <= 0.16 => 2.5 * t * t / 2.0,
            t if t <= takes => 0.032 + 0.4 * (t - 0.16),
            _ => 0.5,
        };
        assert!((x - (0.3 + far * W)).abs() < 1e-6 * W, "frame {frame}: {x}");
    }
}
