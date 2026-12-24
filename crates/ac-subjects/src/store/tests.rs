//! Lifecycle tests: tracks, time-based transitions and operator commands.

use std::collections::HashSet;
use std::time::Duration;

use ac_core::{Rect, SourceId, SubjectId, TrackState};

use crate::testkit::*;
use crate::{RetireReason, StoreConfig, StoreError, StoreEvent, SubjectStore, TrackObservation};

/// A store holding one tracking subject (id 1) at `person(0.3, 0.5)`, created
/// at t = 0.
fn one() -> (SubjectStore, SubjectId) {
    let mut s = store();
    let ev = s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    (s, created(&ev)[0])
}

/// The same, confirmed as a second look of the detector would confirm it
/// (`crate::record`, "Confirmed"), with its clocks left where they are.
fn seen_twice() -> (SubjectStore, SubjectId) {
    let (mut s, id) = one();
    s.subjects.get_mut(&id).expect("live subject").confirmed = true;
    (s, id)
}

#[test]
fn invalid_config_is_refused() {
    let config = StoreConfig {
        max_subjects: 0,
        ..StoreConfig::default()
    };
    let err = SubjectStore::new(SourceId("cam".into()), config).unwrap_err();
    assert!(matches!(err, StoreError::InvalidConfig(_)));
}

#[test]
fn new_store_is_empty_and_ids_start_at_one() {
    let s = store();
    assert!(s.is_empty());
    assert_eq!(s.source(), &SourceId("cam".into()));
    let (s, id) = one();
    assert_eq!(id, SubjectId(1));
    assert_eq!(s.len(), 1);
    let rec = s.record(id).unwrap();
    assert!(rec.tracker_running && rec.is_tracking());
    assert_eq!(rec.subject.source, SourceId("cam".into()));
}

#[test]
fn tracks_move_the_box_between_detections() {
    let (mut s, id) = one();
    let ev = s.ingest_tracks(t(0.1), &[track(id, person(0.32, 0.5))]);
    assert_eq!(ev, vec![StoreEvent::Updated { id }]);
    assert!((cx(&s, id) - 0.32).abs() < 1e-9);
    assert_eq!(s.record(id).unwrap().last_seen, t(0.1));
}

/// A confident report is believed wherever it is, a leap across the
/// picture too. The store cannot tell a tracker that jumped to a
/// look-alike from a camera that panned, which takes a far, small person
/// many of their widths in one frame: the tracker judges its own jumps
/// (`ac-vision`, "Old news"), and the detector's next look puts right
/// what it got wrong ([`crate::associate`], phase 2).
#[test]
fn a_far_report_is_believed_like_a_near_one() {
    let (mut s, id) = one();
    let far = person(0.8, 0.2);
    let ev = s.ingest_tracks(t(0.1), &[track(id, far)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id }]);
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.bbox, far);
    assert!(rec.tracker_running && rec.is_tracking());
    assert_eq!(rec.last_seen, t(0.1));
}

#[test]
fn unusable_tracks_are_ignored() {
    let (mut s, id) = one();
    s.ingest_tracks(t(0.2), &[track(id, person(0.31, 0.5))]);
    let ignored = [
        // Low and NaN confidence.
        TrackObservation {
            confidence: 0.1,
            ..track(id, person(0.5, 0.5))
        },
        TrackObservation {
            confidence: f32::NAN,
            ..track(id, person(0.5, 0.5))
        },
        // Unknown subject and degenerate box.
        track(SubjectId(99), person(0.5, 0.5)),
        track(id, Rect::new(f64::NAN, 0.0, 0.1, 0.1)),
    ];
    assert!(s.ingest_tracks(t(0.3), &ignored).is_empty());
    // Older than the current box.
    assert!(
        s.ingest_tracks(t(0.1), &[track(id, person(0.5, 0.5))])
            .is_empty()
    );
    assert!((cx(&s, id) - 0.31).abs() < 1e-9);
}

