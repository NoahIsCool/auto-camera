//! Tests for the edge bands of [`looks_truncated`], built on the box seen on
//! real footage: a person the frame cuts at the knees, whose box stops 1.5%
//! of the frame height short of the bottom edge. Read as a whole standing
//! body it measured a head of `0.5 / 7.5`, which asks Medium and Medium
//! close for more zoom than the 4x ceiling gives, so both were drawn at the
//! ceiling and flagged. Also here: the head of a whole body does not depend
//! on how wide its box is (see "Why the width is not used" in the module
//! docs).

use super::*;

/// A person the frame cuts at the knees: half the frame high, the box
/// ending 1.5% short of the bottom edge, 1.875 times as high as wide in
/// pixels, so not squat.
fn knee_up() -> Rect {
    Rect::new(0.4, 0.485, 0.15, 0.5)
}

/// A box `h` high whose bottom edge is `gap` above the bottom of the frame,
/// tall enough in pixels to be a standing body.
fn ending(gap: f64, h: f64) -> Rect {
    Rect::new(0.45, 1.0 - gap - h, 0.1, h)
}

#[test]
fn a_box_cut_just_short_of_the_bottom_edge_looks_truncated() {
    let b = knee_up();
    assert!((b.bottom() - 0.985).abs() < 1e-12);
    assert!(b.h >= MIN_STANDING_ASPECT * b.w * HD, "not squat");
    assert!(looks_truncated(&b, HD));
    assert_eq!(head_height(&b, HD), None);
}

#[test]
fn a_cut_box_nobody_measured_is_not_drawn_at_the_zoom_ceiling() {
    // The head of the visible part would pin both at 0.25, flagged.
    let b = knee_up();
    let tiny = b.h / HEADS_PER_BODY;
    for size in [ShotSize::Medium, ShotSize::MediumClose] {
        let p = preset(size);
        assert!(compose_person(&b, tiny, &p, HD, HD).limited_by_zoom);
        // Nothing measured, nothing remembered: the head assumed for a box
        // the bottom of the picture cuts, crown to waist at most, which is
        // tighter than the fill rule and still within the ceiling.
        let c = person_crop(b, &p, HD, HD);
        let assumed = assumed::compose_assumed(&b, 3.0, &p, HD, HD);
        assert_eq!(c, assumed, "{size:?}: the assumed head");
        assert!(c.width < compose(&b, &p, HD, HD).width, "{size:?}");
        assert!(!c.limited_by_zoom, "{size:?}");
    }
    let medium = person_crop(b, &preset(ShotSize::Medium), HD, HD);
    let mcu = person_crop(b, &preset(ShotSize::MediumClose), HD, HD);
    assert!(medium.width > 1.2 * mcu.width, "two different shots");
    // The close-up is a third one, and reachable too (3.6x).
    let close = person_crop(b, &preset(ShotSize::Close), HD, HD);
    assert!(!close.limited_by_zoom, "{}", close.zoom_fit);
    assert!(mcu.width > 1.2 * close.width, "three different shots");
}

#[test]
fn the_bottom_band_is_three_percent_and_the_top_band_one() {
    assert_eq!(BOTTOM_MARGIN, 0.03);
    assert_eq!(TOP_MARGIN, 0.01);
    // Bottom: inside the band, on the edge and beyond it.
    for gap in [0.025, 0.015, 0.005, 0.0, -0.02] {
        assert!(looks_truncated(&ending(gap, 0.5), HD), "{gap}");
    }
    for gap in [0.035, 0.05, 0.2] {
        assert!(!looks_truncated(&ending(gap, 0.5), HD), "{gap}");
    }
    // Top: a crown 2% below the edge is a crown; 0.5% is the edge.
    assert!(!looks_truncated(&Rect::new(0.45, 0.02, 0.1, 0.6), HD));
    assert!(looks_truncated(&Rect::new(0.45, 0.005, 0.1, 0.6), HD));
    assert!(looks_truncated(&Rect::new(0.45, -0.1, 0.1, 0.6), HD));
}

#[test]
fn a_whole_person_in_the_band_keeps_their_framing_once_remembered() {
    // Feet 2% above the bottom edge: read as cut, but the remembered head
    // and the visible bound are both the head the box shows.
    let b = ending(0.02, 0.5);
    assert!(looks_truncated(&b, HD));
    let own = b.h / HEADS_PER_BODY;
    for size in SIZES {
        let p = preset(size);
        assert_eq!(
            compose_subject(&remembering(b, own), &p, HD, HD),
            compose_person(&b, own, &p, HD, HD),
            "{size:?}"
        );
    }
}

/// The whole-person boxes of the framing and engine tests, as
/// `(width, height)`: pixel height over width from 2.1 to 3.4 on 16:9.
const WHOLE_PEOPLE: [(f64, f64); 8] = [
    (0.1, 0.5),
    (0.2, 0.94),
    (0.1, 0.6),
    (0.12, 0.7),
    (0.2, 0.8),
    (0.12, 0.65),
    (0.2, 0.9),
    (0.08, 0.3),
];

#[test]
fn the_head_of_a_whole_body_does_not_depend_on_its_width() {
    for (w, h) in WHOLE_PEOPLE {
        let b = Rect::new(0.4, 0.02, w, h);
        assert!(!looks_truncated(&b, HD), "{b:?}");
        assert_eq!(head_height(&b, HD), Some(h / HEADS_PER_BODY), "{b:?}");
        // Arms out, a guitar: wider, down to the squattest standing body.
        let widest = h / (MIN_STANDING_ASPECT * HD);
        for k in 0..=10 {
            let wider = Rect::new(0.2, 0.02, w + (widest - w) * k as f64 / 10.5, h);
            assert_eq!(head_height(&wider, HD), Some(h / HEADS_PER_BODY), "{k}");
            assert_eq!(visible_head(&wider), Some(h / HEADS_PER_BODY), "{k}");
        }
    }
}
