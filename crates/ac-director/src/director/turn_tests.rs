//! Scenario tests for the two rules that keep a shot of something that
//! moves from being passed over: equal scores take turns (step 5 of the
//! director's module docs), and a camera still travelling delays the take
//! instead of changing the choice (step 7).

use std::collections::HashSet;
use std::time::Duration;

use ac_core::ShotId;

use super::test_support::{Sim, director, id, input, subject, tick_time, wide};
use super::{Director, DirectorDecision};
use crate::{ContentProfile, DirectorConfig, DirectorMode, Reason, ShotCandidate};

/// A wide and `n` subjects of full quality, `s1` to `sn`, each on a source
/// of its own, so that no cut between them is a jump cut.
fn stage(n: usize) -> Vec<ShotCandidate> {
    let mut list = vec![wide("wide", "cam0")];
    list.extend((1..=n).map(|i| subject(&format!("s{i}"), &format!("cam{i}"), 1.0)));
    list
}

/// The names of `shots`.
fn names(shots: &[ShotId]) -> Vec<&str> {
    shots.iter().map(|s| s.0.as_str()).collect()
}

#[test]
fn every_equal_shot_has_its_turn_before_any_has_a_second() {
    // Twelve shots of twenty seconds each make a round of four minutes:
    // four times the window of the recency penalty, so at every choice
    // several shots stand level again.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(800), |_| stage(12));
    let order = sim.subject_takes();
    assert!(order.len() >= 36, "{order:?}");
    // The first round is the listing; every later take repeats the take
    // twelve before it, so each round is every shot once.
    let first: Vec<String> = (1..=12).map(|i| format!("s{i}")).collect();
    assert_eq!(names(&order[..12]), first);
    for (i, shot) in order.iter().enumerate().skip(12) {
        assert_eq!(shot, &order[i - 12], "take {i} of {order:?}");
    }
    // The wide is the establishing shot and nothing else: a full shot was
    // always on offer.
    assert_eq!(
        sim.takes.iter().filter(|(_, s, _)| s.0 == "wide").count(),
        1
    );
}

#[test]
fn turns_are_by_time_off_program_not_by_the_listing() {
    // Six shots, listed backwards once each has had its first turn (the
    // listing orders only shots that have waited equally, as those never on
    // program have). The order of the first round holds from then on: it
    // is who waited longest, not who is listed first.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(500), |now| {
        let mut list = stage(6);
        if now >= Duration::from_secs(150) {
            list.reverse();
        }
        list
    });
    let order = sim.subject_takes();
    assert!(order.len() >= 18, "{order:?}");
    assert_eq!(names(&order[..6]), ["s1", "s2", "s3", "s4", "s5", "s6"]);
    for (i, shot) in order.iter().enumerate().skip(6) {
        assert_eq!(shot, &order[i - 6], "take {i} of {order:?}");
    }
}

#[test]
fn a_shot_never_on_program_goes_before_those_that_had_their_turn() {
    // A seventh subject walks on in the second round, listed last. Its shot
    // is the next one chosen: it has waited longest, having never been on.
    let appears = Duration::from_secs(200);
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(400), |now| {
        let mut list = stage(6);
        if now >= appears {
            list.push(subject("new", "cam9", 1.0));
        }
        list
    });
    let after: Vec<&str> = sim
        .takes
        .iter()
        .filter(|(at, _, _)| *at >= appears)
        .map(|(_, s, _)| s.0.as_str())
        .collect();
    // The take that was already staged goes first; the newcomer is next,
    // and then it waits a whole round, now of seven, like everyone else.
    assert!(after.len() >= 9, "{after:?}");
    assert_eq!((after[1], after[8]), ("new", "new"), "{after:?}");
    let round: HashSet<&&str> = after[1..8].iter().collect();
    assert_eq!(round.len(), 7, "{after:?}");
}

