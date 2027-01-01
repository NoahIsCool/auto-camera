//! Tests that the smoothed crop stays inside the source picture, and that
//! the picture's edges neither hold a shot back nor shake it; see "Picture
//! edges" in the controller's module docs.

use super::*;
use crate::axis::RELEASE_RATIO;
use crate::compose::{height_per_width, max_width};
use crate::spring::Spring;

/// One frame at 60 Hz, in seconds.
const DT: f64 = 1.0 / 60.0;

/// How far over an edge rounding alone may put a crop, in source units.
const ROUNDING: f64 = 1e-12;

/// The standard Medium preset, framing boxes by the fill rule.
fn medium() -> Preset {
    Preset::new("m", "Medium", ShotSize::Medium)
}

/// How far the rectangle of `c` reaches outside the source picture, in
/// source units (0 when it lies inside), for aspects `src` and `out`.
fn overhang(c: Composition, src: f64, out: f64) -> f64 {
    let r = c.rect(src, out);
    [-r.x, -r.y, r.right() - 1.0, r.bottom() - 1.0]
        .into_iter()
        .fold(0.0, f64::max)
}

/// An object 0.08 wide and `0.24 * scale` high with its top left corner at
/// `(x, y)`. Its Medium crop is `0.4 * scale` wide.
fn object(x: f64, y: f64, scale: f64) -> Rect {
    Rect::new(x, y, 0.08, 0.24 * scale)
}

/// [`object`] at the right edge of the picture: its crop hugs that edge.
fn at_the_right_edge(scale: f64) -> Rect {
    object(0.9, 0.3, scale)
}

/// [`object`] in the middle of the picture, no edge within reach of its crop.
fn in_the_middle(scale: f64) -> Rect {
    object(0.46, 0.3, scale)
}

/// A framer at rest on the Medium crop of `bbox`, as the catalog makes one.
fn framed_on(bbox: Rect) -> ShotFramer {
    let initial = crate::compose(&bbox, &medium(), A, A);
    ShotFramer::new(FramerConfig::default(), initial, A, A)
}

/// Aims `f` at `bbox` and steps it one frame, as the catalog does.
fn track(f: &mut ShotFramer, bbox: Rect) -> Composition {
    let target = f.aim(&bbox, Extent::Object, &medium(), DT);
    f.step(Some(target), DT)
}

/// [`track`]s `bbox` for `seconds`; returns every crop on the way.
fn follow(f: &mut ShotFramer, bbox: Rect, seconds: f64) -> Vec<Composition> {
    (0..(seconds / DT).round() as usize)
        .map(|_| track(f, bbox))
        .collect()
}

#[test]
fn a_crop_at_the_edge_that_widens_stays_inside_the_picture() {
    // The subject grows by more than the zoom dead zone (7%), which moves
    // the ideal centre by less than the pan dead zone (8% of the width):
    // the zoom moves and the pan does not.
    for growth in [1.08, 1.1, 1.15] {
        let mut f = framed_on(at_the_right_edge(1.0));
        let mut free = framed_on(in_the_middle(1.0));
        let start = f.current();
        assert!((start.rect(A, A).right() - 1.0).abs() < ROUNDING);
        let path = follow(&mut f, at_the_right_edge(growth), 10.0);
        let twin = follow(&mut free, in_the_middle(growth), 10.0);
        let mut previous = start;
        for (i, (c, t)) in path.iter().zip(&twin).enumerate() {
            let out = overhang(*c, A, A);
            assert!(out < ROUNDING, "{growth}, frame {i}: {out} outside");
            // Moved, not resized: the zoom and the tilt are those of the
            // same subject in the middle of the picture, bit for bit.
            assert_eq!((c.width, c.center.y), (t.width, t.center.y), "{i}");
            // The wall pushes the centre in, smoothly: never back, never
            // faster than the pan may go, the crop's edge on the picture's.
            let moved = previous.center.x - c.center.x;
            let cap = FramerConfig::default().max_pan_speed * c.width * DT;
            assert!((0.0..=cap).contains(&moved), "{growth}, frame {i}");
            assert!((c.rect(A, A).right() - 1.0).abs() < ROUNDING, "{i}");
            previous = *c;
        }
        // It ends on its ideal crop, which the old one hung 4% to 7% over.
        let ideal = crate::compose(&at_the_right_edge(growth), &medium(), A, A);
        assert!((previous.width - ideal.width).abs() < 1e-6, "{growth}");
        assert!((previous.center.x - ideal.center.x).abs() < 1e-6);
        assert!(start.center.x - previous.center.x > 0.015, "{growth}");
    }
}

