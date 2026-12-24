//! Tests for the assumed head of a person the bottom of the picture cuts
//! ([`assumed`]): the worked example, the bounds and the continuity of the
//! assumed head count, which boxes are guessed, the order of the rules, the
//! stored count, and people at the edges of what a picture can hold (tiny,
//! larger than the frame, crown at its top).
//!
//! The reference subject is the sermon speaker of the Mac run of
//! 2026-10-24: a box `(0.45, 0.65, 0.10, 0.35)` on a 16:9 source, cut off at
//! about the knees, for which the fill rule framed the whole visible body
//! at every size.

use super::assumed::*;
use super::*;

/// The sizes cut on an assumed head, tightest first.
const TIGHT: [ShotSize; 3] = [ShotSize::Close, ShotSize::MediumClose, ShotSize::Medium];

/// The sermon speaker: a person box the bottom edge cuts, crown in the
/// picture, clear of both sides, about 1.97 times as high as wide in pixels.
fn sermon() -> Rect {
    Rect::new(0.45, 0.65, 0.10, 0.35)
}

/// `bbox` as a person whose shot holds the assumed head count `heads`.
fn assuming(bbox: Rect, heads: f64) -> SubjectGeometry {
    SubjectGeometry {
        assumed_heads: Some(heads),
        ..SubjectGeometry::new(bbox, Extent::Person)
    }
}

/// Where the crown of `bbox` sits in the frame `r`, as a fraction of the
/// frame's height from its top.
fn crown_at(bbox: &Rect, r: &Rect) -> f64 {
    (bbox.y - r.y) / r.h
}

/// True when `inner` lies inside `outer`, to within rounding in the last
/// bits: a frame that ends on an edge of the picture is rebuilt from its
/// centre and may end one rounding step past it.
fn within(outer: &Rect, inner: &Rect) -> bool {
    let slack = 1e-12;
    inner.x >= outer.x - slack
        && inner.y >= outer.y - slack
        && inner.right() <= outer.right() + slack
        && inner.bottom() <= outer.bottom() + slack
}

#[test]
fn the_fill_rule_framed_the_whole_visible_body_at_every_size() {
    // The fault: with nothing to measure or remember, every size showed
    // the whole visible body, the head sinking toward the middle.
    let b = sermon();
    for (size, h, crown) in [
        (ShotSize::Close, 0.3804, 0.08),
        (ShotSize::MediumClose, 0.4487, 0.22),
        (ShotSize::Medium, 0.5833, 0.40),
    ] {
        let c = compose(&b, &preset(size), HD, HD);
        let r = c.rect(HD, HD);
        assert!((r.h - h).abs() < 1e-4, "{size:?}: {r:?}");
        assert!((crown_at(&b, &r) - crown).abs() < 1e-3, "{size:?}");
        assert!(r.bottom() >= b.bottom() - 1e-9, "{size:?}: all of the body");
        assert!(!c.limited_by_zoom, "{size:?}");
    }
}

#[test]
fn a_speaker_the_bottom_cuts_is_framed_down_from_the_crown() {
    let b = sermon();
    assert!(looks_truncated(&b, HD));
    assert_eq!(head_height(&b, HD), None);
    assert_eq!(assumed_visible_heads(&b, HD), Some(3.0));
    // Close needs 5.2x: drawn at the 4x ceiling, and said so.
    let close = person_crop(b, &preset(ShotSize::Close), HD, HD);
    assert!(close.limited_by_zoom);
    assert!((close.width - 0.25).abs() < 1e-12, "{}", close.width);
    assert!((close.zoom_fit - 0.77).abs() < 0.01, "{}", close.zoom_fit);
    // 1.6, 2.3 and 3 heads of b.h / 3 below the crown, each with its
    // headroom above it.
    for (size, h) in [
        (ShotSize::Close, 0.25),
        (ShotSize::MediumClose, 2.3 * 0.35 / 3.0 / 0.94),
        (ShotSize::Medium, 0.35 / 0.92),
    ] {
        let p = preset(size);
        let c = person_crop(b, &p, HD, HD);
        let r = c.rect(HD, HD);
        assert!((r.h - h).abs() < 1e-9, "{size:?}: {r:?}");
        assert!(
            (crown_at(&b, &r) - p.headroom).abs() < 1e-9,
            "{size:?}: crown at {}",
            crown_at(&b, &r)
        );
        assert!(within(&Rect::FULL, &r), "{size:?}: {r:?}");
        assert_eq!(c.limited_by_zoom, size == ShotSize::Close, "{size:?}");
    }
    // Three pictures, not one.
    let widths: Vec<f64> = TIGHT
        .iter()
        .map(|&s| person_crop(b, &preset(s), HD, HD).width)
        .collect();
    assert!(widths.windows(2).all(|w| w[1] > 1.1 * w[0]), "{widths:?}");
    // Full is the fill rule, unchanged: 0.875 high, moved up into the
    // picture, and the loosest of the four.
    let p = preset(ShotSize::Full);
    let full = person_crop(b, &p, HD, HD);
    assert_eq!(full, compose(&b, &p, HD, HD));
    assert!((full.rect(HD, HD).h - 0.875).abs() < 1e-9);
    assert!(full.width > 2.0 * widths[2]);
}

