//! Tests for the two numbers a shot is scored with.

use super::*;
use ac_core::Point;
use proptest::prelude::*;

/// Output and source aspect (16:9).
const A: f64 = 16.0 / 9.0;

/// No slack: the reach is the crop.
const NONE: (f64, f64) = (0.0, 0.0);

/// The slack of a framer with the default dead zones.
const SLACK: (f64, f64) = (0.115, 0.085);

/// A composition centred on `x` at mid-height, `w` wide.
fn at(x: f64, w: f64) -> Composition {
    Composition {
        center: Point { x, y: 0.5 },
        width: w,
        limited_by_zoom: false,
        zoom_fit: f64::INFINITY,
    }
}

#[test]
fn settledness_is_one_on_target_and_falls_with_error() {
    assert_eq!(settledness(at(0.5, 0.4), at(0.5, 0.4), A, A), 1.0);
    let half = settledness(at(0.5, 0.4), at(0.55, 0.4), A, A);
    assert!((half - 0.5).abs() < 1e-9, "{half}");
    assert_eq!(settledness(at(0.5, 0.4), at(0.9, 0.4), A, A), 0.0);
    assert_eq!(settledness(at(0.5, 0.4), at(0.5, f64::NAN), A, A), 0.0);
}

#[test]
fn a_subject_inside_the_crop_is_shown_in_full() {
    let crop = Rect::new(0.3, 0.3, 0.4, 0.4);
    let bbox = Rect::new(0.4, 0.35, 0.1, 0.3);
    assert_eq!(shown(&bbox, &crop, &crop, NONE), 1.0);
    // Edges count as inside.
    assert_eq!(shown(&crop, &crop, &crop, NONE), 1.0);
    assert_eq!(quality(true, shown(&bbox, &crop, &crop, NONE)), 1.0);
}

#[test]
fn only_what_the_ideal_crop_holds_is_wanted() {
    // A close shot of a standing person: the ideal crop holds the head and
    // shoulders, and the legs it leaves out are no loss.
    let person = Rect::new(0.45, 0.2, 0.1, 0.6);
    let ideal = Rect::new(0.4, 0.15, 0.2, 0.2);
    assert_eq!(shown(&person, &ideal, &ideal, NONE), 1.0);
    // The same crop on a shot meant to show all of them shows a quarter:
    // 0.15 of their 0.6 in height.
    let loose = Rect::new(0.1, 0.1, 0.8, 0.8);
    let part = shown(&person, &loose, &ideal, NONE);
    assert!((part - 0.25).abs() < 1e-12, "{part}");
    // A shot meant to show nothing of the box shows nothing of it.
    let elsewhere = Rect::new(0.7, 0.7, 0.2, 0.2);
    assert_eq!(shown(&person, &elsewhere, &ideal, NONE), 0.0);
    assert_eq!(shown(&person, &elsewhere, &elsewhere, NONE), 0.0);
}

#[test]
fn shown_is_the_share_of_the_wanted_part_in_the_picture() {
    let crop = Rect::new(0.2, 0.2, 0.4, 0.4);
    let ideal = Rect::FULL;
    // A box 0.1 wide slides out of the right edge of the crop (at 0.6).
    for (x, expect) in [
        (0.5, 1.0),
        (0.525, 0.75),
        (0.55, 0.5),
        (0.59, 0.1),
        (0.6, 0.0),
        (0.8, 0.0),
    ] {
        let got = shown(&Rect::new(x, 0.3, 0.1, 0.2), &ideal, &crop, NONE);
        assert!((got - expect).abs() < 1e-9, "at {x}: {got}");
    }
    // Out of a corner the shares multiply: half the width, a quarter of
    // the height.
    let corner = shown(&Rect::new(0.55, 0.55, 0.1, 0.2), &ideal, &crop, NONE);
    assert!((corner - 0.125).abs() < 1e-9, "{corner}");
}

