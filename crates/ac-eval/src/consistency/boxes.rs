//! When two boxes are the same place: the three questions every count of
//! [`super`] asks of a pair of boxes.
//!
//! # Theory
//!
//! A detection and a subject's box, or two detections a look apart, are
//! never equal: the detector's box breathes by a few pixels from look to
//! look, and the tracker follows a patch, not an outline. So "the subject
//! is on the detection" has to be a rule with a threshold, and the rule is
//! here once, so that every count reads the picture the same way:
//!
//! * [`on`]: the boxes overlap by an IoU of at least a gate. For two boxes
//!   that are both *narrow* (under [`Rules::narrow_width`] of the frame's
//!   width, a microphone or a stand seen from the back of the room)
//!   overlap says nothing: ten pixels wide and found six pixels aside,
//!   a box shares a fifth of its area with itself. Two narrow boxes are
//!   therefore also on each other when they are [`near`].
//! * [`near`]: the centres are at most one box width apart sideways and
//!   one box height apart vertically, taking the wider box's width and the
//!   taller one's height. Sideways and vertical distances are judged
//!   separately because a width is a fraction of the frame's width and a
//!   height of its height: one number for both would depend on the
//!   picture's shape, which a trace does not carry.
//! * [`usable`]: a box takes part only when its four numbers are finite
//!   and its size is positive. Anything else is on nothing and near
//!   nothing.
//!
//! # At the thresholds
//!
//! Every rule here is a cliff. A box whose overlap with its thing wanders
//! around the gate is on it at one look and off it at the next, and a
//! thing about [`Rules::narrow_width`] wide is judged by distance at one
//! look and by overlap at the next, when its box comes out a pixel wider.
//! The counts built on these rules inherit that: a count that changes by
//! one or two between two builds can be a box that crossed a gate by a
//! hair, which is why [`compare`](super::compare()) takes a tolerance per
//! metric.
//!
//! # Invariants
//!
//! * The three predicates are symmetric in their boxes, and false whenever
//!   a box is not [`usable`]: no NaN decides anything.
//! * [`on`] with a lower gate holds wherever it holds with a higher one,
//!   and two narrow boxes that are [`near`] are on each other at any gate.

use ac_core::Rect;

use super::Rules;

