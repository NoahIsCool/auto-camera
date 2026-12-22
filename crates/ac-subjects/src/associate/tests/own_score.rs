//! Displacement on score when a subject answers two prompts: a candidate
//! is held against the score the subject's own primary query gave it,
//! never against an alias's, which is on another scale.

use ac_core::{Rect, SubjectId};

use super::{low_floor, retired_for, scored};
use crate::testkit::*;
use crate::{RetireReason, SubjectStore};

/// Where the subject two prompts find stands.
fn here() -> Rect {
    person(0.2, 0.5)
}

/// Where a newcomer turns up, clear of everyone.
fn there() -> Rect {
    person(0.8, 0.5)
}

/// A full store of one slot: its subject was admitted for `primary` at
/// `score`, and the pass after it `alias` found it too, at `alias_score`.
fn found_by_two(primary: &str, score: f32, alias: &str, alias_score: f32) -> SubjectStore {
    let mut s = low_floor(1);
    s.ingest_detections(t(0.0), &[scored(primary, here(), score)]);
    let both = [
        scored(primary, here(), score),
        scored(alias, here(), alias_score),
    ];
    s.ingest_detections(t(1.0), &both);
    let rec = s.record(SubjectId(1)).expect("the subject is live");
    assert_eq!(rec.subject.query, q(primary));
    assert!(rec.aliases.contains(&q(alias)), "{rec:?}");
    // Found by both prompts in one pass, it is scored by its own.
    assert_eq!(rec.subject.confidence, f64::from(score));
    assert_eq!(rec.primary_score(), Some(f64::from(score)));
    s
}

#[test]
fn a_subject_last_found_by_a_lower_scoring_alias_keeps_its_own_score() {
    // "guitarist" scores the guitarist 0.70; "person" scores them 0.20.
    let mut s = found_by_two("guitarist", 0.70, "person", 0.20);
    // Passes on which only "person" finds them, while "guitarist" finds a
    // second guitarist who scores less than the first ever did. One look
    // takes no slot whatever it scores; the second is the one that tells.
    let pass = [
        scored("person", here(), 0.20),
        scored("guitarist", there(), 0.40),
    ];
    for now in [2.0, 3.0] {
        let ev = s.ingest_detections(t(now), &pass);
        let rec = s.record(SubjectId(1)).expect("the first guitarist stays");
        assert_eq!(
            rec.subject.confidence,
            f64::from(0.20_f32),
            "the newest score is the alias's"
        );
        assert_eq!(rec.primary_score(), Some(f64::from(0.70_f32)));
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    // A guitarist who beats that own score by the margin does take the
    // slot, whatever "person" said last.
    let pass = [
        scored("person", here(), 0.20),
        scored("guitarist", there(), 0.80),
    ];
    let ev = s.ingest_detections(t(4.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(created(&ev), vec![SubjectId(2)]);
}

#[test]
fn a_subject_last_found_by_a_higher_scoring_alias_is_no_stronger_for_it() {
    // The prompts the other way round: admitted as a "person" at 0.20,
    // which "guitarist" scores 0.70.
    let mut s = found_by_two("person", 0.20, "guitarist", 0.70);
    // Only "guitarist" finds them from here on, and "person" finds someone
    // who clearly beats 0.20 and is nowhere near 0.70: theirs with the
    // second look.
    let pass = [
        scored("guitarist", here(), 0.70),
        scored("person", there(), 0.31),
    ];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(3.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)],
        "0.31 beats the 0.20 that \"person\" gave it: {ev:?}"
    );
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(SubjectId(2)).unwrap().query, q("person"));
}

#[test]
fn the_weakest_for_its_own_query_goes_first_whatever_an_alias_scored_it() {
    let mut s = low_floor(2);
    // Admitted best first: the 0.25 is subject 1, the 0.20 subject 2.
    let (strong, weak) = (person(0.5, 0.5), here());
    let people = [scored("person", weak, 0.20), scored("person", strong, 0.25)];
    s.ingest_detections(t(0.0), &people);
    assert!((cx(&s, SubjectId(2)) - 0.2).abs() < 1e-9);
    let mut both = people.to_vec();
    both.push(scored("guitarist", weak, 0.70));
    s.ingest_detections(t(1.0), &both);
    // "person" misses the weak one from here on, "guitarist" finds it,
    // and a newcomer beats both of them as a "person".
    let pass = [
        scored("person", strong, 0.25),
        scored("guitarist", weak, 0.70),
        scored("person", there(), 0.40),
    ];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(3.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(2)],
        "the 0.20 goes, not the 0.25: {ev:?}"
    );
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(3)]);
}

#[test]
fn a_promoted_subject_is_not_displaced_on_score_until_its_new_query_scores_it() {
    let mut s = found_by_two("person", 0.20, "guitarist", 0.70);
    // The operator removes "person": the subject is a "guitarist" now, and
    // the 0.20 it held says nothing on that prompt's scale.
    s.remove_query(&q("person"));
    let rec = s.record(SubjectId(1)).expect("promoted, not retired");
    assert_eq!(rec.subject.query, q("guitarist"));
    assert_eq!(rec.primary_score(), None);
    // Passes that miss it and find another guitarist: with nothing to
    // compare, nobody is displaced, on the second look no more than on
    // the first.
    for now in [2.0, 2.5] {
        let ev = s.ingest_detections(t(now), &[scored("guitarist", there(), 0.50)]);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    // Once its own query has scored it, that score decides: 0.50 does not
    // beat 0.70, and 0.80 does.
    let pass = [
        scored("guitarist", here(), 0.70),
        scored("guitarist", there(), 0.50),
    ];
    let ev = s.ingest_detections(t(3.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(
        s.record(SubjectId(1)).unwrap().primary_score(),
        Some(f64::from(0.70_f32))
    );
    let pass = [
        scored("guitarist", here(), 0.70),
        scored("guitarist", there(), 0.80),
    ];
    let ev = s.ingest_detections(t(4.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
}