#[test]
fn zooming_in_on_a_subject_at_the_edge_stays_inside_the_picture() {
    // From a loose crop to a tight one hugging the right edge. The pan
    // (half-life 0.45 s) is where the tight crop belongs long before the
    // zoom (0.8 s, and 0.25 a second at most) has made the crop tight.
    let reframes = [
        (at(0.5, 0.5, 0.5), at(0.875, 0.5, 0.25)),
        (at(0.5, 0.5, 1.0), at(0.875, 0.5, 0.25)),
        (at(0.45, 0.5, 0.9), at(0.9, 0.5, 0.2)),
    ];
    for (from, to) in reframes {
        let mut f = ShotFramer::new(FramerConfig::default(), from, A, A);
        let mut previous = f.current();
        let mut on_the_edge = false;
        for i in 0..900 {
            let c = f.step(Some(to), DT);
            let out = overhang(c, A, A);
            assert!(out < ROUNDING, "{from:?}, frame {i}: {out} outside");
            assert!(c.center.x >= previous.center.x, "frame {i}: backed off");
            assert!(c.width <= previous.width, "frame {i}");
            // Once the crop has reached the edge it rides it, at the
            // zoom's pace: it does not fall behind and catch up again.
            let gap = 1.0 - c.rect(A, A).right();
            assert!(!on_the_edge || gap < ROUNDING, "frame {i}: gap {gap}");
            on_the_edge |= gap < ROUNDING;
            previous = c;
        }
        assert!(on_the_edge, "{from:?}");
        assert!((previous.center.x - to.center.x).abs() < 1e-6, "{from:?}");
        assert!((previous.width - to.width).abs() < 1e-6, "{from:?}");
    }
}

#[test]
fn a_pan_along_the_edge_is_the_pan_it_would_be_anywhere() {
    // A crop pressed against the top edge: its subject grew 8%, the wall
    // pushed the crop down and its tilt goal stayed behind the wall.
    let (top, mid) = (0.01, 0.3);
    let mut f = framed_on(object(0.3, top, 1.0));
    let mut free = framed_on(object(0.3, mid, 1.0));
    let rested = f.current().center.y;
    follow(&mut f, object(0.3, top, 1.08), 10.0);
    follow(&mut free, object(0.3, mid, 1.08), 10.0);
    assert!(f.current().center.y - rested > 0.01, "the wall pushed it");
    // The subject walks along the edge and back, shrinking to its first
    // size on the way back, so the wall gives way again.
    for i in 0..900 {
        let there = (i as f64 / 180.0).min(1.0);
        let back = ((i as f64 - 360.0) / 180.0).clamp(0.0, 1.0);
        let (x, scale) = (0.3 + 0.3 * (there - back), 1.08 - 0.08 * back);
        let c = track(&mut f, object(x, top, scale));
        let t = track(&mut free, object(x, mid, scale));
        // The same pan and zoom as away from every edge, bit for bit, and
        // the crop's top edge never leaves the picture's.
        assert_eq!((c.center.x, c.width), (t.center.x, t.width), "frame {i}");
        assert!(c.rect(A, A).y.abs() < ROUNDING, "frame {i}: {c:?}");
    }
    // The tilt is back where it rested before the wall pushed it.
    assert!((f.current().center.y - rested).abs() < 1e-4);
    assert!((f.current().center.x - free.current().center.x).abs() < ROUNDING);
}

#[test]
fn a_pan_away_from_the_edge_starts_at_once_and_from_rest() {
    let mut f = framed_on(at_the_right_edge(1.0));
    let pressed = *follow(&mut f, at_the_right_edge(1.1), 10.0).last().unwrap();
    // A framer at rest on the same crop, with nothing left over from the
    // edge: no goal behind the wall, no speed.
    let mut fresh = ShotFramer::new(FramerConfig::default(), pressed, A, A);
    let away = object(0.6, 0.3, 1.1);
    let mut previous = pressed;
    for i in 0..360 {
        let (c, r) = (track(&mut f, away), track(&mut fresh, away));
        let apart = (c.center.x - r.center.x).abs();
        assert!(apart < 1e-6, "frame {i}: {apart} from a pan from rest");
        assert!(overhang(c, A, A) < ROUNDING, "frame {i}");
        if i < 60 {
            assert!(c.center.x < previous.center.x, "frame {i}: stuck");
        }
        previous = c;
    }
    let ideal = crate::compose(&away, &medium(), A, A);
    assert!((previous.center.x - ideal.center.x).abs() < 0.01);
}

