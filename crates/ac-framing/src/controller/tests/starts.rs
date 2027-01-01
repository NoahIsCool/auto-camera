//! Tests for how hard a shot starts, through the framer: the pan's cap, in
//! crop widths; the zoom's; what a shot picks up with its subject; the
//! defaults, a config from before them and settings that are no cap. See
//! "How hard a camera starts" in the controller's module docs; the axis's
//! own tests are in `axis/tests/starts.rs`, and what the caps cost someone
//! who turns round or paces, the other way round and with springs that
//! snap, in `starts/turns.rs`.

use super::*;

mod turns;

/// Thirty frames a second.
const DT: f64 = 1.0 / 30.0;

/// Steps `f` toward `target` for `frames` frames and returns, per frame,
/// how fast the crop travelled across and down, in crop widths a second,
/// and how fast the logarithm of its width changed.
fn speeds(f: &mut ShotFramer, target: Composition, frames: usize) -> Vec<(f64, f64, f64)> {
    let mut last = f.current();
    (0..frames)
        .map(|_| {
            let c = f.step(Some(target), DT);
            let speed = (
                (c.center.x - last.center.x) / last.width / DT,
                (c.center.y - last.center.y) / last.width / DT,
                (c.width / last.width).ln() / DT,
            );
            last = c;
            speed
        })
        .collect()
}

/// The default config with other caps on what a shot picks up.
fn picking_up(pan: f64, zoom: f64) -> FramerConfig {
    FramerConfig {
        max_pan_accel: pan,
        max_zoom_accel: zoom,
        ..FramerConfig::default()
    }
}

#[test]
fn a_shot_sent_across_the_picture_picks_up_speed_evenly() {
    // Three crop widths across and one and a half down: both centres are
    // sent further than a spring starts gently from.
    let (from, to) = (at(0.2, 0.3, 0.2), at(0.8, 0.6, 0.2));
    let mut f = ShotFramer::new(FramerConfig::default(), from, A, A);
    let eased = speeds(&mut f, to, 60);
    // Over frame n the crop travels at the mean of an even start's speeds
    // at its two ends: 2.5 crop widths a second each second, so the speed
    // cap of 0.4 is met after 0.16 s, within the fifth frame.
    for (n, (vx, vy, zoom)) in eased.iter().enumerate().take(4) {
        let even = 2.5 * (n as f64 + 0.5) * DT;
        assert!((vx - even).abs() < 1e-9, "frame {n}: {vx} against {even}");
        assert!((vy - even).abs() < 1e-9, "frame {n}: {vy} against {even}");
        assert_eq!(*zoom, 0.0);
    }
    for (n, (vx, vy, _)) in eased.iter().enumerate().skip(5).take(20) {
        assert!((vx - 0.4).abs() < 1e-9, "frame {n}: {vx}");
        assert!((vy - 0.4).abs() < 1e-9, "frame {n}: {vy}");
    }
    assert!(eased.iter().all(|(vx, vy, _)| vx.max(*vy) <= 0.4 + 1e-9));
    // With no cap on it the same shot is at full speed in its second
    // frame: it picks up within one frame what the default gives it five
    // for, which is the fault.
    let mut f = ShotFramer::new(picking_up(0.0, 0.0), from, A, A);
    let hard = speeds(&mut f, to, 60);
    assert!(hard[1].0 > 0.39 && hard[1].1 > 0.39, "{:?}", hard[1]);
    assert!(eased[1].0 < 0.13);
    // Both arrive.
    for config in [FramerConfig::default(), picking_up(0.0, 0.0)] {
        let mut f = ShotFramer::new(config, from, A, A);
        let c = run(&mut f, to, 14.0);
        assert!((c.center.x - 0.8).abs() < 1e-4 && (c.center.y - 0.6).abs() < 1e-4);
    }
}

#[test]
fn the_pans_cap_is_counted_in_crop_widths() {
    // A crop twice as wide, sent one crop width across, starts twice as
    // hard in the picture and just as hard in the crop. (Under half the
    // default's cap, which gives a start eight frames to show in.)
    let half = picking_up(1.25, 0.8);
    let mut narrow = ShotFramer::new(half, at(0.3, 0.5, 0.2), A, A);
    let mut wide = ShotFramer::new(half, at(0.3, 0.5, 0.4), A, A);
    let a = speeds(&mut narrow, at(0.5, 0.5, 0.2), 8);
    let b = speeds(&mut wide, at(0.7, 0.5, 0.4), 8);
    for (n, (a, b)) in a.iter().zip(&b).enumerate() {
        assert!(
            (a.0 - b.0).abs() < 1e-9,
            "frame {n}: {} against {}",
            a.0,
            b.0
        );
        assert!(
            (a.0 - 1.25 * (n as f64 + 0.5) * DT).abs() < 1e-9,
            "frame {n}"
        );
    }
    let across = |f: &ShotFramer| f.current().center.x - 0.3;
    assert!((across(&wide) / across(&narrow) - 2.0).abs() < 1e-9);
    // Another cap, another start.
    let mut f = ShotFramer::new(picking_up(0.5, 0.8), at(0.3, 0.5, 0.2), A, A);
    let slow = speeds(&mut f, at(0.5, 0.5, 0.2), 8);
    for (n, (vx, _, _)) in slow.iter().enumerate() {
        assert!((vx - 0.5 * (n as f64 + 0.5) * DT).abs() < 1e-9, "frame {n}");
    }
}

