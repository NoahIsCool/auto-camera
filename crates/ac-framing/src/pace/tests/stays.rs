//! Tests for a target that stays: a source slower than the program is
//! waited for and read as the walk it shows, a stop is seen a beat late
//! and no later, what is a beat and what is not, and frames of unequal
//! or no length in a wait; see "A target that stays" in the module docs.

use super::*;

/// Shows `pace` a walk at `speed` of which a new place is seen only after
/// each of `beats` frames in turn, as from a source slower than the
/// program, for `seconds` at `hz`; returns the reading after every frame.
fn held(pace: &mut Pace, speed: f64, beats: &[usize], seconds: f64, hz: f64) -> Vec<f64> {
    let dt = 1.0 / hz;
    let (mut at, mut shown, mut due, mut turn) = (0.0, 0.0, beats[0], 0);
    pace.observe(shown, dt, GATE);
    (0..(seconds * hz).round() as usize)
        .map(|_| {
            at += speed * dt;
            due -= 1;
            if due == 0 {
                shown = at;
                turn += 1;
                due = beats[turn % beats.len()];
            }
            pace.observe(shown, dt, GATE);
            pace.get()
        })
        .collect()
}

/// The frame time of a program at `fps` frames a second, in seconds: a
/// whole number of nanoseconds, as an engine's tick is.
fn tick(fps: f64) -> f64 {
    (1e9 / fps).round() / 1e9
}

/// The smallest and the largest of `readings`.
fn span(readings: &[f64]) -> (f64, f64) {
    readings
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &r| {
            (lo.min(r), hi.max(r))
        })
}

#[test]
fn a_slower_source_is_read_as_the_walk_it_shows_without_a_ripple() {
    // Every second, third, fifth and seventh frame, and two and three
    // frames by turns: on every frame of the fourth second the reading is
    // the walk's speed, as it is for a source that shows every frame.
    let steady: [&[usize]; 6] = [&[1], &[2], &[3], &[5], &[7], &[2, 3]];
    for beats in steady {
        let mut p = Pace::new();
        let (lo, hi) = span(&held(&mut p, 0.3, beats, 4.0, 30.0)[90..]);
        assert!(lo > 0.3 * (1.0 - 5e-4) && hi < 0.3, "{beats:?}: {lo} {hi}");
        assert!(!p.standing);
    }
    // Read frame by frame, half the rate is samples of nothing and of
    // twice the speed, which is past the gate for a walk at 1.5: nothing
    // would be read. Over the time the target took, it is 1.5.
    for (beats, speed) in [([2], 1.5), ([3], 1.9)] {
        let mut p = Pace::new();
        let (lo, hi) = span(&held(&mut p, speed, &beats, 4.0, 30.0)[90..]);
        assert!(
            lo > speed * (1.0 - 5e-4) && hi < speed,
            "{speed}: {lo} {hi}"
        );
        // The first step, read over its own frame before any beat was
        // known, was a leap, forward, and the only one: it makes the
        // whole larger, which changes nothing, and has faded since.
        let beat = beats[0] as f64 / 30.0;
        let left = speed * beat * (-(4.0 - beat) / GIVE).exp();
        assert!((p.undone / left - 1.0).abs() < 1e-9, "{}", p.undone);
    }
}

#[test]
fn a_frame_that_is_waited_for_changes_nothing_but_the_wait() {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    // A second of a walk on every third frame: the reading is on its way.
    held(&mut p, 0.3, &[3], 1.0, 30.0);
    let at = p.last.unwrap();
    let mut before = p;
    assert!(before.get() > 0.2 && before.get() < 0.29);
    for frame in 1..=2 {
        p.observe(at, dt, GATE);
        assert_eq!(p.get(), before.get(), "frame {frame}");
        assert!((p.idle - before.idle - dt).abs() < 1e-15);
        before.idle = p.idle;
        assert_eq!(p, before, "frame {frame}");
    }
    // The third frame brings the step, and it is one sample over all
    // three: what the reading gains is what three frames of the walk gain.
    p.observe(at + 0.3 * 3.0 * dt, dt, GATE);
    let gained = (0.3 - before.slow) * (1.0 - (-3.0 * dt / SLOW).exp());
    assert!((p.slow - before.slow - gained).abs() < 1e-12);
    assert_eq!(p.idle, 0.0);
}

