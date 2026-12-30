//! Tests for a source that keeps a clock of its own: frames at a steady
//! rate that the program's ticks do not divide, so that a new target
//! comes now after two ticks and now after three, each the same step on.
//! See "A target that stays" in the module docs.

use super::*;

/// The smallest and the largest reading, as shares of the walk, in the
/// last two seconds of eight of a walk at `speed` that a program at
/// `program` ticks a second sees through a source at `source` frames a
/// second: on every tick the place in the source's newest frame.
fn read(speed: f64, source: f64, program: f64) -> (f64, f64) {
    let dt = 1.0 / program;
    let mut p = Pace::new();
    p.observe(0.0, dt, GATE);
    let ticks = (8.0 * program) as usize;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for tick in 1..=ticks {
        let frame = (tick as f64 * source / program + 1e-9).floor();
        p.observe(speed * frame / source, dt, GATE);
        if tick > ticks - 2 * program as usize {
            lo = lo.min(p.get() / speed);
            hi = hi.max(p.get() / speed);
        }
    }
    (lo, hi)
}

#[test]
fn a_source_whose_frames_the_ticks_divide_is_read_as_the_walk() {
    for speed in [0.5, 1.0, 1.5, -0.8] {
        for (source, program) in [
            (15.0, 30.0),
            (10.0, 30.0),
            (7.5, 30.0),
            (30.0, 60.0),
            (20.0, 60.0),
            (15.0, 60.0),
        ] {
            let (lo, hi) = read(speed, source, program);
            assert!(lo > 0.999 && hi < 1.0 + 1e-9, "{speed} {source}: {lo} {hi}");
        }
    }
}

#[test]
fn a_source_with_a_clock_of_its_own_is_read_within_a_ripple() {
    // The same step after two ticks and after three is two speeds, a
    // fifth either side of the walk's: the reading, the smaller of two
    // averages, ripples a little under it. (source, program, at least,
    // at most, as shares of the walk.)
    let lines = [
        (12.0, 30.0, 0.92, 1.03),
        (12.5, 30.0, 0.89, 1.045),
        (20.0, 30.0, 0.92, 1.03),
        (24.0, 30.0, 0.83, 1.05),
        (25.0, 30.0, 0.83, 1.05),
        (29.97, 30.0, 0.999, 1.002),
        (23.976, 60.0, 0.95, 1.02),
        (24.0, 60.0, 0.95, 1.02),
        (25.0, 60.0, 0.93, 1.025),
        (29.97, 60.0, 0.999, 1.002),
        (50.0, 60.0, 0.91, 1.03),
    ];
    for speed in [0.5, 1.0, -0.8] {
        for (source, program, least, most) in lines {
            let (lo, hi) = read(speed, source, program);
            assert!(lo > least && hi < most, "{speed} {source}: {lo} {hi}");
            // And no tighter than the line says, by more than a tenth.
            assert!(lo < least + 0.1, "{speed} {source}: {lo}");
        }
    }
}

#[test]
fn a_long_beat_rarer_than_one_in_three_is_not_waited_for() {
    // 27 frames a second under 60 ticks: two ticks between places, and
    // three after every fourth or fifth. The long beat falls out of the
    // three remembered, its step is read over one tick, and at a crop
    // width a second that is a leap: the walk reads slow.
    let (lo, hi) = read(1.0, 27.0, 60.0);
    assert!(
        lo > 0.70 && lo < 0.74 && hi > 0.89 && hi < 0.93,
        "{lo} {hi}"
    );
    // Under the gate it is a sample, and only ripples.
    let (lo, hi) = read(0.5, 27.0, 60.0);
    assert!(
        lo > 0.79 && lo < 0.82 && hi > 1.02 && hi < 1.04,
        "{lo} {hi}"
    );
    // One step in three ticks is always a leap for a walker so fast that
    // one step in a single tick is over the gate: 20 frames a second
    // under 30 ticks at one and a half crop widths a second.
    let (lo, hi) = read(1.5, 20.0, 30.0);
    assert!(lo > 0.74 && hi < 0.76, "{lo} {hi}");
}
