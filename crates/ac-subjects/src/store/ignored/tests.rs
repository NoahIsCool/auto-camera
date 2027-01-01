//! Tests of what the store gives up when areas are marked to ignore.

use std::collections::HashSet;

use ac_core::{IgnoredAreas, Rect, SubjectId};

use crate::testkit::*;
use crate::{RetireReason, StoreEvent, SubjectStore};

/// The lower three tenths of the picture: an audience.
fn audience() -> IgnoredAreas {
    IgnoredAreas::new(vec![Rect::new(0.0, 0.7, 1.0, 0.3)]).expect("valid areas")
}

/// A store with a tracking subject at each of `centres` (boxes 0.1 wide
/// and 0.3 high), found at t = 0, and their ids in that order.
fn with(centres: &[(f64, f64)]) -> (SubjectStore, Vec<SubjectId>) {
    let mut s = store();
    let dets: Vec<_> = centres
        .iter()
        .map(|&(x, y)| det("person", person(x, y)))
        .collect();
    let ids = created(&s.ingest_detections(t(0.0), &dets));
    assert_eq!(ids.len(), centres.len(), "one subject a box");
    (s, ids)
}

/// The event that retires `id` for lying in an ignored area.
fn gone(id: SubjectId) -> StoreEvent {
    StoreEvent::Retired {
        id,
        reason: RetireReason::Ignored,
    }
}

#[test]
fn marking_an_area_retires_what_is_in_it_and_leaves_the_stage() {
    let (mut s, id) = with(&[(0.2, 0.85), (0.6, 0.4)]);
    let events = s.ignore(&audience());
    assert_eq!(
        events,
        vec![StoreEvent::NeedsTrackerStop { id: id[0] }, gone(id[0])]
    );
    assert_eq!(ids(&s), vec![id[1]]);
    assert!(s.record(id[1]).expect("on the stage").is_tracking());
    // Said again, the same areas find nothing more.
    assert_eq!(s.ignore(&audience()), vec![]);
    assert_eq!(s.len(), 1);
}

#[test]
fn a_box_must_lie_in_the_area_by_four_fifths() {
    // Two thirds of the first in the area, five sixths of the second.
    let (mut s, id) = with(&[(0.2, 0.75), (0.6, 0.8)]);
    assert_eq!(retired(&s.ignore(&audience())), vec![id[1]]);
    assert_eq!(ids(&s), vec![id[0]]);
}

#[test]
fn a_subject_is_asked_by_its_own_box_and_by_the_box_the_detector_gave_it() {
    let (mut s, id) = with(&[(0.2, 0.4), (0.6, 0.85), (0.8, 0.4)]);
    // The first was found on the stage and its tracker has carried it
    // into the audience; the second was found in the audience and has
    // been carried out of it; the third stays on the stage.
    s.ingest_tracks(
        t(0.5),
        &[
            track(id[0], person(0.2, 0.85)),
            track(id[1], person(0.6, 0.4)),
        ],
    );
    let marked = audience();
    let rec = |i: usize| s.record(id[i]).expect("live").clone();
    assert!(marked.ignores(&rec(0).subject.bbox) && !marked.ignores(&rec(0).anchor()));
    assert!(!marked.ignores(&rec(1).subject.bbox) && marked.ignores(&rec(1).anchor()));
    assert!(!marked.ignores(&rec(2).subject.bbox) && !marked.ignores(&rec(2).anchor()));
    assert_eq!(retired(&s.ignore(&marked)), vec![id[0], id[1]]);
    assert_eq!(ids(&s), vec![id[2]]);
}

#[test]
fn the_anchor_is_the_newest_detection_s_box_or_the_operator_s_since() {
    let (mut s, id) = with(&[(0.2, 0.85), (0.6, 0.85)]);
    for i in [0, 1] {
        let rec = s.record(id[i]).expect("live");
        assert_eq!(rec.anchor(), rec.subject.bbox, "as admitted");
    }
    // The first is followed up onto the stage and found there by the
    // next look; the operator places the second on the stage.
    s.ingest_tracks(t(0.5), &[track(id[0], person(0.2, 0.4))]);
    assert_eq!(
        s.record(id[0]).expect("live").anchor(),
        person(0.2, 0.85),
        "a tracker moves the box, not the anchor"
    );
    let events = s.ingest_detections(t(1.0), &[det("person", person(0.2, 0.4))]);
    assert!(created(&events).is_empty(), "the same subject: {events:?}");
    assert_eq!(s.record(id[0]).expect("live").anchor(), person(0.2, 0.4));
    s.reacquire(id[1], person(0.6, 0.4), t(1.0))
        .expect("live subject");
    assert_eq!(s.record(id[1]).expect("live").anchor(), person(0.6, 0.4));
    // Neither lies in the audience any more, by either box.
    assert_eq!(s.ignore(&audience()), vec![]);
    assert_eq!(ids(&s), id);
}