#[test]
fn the_zoom_picks_up_speed_evenly() {
    // From a fifth of the picture to four fifths: the logarithm of the
    // width has 1.39 to go, and a spring alone is at the zoom's speed cap
    // in its third frame.
    let (from, to) = (at(0.5, 0.5, 0.2), at(0.5, 0.5, 0.8));
    let mut f = ShotFramer::new(FramerConfig::default(), from, A, A);
    let eased = speeds(&mut f, to, 60);
    // 0.8 a second each second: at the cap of 0.25 after 0.3125 s.
    for (n, (vx, vy, zoom)) in eased.iter().enumerate().take(9) {
        let even = 0.8 * (n as f64 + 0.5) * DT;
        assert!(
            (zoom - even).abs() < 1e-9,
            "frame {n}: {zoom} against {even}"
        );
        assert_eq!((*vx, *vy), (0.0, 0.0));
    }
    for (n, (_, _, zoom)) in eased.iter().enumerate().skip(10).take(40) {
        assert!((zoom - 0.25).abs() < 1e-9, "frame {n}: {zoom}");
    }
    let mut f = ShotFramer::new(picking_up(1.25, 0.0), from, A, A);
    let hard = speeds(&mut f, to, 60);
    assert!((hard[2].2 - 0.25).abs() < 1e-9, "{:?}", hard[2]);
    assert!(eased[2].2 < 0.07);
    // Zooming in is the same start, mirrored.
    let mut f = ShotFramer::new(FramerConfig::default(), to, A, A);
    let back = speeds(&mut f, from, 9);
    for (n, (_, _, zoom)) in back.iter().enumerate() {
        assert!(
            (zoom + 0.8 * (n as f64 + 0.5) * DT).abs() < 1e-9,
            "frame {n}"
        );
    }
}

#[test]
fn with_its_subject_a_shot_picks_up_what_the_fastest_pace_asks_at_most() {
    // Someone is off at once at a crop width a second, across and down,
    // and their box is seated half a crop further along a fifth of a
    // second on. From one tick to the next the crop's speed grows by 2.5
    // crop widths a second each second at most, where the shot with no
    // cap picks up over six; both travel at both speed caps together on
    // the way.
    let picked_up = |config: FramerConfig| {
        let start = at(0.2, 0.3, 0.2);
        let mut f = ShotFramer::new(config, start, A, A);
        let mut target = start;
        let (mut last, mut hardest, mut top) = ((0.0, 0.0), 0.0f64, 0.0f64);
        for frame in 0..60 {
            target.center.x += 0.2 * DT;
            target.center.y += 0.2 * DT;
            if frame == 6 {
                target.center.x += 0.1;
                target.center.y += 0.1;
            }
            let (vx, vy, _) = speeds(&mut f, target, 1)[0];
            hardest = hardest.max((vx - last.0) / DT).max((vy - last.1) / DT);
            top = top.max(vx).max(vy);
            last = (vx, vy);
        }
        (hardest, top)
    };
    let (hardest, top) = picked_up(picking_up(0.0, 0.0));
    assert!(hardest > 6.0 && hardest < 7.0, "{hardest}");
    assert!(top > 1.37 && top < 1.4 + 1e-9, "{top}");
    let (hardest, top) = picked_up(FramerConfig::default());
    assert!(hardest > 2.45 && hardest < 2.5 + 1e-9, "{hardest}");
    assert!(top > 1.39 && top < 1.4 + 1e-9, "{top}");
    // That bound is what the fastest pace asks, and the default of the
    // pan's own cap as well. It stands where the cap is set lower, and a
    // cap set higher takes its place.
    for (cap, bound) in [
        (0.3, 2.5),
        (0.8, 2.5),
        (1.25, 2.5),
        (2.5, 2.5),
        (3.0, 3.0),
        (4.0, 4.0),
    ] {
        let (hardest, _) = picked_up(picking_up(cap, 0.8));
        assert!(
            hardest > bound - 0.05 && hardest < bound + 1e-9,
            "{cap}: {hardest}"
        );
    }
}

