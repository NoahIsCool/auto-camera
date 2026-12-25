//! Tests of the weights, waits and claims, and of the ledger of first
//! sightings. How the claims share the air over a run is tested with the
//! director ([`crate::director`]'s turn tests).

use std::time::Duration;

use ac_core::{Rect, ShotId, SourceId};
use proptest::prelude::*;

use super::*;

/// A candidate of `kind` at `quality` and `priority`, never on program.
fn cand(kind: CandidateKind, quality: f32, priority: u8) -> ShotCandidate {
    ShotCandidate {
        id: ShotId("s".into()),
        source: SourceId("cam".into()),
        kind,
        crop: Rect::FULL,
        quality,
        settled: 1.0,
        available: true,
        recently_used_at: None,
        priority,
    }
}

/// `s` seconds.
fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

#[test]
fn the_weight_follows_the_documented_formula() {
    let w = ScoreWeights::default();
    let subject = |quality, priority| weight(&cand(CandidateKind::Subject, quality, priority), &w);
    assert_eq!(subject(1.0, 0), 1.0);
    assert_eq!(subject(0.5, 0), 0.5);
    assert_eq!(subject(1.0, 1), 1.5);
    assert_eq!(subject(1.0, 2), 2.25);
    assert_eq!(subject(1.0, 4), 5.0625);
    assert_eq!(subject(0.5, 2), 1.125);
    // A wide weighs like any shot: wides wait their turn among wides.
    assert_eq!(weight(&cand(CandidateKind::Wide, 1.0, 0), &w), 1.0);
    assert_eq!(weight(&cand(CandidateKind::Wide, 1.0, 1), &w), 1.5);
}

#[test]
fn subject_shots_as_good_as_a_wide_come_before_wides_and_poor_ones_after() {
    let w = ScoreWeights::default();
    let subject = |quality| tier(&cand(CandidateKind::Subject, quality, 0), &w);
    assert_eq!(subject(1.0), Tier::Subject);
    assert_eq!(subject(0.75), Tier::Subject);
    assert_eq!(subject(0.74), Tier::Poor);
    assert_eq!(subject(0.3), Tier::Poor);
    assert_eq!(subject(f32::NAN), Tier::Poor);
    // A wide is a wide at any quality, and priority moves no tier.
    for quality in [1.0, 0.2, f32::NAN] {
        assert_eq!(tier(&cand(CandidateKind::Wide, quality, 0), &w), Tier::Wide);
    }
    assert_eq!(tier(&cand(CandidateKind::Subject, 0.5, 4), &w), Tier::Poor);
    assert!(Tier::Subject < Tier::Wide && Tier::Wide < Tier::Poor);
    // The line is the wide's weight: with a wide worth as much as any
    // subject shot, only one shown in full comes before it.
    let level = ScoreWeights {
        wide_weight: 1.0,
        ..w
    };
    assert_eq!(
        tier(&cand(CandidateKind::Subject, 1.0, 0), &level),
        Tier::Subject
    );
    assert_eq!(
        tier(&cand(CandidateKind::Subject, 0.99, 0), &level),
        Tier::Poor
    );
}

#[test]
fn a_ratio_of_one_takes_priority_out_of_the_weight() {
    let flat = ScoreWeights {
        priority_ratio: 1.0,
        ..ScoreWeights::default()
    };
    for priority in [0, 1, 4, u8::MAX] {
        let c = cand(CandidateKind::Subject, 0.8, priority);
        assert_eq!(weight(&c, &flat), f64::from(0.8f32));
    }
}

#[test]
fn numbers_that_are_no_numbers_weigh_nothing_and_levels_are_capped() {
    let w = ScoreWeights::default();
    for quality in [f32::NAN, -0.5, 0.0, f32::NEG_INFINITY] {
        assert_eq!(weight(&cand(CandidateKind::Subject, quality, 3), &w), 0.0);
    }
    // Quality over 1 counts as 1.
    assert_eq!(weight(&cand(CandidateKind::Subject, 7.0, 0), &w), 1.0);
    // Levels beyond the cap count as the cap, at the largest ratio too.
    let steep = ScoreWeights {
        priority_ratio: 16.0,
        ..w
    };
    let capped = weight(&cand(CandidateKind::Subject, 1.0, LEVEL_CAP), &steep);
    assert_eq!(capped, 16f64.powi(i32::from(LEVEL_CAP)));
    assert_eq!(
        weight(&cand(CandidateKind::Subject, 1.0, u8::MAX), &steep),
        capped
    );
    // A ratio that is no number weighs nothing.
    for priority_ratio in [f32::NAN, f32::INFINITY] {
        let broken = ScoreWeights {
            priority_ratio,
            ..w
        };
        assert_eq!(weight(&cand(CandidateKind::Subject, 1.0, 2), &broken), 0.0);
    }
}