#[test]
fn the_assumed_count_is_bounded_and_never_grows_as_a_box_widens() {
    assert!((SHOULDER_HEADS - 1.875).abs() < 1e-12);
    assert_eq!(Some(MIN_ASSUMED_HEADS), cut_heads(ShotSize::Close));
    assert_eq!(Some(MAX_ASSUMED_HEADS), cut_heads(ShotSize::Medium));
    for src in [HD, 4.0 / 3.0, 1.0, 9.0 / 16.0] {
        for i in 1..=19 {
            let h = 0.05 * i as f64;
            let mut previous = f64::INFINITY;
            for j in 1..=90 {
                let w = 0.01 * j as f64;
                let b = Rect::new(0.5 - w / 2.0, 1.0 - h, w, h);
                let v = assumed_visible_heads(&b, src).unwrap();
                assert!(
                    (MIN_ASSUMED_HEADS..=MAX_ASSUMED_HEADS).contains(&v),
                    "{b:?} at {src}: {v}"
                );
                assert!(v <= previous, "{b:?} at {src}: wider, yet more heads");
                previous = v;
                // Tall enough to stand: exactly crown to waist.
                if !is_squat(&b, src) {
                    assert_eq!(v, MAX_ASSUMED_HEADS, "{b:?} at {src}");
                }
                // The assumed head is never below what the box shows.
                assert!(b.h / v >= visible_head(&b).unwrap(), "{b:?}");
            }
        }
    }
    // Squat enough: head and shoulders, the floor.
    let squat = Rect::new(0.2, 0.8, 0.6, 0.2);
    assert_eq!(assumed_visible_heads(&squat, HD), Some(MIN_ASSUMED_HEADS));
}

#[test]
fn the_count_is_continuous_across_the_squat_threshold() {
    // Boxes just either side of MIN_STANDING_ASPECT in pixels: gestures
    // that take a box across it do not change the rule by a jump.
    let h = 0.35;
    let at = |pixel_aspect: f64| {
        let w = h / (pixel_aspect * HD);
        Rect::new(0.5 - w / 2.0, 1.0 - h, w, h)
    };
    let below = at(MIN_STANDING_ASPECT * (1.0 - 1e-3));
    let above = at(MIN_STANDING_ASPECT * (1.0 + 1e-3));
    assert!(is_squat(&below, HD) && !is_squat(&above, HD));
    let lo = assumed_visible_heads(&below, HD).unwrap();
    let hi = assumed_visible_heads(&above, HD).unwrap();
    assert_eq!(hi, MAX_ASSUMED_HEADS);
    assert!(lo < hi && hi / lo - 1.0 < 2e-3, "{lo} vs {hi}");
    for size in TIGHT {
        let p = unlimited(size);
        let a = person_crop(below, &p, HD, HD).rect(HD, HD).h;
        let b = person_crop(above, &p, HD, HD).rect(HD, HD).h;
        assert!((a / b - 1.0).abs() < 2e-3, "{size:?}: {a} vs {b}");
    }
    // Half as tall in pixels: half the heads, until the floor.
    let half = assumed_visible_heads(&at(MIN_STANDING_ASPECT / 1.5), HD).unwrap();
    assert!((half - 2.0).abs() < 1e-9, "{half}");
}