#[test]
fn a_crop_resting_in_its_dead_zone_shows_its_subject_in_full() {
    // The ideal crop sits 7 % of the crop's width to the right of the
    // crop, inside the pan's dead zone of 8 %, and the subject fills the
    // ideal from edge to edge: it reaches 0.028 past the crop.
    let crop = Rect::new(0.3, 0.3, 0.4, 0.4);
    let ideal = Rect::new(0.328, 0.3, 0.4, 0.4);
    let bbox = ideal;
    assert_eq!(shown(&bbox, &ideal, &crop, SLACK), 1.0);
    // Without the slack that is 93 %: a shot a hair short of its
    // neighbours for as long as it rests there.
    let bare = shown(&bbox, &ideal, &crop, NONE);
    assert!((bare - 0.93).abs() < 1e-9, "{bare}");
    assert!(quality(true, bare) < 1.0);
    // The slack is a share of the crop's own size, a side: 0.115 of 0.4
    // is 0.046, so an ideal crop 0.04 past the edge is within reach and
    // one 0.05 past it is not.
    for (past, full) in [(0.04, true), (0.05, false)] {
        let ideal = Rect::new(0.3 + past, 0.3, 0.4, 0.4);
        assert_eq!(shown(&ideal, &ideal, &crop, SLACK) == 1.0, full, "{past}");
        let ideal = Rect::new(0.3 - past, 0.3, 0.4, 0.4);
        assert_eq!(shown(&ideal, &ideal, &crop, SLACK) == 1.0, full, "{past}");
    }
    // Above and below it is 0.085 of the height: 0.034.
    for (past, full) in [(0.03, true), (0.04, false)] {
        let ideal = Rect::new(0.3, 0.3 - past, 0.4, 0.4);
        assert_eq!(shown(&ideal, &ideal, &crop, SLACK) == 1.0, full, "{past}");
        let ideal = Rect::new(0.3, 0.3 + past, 0.4, 0.4);
        assert_eq!(shown(&ideal, &ideal, &crop, SLACK) == 1.0, full, "{past}");
    }
}

#[test]
fn each_slack_is_a_share_of_its_own_side_of_the_crop() {
    // A crop twice as wide as it is high: 0.115 of the width is 0.069 and
    // 0.085 of the height is 0.0255. (Taken from the wrong side they
    // would be 0.0345 and 0.051.)
    let crop = Rect::new(0.2, 0.3, 0.6, 0.3);
    let moved = |dx: f64, dy: f64| Rect::new(0.2 + dx, 0.3 + dy, 0.6, 0.3);
    for (dx, dy, full) in [
        (0.06, 0.0, true),
        (0.075, 0.0, false),
        (-0.06, 0.0, true),
        (0.0, 0.02, true),
        (0.0, 0.03, false),
        (0.0, -0.03, false),
        (0.06, 0.02, true),
    ] {
        let ideal = moved(dx, dy);
        let got = shown(&ideal, &ideal, &crop, SLACK);
        assert_eq!(got == 1.0, full, "ideal moved by ({dx}, {dy}): {got}");
    }
    // The zoom's part: an ideal crop a little larger than the crop, about
    // the same centre, is within reach while each side gains no more than
    // the slack.
    let grown = |by: f64| {
        Rect::new(
            0.2 - 0.6 * by,
            0.3 - 0.3 * by,
            0.6 * (1.0 + 2.0 * by),
            0.3 * (1.0 + 2.0 * by),
        )
    };
    assert_eq!(shown(&grown(0.08), &grown(0.08), &crop, SLACK), 1.0);
    assert!(shown(&grown(0.09), &grown(0.09), &crop, SLACK) < 1.0);
}

#[test]
fn a_camera_that_travels_is_measured_by_its_picture_alone() {
    // A loose shot of a person an eighth of the crop wide. The camera
    // trails them: the ideal crop is 0.2 to the right of the crop, half
    // the crop's width and far out of reach, and the person stands across
    // the crop's right edge (at 0.5) with 23 % of them in the picture.
    let crop = Rect::new(0.1, 0.2, 0.4, 0.4);
    let ideal = Rect::new(0.3, 0.2, 0.4, 0.4);
    let person = Rect::new(0.4885, 0.25, 0.05, 0.3);
    let part = shown(&person, &ideal, &crop, SLACK);
    assert!((part - 0.23).abs() < 1e-9, "{part}");
    assert_eq!(quality(true, part), 0.0);
    // (Counted against the crop grown by the slack, as it once was, all of
    // them would be "shown": the grown crop ends at 0.5 + 0.046.)
    assert!(reach(&crop, SLACK).contains_rect(&person));
    // The slack changes nothing for a camera that travels.
    assert_eq!(shown(&person, &ideal, &crop, NONE), part);
    // Trailing by the same distance with the person well inside the
    // picture, the shot shows them in full.
    let inside = Rect::new(0.38, 0.25, 0.05, 0.3);
    assert_eq!(shown(&inside, &ideal, &crop, SLACK), 1.0);
}