#[test]
fn settledness_is_in_no_weight() {
    let w = ScoreWeights::default();
    let mut c = cand(CandidateKind::Subject, 0.8, 2);
    let at_rest = weight(&c, &w);
    for settled in [0.0, 0.3, 0.99, f32::NAN] {
        c.settled = settled;
        assert_eq!(weight(&c, &w).to_bits(), at_rest.to_bits());
    }
}

#[test]
fn a_shot_waits_from_when_it_left_program() {
    let window = secs(60.0);
    let mut c = cand(CandidateKind::Subject, 1.0, 0);
    c.recently_used_at = Some(secs(40.0));
    // Its first sighting no longer matters, nor does the window.
    for first_seen in [secs(0.0), secs(39.0), secs(90.0)] {
        assert_eq!(waited(&c, first_seen, secs(100.0), window), secs(60.0));
        assert_eq!(
            waited(&c, first_seen, secs(100.0), Duration::ZERO),
            secs(60.0)
        );
    }
    assert_eq!(waited(&c, secs(0.0), secs(40.0), window), Duration::ZERO);
}

#[test]
fn a_use_from_the_future_counts_as_none() {
    // The stamp is from a clock that has since stepped back: the shot
    // waits as one never on program does, from its first sighting and with
    // the newcomer's credit, and not as one that left program this tick.
    let window = secs(60.0);
    let mut c = cand(CandidateKind::Subject, 1.0, 0);
    c.recently_used_at = Some(secs(40.0));
    let never = cand(CandidateKind::Subject, 1.0, 0);
    for (first_seen, now) in [(0.0, 30.0), (20.0, 30.0), (0.0, 39.9), (35.0, 30.0)] {
        let (first_seen, now) = (secs(first_seen), secs(now));
        assert_eq!(
            waited(&c, first_seen, now, window),
            waited(&never, first_seen, now, window)
        );
    }
    assert_eq!(waited(&c, secs(20.0), secs(30.0), window), secs(70.0));
    // From the tick the clock reaches the stamp it is a use like any other.
    assert_eq!(waited(&c, secs(20.0), secs(40.0), window), Duration::ZERO);
    assert_eq!(waited(&c, secs(20.0), secs(41.0), window), secs(1.0));
}

#[test]
fn a_newcomer_is_credited_with_one_window() {
    let window = secs(60.0);
    let c = cand(CandidateKind::Subject, 1.0, 0);
    // The tick it appears: one window. Then the window plus its time here.
    assert_eq!(waited(&c, secs(100.0), secs(100.0), window), secs(60.0));
    assert_eq!(waited(&c, secs(100.0), secs(130.0), window), secs(90.0));
    // So it goes ahead of a shot that left program inside the last window
    // and behind one that has waited longer.
    let left = |at: f64| {
        let mut c = cand(CandidateKind::Subject, 1.0, 0);
        c.recently_used_at = Some(secs(at));
        waited(&c, secs(0.0), secs(100.0), window)
    };
    let newcomer = waited(&c, secs(100.0), secs(100.0), window);
    assert!(left(41.0) < newcomer && newcomer < left(39.0));
    // No window, no credit; a first sighting from the future counts as now;
    // and the longest window does not overflow.
    assert_eq!(
        waited(&c, secs(100.0), secs(130.0), Duration::ZERO),
        secs(30.0)
    );
    assert_eq!(waited(&c, secs(100.0), secs(90.0), window), window);
    assert_eq!(
        waited(&c, secs(0.0), secs(5.0), Duration::MAX),
        Duration::MAX
    );
}

#[test]
fn a_claim_is_weight_times_seconds_waited() {
    assert_eq!(claim(1.0, secs(90.0)), 90.0);
    assert_eq!(claim(2.25, secs(40.0)), 90.0);
    assert_eq!(claim(0.0, secs(1e6)), 0.0);
    assert_eq!(claim(5.0, Duration::ZERO), 0.0);
    // Never negative, never not a number, whatever goes in.
    for weight in [f64::NAN, f64::INFINITY, -3.0, f64::MAX] {
        for waited in [Duration::ZERO, secs(1.0), Duration::MAX] {
            let claim = claim(weight, waited);
            assert!(claim.is_finite() && claim >= 0.0, "{weight} {waited:?}");
        }
    }
}

#[test]
fn a_lead_is_a_ratio_not_a_difference() {
    // Ten weighted seconds ahead: a lead after a minute, none after an hour.
    assert!(leads(70.0, 60.0, 0.1));
    assert!(!leads(3610.0, 3600.0, 0.1));
    // Exactly the margin is not yet a lead; nothing leads itself.
    assert!(!leads(66.0, 60.0, 0.1));
    assert!(leads(66.1, 60.0, 0.1));
    assert!(!leads(60.0, 60.0, 0.0));
    assert!(leads(60.1, 60.0, 0.0));
    // Any claim leads none; none leads none. A negative margin is none.
    assert!(leads(0.001, 0.0, 0.1));
    assert!(!leads(0.0, 0.0, 0.1));
    assert!(!leads(60.0, 60.0, -0.5));
    assert!(!leads(f64::NAN, 60.0, 0.1) && !leads(60.0, f64::NAN, 0.1));
}