#[test]
fn only_a_box_the_bottom_cuts_that_shows_its_crown_clear_of_the_sides_is_guessed() {
    let none = [
        // The top band cuts it as well: the crown may be gone.
        Rect::new(0.45, 0.005, 0.2, 0.995),
        Rect::new(0.45, -0.2, 0.2, 1.2),
        // The bottom band does not cut it.
        Rect::new(0.45, 0.3, 0.1, 0.5),
        Rect::new(0.45, 0.65, 0.1, 0.31),
        // A side edge cuts it: the width is not the body's.
        Rect::new(0.0, 0.65, 0.1, 0.35),
        Rect::new(0.9, 0.65, 0.1, 0.35),
        Rect::new(0.005, 0.65, 0.1, 0.35),
        // Empty or not finite.
        Rect::new(0.45, 0.65, 0.0, 0.35),
        Rect::new(0.45, 1.0, 0.1, 0.0),
        Rect::new(0.45, 0.65, -0.1, 0.35),
        Rect::new(0.45, 1.3, 0.1, -0.3),
        Rect::new(f64::NAN, 0.65, 0.1, 0.35),
        Rect::new(0.45, f64::NAN, 0.1, 0.35),
        Rect::new(0.45, 0.65, f64::INFINITY, 0.35),
        Rect::new(0.45, 0.65, 0.1, f64::INFINITY),
    ];
    for b in none {
        assert_eq!(assumed_visible_heads(&b, HD), None, "{b:?}");
    }
    // The band is the one that makes a box look truncated: 3% at the
    // bottom, also for a box that stops short of the edge.
    for (bottom, guessed) in [(1.0, true), (0.985, true), (0.971, true), (0.969, false)] {
        let b = Rect::new(0.45, bottom - 0.35, 0.1, 0.35);
        assert_eq!(cut_by_bottom(&b), guessed, "{bottom}");
        assert_eq!(assumed_visible_heads(&b, HD).is_some(), guessed, "{bottom}");
        assert_eq!(looks_truncated(&b, HD), guessed, "{bottom}");
    }
    // Just inside the side margin's reach and the top band's: guessed.
    assert!(assumed_visible_heads(&Rect::new(0.02, 0.65, 0.1, 0.35), HD).is_some());
    assert!(assumed_visible_heads(&Rect::new(0.88, 0.65, 0.1, 0.35), HD).is_some());
    assert!(assumed_visible_heads(&Rect::new(0.3, 0.02, 0.3, 0.98), HD).is_some());
    // An invalid source aspect is read as square, as the squat test reads
    // it: the sermon box is then 3.5 times as high as wide.
    for aspect in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(assumed_visible_heads(&sermon(), aspect), Some(3.0));
        let wide = Rect::new(0.3, 0.65, 0.35, 0.35);
        let v = assumed_visible_heads(&wide, aspect).unwrap();
        assert!((v - SHOULDER_HEADS).abs() < 1e-12, "{aspect}: {v}");
    }
}

#[test]
fn a_measured_or_a_remembered_head_comes_before_the_assumed_one() {
    // The lectern case is unchanged: a remembered head sizes a squat box,
    // whatever count the shot holds.
    let standing = half_frame_person();
    let hidden = behind_lectern();
    let head = standing.h / HEADS_PER_BODY;
    for size in SIZES {
        let p = preset(size);
        let g = SubjectGeometry {
            assumed_heads: Some(1.6),
            ..remembering(hidden, head)
        };
        assert_eq!(
            compose_subject(&g, &p, HD, HD),
            person_crop(standing, &p, HD, HD),
            "{size:?}"
        );
    }
    // A remembered head sizes a box the bottom cuts, with or without a
    // count: a whole person whose feet reach into the band keeps their
    // framing.
    let b = sermon();
    for size in SIZES {
        let p = unlimited(size);
        let g = remembering(b, 0.05);
        let both = SubjectGeometry {
            assumed_heads: Some(3.0),
            ..g
        };
        let expected = compose_person(&b, 0.05, &p, HD, HD);
        assert_eq!(compose_subject(&g, &p, HD, HD), expected, "{size:?}");
        assert_eq!(compose_subject(&both, &p, HD, HD), expected, "{size:?}");
    }
    // An untruncated box ignores both.
    for size in SIZES {
        let p = unlimited(size);
        let g = SubjectGeometry {
            assumed_heads: Some(1.6),
            ..remembering(standing, 0.01)
        };
        assert_eq!(
            compose_subject(&g, &p, HD, HD),
            person_crop(standing, &p, HD, HD),
            "{size:?}"
        );
    }
    // A memory that cannot be used is no memory: the assumed head.
    let p = unlimited(ShotSize::Close);
    for bad in [f64::NAN, 0.0, -0.1, f64::INFINITY] {
        assert_eq!(
            compose_subject(&remembering(b, bad), &p, HD, HD),
            compose_assumed(&b, 3.0, &p, HD, HD),
            "{bad}"
        );
    }
    // An object never uses a count.
    let object = SubjectGeometry {
        assumed_heads: Some(3.0),
        ..SubjectGeometry::new(b, Extent::Object)
    };
    assert_eq!(
        compose_subject(&object, &p, HD, HD),
        compose(&b, &p, HD, HD)
    );
}