#[test]
fn one_update_event_per_subject_per_batch() {
    let (mut s, id) = one();
    let obs = [track(id, person(0.31, 0.5)), track(id, person(0.32, 0.5))];
    assert_eq!(s.ingest_tracks(t(0.1), &obs).len(), 1);
    assert!((cx(&s, id) - 0.32).abs() < 1e-9);
}

#[test]
fn subject_is_lost_after_a_second_without_confident_observations() {
    let (mut s, id) = one();
    s.ingest_tracks(t(0.5), &[track(id, person(0.3, 0.5))]);
    assert!(s.tick(t(1.4)).is_empty());
    let ev = s.tick(t(1.6));
    assert_eq!(
        ev,
        vec![StoreEvent::Lost { id }, StoreEvent::NeedsTrackerStop { id }]
    );
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.state, TrackState::Lost);
    assert_eq!(rec.lost_since, Some(t(1.5)));
    assert!(!rec.tracker_running);
    // Tracks cannot revive it.
    assert!(
        s.ingest_tracks(t(1.7), &[track(id, person(0.3, 0.5))])
            .is_empty()
    );
    assert!(s.tick(t(1.8)).is_empty());
}

#[test]
fn lost_subject_retires_after_thirty_seconds() {
    let (mut s, id) = seen_twice();
    s.tick(t(1.0));
    assert!(s.tick(t(30.9)).is_empty());
    let ev = s.tick(t(31.0));
    assert_eq!(
        ev,
        vec![StoreEvent::Retired {
            id,
            reason: RetireReason::Expired
        }]
    );
    assert!(s.is_empty() && s.get(id).is_none());
}

/// One look of the detector and nothing since: the store waits for it only
/// as long as it expects any subject back.
#[test]
fn a_lost_subject_that_one_look_saw_retires_after_a_few_seconds() {
    let unconfirmed = |id| StoreEvent::Retired {
        id,
        reason: RetireReason::Unconfirmed,
    };
    let (mut s, id) = one();
    assert!(!s.record(id).unwrap().confirmed);
    s.tick(t(1.0));
    let wait = s.config().reidentify_within.as_secs_f64();
    assert!(s.tick(t(1.0 + wait - 0.1)).is_empty());
    assert_eq!(s.tick(t(1.0 + wait)), vec![unconfirmed(id)]);
    assert!(s.is_empty());
    // Never longer than any lost subject is kept.
    let mut s = store_with(StoreConfig {
        retire_after: Duration::from_secs(2),
        ..StoreConfig::default()
    });
    let ev = s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = created(&ev)[0];
    s.tick(t(1.0));
    assert!(s.tick(t(2.9)).is_empty());
    assert_eq!(s.tick(t(3.0)), vec![unconfirmed(id)]);
    // With nothing expected back, it goes as soon as it is lost.
    let mut s = store_with(StoreConfig {
        reidentify_within: Duration::ZERO,
        ..StoreConfig::default()
    });
    let ev = s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = created(&ev)[0];
    let ev = s.tick(t(1.0));
    assert_eq!(ev.len(), 3, "{ev:?}");
    assert_eq!(ev[2], unconfirmed(id));
    // The operator's hand confirms it: unpinned or shown again, it is
    // kept as long as a subject seen twice.
    for hide in [false, true] {
        let (mut s, id) = one();
        if hide {
            s.set_hidden(id, true).unwrap();
            s.set_hidden(id, false).unwrap();
        } else {
            s.set_pinned(id, true).unwrap();
            s.set_pinned(id, false).unwrap();
        }
        assert!(s.record(id).unwrap().confirmed);
        s.tick(t(1.0));
        assert!(s.tick(t(30.9)).is_empty(), "hide {hide}");
        assert_eq!(retired(&s.tick(t(31.0))), vec![id]);
    }
    // A hand taken off what none was on confirms nothing.
    let (mut s, id) = one();
    s.set_pinned(id, false).unwrap();
    s.set_hidden(id, false).unwrap();
    assert!(!s.record(id).unwrap().confirmed);
}

