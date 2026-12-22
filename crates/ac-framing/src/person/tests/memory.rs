//! Tests for how [`HeadMemory`] weighs what it has seen: a young memory is
//! the plain average of its untruncated boxes, so a first box counts for no
//! more than any other; an old one forgets with its half-life.

use super::*;

/// The default half-life of the head memory, in seconds.
const HALF_LIFE: f64 = 5.0;

/// One frame at 30 Hz, in seconds.
const FRAME: f64 = 1.0 / 30.0;

/// An untruncated box whose head measures `head`, feet 5% above the bottom
/// of the frame.
fn whole(head: f64) -> Rect {
    let h = head * HEADS_PER_BODY;
    let b = Rect::new(0.45, 0.95 - h, 0.08, h);
    assert!(!looks_truncated(&b, HD), "{b:?}");
    b
}

/// Shows `m` the box `b` for `seconds`, one frame at a time.
fn watch(m: &mut HeadMemory, b: &Rect, seconds: f64) -> f64 {
    for _ in 0..(seconds / FRAME).round() as usize {
        m.observe(b, HD, HALF_LIFE, FRAME);
    }
    m.get().unwrap()
}

#[test]
fn a_first_box_is_outweighed_by_a_second_of_whole_body_boxes() {
    // Too small or too large, one frame of it: a second later it weighs one
    // part in 31.
    for first in [0.5 / HEADS_PER_BODY, 0.12] {
        let mut m = HeadMemory::new();
        let seed = m.observe(&whole(first), HD, HALF_LIFE, FRAME).unwrap();
        assert!((seed - first).abs() < 1e-12, "{first}: seeded {seed}");
        let head = watch(&mut m, &whole(0.08), 1.0);
        let expected = 0.08 + (first - 0.08) / 31.0;
        assert!((head - expected).abs() < 1e-12, "{first}: {head}");
        assert!((head - 0.08).abs() < 0.05 * (first - 0.08).abs(), "{first}");
    }
}

#[test]
fn every_second_of_a_young_memory_counts_the_same() {
    // One second at 0.06, two at 0.09, one at 0.12: their average, however
    // the time is cut into steps.
    let average = (0.06 + 2.0 * 0.09 + 0.12) / 4.0;
    for steps in [1, 3, 30] {
        let mut m = HeadMemory::new();
        for (head, seconds) in [(0.06, 1.0), (0.09, 2.0), (0.12, 1.0)] {
            for _ in 0..steps {
                m.observe(&whole(head), HD, HALF_LIFE, seconds / steps as f64);
            }
        }
        let head = m.get().unwrap();
        assert!((head - average).abs() < 1e-12, "{steps}: {head}");
    }
}

#[test]
fn an_old_memory_forgets_with_its_half_life() {
    // After a long look, one more second moves it 1 - 2^(-1/5) of the way,
    // and a half-life half way, as before.
    let mut m = HeadMemory::new();
    watch(&mut m, &whole(0.06), 30.0);
    let second = watch(&mut m, &whole(0.09), 1.0);
    let moved = (second - 0.06) / 0.03;
    assert!((moved - (1.0 - 0.5_f64.powf(0.2))).abs() < 1e-9, "{moved}");
    let half = watch(&mut m, &whole(0.09), HALF_LIFE - 1.0);
    assert!((half - 0.075).abs() < 1e-9, "{half}");
}

#[test]
fn the_average_gives_way_to_the_half_life_without_a_jump() {
    // The weight of one more frame only ever falls as the memory ages, down
    // to the half-life's own.
    let floor = 1.0 - 0.5_f64.powf(FRAME / HALF_LIFE);
    let mut m = HeadMemory::new();
    m.observe(&whole(0.06), HD, HALF_LIFE, FRAME);
    let mut last = 1.0;
    for frame in 1..600 {
        let before = m.get().unwrap();
        let after = m.observe(&whole(0.09), HD, HALF_LIFE, FRAME).unwrap();
        let weight = (after - before) / (0.09 - before);
        assert!(
            weight <= last + 1e-9,
            "frame {frame}: {weight} after {last}"
        );
        assert!(weight >= floor - 1e-9, "frame {frame}: {weight}");
        last = weight;
    }
    assert!((last - floor).abs() < 1e-9, "{last} vs {floor}");
}

#[test]
fn truncated_boxes_add_no_weight_to_a_memory() {
    // A minute of boxes the frame cuts teaches nothing about the head: the
    // one frame that made the memory still weighs one frame.
    let mut m = HeadMemory::new();
    let seed = m.observe(&whole(0.06), HD, HALF_LIFE, FRAME);
    let cut = Rect::new(0.45, 0.7, 0.08, 0.3);
    assert!(looks_truncated(&cut, HD));
    for _ in 0..1800 {
        assert_eq!(m.observe(&cut, HD, HALF_LIFE, FRAME), seed);
    }
    let head = watch(&mut m, &whole(0.09), 1.0);
    assert!((head - (0.09 - 0.03 / 31.0)).abs() < 1e-12, "{head}");
}

#[test]
fn time_steps_that_are_not_positive_count_for_nothing() {
    let mut m = HeadMemory::new();
    let seed = m.observe(&whole(0.06), HD, HALF_LIFE, 1.0);
    for dt in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
        assert_eq!(m.observe(&whole(0.09), HD, HALF_LIFE, dt), seed);
    }
    // Still one second seen: the next second is half of the memory.
    let head = m.observe(&whole(0.09), HD, HALF_LIFE, 1.0).unwrap();
    assert!((head - 0.075).abs() < 1e-12, "{head}");
    // A box seen for no time seeds, and gives way to the first one seen for
    // some.
    let mut m = HeadMemory::new();
    let seed = m.observe(&whole(0.06), HD, HALF_LIFE, 0.0).unwrap();
    assert!((seed - 0.06).abs() < 1e-12, "{seed}");
    let head = m.observe(&whole(0.09), HD, HALF_LIFE, FRAME).unwrap();
    assert!((head - 0.09).abs() < 1e-12, "{head}");
}

#[test]
fn an_endless_step_follows_at_once_and_leaves_the_memory_finite() {
    for half_life in [HALF_LIFE, f64::INFINITY] {
        let mut m = HeadMemory::new();
        m.observe(&whole(0.06), HD, half_life, 1.0);
        let head = m.observe(&whole(0.09), HD, half_life, f64::INFINITY);
        assert!((head.unwrap() - 0.09).abs() < 1e-12, "{half_life}");
        // Nothing seen after it outweighs it, and nothing poisons it.
        let later = m.observe(&whole(0.12), HD, half_life, FRAME).unwrap();
        assert!(later.is_finite() && later < 0.091, "{half_life}: {later}");
        let cut = Rect::new(0.45, 0.2, 0.08, 0.8);
        let raised = m.observe(&cut, HD, half_life, f64::INFINITY).unwrap();
        assert!(raised.is_finite(), "{half_life}: {raised}");
    }
}

#[test]
fn the_smoothing_fraction_is_always_a_fraction() {
    let values = [
        f64::NAN,
        f64::NEG_INFINITY,
        -1.0,
        0.0,
        1e-300,
        1.0,
        1e300,
        f64::INFINITY,
    ];
    for dt in values {
        for half_life in values {
            let a = smoothing(dt, half_life);
            assert!((0.0..=1.0).contains(&a), "{dt} {half_life}: {a}");
            for seen in [0.0, 1.0, f64::INFINITY] {
                let s = share(dt, seen);
                assert!((0.0..=1.0).contains(&s), "{dt} {seen}: {s}");
            }
        }
    }
}