#[test]
fn a_target_that_stays_past_its_beat_has_stopped() {
    let dt = 1.0 / 30.0;
    for beat in [2usize, 3] {
        let mut p = Pace::new();
        let walked = *held(&mut p, 0.3, &[beat], 3.0, 30.0).last().unwrap();
        let at = p.last.unwrap();
        for frame in 1..=30 {
            p.observe(at, dt, GATE);
            if frame < beat {
                // It may be the source: waited for.
                assert_eq!(p.get(), walked, "{beat}: frame {frame}");
                assert!(!p.standing);
                continue;
            }
            // From the frame the step was due on, the whole wait is time
            // stood: the reading is what it would be had every frame of
            // it been a sample of nothing.
            assert!(p.standing, "{beat}: frame {frame}");
            let left = 0.3 * (-(frame as f64) * dt / FAST).exp();
            assert!((p.get() - left).abs() < 1e-4, "{beat}: frame {frame}");
        }
        // Moving on, the first step is measured over its own frame, and
        // the time stood is no beat.
        let stood = p.slow;
        p.observe(at + 0.3 * dt, dt, GATE);
        assert!(!p.standing && p.beats[2] == 0.0);
        let gained = (0.3 - stood) * (1.0 - (-dt / SLOW).exp());
        assert!((p.slow - stood - gained).abs() < 1e-12, "{beat}");
    }
}

/// A pace that has seen a walk at 0.3 whose target changed after each of
/// `beats` frames in turn, at 30 frames a second, and the place it ended at.
fn after(beats: &[usize]) -> (Pace, f64) {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    let mut at = 0.0;
    p.observe(at, dt, GATE);
    // A frame apart to begin with, so that no beat is left from the start.
    for &beat in [1, 1, 1].iter().chain(beats) {
        for _ in 1..beat {
            p.observe(at, dt, GATE);
        }
        at += 0.3 * beat as f64 * dt;
        p.observe(at, dt, GATE);
    }
    (p, at)
}

#[test]
fn the_wait_is_the_longest_of_the_last_three_beats() {
    let dt = 1.0 / 30.0;
    // (the last beats in frames, how many frames a stay is waited for)
    let cases: [(&[usize], usize); 10] = [
        (&[1, 1, 1], 0),
        (&[2, 1, 1], 1),
        (&[1, 2, 1], 1),
        (&[1, 1, 2], 1),
        (&[2, 2, 3], 2),
        (&[3, 1, 1], 2),
        (&[1, 3, 2], 2),
        (&[2, 3, 5], 4),
        // A fourth beat back is forgotten.
        (&[2, 1, 1, 1], 0),
        (&[5, 3, 2, 2], 2),
    ];
    for (beats, waited) in cases {
        let (mut p, at) = after(beats);
        let reading = p.get();
        for frame in 1..=6 {
            p.observe(at, dt, GATE);
            assert_eq!(p.standing, frame > waited, "{beats:?}: frame {frame}");
            assert_eq!(p.get() == reading, frame <= waited, "{beats:?}: {frame}");
        }
    }
}

#[test]
fn a_source_that_shows_every_frame_is_never_waited_for() {
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    let at = walk(&mut p, 0.0, 0.3, 2.0, 30.0);
    assert!(p.beats.iter().all(|beat| (beat - dt).abs() < 1e-15));
    let reading = p.get();
    // The first frame its target stays is a sample of nothing, at once.
    p.observe(at, dt, GATE);
    assert!(p.standing && p.get() < reading);
}

