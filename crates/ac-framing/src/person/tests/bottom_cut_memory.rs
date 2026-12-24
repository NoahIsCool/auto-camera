//! Tests for the assumed head count a [`HeadMemory`] keeps for the boxes the
//! bottom of the picture cuts ([`HeadMemory::assumed_heads`]): seeded by the
//! first box that can be guessed, a plain average while young and
//! half-life smoothed once old, untouched by every other box, and apart
//! from the remembered head.
//!
//! The weights are the head's own ([`memory`](super::memory) has them); what
//! is pinned here is that a guess gets no more trust than a measurement
//! does: the first box does not set the count for good.

use super::assumed::*;
use super::*;

/// The default half-life of the head memory, in seconds.
const HALF_LIFE: f64 = 5.0;

/// One frame at 30 Hz, in seconds.
const FRAME: f64 = 1.0 / 30.0;

/// A speaker the bottom of the picture cuts at about the knees, arms down:
/// tall enough in pixels to stand, so the box's own count is 3.
fn arms_down() -> Rect {
    let b = Rect::new(0.45, 0.65, 0.1, 0.35);
    assert_eq!(assumed_visible_heads(&b, HD), Some(3.0));
    b
}

/// The speaker of [`arms_down`] in a squat box (arms out) whose own count is
/// `heads`, strictly between the floor and the cap.
fn arms_out(heads: f64) -> Rect {
    assert!(MIN_ASSUMED_HEADS < heads && heads < MAX_ASSUMED_HEADS);
    let h = 0.35;
    let w = h * SHOULDER_HEADS / (heads * HD);
    let b = Rect::new(0.5 - w / 2.0, 1.0 - h, w, h);
    let own = assumed_visible_heads(&b, HD).unwrap();
    assert!((own - heads).abs() < 1e-12, "{b:?}: {own}");
    b
}

/// Shows `m` the box `b` for `seconds`, one frame at a time; returns the
/// count it then holds.
fn watch(m: &mut HeadMemory, b: &Rect, seconds: f64) -> f64 {
    for _ in 0..(seconds / FRAME).round() as usize {
        m.observe(b, HD, HALF_LIFE, FRAME);
    }
    m.assumed_heads().unwrap()
}

/// Person boxes with no count of their own: whole, behind a lectern, cut
/// by the top of the picture as well, cut by a side edge, empty and not
/// finite.
fn not_guessed() -> [Rect; 7] {
    [
        half_frame_person(),
        behind_lectern(),
        Rect::new(0.3, 0.0, 0.4, 1.0),
        Rect::new(0.0, 0.65, 0.1, 0.35),
        Rect::new(0.9, 0.65, 0.1, 0.35),
        Rect::new(0.45, 1.0, 0.1, 0.0),
        Rect::new(0.45, f64::NAN, 0.1, 0.35),
    ]
}

#[test]
fn the_first_box_that_can_be_guessed_seeds_the_count() {
    let mut m = HeadMemory::new();
    assert_eq!(m.assumed_heads(), None);
    // Boxes with no count of their own cannot seed it.
    for b in not_guessed() {
        m.observe(&b, HD, HALF_LIFE, 1.0);
        assert_eq!(m.assumed_heads(), None, "{b:?}");
    }
    // The first that has one does, whatever the time step.
    for dt in [FRAME, 0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut m = HeadMemory::new();
        m.observe(&arms_out(2.4), HD, HALF_LIFE, dt);
        let seeded = m.assumed_heads().unwrap();
        assert!((seeded - 2.4).abs() < 1e-12, "{dt}: {seeded}");
    }
}