#[test]
fn what_is_on_air_and_what_is_pinned_stays() {
    let (mut s, id) = with(&[(0.1, 0.85), (0.3, 0.85), (0.5, 0.85), (0.7, 0.85)]);
    s.set_protected(&HashSet::from([id[0]]));
    s.set_pinned(id[1], true).expect("live subject");
    s.set_hidden(id[2], true).expect("live subject");
    let events = s.ignore(&audience());
    // The hidden one goes with the plain one: nothing is admitted there
    // that hiding would keep out.
    assert_eq!(retired(&events), vec![id[2], id[3]]);
    assert!(events.iter().all(
        |e| !matches!(e, StoreEvent::Retired { reason, .. } if *reason != RetireReason::Ignored)
    ));
    assert_eq!(ids(&s), vec![id[0], id[1]]);
    for kept in [id[0], id[1]] {
        assert!(s.record(kept).expect("kept").is_tracking());
    }
    // Off air again, the first is like any other subject there: the next
    // marking takes it. The pin holds.
    s.set_protected(&HashSet::new());
    assert_eq!(retired(&s.ignore(&audience())), vec![id[0]]);
    assert_eq!(ids(&s), vec![id[1]]);
    s.set_pinned(id[1], false).expect("live subject");
    assert_eq!(retired(&s.ignore(&audience())), vec![id[1]]);
    assert!(s.is_empty());
}

#[test]
fn a_lost_subject_goes_too_and_has_no_tracker_to_stop() {
    let (mut s, id) = with(&[(0.2, 0.85)]);
    // No report for a second and a half: lost, its tracker stopped.
    let lost = s.tick(t(1.5));
    assert!(lost.contains(&StoreEvent::Lost { id: id[0] }), "{lost:?}");
    assert!(!s.record(id[0]).expect("lost").is_tracking());
    assert_eq!(s.ignore(&audience()), vec![gone(id[0])]);
    assert!(s.is_empty());
}

#[test]
fn the_subjects_go_in_the_order_of_their_numbers() {
    let (mut s, id) = with(&[(0.7, 0.85), (0.1, 0.85), (0.5, 0.85), (0.3, 0.85)]);
    let events = s.ignore(&audience());
    let mut sorted = id.clone();
    sorted.sort();
    assert_eq!(retired(&events), sorted);
    // Each is told to stop its tracker just before it goes.
    let expected: Vec<StoreEvent> = sorted
        .iter()
        .flat_map(|&id| [StoreEvent::NeedsTrackerStop { id }, gone(id)])
        .collect();
    assert_eq!(events, expected);
}

#[test]
fn no_areas_retire_nothing() {
    let (mut s, id) = with(&[(0.2, 0.85), (0.6, 0.4)]);
    assert_eq!(s.ignore(&IgnoredAreas::default()), vec![]);
    assert_eq!(ids(&s), id);
    // And an area where nobody is.
    let corner = IgnoredAreas::new(vec![Rect::new(0.8, 0.0, 0.2, 0.2)]).expect("valid areas");
    assert_eq!(s.ignore(&corner), vec![]);
    assert_eq!(ids(&s), id);
}

#[test]
fn the_store_itself_keeps_no_areas() {
    // The areas are kept by whoever hands the store its boxes: a box in
    // them that reaches the store all the same is a detection like any
    // other, and makes a subject with a number of its own.
    let (mut s, id) = with(&[(0.2, 0.85)]);
    assert_eq!(retired(&s.ignore(&audience())), id);
    let again = created(&s.ingest_detections(t(1.0), &[det("person", person(0.2, 0.85))]));
    assert_eq!(again.len(), 1);
    assert!(again[0] > id[0], "a number is never used twice");
}