#[test]
fn a_beat_longer_than_the_three_before_it_is_read_frame_by_frame() {
    // One, one, one and two frames: the stay after three beats of one
    // frame is not waited for, so one step in four is read as a stop and
    // a step of twice the size. The reading ripples, as it did for every
    // slower source before targets were waited for.
    let mut p = Pace::new();
    let (lo, hi) = span(&held(&mut p, 0.3, &[1, 1, 1, 2], 4.0, 30.0)[90..]);
    assert!(lo > 0.3 * 0.76 && lo < 0.3 * 0.80, "{lo}");
    assert!(hi > 0.3 * 1.01 && hi < 0.3 * 1.04, "{hi}");
    // With the long beat among the last three it is waited for, and the
    // reading is the walk's.
    for beats in [[1, 1, 2], [1, 2, 2]] {
        let mut p = Pace::new();
        let (lo, hi) = span(&held(&mut p, 0.3, &beats, 4.0, 30.0)[90..]);
        assert!(lo > 0.3 * (1.0 - 5e-4) && hi < 0.3, "{beats:?}: {lo} {hi}");
    }
    let mut p = Pace::new();
    let (lo, hi) = span(&held(&mut p, 0.3, &[1, 2, 1, 1, 2, 2], 4.0, 30.0)[90..]);
    assert!(lo > 0.3 * (1.0 - 5e-4) && hi < 0.3, "{lo} {hi}");
}

#[test]
fn no_time_longer_than_the_longest_wait_is_a_beat() {
    // In numbers that add up exactly: two frames of an eighth of a second
    // are the longest wait, and a beat. The walk is read.
    let mut p = Pace::new();
    let r = held(&mut p, 1.2, &[2], 6.0, 8.0);
    assert_eq!(p.beats, [MAX_WAIT; 3]);
    assert!((r.last().unwrap() - 1.2).abs() < 1e-3);
    // A little slower, and the time between two changes is nobody's beat:
    // every stay is a stop at once and every step measured over its own
    // frame, at 1.2 a second a leap (0.312 in 0.13 s).
    let dt = 0.13;
    let mut p = Pace::new();
    let mut at = 0.0;
    p.observe(at, dt, GATE);
    for _ in 0..24 {
        p.observe(at, dt, GATE);
        assert!(p.standing);
        at += 1.2 * 2.0 * dt;
        p.observe(at, dt, GATE);
        assert_eq!(p.beats, [0.0, 0.0, 0.0]);
        assert_eq!(p.get(), 0.0);
    }
    assert!(p.undone > 0.3);
}

#[test]
fn four_new_targets_a_second_are_a_beat_at_any_frame_rate() {
    // A quarter of a second in frames whose times were rounded: six
    // frames at 24 a second and fifteen at 60 add up to a hair more.
    for (fps, frames) in [(24.0, 6usize), (30.0, 7), (60.0, 15), (120.0, 30)] {
        let dt = tick(fps);
        let mut p = Pace::new();
        let mut at = 0.0;
        p.observe(at, dt, GATE);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for beat in 0..40 {
            for frame in 0..frames {
                if frame == frames - 1 {
                    at += 0.3 * frames as f64 * dt;
                }
                p.observe(at, dt, GATE);
                if beat >= 36 {
                    lo = lo.min(p.get());
                    hi = hi.max(p.get());
                }
            }
        }
        let beat = frames as f64 * dt;
        assert!(p.beats.iter().all(|b| (b - beat).abs() < 1e-12), "{fps}");
        assert!(
            lo > 0.3 * (1.0 - 1e-3) && hi < 0.3 * (1.0 + 1e-9),
            "{fps}: {lo} {hi}"
        );
    }
    // A frame more is nobody's beat.
    let dt = tick(60.0);
    let mut p = Pace::new();
    let mut at = 0.0;
    p.observe(at, dt, GATE);
    for _ in 0..40 {
        for frame in 0..16 {
            if frame == 15 {
                at += 0.3 * 16.0 * dt;
            }
            p.observe(at, dt, GATE);
        }
    }
    assert_eq!(p.beats, [0.0; 3]);
}

