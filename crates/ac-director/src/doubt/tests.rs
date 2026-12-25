//! Unit tests for the ledger of doubts.

use std::time::Duration;

use ac_core::{Rect, ShotId, SourceId};
use proptest::prelude::*;

use super::*;
use crate::candidate::CandidateKind;

/// The floor of every test here: the director's default.
const FLOOR: f32 = 0.3;

/// The grace of every test here: the director's default.
const GRACE: Duration = Duration::from_millis(500);

/// Milliseconds as a duration.
fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A subject shot called `name` of this `quality`.
fn shot(name: &str, quality: f32) -> ShotCandidate {
    ShotCandidate {
        id: ShotId(name.into()),
        source: SourceId("cam".into()),
        kind: CandidateKind::Subject,
        crop: Rect::new(0.3, 0.2, 0.4, 0.4),
        quality,
        settled: 0.4,
        available: true,
        recently_used_at: Some(ms(1234)),
        priority: 2,
    }
}

/// Observes one shot at `at` and answers what is held of it.
fn step(d: &mut Doubts, c: &ShotCandidate, at: u64) -> Option<(f32, Duration)> {
    d.observe([c].into_iter(), FLOOR, ms(at));
    d.held(c, FLOOR, ms(at), GRACE)
        .map(|(as_it_was, remaining)| (as_it_was.quality, remaining))
}

#[test]
fn a_shot_that_is_good_is_not_held() {
    let mut d = Doubts::default();
    assert_eq!(step(&mut d, &shot("a", 1.0), 0), None);
    assert_eq!(step(&mut d, &shot("a", 0.3), 100), None, "at the floor");
}

#[test]
fn a_drop_is_held_at_the_quality_before_it_until_it_has_lasted_the_grace() {
    let mut d = Doubts::default();
    assert_eq!(step(&mut d, &shot("a", 0.8), 0), None);
    // The drop is timed from the tick that first saw it: the whole grace
    // remains on that tick, and nothing once the grace has run.
    assert_eq!(step(&mut d, &shot("a", 0.0), 100), Some((0.8, ms(500))));
    assert_eq!(step(&mut d, &shot("a", 0.1), 300), Some((0.8, ms(300))));
    assert_eq!(step(&mut d, &shot("a", 0.29), 599), Some((0.8, ms(1))));
    assert_eq!(
        step(&mut d, &shot("a", 0.0), 600),
        None,
        "the grace is over"
    );
    assert_eq!(step(&mut d, &shot("a", 0.0), 5000), None, "and stays over");
    // Good again, it is believed as it is, and the next drop has a grace
    // of its own at the quality it then had.
    assert_eq!(step(&mut d, &shot("a", 0.6), 5100), None);
    assert_eq!(step(&mut d, &shot("a", 0.0), 5200), Some((0.6, ms(500))));
}

#[test]
fn what_is_held_differs_in_quality_alone() {
    let mut d = Doubts::default();
    let good = shot("a", 0.9);
    d.observe([&good].into_iter(), FLOOR, ms(0));
    let low = shot("a", 0.0);
    d.observe([&low].into_iter(), FLOOR, ms(100));
    let (as_it_was, _) = d.held(&low, FLOOR, ms(100), GRACE).unwrap();
    assert_eq!(as_it_was, good);
}

#[test]
fn one_good_tick_ends_a_doubt_and_the_next_is_timed_afresh() {
    let mut d = Doubts::default();
    step(&mut d, &shot("a", 1.0), 0);
    // In doubt on every other tick for ten seconds: each doubt is a new
    // one with the whole grace ahead of it.
    for k in 1..100 {
        let at = k * 100;
        if k % 2 == 1 {
            assert_eq!(step(&mut d, &shot("a", 0.0), at), Some((1.0, ms(500))));
        } else {
            assert_eq!(step(&mut d, &shot("a", 1.0), at), None);
        }
    }
}

