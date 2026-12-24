//! Tests for re-identification by proximity: a walk-on, the people who
//! must not be merged, and each gate on its own.

use std::collections::HashSet;

use ac_core::{Extent, Rect, SubjectId, TrackState};

use super::*;
use crate::testkit::*;
use crate::{StoreConfig, StoreEvent};

/// A store holding one subject (id 1) of "person" at `person(x, 0.5)`,
/// last seen at t = 0 and lost since t = 1 s.
fn lost_at(x: f64) -> (SubjectStore, SubjectId) {
    let mut s = store();
    let ev = s.ingest_detections(t(0.0), &[det("person", person(x, 0.5))]);
    let id = created(&ev)[0];
    s.tick(t(1.0));
    assert_eq!(s.record(id).unwrap().lost_since, Some(t(1.0)));
    (s, id)
}

/// Someone walks on from the left wing at 1.3 box widths a second, in
/// front of a detector that runs once a second and answers 300 ms late,
/// and a tracker that never gets hold of them (no confident observation).
/// Returns the store after six passes and everything it reported after the
/// subject was first admitted.
fn walk_on(config: StoreConfig) -> (SubjectStore, Vec<StoreEvent>) {
    let mut s = store_with(config);
    // First boxed half in frame, at the left edge.
    let sliver = Rect::new(0.0, 0.35, 0.05, 0.3);
    let ev = s.ingest_detections(t(0.0), &[person_det("person", sliver)]);
    assert_eq!(created(&ev), vec![SubjectId(1)]);
    let mut log = Vec::new();
    for now in (100..=6_300).step_by(100) {
        if now % 1000 == 300 && now > 1000 {
            let frame = now - 300;
            let x = 0.025 + 0.13 * (frame / 1000) as f64;
            log.extend(s.ingest_detections(ms(frame), &[person_det("person", person(x, 0.5))]));
        }
        log.extend(s.tick(ms(now)));
    }
    (s, log)
}

#[test]
fn a_walk_on_keeps_one_id_across_passes() {
    let (s, log) = walk_on(StoreConfig::default());
    assert!(created(&log).is_empty(), "{log:?}");
    assert_eq!(ids(&s), vec![SubjectId(1)]);
    // Lost before each result and found again by it: the frozen box never
    // overlaps the next detection.
    assert_eq!(recovered(&log), vec![SubjectId(1); 6]);
    let rec = s.record(SubjectId(1)).unwrap();
    assert!(rec.is_tracking() && rec.tracker_running);
    assert!((cx(&s, SubjectId(1)) - 0.805).abs() < 1e-9);
    assert_eq!(rec.last_detected, ms(6_000));
    // Every recovery restarts the tracker on the detection.
    let last = StoreEvent::NeedsTrackerStart {
        id: SubjectId(1),
        bbox: person(0.805, 0.5),
        pts: ms(6_000),
    };
    assert!(log.contains(&last), "{log:?}");
}

#[test]
fn without_reidentification_a_walk_on_is_a_new_subject_on_every_pass() {
    let (s, log) = walk_on(StoreConfig {
        reidentify_within: Duration::ZERO,
        ..StoreConfig::default()
    });
    assert_eq!(created(&log).len(), 6, "a new subject on every pass");
    assert!(recovered(&log).is_empty());
    // Each was seen by one look only, and with nothing expected back it
    // goes as soon as it is lost: the newest is all that is left.
    assert_eq!(retired(&log), (1..=6).map(SubjectId).collect::<Vec<_>>());
    assert_eq!(ids(&s), vec![SubjectId(7)]);
}