#[test]
fn a_shot_the_edge_keeps_from_its_goal_still_comes_to_rest() {
    // The subject walks to the right edge and is 5% smaller there: inside
    // the zoom dead zone, so the crop keeps its width, 0.4. The ideal crop,
    // 0.38 wide, hugs the edge with its centre at 0.81; the 0.4 wide crop
    // can go no further than 0.8, more than the release band short of it.
    let mut f = ShotFramer::new(FramerConfig::default(), at(0.5, 0.5, 0.4), A, A);
    let width = f.current().width;
    let rest = run(&mut f, at(0.81, 0.5, 0.38), 6.0);
    assert_eq!(rest.width, width);
    assert!((rest.center.x - 0.8).abs() < ROUNDING, "{rest:?}");
    assert!(0.81 - rest.center.x > 0.08 * 0.4 * RELEASE_RATIO);
    // Small sway, to either side of the wall, is not followed.
    for i in 0..240 {
        let sway = 0.81 - 0.02 * (i % 2) as f64;
        let c = f.step(Some(at(sway, 0.5, 0.38)), DT);
        assert_eq!(c, rest, "frame {i}");
    }
    // A real move back into the picture is.
    let back = run(&mut f, at(0.6, 0.5, 0.38), 6.0);
    assert!((back.center.x - 0.6).abs() < 0.01, "{back:?}");
}

#[test]
fn a_new_framer_starts_inside_the_picture() {
    let config = FramerConfig::default();
    // A crop inside the picture is left exactly where it is.
    let inside = at(0.4, 0.5, 0.5);
    assert_eq!(ShotFramer::new(config, inside, A, A).current(), inside);
    // One that reaches over two edges is moved, not resized.
    let moved = ShotFramer::new(config, at(0.9, 0.1, 0.5), A, A).current();
    assert_eq!(moved, at(0.75, 0.25, 0.5));
    // One wider than the picture holds is narrowed to the widest crop.
    let narrowed = ShotFramer::new(config, at(0.3, 0.8, 1.5), A, A).current();
    assert_eq!(narrowed, at(0.5, 0.5, 1.0));
    // A portrait output of a landscape source is 81/256 of it wide at most,
    // and as high as the picture.
    let portrait = 9.0 / 16.0;
    let tall = ShotFramer::new(config, at(0.95, 0.9, 0.5), A, portrait).current();
    assert!((tall.width - 81.0 / 256.0).abs() < ROUNDING, "{tall:?}");
    assert!((tall.center.y - 0.5).abs() < ROUNDING, "{tall:?}");
    assert!(overhang(tall, A, portrait) < ROUNDING, "{tall:?}");
    assert!((tall.rect(A, portrait).h - 1.0).abs() < ROUNDING);
    // A crop that is none is given a place all the same: the widest crop
    // for a width that is no positive number, an edge for a centre that
    // is no number.
    for width in [0.0, -0.5, f64::NAN, f64::INFINITY] {
        let wide = ShotFramer::new(config, at(0.3, 0.8, width), A, A).current();
        assert_eq!(wide, at(0.5, 0.5, 1.0), "{width}");
    }
    let placed = ShotFramer::new(config, at(f64::NAN, f64::INFINITY, 0.5), A, A).current();
    assert_eq!(placed, at(0.25, 0.75, 0.5));
}