/// Whether `r` can be compared with another box: its corners are finite
/// and it has a width and a height above zero.
pub fn usable(r: &Rect) -> bool {
    [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
        .iter()
        .all(|v| v.is_finite())
        && r.w > 0.0
        && r.h > 0.0
}

/// Whether `a` and `b` are near each other: their centres at most the
/// wider one's width apart sideways and the taller one's height apart
/// vertically; see the module docs. False when either is not [`usable`].
pub fn near(a: &Rect, b: &Rect) -> bool {
    if !(usable(a) && usable(b)) {
        return false;
    }
    let (ca, cb) = (a.center(), b.center());
    // Written so that a distance that is no number (two centres at
    // infinity) is not near.
    (ca.x - cb.x).abs() <= a.w.max(b.w) && (ca.y - cb.y).abs() <= a.h.max(b.h)
}

/// How much `a` and `b` overlap, as an IoU in `0..=1`; 0 when either is not
/// [`usable`] or the overlap is no number (boxes too large to have a
/// finite area).
pub fn overlap(a: &Rect, b: &Rect) -> f64 {
    if !(usable(a) && usable(b)) {
        return 0.0;
    }
    let iou = a.iou(b);
    if iou.is_finite() {
        iou.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Whether `a` and `b` are on each other at the IoU `gate`: they overlap
/// by at least `gate`, or both are narrower than `rules.narrow_width` and
/// [`near`]; see the module docs.
pub fn on(a: &Rect, b: &Rect, gate: f64, rules: &Rules) -> bool {
    if !(usable(a) && usable(b)) {
        return false;
    }
    overlap(a, b) >= gate || (a.w < rules.narrow_width && b.w < rules.narrow_width && near(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default rules.
    fn rules() -> Rules {
        Rules::default()
    }

    #[test]
    fn a_box_needs_finite_corners_and_a_size() {
        assert!(usable(&Rect::new(0.1, 0.2, 0.3, 0.4)));
        assert!(usable(&Rect::new(-0.5, 2.0, 0.3, 0.4)), "off the frame");
        for bad in [
            Rect::new(f64::NAN, 0.2, 0.3, 0.4),
            Rect::new(0.1, f64::INFINITY, 0.3, 0.4),
            Rect::new(0.1, 0.2, f64::NAN, 0.4),
            Rect::new(0.1, 0.2, 0.3, f64::NEG_INFINITY),
            Rect::new(0.1, 0.2, 0.0, 0.4),
            Rect::new(0.1, 0.2, 0.3, -0.4),
            // Finite corners whose far edge is not.
            Rect::new(f64::MAX, 0.2, f64::MAX, 0.4),
        ] {
            assert!(!usable(&bad), "{bad:?}");
        }
    }

    #[test]
    fn overlap_decides_for_wide_boxes_at_the_gate() {
        // Two boxes a quarter wide, the second an eighth to the right:
        // they share half their width, an IoU of 1/3. (Eighths are exact
        // in binary, so the gates below are met to the last bit.)
        let a = Rect::new(0.125, 0.125, 0.25, 0.5);
        let b = Rect::new(0.25, 0.125, 0.25, 0.5);
        assert!((overlap(&a, &b) - 1.0 / 3.0).abs() < 1e-12);
        assert!(on(&a, &b, 0.3, &rules()) && on(&b, &a, 0.3, &rules()));
        assert!(!on(&a, &b, 0.5, &rules()), "not at the stricter gate");
        // Exactly at the gate counts: three eighths wide and an eighth
        // aside is an IoU of exactly a half.
        let c = Rect::new(0.125, 0.125, 0.375, 0.5);
        let d = Rect::new(0.25, 0.125, 0.375, 0.5);
        assert_eq!(overlap(&c, &d), 0.5);
        assert!(on(&c, &d, 0.5, &rules()) && !on(&c, &d, 0.5001, &rules()));
        assert_eq!(overlap(&a, &a), 1.0);
        assert!(on(&a, &a, 1.0, &rules()));
        // Near, but wide: nearness is only for narrow boxes.
        let e = Rect::new(0.3125, 0.125, 0.25, 0.5);
        assert!(near(&a, &e) && !on(&a, &e, 0.3, &rules()));
        // Apart: no overlap at all.
        let f = Rect::new(0.5, 0.125, 0.25, 0.5);
        assert_eq!(overlap(&a, &f), 0.0);
        assert!(!on(&a, &f, 0.3, &rules()));
    }

    #[test]
    fn narrow_boxes_are_on_each_other_when_near() {
        // A microphone 0.008 wide, found 0.006 to the side: IoU 0.14.
        let a = Rect::new(0.500, 0.4, 0.008, 0.06);
        let b = Rect::new(0.506, 0.4, 0.008, 0.06);
        assert!(overlap(&a, &b) < 0.3);
        assert!(on(&a, &b, 0.3, &rules()) && on(&a, &b, 0.5, &rules()));
        // A second microphone 0.015 away is another place.
        let c = Rect::new(0.515, 0.4, 0.008, 0.06);
        assert!(!near(&a, &c) && !on(&a, &c, 0.3, &rules()));
        // In line, but more than the taller one's height above.
        let above = Rect::new(0.500, 0.3, 0.008, 0.06);
        assert!(!near(&a, &above) && !on(&a, &above, 0.3, &rules()));
        // A box at the narrow width is not narrow: overlap decides.
        let wide = Rect::new(0.500, 0.4, 0.02, 0.06);
        let aside = Rect::new(0.515, 0.4, 0.02, 0.06);
        assert!(near(&wide, &aside) && !on(&wide, &aside, 0.3, &rules()));
    }

    #[test]
    fn near_takes_the_wider_width_and_the_taller_height() {
        let small = Rect::new(0.50, 0.50, 0.02, 0.02);
        // Its centre is 0.09 from the big box's, inside the big box's
        // width of 0.1, though far more than its own.
        let big = Rect::new(0.37, 0.46, 0.1, 0.1);
        assert!(near(&small, &big) && near(&big, &small));
        // At exactly one width apart it is still near; a hair further
        // not. (Eighths again, so that "exactly" is exact.)
        let here = Rect::new(0.5, 0.5, 0.125, 0.125);
        assert!(near(&here, &Rect::new(0.625, 0.5, 0.125, 0.125)));
        assert!(!near(&here, &Rect::new(0.626, 0.5, 0.125, 0.125)));
        // The same vertically, by the height.
        assert!(near(&here, &Rect::new(0.5, 0.625, 0.125, 0.125)));
        assert!(!near(&here, &Rect::new(0.5, 0.626, 0.125, 0.125)));
        // Both distances must hold: a width aside and a height down is
        // near, a width aside and more than a height down is not.
        assert!(near(&here, &Rect::new(0.625, 0.625, 0.125, 0.125)));
        assert!(!near(&here, &Rect::new(0.625, 0.75, 0.125, 0.125)));
    }

    #[test]
    fn near_is_measured_by_the_taller_of_the_two_boxes() {
        let tall = Rect::new(0.5, 0.5, 0.125, 0.5);
        let short = Rect::new(0.5, 0.875, 0.125, 0.125);
        assert!(near(&tall, &short) && near(&short, &tall));
    }

    #[test]
    fn a_box_that_is_no_box_is_on_nothing() {
        let good = Rect::new(0.1, 0.1, 0.2, 0.2);
        let huge = Rect::new(0.0, 0.0, 1e200, 1e200);
        for bad in [
            Rect::new(f64::NAN, 0.1, 0.2, 0.2),
            Rect::new(0.1, 0.1, 0.0, 0.2),
            Rect::new(0.1, 0.1, f64::INFINITY, 0.2),
        ] {
            assert!(!near(&good, &bad) && !near(&bad, &good), "{bad:?}");
            assert!(!on(&good, &bad, 0.3, &rules()) && !on(&bad, &bad, 0.3, &rules()));
            assert_eq!(overlap(&good, &bad), 0.0);
        }
        // Finite, but its area is not: the overlap is 0, not NaN.
        assert_eq!(overlap(&huge, &huge), 0.0);
        assert!(overlap(&good, &huge).abs() < 1e-12);
    }
}