/// A brisk walk-on (three box widths a second) in front of a detector
/// that looks every 400 ms and answers 200 ms late: every answer comes
/// before the tracker, which never gets hold of the walker, has been
/// silent for the second after which its subject is lost.
#[test]
fn a_walk_on_keeps_one_id_when_looks_come_faster_than_a_tracker_is_given_up() {
    let mut s = store();
    let sliver = Rect::new(0.0, 0.35, 0.05, 0.3);
    let ev = s.ingest_detections(t(0.0), &[person_det("person", sliver)]);
    assert_eq!(created(&ev), vec![SubjectId(1)]);
    let mut log = Vec::new();
    for now in (100..=3_000_u64).step_by(100) {
        if now % 400 == 200 && now > 400 {
            let frame = now - 200;
            let at = person(0.025 + 0.3 * frame as f64 / 1000.0, 0.5);
            let ev = s.ingest_detections(ms(frame), &[person_det("person", at)]);
            // Silent for 0.4 s on that frame, the subject is within
            // 1 + 3 x 0.4 = 2.2 widths of its last box, and the walker
            // is 1.2 widths on: no overlap, and theirs. Until a silent
            // tracker's subject was adrift before it was lost, each of
            // these boxes was a new subject.
            let restart = StoreEvent::NeedsTrackerStart {
                id: SubjectId(1),
                bbox: at,
                pts: ms(frame),
            };
            let found = StoreEvent::Updated { id: SubjectId(1) };
            assert_eq!(ev, vec![found, restart], "frame {frame}");
            log.extend(ev);
        }
        log.extend(s.tick(ms(now)));
    }
    // Seven looks, one subject, never lost.
    assert_eq!(log.len(), 14, "{log:?}");
    assert_eq!(ids(&s), vec![SubjectId(1)]);
    assert!((cx(&s, SubjectId(1)) - 0.865).abs() < 1e-9);
    assert!(s.record(SubjectId(1)).unwrap().is_tracking());
}

