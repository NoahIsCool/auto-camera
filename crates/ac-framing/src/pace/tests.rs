//! Tests for the pace of a target: a steady walk, tremble, a leap, a stop,
//! a turn, frame rates and what is no sample.

use super::*;

/// The gate the tests use, in units a second.
const GATE: f64 = 2.0;

/// Shows `pace` a target that starts at `from` and travels at `speed` for
/// `seconds` at `hz` frames a second; returns where the target ended.
fn walk(pace: &mut Pace, from: f64, speed: f64, seconds: f64, hz: f64) -> f64 {
    let dt = 1.0 / hz;
    let mut at = from;
    pace.observe(at, dt, GATE);
    for _ in 0..(seconds * hz).round() as usize {
        at += speed * dt;
        pace.observe(at, dt, GATE);
    }
    at
}

/// The next value of a fixed pseudo-random sequence, in `0..1`.
fn next(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

#[test]
fn there_is_no_pace_before_two_targets_in_a_row() {
    let mut p = Pace::new();
    assert_eq!(p.get(), 0.0);
    p.observe(0.3, 1.0 / 30.0, GATE);
    assert_eq!(p.get(), 0.0);
    p.observe(0.31, 1.0 / 30.0, GATE);
    assert!(p.get() > 0.0);
}

#[test]
fn a_steady_walk_is_read_at_its_speed_either_way() {
    for speed in [0.3, -0.3, 1.5] {
        let mut p = Pace::new();
        walk(&mut p, 0.4, speed, 3.0, 30.0);
        // The slow average is within e^(-3 / 0.35) of the speed.
        assert!((p.get() - speed).abs() < 2e-4 * speed.abs(), "{speed}");
    }
}

#[test]
fn a_walk_is_believed_at_the_slow_average_s_pace() {
    // After a tenth of a second a walker is credited with a quarter of
    // their speed, after a second with nearly all of it: one step, or
    // a lean, does not send a camera off.
    for (seconds, share) in [(0.1, 0.2485), (0.3, 0.5756), (1.0, 0.9426)] {
        let mut p = Pace::new();
        walk(&mut p, 0.0, 0.3, seconds, 30.0);
        let expected = 1.0 - (-seconds / SLOW).exp();
        assert!((expected - share).abs() < 1e-4, "{seconds}: {expected}");
        assert!(
            (p.get() - 0.3 * share).abs() < 1e-4,
            "{seconds}: {}",
            p.get()
        );
    }
}

#[test]
fn a_steady_walk_reads_the_same_at_any_frame_rate() {
    let read = |hz: f64| {
        let mut p = Pace::new();
        walk(&mut p, 0.0, 0.3, 0.5, hz);
        p.get()
    };
    for hz in [24.0, 60.0, 120.0] {
        assert!((read(hz) - read(30.0)).abs() < 1e-12, "{hz}");
    }
    // Half a second in, the reading is still on its way.
    assert!(read(30.0) < 0.25);
}

#[test]
fn the_tremble_of_a_standing_target_reads_as_next_to_nothing() {
    // Three thousandths either way, every frame: from one frame to the
    // next a "speed" of up to 0.18 a second, as fast as a stroll.
    let mut p = Pace::new();
    let mut state = 3u64;
    let dt = 1.0 / 30.0;
    let (mut last, mut fastest, mut worst) = (0.5, 0.0f64, 0.0f64);
    p.observe(last, dt, GATE);
    for _ in 0..3000 {
        let at = 0.5 + 0.003 * (2.0 * next(&mut state) - 1.0);
        fastest = fastest.max((at - last).abs() / dt);
        last = at;
        p.observe(at, dt, GATE);
        worst = worst.max(p.get().abs());
    }
    assert!(fastest > 0.15, "{fastest}");
    assert!(worst < 0.015, "{worst}");
}

#[test]
fn a_leap_is_left_out() {
    // A walk at 0.2, a box re-seated 0.15 further on within one frame
    // (4.5 a second), the walk again.
    let dt = 1.0 / 30.0;
    let leap = |gate: f64| {
        let mut p = Pace::new();
        let at = walk(&mut p, 0.0, 0.2, 2.0, 30.0);
        let before = p.get();
        p.observe(at + 0.15, dt, gate);
        (before, p.get())
    };
    let (before, after) = leap(GATE);
    assert_eq!(before, after);
    // Counted as travel, the leap would have been a sprint for a while.
    let (before, after) = leap(f64::INFINITY);
    assert!(after > before + 0.3, "{before} {after}");
    // A step at the gate is travel, either way, and one just past it a
    // leap. (The gate is widened by a rounding error here: a sample is the
    // step over the frame's time, which need not give the speed back.)
    let step_at = |speed: f64| {
        let mut p = Pace::new();
        p.observe(0.0, dt, GATE);
        p.observe(speed * dt, dt, GATE * (1.0 + 1e-12));
        p.get()
    };
    assert!(step_at(GATE) > 0.0);
    assert!(step_at(-GATE) < 0.0);
    assert_eq!(step_at(GATE * 1.001), 0.0);
    assert_eq!(step_at(-GATE * 1.001), 0.0);
    // In numbers that divide exactly, with the gate as it is: a step of
    // one in half a second is the gate of two, and is travel.
    let mut p = Pace::new();
    p.observe(3.0, 0.5, 2.0);
    p.observe(4.0, 0.5, 2.0);
    assert!(p.get() > 0.0);
    p.observe(3.0, 0.5, 2.0);
    p.observe(2.0, 0.5, 2.0);
    p.observe(1.0, 0.5, 2.0);
    assert!(p.get() < 0.0);
}

#[test]
fn after_a_leap_the_walk_is_read_from_where_it_landed() {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.2, 2.0, 30.0);
    at += 0.15;
    p.observe(at, dt, GATE);
    for _ in 0..30 {
        at += 0.2 * dt;
        p.observe(at, dt, GATE);
        assert!((p.get() - 0.2).abs() < 0.002, "{}", p.get());
    }
}