#[test]
fn the_crop_is_never_wider_than_the_picture() {
    // A target the picture cannot hold is followed as far as it can be.
    let mut f = ShotFramer::new(FramerConfig::default(), at(0.5, 0.5, 0.5), A, A);
    let impossible = at(0.9, 0.2, 1.6);
    for i in 0..1200 {
        let c = f.step(Some(impossible), DT);
        assert!(c.width <= 1.0 && overhang(c, A, A) < ROUNDING, "frame {i}");
    }
    assert_eq!(f.current(), at(0.5, 0.5, 1.0));
    // After a stall of three seconds the speed-capped zoom spring is close
    // to its goal at full speed, and overshoots it by 3%. At the widest
    // crop there is nowhere to overshoot to.
    let wide = at(0.5, 0.5, 1.0);
    let mut f = ShotFramer::new(FramerConfig::default(), at(0.5, 0.5, 0.458), A, A);
    f.step(Some(wide), 3.0);
    for i in 0..600 {
        let c = f.step(Some(wide), DT);
        assert!(c.width <= 1.0 && overhang(c, A, A) < ROUNDING, "frame {i}");
    }
    assert_eq!(f.current(), wide);
}

/// A crop inside the picture, as [`crate::compose`] makes them, drawn from
/// `state` for a picture whose widest crop is `widest` and whose crops are
/// `ratio` times as high as wide.
fn any_crop_inside(state: &mut u64, widest: f64, ratio: f64) -> Composition {
    let width = widest * (0.05 + 0.95 * draw(state));
    let (half_w, half_h) = (width / 2.0, width * ratio / 2.0);
    let x = half_w + (1.0 - width) * draw(state);
    let y = half_h + (1.0 - 2.0 * half_h) * draw(state);
    // Half of them hug an edge or a corner, where the walls are.
    match (draw(state) * 8.0) as u32 {
        0 => at(half_w, y, width),
        1 => at(1.0 - half_w, y, width),
        2 => at(x, half_h, width),
        3 => at(1.0 - half_w, 1.0 - half_h, width),
        _ => at(x, y, width),
    }
}

#[test]
fn no_run_of_targets_takes_the_crop_outside_the_picture() {
    let tunings = [
        FramerConfig::default(),
        // A slow pan and a fast zoom: the walls overtake the centre.
        FramerConfig {
            pan_half_life: 2.0,
            zoom_half_life: 0.1,
            max_pan_speed: 0.05,
            max_zoom_speed: 3.0,
            ..FramerConfig::default()
        },
        // No dead zones, and springs that jump to their goals.
        FramerConfig {
            pan_half_life: 0.0,
            zoom_half_life: 0.0,
            dead_zone_x: 0.0,
            dead_zone_y: 0.0,
            dead_zone_zoom: 0.0,
            ..FramerConfig::default()
        },
    ];
    let pictures = [(A, A), (A, 9.0 / 16.0), (4.0 / 3.0, A), (1.0, 1.0)];
    let steps = [DT, DT, DT, 1.0 / 30.0, 0.25, 3.0, 0.0];
    let mut state = 2026;
    for config in tunings {
        for (src, out) in pictures {
            let widest = max_width(src, out);
            let ratio = height_per_width(src, out);
            let start = any_crop_inside(&mut state, widest, ratio);
            let mut f = ShotFramer::new(config, start, src, out);
            let mut target = Some(start);
            for i in 0..6000 {
                // A new target every half second or so: mostly a crop
                // inside the picture, sometimes none (the subject is
                // lost), sometimes one no picture holds.
                if draw(&mut state) < 1.0 / 30.0 {
                    target = match (draw(&mut state) * 10.0) as u32 {
                        0 => None,
                        1 => Some(at(
                            3.0 * draw(&mut state) - 1.0,
                            3.0 * draw(&mut state) - 1.0,
                            2.0 * draw(&mut state) + 0.01,
                        )),
                        _ => Some(any_crop_inside(&mut state, widest, ratio)),
                    };
                }
                let dt = steps[(draw(&mut state) * steps.len() as f64) as usize];
                let c = f.step(target, dt);
                let out_by = overhang(c, src, out);
                let said = format!("{config:?} {src}:{out} frame {i}: {c:?}");
                assert!(out_by < ROUNDING, "{out_by} outside; {said}");
                assert!(c.width > 0.0 && c.width <= widest + ROUNDING, "{said}");
                assert_eq!(c, f.current(), "{said}");
            }
        }
    }
}

