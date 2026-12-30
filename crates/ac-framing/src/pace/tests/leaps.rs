//! Tests for leaps that come again: a box that flickers, one that creeps
//! and is re-seated, a walk with a re-seat in it, what those rules cost a
//! walk, a box that steps back and forth under the gate, and what no row
//! of targets can do to a pace; see "Leaps" and "A fast average that has
//! just turned" in the module docs.

use super::*;

/// One frame at 30 frames a second.
const DT: f64 = 1.0 / 30.0;

#[test]
fn a_leap_against_the_pace_ages_it_and_a_leap_along_it_does_not() {
    let aged = (-DT / SLOW).exp();
    // A walk at 0.3, and a box re-seated 0.15 behind within one frame.
    let mut p = Pace::new();
    let at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    let before = p;
    p.observe(at - 0.15, DT, GATE);
    assert!((p.slow - before.slow * aged).abs() < 1e-12);
    assert!((p.fast - before.fast * aged).abs() < 1e-12);
    assert!((p.undone + 0.15).abs() < 1e-12);
    // The reading is the walk less what the leap took, over a second.
    assert!(
        (p.get() - (0.3 * aged - 0.15 / GIVE)).abs() < 1e-4,
        "{}",
        p.get()
    );
    // Re-seated ahead, nothing is aged, and a whole that is larger than
    // the averages reads as they do.
    let mut p = before;
    p.observe(at + 0.15, DT, GATE);
    assert_eq!((p.slow, p.fast), (before.slow, before.fast));
    assert!((p.undone - 0.15).abs() < 1e-12);
    assert_eq!(p.get(), before.get());
    // Both ways mirrored for a walk to the left.
    let mut p = Pace::new();
    let at = walk(&mut p, 0.0, -0.3, 3.0, 30.0);
    let before = p;
    p.observe(at + 0.15, DT, GATE);
    assert!((p.slow - before.slow * aged).abs() < 1e-12);
    assert!(
        (p.get() + (0.3 * aged - 0.15 / GIVE)).abs() < 1e-4,
        "{}",
        p.get()
    );
    let mut p = before;
    p.observe(at - 0.15, DT, GATE);
    assert_eq!(
        (p.slow, p.fast, p.get()),
        (before.slow, before.fast, before.get())
    );
    // Against the slow average is what counts. Someone who has just
    // turned round: the fast average already reads their new way, the
    // slow one their old. A leap the new way is against the pace that is
    // still believed, and one the old way is not.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    for _ in 0..3 {
        at -= 0.3 * DT;
        p.observe(at, DT, GATE);
    }
    assert!(p.slow > 0.1 && p.fast < -0.02, "{} {}", p.slow, p.fast);
    let before = p;
    p.observe(at - 0.15, DT, GATE);
    assert!((p.slow - before.slow * aged).abs() < 1e-12);
    assert!((p.fast - before.fast * aged).abs() < 1e-12);
    let mut p = before;
    p.observe(at + 0.15, DT, GATE);
    assert_eq!((p.slow, p.fast), (before.slow, before.fast));
    // A standing target that leaps has no pace to age, and none after.
    let mut p = Pace::new();
    p.observe(0.5, DT, GATE);
    p.observe(0.5, DT, GATE);
    p.observe(0.7, DT, GATE);
    assert_eq!((p.slow, p.fast, p.get()), (0.0, 0.0, 0.0));
    assert!((p.undone - 0.2).abs() < 1e-12);
}

#[test]
fn a_box_that_flickers_loses_the_pace_it_was_left_with() {
    // A walk at half a crop a second, then a box that leaps a tenth back
    // and forth on every frame (3 a second, past the gate): no sample is
    // made at all, and left to that the reading would stay 0.49 for as
    // long as the flicker lasts.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.5, 1.5, 30.0);
    let left = p.get();
    assert!((left - 0.493).abs() < 1e-3);
    let mut readings = Vec::new();
    for frame in 0..60 {
        at += if frame % 2 == 0 { 0.1 } else { -0.1 };
        p.observe(at, DT, GATE);
        // Never more than it was left with, and never the other way.
        assert!(p.get() >= 0.0 && p.get() <= left, "frame {frame}");
        readings.push(p.get());
    }
    // Every leap against it ages it: half is gone in half a second, nine
    // tenths in two seconds.
    assert!(readings[14] > 0.2 && readings[14] < 0.3, "{}", readings[14]);
    assert!(readings[58] < 0.05 && readings[59] < 0.05);
    // The slow average itself is what fell.
    let aged = (-30.0 * DT / SLOW).exp();
    assert!((p.slow - left * aged).abs() < 1e-9, "{}", p.slow);
}

