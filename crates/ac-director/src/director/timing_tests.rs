//! Scenario tests for the director's timing rules: minimum and maximum
//! dwell, hysteresis, fallback on loss, rotation in a small pool and clock
//! discontinuities.

use std::time::Duration;

use ac_core::ShotId;

use super::Director;
use super::test_support::{Sim, director, id, input, stage, subject, tick_time, wide};
use crate::{ContentProfile, DirectorConfig, DirectorMode, Reason, ShotCandidate, TransitionHint};

#[test]
fn min_dwell_is_respected() {
    for profile in [ContentProfile::Talk, ContentProfile::Music] {
        let min = DirectorConfig::new(DirectorMode::Auto, profile).dwell.min;
        let mut sim = Sim::new(director(DirectorMode::Auto, profile), Some("a"));
        // b beats a by far more than the margin from the very first tick.
        let decisions = sim.run(Duration::from_secs(6), |_| {
            vec![subject("a", "cam1", 0.5), subject("b", "cam2", 0.95)]
        });
        let (when, shot, reason) = sim.takes[0].clone();
        assert_eq!(when, min, "{profile:?}");
        assert_eq!(shot, id("b"));
        assert_eq!(reason, Reason::Better);
        for (now, d) in decisions.iter().filter(|(now, _)| *now < min) {
            assert!(d.take.is_none());
            let remaining = min - *now;
            assert_eq!(d.reason, Reason::MinDwell { remaining });
        }
    }
}

#[test]
fn max_shot_dwell_forces_a_take() {
    let mut sim = Sim::new(
        director(DirectorMode::Auto, ContentProfile::Talk),
        Some("a"),
    );
    // b is close to a but never leads by the margin.
    sim.run(Duration::from_secs(25), |_| {
        vec![subject("a", "cam1", 0.9), subject("b", "cam2", 0.85)]
    });
    let (when, shot, reason) = sim.takes[0].clone();
    assert_eq!(when, Duration::from_secs(20));
    assert_eq!(shot, id("b"));
    assert_eq!(reason, Reason::MaxDwell);
    assert_eq!(sim.takes.len(), 1);
}

#[test]
fn max_wide_dwell_forces_a_take() {
    let mut sim = Sim::new(
        director(DirectorMode::Auto, ContentProfile::Talk),
        Some("wide"),
    );
    // a scores 0.8 against the wide's 0.75: not enough lead to take early.
    sim.run(Duration::from_secs(12), |_| {
        vec![wide("wide", "cam1"), subject("a", "cam2", 0.8)]
    });
    let (when, shot, reason) = sim.takes[0].clone();
    assert_eq!(when, Duration::from_secs(10));
    assert_eq!(shot, id("a"));
    assert_eq!(reason, Reason::MaxDwell);
}

#[test]
fn a_program_shot_that_left_the_list_is_timed_as_a_subject_shot() {
    // `a` is on program and leaves the list just before 8 s (its subject
    // retired). What kind of shot it was is not known any more, so it has
    // the longest dwell of a subject shot, for music the shorter of the
    // two: the take that falls due at 8 s goes by the dwell and does not
    // wait for the fallback's cut 0.4 s later.
    let mut sim = Sim::new(
        director(DirectorMode::Auto, ContentProfile::Music),
        Some("a"),
    );
    sim.run(Duration::from_secs(9), |now| {
        let mut list = vec![wide("wide", "cam0")];
        if now < Duration::from_millis(7_900) {
            list.push(subject("a", "cam1", 0.9));
        }
        list
    });
    let at = Duration::from_secs(8);
    assert_eq!(sim.takes, [(at, id("wide"), Reason::MaxDwell)]);
}

/// Program `wide` plus subjects `a` and `b` with the given qualities.
fn pair(qa: f32, qb: f32) -> Vec<ShotCandidate> {
    vec![
        wide("wide", "cam"),
        subject("a", "cam2", qa),
        subject("b", "cam3", qb),
    ]
}