#[test]
fn a_late_tick_reports_lost_and_retired_together() {
    let (mut s, id) = one();
    let ev = s.tick(t(100.0));
    assert_eq!(ev.len(), 3);
    assert_eq!(ev[0], StoreEvent::Lost { id });
    assert_eq!(retired(&ev), vec![id]);
}

#[test]
fn protected_and_pinned_subjects_are_never_expired() {
    for flag in 0..4 {
        let (mut s, id) = one();
        match flag {
            0 => s.set_protected(&HashSet::from([id])),
            1 => s.set_pinned(id, true).unwrap(),
            // Hiding one of them changes nothing.
            2 => {
                s.set_hidden(id, true).unwrap();
                s.set_protected(&HashSet::from([id]));
            }
            _ => {
                s.set_hidden(id, true).unwrap();
                s.set_pinned(id, true).unwrap();
            }
        }
        let ev = s.tick(t(1000.0));
        assert_eq!(ev[0], StoreEvent::Lost { id });
        assert!(retired(&ev).is_empty(), "flag {flag}");
        assert!(s.record(id).unwrap().is_retained());
    }
}

/// A hidden subject whose entity left would otherwise sit frozen where it
/// was lost for the rest of the show, and take over, hidden, whoever is
/// next detected there.
#[test]
fn a_hidden_subject_that_stays_lost_expires_like_a_visible_one() {
    let (mut s, id) = one();
    s.set_hidden(id, true).unwrap();
    let retire_after = s.config().retire_after.as_secs_f64();
    let lost_after = s.config().lost_after.as_secs_f64();
    // Lost, but not for long enough yet: still there, still hidden.
    let ev = s.tick(t(lost_after + retire_after - 0.1));
    assert_eq!(
        ev,
        vec![StoreEvent::Lost { id }, StoreEvent::NeedsTrackerStop { id }]
    );
    assert!(s.record(id).unwrap().hidden);
    // Then it goes, as an expired subject.
    let ev = s.tick(t(lost_after + retire_after));
    assert_eq!(
        ev,
        vec![StoreEvent::Retired {
            id,
            reason: RetireReason::Expired
        }]
    );
    // Whoever is detected at that spot afterwards is a new, visible subject.
    let ev = s.ingest_detections(t(100.0), &[det("person", person(0.3, 0.5))]);
    let newcomer = created(&ev)[0];
    assert_ne!(newcomer, id);
    assert!(!s.record(newcomer).unwrap().hidden);
}

/// While its entity is in the picture, a hidden subject stays for good.
#[test]
fn a_hidden_subject_that_is_still_detected_never_expires() {
    let (mut s, id) = one();
    s.set_hidden(id, true).unwrap();
    for pass in 1..200 {
        let now = t(f64::from(pass));
        let ev = s.ingest_detections(now, &[det("person", person(0.3, 0.5))]);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty());
        assert!(retired(&s.tick(now)).is_empty());
    }
    assert!(s.record(id).unwrap().hidden);
}

#[test]
fn releasing_protection_lets_an_old_lost_subject_retire() {
    let (mut s, id) = one();
    s.set_protected(&HashSet::from([id]));
    s.tick(t(100.0));
    s.set_protected(&HashSet::new());
    assert!(!s.record(id).unwrap().protected);
    assert_eq!(retired(&s.tick(t(100.1))), vec![id]);
}

#[test]
fn operator_flags_on_unknown_subjects_are_errors() {
    let mut s = store();
    let ghost = SubjectId(5);
    assert_eq!(
        s.set_pinned(ghost, true),
        Err(StoreError::UnknownSubject(ghost))
    );
    assert_eq!(
        s.set_hidden(ghost, true),
        Err(StoreError::UnknownSubject(ghost))
    );
    // Unknown ids in the protected set are simply ignored.
    s.set_protected(&HashSet::from([ghost]));
    assert!(s.is_empty());
}

#[test]
fn hidden_subjects_leave_the_visible_list_only() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.2, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    s.set_hidden(SubjectId(1), true).unwrap();
    let visible: Vec<SubjectId> = s.visible().map(|r| r.id()).collect();
    assert_eq!(visible, vec![SubjectId(2)]);
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
    assert_eq!(s.records().count(), 2);
}