#[test]
fn a_box_that_creeps_and_is_re_seated_reads_as_what_it_travels() {
    // A tenth of a crop forward in six frames (half a crop a second) and
    // back in the seventh, over and over: the target goes nowhere.
    let mut p = Pace::new();
    let mut at = 0.0;
    p.observe(at, DT, GATE);
    let mut readings = Vec::new();
    for frame in 0..180 {
        at += if frame % 7 == 6 { -0.1 } else { 0.1 / 6.0 };
        p.observe(at, DT, GATE);
        readings.push(p.get());
    }
    let tail = &readings[120..];
    let mean = tail.iter().sum::<f64>() / tail.len() as f64;
    let most = tail.iter().fold(0.0_f64, |m, &r| m.max(r));
    assert!(tail.iter().all(|&r| r >= 0.0));
    assert!(mean < 0.03 && most < 0.08, "{mean} {most}");
    // The averages alone read the creep.
    assert!(p.slow > 0.4 && p.fast > 0.4, "{} {}", p.slow, p.fast);
}

#[test]
fn a_re_seat_backward_in_a_walk_is_given_back_and_forgotten() {
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    at -= 0.1;
    p.observe(at, DT, GATE);
    let aged = (-DT / SLOW).exp();
    assert!((p.get() - (0.3 * aged - 0.1)).abs() < 1e-4, "{}", p.get());
    // What the reading is short of the walk, summed over the seconds
    // after, is the leap's own length and a little for the ageing.
    let mut short = (0.3 - p.get()) * DT;
    let mut last = p.get();
    for frame in 1..=180 {
        at += 0.3 * DT;
        p.observe(at, DT, GATE);
        assert!(p.get() > last && p.get() < 0.3, "frame {frame}");
        last = p.get();
        short += (0.3 - last) * DT;
    }
    assert!(short > 0.1 && short < 0.118, "{short}");
    assert!((last - 0.3).abs() < 1e-3, "{last}");
}

#[test]
fn a_whole_that_points_the_other_way_is_no_pace() {
    // A stroll at a twentieth of a crop a second, and a re-seat of a tenth
    // backward: as a whole the target has gone backward, until the stroll
    // has made the leap good.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.05, 3.0, 30.0);
    at -= 0.1;
    p.observe(at, DT, GATE);
    let mut none = 0;
    for frame in 0..60 {
        at += 0.05 * DT;
        p.observe(at, DT, GATE);
        if p.get() == 0.0 {
            none += 1;
            // Nothing the whole time it points backward, in one stretch.
            assert_eq!(none, frame + 1);
            assert!(p.slow + p.undone / GIVE <= 0.0 && p.slow > 0.0);
        }
    }
    // 0.7 s: `GIVE * ln(0.1 / 0.05)`.
    assert_eq!(none, 21);
    assert!(p.get() > 0.03 && p.get() < 0.05, "{}", p.get());
}