#[test]
fn hysteresis_prevents_flapping_between_near_equal_shots() {
    let suggest = || {
        Sim::new(
            director(DirectorMode::Suggest, ContentProfile::Talk),
            Some("wide"),
        )
    };
    // a and b swap the lead every tick by less than the margin.
    let small = suggest().run(Duration::from_secs(20), |now| {
        if (now.as_millis() / 100) % 2 == 0 {
            pair(0.80, 0.85)
        } else {
            pair(0.85, 0.80)
        }
    });
    let first = small[0].1.suggestion.clone();
    assert!(small.iter().all(|(_, d)| d.suggestion == first));

    // Large swings that never last the hold time do not switch either.
    let large = suggest().run(Duration::from_secs(20), |now| {
        if (now.as_millis() / 500) % 2 == 0 {
            pair(0.95, 0.75)
        } else {
            pair(0.75, 0.95)
        }
    });
    let first = large[0].1.suggestion.clone();
    assert_eq!(first, Some(id("a")));
    assert!(large.iter().all(|(_, d)| d.suggestion == first));
    let holding = |d: &crate::DirectorDecision| matches!(d.reason, Reason::Holding { .. });
    assert!(large.iter().any(|(_, d)| holding(d)));
}

#[test]
fn sustained_challenger_replaces_suggestion_after_hold() {
    let mut sim = Sim::new(
        director(DirectorMode::Suggest, ContentProfile::Talk),
        Some("wide"),
    );
    let decisions = sim.run(Duration::from_secs(3), |now| {
        let qb = if now >= Duration::from_secs(1) {
            0.95
        } else {
            0.7
        };
        pair(0.8, qb)
    });
    let switched = decisions
        .iter()
        .find(|(_, d)| d.suggestion == Some(id("b")))
        .unwrap()
        .0;
    // Lead starts at 1.0 s; the first 10 Hz tick at least 0.75 s later is 1.8 s.
    assert_eq!(switched, Duration::from_millis(1800));
    let holding = &decisions[15].1;
    assert_eq!(holding.suggestion, Some(id("a")));
    let challenger = id("b");
    assert_eq!(holding.reason, Reason::Holding { challenger });
}

/// Candidates for the loss tests: program `a` loses tracking from 10 s on.
fn loss_catalog(now: Duration) -> Vec<ShotCandidate> {
    let qa = if now >= Duration::from_secs(10) {
        0.1
    } else {
        0.9
    };
    vec![
        subject("a", "cam1", qa),
        subject("b", "cam2", 0.95),
        wide("wide", "cam1"),
    ]
}

#[test]
fn suggestion_falls_back_to_wide_on_loss() {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let a = id("a");
    for k in 0..=120 {
        let now = tick_time(k);
        let cands = loss_catalog(now);
        let decision = d.tick(&input(now, Some(&a), None, now, &cands));
        assert!(decision.take.is_none());
        if now < Duration::from_millis(10_500) {
            assert_eq!(decision.suggestion, Some(id("b")), "at {now:?}");
        } else {
            // Immediate: no hold time even though b still scores higher.
            assert_eq!(decision.suggestion, Some(id("wide")), "at {now:?}");
            assert_eq!(decision.reason, Reason::Fallback);
        }
    }
}

#[test]
fn auto_falls_back_immediately_with_a_cut() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let (a, b) = (id("a"), id("b"));
    // Program has been on air for only 1 s: well inside the minimum dwell.
    let on_air = Duration::from_secs(1);
    for k in 0..=105 {
        let now = tick_time(k);
        let cands = loss_catalog(now);
        let decision = d.tick(&input(now, Some(&a), Some(&b), on_air, &cands));
        if now < Duration::from_millis(10_500) {
            assert!(decision.take.is_none());
        } else {
            let take = decision.take.unwrap();
            assert_eq!(take.shot, id("wide"));
            assert_eq!(take.transition, TransitionHint::Cut);
            assert_eq!(decision.reason, Reason::Fallback);
        }
    }
}

#[test]
fn brief_dip_does_not_fall_back() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let a = id("a");
    for k in 0..=50 {
        let now = tick_time(k);
        let lost = (10..14).contains(&k);
        let cands = [
            subject("a", "cam1", if lost { 0.1 } else { 0.9 }),
            wide("wide", "cam1"),
        ];
        let decision = d.tick(&input(now, Some(&a), None, Duration::from_secs(1), &cands));
        assert_ne!(decision.reason, Reason::Fallback);
        assert!(decision.take.is_none());
    }
}

#[test]
fn missing_or_unavailable_program_counts_as_lost() {
    for listed in [false, true] {
        let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
        let a = id("a");
        let mut cands = vec![subject("b", "cam2", 0.95), wide("wide", "cam1")];
        if listed {
            let mut down = subject("a", "cam1", 0.9);
            down.available = false;
            cands.push(down);
        }
        let zero = Duration::ZERO;
        let early = d.tick(&input(zero, Some(&a), None, zero, &cands));
        assert_eq!(early.suggestion, Some(id("b")));
        let late = d.tick(&input(tick_time(5), Some(&a), None, tick_time(5), &cands));
        assert_eq!(late.reason, Reason::Fallback);
        assert_eq!(late.suggestion, Some(id("wide")));
    }
}