/// A store with two slots holding four subjects: 1 and 2 hidden (set
/// aside), 3 and 4 in the slots. All four were last seen at t = 0.2.
fn two_aside_two_in_play() -> SubjectStore {
    let mut s = store_with(StoreConfig {
        max_subjects: 2,
        ..StoreConfig::default()
    });
    let first = [
        det("person", person(0.1, 0.5)),
        det("person", person(0.3, 0.5)),
    ];
    s.ingest_detections(t(0.0), &first);
    s.set_hidden(SubjectId(1), true).unwrap();
    s.set_hidden(SubjectId(2), true).unwrap();
    let mut all = first.to_vec();
    all.push(det("person", person(0.5, 0.5)));
    all.push(det("person", person(0.7, 0.5)));
    let ev = s.ingest_detections(t(0.2), &all);
    assert_eq!(created(&ev), vec![SubjectId(3), SubjectId(4)]);
    assert_eq!((s.len(), s.slots_used()), (4, 2));
    s
}

/// Confident track observations at `pts` holding each of `ids` at the box
/// it has.
fn hold(s: &mut SubjectStore, pts: f64, ids: &[u32]) {
    let obs: Vec<TrackObservation> = ids
        .iter()
        .map(|&id| track(SubjectId(id), s.get(SubjectId(id)).unwrap().bbox))
        .collect();
    s.ingest_tracks(t(pts), &obs);
}

#[test]
fn hiding_more_than_the_store_keeps_retires_the_longest_lost_then_the_oldest() {
    let mut s = two_aside_two_in_play();
    let (a, b, c, d) = (SubjectId(1), SubjectId(2), SubjectId(3), SubjectId(4));
    // Two set aside is the bound: nothing is retired, however long it lasts.
    hold(&mut s, 60.0, &[1, 2, 3, 4]);
    assert!(s.tick(t(60.0)).is_empty());
    // Subject 3 is lost; the others are followed by their trackers.
    hold(&mut s, 61.1, &[1, 2, 4]);
    assert_eq!(
        s.tick(t(61.3)),
        vec![
            StoreEvent::Lost { id: c },
            StoreEvent::NeedsTrackerStop { id: c }
        ]
    );
    // A third is hidden: the lost one goes, although it is the youngest.
    s.set_hidden(c, true).unwrap();
    assert_eq!(
        s.tick(t(61.4)),
        vec![StoreEvent::Retired {
            id: c,
            reason: RetireReason::HiddenOverflow
        }]
    );
    // A third again, all tracking: the oldest goes, and its tracker stops.
    s.set_hidden(d, true).unwrap();
    assert_eq!(
        s.tick(t(61.5)),
        vec![
            StoreEvent::NeedsTrackerStop { id: a },
            StoreEvent::Retired {
                id: a,
                reason: RetireReason::HiddenOverflow
            },
        ]
    );
    assert_eq!(ids(&s), vec![b, d]);
    assert!(s.tick(t(61.6)).is_empty());
}

#[test]
fn among_lost_hidden_subjects_the_longest_lost_is_retired_first() {
    let mut s = two_aside_two_in_play();
    // 2 is lost at 1.2 and 1 at 2.0; 3 and 4 stay.
    hold(&mut s, 1.0, &[1, 3, 4]);
    s.tick(t(1.5));
    hold(&mut s, 1.5, &[3, 4]);
    s.tick(t(2.1));
    hold(&mut s, 2.1, &[3, 4]);
    let lost = |s: &SubjectStore, id: u32| s.record(SubjectId(id)).unwrap().lost_since;
    assert_eq!((lost(&s, 1), lost(&s, 2)), (Some(t(2.0)), Some(t(1.2))));
    s.set_hidden(SubjectId(3), true).unwrap();
    s.set_hidden(SubjectId(4), true).unwrap();
    // Four set aside, two too many: both lost ones go, the longest lost
    // first, before either tracking one.
    assert_eq!(retired(&s.tick(t(2.2))), vec![SubjectId(2), SubjectId(1)]);
    assert_eq!(ids(&s), vec![SubjectId(3), SubjectId(4)]);
}