#[test]
fn a_first_box_is_outweighed_by_a_second_of_other_boxes() {
    // The first box caught the speaker with their arms out, or caught them
    // arms down before a second of gesturing: one frame of it, and a second
    // later it weighs one part in 31. It does not set the count for good.
    for (first, then) in [(1.8, 3.0), (2.9, 2.0)] {
        let mut m = HeadMemory::new();
        m.observe(&arms_out(first), HD, HALF_LIFE, FRAME);
        let seeded = m.assumed_heads().unwrap();
        assert!((seeded - first).abs() < 1e-12, "{first}: seeded {seeded}");
        let b = if then == 3.0 {
            arms_down()
        } else {
            arms_out(then)
        };
        let count = watch(&mut m, &b, 1.0);
        let expected = then + (first - then) / 31.0;
        assert!((count - expected).abs() < 1e-9, "{first}: {count}");
    }
}

#[test]
fn every_second_of_a_young_count_weighs_the_same() {
    // One second at 2.0, two at 3.0, one at 2.4: their average, however the
    // time is cut into steps.
    let average = (2.0 + 2.0 * 3.0 + 2.4) / 4.0;
    for steps in [1, 3, 30] {
        let mut m = HeadMemory::new();
        for (b, seconds) in [
            (arms_out(2.0), 1.0),
            (arms_down(), 2.0),
            (arms_out(2.4), 1.0),
        ] {
            for _ in 0..steps {
                m.observe(&b, HD, HALF_LIFE, seconds / steps as f64);
            }
        }
        let count = m.assumed_heads().unwrap();
        assert!((count - average).abs() < 1e-9, "{steps}: {count}");
    }
}

#[test]
fn an_old_count_forgets_with_the_half_life() {
    // After a long look, a second with the arms out moves the count
    // 1 - 2^(-1/5) of the way, about an eighth: a gesture does not pump
    // the zoom. A half-life moves it half way.
    let mut m = HeadMemory::new();
    watch(&mut m, &arms_down(), 30.0);
    assert_eq!(m.assumed_heads(), Some(3.0));
    let second = watch(&mut m, &arms_out(2.0), 1.0);
    let moved = (3.0 - second) / (3.0 - 2.0);
    assert!((moved - (1.0 - 0.5_f64.powf(0.2))).abs() < 1e-9, "{moved}");
    let half = watch(&mut m, &arms_out(2.0), HALF_LIFE - 1.0);
    assert!((half - 2.5).abs() < 1e-9, "{half}");
}

#[test]
fn boxes_that_cannot_be_guessed_leave_the_count_alone_and_add_no_weight() {
    let mut m = HeadMemory::new();
    m.observe(&arms_out(2.0), HD, HALF_LIFE, FRAME);
    let seeded = m.assumed_heads();
    // A minute at the side of the picture, behind a lectern, in full view:
    // nothing about how much of the body the bottom of the picture cuts.
    for b in not_guessed() {
        for _ in 0..300 {
            m.observe(&b, HD, HALF_LIFE, FRAME);
            assert_eq!(m.assumed_heads(), seeded, "{b:?}");
        }
    }
    // The one frame that made it still weighs one frame.
    let count = watch(&mut m, &arms_down(), 1.0);
    assert!((count - (3.0 - 1.0 / 31.0)).abs() < 1e-9, "{count}");
}

#[test]
fn the_count_and_the_head_never_touch_each_other() {
    // Boxes the bottom cuts make a count and no head.
    let mut m = HeadMemory::new();
    assert_eq!(m.observe(&arms_down(), HD, HALF_LIFE, FRAME), None);
    watch(&mut m, &arms_down(), 10.0);
    assert_eq!(m.get(), None);
    assert_eq!(m.assumed_heads(), Some(3.0));
    // A whole body makes a head and leaves the count alone; the head is the
    // one it measures, not the count's `b.h / 3`.
    let head = m.observe(&half_frame_person(), HD, HALF_LIFE, FRAME);
    assert_eq!(head, Some(0.5 / HEADS_PER_BODY));
    assert_eq!(m.assumed_heads(), Some(3.0));
    // With a head larger than the cut box shows, a minute of cut boxes
    // moves the count and not the head.
    let before = m.get();
    let count = watch(&mut m, &arms_out(2.0), 60.0);
    assert!(count < 2.01, "{count}");
    assert_eq!(m.get(), before);
    // A memory that only ever saw whole bodies holds no count.
    let mut whole = HeadMemory::new();
    for _ in 0..300 {
        whole.observe(&half_frame_person(), HD, HALF_LIFE, FRAME);
    }
    assert_eq!(whole.assumed_heads(), None);
    // The rise of the head toward what a cut box shows is the head's own
    // rule, the same with or without a count: `b.h / 7.5`, never `b.h / 3`.
    let tall_cut = Rect::new(0.4, 0.1, 0.2, 0.9);
    assert_eq!(assumed_visible_heads(&tall_cut, HD), Some(3.0));
    let mut m = HeadMemory::new();
    m.observe(&half_frame_person(), HD, HALF_LIFE, FRAME);
    for _ in 0..3000 {
        m.observe(&tall_cut, HD, HALF_LIFE, FRAME);
    }
    let risen = m.get().unwrap();
    assert!((risen - 0.9 / HEADS_PER_BODY).abs() < 1e-6, "{risen}");
}