#[test]
fn the_caps_have_defaults_that_a_config_from_before_them_takes() {
    use serde::Deserialize;
    use serde::de::value::{Error, MapDeserializer};
    let default = FramerConfig::default();
    assert_eq!((default.max_pan_accel, default.max_zoom_accel), (2.5, 0.8));
    // A pan is at its speed cap a sixth of a second after it starts and a
    // zoom a third, as the docs say.
    assert!((default.max_pan_speed / default.max_pan_accel - 0.16).abs() < 1e-12);
    assert!((default.max_zoom_speed / default.max_zoom_accel - 0.3125).abs() < 1e-12);
    let before = [
        ("pan_half_life", 0.45),
        ("zoom_half_life", 0.8),
        ("max_pan_speed", 0.4),
        ("max_zoom_speed", 0.25),
        ("dead_zone_x", 0.08),
        ("dead_zone_y", 0.05),
        ("dead_zone_zoom", 0.07),
        ("head_half_life", 5.0),
        ("max_follow_speed", 1.0),
    ];
    let read = FramerConfig::deserialize(MapDeserializer::<_, Error>::new(before.into_iter()))
        .expect("the older config reads");
    assert_eq!(read, default);
    // Named, they are taken as written, also where that is no cap.
    let named = before
        .into_iter()
        .chain([("max_pan_accel", 2.0), ("max_zoom_accel", 0.0)]);
    let read = FramerConfig::deserialize(MapDeserializer::<_, Error>::new(named))
        .expect("the newer config reads");
    assert_eq!((read.max_pan_accel, read.max_zoom_accel), (2.0, 0.0));
}

#[test]
fn caps_that_are_none_are_one_camera_and_not_the_default_one() {
    // A shot that is sent about, its subject walking, leaping and lost now
    // and then: nothing, less than nothing, no number and no end are all
    // the camera without a cap, crop for crop.
    let crops = |config: FramerConfig| {
        let mut state = 3u64;
        let mut f = ShotFramer::new(config, at(0.5, 0.5, 0.25), A, A);
        let mut target = at(0.5, 0.5, 0.25);
        let mut pace = 0.0;
        (0..1500)
            .map(|_| {
                if draw(&mut state) < 0.03 {
                    target = at(
                        0.2 + 0.6 * draw(&mut state),
                        0.3 + 0.4 * draw(&mut state),
                        0.15 + 0.3 * draw(&mut state),
                    );
                }
                if draw(&mut state) < 0.05 {
                    pace = 0.3 * (2.0 * draw(&mut state) - 1.0);
                }
                target.center.x = (target.center.x + pace * DT).clamp(0.2, 0.8);
                let seen = (draw(&mut state) > 0.05).then_some(target);
                f.step(seen, 0.005 + 0.05 * draw(&mut state))
            })
            .collect::<Vec<_>>()
    };
    let none = crops(picking_up(0.0, 0.0));
    for (pan, zoom) in [
        (-1.25, -0.8),
        (f64::NAN, f64::NAN),
        (f64::INFINITY, f64::INFINITY),
        (f64::NEG_INFINITY, 0.0),
    ] {
        assert_eq!(crops(picking_up(pan, zoom)), none, "{pan} {zoom}");
    }
    // Each cap alone makes another camera, and both another still.
    let both = crops(FramerConfig::default());
    let pan = crops(picking_up(1.25, 0.0));
    let zoom = crops(picking_up(0.0, 0.8));
    assert!(both != none && pan != none && zoom != none);
    assert!(both != pan && both != zoom && pan != zoom);
}

#[test]
fn slowing_down_is_left_as_hard_as_it_was() {
    // A walker at 0.8 crop widths a second who stops dead: the camera that
    // carries their pace slows at up to 2.8 crop widths a second each
    // second, more than it may pick up, runs past where they stopped and
    // comes back. The cap takes nothing from that: by default the walk
    // and the stop are those of the camera without it, to the last bit,
    // and under half the default's cap the stop is. Capping how hard a
    // camera slows is not built (it needs the shot to lead its subject);
    // this pins what is.
    let stop = |config: FramerConfig| {
        let start = at(0.2, 0.5, 0.2);
        let mut f = ShotFramer::new(config, start, A, A);
        let mut target = start;
        let walked = (0..90)
            .map(|_| {
                target.center.x += 0.8 * 0.2 * DT;
                f.step(Some(target), DT).center.x
            })
            .collect::<Vec<_>>();
        let pace = (walked[89] - walked[88]) / 0.2 / DT;
        assert!((pace - 0.8).abs() < 0.01, "{pace}");
        std::iter::once(pace)
            .chain(speeds(&mut f, target, 240).iter().map(|s| s.0))
            .collect::<Vec<_>>()
    };
    let free = stop(picking_up(0.0, 0.0));
    assert_eq!(stop(FramerConfig::default()), free);
    let eased = stop(picking_up(1.25, 0.8));
    for speeds in [&eased, &free] {
        let hardest = speeds
            .windows(2)
            .map(|w| (w[0] - w[1]) / DT)
            .fold(0.0, f64::max);
        assert!(hardest > 2.75 && hardest < 2.87, "{hardest}");
        let back = speeds.iter().cloned().fold(0.0, f64::min);
        assert!(back < -0.15 && back > -0.18, "{back}");
        assert!(speeds[240].abs() < 1e-6, "{}", speeds[240]);
    }
    // Those two walked a little apart (the camera that is capped lower
    // closes on a walker more gently) and stop alike to the thousandth.
    for (n, (a, b)) in eased.iter().zip(&free).enumerate() {
        assert!((a - b).abs() < 2e-3, "frame {n}: {a} against {b}");
    }
    assert!(eased != free);
}