/// A wide and three subjects of equal quality on four sources.
fn band(_: Duration) -> Vec<ShotCandidate> {
    vec![
        wide("wide", "cam0"),
        subject("a", "cam1", 0.9),
        subject("b", "cam2", 0.9),
        subject("c", "cam3", 0.9),
    ]
}

#[test]
fn a_small_pool_rotates_with_or_without_the_penalty_and_never_through_the_wide() {
    // Three shots as good as each other take strict turns: the turns come
    // from the time off program ([`crate::turn`]), which the recency
    // penalty has no part in. The wide is the establishing shot and
    // nothing else: it stands behind every good subject shot, however
    // long it has waited and however fresh off program they are.
    for penalty in [0.3, 0.0] {
        let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
        config.scoring.variety_penalty = penalty;
        let mut sim = Sim::new(Director::new(config).unwrap(), None);
        sim.run(Duration::from_secs(120), band);
        let order = sim.subject_takes();
        assert!(order.len() >= 14, "{order:?}");
        for w in order.windows(3) {
            assert!(w[0] != w[1] && w[1] != w[2] && w[0] != w[2], "{order:?}");
        }
        assert!(sim.takes.iter().skip(1).all(|(_, s, _)| s.0 != "wide"));
    }
}

#[test]
fn clock_step_backwards_restarts_timers() {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let program = id("wide");
    let (before, after) = (pair(0.8, 0.7), pair(0.8, 0.95));
    let at = Duration::from_millis;
    let mut tick = |ms, cands: &[ShotCandidate]| {
        d.tick(&input(at(ms), Some(&program), None, at(ms), cands))
            .suggestion
    };
    assert_eq!(tick(0, &before), Some(id("a")));
    assert_eq!(tick(1000, &after), Some(id("a")));
    assert_eq!(tick(1500, &after), Some(id("a")));
    // The clock jumps back: the lead timer restarts at 1.2 s, so 1.8 s is
    // too early (it would have switched without the restart).
    assert_eq!(tick(1200, &after), Some(id("a")));
    assert_eq!(tick(1800, &after), Some(id("a")));
    assert_eq!(tick(2000, &after), Some(id("b")));
}

#[test]
fn a_clock_step_backwards_restarts_the_wait_of_a_better_shot() {
    // The wide has been on air long enough to be left, and a is a better
    // picture by more than the margin: the take falls due once a has
    // been that for the hold (0.75 s). Half a second in, the clock steps
    // back by fifty seconds. The wait is counted from the step: the take
    // comes a hold after it, neither sooner (on the half second already
    // waited) nor only when the clock has caught up with the old count.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let (program, a) = (id("wide"), id("a"));
    let cands = [wide("wide", "cam1"), subject("a", "cam2", 1.0)];
    let on_air = Duration::from_secs(5);
    let mut tick = |ms| {
        let now = Duration::from_millis(ms);
        let decision = d.tick(&input(now, Some(&program), Some(&a), on_air, &cands));
        assert_eq!(decision.suggestion, Some(a.clone()), "at {ms} ms");
        decision.take.map(|take| (take.shot, decision.reason))
    };
    assert_eq!(tick(100_000), None);
    assert_eq!(tick(100_500), None);
    assert_eq!(tick(50_000), None);
    assert_eq!(tick(50_500), None);
    assert_eq!(tick(50_700), None);
    assert_eq!(tick(50_750), Some((a.clone(), Reason::Better)));
}

#[test]
fn a_clock_step_backwards_starts_the_waits_of_new_shots_afresh() {
    // a is first seen at 100 s and never goes on program. The clock steps
    // back to 10 s: its wait is counted from there, not from a sighting
    // that is now ninety seconds in the future (which would hold its wait
    // at the bare credit until the clock got there again). b appears ten
    // seconds later and stays behind a, which has waited longer.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let x = id("x");
    let alone = [subject("x", "cam9", 1.0), subject("a", "cam1", 1.0)];
    let both = [
        subject("x", "cam9", 1.0),
        subject("a", "cam1", 1.0),
        subject("b", "cam2", 1.0),
    ];
    let secs = Duration::from_secs;
    let mut tick = |s: u64, cands: &[ShotCandidate]| {
        d.tick(&input(secs(s), Some(&x), None, secs(1), cands))
            .suggestion
    };
    assert_eq!(tick(100, &alone), Some(id("a")));
    assert_eq!(tick(10, &alone), Some(id("a")));
    // From 20 s to 50 s b would lead a by ever more (its wait growing, a's
    // not) and take the suggestion within a few seconds.
    for s in 20..=50 {
        assert_eq!(tick(s, &both), Some(id("a")), "at {s} s");
    }
}

