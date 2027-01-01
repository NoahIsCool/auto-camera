//! Tests of the areas a source ignores: the cover of a box, the threshold,
//! what a list of rectangles must be, and the cover against a count of
//! points.

use super::*;

/// Areas made of `rects`, which must be valid.
fn areas(rects: &[Rect]) -> IgnoredAreas {
    IgnoredAreas::new(rects.to_vec()).expect("valid areas")
}

/// True when `a` and `b` differ by rounding only.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn no_areas_ignore_nothing() {
    let none = IgnoredAreas::default();
    assert!(none.is_empty());
    assert!(none.rects().is_empty());
    assert_eq!(none.covered(&Rect::FULL), 0.0);
    assert!(!none.ignores(&Rect::FULL));
    assert_eq!(areas(&[]), none);
}

#[test]
fn a_box_inside_an_area_is_covered_and_one_outside_is_not() {
    let audience = areas(&[Rect::new(0.0, 0.7, 1.0, 0.3)]);
    assert!(!audience.is_empty());
    let head = Rect::new(0.4, 0.75, 0.05, 0.1);
    assert!(
        close(audience.covered(&head), 1.0),
        "{}",
        audience.covered(&head)
    );
    assert!(audience.ignores(&head));
    let on_stage = Rect::new(0.4, 0.2, 0.1, 0.4);
    assert_eq!(audience.covered(&on_stage), 0.0);
    assert!(!audience.ignores(&on_stage));
    // One that only touches the area's edge is outside it.
    let above = Rect::new(0.4, 0.5, 0.1, 0.2);
    assert_eq!(audience.covered(&above), 0.0);
}

#[test]
fn the_cover_is_the_share_of_the_box_that_lies_in_the_area() {
    let left = areas(&[Rect::new(0.0, 0.0, 0.5, 1.0)]);
    assert!(close(left.covered(&Rect::new(0.25, 0.25, 0.5, 0.5)), 0.5));
    assert!(close(left.covered(&Rect::new(0.375, 0.0, 0.5, 0.25)), 0.25));
    // A corner of the box in a corner of the area.
    let corner = areas(&[Rect::new(0.5, 0.5, 0.5, 0.5)]);
    assert!(close(
        corner.covered(&Rect::new(0.25, 0.25, 0.5, 0.5)),
        0.25
    ));
}

#[test]
fn overlapping_areas_are_not_counted_twice() {
    // Two rectangles that overlap in the middle quarter of the box's
    // width: together they cover its left three quarters.
    let both = areas(&[
        Rect::new(0.0, 0.0, 0.5, 1.0),
        Rect::new(0.25, 0.0, 0.5, 1.0),
    ]);
    let bbox = Rect::new(0.0, 0.25, 1.0, 0.5);
    assert!(close(both.covered(&bbox), 0.75), "{}", both.covered(&bbox));
    // The same rectangle twice covers what it covers once.
    let twice = areas(&[Rect::new(0.0, 0.0, 0.5, 1.0); 2]);
    assert!(close(twice.covered(&bbox), 0.5));
    // One inside the other adds nothing.
    let nested = areas(&[
        Rect::new(0.0, 0.0, 0.5, 1.0),
        Rect::new(0.125, 0.25, 0.25, 0.25),
    ]);
    assert!(close(nested.covered(&bbox), 0.5));
}

#[test]
fn areas_side_by_side_cover_a_box_that_lies_across_them() {
    // An audience that wraps round a corner of the stage: two rectangles,
    // and someone who sits where they meet.
    let wrapped = areas(&[
        Rect::new(0.0, 0.75, 0.5, 0.25),
        Rect::new(0.5, 0.5, 0.5, 0.5),
    ]);
    let across = Rect::new(0.4375, 0.8125, 0.125, 0.125);
    assert!(close(wrapped.covered(&across), 1.0));
    assert!(wrapped.ignores(&across));
    // Neither alone has four fifths of it.
    for one in wrapped.rects() {
        assert!(!areas(&[*one]).ignores(&across));
    }
    // An L of two rectangles on the whole picture: its two arms have a
    // quarter each, less the corner they share.
    let ell = areas(&[
        Rect::new(0.0, 0.0, 0.25, 1.0),
        Rect::new(0.0, 0.75, 1.0, 0.25),
    ]);
    let bbox = Rect::new(0.0, 0.0, 1.0, 1.0);
    assert!(close(ell.covered(&bbox), 0.25 + 0.25 - 0.0625));
}

#[test]
fn a_box_is_ignored_from_four_fifths_of_it() {
    assert_eq!(IgnoredAreas::INSIDE, 0.8);
    // Numbers that a double holds exactly: the area has four of the box's
    // five eighths, which is four fifths to the last bit.
    let area = areas(&[Rect::new(0.0, 0.0, 0.5, 1.0)]);
    let at = Rect::new(0.0, 0.25, 0.625, 0.5);
    assert_eq!(area.covered(&at), 0.8);
    assert!(area.ignores(&at));
    // Moved out of it by a thousandth of the picture, it stays.
    let under = Rect::new(1.0 / 1024.0, 0.25, 0.625, 0.5);
    assert!(area.covered(&under) < 0.8);
    assert!(area.covered(&under) > 0.79);
    assert!(!area.ignores(&under));
    // And an area that much wider has more than four fifths of the first.
    let wider = areas(&[Rect::new(0.0, 0.0, 0.5 + 1.0 / 1024.0, 1.0)]);
    assert!(wider.covered(&at) > 0.8);
    assert!(wider.covered(&at) < 0.81);
    assert!(wider.ignores(&at));
}