#[test]
fn a_hidden_subject_that_is_pinned_or_on_air_is_not_set_aside() {
    let mut s = two_aside_two_in_play();
    let (c, d) = (SubjectId(3), SubjectId(4));
    // Four hidden, but two of them still in the operator's hands.
    s.set_hidden(c, true).unwrap();
    s.set_hidden(d, true).unwrap();
    s.set_pinned(c, true).unwrap();
    s.set_protected(&HashSet::from([d]));
    let aside = |s: &SubjectStore| s.records().filter(|r| r.is_set_aside()).count();
    assert_eq!((aside(&s), s.slots_used()), (2, 2));
    assert!(retired(&s.tick(t(0.3))).is_empty());
    // Off air and unpinned they are set aside too, and the bound applies.
    s.set_protected(&HashSet::new());
    assert_eq!(retired(&s.tick(t(0.4))), vec![SubjectId(1)]);
    s.set_pinned(c, false).unwrap();
    assert_eq!(retired(&s.tick(t(0.5))), vec![SubjectId(2)]);
    assert_eq!(ids(&s), vec![c, d]);
    // Shown again, a subject is back in a slot.
    s.set_hidden(c, false).unwrap();
    assert_eq!((aside(&s), s.slots_used()), (1, 1));
}

#[test]
fn reacquire_keeps_the_id_and_restarts_the_tracker() {
    let (mut s, id) = one();
    s.tick(t(2.0));
    let fix = person(0.7, 0.5);
    let ev = s.reacquire(id, fix, t(2.5)).unwrap();
    assert_eq!(
        ev,
        vec![
            StoreEvent::Recovered { id },
            StoreEvent::NeedsTrackerStart {
                id,
                bbox: fix,
                pts: t(2.5)
            },
        ]
    );
    let rec = s.record(id).unwrap();
    assert!(rec.is_tracking() && rec.tracker_running && rec.lost_since.is_none());
    assert_eq!(rec.subject.bbox, fix);
    assert_eq!(s.len(), 1);
    // A tracking subject can be corrected too.
    let ev = s.reacquire(id, person(0.6, 0.5), t(2.6)).unwrap();
    assert_eq!(ev[0], StoreEvent::Updated { id });
}

#[test]
fn reacquire_validates_its_input() {
    let (mut s, id) = one();
    let bad = Rect::new(0.2, 0.2, 0.0, 0.1);
    assert_eq!(
        s.reacquire(id, bad, t(1.0)),
        Err(StoreError::InvalidBox(bad))
    );
    assert_eq!(
        s.reacquire(SubjectId(9), person(0.5, 0.5), t(1.0)),
        Err(StoreError::UnknownSubject(SubjectId(9)))
    );
}

#[test]
fn reacquire_demotes_an_unprotected_duplicate() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.2, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    let (a, b) = (SubjectId(1), SubjectId(2));
    // The operator says the person tracked as `b` is really `a`.
    let ev = s.reacquire(a, person(0.6, 0.5), t(0.5)).unwrap();
    assert!(ev.contains(&StoreEvent::Lost { id: b }));
    assert!(ev.contains(&StoreEvent::NeedsTrackerStop { id: b }));
    assert!(s.record(a).unwrap().is_tracking());
    // Its tracker ran, on what was `a`'s all along: nothing followed it.
    assert!(!s.record(b).unwrap().followed);
    // A protected duplicate is left alone.
    s.reacquire(b, person(0.6, 0.5), t(0.6)).unwrap();
    s.set_protected(&HashSet::from([b]));
    let ev = s.reacquire(a, person(0.6, 0.5), t(0.7)).unwrap();
    assert!(!ev.contains(&StoreEvent::Lost { id: b }));
}