#[test]
fn after_a_clock_step_backwards_every_shot_still_has_its_turn() {
    // Six shots in rotation for ten minutes, then the clock steps back to
    // zero (a source that restarts its timestamps) while the engine's
    // stamps of when each shot left program are still those of the old
    // clock: up to ten minutes ahead of the new one. A stamp that counted
    // as "just now" for as long as it lay ahead would leave its shot with
    // no claim for those ten minutes, and the two shots stamped earliest
    // would pass the air between them. A stamp from the future counts as
    // none instead: the five shots off program have a turn each in the
    // first round, 20 s apart.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(600), |_| stage(6));
    let (before, on_air) = (sim.takes.len(), sim.program.clone().unwrap());
    let ahead = sim.used.values().filter(|at| **at > tick_time(1050));
    assert!(ahead.count() >= 4, "stamps of the old clock lie ahead");
    (sim.next, sim.on_air_since) = (0, Duration::ZERO);
    sim.run(Duration::from_secs(105), |_| stage(6));
    let after: Vec<&ShotId> = sim.takes[before..].iter().map(|(_, s, _)| s).collect();
    assert_eq!(after.len(), 5, "{after:?}");
    for i in 1..=6 {
        let shot = id(&format!("s{i}"));
        assert_eq!(
            after.iter().filter(|s| ***s == shot).count(),
            usize::from(shot != on_air),
            "{shot:?} in {after:?}"
        );
    }
}

#[test]
fn a_lead_has_held_on_the_tick_it_has_lasted_the_hold_exactly() {
    // A hold of half a second on the 10 Hz clock: a lead that starts on
    // one tick has held on the fifth tick after it, not the sixth.
    let mut config = DirectorConfig::new(DirectorMode::Suggest, ContentProfile::Talk);
    config.hold = Duration::from_millis(500);
    let mut sim = Sim::new(Director::new(config).unwrap(), Some("wide"));
    let decisions = sim.run(Duration::from_secs(3), |now| {
        let qb = if now >= Duration::from_secs(1) {
            0.95
        } else {
            0.76
        };
        pair(0.8, qb)
    });
    let switched = decisions
        .iter()
        .find(|(_, d)| d.suggestion == Some(id("b")))
        .unwrap()
        .0;
    assert_eq!(switched, Duration::from_millis(1500));
    // The same for a suggestion that beats program: a at 1.0 against
    // program b at 0.8 from the first tick, well past the minimum dwell.
    // The take is due on the fifth tick after, and waits one more to be
    // staged.
    let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Talk);
    config.hold = Duration::from_millis(500);
    let mut d = Director::new(config).unwrap();
    let (a, b) = (id("a"), id("b"));
    let cands = [subject("a", "cam1", 1.0), subject("b", "cam2", 0.8)];
    let on_air = Duration::from_secs(5);
    for k in 0..5 {
        let decision = d.tick(&input(tick_time(k), Some(&b), Some(&a), on_air, &cands));
        assert_eq!(
            (decision.reason, decision.take),
            (Reason::Best, None),
            "{k}"
        );
    }
    let taken = d.tick(&input(tick_time(5), Some(&b), Some(&a), on_air, &cands));
    assert_eq!(taken.reason, Reason::Better);
    assert_eq!(taken.take.unwrap().shot, a);
}

#[test]
fn a_shot_back_on_program_soon_is_not_cut_short_for_having_been_on() {
    // Program a left the air ten seconds before it came back (two shots
    // alternate): the recency penalty that would still be running on it is
    // for choosing shots, not for judging the picture on air. b, as good a
    // picture and never on, is no better one, and a has its full time.
    let mut sim = Sim::new(
        director(DirectorMode::Auto, ContentProfile::Talk),
        Some("a"),
    );
    sim.used.insert(id("a"), Duration::ZERO);
    sim.run(Duration::from_secs(21), |_| {
        vec![subject("a", "cam1", 1.0), subject("b", "cam2", 1.0)]
    });
    assert_eq!(
        sim.takes,
        [(Duration::from_secs(20), id("b"), Reason::MaxDwell)]
    );
}