#[test]
fn a_box_that_steps_back_and_forth_under_the_gate_reads_as_nothing() {
    // After a walk, a twentieth of the crop each way on every frame: 1.5 a
    // second, no leap. Both averages are driven through nothing together
    // on every frame, and agree.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.5, 1.5, 30.0);
    for frame in 0..90 {
        at += if frame % 2 == 0 { 0.05 } else { -0.05 };
        p.observe(at, DT, GATE);
        // The first frames are still the walk's: after a sixth of a second
        // the fast average turns round on every frame.
        if frame >= 5 {
            assert_eq!(p.get(), 0.0, "frame {frame}");
            assert!(p.turned, "frame {frame}");
        }
        // Once the walk has faded from the slow average too, the two
        // agree on every frame, and would have read this much, the other
        // way every frame.
        if frame >= 60 {
            assert!(p.slow * p.fast > 0.0, "frame {frame}");
            assert!(p.slow.abs().min(p.fast.abs()) > 0.03, "frame {frame}");
        }
    }
    // The same box on a source at a third of the rate: nothing on the
    // frames that bring a step, and nothing on those waited for.
    let mut p = Pace::new();
    let mut at = 0.5;
    p.observe(at, DT, GATE);
    for frame in 0..90 {
        if frame % 3 == 2 {
            at += if frame % 6 == 2 { 0.05 } else { -0.05 };
        }
        p.observe(at, DT, GATE);
        if frame >= 9 {
            assert_eq!(p.get(), 0.0, "frame {frame}");
            assert!(p.slow.abs().min(p.fast.abs()) > 0.03, "frame {frame}");
        }
    }
    // Someone who turns round for good is read again from the next
    // sample: the frame of the turn is the only one this costs.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.3, 3.0, 30.0);
    let mut turned = 0;
    for _ in 0..60 {
        at -= 0.3 * DT;
        p.observe(at, DT, GATE);
        turned += usize::from(p.turned);
    }
    assert_eq!(turned, 1);
    assert!((p.get() + 0.3).abs() < 0.3 * 0.01);
}

#[test]
fn a_walk_that_goes_on_under_leaps_on_every_frame_loses_its_pace() {
    // The price of ageing: a walker at half a crop width a second whose
    // box is, from now on, a tenth further on on every other frame. No
    // step is a sample, every step back ages the averages, and the pace
    // is gone within two seconds although the walk goes on.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.5, 1.5, 30.0);
    assert!(p.get() > 0.49);
    let mut seen = Vec::new();
    for frame in 0..120 {
        at += 0.5 * DT + if frame % 2 == 0 { 0.1 } else { -0.1 };
        p.observe(at, DT, GATE);
        if frame % 30 == 29 {
            seen.push(p.get());
        }
    }
    assert!(seen[0] > 0.10 && seen[0] < 0.13, "{seen:?}");
    assert!(seen[1] > 0.02 && seen[1] < 0.035, "{seen:?}");
    assert!(seen[3] > 0.0 && seen[3] < 0.004, "{seen:?}");
    // The leaps themselves still carry the walk: their sum over a second
    // is what was walked in it. It is only ever a bound on the reading.
    assert!((p.undone / GIVE - 0.45).abs() < 0.02, "{}", p.undone);
    // One step each way of which only the forward one is a leap, and the
    // walk is read as nothing, or for a few frames as a little the wrong
    // way, where the averages alone read two crop widths a second
    // backward.
    let mut p = Pace::new();
    let mut at = walk(&mut p, 0.0, 0.5, 1.5, 30.0);
    let mut least = 0.0f64;
    for frame in 0..120 {
        at += 0.5 * DT + if frame % 2 == 0 { 0.08 } else { -0.08 };
        p.observe(at, DT, GATE);
        least = least.min(p.get());
        if frame >= 30 {
            assert_eq!(p.get(), 0.0, "frame {frame}");
        }
    }
    assert!(least > -0.07 && least < 0.0, "{least}");
}