#[test]
fn a_higher_priority_shot_comes_round_sooner_and_starves_no_one() {
    // One subject two levels up among eight. It returns as soon as its
    // penalty is below its lead (after 40 s, every third shot), and the
    // other seven still take turns among themselves, each as often as the
    // others.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(900), |_| {
        let mut list = stage(8);
        list[3].priority = 2;
        list
    });
    let order = sim.subject_takes();
    let count = |name: &str| order.iter().filter(|s| s.0 == name).count();
    let lead = count("s3");
    let others: Vec<usize> = [1, 2, 4, 5, 6, 7, 8]
        .iter()
        .map(|i| count(&format!("s{i}")))
        .collect();
    let (least, most) = (others.iter().min().unwrap(), others.iter().max().unwrap());
    assert!(lead >= 2 * most, "{lead} against {others:?} in {order:?}");
    assert!(*least >= 3 && most - least <= 1, "{others:?} in {order:?}");
    // And it never follows itself.
    assert!(order.windows(2).all(|w| w[0] != w[1]), "{order:?}");
}

#[test]
fn a_shot_shown_a_little_less_well_waits_for_the_penalty_to_reach_it() {
    // Turns are for equal scores. A shot at 0.85 among shots at 0.9 is not
    // level with them: without the recency penalty it is never chosen, and
    // with it, it is chosen whenever the two better shots are fresh off
    // program.
    let uneven = |_| {
        let mut list = stage(3);
        list[1].quality = 0.9;
        list[2].quality = 0.9;
        list[3].quality = 0.85;
        list
    };
    let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
    config.scoring.variety_penalty = 0.0;
    let mut sim = Sim::new(Director::new(config).unwrap(), None);
    sim.run(Duration::from_secs(120), uneven);
    let order = sim.subject_takes();
    assert!(order.len() >= 9, "{order:?}");
    assert!(order.iter().all(|s| s.0 != "s3"), "{order:?}");
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Music), None);
    sim.run(Duration::from_secs(120), uneven);
    let order = sim.subject_takes();
    assert!(
        order.iter().filter(|s| s.0 == "s3").count() >= 3,
        "{order:?}"
    );
}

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
    let three = |b_quality| {
        vec![
            subject("a", "cam1", 1.0),
            ShotCandidate {
                settled: 0.0,
                quality: b_quality,
                ..subject("b", "cam2", 1.0)
            },
            ShotCandidate {
                settled: 0.0,
                ..subject("c", "cam3", 1.0)
            },
        ]
    };
    assert_eq!(
        tick_due(&mut d, 1, Some("b"), &three(1.0)).reason,
        settling(500)
    );
    assert_eq!(
        tick_due(&mut d, 2, Some("b"), &three(1.0)).reason,
        settling(400)
    );
    // The suggestion loses its subject: the next shot takes its place and
    // is staged first, and the wait goes on from where it was.
    let changed = tick_due(&mut d, 3, Some("b"), &three(0.0));
    assert_eq!(
        (changed.reason, changed.suggestion),
        (Reason::AwaitingPreview, Some(id("c")))
    );
    assert_eq!(
        tick_due(&mut d, 4, Some("c"), &three(0.0)).reason,
        settling(200)
    );
    assert_eq!(
        tick_due(&mut d, 5, Some("c"), &three(0.0)).reason,
        settling(100)
    );
    let taken = tick_due(&mut d, 6, Some("c"), &three(0.0));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("c"));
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
    // So does a clock that steps back.
    assert_eq!(
        tick_due(&mut d, 8, Some("b"), &due(0.0)).reason,
        settling(300)
    );
    assert_eq!(
        tick_due(&mut d, 2, Some("b"), &due(0.0)).reason,
        settling(500)
    );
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
    // of a settled one that waited less.
    for mode in [DirectorMode::Suggest, DirectorMode::Auto] {
        let mut d = director(mode, ContentProfile::Talk);
        let cands = vec![
            subject("a", "cam1", 1.0),
            ShotCandidate {
                settled: 0.0,
                ..subject("b", "cam2", 1.0)
            },
            ShotCandidate {
                recently_used_at: Some(Duration::ZERO),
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