#[test]
fn a_frame_of_another_length_does_not_end_a_wait_early() {
    // A program at 60 frames a second, a new place on every sixth tick,
    // and one tick two periods long (a tick index skipped) that ends one
    // tick before the step is due: the step is waited for all the same.
    let dt = tick(60.0);
    let mut p = Pace::new();
    let mut at = 0.0;
    p.observe(at, 0.0, GATE);
    for _ in 0..30 {
        for frame in 0..6 {
            if frame == 5 {
                at += 0.8 * 6.0 * dt;
            }
            p.observe(at, dt, GATE);
        }
    }
    let before = p.get();
    assert!((before - 0.8).abs() < 1e-3);
    for _ in 0..3 {
        p.observe(at, dt, GATE);
    }
    p.observe(at, 2.0 * dt, GATE);
    assert!(!p.standing && p.get() == before);
    at += 0.8 * 6.0 * dt;
    p.observe(at, dt, GATE);
    // No leap but the first step of all, which has faded for three
    // seconds.
    assert!((p.get() - 0.8).abs() < 1e-3 && p.undone < 0.005);

    // Every beat of a quarter of a second or less at five frame rates,
    // every place in it for one tick of two, three or four periods: the
    // wait ends with that tick when it reaches the time the step was due
    // at, and not before.
    let (mut early, mut late, mut cases) = (0, 0, 0);
    for fps in [24.0, 25.0, 30.0, 50.0, 60.0] {
        let dt = tick(fps);
        for frames in 3usize..=15 {
            if frames as f64 * dt > MAX_WAIT {
                continue;
            }
            for long in 2usize..=4 {
                for waited in 0..frames {
                    let mut p = Pace::new();
                    let mut at = 0.0;
                    p.observe(at, 0.0, GATE);
                    for _ in 0..30 {
                        for frame in 0..frames {
                            if frame == frames - 1 {
                                at += 0.5 * frames as f64 * dt;
                            }
                            p.observe(at, dt, GATE);
                        }
                    }
                    for _ in 0..waited {
                        p.observe(at, dt, GATE);
                    }
                    assert!(!p.standing);
                    p.observe(at, long as f64 * dt, GATE);
                    let due = waited + long >= frames;
                    early += usize::from(p.standing && !due);
                    late += usize::from(!p.standing && due);
                    cases += 1;
                }
            }
        }
    }
    assert_eq!((early, late), (0, 0), "of {cases}");
    assert!(cases > 500, "{cases}");
}

#[test]
fn a_frame_with_no_time_in_a_wait_is_passed_over() {
    let dt = 1.0 / 30.0;
    for no_time in [0.0, -dt, f64::NAN] {
        let mut p = Pace::new();
        held(&mut p, 0.3, &[2], 1.0, 30.0);
        let at = p.last.unwrap();
        // In the wait for the next step: neither the same target nor a
        // new place in no time is anything at all, not even waiting.
        p.observe(at, dt, GATE);
        let before = p;
        p.observe(at, no_time, GATE);
        p.observe(at + 0.5, no_time, GATE);
        assert_eq!(p, before, "{no_time}");
        // The place is read with the frame that takes time, as a step
        // from the last one seen over all the time since: here a leap.
        p.observe(at + 0.5, dt, GATE);
        assert_eq!((p.last, p.idle), (Some(at + 0.5), 0.0));
        assert_eq!((p.slow, p.fast), (before.slow, before.fast), "{no_time}");
        let faded = (-2.0 * dt / GIVE).exp();
        assert!((p.undone - (before.undone * faded + 0.5)).abs() < 1e-12);
    }
}

#[test]
fn changes_with_no_time_do_not_put_off_a_stop() {
    // A walk on every third frame, then a stand in which every third
    // frame has no time and shows the target a thousandth off: the pace
    // goes as after any stop.
    let dt = 1.0 / 30.0;
    let mut p = Pace::new();
    held(&mut p, 0.3, &[3], 2.0, 30.0);
    let mut at = p.last.unwrap();
    let before = p.get();
    assert!(before > 0.29);
    for k in 0..30 {
        p.observe(at, dt, GATE);
        p.observe(at, dt, GATE);
        at += if k % 2 == 0 { 0.001 } else { -0.001 };
        p.observe(at, 0.0, GATE);
    }
    assert!(p.get().abs() < 0.01, "{}", p.get());
}