#[test]
fn time_steps_that_are_not_positive_move_nothing_and_weigh_nothing() {
    let mut m = HeadMemory::new();
    m.observe(&arms_out(2.0), HD, HALF_LIFE, 1.0);
    let seeded = m.assumed_heads();
    for dt in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
        m.observe(&arms_down(), HD, HALF_LIFE, dt);
        assert_eq!(m.assumed_heads(), seeded, "{dt}");
    }
    // Still one second seen: the next second is half of the count.
    m.observe(&arms_down(), HD, HALF_LIFE, 1.0);
    let count = m.assumed_heads().unwrap();
    assert!((count - 2.5).abs() < 1e-9, "{count}");
}

#[test]
fn half_lives_and_endless_steps_leave_the_count_finite_and_in_bounds() {
    // No half-life follows each box at once; an infinite one never forgets
    // and keeps the plain average.
    for instant in [0.0, -1.0, f64::NAN] {
        let mut m = HeadMemory::new();
        m.observe(&arms_out(2.0), HD, instant, FRAME);
        m.observe(&arms_down(), HD, instant, FRAME);
        assert_eq!(m.assumed_heads(), Some(3.0), "{instant}");
    }
    let mut m = HeadMemory::new();
    m.observe(&arms_out(2.0), HD, f64::INFINITY, 1.0);
    m.observe(&arms_down(), HD, f64::INFINITY, 99.0);
    let count = m.assumed_heads().unwrap();
    assert!((count - 2.99).abs() < 1e-9, "{count}");
    // An endless step follows at once; nothing after it poisons the count.
    for half_life in [HALF_LIFE, f64::INFINITY] {
        let mut m = HeadMemory::new();
        m.observe(&arms_out(2.0), HD, half_life, 1.0);
        m.observe(&arms_down(), HD, half_life, f64::INFINITY);
        assert_eq!(m.assumed_heads(), Some(3.0), "{half_life}");
        m.observe(&arms_out(2.0), HD, half_life, f64::INFINITY);
        let count = m.assumed_heads().unwrap();
        assert!((count - 2.0).abs() < 1e-9, "{half_life}: {count}");
        m.observe(&arms_down(), HD, half_life, FRAME);
        let later = m.assumed_heads().unwrap();
        assert!(later.is_finite(), "{half_life}: {later}");
    }
    // Whatever it is shown, in whatever steps, the count stays a count.
    let steps = [FRAME, 0.0, 1.0, 1e-9, 1e9, f64::INFINITY, f64::NAN, -3.0];
    let boxes = [arms_down(), arms_out(1.7), arms_out(2.9), behind_lectern()];
    let mut m = HeadMemory::new();
    for i in 0..2000 {
        let b = &boxes[(i * 7 + i / 3) % boxes.len()];
        m.observe(b, HD, HALF_LIFE, steps[(i * 5 + i / 7) % steps.len()]);
        if let Some(count) = m.assumed_heads() {
            assert!(
                (MIN_ASSUMED_HEADS..=MAX_ASSUMED_HEADS).contains(&count),
                "step {i}: {count}"
            );
        }
    }
}
