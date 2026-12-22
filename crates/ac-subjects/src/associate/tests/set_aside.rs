//! Set-aside subjects in admission: what the operator hid holds no slot
//! and counts for no prompt's share, yet still continues its entity, and a
//! batch first retires those beyond their own bound (the store's "Capacity").

use std::collections::HashSet;

use ac_core::SubjectId;

use super::{capped, low_floor, retired_for, scored};
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreEvent, SubjectStore};

/// `n` detections of `query` side by side at height `y`: centres 0.15
/// apart from x = 0.1, so the 0.1-wide boxes do not touch.
fn row(query: &str, n: usize, y: f64) -> Vec<Detection> {
    (0..n)
        .map(|i| det(query, person(0.1 + 0.15 * i as f64, y)))
        .collect()
}

/// Hides subjects `1..=n`.
fn hide_first(s: &mut SubjectStore, n: u32) {
    for id in 1..=n {
        s.set_hidden(SubjectId(id), true).unwrap();
    }
}

/// The field failure: the operator hides the audience heads that filled
/// the store on the empty stage, and the performer who then walks on must
/// be admitted, without anyone being retired for it.
#[test]
fn hiding_subjects_frees_their_slots_for_newcomers() {
    let mut s = capped(3);
    let heads = row("person", 3, 0.8);
    s.ingest_detections(t(0.0), &heads);
    assert_eq!(s.slots_used(), 3);
    hide_first(&mut s, 3);
    assert_eq!((s.slots_used(), s.len()), (0, 3));
    let mut pass = heads.clone();
    pass.push(det("person", person(0.8, 0.4)));
    let ev = s.ingest_detections(t(1.0), &pass);
    let performer = SubjectId(4);
    assert_eq!(created(&ev), vec![performer]);
    assert!(retired(&ev).is_empty(), "{ev:?}");
    assert_eq!((s.slots_used(), s.len()), (1, 4));
    // The heads keep being found, and keep continuing their hidden
    // subjects: none comes back as a new visible one.
    for i in 2..=20 {
        let ev = s.ingest_detections(t(f64::from(i)), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        assert!(s.tick(t(f64::from(i))).is_empty());
    }
    let visible: Vec<SubjectId> = s.visible().map(|r| r.id()).collect();
    assert_eq!(visible, vec![performer]);
    for id in 1..=3 {
        let rec = s.record(SubjectId(id)).unwrap();
        assert!(rec.hidden && rec.is_tracking());
        assert_eq!(rec.last_detected, t(20.0));
    }
}

#[test]
fn a_store_holds_a_full_set_of_slots_beside_a_full_set_aside() {
    let mut s = capped(3);
    s.ingest_detections(t(0.0), &row("person", 3, 0.8));
    hide_first(&mut s, 3);
    let mut pass = row("person", 3, 0.8);
    pass.extend(row("person", 4, 0.3));
    let ev = s.ingest_detections(t(1.0), &pass);
    // Three free slots for four candidates of equal score: the fourth
    // beats no one and is dropped.
    assert_eq!(created(&ev).len(), 3);
    assert!(retired(&ev).is_empty());
    assert_eq!((s.slots_used(), s.len()), (3, 6));
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.len(), 2 * s.config().max_subjects);
}

#[test]
fn a_hidden_subject_that_is_pinned_or_on_air_keeps_its_slot() {
    let mut s = capped(2);
    s.ingest_detections(t(0.0), &row("person", 2, 0.5));
    let (a, b) = (SubjectId(1), SubjectId(2));
    hide_first(&mut s, 2);
    s.set_pinned(a, true).unwrap();
    s.set_protected(&HashSet::from([b]));
    assert_eq!(s.slots_used(), 2);
    let mut pass = row("person", 2, 0.5);
    pass.push(det("person", person(0.8, 0.5)));
    let ev = s.ingest_detections(t(0.5), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // Off air, the hidden subject is set aside and its slot is free.
    s.set_protected(&HashSet::new());
    assert_eq!(s.slots_used(), 1);
    let ev = s.ingest_detections(t(1.0), &pass);
    assert_eq!(created(&ev), vec![SubjectId(3)]);
    assert!(retired(&ev).is_empty());
}

#[test]
fn showing_a_subject_at_capacity_retires_no_one_and_blocks_admission() {
    let mut s = capped(2);
    s.ingest_detections(t(0.0), &row("person", 2, 0.5));
    let a = SubjectId(1);
    s.set_hidden(a, true).unwrap();
    let three = row("person", 3, 0.5);
    let ev = s.ingest_detections(t(0.5), &three);
    assert_eq!(created(&ev), vec![SubjectId(3)]);
    // The operator shows the hidden one again: three subjects in two slots.
    s.set_hidden(a, false).unwrap();
    assert_eq!(s.slots_used(), 3);
    assert!(s.tick(t(0.6)).is_empty());
    let four = row("person", 4, 0.5);
    for i in 1..=5 {
        let time = 0.5 + 0.5 * f64::from(i);
        let ev = s.ingest_detections(t(time), &four);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        assert!(s.tick(t(time)).is_empty());
    }
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2), SubjectId(3)]);
}