#[test]
fn a_shot_that_was_never_good_has_no_grace() {
    let mut d = Doubts::default();
    for at in [0, 100, 200] {
        assert_eq!(step(&mut d, &shot("a", 0.0), at), None);
    }
    // Nor has one that the ledger was never shown.
    assert!(d.held(&shot("b", 0.0), FLOOR, ms(200), GRACE).is_none());
}

#[test]
fn a_shot_that_leaves_the_list_starts_afresh() {
    let mut d = Doubts::default();
    step(&mut d, &shot("a", 1.0), 0);
    // Not listed on one tick: forgotten, so a drop on its return has
    // nothing before it to go by.
    d.observe(std::iter::empty(), FLOOR, ms(100));
    assert_eq!(step(&mut d, &shot("a", 0.0), 200), None);
    // And a drop that began before the gap is not carried over it.
    step(&mut d, &shot("a", 1.0), 300);
    assert!(step(&mut d, &shot("a", 0.0), 400).is_some());
    d.observe(std::iter::empty(), FLOOR, ms(500));
    assert_eq!(step(&mut d, &shot("a", 0.0), 600), None);
}

#[test]
fn every_shot_has_a_doubt_of_its_own() {
    let mut d = Doubts::default();
    let at = |a: f32, b: f32, t: u64, d: &mut Doubts| {
        let (a, b) = (shot("a", a), shot("b", b));
        d.observe([&a, &b].into_iter(), FLOOR, ms(t));
        let held = |c: &ShotCandidate| d.held(c, FLOOR, ms(t), GRACE).map(|(c, r)| (c.quality, r));
        (held(&a), held(&b))
    };
    assert_eq!(at(1.0, 0.5, 0, &mut d), (None, None));
    assert_eq!(at(0.0, 0.5, 100, &mut d), (Some((1.0, ms(500))), None));
    assert_eq!(
        at(0.0, 0.0, 300, &mut d),
        (Some((1.0, ms(300))), Some((0.5, ms(500))))
    );
    assert_eq!(at(0.0, 0.0, 600, &mut d), (None, Some((0.5, ms(200)))));
    assert_eq!(at(1.0, 0.0, 800, &mut d), (None, None));
}

#[test]
fn a_clock_that_steps_back_times_running_doubts_afresh() {
    let mut d = Doubts::default();
    step(&mut d, &shot("a", 1.0), 10_000);
    assert_eq!(step(&mut d, &shot("a", 0.0), 10_100), Some((1.0, ms(500))));
    assert_eq!(step(&mut d, &shot("a", 0.0), 10_400), Some((1.0, ms(200))));
    // The clock steps back to 2 s: the doubt is timed from there, with
    // the quality the shot had before it. (Timed from 10.1 s it would
    // last for the eight seconds the clock needs to come back.)
    d.restart();
    assert_eq!(step(&mut d, &shot("a", 0.0), 2000), Some((1.0, ms(500))));
    assert_eq!(step(&mut d, &shot("a", 0.0), 2400), Some((1.0, ms(100))));
    assert_eq!(step(&mut d, &shot("a", 0.0), 2500), None);
    // A doubt that was over stays over: there is nothing to time.
    d.restart();
    assert_eq!(step(&mut d, &shot("a", 0.0), 100), Some((1.0, ms(500))));
}

#[test]
fn without_a_restart_a_time_before_the_drop_counts_as_its_first_tick() {
    // `held` must not panic or run the grace backwards when asked about a
    // time before the drop it has timed.
    let mut d = Doubts::default();
    step(&mut d, &shot("a", 1.0), 1000);
    step(&mut d, &shot("a", 0.0), 1100);
    let held = d.held(&shot("a", 0.0), FLOOR, ms(500), GRACE);
    assert_eq!(held.map(|(_, r)| r), Some(ms(500)));
}

