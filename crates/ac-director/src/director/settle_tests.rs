//! Scenario tests for the settling wait (step 8 of the director's module
//! docs): a camera still travelling delays a due take for a moment, once
//! per take, and never changes the choice.

use std::time::Duration;

use super::test_support::{Sim, director, id, input, stage, subject, tick_time, wide};
use super::{Director, DirectorDecision};
use crate::{ContentProfile, DirectorConfig, DirectorMode, Reason, ShotCandidate};

/// Program `a` past its maximum dwell and suggestion `b`, whose camera is
/// `settled` this much; both of full quality, on sources of their own.
fn due(settled: f32) -> Vec<ShotCandidate> {
    vec![
        subject("a", "cam1", 1.0),
        ShotCandidate {
            settled,
            ..subject("b", "cam2", 1.0)
        },
    ]
}

/// One tick of `d` at tick `k` with `a` on program for 21 s (a second
/// past the longest dwell of the talk profile) and `preview` staged.
fn tick_due(
    d: &mut Director,
    k: u64,
    preview: Option<&str>,
    cands: &[ShotCandidate],
) -> DirectorDecision {
    let (a, preview) = (id("a"), preview.map(id));
    let on_air = Duration::from_secs(21);
    d.tick(&input(
        tick_time(k),
        Some(&a),
        preview.as_ref(),
        on_air,
        cands,
    ))
}

/// The reason for a take that waits `ms` more.
fn settling(ms: u64) -> Reason {
    Reason::Settling {
        remaining: Duration::from_millis(ms),
    }
}

#[test]
fn a_due_take_waits_for_the_camera_to_settle() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    // Not staged yet: that comes first, and is no part of the wait.
    let first = tick_due(&mut d, 0, None, &due(0.2));
    assert_eq!(
        (first.reason, first.suggestion),
        (Reason::AwaitingPreview, Some(id("b")))
    );
    // Staged and still travelling: held back, with the suggestion kept.
    let held = tick_due(&mut d, 1, Some("b"), &due(0.2));
    assert_eq!((held.reason, held.take), (settling(500), None));
    assert_eq!(held.suggestion, Some(id("b")));
    let held = tick_due(&mut d, 3, Some("b"), &due(0.59));
    assert_eq!((held.reason, held.take), (settling(300), None));
    // Settled: it goes at once, as the take it was.
    let taken = tick_due(&mut d, 4, Some("b"), &due(0.6));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("b"));
}

#[test]
fn the_wait_ends_after_settle_wait_whether_the_camera_settled_or_not() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    for (k, left) in [(1, 500), (2, 400), (3, 300), (4, 200), (5, 100)] {
        let held = tick_due(&mut d, k, Some("b"), &due(0.0));
        assert_eq!((held.reason, held.take), (settling(left), None), "tick {k}");
    }
    let taken = tick_due(&mut d, 6, Some("b"), &due(0.0));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("b"));
}

#[test]
fn a_settled_camera_never_waits() {
    for settled in [0.6, 0.8, 1.0, 7.0] {
        let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
        let taken = tick_due(&mut d, 1, Some("b"), &due(settled));
        assert_eq!(taken.reason, Reason::MaxDwell, "settled {settled}");
        assert!(taken.take.is_some());
    }
    // An unreadable settledness counts as unsettled, and still ends.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let held = tick_due(&mut d, 1, Some("b"), &due(f32::NAN));
    assert_eq!(held.reason, settling(500));
    assert!(
        tick_due(&mut d, 6, Some("b"), &due(f32::NAN))
            .take
            .is_some()
    );
}

#[test]
fn a_take_for_a_better_shot_waits_too() {
    // Program at 0.6 against a suggestion at 1.0: beaten by more than the
    // margin, so a take is due once the lead has held and the minimum
    // dwell has passed, and then it waits for the camera like any other.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let (a, b) = (id("a"), id("b"));
    let cands = |settled| {
        vec![
            subject("a", "cam1", 0.6),
            ShotCandidate {
                settled,
                ..subject("b", "cam2", 1.0)
            },
        ]
    };
    let on_air = Duration::from_secs(5);
    let mut tick = |k, settled| {
        d.tick(&input(
            tick_time(k),
            Some(&a),
            Some(&b),
            on_air,
            &cands(settled),
        ))
    };
    assert_eq!(tick(0, 0.1).reason, Reason::Best);
    // The lead has held for 0.75 s at tick 8: due, and held back.
    assert_eq!(tick(8, 0.1).reason, settling(500));
    assert_eq!(tick(10, 0.1).reason, settling(300));
    let taken = tick(11, 0.9);
    assert_eq!(taken.reason, Reason::Better);
    assert_eq!(taken.take.unwrap().shot, b);
}