/// Whether `c` is where a framer comes to rest on the target `t`: each
/// centre within its dead zone, and half the zoom's for what a wall may
/// keep it off, and the width within the zoom's.
fn rests_on(c: Composition, t: Composition, config: &FramerConfig, ratio: f64) -> bool {
    let zoom = config.dead_zone_zoom;
    let across = (config.dead_zone_x + zoom / 2.0) * c.width;
    let down = (config.dead_zone_y + zoom / 2.0) * c.width * ratio;
    (c.center.x - t.center.x).abs() <= across + ROUNDING
        && (c.center.y - t.center.y).abs() <= down + ROUNDING
        && (c.width / t.width).ln().abs() <= (1.0 + zoom).ln() + ROUNDING
}

/// Crops that are none: a centre or a width that is no finite number,
/// a width that is not positive.
fn no_crops() -> [Composition; 6] {
    [
        at(f64::NAN, 0.5, 0.5),
        at(0.5, f64::INFINITY, 0.5),
        at(0.5, 0.5, 0.0),
        at(0.5, 0.5, -0.5),
        at(f64::NEG_INFINITY, f64::NAN, f64::INFINITY),
        at(0.2, 0.8, f64::NAN),
    ]
}

#[test]
fn no_time_step_takes_the_crop_outside_the_picture_or_holds_the_camera_for_good() {
    // Steps a float holds and no clock gives, and some that are no time.
    let odd = [
        5e-324,
        1e-300,
        1e-12,
        1e6,
        1e150,
        1e300,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
        -1.0,
        f64::NEG_INFINITY,
    ];
    let tunings = [
        FramerConfig::default(),
        // A camera that carries nothing of its subject's pace.
        FramerConfig {
            max_follow_speed: 0.0,
            ..FramerConfig::default()
        },
    ];
    let mut state = 2027;
    for config in tunings {
        for (src, out) in [(A, A), (4.0 / 3.0, A)] {
            let widest = max_width(src, out);
            let ratio = height_per_width(src, out);
            let inside = |c: Composition, said: &str| {
                let sound = c.center.x.is_finite() && c.center.y.is_finite();
                assert!(sound && c.width > 0.0, "{said}: {c:?}");
                assert!(c.width <= widest + ROUNDING, "{said}: {c:?}");
                let out_by = overhang(c, src, out);
                assert!(out_by < ROUNDING, "{said}: {out_by} outside, {c:?}");
            };
            for (i, (step, kind)) in odd
                .iter()
                .flat_map(|s| (0..3).map(move |kind| (*s, kind)))
                .enumerate()
            {
                let said = format!("{src}:{out}, a step of {step:e}, kind {kind}");
                // From a crop inside the picture, or from one that is none.
                let start = match kind {
                    2 => no_crops()[(i + 3) % 6],
                    _ => any_crop_inside(&mut state, widest, ratio),
                };
                let mut f = ShotFramer::new(config, start, src, out);
                inside(f.current(), &said);
                // On its way somewhere, a third of a second in.
                let first = any_crop_inside(&mut state, widest, ratio);
                for _ in 0..20 {
                    inside(f.step(Some(first), DT), &said);
                }
                // The odd step: toward a new target, with none in view,
                // or toward one that is no crop, which an ordinary step is
                // then shown as well.
                let second = match kind {
                    0 => Some(any_crop_inside(&mut state, widest, ratio)),
                    1 => None,
                    _ => Some(no_crops()[i % 6]),
                };
                inside(f.step(second, step), &said);
                if kind == 2 {
                    inside(f.step(second, DT), &said);
                }
                // Two ordinary minutes later the camera is where its
                // target is, as after any other step.
                let last = any_crop_inside(&mut state, widest, ratio);
                for _ in 0..7200 {
                    inside(f.step(Some(last), DT), &said);
                }
                let c = f.current();
                assert!(rests_on(c, last, &config, ratio), "{said}: {c:?} {last:?}");
                let still = f.step(Some(last), DT);
                assert_eq!(still, c, "{said}");
            }
        }
    }
}

/// A spring at `value` moving at `velocity`.
fn spring(value: f64, velocity: f64) -> Spring {
    Spring {
        velocity,
        ..Spring::new(value, 0.45, f64::INFINITY)
    }
}

/// `s` after `room` confined it, as `(value, velocity)`.
fn confined(room: Room, mut s: Spring) -> (f64, f64) {
    room.confine(&mut s);
    (s.value, s.velocity)
}