#[test]
fn odd_qualities_and_settings_are_harmless() {
    let mut d = Doubts::default();
    // NaN counts as quality 0: under the floor.
    step(&mut d, &shot("a", 0.7), 0);
    assert_eq!(
        step(&mut d, &shot("a", f32::NAN), 100),
        Some((0.7, ms(500)))
    );
    // Out-of-range qualities are held as the clamped value they count as.
    step(&mut d, &shot("b", 7.0), 0);
    d.observe([&shot("b", -3.0)].into_iter(), FLOOR, ms(100));
    let (as_it_was, _) = d.held(&shot("b", -3.0), FLOOR, ms(100), GRACE).unwrap();
    assert_eq!(as_it_was.quality, 1.0);
    // No grace at all: nothing is ever held.
    let mut none = Doubts::default();
    none.observe([&shot("a", 1.0)].into_iter(), FLOOR, ms(0));
    none.observe([&shot("a", 0.0)].into_iter(), FLOOR, ms(100));
    assert!(
        none.held(&shot("a", 0.0), FLOOR, ms(100), Duration::ZERO)
            .is_none()
    );
    // A floor of 0: nothing is ever under it.
    let mut open = Doubts::default();
    open.observe([&shot("a", 1.0)].into_iter(), 0.0, ms(0));
    open.observe([&shot("a", 0.0)].into_iter(), 0.0, ms(100));
    assert!(open.held(&shot("a", 0.0), 0.0, ms(100), GRACE).is_none());
    // Two entries with one id: the later counts.
    let mut twice = Doubts::default();
    twice.observe([&shot("a", 0.9), &shot("a", 0.5)].into_iter(), FLOOR, ms(0));
    twice.observe([&shot("a", 0.0)].into_iter(), FLOOR, ms(100));
    let (as_it_was, _) = twice.held(&shot("a", 0.0), FLOOR, ms(100), GRACE).unwrap();
    assert_eq!(as_it_was.quality, 0.5);
}

proptest! {
    /// Against a model that replays the whole history of one shot: what is
    /// held on every tick is the quality of the last good tick, for as
    /// long as the present run of low ticks is shorter than the grace.
    #[test]
    fn held_is_the_last_good_quality_while_the_drop_is_young(
        history in proptest::collection::vec((0u8..4, 0u8..3), 1..200),
        grace_ticks in 0u64..8,
    ) {
        let grace = ms(grace_ticks * 100);
        let mut d = Doubts::default();
        // The model: the last good quality and the tick the run of low
        // ticks began, both forgotten when the shot is not listed.
        let (mut last_good, mut low_since): (Option<f32>, Option<u64>) = (None, None);
        for (k, (level, listing)) in history.into_iter().enumerate() {
            let k = k as u64;
            let quality = [0.0, 0.2, 0.3, 0.9][usize::from(level)];
            let c = shot("a", quality);
            if listing == 0 {
                // Not listed on this tick.
                d.observe(std::iter::empty(), FLOOR, ms(k * 100));
                (last_good, low_since) = (None, None);
                prop_assert!(d.held(&c, FLOOR, ms(k * 100), grace).is_none());
                continue;
            }
            d.observe([&c].into_iter(), FLOOR, ms(k * 100));
            let held = d.held(&c, FLOOR, ms(k * 100), grace);
            if quality >= FLOOR {
                (last_good, low_since) = (Some(quality), None);
                prop_assert!(held.is_none());
                continue;
            }
            let Some(good) = last_good else {
                prop_assert!(held.is_none(), "never good, tick {}", k);
                continue;
            };
            let since = *low_since.get_or_insert(k);
            let lasted = (k - since) * 100;
            if lasted < grace_ticks * 100 {
                let (as_it_was, remaining) = held.expect("held");
                prop_assert_eq!(as_it_was.quality, good);
                prop_assert!(as_it_was.quality >= FLOOR);
                prop_assert_eq!(remaining, grace - ms(lasted));
                prop_assert_eq!(ShotCandidate { quality, ..as_it_was }, c);
            } else {
                prop_assert!(held.is_none(), "tick {}: lasted {}", k, lasted);
            }
        }
    }
}