#[test]
fn two_people_far_apart_are_not_merged() {
    // A is lost at the left; a second later the detector finds someone six
    // widths to the right, further than a second's walk.
    let (mut s, a) = lost_at(0.2);
    let ev = s.ingest_detections(t(1.0), &[det("person", person(0.8, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(a).unwrap().state, TrackState::Lost);
    assert!((cx(&s, a) - 0.2).abs() < 1e-9);
    // However long A has been gone, eight widths is nobody's walk.
    let (mut s, a) = lost_at(0.1);
    let ev = s.ingest_detections(t(4.0), &[det("person", person(0.9, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(a).unwrap().state, TrackState::Lost);
    // Found in the same pass, each is their own subject: A where A was
    // (matched by overlap), B as a newcomer.
    let (mut s, a) = lost_at(0.2);
    let pass = [
        det("person", person(0.34, 0.5)),
        det("person", person(0.21, 0.5)),
    ];
    let ev = s.ingest_detections(t(1.5), &pass);
    assert_eq!(recovered(&ev), vec![a]);
    assert!((cx(&s, a) - 0.21).abs() < 1e-9);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert!((cx(&s, SubjectId(2)) - 0.34).abs() < 1e-9);
}

#[test]
fn a_subject_lost_too_long_ago_is_not_revived() {
    // One and a half widths away, an easy walk, but 4.5 s after the loss.
    let (mut s, id) = lost_at(0.3);
    let ev = s.ingest_detections(t(5.5), &[det("person", person(0.45, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert!(recovered(&ev).is_empty());
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
    // Exactly four seconds after the loss is still in time.
    let (mut s, id) = lost_at(0.3);
    let ev = s.ingest_detections(t(5.0), &[det("person", person(0.45, 0.5))]);
    assert_eq!(recovered(&ev), vec![id]);
    assert!(created(&ev).is_empty());
    // The window is the store's to set.
    let mut s = store_with(StoreConfig {
        reidentify_within: ms(500),
        ..StoreConfig::default()
    });
    s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    s.tick(t(1.0));
    let ev = s.ingest_detections(t(1.6), &[det("person", person(0.45, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
}

#[test]
fn a_subject_something_vouches_for_is_not_taken_over() {
    // The tracker holds subject 1 where it is; a box 1.5 widths away is
    // somebody else. (Within one width it is the subject, whose tracker
    // stayed behind: `super::super::tests::stayed_behind`.)
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = SubjectId(1);
    s.ingest_tracks(t(0.9), &[track(id, person(0.3, 0.5))]);
    s.tick(t(1.0));
    let ev = s.ingest_detections(t(1.0), &[det("person", person(0.45, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert!((cx(&s, id) - 0.3).abs() < 1e-9);
    // Nor is one without a tracker that the same batch found where it
    // was, however near the other box: only the detector observes it,
    // and the detector has just said where it is. The order of the two
    // boxes does not matter.
    for other_first in [true, false] {
        let mut s = store();
        s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
        s.tracker_failed(id);
        s.tick(t(2.0));
        assert!(s.record(id).unwrap().is_untracked());
        let mut pass = vec![
            det("person", person(0.3, 0.5)),
            det("person", person(0.45, 0.5)),
        ];
        if other_first {
            pass.reverse();
        }
        let ev = s.ingest_detections(t(2.0), &pass);
        assert_eq!(created(&ev), vec![SubjectId(2)]);
        assert!(recovered(&ev).is_empty());
        assert!((cx(&s, id) - 0.3).abs() < 1e-9);
        assert!((cx(&s, SubjectId(2)) - 0.45).abs() < 1e-9);
    }
}

#[test]
fn a_subject_nothing_follows_goes_with_the_box_that_turned_up_near_by() {
    // The same subject without a tracker, and a batch that finds nothing
    // where it was: the box 1.5 widths away is where it went. Until the
    // store took such a subject along, this was a second subject, and the
    // first one framed an empty spot until it was lost.
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = SubjectId(1);
    s.tracker_failed(id);
    s.tick(t(2.0));
    let ev = s.ingest_detections(t(2.0), &[det("person", person(0.45, 0.5))]);
    assert!(created(&ev).is_empty(), "{ev:?}");
    // It never was lost, so it is not reported as found again; its
    // tracker gets another try at the new place.
    assert!(recovered(&ev).is_empty());
    assert!(ev.contains(&StoreEvent::NeedsTrackerStart {
        id,
        bbox: person(0.45, 0.5),
        pts: t(2.0)
    }));
    assert!((cx(&s, id) - 0.45).abs() < 1e-9);
    assert_eq!(s.record(id).unwrap().last_detected, t(2.0));
    // A result about the frame of its last look, or an older one, says
    // nothing about where it went: a box right beside it, within the one
    // width given at once, is somebody else.
    for late in [1.0, 0.5] {
        let mut s = store();
        s.ingest_detections(t(1.0), &[det("person", person(0.3, 0.5))]);
        s.tracker_failed(id);
        let ev = s.ingest_detections(t(late), &[det("person", person(0.38, 0.5))]);
        assert_eq!(created(&ev), vec![SubjectId(2)], "{late}");
        assert!((cx(&s, id) - 0.3).abs() < 1e-9);
    }
}

/// A store with two subjects of "person" at `person(0.2, 0.5)` (id 1) and
/// `person(0.5, 0.5)` (id 2), both last seen at t = 0 and lost since 1 s.
fn two_lost() -> SubjectStore {
    let mut s = store();
    let pass = [
        det("person", person(0.2, 0.5)),
        det("person", person(0.5, 0.5)),
    ];
    assert_eq!(s.ingest_detections(t(0.0), &pass).len(), 4);
    s.tick(t(1.0));
    s
}

#[test]
fn the_nearest_lost_subject_is_the_one_found_again() {
    // Two seconds on, both are within a walk of the box at 0.62: 1.2 widths
    // from subject 2, 4.2 from subject 1.
    let mut s = two_lost();
    let ev = s.ingest_detections(t(2.0), &[det("person", person(0.62, 0.5))]);
    assert_eq!(recovered(&ev), vec![SubjectId(2)]);
    assert!(created(&ev).is_empty());
    assert_eq!(s.get(SubjectId(1)).unwrap().state, TrackState::Lost);
    // And the other way round.
    let mut s = two_lost();
    let ev = s.ingest_detections(t(2.0), &[det("person", person(0.33, 0.5))]);
    assert_eq!(recovered(&ev), vec![SubjectId(1)]);
    assert_eq!(s.get(SubjectId(2)).unwrap().state, TrackState::Lost);
}

#[test]
fn one_subject_is_found_again_by_one_detection_only() {
    // Two boxes within a walk of the one lost subject: the nearer is the
    // subject, the other a newcomer.
    let (mut s, id) = lost_at(0.3);
    let pass = [
        det("person", person(0.55, 0.5)),
        det("person", person(0.42, 0.5)),
    ];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert_eq!(recovered(&ev), vec![id]);
    assert!((cx(&s, id) - 0.42).abs() < 1e-9);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert!((cx(&s, SubjectId(2)) - 0.55).abs() < 1e-9);
}

#[test]
fn two_walkers_are_paired_with_the_least_total_travel() {
    // Both subjects walked to the right. The box at 0.38 is nearer to
    // subject 2 (1.2 widths) than to subject 1 (1.8), but giving it to
    // subject 2 would leave subject 1 a walk of 4.6 widths to the other
    // box. The least total travel pairs each with the box to its right.
    let mut s = two_lost();
    let pass = [
        det("person", person(0.66, 0.5)),
        det("person", person(0.38, 0.5)),
    ];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert_eq!(recovered(&ev).len(), 2);
    assert!(created(&ev).is_empty());
    assert!((cx(&s, SubjectId(1)) - 0.38).abs() < 1e-9);
    assert!((cx(&s, SubjectId(2)) - 0.66).abs() < 1e-9);
}

#[test]
fn a_box_at_another_level_or_of_another_size_is_somebody_else() {
    let others = [
        // Downstage of the lost subject: no vertical overlap.
        person(0.42, 0.8),
        // A head where the body walked to: a third of the height.
        Rect::new(0.40, 0.37, 0.05, 0.1),
        // A box around a group, 3.5 times as wide.
        Rect::new(0.425, 0.35, 0.35, 0.3),
    ];
    for other in others {
        let (mut s, id) = lost_at(0.3);
        let ev = s.ingest_detections(t(1.5), &[det("person", other)]);
        assert_eq!(created(&ev), vec![SubjectId(2)], "{other:?}");
        assert_eq!(s.get(id).unwrap().state, TrackState::Lost, "{other:?}");
    }
    // The same walk at the subject's own level and size is the subject: a
    // little taller and wider, as someone walking towards the camera is.
    let (mut s, id) = lost_at(0.3);
    let nearer = Rect::new(0.36, 0.33, 0.12, 0.36);
    let ev = s.ingest_detections(t(1.5), &[det("person", nearer)]);
    assert_eq!(recovered(&ev), vec![id]);
}

#[test]
fn only_a_subject_that_answers_the_query_is_found_again() {
    // A guitar next to where a person was lost is not that person.
    let (mut s, id) = lost_at(0.3);
    let ev = s.ingest_detections(t(1.5), &[det("guitar", person(0.42, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
    // A prompt the subject answers as an alias finds it again.
    let mut s = store();
    let both = [
        det("person", person(0.3, 0.5)),
        det("singer", person(0.3, 0.5)),
    ];
    s.ingest_detections(t(0.0), &both);
    let id = SubjectId(1);
    assert!(s.record(id).unwrap().answers(&q("singer")));
    s.tick(t(1.0));
    let ev = s.ingest_detections(t(1.5), &[det("singer", person(0.42, 0.5))]);
    assert_eq!(recovered(&ev), vec![id]);
    assert_eq!(s.get(id).unwrap().query, q("person"), "still its primary");
}

#[test]
fn a_subject_prefers_a_detection_of_its_primary_query() {
    // Subject 1 answers "person" (primary) and "singer"; the pass has a
    // "singer" box nearer than the "person" box. Primary queries are
    // paired first, so the subject follows its own prompt and the other
    // box then aliases onto it or is admitted on its own.
    let mut s = store();
    let both = [
        det("person", person(0.3, 0.5)),
        det("singer", person(0.3, 0.5)),
    ];
    s.ingest_detections(t(0.0), &both);
    s.tick(t(1.0));
    let pass = [
        det("singer", person(0.42, 0.5)),
        det("person", person(0.58, 0.5)),
    ];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert_eq!(recovered(&ev), vec![SubjectId(1)]);
    assert!((cx(&s, SubjectId(1)) - 0.58).abs() < 1e-9);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(SubjectId(2)).unwrap().query, q("singer"));
}

#[test]
fn a_hidden_or_orphaned_subject_is_left_alone() {
    // Hidden: the box becomes a new, visible subject instead of vanishing
    // into the hidden one.
    let (mut s, id) = lost_at(0.3);
    s.set_hidden(id, true).unwrap();
    let ev = s.ingest_detections(t(1.5), &[det("person", person(0.42, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
    assert!(!s.record(SubjectId(2)).unwrap().hidden);
    // An orphan (its query was removed while it was on air) matches
    // nothing any more, not even a box right beside where it was lost,
    // which would bring back any other subject on air.
    let (mut s, id) = lost_at(0.3);
    s.set_protected(&HashSet::from([id]));
    s.remove_query(&q("person"));
    assert!(s.record(id).unwrap().orphaned);
    let ev = s.ingest_detections(t(1.5), &[det("person", person(0.38, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
}

/// A wrong answer for a subject on air moves the program shot onto another
/// person, so such a subject gets no walking allowance: a box further than
/// one width from where it was lost is a new subject.
#[test]
fn a_pinned_or_on_air_subject_is_not_given_a_walk() {
    for flag in 0..2 {
        let (mut s, id) = lost_at(0.3);
        if flag == 0 {
            s.set_pinned(id, true).unwrap();
        } else {
            s.set_protected(&HashSet::from([id]));
        }
        // 1.2 widths away: within a walk for an ordinary subject (see
        // `a_walk_on_keeps_one_id_across_passes`), too far for this one.
        let ev = s.ingest_detections(t(1.5), &[det("person", person(0.42, 0.5))]);
        assert_eq!(created(&ev), vec![SubjectId(2)], "flag {flag}");
        assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
    }
}

#[test]
fn a_pinned_or_on_air_subject_is_found_again_beside_where_it_was() {
    let (mut s, id) = lost_at(0.3);
    s.set_pinned(id, true).unwrap();
    s.set_protected(&HashSet::from([id]));
    // 0.9 widths away, with too little overlap to match by it.
    let bbox = person(0.39, 0.5);
    let ev = s.ingest_detections(t(1.5), &[det("person", bbox)]);
    assert_eq!(
        ev,
        vec![
            StoreEvent::Recovered { id },
            StoreEvent::NeedsTrackerStart {
                id,
                bbox,
                pts: t(1.5)
            },
        ]
    );
    let rec = s.record(id).unwrap();
    assert!(rec.is_tracking() && rec.tracker_running && rec.lost_since.is_none());
    assert_eq!(rec.subject.bbox, bbox);
    assert_eq!(rec.last_seen, t(1.5));
}

#[test]
fn a_box_covering_something_else_is_not_the_subject() {
    // The lost subject is a whole person; an object's box of the same
    // query next to it is a different thing.
    let mut s = store();
    s.ingest_detections(t(0.0), &[person_det("person", person(0.3, 0.5))]);
    let id = SubjectId(1);
    s.tick(t(1.0));
    let ev = s.ingest_detections(t(1.5), &[det("person", person(0.42, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().extent, Extent::Person);
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
}

#[test]
fn a_late_result_only_allows_the_slack_of_one_width() {
    // The tracker held the subject until 2 s; it is lost since 3 s. A
    // result computed on the frame at 1.9 s, before it was last seen,
    // credits no walking time.
    let late = |x: f64| {
        let mut s = store();
        s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
        s.ingest_tracks(t(2.0), &[track(SubjectId(1), person(0.3, 0.5))]);
        s.tick(t(3.0));
        assert_eq!(s.record(SubjectId(1)).unwrap().lost_since, Some(t(3.0)));
        s.ingest_detections(t(1.9), &[det("person", person(x, 0.5))])
    };
    assert_eq!(recovered(&late(0.39)), vec![SubjectId(1)], "0.9 widths");
    assert_eq!(created(&late(0.42)), vec![SubjectId(2)], "1.2 widths");
}

#[test]
fn the_reach_grows_with_time_up_to_two_seconds() {
    // Since last seen: 0.5 s reaches 2.5 widths, 1 s reaches 4, and from
    // 2 s on it stays at 7. The box is 0.1 wide, so a width is 0.1.
    let cases = [
        (0.0, 0.09, true),
        (0.0, 0.11, false),
        (0.5, 0.24, true),
        (0.5, 0.26, false),
        (1.0, 0.39, true),
        (1.0, 0.41, false),
        (2.0, 0.69, true),
        (2.0, 0.71, false),
        (3.0, 0.69, true),
        (3.0, 0.71, false),
    ];
    for (elapsed, dx, found) in cases {
        let mut rec = record_at(person(0.15, 0.5));
        rec.subject.state = TrackState::Lost;
        let det = det("person", person(0.15 + dx, 0.5));
        let clean = Clean {
            query: &det.query,
            bbox: det.bbox,
            extent: det.extent,
            score: det.score,
        };
        let widths = travel(&rec, &clean, t(elapsed));
        assert_eq!(widths.is_some(), found, "{elapsed} s, {dx}");
        if let Some(w) = widths {
            assert!((w - dx / 0.1).abs() < 1e-9, "travel is in widths: {w}");
        }
    }
}

/// A record of "person" at `bbox`, last seen at t = 0.
fn record_at(bbox: Rect) -> SubjectRecord {
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", bbox)]);
    s.record(SubjectId(1)).unwrap().clone()
}

#[test]
fn travel_is_measured_in_widths_of_the_wider_box() {
    // The lost box is a sliver at the frame edge; the full body is three
    // of its own widths away but only 1.25 of the body's.
    let mut rec = record_at(Rect::new(0.0, 0.35, 0.04, 0.3));
    rec.subject.state = TrackState::Lost;
    let det = det("person", Rect::new(0.095, 0.35, 0.1, 0.3));
    let clean = Clean {
        query: &det.query,
        bbox: det.bbox,
        extent: det.extent,
        score: det.score,
    };
    let widths = travel(&rec, &clean, t(0.1)).expect("within 1.3 widths");
    assert!((widths - 1.25).abs() < 1e-9, "{widths}");
}

/// `det` as the association phases see it.
fn cleaned(det: &crate::Detection) -> Clean<'_> {
    Clean {
        query: &det.query,
        bbox: det.bbox,
        extent: det.extent,
        score: det.score,
    }
}

#[test]
fn a_box_narrower_than_a_bearer_travels_at_the_bearers_width() {
    // A microphone 0.008 of the frame wide.
    let mic = |x: f64| Rect::new(x, 0.5, 0.008, 0.05);
    let rec = record_at(mic(0.3));
    // Found 0.05 further along a second later: 6.25 of its own widths,
    // more than anything walks in a second, but 2.5 widths of the
    // narrowest bearer.
    let moved = det("person", mic(0.35));
    let widths = travel(&rec, &cleaned(&moved), t(1.0)).expect("a bearer's walk");
    assert!((widths - 0.05 / BEARER_WIDTH).abs() < 1e-9, "{widths}");
    // The reach is that bearer's too: four of its widths after a second,
    // seven after two or more, one at once.
    for (elapsed, dx, found) in [
        (1.0, 0.079, true),
        (1.0, 0.081, false),
        (2.0, 0.139, true),
        (2.0, 0.141, false),
        (9.0, 0.139, true),
        (9.0, 0.141, false),
        (0.0, 0.019, true),
        (0.0, 0.021, false),
    ] {
        let moved = det("person", mic(0.3 + dx));
        let widths = travel(&rec, &cleaned(&moved), t(elapsed));
        assert_eq!(widths.is_some(), found, "{elapsed} s, {dx}");
    }
    // To the left as well as to the right.
    let moved = det("person", mic(0.25));
    assert!(travel(&rec, &cleaned(&moved), t(1.0)).is_some());
    // A box wider than the bearer is measured in its own width, as ever.
    let wide = |x: f64| Rect::new(x, 0.5, 0.05, 0.05);
    let rec = record_at(wide(0.3));
    let moved = det("person", wide(0.4));
    let widths = travel(&rec, &cleaned(&moved), t(1.0)).expect("two widths");
    assert!((widths - 2.0).abs() < 1e-9, "{widths}");
    // And the wider of the two still counts when only one is that small.
    let rec = record_at(mic(0.3));
    let moved = det("person", Rect::new(0.36, 0.5, 0.022, 0.05));
    let widths = travel(&rec, &cleaned(&moved), t(1.0)).expect("three widths");
    assert!((widths - 0.067 / 0.022).abs() < 1e-9, "{widths}");
}

#[test]
fn a_bearers_walk_is_not_given_to_a_subject_on_air_or_pinned() {
    let mic = |x: f64| Rect::new(x, 0.5, 0.008, 0.05);
    for on_air in [true, false] {
        let mut rec = record_at(mic(0.3));
        rec.protected = on_air;
        rec.subject.pinned = !on_air;
        // One bearer's width at once and no more, however long ago.
        let near = det("person", mic(0.319));
        assert!(travel(&rec, &cleaned(&near), t(2.0)).is_some());
        let far = det("person", mic(0.321));
        assert!(travel(&rec, &cleaned(&far), t(2.0)).is_none());
    }
}

#[test]
fn small_things_pass_the_level_gate_within_a_hands_lift() {
    // A box `h` high centred at `cy`.
    let boxed = |cy: f64, h: f64| Rect::new(0.5, cy - h / 2.0, 0.01, h);
    // Overlap decides for boxes of any size, as it always did.
    assert!(same_level(&boxed(0.5, 0.3), &boxed(0.55, 0.3)));
    assert!(!same_level(&boxed(0.5, 0.3), &boxed(0.7, 0.3)));
    assert!(same_level(&boxed(0.5, 0.05), &boxed(0.51, 0.05)));
    // Two boxes no taller than the lift need not overlap: their centres
    // are within it.
    assert!(same_level(&boxed(0.5, 0.05), &boxed(0.57, 0.05)));
    assert!(same_level(&boxed(0.57, 0.05), &boxed(0.5, 0.05)));
    assert!(!same_level(&boxed(0.5, 0.05), &boxed(0.59, 0.05)));
    assert!(!same_level(&boxed(0.59, 0.05), &boxed(0.5, 0.05)));
    // A box taller than the lift is not something in a hand, whichever
    // of the two it is.
    assert!(!same_level(&boxed(0.5, 0.05), &boxed(0.57, 0.1)));
    assert!(!same_level(&boxed(0.57, 0.1), &boxed(0.5, 0.05)));
    assert!(!same_level(&boxed(0.5, 0.1), &boxed(0.62, 0.1)));
    // One more than twice as high as the other is another thing.
    assert!(same_level(&boxed(0.5, 0.04), &boxed(0.56, 0.07)));
    assert!(!same_level(&boxed(0.5, 0.03), &boxed(0.56, 0.07)));
    assert!(!same_level(&boxed(0.56, 0.07), &boxed(0.5, 0.03)));
    // A NaN anywhere fails the gate.
    assert!(!same_level(&boxed(f64::NAN, 0.05), &boxed(0.5, 0.05)));
    assert!(!same_level(&boxed(0.5, 0.05), &boxed(0.5, f64::NAN)));
    assert!(!same_level(&boxed(0.5, f64::NAN), &boxed(0.5, f64::NAN)));
}

#[test]
fn span_overlap_is_measured_against_the_union() {
    assert_eq!(span_iou((0.0, 1.0), (0.0, 1.0)), 1.0);
    assert_eq!(span_iou((0.0, 2.0), (1.0, 3.0)), 1.0 / 3.0);
    assert_eq!(span_iou((0.0, 1.0), (0.5, 1.0)), 0.5);
    // Apart, touching and empty spans share nothing.
    assert_eq!(span_iou((0.0, 1.0), (2.0, 3.0)), 0.0);
    assert_eq!(span_iou((0.0, 1.0), (1.0, 2.0)), 0.0);
    assert_eq!(span_iou((0.5, 0.5), (0.5, 0.5)), 0.0);
    assert_eq!(span_iou((0.5, 0.5), (0.0, 1.0)), 0.0);
}

#[test]
fn identical_inputs_replay_identically() {
    let run = || walk_on(StoreConfig::default()).1;
    assert_eq!(run(), run());
}