#[test]
fn a_face_on_a_screen_goes_and_the_speaker_in_front_of_it_stays() {
    let screen = areas(&[Rect::new(0.6, 0.1, 0.3, 0.3)]);
    // The detector's box reaches a little past the drawn rectangle.
    let face = Rect::new(0.68, 0.12, 0.12, 0.29);
    assert!(screen.covered(&face) > 0.9);
    assert!(screen.ignores(&face));
    // Someone who stands in front of the screen: the middle of their box
    // is on it, and more than a third of them is below it.
    let speaker = Rect::new(0.7, 0.15, 0.1, 0.45);
    let middle = speaker.center();
    assert!(middle.y < 0.4 && middle.x > 0.6 && middle.x < 0.9);
    assert!(screen.covered(&speaker) < 0.6);
    assert!(!screen.ignores(&speaker));
    // Feet in the rectangle over the audience do not take a performer.
    let audience = areas(&[Rect::new(0.0, 0.8, 1.0, 0.2)]);
    assert!(!audience.ignores(&Rect::new(0.3, 0.4, 0.1, 0.45)));
}

#[test]
fn a_box_without_area_or_with_a_number_that_is_none_is_never_ignored() {
    let all = areas(&[Rect::FULL]);
    assert!(all.ignores(&Rect::new(0.2, 0.2, 0.1, 0.1)));
    for bad in [
        Rect::new(0.2, 0.2, 0.0, 0.1),
        Rect::new(0.2, 0.2, 0.1, 0.0),
        Rect::new(0.2, 0.2, -0.1, 0.1),
        Rect::new(0.2, 0.2, 0.1, -0.1),
        Rect::new(0.2, 0.2, -0.1, -0.1),
        Rect::new(1e300, 0.2, 0.1, 0.1),
        Rect::new(f64::NAN, 0.2, 0.1, 0.1),
        Rect::new(0.2, f64::NAN, 0.1, 0.1),
        Rect::new(0.2, 0.2, f64::NAN, 0.1),
        Rect::new(0.2, 0.2, 0.1, f64::NAN),
        Rect::new(f64::INFINITY, 0.2, 0.1, 0.1),
        Rect::new(0.2, f64::NEG_INFINITY, 0.1, 0.1),
        Rect::new(0.2, 0.2, f64::INFINITY, 0.1),
        Rect::new(0.2, 0.2, 0.1, f64::INFINITY),
    ] {
        assert_eq!(all.covered(&bad), 0.0, "{bad:?}");
        assert!(!all.ignores(&bad), "{bad:?}");
    }
}

#[test]
fn a_list_of_rectangles_is_checked() {
    let good = Rect::new(0.1, 0.1, 0.2, 0.2);
    // The numbers are written out: the docs and the window name them.
    assert!(IgnoredAreas::new(vec![good; 8]).is_ok());
    assert_eq!(
        IgnoredAreas::new(vec![good; 9]),
        Err(AreaError::TooMany { given: 9, max: 8 })
    );
    assert_eq!(
        IgnoredAreas::new(vec![good; 20]),
        Err(AreaError::TooMany { given: 20, max: 8 })
    );
    for none in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for bad in [
            Rect::new(none, 0.1, 0.2, 0.2),
            Rect::new(0.1, none, 0.2, 0.2),
            Rect::new(0.1, 0.1, none, 0.2),
            Rect::new(0.1, 0.1, 0.2, none),
        ] {
            assert_eq!(
                IgnoredAreas::new(vec![good, bad]),
                Err(AreaError::NotANumber { index: 1 }),
                "{bad:?}"
            );
        }
    }
    for flat in [
        Rect::new(0.1, 0.1, 0.0, 0.2),
        Rect::new(0.1, 0.1, 0.2, 0.0),
        Rect::new(0.1, 0.1, -0.2, 0.2),
        Rect::new(0.1, 0.1, 0.2, -0.2),
    ] {
        assert_eq!(
            IgnoredAreas::new(vec![flat]),
            Err(AreaError::NoSize { index: 0 }),
            "{flat:?}"
        );
    }
    for away in [
        Rect::new(5.0, 0.1, 0.2, 0.2),
        Rect::new(0.1, -2.0, 0.2, 1.0),
        Rect::new(-0.5, 0.1, 0.25, 0.2),
        // Its edge lies on the picture's: nothing of it is inside.
        Rect::new(1.0, 0.1, 0.2, 0.2),
        Rect::new(0.1, -0.2, 0.2, 0.2),
    ] {
        assert_eq!(
            IgnoredAreas::new(vec![good, good, away]),
            Err(AreaError::Outside { index: 2 }),
            "{away:?}"
        );
    }
    // The first fault found is the one told.
    assert_eq!(
        IgnoredAreas::new(vec![
            Rect::new(5.0, 0.1, 0.2, 0.2),
            Rect::new(0.1, 0.1, 0.0, 0.2)
        ]),
        Err(AreaError::Outside { index: 0 })
    );
}

