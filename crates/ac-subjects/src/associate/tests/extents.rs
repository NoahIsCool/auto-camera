//! Extents in aliasing: a box that coincides with a subject's but covers
//! another kind of thing (a drum kit and its drummer) is another entity.
//! It is never an alias, a twin or a duplicate of that subject.

use std::collections::HashSet;

use ac_core::{Extent, Rect, SubjectId, TrackState};

use crate::testkit::*;
use crate::{StoreEvent, SubjectStore};

/// Where the drummer sits; the kit's box is this one, 5% wider (IoU 0.95,
/// well above `alias_iou`).
fn seat() -> Rect {
    Rect::new(0.40, 0.40, 0.20, 0.40)
}

/// The drum kit's box around [`seat`].
fn kit() -> Rect {
    Rect::new(0.40, 0.40, 0.21, 0.40)
}

/// A store with the drummer (id 1, a whole person found by "drummer") and
/// the kit (id 2, an object found by "kit"), each tracked up to `until`.
fn drummer_and_kit(until: f64) -> SubjectStore {
    let mut s = store();
    let pass = [person_det("drummer", seat()), det("kit", kit())];
    let ev = s.ingest_detections(t(0.0), &pass);
    assert_eq!(created(&ev), vec![SubjectId(1), SubjectId(2)]);
    let both = [track(SubjectId(1), seat()), track(SubjectId(2), kit())];
    s.ingest_tracks(t(until), &both);
    s
}

/// True when any subject's queries changed in `events`.
fn any_alias(events: &[StoreEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, StoreEvent::QueriesChanged { .. }))
}

#[test]
fn an_object_on_a_person_gets_its_own_subject() {
    assert!(seat().iou(&kit()) > 0.9);
    let mut s = store();
    s.ingest_detections(t(0.0), &[person_det("drummer", seat())]);
    let drummer = SubjectId(1);
    // A later pass also finds the kit around the drummer.
    let pass = [person_det("drummer", seat()), det("kit", kit())];
    let ev = s.ingest_detections(t(1.0), &pass);
    assert!(!any_alias(&ev), "{ev:?}");
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    let found = s.get(SubjectId(2)).unwrap();
    assert_eq!(
        (found.query.clone(), found.extent),
        (q("kit"), Extent::Object)
    );
    assert_eq!(found.bbox, kit());
    let rec = s.record(drummer).unwrap();
    assert!(rec.aliases.is_empty());
    assert_eq!(
        (rec.subject.extent, rec.subject.bbox),
        (Extent::Person, seat())
    );
}

#[test]
fn a_person_on_an_object_gets_their_own_subject() {
    // The other way round: the kit is on stage first, the drummer sits
    // down in it.
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("kit", kit())]);
    let pass = [det("kit", kit()), person_det("drummer", seat())];
    let ev = s.ingest_detections(t(1.0), &pass);
    assert!(!any_alias(&ev), "{ev:?}");
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    let found = s.get(SubjectId(2)).unwrap();
    assert_eq!(
        (found.query.clone(), found.extent),
        (q("drummer"), Extent::Person)
    );
    let rec = s.record(SubjectId(1)).unwrap();
    assert!(rec.aliases.is_empty());
    assert_eq!(
        (rec.subject.extent, rec.subject.bbox),
        (Extent::Object, kit())
    );
}

#[test]
fn found_together_in_one_pass_they_are_two_subjects() {
    // Admission checks each candidate against the subjects admitted just
    // before it in the same batch.
    let s = drummer_and_kit(0.1);
    assert_eq!(s.len(), 2);
    assert!(s.records().all(|r| r.aliases.is_empty()));
    // Identical boxes are no different.
    let mut s = store();
    let pass = [det("kit", seat()), person_det("drummer", seat())];
    let ev = s.ingest_detections(t(0.0), &pass);
    assert_eq!(created(&ev).len(), 2);
    assert!(!any_alias(&ev));
}