#[test]
fn a_leap_is_held_against_a_walk_the_other_way_soon_after_it() {
    // A standing box that trembles is re-seated 0.3 to the right, stays
    // half a second, and its subject walks off to the left at 0.3 a
    // second. The leap is still in the sum, and the travel as a whole is
    // to the right until the walk has made it good: no pace at first,
    // and less than the walk's for a second or two. (Read 0.2, 0.5 and
    // 1 s into the walk, without the re-seat and with it.)
    let mut read = [[0.0; 3]; 2];
    for (seat, line) in [0.0, 0.3].into_iter().zip(&mut read) {
        let mut p = Pace::new();
        let mut state = 5u64;
        p.observe(0.5, DT, GATE);
        for _ in 0..30 {
            p.observe(0.5 + 0.002 * (2.0 * next(&mut state) - 1.0), DT, GATE);
        }
        let mut at = 0.5 + seat;
        for _ in 0..16 {
            p.observe(at, DT, GATE);
        }
        for frame in 1..=30 {
            at -= 0.3 * DT;
            p.observe(at, DT, GATE);
            if let Some(k) = [6, 15, 30].iter().position(|&f| f == frame) {
                line[k] = p.get();
            }
        }
    }
    let [plain, seated] = read;
    for (k, wanted) in [-0.130, -0.228, -0.283].into_iter().enumerate() {
        assert!((plain[k] - wanted).abs() < 5e-3, "{plain:?}");
    }
    assert_eq!(seated[0], 0.0);
    for (k, wanted) in [(1, -0.117), (2, -0.215)] {
        assert!((seated[k] - wanted).abs() < 5e-3, "{seated:?}");
    }
}

#[test]
fn a_leap_does_not_end_the_silence_of_a_fast_average_that_turned() {
    // A slow average that reads a walk to the left, a fast one that a
    // blip had sent right, and the step that turns it back: both agree,
    // and the pace is not read until the next step that is no leap.
    let turned = Pace {
        last: Some(0.0),
        slow: -0.2,
        fast: 0.05,
        beats: [DT; 3],
        ..Pace::new()
    };
    let mut p = turned;
    p.observe(-0.02, DT, GATE);
    assert!(p.turned && p.slow < 0.0 && p.fast < 0.0);
    assert_eq!(p.get(), 0.0);
    // A leap along the walk changes neither average and leaves the
    // silence; so does one against it, which ages both.
    for leap in [-0.5, 0.5] {
        let mut p = p;
        let before = p;
        p.observe(-0.02 + leap, DT, GATE);
        assert!(p.turned, "{leap}");
        assert_eq!(p.get(), 0.0, "{leap}");
        assert_eq!(p.slow == before.slow, leap < 0.0, "{leap}");
    }
    // The next sample ends it: after the leap along the walk the pace is
    // the smaller average's again.
    p.observe(-0.52, DT, GATE);
    p.observe(-0.54, DT, GATE);
    assert!(!p.turned);
    assert_eq!(p.get(), -p.fast.abs().min(p.slow.abs()));
    assert!(p.get() < -0.1);
}

#[test]
fn no_row_of_targets_makes_a_pace_that_is_not_one() {
    // Steps, stays, leaps, frames without time and targets that are no
    // numbers, at random.
    let mut state = 29u64;
    for _ in 0..300 {
        let mut p = Pace::new();
        let mut twin = Pace::new();
        let mut at = next(&mut state);
        for _ in 0..300 {
            let dt = match next(&mut state) {
                r if r < 0.03 => 0.0,
                r if r < 0.05 => -0.01,
                _ => 0.005 + 0.06 * next(&mut state),
            };
            let shown = match next(&mut state) {
                r if r < 0.3 => at,
                r if r < 0.4 => {
                    at += 0.4 * (next(&mut state) - 0.5);
                    at
                }
                r if r < 0.42 => f64::NAN,
                r if r < 0.43 => f64::INFINITY,
                _ => {
                    at += 0.04 * (next(&mut state) - 0.5);
                    at
                }
            };
            p.observe(shown, dt, GATE);
            twin.observe(shown, dt, GATE);
            let pace = p.get();
            assert!(pace.is_finite() && pace.abs() <= GATE);
            assert!(p.slow.abs() <= GATE && p.fast.abs() <= GATE);
            assert!(p.undone.is_finite() && p.idle >= 0.0);
            // Never against the slow average, never past either average.
            assert!(pace * p.slow >= 0.0);
            assert!(pace.abs() <= p.slow.abs() && pace.abs() <= p.fast.abs());
            // No beat is longer than the longest wait.
            assert!(p.beats.iter().all(|&b| (0.0..=MAX_WAIT).contains(&b)));
            // The same targets at the same times give the same pace.
            assert_eq!(pace, twin.get());
        }
        p.lose();
        assert_eq!(p, Pace::new());
    }
}