#[test]
fn a_camera_wider_than_it_need_be_shows_everything() {
    // A shot held back by its zoom ceiling, or still zooming in: the ideal
    // crop lies inside the crop, and so does all it holds.
    let crop = Rect::new(0.2, 0.2, 0.6, 0.6);
    let ideal = Rect::new(0.4, 0.3, 0.2, 0.2);
    let person = Rect::new(0.45, 0.25, 0.1, 0.7);
    assert_eq!(shown(&person, &ideal, &crop, NONE), 1.0);
    assert_eq!(shown(&person, &ideal, &crop, SLACK), 1.0);
    // The other way about (the camera must zoom out to show its subject)
    // the picture shows the part it holds: here the middle three quarters
    // of the box, in width.
    let part = shown(&crop, &crop, &Rect::new(0.275, 0.2, 0.45, 0.6), SLACK);
    assert!((part - 0.75).abs() < 1e-9, "{part}");
}

#[test]
fn quality_is_a_ramp_from_half_shown_to_all_but_a_twentieth() {
    assert_eq!(quality(true, 1.0), 1.0);
    assert_eq!(quality(true, FULL), 1.0);
    assert_eq!(quality(true, 0.96), 1.0);
    assert!(quality(true, 0.94) < 1.0);
    let middle = quality(true, (FULL + HALF) / 2.0);
    assert!((middle - 0.5).abs() < 1e-6, "{middle}");
    assert!(quality(true, 0.51) > 0.0);
    assert_eq!(quality(true, HALF), 0.0);
    assert_eq!(quality(true, 0.2), 0.0);
    assert_eq!(quality(true, 0.0), 0.0);
    // The director's floor of 0.3 is a little under two thirds shown, and
    // its "as good a picture as a wide" of 0.75 is five sixths.
    assert!(quality(true, 0.63) < 0.3 && quality(true, 0.64) > 0.3);
    assert!(quality(true, 0.83) < 0.75 && quality(true, 0.84) > 0.75);
}

#[test]
fn a_subject_that_is_not_believed_scores_nothing_however_well_framed() {
    for shown in [0.0, 0.7, 1.0] {
        assert_eq!(quality(false, shown), 0.0);
    }
}

#[test]
fn numbers_that_are_no_numbers_score_nothing() {
    assert_eq!(quality(true, f64::NAN), 0.0);
    assert_eq!(quality(true, f64::NEG_INFINITY), 0.0);
    assert_eq!(quality(true, f64::INFINITY), 1.0);
    let good = Rect::new(0.3, 0.3, 0.4, 0.4);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for field in 0..4 {
            let mut r = good;
            match field {
                0 => r.x = bad,
                1 => r.y = bad,
                2 => r.w = bad,
                _ => r.h = bad,
            }
            assert_eq!(shown(&r, &good, &good, SLACK), 0.0, "box {bad} {field}");
            assert_eq!(shown(&good, &r, &good, SLACK), 0.0, "ideal {bad} {field}");
            assert_eq!(shown(&good, &good, &r, SLACK), 0.0, "crop {bad} {field}");
        }
        // A slack that is no number, or negative, is no slack.
        let ideal = Rect::new(0.328, 0.3, 0.4, 0.4);
        let bare = shown(&ideal, &ideal, &good, NONE);
        assert_eq!(shown(&ideal, &ideal, &good, (bad, bad)), bare);
        assert_eq!(shown(&ideal, &ideal, &good, (-1.0, -1.0)), bare);
    }
    // Boxes without area are shown by nothing.
    let line = Rect::new(0.4, 0.4, 0.0, 0.2);
    assert_eq!(shown(&line, &good, &good, SLACK), 0.0);
    let inside_out = Rect::new(0.4, 0.4, -0.1, 0.2);
    assert_eq!(shown(&inside_out, &good, &good, SLACK), 0.0);
}