#[test]
fn remove_query_retires_its_subjects_and_keeps_others() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.2, 0.5)),
            det("guitar", person(0.7, 0.5)),
        ],
    );
    // Equal counts admit in query order: "guitar" (1) before "person" (2).
    let (guitar, person_id) = (SubjectId(1), SubjectId(2));
    assert_eq!(s.get(person_id).unwrap().query, q("person"));
    s.set_pinned(person_id, true).unwrap();
    let ev = s.remove_query(&q("person"));
    assert_eq!(
        ev,
        vec![
            StoreEvent::NeedsTrackerStop { id: person_id },
            StoreEvent::Retired {
                id: person_id,
                reason: RetireReason::QueryRemoved
            },
        ]
    );
    assert_eq!(ids(&s), vec![guitar]);
    assert!(s.remove_query(&q("unknown")).is_empty());
}

#[test]
fn remove_query_promotes_an_alias() {
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.4, 0.5))]);
    s.ingest_detections(t(0.5), &[det("speaker", person(0.4, 0.5))]);
    let id = SubjectId(1);
    assert!(s.record(id).unwrap().answers(&q("speaker")));
    let ev = s.remove_query(&q("person"));
    assert_eq!(ev, vec![StoreEvent::QueriesChanged { id }]);
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.query, q("speaker"));
    assert!(rec.aliases.is_empty());
    // Removing an alias only drops it.
    s.ingest_detections(t(0.6), &[det("pastor", person(0.4, 0.5))]);
    assert_eq!(
        s.remove_query(&q("pastor")),
        vec![StoreEvent::QueriesChanged { id }]
    );
    assert_eq!(s.len(), 1);
}