#[test]
fn a_prompts_share_counts_slots_not_what_the_operator_hid() {
    let mut s = low_floor(3);
    s.ingest_detections(t(0.0), &row("person", 3, 0.8));
    hide_first(&mut s, 3);
    // Free slots go round-robin by slots held: "person" holds none, however
    // many of its subjects are hidden, so it is not sent to the back.
    let mut pass = row("person", 3, 0.8);
    pass.extend(row("guitar", 2, 0.3));
    pass.push(det("person", person(0.55, 0.3)));
    pass.push(det("person", person(0.7, 0.3)));
    let ev = s.ingest_detections(t(1.0), &pass);
    let queries: Vec<String> = created(&ev)
        .into_iter()
        .map(|id| s.get(id).unwrap().query.0.clone())
        .collect();
    assert_eq!(queries, ["guitar", "person", "guitar"]);
    // And at capacity "person" holds one slot against two: a second
    // person is no one's fair share, and beats no one of its own query.
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
}

#[test]
fn a_prompt_whose_subjects_are_all_hidden_still_gets_its_fair_share() {
    let mut s = low_floor(3);
    s.ingest_detections(t(0.0), &row("person", 3, 0.8));
    hide_first(&mut s, 3);
    let guitars = [
        scored("guitar", person(0.1, 0.3), 0.7),
        scored("guitar", person(0.3, 0.3), 0.6),
        scored("guitar", person(0.5, 0.3), 0.65),
    ];
    let ev = s.ingest_detections(t(1.0), &guitars);
    assert_eq!(created(&ev).len(), 3);
    assert_eq!(s.slots_used(), 3);
    // "person" holds no slot and "guitar" all three: the performer takes
    // the weakest guitar's place although a guitar outscores any person,
    // with the third look that finds them.
    let mut pass = guitars.to_vec();
    pass.push(scored("person", person(0.8, 0.5), 0.3));
    for now in [2.0, 3.0] {
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = s.ingest_detections(t(4.0), &pass);
    // Admitted best first: the 0.6 guitar is the third, subject 6.
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(6)]
    );
    let performer = created(&ev);
    assert_eq!(performer.len(), 1);
    assert_eq!(s.get(performer[0]).unwrap().query, q("person"));
}

#[test]
fn a_batch_first_retires_hidden_subjects_beyond_their_bound() {
    let mut s = capped(2);
    let pair = row("person", 2, 0.8);
    s.ingest_detections(t(0.0), &pair);
    hide_first(&mut s, 2);
    let mut three = pair.clone();
    three.push(det("person", person(0.8, 0.4)));
    let ev = s.ingest_detections(t(0.5), &three);
    assert_eq!(created(&ev), vec![SubjectId(3)]);
    // A third subject is hidden, and no tick comes before the next batch.
    s.set_hidden(SubjectId(3), true).unwrap();
    let ev = s.ingest_detections(t(1.0), &three);
    let oldest = SubjectId(1);
    assert_eq!(
        ev[..2],
        [
            StoreEvent::NeedsTrackerStop { id: oldest },
            StoreEvent::Retired {
                id: oldest,
                reason: RetireReason::HiddenOverflow
            },
        ]
    );
    // Its entity is still in the picture, so it comes back, visible: the
    // price of the bound.
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert!(!s.record(SubjectId(4)).unwrap().hidden);
    assert_eq!(s.records().filter(|r| r.is_set_aside()).count(), 2);
}
