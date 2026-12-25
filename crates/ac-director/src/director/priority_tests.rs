//! Scenario tests for prompt priority: at equal waits the shot whose
//! prompt the operator ranked higher has its turn first, a level counts
//! for more than how well a good shot shows its subject but never puts a
//! poor picture ahead of a good one, a lead in turn obeys the margin and
//! the hold, and priority is in no comparison of pictures: it neither
//! cuts a shot short nor keeps one on air. With every candidate at
//! priority 0 (one priority everywhere) the other scenario tests run
//! unchanged.

use std::time::Duration;

use super::test_support::{Sim, director, id, input, subject, tick_time};
use crate::{ContentProfile, DirectorMode, Reason, ShotCandidate};

/// [`subject`] with its prompt `levels` above the lowest priority.
fn ranked(name: &str, source: &str, quality: f32, levels: u8) -> ShotCandidate {
    ShotCandidate {
        priority: levels,
        ..subject(name, source, quality)
    }
}

#[test]
fn equal_quality_suggests_the_higher_priority_shot() {
    let on_air = id("x");
    let suggest = |cands: &[ShotCandidate]| {
        let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
        d.tick(&input(
            Duration::ZERO,
            Some(&on_air),
            None,
            Duration::ZERO,
            cands,
        ))
        .suggestion
    };
    let x = subject("x", "cam0", 0.9);
    // Equal quality and priority: the tie goes to the earlier candidate.
    let level = [
        x.clone(),
        ranked("a", "cam1", 0.9, 0),
        ranked("b", "cam2", 0.9, 0),
    ];
    assert_eq!(suggest(&level), Some(id("a")));
    // One level is enough to win a fresh choice, wherever b is listed.
    let b_up = [
        x.clone(),
        ranked("a", "cam1", 0.9, 0),
        ranked("b", "cam2", 0.9, 1),
    ];
    assert_eq!(suggest(&b_up), Some(id("b")));
    let b_first = [x, ranked("b", "cam2", 0.9, 1), ranked("a", "cam1", 0.9, 0)];
    assert_eq!(suggest(&b_first), Some(id("b")));
}

#[test]
fn a_level_outweighs_a_little_quality_and_never_a_poor_picture() {
    let on_air = id("x");
    let suggest = |b_quality: f32, b_levels: u8| {
        let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
        let cands = [
            subject("x", "cam0", 1.0),
            ranked("a", "cam1", 1.0, 0),
            ranked("b", "cam2", b_quality, b_levels),
        ];
        d.tick(&input(
            Duration::ZERO,
            Some(&on_air),
            None,
            Duration::ZERO,
            &cands,
        ))
        .suggestion
    };
    // Shown a fifth less well, b weighs 0.8 against a's 1 and waits.
    assert_eq!(suggest(0.8, 0), Some(id("a")));
    // One level up it weighs 1.2: its turn comes first.
    assert_eq!(suggest(0.8, 1), Some(id("b")));
    // Shown too little to be as good a picture as a wide, no level helps:
    // four levels would weigh 3.5, and a still goes first.
    assert_eq!(suggest(0.7, 4), Some(id("a")));
}

#[test]
fn a_lead_in_turn_must_be_clear_and_held_to_displace_the_incumbent() {
    // At 100 s, a has waited 100 s and b, one level up, 70 s: b's claim of
    // 105 weighted seconds is ahead, but not by the margin of a tenth.
    let on_air = id("x");
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let mut tick = |k: u64, cands: &[ShotCandidate]| {
        let now = Duration::from_secs(100) + tick_time(k);
        d.tick(&input(now, Some(&on_air), None, tick_time(k), cands))
    };
    let x = subject("x", "cam0", 1.0);
    let a = ShotCandidate {
        recently_used_at: Some(Duration::ZERO),
        ..ranked("a", "cam1", 1.0, 0)
    };
    let b = ShotCandidate {
        recently_used_at: Some(Duration::from_secs(30)),
        ..ranked("b", "cam2", 1.0, 1)
    };
    // a is suggested while b cannot be shown, and stays when b can.
    let without = [
        x.clone(),
        a.clone(),
        ShotCandidate {
            available: false,
            ..b.clone()
        },
    ];
    assert_eq!(tick(0, &without).suggestion, Some(id("a")));
    let both = [x, a, b];
    // b's claim grows half as fast again as a's: 1.5 (70 + t) passes
    // 1.1 (100 + t) after 12.5 s. Until then a stands unchallenged.
    for k in 1..=125 {
        let decision = tick(k, &both);
        assert_eq!(decision.suggestion, Some(id("a")), "tick {k}");
        assert_eq!(decision.reason, Reason::Best, "tick {k}");
    }
    // From then on b leads, is held off for the 0.75 s hold time, and is
    // suggested on the eighth tick after.
    for k in 126..134 {
        let decision = tick(k, &both);
        assert_eq!(decision.suggestion, Some(id("a")), "tick {k}");
        assert_eq!(
            decision.reason,
            Reason::Holding {
                challenger: id("b")
            },
            "tick {k}"
        );
    }
    let changed = tick(134, &both);
    assert_eq!(changed.suggestion, Some(id("b")));
    assert_eq!(changed.reason, Reason::Best);
}

#[test]
fn auto_takes_the_higher_priority_shot_of_equal_quality() {
    let mut sim = Sim::new(
        director(DirectorMode::Auto, ContentProfile::Talk),
        Some("x"),
    );
    // Neither challenger beats program by the margin, so program stays to
    // its maximum dwell; the take then goes to the higher-priority shot,
    // although it is listed last.
    sim.run(Duration::from_secs(21), |_| {
        vec![
            subject("x", "cam0", 0.9),
            ranked("a", "cam1", 0.9, 0),
            ranked("b", "cam2", 0.9, 1),
        ]
    });
    let (when, shot, reason) = sim.takes[0].clone();
    assert_eq!(when, Duration::from_secs(20));
    assert_eq!(shot, id("b"));
    assert_eq!(reason, Reason::MaxDwell);
    assert_eq!(sim.takes.len(), 1);
}

#[test]
fn priority_neither_cuts_a_shot_short_nor_keeps_one_on_air() {
    // Priority says how often, never how long. Program b shows its subject
    // a fifth less well than a, which waits: a is the better picture and
    // is taken at the minimum dwell, however many levels b stands above.
    let run = |b_quality: f32, a_levels: u8, b_levels: u8| {
        let mut sim = Sim::new(
            director(DirectorMode::Auto, ContentProfile::Talk),
            Some("b"),
        );
        sim.run(Duration::from_secs(21), |_| {
            vec![
                ranked("a", "cam1", 1.0, a_levels),
                ranked("b", "cam2", b_quality, b_levels),
            ]
        });
        sim.takes
    };
    for b_levels in [0, 4] {
        let takes = run(0.8, 0, b_levels);
        assert_eq!(takes[0], (Duration::from_secs(4), id("a"), Reason::Better));
    }
    // And with both shown in full, b has its whole twenty seconds, however
    // many levels a stands above it.
    for a_levels in [0, 4] {
        let takes = run(1.0, a_levels, 0);
        assert_eq!(
            takes,
            [(Duration::from_secs(20), id("a"), Reason::MaxDwell)]
        );
    }
}