/// Any `f64` at all, the ones that are no numbers among them.
fn any_number() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -2.0..3.0f64,
        1 => any::<f64>(),
        1 => prop_oneof![
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
            Just(0.0),
            Just(-0.0)
        ],
    ]
}

/// A rectangle of any four numbers.
fn any_rect() -> impl Strategy<Value = Rect> {
    (any_number(), any_number(), any_number(), any_number())
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h))
}

/// A rectangle with area inside the picture.
fn a_rect() -> impl Strategy<Value = Rect> {
    (0.0..0.9f64, 0.0..0.9f64, 0.01..1.0f64, 0.01..1.0f64)
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w.min(1.0 - x), h.min(1.0 - y)))
}

/// A slack as dead zones give it.
fn a_slack() -> impl Strategy<Value = (f64, f64)> {
    (0.0..0.3f64, 0.0..0.3f64)
}

/// Four shares in `0..=1`: where in a rectangle another lies.
type Place = (f64, f64, f64, f64);

/// Any [`Place`].
fn a_place() -> impl Strategy<Value = Place> {
    (0.0..=1.0f64, 0.0..=1.0f64, 0.0..=1.0f64, 0.0..=1.0f64)
}

/// The rectangle at `place` inside `outer`.
fn inside(outer: &Rect, (a, b, c, d): Place) -> Rect {
    let (x0, x1) = (outer.x + outer.w * a.min(c), outer.x + outer.w * a.max(c));
    let (y0, y1) = (outer.y + outer.h * b.min(d), outer.y + outer.h * b.max(d));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// An ideal crop that holds the part of `bbox` at `core` and reaches up to
/// `grow` of the picture past it on its four sides: one that always wants
/// some of the box, and often not all of it.
fn around(bbox: &Rect, core: Place, grow: Place) -> Rect {
    let c = inside(bbox, core);
    Rect::new(
        c.x - grow.0,
        c.y - grow.1,
        c.w + grow.0 + grow.2,
        c.h + grow.1 + grow.3,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn both_numbers_are_in_range_whatever_goes_in(
        bbox in any_rect(),
        ideal in any_rect(),
        crop in any_rect(),
        slack in (any_number(), any_number()),
        sure in any::<bool>(),
        aspects in (any_number(), any_number()),
    ) {
        let share = shown(&bbox, &ideal, &crop, slack);
        prop_assert!((0.0..=1.0).contains(&share), "{share}");
        let q = quality(sure, share);
        prop_assert!((0.0..=1.0).contains(&q), "{q}");
        prop_assert!(sure || q == 0.0);
        let current = Composition { center: Point { x: bbox.x, y: bbox.y }, ..at(0.5, bbox.w) };
        let target = Composition { center: Point { x: ideal.x, y: ideal.y }, ..at(0.5, ideal.w) };
        let s = settledness(current, target, aspects.0, aspects.1);
        prop_assert!((0.0..=1.0).contains(&s), "{s}");
    }

    #[test]
    fn quality_never_falls_as_more_is_shown(
        a in any_number(),
        b in any_number(),
    ) {
        prop_assume!(!a.is_nan() && !b.is_nan());
        let (less, more) = (a.min(b), a.max(b));
        prop_assert!(quality(true, less) <= quality(true, more));
    }

    #[test]
    fn a_camera_at_rest_and_a_box_in_the_picture_are_shown_in_full(
        crop in a_rect(),
        slack in a_slack(),
        place in a_place(),
        core in a_place(),
        grow in a_place(),
    ) {
        // Any ideal crop inside the grown crop, edges included, and any
        // box at all that it holds a part of: exactly 1.
        let ideal = inside(&reach(&crop, slack), place);
        let bbox = around(&ideal, core, grow);
        prop_assume!(bbox.intersection(&ideal).is_some_and(|r| r.area() > 0.0));
        prop_assert_eq!(shown(&bbox, &ideal, &crop, slack), 1.0);
        // And any box inside the crop itself, whatever the ideal crop
        // holds of it and wherever that crop is.
        let held = inside(&crop, place);
        let ideal = around(&held, core, grow);
        prop_assume!(held.intersection(&ideal).is_some_and(|r| r.area() > 0.0));
        prop_assert_eq!(shown(&held, &ideal, &crop, slack), 1.0);
    }

    #[test]
    fn beyond_reach_the_slack_counts_for_nothing(
        bbox in a_rect(),
        crop in a_rect(),
        slack in a_slack(),
        core in a_place(),
        grow in a_place(),
    ) {
        // With the ideal crop out of reach the share is the picture's own,
        // worked out here the long way: the overlap of the three
        // rectangles over the overlap of the box and the ideal crop.
        let ideal = around(&bbox, core, grow);
        prop_assume!(!reach(&crop, slack).contains_rect(&ideal));
        let overlap = |a: &Rect, b: &Rect| {
            let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
            let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
            (w > 0.0 && h > 0.0).then(|| Rect::new(a.x.max(b.x), a.y.max(b.y), w, h))
        };
        let Some(wanted) = overlap(&bbox, &ideal) else {
            return Ok(());
        };
        prop_assume!(wanted.w * wanted.h > 1e-9);
        let seen = overlap(&wanted, &crop).map_or(0.0, |r| r.w * r.h);
        let expected = seen / (wanted.w * wanted.h);
        let got = shown(&bbox, &ideal, &crop, slack);
        prop_assert!((got - expected).abs() < 1e-9, "{got} against {expected}");
        prop_assert_eq!(got, shown(&bbox, &ideal, &crop, NONE));
    }

    #[test]
    fn shown_never_rises_as_the_crop_moves_off_its_ideal(
        crop in a_rect(),
        slack in a_slack(),
        place in a_place(),
        heading in (-1.0..=1.0f64, -1.0..=1.0f64),
        steps in (0.0..2.0f64, 0.0..2.0f64),
    ) {
        // A camera on its ideal crop with a box inside it; then the crop
        // leaves in a straight line: at rest first, then travelling, with
        // ever less of the box in the picture.
        let bbox = inside(&crop, place);
        prop_assume!(bbox.area() > 1e-9);
        let moved = |t: f64| Rect::new(crop.x + heading.0 * t, crop.y + heading.1 * t, crop.w, crop.h);
        let (near, far) = (steps.0.min(steps.1), steps.0.max(steps.1));
        let at_near = shown(&bbox, &crop, &moved(near), slack);
        let at_far = shown(&bbox, &crop, &moved(far), slack);
        prop_assert!(at_far <= at_near + 1e-9, "{at_near} then {at_far}");
        prop_assert!(quality(true, at_far) <= quality(true, at_near + 1e-9));
    }

    #[test]
    fn shown_never_falls_as_the_slack_grows(
        bbox in a_rect(),
        crop in a_rect(),
        slack in a_slack(),
        more in a_slack(),
        core in a_place(),
        grow in a_place(),
    ) {
        let ideal = around(&bbox, core, grow);
        let wider = (slack.0 + more.0, slack.1 + more.1);
        let narrow = shown(&bbox, &ideal, &crop, slack);
        let wide = shown(&bbox, &ideal, &crop, wider);
        prop_assert!(narrow <= wide + 1e-9, "{narrow} then {wide}");
    }

    #[test]
    fn shown_is_the_same_wherever_and_however_large_the_scene(
        bbox in a_rect(),
        crop in a_rect(),
        slack in a_slack(),
        core in a_place(),
        grow in a_place(),
        shift in (-3.0..3.0f64, -3.0..3.0f64),
        scale in 0.25..4.0f64,
    ) {
        // The share is a ratio of areas: moving or scaling everything
        // together changes nothing.
        let ideal = around(&bbox, core, grow);
        // Where a box only just reaches the ideal crop the rounding of the
        // map can make it miss: no claim there.
        prop_assume!(bbox.intersection(&ideal).is_some_and(|r| r.area() > 1e-6));
        let map = |r: &Rect| Rect::new(
            r.x * scale + shift.0,
            r.y * scale + shift.1,
            r.w * scale,
            r.h * scale,
        );
        let here = shown(&bbox, &ideal, &crop, slack);
        let there = shown(&map(&bbox), &map(&ideal), &map(&crop), slack);
        prop_assert!((here - there).abs() < 1e-6, "{here} against {there}");
    }
}