#[test]
fn takes_that_cannot_wait_do_not() {
    // Nothing on program: the establishing shot goes at once, whatever its
    // settledness says.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let restless = |name: &str, source: &str| ShotCandidate {
        settled: 0.0,
        ..wide(name, source)
    };
    let cands = [restless("wide", "cam0"), subject("a", "cam1", 1.0)];
    let first = d.tick(&input(Duration::ZERO, None, None, Duration::ZERO, &cands));
    assert_eq!(first.reason, Reason::NothingOnAir);
    assert_eq!(first.take.unwrap().shot, id("wide"));
    // Program lost for half a second: the fallback goes at once too.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let a = id("a");
    let lost = [restless("wide", "cam0"), subject("a", "cam1", 0.1)];
    let on_air = Duration::from_secs(1);
    assert!(
        d.tick(&input(tick_time(0), Some(&a), None, on_air, &lost))
            .take
            .is_none()
    );
    let fallen = d.tick(&input(tick_time(5), Some(&a), None, on_air, &lost));
    assert_eq!(fallen.reason, Reason::Fallback);
    assert_eq!(fallen.take.unwrap().shot, id("wide"));
}

#[test]
fn one_wait_for_a_due_take_however_the_suggestion_changes() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let three = |b_available| {
        vec![
            subject("a", "cam1", 1.0),
            ShotCandidate {
                settled: 0.0,
                available: b_available,
                ..subject("b", "cam2", 1.0)
            },
            ShotCandidate {
                settled: 0.0,
                ..subject("c", "cam3", 1.0)
            },
        ]
    };
    assert_eq!(
        tick_due(&mut d, 1, Some("b"), &three(true)).reason,
        settling(500)
    );
    assert_eq!(
        tick_due(&mut d, 2, Some("b"), &three(true)).reason,
        settling(400)
    );
    // The suggestion can no longer be shown: the next shot takes its place
    // and is staged first, and the wait goes on from where it was.
    let changed = tick_due(&mut d, 3, Some("b"), &three(false));
    assert_eq!(
        (changed.reason, changed.suggestion),
        (Reason::AwaitingPreview, Some(id("c")))
    );
    assert_eq!(
        tick_due(&mut d, 4, Some("c"), &three(false)).reason,
        settling(200)
    );
    assert_eq!(
        tick_due(&mut d, 5, Some("c"), &three(false)).reason,
        settling(100)
    );
    let taken = tick_due(&mut d, 6, Some("c"), &three(false));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("c"));
}

#[test]
fn ticks_without_a_suggestion_do_not_restart_the_wait() {
    // The only shot to go to cannot be shown on every other tick (its
    // subject comes and goes): those ticks have no suggestion at all. The
    // wait is the take's, so it runs on through them, and the take is half
    // a second late and no more.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let flickering = |k: u64| {
        vec![
            subject("a", "cam1", 1.0),
            ShotCandidate {
                settled: 0.3,
                available: k % 2 == 1,
                ..subject("b", "cam2", 1.0)
            },
        ]
    };
    assert_eq!(
        tick_due(&mut d, 1, Some("b"), &flickering(1)).reason,
        settling(500)
    );
    for (k, left) in [(2, None), (3, Some(300)), (4, None), (5, Some(100))] {
        let decision = tick_due(&mut d, k, Some("b"), &flickering(k));
        let expected = left.map_or(Reason::NoCandidate, settling);
        assert_eq!((decision.reason, decision.take), (expected, None), "{k}");
    }
    assert_eq!(
        tick_due(&mut d, 6, Some("b"), &flickering(6)).reason,
        Reason::NoCandidate
    );
    let taken = tick_due(&mut d, 7, Some("b"), &flickering(7));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("b"));
}