#[test]
fn a_stored_count_frames_every_box_the_bottom_cuts() {
    // At a side edge, and with the top band cutting the crown: no count of
    // their own, so the fill rule, unless the shot holds one.
    let at_side = Rect::new(0.0, 0.65, 0.1, 0.35);
    let crown_at_top = Rect::new(0.3, 0.005, 0.4, 0.995);
    for b in [at_side, crown_at_top] {
        assert_eq!(framing_heads(&b, None, HD), None, "{b:?}");
        assert_eq!(framing_heads(&b, Some(2.6), HD), Some(2.6), "{b:?}");
        for size in TIGHT {
            let p = preset(size);
            assert_eq!(person_crop(b, &p, HD, HD), compose(&b, &p, HD, HD), "{b:?}");
            assert_eq!(
                compose_subject(&assuming(b, 2.6), &p, HD, HD),
                compose_assumed(&b, 2.6, &p, HD, HD),
                "{b:?} {size:?}"
            );
        }
    }
    // The stored count comes before the box's own; one that cannot be used
    // is none.
    assert_eq!(framing_heads(&sermon(), Some(2.5), HD), Some(2.5));
    for size in TIGHT {
        let p = unlimited(size);
        assert_eq!(
            compose_subject(&assuming(sermon(), 2.5), &p, HD, HD),
            compose_assumed(&sermon(), 2.5, &p, HD, HD),
            "{size:?}"
        );
        for bad in [f64::NAN, 0.0, -3.0, f64::INFINITY] {
            assert_eq!(framing_heads(&sermon(), Some(bad), HD), Some(3.0), "{bad}");
            assert_eq!(
                compose_subject(&assuming(sermon(), bad), &p, HD, HD),
                person_crop(sermon(), &p, HD, HD),
                "{size:?} {bad}"
            );
        }
    }
    // A box the bottom band does not cut never uses it: a whole body is
    // measured, a squat one keeps the fill rule.
    let p = unlimited(ShotSize::Close);
    for clear in [half_frame_person(), behind_lectern()] {
        assert_eq!(framing_heads(&clear, Some(3.0), HD), None, "{clear:?}");
        assert_eq!(
            compose_subject(&assuming(clear, 3.0), &p, HD, HD),
            person_crop(clear, &p, HD, HD),
            "{clear:?}"
        );
    }
    assert_eq!(
        person_crop(behind_lectern(), &p, HD, HD),
        compose(&behind_lectern(), &p, HD, HD)
    );
    // Full keeps the fill rule with a count too.
    let p = preset(ShotSize::Full);
    assert_eq!(
        compose_subject(&assuming(sermon(), 2.0), &p, HD, HD),
        compose(&sermon(), &p, HD, HD)
    );
}

#[test]
fn an_assumed_frame_never_reaches_below_the_box() {
    // A squat box the bottom cuts (arms out): with fewer than three heads
    // assumed, the Medium cut would fall below the picture.
    let b = Rect::new(0.35, 0.65, 0.13, 0.35);
    let v = assumed_visible_heads(&b, HD).unwrap();
    assert!(MEDIUM_CLOSE_CUT < v && v < MAX_ASSUMED_HEADS, "{v}");
    for size in TIGHT {
        let p = unlimited(size);
        let r = person_crop(b, &p, HD, HD).rect(HD, HD);
        assert!(r.bottom() <= b.bottom() + 1e-9, "{size:?}: {r:?}");
        assert!(
            (crown_at(&b, &r) - p.headroom).abs() < 1e-9,
            "{size:?}: crown at {}",
            crown_at(&b, &r)
        );
    }
    let medium = person_crop(b, &unlimited(ShotSize::Medium), HD, HD).rect(HD, HD);
    assert!((medium.h - b.h / 0.92).abs() < 1e-9, "the visible box");
    // Head and shoulders only: every size ends at the box.
    let squat = Rect::new(0.3, 0.8, 0.4, 0.2);
    assert_eq!(assumed_visible_heads(&squat, HD), Some(MIN_ASSUMED_HEADS));
    for size in TIGHT {
        let p = unlimited(size);
        let r = person_crop(squat, &p, HD, HD).rect(HD, HD);
        assert!(
            (r.bottom() - squat.bottom()).abs() < 1e-9,
            "{size:?}: {r:?}"
        );
        assert!(
            (r.h - squat.h / (1.0 - p.headroom)).abs() < 1e-9,
            "{size:?}"
        );
    }
}