#[test]
fn a_pass_that_misses_the_person_does_not_move_them_onto_the_object() {
    // Only the kit is found, by a prompt no subject answers yet. When
    // overlap alone decided, this detection became an alias of the drummer
    // and was applied to them: their box and extent turned into the kit's.
    let mut s = store();
    s.ingest_detections(t(0.0), &[person_det("drummer", seat())]);
    let drummer = SubjectId(1);
    s.ingest_tracks(t(0.9), &[track(drummer, seat())]);
    let ev = s.ingest_detections(t(1.0), &[det("kit", kit())]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert!(!any_alias(&ev), "{ev:?}");
    assert!(!ev.contains(&StoreEvent::Updated { id: drummer }), "{ev:?}");
    let rec = s.record(drummer).unwrap();
    assert_eq!(
        (rec.subject.extent, rec.subject.bbox),
        (Extent::Person, seat())
    );
    assert_eq!(rec.last_detected, t(0.0), "the kit is no sighting of them");
    assert!(!rec.answers(&q("kit")));
}

#[test]
fn boxes_of_one_extent_still_alias() {
    // Two person prompts on one person, and two object prompts on one
    // object, are one subject each, as before.
    for boxed in [person_det, det] {
        let mut s = store();
        s.ingest_detections(t(0.0), &[boxed("first", seat())]);
        let ev = s.ingest_detections(t(1.0), &[boxed("second", kit())]);
        assert!(created(&ev).is_empty(), "{ev:?}");
        assert!(ev.contains(&StoreEvent::QueriesChanged { id: SubjectId(1) }));
        assert!(s.record(SubjectId(1)).unwrap().answers(&q("second")));
        assert_eq!(s.len(), 1);
    }
}

#[test]
fn an_unmatched_object_is_not_its_persons_twin() {
    // The detector misses the kit for three seconds while it keeps finding
    // the drummer in it. The kit's tracker holds it. Were the kit a twin
    // of the drummer, it would be lost after `lost_after` in that shadow.
    let mut s = drummer_and_kit(0.1);
    let (drummer, kit_id) = (SubjectId(1), SubjectId(2));
    let mut log = Vec::new();
    for step in 1..=30 {
        let now = t(0.1 * f64::from(step));
        let both = [track(drummer, seat()), track(kit_id, kit())];
        s.ingest_tracks(now, &both);
        if step % 10 == 0 {
            log.extend(s.ingest_detections(now, &[person_det("drummer", seat())]));
        }
        log.extend(s.tick(now));
    }
    assert!(!log.contains(&StoreEvent::Lost { id: kit_id }), "{log:?}");
    assert!(s.record(kit_id).unwrap().is_tracking());
    // A twin of the same extent in that place is still demoted.
    let mut s = store();
    s.ingest_detections(t(0.0), &[person_det("drummer", seat())]);
    s.ingest_detections(
        t(0.0),
        &[person_det("singer", Rect::new(0.75, 0.40, 0.20, 0.40))],
    );
    let (drummer, twin) = (SubjectId(1), SubjectId(2));
    let mut log = Vec::new();
    for step in 1..=30 {
        let now = t(0.1 * f64::from(step));
        // The singer's tracker has drifted onto the drummer.
        let both = [track(drummer, seat()), track(twin, kit())];
        s.ingest_tracks(now, &both);
        if step % 10 == 0 {
            log.extend(s.ingest_detections(now, &[person_det("drummer", seat())]));
        }
        log.extend(s.tick(now));
    }
    assert!(log.contains(&StoreEvent::Lost { id: twin }), "{log:?}");
}

#[test]
fn reacquiring_a_person_does_not_lose_the_object_around_them() {
    let mut s = drummer_and_kit(0.5);
    let (drummer, kit_id) = (SubjectId(1), SubjectId(2));
    let ev = s.reacquire(drummer, seat(), t(0.6)).unwrap();
    assert!(!ev.contains(&StoreEvent::Lost { id: kit_id }), "{ev:?}");
    assert_eq!(s.get(kit_id).unwrap().state, TrackState::Tracking);
    // And the other way round.
    let ev = s.reacquire(kit_id, kit(), t(0.7)).unwrap();
    assert!(!ev.contains(&StoreEvent::Lost { id: drummer }), "{ev:?}");
    assert_eq!(s.get(drummer).unwrap().state, TrackState::Tracking);
    // A duplicate of the same extent there is still demoted.
    let mut s = store();
    let pass = [
        person_det("drummer", seat()),
        person_det("drummer", Rect::new(0.75, 0.40, 0.20, 0.40)),
    ];
    s.ingest_detections(t(0.0), &pass);
    let ev = s.reacquire(SubjectId(2), seat(), t(0.5)).unwrap();
    assert!(
        ev.contains(&StoreEvent::Lost { id: SubjectId(1) }),
        "{ev:?}"
    );
}

#[test]
fn an_object_does_not_alias_onto_a_person_on_air() {
    // Protection changes nothing about who is who.
    let mut s = store();
    s.ingest_detections(t(0.0), &[person_det("drummer", seat())]);
    s.set_protected(&HashSet::from([SubjectId(1)]));
    let ev = s.ingest_detections(t(0.5), &[det("kit", kit())]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(SubjectId(1)).unwrap().extent, Extent::Person);
}