#[test]
fn removing_the_query_of_an_on_air_subject_defers_its_retirement() {
    let (mut s, id) = one();
    s.set_protected(&HashSet::from([id]));
    assert!(s.remove_query(&q("person")).is_empty());
    let rec = s.record(id).unwrap();
    assert!(rec.orphaned && rec.tracker_running);
    // It keeps following its tracker for the on-air shot ...
    assert_eq!(
        s.ingest_tracks(t(0.1), &[track(id, person(0.31, 0.5))])
            .len(),
        1
    );
    // ... but no longer matches detections: a new subject is admitted.
    let ev = s.ingest_detections(t(0.2), &[det("person", person(0.6, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert!(retired(&s.tick(t(0.3))).is_empty());
    s.set_protected(&HashSet::new());
    let ev = s.tick(t(0.4));
    assert_eq!(
        ev,
        vec![
            StoreEvent::NeedsTrackerStop { id },
            StoreEvent::Retired {
                id,
                reason: RetireReason::QueryRemoved
            },
        ]
    );
}

#[test]
fn ids_are_never_reused_after_retirement() {
    let (mut s, id) = one();
    s.tick(t(100.0));
    assert!(s.is_empty());
    let ev = s.ingest_detections(t(101.0), &[det("person", person(0.3, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(id.0 + 1)]);
}

#[test]
fn admission_stops_when_ids_are_exhausted() {
    let mut s = store_with(StoreConfig {
        max_subjects: 1,
        ..StoreConfig::default()
    });
    s.next_id = u64::from(u32::MAX);
    let ev = s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(u32::MAX)]);
    s.tick(t(2.0));
    // At capacity with an evictable subject, but no id to give the newcomer:
    // nothing is evicted for nothing. (The newcomer comes too long after
    // the loss to be the lost subject walking back.)
    let ev = s.ingest_detections(t(8.0), &[det("person", person(0.8, 0.5))]);
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(s.len(), 1);
}

#[test]
fn a_failed_tracker_start_is_retried_by_the_next_matching_detection() {
    let (mut s, id) = one();
    s.tracker_failed(id);
    let rec = s.record(id).unwrap();
    assert!(rec.is_tracking() && !rec.tracker_running);
    // Without a running tracker, track observations are ignored ...
    assert!(
        s.ingest_tracks(t(0.1), &[track(id, person(0.31, 0.5))])
            .is_empty()
    );
    // ... and a detection that agrees with the prediction restarts it
    // instead of only re-anchoring the box.
    let bbox = person(0.3, 0.5);
    let ev = s.ingest_detections(t(0.5), &[det("person", bbox)]);
    assert!(
        ev.contains(&StoreEvent::NeedsTrackerStart {
            id,
            bbox,
            pts: t(0.5)
        }),
        "{ev:?}"
    );
    assert!(s.record(id).unwrap().tracker_running);
    // A running tracker is not restarted by the next agreeing detection.
    let ev = s.ingest_detections(t(1.0), &[det("person", bbox)]);
    assert!(
        !ev.iter()
            .any(|e| matches!(e, StoreEvent::NeedsTrackerStart { .. })),
        "{ev:?}"
    );
}

#[test]
fn a_lost_subject_whose_tracker_failed_asks_for_no_stop() {
    let (mut s, id) = one();
    s.tracker_failed(id);
    // Unknown ids are ignored.
    s.tracker_failed(SubjectId(42));
    let ev = s.tick(t(5.0));
    assert!(ev.contains(&StoreEvent::Lost { id }), "{ev:?}");
    assert!(
        !ev.contains(&StoreEvent::NeedsTrackerStop { id }),
        "nothing runs, so nothing is stopped: {ev:?}"
    );
}

/// Lost and recovered ids in `events`, as `(lost, recovered)`.
fn flaps(events: &[StoreEvent]) -> (Vec<SubjectId>, Vec<SubjectId>) {
    let lost = events.iter().filter_map(|e| match e {
        StoreEvent::Lost { id } => Some(*id),
        _ => None,
    });
    let recovered = events.iter().filter_map(|e| match e {
        StoreEvent::Recovered { id } => Some(*id),
        _ => None,
    });
    (lost.collect(), recovered.collect())
}

/// A microphone stand: a few pixels wide at the tracker's working size, so
/// every tracker start fails and only the detector observes it, once a
/// second and 400 ms late.
#[test]
fn a_subject_without_a_tracker_is_not_lost_between_detections() {
    let (mut s, id) = one();
    s.tracker_failed(id);
    let bbox = person(0.3, 0.5);
    let mut log = Vec::new();
    // Frames every 100 ms for 12 s. The pass on the frame at 5 s finds
    // nothing, so the stand goes 2.4 s between two results.
    for now in (100..=12_000).step_by(100) {
        if now % 1000 == 400 && now != 5400 {
            let frame = ms(now - 400);
            let ev = s.ingest_detections(frame, &[det("person", bbox)]);
            // The start is retried on every result, and fails again.
            assert!(
                ev.contains(&StoreEvent::NeedsTrackerStart {
                    id,
                    bbox,
                    pts: frame
                }),
                "{now} ms: {ev:?}"
            );
            s.tracker_failed(id);
            log.extend(ev);
        }
        log.extend(s.tick(ms(now)));
    }
    assert_eq!(flaps(&log), (vec![], vec![]), "{log:?}");
    assert!(s.record(id).unwrap().is_tracking());
    assert_eq!(s.record(id).unwrap().last_seen, ms(11_000));
    // The detector stops finding it: lost three seconds after the frame it
    // was last seen on, and not a frame earlier.
    assert!(s.tick(ms(13_900)).is_empty());
    let ev = s.tick(ms(14_000));
    assert_eq!(ev, vec![StoreEvent::Lost { id }], "no tracker to stop");
    assert_eq!(s.record(id).unwrap().lost_since, Some(ms(14_000)));
    // A late tick still dates the loss from the last sighting.
    let (mut s, id) = one();
    s.tracker_failed(id);
    s.tick(ms(6_000));
    assert_eq!(s.record(id).unwrap().lost_since, Some(ms(3_000)));
}

#[test]
fn a_running_tracker_that_goes_silent_is_still_lost_after_a_second() {
    let (mut s, id) = one();
    assert!(s.tick(ms(999)).is_empty());
    let ev = s.tick(ms(1_000));
    assert_eq!(
        ev,
        vec![StoreEvent::Lost { id }, StoreEvent::NeedsTrackerStop { id }]
    );
    assert_eq!(s.record(id).unwrap().lost_since, Some(ms(1_000)));
    // A detection that restarts a failed tracker puts the subject back on
    // the short clock.
    let (mut s, id) = one();
    s.tracker_failed(id);
    s.ingest_detections(ms(2_000), &[det("person", person(0.3, 0.5))]);
    assert!(s.record(id).unwrap().tracker_running);
    assert!(s.tick(ms(2_999)).is_empty());
    assert!(s.tick(ms(3_000)).contains(&StoreEvent::Lost { id }));
}

#[test]
fn only_a_tracker_that_the_detector_backed_followed_its_subject() {
    // Found by the look at 0 s, held by its tracker until `last` ms, and
    // noticed missing by a tick that comes half a second late. Returns
    // whether it was followed.
    let silent_after = |last: u64| {
        let (mut s, id) = one();
        for now in (100..=last).step_by(100) {
            s.ingest_tracks(ms(now), &[track(id, person(0.3, 0.5))]);
            assert!(s.tick(ms(now)).is_empty());
        }
        s.tick(ms(last + 1_500));
        let rec = s.record(id).unwrap();
        // The loss counts from the tracker's silence, not from the tick.
        assert_eq!(rec.lost_since, Some(ms(last + 1_000)));
        rec.followed
    };
    // Lost exactly as long after the detection as a slot is kept: the
    // tracker's word still had a detection behind it.
    assert_eq!(StoreConfig::default().reidentify_within, ms(4_000));
    assert!(silent_after(3_000));
    assert!(silent_after(500));
    // A frame later it had none: a tracker that goes on for so long
    // where no look finds anything is on something else.
    assert!(!silent_after(3_100));
    // A new detection backs the tracker anew.
    let (mut s, id) = one();
    for now in (100..=9_000).step_by(100) {
        if now == 6_000 {
            s.ingest_detections(ms(now), &[det("person", person(0.3, 0.5))]);
        }
        s.ingest_tracks(ms(now), &[track(id, person(0.3, 0.5))]);
        assert!(s.tick(ms(now)).is_empty());
    }
    s.tick(ms(10_000));
    assert!(s.record(id).unwrap().followed);
    // And nothing followed a subject that no tracker ran on, however
    // lately a look found it.
    let (mut s, id) = one();
    s.tracker_failed(id);
    s.tick(ms(3_000));
    let rec = s.record(id).unwrap();
    assert!(rec.lost_since == Some(ms(3_000)) && !rec.followed);
    // The word is about the latest loss. Followed, found again where it
    // was, and lost once more with no tracker running: not followed.
    let (mut s, id) = one();
    s.tick(ms(1_000));
    assert!(s.record(id).unwrap().followed);
    let ev = s.ingest_detections(ms(2_000), &[det("person", person(0.3, 0.5))]);
    assert_eq!(recovered(&ev), vec![id]);
    s.tracker_failed(id);
    s.tick(ms(5_000));
    let rec = s.record(id).unwrap();
    assert!(rec.lost_since == Some(ms(5_000)) && !rec.followed);
}

#[test]
fn the_untracked_window_is_configurable() {
    let mut s = store_with(StoreConfig {
        lost_after_untracked: ms(1_500),
        ..StoreConfig::default()
    });
    let ev = s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = created(&ev)[0];
    s.tracker_failed(id);
    assert!(s.tick(ms(1_499)).is_empty());
    assert_eq!(s.tick(ms(1_500)), vec![StoreEvent::Lost { id }]);
    // With the two windows equal, a failed start changes nothing.
    let mut s = store_with(StoreConfig {
        lost_after_untracked: StoreConfig::default().lost_after,
        ..StoreConfig::default()
    });
    let ev = s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = created(&ev)[0];
    s.tracker_failed(id);
    assert_eq!(s.tick(ms(1_000)), vec![StoreEvent::Lost { id }]);
}