#[test]
fn compose_assumed_clamps_the_count_and_falls_back_on_what_it_cannot_use() {
    let b = sermon();
    let p = unlimited(ShotSize::Close);
    // A count outside the bounds is read as the nearer bound.
    for (given, used) in [(0.5, 1.6), (1.6, 1.6), (2.2, 2.2), (3.0, 3.0), (40.0, 3.0)] {
        let r = compose_assumed(&b, given, &p, HD, HD).rect(HD, HD);
        let expected = 1.6 / used * b.h / 0.97;
        assert!((r.h - expected).abs() < 1e-9, "{given}: {r:?}");
    }
    // No count, no box, Full or the wide: the fill rule.
    for bad in [f64::NAN, 0.0, -1.0, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            compose_assumed(&b, bad, &p, HD, HD),
            compose(&b, &p, HD, HD),
            "{bad}"
        );
    }
    for empty in [
        Rect::new(0.45, 1.0, 0.1, 0.0),
        Rect::new(0.45, 1.2, 0.1, -0.2),
        Rect::new(0.45, f64::NAN, 0.1, 0.35),
    ] {
        assert_eq!(
            compose_assumed(&empty, 3.0, &p, HD, HD),
            compose(&empty, &p, HD, HD),
            "{empty:?}"
        );
    }
    for size in [ShotSize::Full, ShotSize::Wide] {
        let p = preset(size);
        assert_eq!(
            compose_assumed(&b, 3.0, &p, HD, HD),
            compose(&b, &p, HD, HD),
            "{size:?}"
        );
    }
}

#[test]
fn a_tiny_person_at_the_bottom_is_drawn_at_the_ceiling_inside_the_picture() {
    // 36 px high at 720p: every tight size needs far more than 4x.
    let tiny = Rect::new(0.5, 0.95, 0.012, 0.05);
    assert_eq!(assumed_visible_heads(&tiny, HD), Some(3.0));
    for size in TIGHT {
        let p = preset(size);
        let c = person_crop(tiny, &p, HD, HD);
        let r = c.rect(HD, HD);
        assert!(c.limited_by_zoom, "{size:?}");
        assert!((c.width - 0.25).abs() < 1e-12, "{size:?}");
        assert!(within(&Rect::FULL, &r), "{size:?}: {r:?}");
        assert!(within(&r, &tiny), "{size:?}: the person is in it");
    }
}

#[test]
fn a_person_larger_than_the_frame_is_guessed_only_on_a_stored_count() {
    // Top and bottom both cut the box: where the crown is, nobody knows.
    let larger = Rect::new(0.2, 0.0, 0.6, 1.0);
    assert!(cut_by_bottom(&larger));
    assert_eq!(assumed_visible_heads(&larger, HD), None);
    for size in TIGHT {
        // Nothing stored: the fill rule, which is the whole picture.
        let p = preset(size);
        let c = person_crop(larger, &p, HD, HD);
        assert_eq!(c, compose(&larger, &p, HD, HD), "{size:?}");
        assert_eq!(c.rect(HD, HD), Rect::FULL, "{size:?}");
        assert!(!c.limited_by_zoom, "{size:?}");
    }
    // A count stored while the crown showed: the box top is taken for the
    // crown, and the frame stays inside the picture, at its top.
    let close = compose_subject(&assuming(larger, 3.0), &preset(ShotSize::Close), HD, HD);
    let r = close.rect(HD, HD);
    assert!((r.h - 1.6 / 3.0 / 0.97).abs() < 1e-9, "{r:?}");
    assert!(r.y.abs() < 1e-12 && within(&Rect::FULL, &r), "{r:?}");
    assert!(!close.limited_by_zoom);
}

#[test]
fn a_crown_near_the_top_keeps_every_frame_inside_the_picture() {
    // A tight camera: the crown 2% below the top edge, the body running out
    // of the bottom. The looser sizes have no room for their headroom and
    // are moved down, never resized; Medium is the whole picture.
    let b = Rect::new(0.35, 0.02, 0.3, 0.98);
    assert_eq!(assumed_visible_heads(&b, HD), Some(3.0));
    let mut previous = 0.0;
    for (size, h) in [
        (ShotSize::Close, 1.6 * 0.98 / 3.0 / 0.97),
        (ShotSize::MediumClose, 2.3 * 0.98 / 3.0 / 0.94),
        (ShotSize::Medium, 1.0),
    ] {
        let c = person_crop(b, &preset(size), HD, HD);
        let r = c.rect(HD, HD);
        assert!((r.h - h).abs() < 1e-9, "{size:?}: {r:?}");
        assert!(within(&Rect::FULL, &r), "{size:?}: {r:?}");
        assert!(r.y <= b.y && b.y < r.bottom(), "{size:?}: the crown is in");
        assert!(!c.limited_by_zoom, "{size:?}");
        assert!(r.h > previous, "{size:?}: looser than the size before");
        previous = r.h;
    }
}