#[test]
fn the_ledger_holds_the_first_sighting_of_what_is_listed() {
    let (a, b, c) = (ShotId("a".into()), ShotId("b".into()), ShotId("c".into()));
    let mut seen = Seen::default();
    // Not in the ledger: first seen now.
    assert_eq!(seen.first(&a, secs(7.0)), secs(7.0));
    seen.observe([&a, &b].into_iter(), secs(1.0));
    seen.observe([&a, &b, &c].into_iter(), secs(2.0));
    // Seen again: the first sighting stays.
    assert_eq!(seen.first(&a, secs(9.0)), secs(1.0));
    assert_eq!(seen.first(&c, secs(9.0)), secs(2.0));
    // Dropped from the list: forgotten, and a newcomer when it returns.
    seen.observe([&b, &c].into_iter(), secs(3.0));
    assert_eq!(seen.first(&a, secs(9.0)), secs(9.0));
    seen.observe([&a, &b, &c, &a].into_iter(), secs(4.0));
    assert_eq!(seen.first(&a, secs(9.0)), secs(4.0));
    assert_eq!(seen.first(&b, secs(9.0)), secs(1.0));
    // A clock that stepped back: every wait starts afresh.
    seen.restart(secs(0.5));
    for id in [&a, &b, &c] {
        assert_eq!(seen.first(id, secs(9.0)), secs(0.5));
    }
    // Nothing listed: nothing kept.
    seen.observe(std::iter::empty(), secs(5.0));
    assert_eq!(seen.first(&b, secs(9.0)), secs(9.0));
}

/// A candidate with any quality, priority and kind, never on program.
fn a_candidate() -> impl Strategy<Value = ShotCandidate> {
    let quality = prop_oneof![
        4 => 0.0f32..=1.0,
        1 => Just(f32::NAN),
        1 => -2.0f32..3.0,
    ];
    (quality, 0u8..=6, any::<bool>()).prop_map(|(quality, priority, wide)| {
        let kind = if wide {
            CandidateKind::Wide
        } else {
            CandidateKind::Subject
        };
        cand(kind, quality, priority)
    })
}

/// Weights the director's configuration would accept.
fn some_weights() -> impl Strategy<Value = ScoreWeights> {
    (0.0f32..=2.0, 1.0f32..=16.0, 0u64..=600).prop_map(|(wide_weight, priority_ratio, window)| {
        ScoreWeights {
            wide_weight,
            priority_ratio,
            variety_window: Duration::from_secs(window),
            ..ScoreWeights::default()
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn weights_and_claims_are_finite_and_never_negative(
        c in a_candidate(),
        w in some_weights(),
        used in proptest::option::of(0u64..100_000),
        seen in 0u64..100_000,
        now in 0u64..100_000,
    ) {
        let mut c = c;
        c.recently_used_at = used.map(Duration::from_millis);
        let weight = weight(&c, &w);
        prop_assert!(weight.is_finite() && weight >= 0.0);
        let waited = waited(
            &c,
            Duration::from_millis(seen),
            Duration::from_millis(now),
            w.variety_window,
        );
        let claim = claim(weight, waited);
        prop_assert!(claim.is_finite() && claim >= 0.0);
        if c.quality() == 0.0 {
            prop_assert_eq!(claim, 0.0);
        }
    }

    #[test]
    fn a_claim_never_falls_as_the_wait_the_quality_or_the_level_grows(
        c in a_candidate(),
        w in some_weights(),
        waited_ms in 0u64..10_000_000,
        longer_ms in 0u64..1_000_000,
        better in 0.0f32..=1.0,
        higher in 0u8..=3,
    ) {
        let waited = Duration::from_millis(waited_ms);
        let base = claim(weight(&c, &w), waited);
        let longer = claim(weight(&c, &w), waited + Duration::from_millis(longer_ms));
        prop_assert!(longer >= base);
        let mut shown_better = c.clone();
        shown_better.quality = c.quality().max(better);
        prop_assert!(claim(weight(&shown_better, &w), waited) >= base);
        let mut ranked_higher = c.clone();
        ranked_higher.priority = c.priority + higher;
        prop_assert!(claim(weight(&ranked_higher, &w), waited) >= base);
    }

    #[test]
    fn nothing_leads_itself_and_two_claims_never_lead_each_other(
        a in 0.0f64..1e7,
        b in 0.0f64..1e7,
        margin in 0.0f32..=1.0,
    ) {
        prop_assert!(!leads(a, a, margin));
        prop_assert!(!(leads(a, b, margin) && leads(b, a, margin)));
        if leads(a, b, margin) {
            prop_assert!(a > b);
        }
    }
}