#[test]
fn a_wait_cut_short_starts_afresh() {
    // A transition (the operator's) runs during the wait: no take is due
    // while it does, so the wait ends, and the next one is a whole one.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    assert_eq!(
        tick_due(&mut d, 1, Some("b"), &due(0.0)).reason,
        settling(500)
    );
    assert_eq!(
        tick_due(&mut d, 4, Some("b"), &due(0.0)).reason,
        settling(200)
    );
    let (a, b) = (id("a"), id("b"));
    let mut busy = input(
        tick_time(5),
        Some(&a),
        Some(&b),
        Duration::from_secs(21),
        &[],
    );
    let cands = due(0.0);
    busy.candidates = &cands;
    busy.in_transition = true;
    assert_eq!(d.tick(&busy).reason, Reason::TransitionInProgress);
    assert_eq!(
        tick_due(&mut d, 6, Some("b"), &due(0.0)).reason,
        settling(500)
    );
    // So does a clock that steps back: the wait is counted from the tick
    // after the step, not from a time that is now in the future.
    assert_eq!(
        tick_due(&mut d, 8, Some("b"), &due(0.0)).reason,
        settling(300)
    );
    assert_eq!(
        tick_due(&mut d, 2, Some("b"), &due(0.0)).reason,
        settling(500)
    );
    assert_eq!(
        tick_due(&mut d, 4, Some("b"), &due(0.0)).reason,
        settling(300)
    );
    let taken = tick_due(&mut d, 7, Some("b"), &due(0.0));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert!(taken.take.is_some());
}

#[test]
fn the_wait_can_be_switched_off_either_way() {
    let off = |change: fn(&mut DirectorConfig)| {
        let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Talk);
        change(&mut config);
        let mut d = Director::new(config).unwrap();
        tick_due(&mut d, 1, Some("b"), &due(0.0))
    };
    let no_wait = off(|c| c.settle_wait = Duration::ZERO);
    assert_eq!(no_wait.reason, Reason::MaxDwell);
    assert!(no_wait.take.is_some());
    let no_threshold = off(|c| c.settled_at = 0.0);
    assert_eq!(no_threshold.reason, Reason::MaxDwell);
    assert!(no_threshold.take.is_some());
}

#[test]
fn only_auto_mode_waits_and_the_choice_is_never_changed_by_it() {
    // Suggest mode takes nothing, so it has nothing to hold back; and in
    // both modes the unsettled shot is the suggestion all the same, ahead
    // of a settled one that has waited less (ten seconds off program
    // against the window a shot never on program is credited with).
    for mode in [DirectorMode::Suggest, DirectorMode::Auto] {
        let mut d = director(mode, ContentProfile::Talk);
        let cands = vec![
            subject("a", "cam1", 1.0),
            ShotCandidate {
                settled: 0.0,
                ..subject("b", "cam2", 1.0)
            },
            ShotCandidate {
                recently_used_at: Some(Duration::from_secs(290)),
                ..subject("c", "cam3", 1.0)
            },
        ];
        let a = id("a");
        let b = id("b");
        let now = Duration::from_secs(300);
        let decision = d.tick(&input(
            now,
            Some(&a),
            Some(&b),
            Duration::from_secs(21),
            &cands,
        ));
        assert_eq!(decision.suggestion, Some(b), "{mode:?}");
        let expected = match mode {
            DirectorMode::Auto => settling(500),
            _ => Reason::Best,
        };
        assert_eq!(decision.reason, expected, "{mode:?}");
        assert!(decision.take.is_none());
    }
}

#[test]
fn an_unattended_run_of_restless_cameras_is_late_by_the_wait_and_no_more() {
    // Every camera always in motion: each take is held back the whole wait
    // and then goes, so shots last the longest dwell plus half a second.
    let restless = |_| {
        stage(4)
            .into_iter()
            .map(|c| ShotCandidate {
                settled: if c.id.0 == "wide" { 1.0 } else { 0.3 },
                ..c
            })
            .collect::<Vec<_>>()
    };
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(200), restless);
    let times: Vec<Duration> = sim
        .takes
        .iter()
        .filter(|(_, _, reason)| *reason == Reason::MaxDwell)
        .map(|(at, _, _)| *at)
        .collect();
    assert!(times.len() >= 8, "{:?}", sim.takes);
    for pair in times.windows(2) {
        assert_eq!(pair[1] - pair[0], Duration::from_millis(20_500));
    }
}
