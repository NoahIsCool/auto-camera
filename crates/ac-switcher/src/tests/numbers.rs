//! Tests for the numbers the switcher is given from outside: a T-bar
//! position and a transition's duration here, a time step in the parent
//! module. None of them may leave a transition whose progress is not a
//! number, since every share of the picture and every lamp is worked out
//! from it.

use super::*;

/// Positions no lever can be at.
const NOT_POSITIONS: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

/// Numbers that are no length of time.
const NOT_SECONDS: [f64; 6] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, -1.0];

/// Moves the T-bar of `s` to `bad`, which must be refused as no position
/// and change nothing.
fn refused(s: &mut Switcher, bad: f64) {
    let before = s.clone();
    let result = s.set_tbar(bad, all);
    assert!(
        matches!(result, Err(SwitchError::InvalidPosition(_))),
        "{bad}: {result:?}"
    );
    assert_eq!(*s, before, "{bad}");
    assert_eq!(s.output(), before.output(), "{bad}");
}

#[test]
fn a_position_that_is_not_a_number_is_refused_at_rest() {
    for bad in NOT_POSITIONS {
        // At the near end, and at the far end after a completed move.
        let mut s = staged();
        refused(&mut s, bad);
        assert!(!s.in_transition(), "{bad}");
        assert_eq!(s.program(), Some(&id("wide")), "{bad}");
        s.set_tbar(1.0, all).unwrap();
        refused(&mut s, bad);
        assert!(!s.in_transition(), "{bad}");
        assert_eq!(s.program(), Some(&id("pastor")), "{bad}");
        // With nothing staged it is still the position that is wrong.
        refused(&mut Switcher::new(), bad);
    }
    let text = |p: f64| staged().set_tbar(p, all).unwrap_err().to_string();
    assert_eq!(text(f64::NAN), "invalid T-bar position NaN");
    assert_eq!(text(f64::NEG_INFINITY), "invalid T-bar position -inf");
}

#[test]
fn a_position_that_is_not_a_number_leaves_a_held_transition_where_it_is() {
    for bad in NOT_POSITIONS {
        for kind in [TransitionKind::Mix, TransitionKind::Dip] {
            let mut s = staged();
            s.set_transition(transition(kind, 1.0)).unwrap();
            s.set_tbar(0.4, all).unwrap();
            let held = s.clone();
            refused(&mut s, bad);
            assert!(s.tbar_held(), "{bad} {kind:?}");
            // The picture and the lamps are those of the lever at 0.4.
            for shot in ["wide", "pastor"] {
                let share = s.exposure(&id(shot));
                assert_eq!(share, held.exposure(&id(shot)), "{bad} {kind:?}");
                assert!((0.0..=1.0).contains(&share), "{bad} {kind:?}: {share}");
            }
            assert!(s.tally(&id("wide")).program, "{bad} {kind:?}");
            // The next real move carries on from there.
            s.set_tbar(1.0, all).unwrap();
            assert_eq!(s.program(), Some(&id("pastor")), "{bad} {kind:?}");
        }
    }
}

#[test]
fn a_position_that_is_not_a_number_is_refused_on_the_way_back_too() {
    // The lever rests at the far end after a completed move and travels
    // back: an endless position must not read as either end.
    for bad in NOT_POSITIONS {
        let mut s = staged();
        s.set_tbar(1.0, all).unwrap();
        s.set_tbar(0.7, all).unwrap();
        refused(&mut s, bad);
        assert!(s.tbar_held(), "{bad}");
        assert!((s.exposure(&id("wide")) - ease(0.3)).abs() < 1e-12, "{bad}");
        s.set_tbar(1.0, all).unwrap();
        assert_eq!(s.program(), Some(&id("pastor")), "{bad}: abandoned");
    }
}

#[test]
fn a_position_that_is_not_a_number_is_refused_before_the_lever_is_busy() {
    let mut s = mixing(0.2);
    for bad in NOT_POSITIONS {
        refused(&mut s, bad);
    }
    assert_eq!(s.set_tbar(0.5, all), Err(SwitchError::Busy));
}

#[test]
fn a_position_out_of_range_is_the_nearer_end() {
    for (below, above) in [(-0.2, 1.2), (f64::MIN, f64::MAX)] {
        let mut s = staged();
        s.set_tbar(below, all).unwrap();
        assert!(!s.in_transition(), "{below}: at rest");
        s.set_tbar(0.5, all).unwrap();
        s.set_tbar(above, all).unwrap();
        assert_eq!(s.program(), Some(&id("pastor")), "{above}: taken");
        s.set_tbar(0.5, all).unwrap();
        s.set_tbar(above, all).unwrap();
        assert_eq!(s.program(), Some(&id("pastor")), "{above}: abandoned");
        s.set_tbar(below, all).unwrap();
        assert_eq!(s.program(), Some(&id("wide")), "{below}: taken back");
    }
}

#[test]
fn a_mix_or_a_dip_needs_a_positive_number_of_seconds() {
    for kind in [TransitionKind::Mix, TransitionKind::Dip] {
        for duration in NOT_SECONDS {
            let mut s = staged();
            let before = s.clone();
            let result = s.set_transition(transition(kind, duration));
            assert!(
                matches!(result, Err(SwitchError::InvalidDuration(_))),
                "{kind:?} {duration}: {result:?}"
            );
            assert_eq!(s, before, "{kind:?} {duration}");
        }
        // The shortest and the longest there are run, and end, on numbers.
        for duration in [5e-324, f64::MIN_POSITIVE, f64::MAX] {
            let mut s = staged();
            s.set_transition(transition(kind, duration)).unwrap();
            s.auto(all).unwrap();
            s.tick(duration / 4.0, all);
            for shot in ["wide", "pastor"] {
                let share = s.exposure(&id(shot));
                assert!((0.0..=1.0).contains(&share), "{duration}: {share}");
            }
            s.tick(f64::MAX, all);
            assert!(!s.in_transition(), "{kind:?} {duration}");
            assert_eq!(s.program(), Some(&id("pastor")), "{kind:?} {duration}");
        }
    }
}

#[test]
fn the_duration_of_a_cut_is_never_read() {
    for duration in NOT_SECONDS {
        let mut s = staged();
        s.set_transition(transition(TransitionKind::Cut, duration))
            .unwrap();
        // Under a selected cut the T-bar runs a mix by hand; the clock does
        // not move it, whatever the duration it carries.
        s.set_tbar(0.5, all).unwrap();
        for dt in [0.1, 10.0] {
            s.tick(dt, all);
        }
        assert!(s.tbar_held(), "{duration}");
        for shot in ["wide", "pastor"] {
            let share = s.exposure(&id(shot));
            assert!((share - 0.5).abs() < 1e-12, "{duration}: {share}");
        }
        s.set_tbar(1.0, all).unwrap();
        assert_eq!(s.program(), Some(&id("pastor")), "{duration}");
        // Auto cuts.
        s.auto(all).unwrap();
        assert!(!s.in_transition(), "{duration}");
        assert_eq!(s.program(), Some(&id("wide")), "{duration}");
    }
}