#[test]
fn a_stop_takes_the_pace_away_in_the_fast_average_s_time() {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    let at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    let mut last = p.get();
    for frame in 1..=30 {
        p.observe(at, dt, GATE);
        // Never up again, and e^(-t / FAST) of what it was.
        assert!(p.get() < last);
        last = p.get();
        let left = 0.3 * (-f64::from(frame) * dt / FAST).exp();
        assert!((last - left).abs() < 1e-4, "{frame}: {last} {left}");
    }
    // A tenth after a third of a second, a hundredth after 0.55 s. The
    // slow average alone would still say a quarter of the speed after
    // half a second.
    assert!(last < 0.3 * 0.001);
    assert!(p.slow > 0.3 * 0.05);
}

#[test]
fn while_a_target_turns_round_there_is_no_pace() {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    let mut none = 0;
    let mut last = p.get();
    for _ in 0..60 {
        at -= 0.3 * dt;
        p.observe(at, dt, GATE);
        let pace = p.get();
        // Down to nothing, nothing for a while, then the other way: at no
        // frame more the old way than the frame before.
        assert!(pace <= last, "{pace} {last}");
        if pace == 0.0 {
            none += 1;
            assert!(p.fast < 0.0 && p.slow >= 0.0);
        }
        last = pace;
    }
    // Five frames at 30 Hz: from when the fast average has turned until
    // the slow one has.
    assert_eq!(none, 5);
    assert!((last + 0.3).abs() < 0.3 * 0.01, "{last}");
}

#[test]
fn a_frame_without_a_target_forgets_the_pace() {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    let at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    p.lose();
    assert_eq!(p, Pace::new());
    assert_eq!(p.get(), 0.0);
    // The target seen again a second later and 0.3 further on is a first
    // target, not a step of 0.3.
    p.observe(at + 0.3, dt, GATE);
    assert_eq!(p.get(), 0.0);
}

#[test]
fn a_step_that_took_no_time_is_no_sample() {
    let dt = 1.0 / 30.0;
    for no_time in [0.0, -dt, f64::NAN] {
        let mut p = Pace::new();
        let at = walk(&mut p, 0.0, 0.3, 1.0, 30.0);
        let before = p.get();
        p.observe(at + 0.01, no_time, GATE);
        assert_eq!(p.get(), before, "{no_time}");
        // Its place is kept: the next step is measured from it.
        p.observe(at + 0.01, dt, GATE);
        assert!(p.get() < before, "{no_time}");
    }
}

#[test]
fn a_target_that_is_no_number_is_no_sample() {
    let dt = 1.0 / 30.0;
    for (bad, gate) in [
        (f64::NAN, GATE),
        (f64::INFINITY, GATE),
        (f64::NEG_INFINITY, f64::INFINITY),
        (f64::NAN, f64::INFINITY),
    ] {
        let mut p = Pace::new();
        let at = walk(&mut p, 0.0, 0.3, 1.0, 30.0);
        let before = p.get();
        p.observe(bad, dt, gate);
        assert_eq!(p.get(), before);
        // Nor is the step back from it.
        p.observe(at, dt, gate);
        assert_eq!(p.get(), before);
        p.observe(at + 0.3 * dt, dt, gate);
        assert!(p.get().is_finite() && p.get() > before);
    }
}

#[test]
fn the_pace_is_never_faster_than_a_step_let_in() {
    // Random steps, a few of them leaps, at random frame times.
    let mut state = 11u64;
    for _ in 0..200 {
        let mut p = Pace::new();
        let (mut at, mut fastest) = (next(&mut state), 0.0f64);
        p.observe(at, 0.03, GATE);
        for _ in 0..200 {
            let dt = 0.005 + 0.06 * next(&mut state);
            let step = if next(&mut state) < 0.1 {
                0.4 * (next(&mut state) - 0.5)
            } else {
                0.04 * (next(&mut state) - 0.5)
            };
            at += step;
            if (step / dt).abs() <= GATE {
                fastest = fastest.max((step / dt).abs());
            }
            p.observe(at, dt, GATE);
            assert!(p.get().abs() <= fastest.min(GATE) + 1e-12);
            assert!(p.slow.abs() <= GATE && p.fast.abs() <= GATE);
        }
        assert!(fastest > 0.5);
    }
}