#[test]
fn a_rectangle_may_reach_past_the_picture_and_reads_back_as_given() {
    let over = [
        Rect::new(-0.1, 0.7, 1.2, 0.5),
        Rect::new(0.9, -0.1, 0.3, 0.3),
    ];
    let a = areas(&over);
    assert_eq!(a.rects(), &over);
    assert!(a.ignores(&Rect::new(0.0, 0.8, 0.1, 0.2)));
    assert!(a.ignores(&Rect::new(0.92, 0.0, 0.08, 0.15)));
    assert!(!a.ignores(&Rect::new(0.5, 0.2, 0.1, 0.3)));
}

#[test]
fn the_messages_say_which_area_and_why() {
    let text = |e: AreaError| e.to_string();
    assert_eq!(
        text(AreaError::TooMany { given: 9, max: 8 }),
        "9 areas, at most 8 allowed"
    );
    assert_eq!(
        text(AreaError::NotANumber { index: 3 }),
        "area 4 has a number that is none"
    );
    assert_eq!(
        text(AreaError::NoSize { index: 0 }),
        "area 1 needs a width and a height above 0"
    );
    assert_eq!(
        text(AreaError::Outside { index: 1 }),
        "area 2 lies outside the picture (0 to 1 on both axes)"
    );
}

/// A generator of numbers in `0.0..1.0` that is the same on every run.
struct Numbers(u64);

impl Numbers {
    /// The next number.
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A rectangle that lies on the picture, at least `least` wide and
    /// high.
    fn rect(&mut self, least: f64) -> Rect {
        let (w, h) = (
            least + self.next() * (0.6 - least),
            least + self.next() * (0.6 - least),
        );
        Rect::new(self.next() * (1.0 - w), self.next() * (1.0 - h), w, h)
    }
}

/// The share of a grid of `n` by `n` points on `bbox` that lie in one of
/// `rects`: the cover, counted.
fn counted(rects: &[Rect], bbox: &Rect, n: u32) -> f64 {
    let mut inside = 0u32;
    for i in 0..n {
        for j in 0..n {
            let x = bbox.x + bbox.w * (f64::from(i) + 0.5) / f64::from(n);
            let y = bbox.y + bbox.h * (f64::from(j) + 0.5) / f64::from(n);
            let hit = rects
                .iter()
                .any(|r| x > r.x && x < r.right() && y > r.y && y < r.bottom());
            inside += u32::from(hit);
        }
    }
    f64::from(inside) / f64::from(n * n)
}

#[test]
fn the_cover_is_what_counting_points_finds() {
    let mut numbers = Numbers(7);
    let mut some_between = 0;
    for case in 0..300 {
        let n = 1 + case % IgnoredAreas::MAX;
        let rects: Vec<Rect> = (0..n).map(|_| numbers.rect(0.05)).collect();
        let a = areas(&rects);
        let bbox = numbers.rect(0.02);
        let (exact, count) = (a.covered(&bbox), counted(&rects, &bbox, 160));
        assert!((0.0..=1.0).contains(&exact), "case {case}: {exact}");
        // A grid of 160 points a side places each edge to within a point.
        assert!(
            (exact - count).abs() < 0.03,
            "case {case}: {exact} against {count} counted, {rects:?} on {bbox:?}"
        );
        some_between += u32::from(exact > 0.05 && exact < 0.95);
    }
    assert!(some_between > 100, "{some_between} of the cases say little");
}

#[test]
fn one_more_area_never_lowers_the_cover() {
    let mut numbers = Numbers(11);
    for case in 0..200 {
        let mut rects: Vec<Rect> = Vec::new();
        let bbox = numbers.rect(0.02);
        let mut before = 0.0;
        for _ in 0..IgnoredAreas::MAX {
            rects.push(numbers.rect(0.05));
            let now = areas(&rects).covered(&bbox);
            assert!(
                now >= before - 1e-12,
                "case {case}: {before} fell to {now} with {rects:?} on {bbox:?}"
            );
            before = now;
        }
    }
}

#[test]
fn the_order_of_the_areas_does_not_change_the_cover() {
    let mut numbers = Numbers(13);
    for case in 0..100 {
        let rects: Vec<Rect> = (0..5).map(|_| numbers.rect(0.05)).collect();
        let bbox = numbers.rect(0.02);
        let forward = areas(&rects).covered(&bbox);
        let mut turned = rects.clone();
        turned.reverse();
        let backward = areas(&turned).covered(&bbox);
        assert!(
            close(forward, backward),
            "case {case}: {forward} and {backward}"
        );
    }
}