#[test]
fn a_wall_stops_only_what_crosses_it_and_at_its_own_speed() {
    // A crop 0.4 of the picture wide, growing: both walls close in at 0.05.
    let closing = Room::of_centre(0.2, 0.05);
    assert_eq!((closing.lo, closing.hi), (0.2, 0.8));
    // Inside, nothing is touched, whatever the speed.
    for s in [spring(0.2, -3.0), spring(0.5, 3.0), spring(0.8, 3.0)] {
        assert_eq!(confined(closing, s), (s.value, s.velocity));
    }
    // A spring that crossed a wall is put back on it. Speed into the wall
    // becomes the wall's; a spring already moving away faster keeps its own.
    assert_eq!(confined(closing, spring(0.9, 1.0)), (0.8, -0.05));
    assert_eq!(confined(closing, spring(0.9, -0.01)), (0.8, -0.05));
    assert_eq!(confined(closing, spring(0.9, -1.0)), (0.8, -1.0));
    assert_eq!(confined(closing, spring(0.1, -1.0)), (0.2, 0.05));
    assert_eq!(confined(closing, spring(0.1, 1.0)), (0.2, 1.0));
    // Walls that give way (the crop shrinks) are followed at their speed.
    let opening = Room::of_centre(0.2, -0.05);
    assert_eq!(confined(opening, spring(0.9, 1.0)), (0.8, 0.05));
    assert_eq!(confined(opening, spring(0.9, 0.01)), (0.8, 0.01));
    assert_eq!(confined(opening, spring(0.1, -1.0)), (0.2, -0.05));
    // Walls that stand take all the speed into them.
    let standing = Room::of_centre(0.2, 0.0);
    assert_eq!(confined(standing, spring(0.9, 1.0)), (0.8, 0.0));
    assert_eq!(confined(standing, spring(0.1, -1.0)), (0.2, 0.0));
    // A crop as large as the picture, or larger, has one place to be.
    for half in [0.5, 0.7, f64::INFINITY] {
        let full = Room::of_centre(half, 0.0);
        assert_eq!((full.lo, full.hi), (0.5, 0.5), "{half}");
        assert_eq!(full.nearest(0.1), 0.5);
        assert_eq!(confined(full, spring(0.9, 1.0)), (0.5, 0.0));
    }
    // The zoom has one wall, at the widest crop.
    let zoom = Room::of_log_width(0.5);
    assert_eq!(zoom.nearest(0.0), 0.5f64.ln());
    assert_eq!(zoom.nearest(-40.0), -40.0);
    assert_eq!(confined(zoom, spring(0.0, 1.0)), (0.5f64.ln(), 0.0));
    assert_eq!(confined(zoom, spring(-40.0, -1.0)), (-40.0, -1.0));
}

#[test]
fn a_crop_that_grows_against_the_top_moves_down_at_the_speed_its_edge_needs() {
    // An upright output from a wide source: the crop is 3.16 times as high
    // as it is wide in source units, so its top and bottom walls close in
    // that much faster than its sides as it widens.
    let out = 9.0 / 16.0;
    let ratio = height_per_width(A, out);
    assert!(ratio > 3.0, "{ratio}");
    // It starts on the top wall and is asked to widen, still aimed at the
    // top: the wall pushes its centre down.
    let start = at(0.5, 0.05 * ratio, 0.1);
    let mut f = ShotFramer::new(FramerConfig::default(), start, A, out);
    let target = at(0.5, 0.0, 0.2);
    for frame in 0..30 {
        let c = f.step(Some(target), DT);
        assert!(overhang(c, A, out) <= ROUNDING, "frame {frame}: {c:?}");
        let widening = f.log_w.spring.velocity;
        if widening <= 0.0 {
            continue;
        }
        // The centre is on the wall, travelling as fast as half the crop's
        // height grows: no slower (the crop would leave the picture on the
        // next frame) and no faster (nothing else moves it down).
        let half_height_grows = c.width / 2.0 * widening * ratio;
        assert!(
            (c.center.y - c.width * ratio / 2.0).abs() <= ROUNDING,
            "frame {frame}: {c:?}"
        );
        assert!(
            (f.y.spring.velocity - half_height_grows).abs() <= 1e-9,
            "frame {frame}: {} against {half_height_grows}",
            f.y.spring.velocity
        );
    }
    assert!(f.log_w.spring.velocity > 0.0, "the crop never widened");
}
