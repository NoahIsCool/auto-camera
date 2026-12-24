//! Things too small for the fast tracker: a subject that only the
//! detector observes moves with the detection that turns up near by, and
//! one that a single look admitted is lost, its slot free, when the next
//! look does not find it.

use std::collections::HashSet;

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{capped, retired_for, scored};
use crate::testkit::*;
use crate::{RetireReason, StoreEvent, SubjectStore};

/// A hand-held microphone's box centred at `(x, y)`: about 10 x 40 px of
/// a 1280 x 720 picture.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// A store with one subject (id 1) on a microphone at `mic(0.5, 0.5)`,
/// admitted at t = 0, whose tracker could not start.
fn held() -> (SubjectStore, SubjectId) {
    let mut s = store();
    let ev = s.ingest_detections(t(0.0), &[det("microphone", mic(0.5, 0.5))]);
    let id = created(&ev)[0];
    s.tracker_failed(id);
    assert!(s.record(id).unwrap().is_untracked());
    (s, id)
}

/// The same, seen a second time where it was at t = 1 s: confirmed.
fn held_twice() -> (SubjectStore, SubjectId) {
    let (mut s, id) = held();
    s.ingest_detections(t(1.0), &[det("microphone", mic(0.5, 0.5))]);
    s.tracker_failed(id);
    assert!(s.record(id).unwrap().confirmed);
    (s, id)
}

#[test]
fn a_thing_too_small_to_follow_moves_with_its_detections() {
    let (mut s, id) = held();
    // A hand moves it by several of its own widths between looks, and up
    // and down: nothing overlaps where it was.
    let path = [(0.53, 0.52), (0.47, 0.47), (0.52, 0.41), (0.45, 0.46)];
    for (i, &(x, y)) in path.iter().enumerate() {
        let now = t(1.0 + i as f64);
        let ev = s.ingest_detections(now, &[det("microphone", mic(x, y))]);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        assert!(ev.contains(&StoreEvent::Updated { id }), "{ev:?}");
        // It jumps there, and the tracker is tried again on the new box.
        let start = StoreEvent::NeedsTrackerStart {
            id,
            bbox: mic(x, y),
            pts: now,
        };
        assert!(ev.contains(&start), "{ev:?}");
        s.tracker_failed(id);
        s.tick(now);
        let rec = s.record(id).unwrap();
        assert_eq!(rec.subject.bbox, mic(x, y));
        assert!(rec.is_tracking() && rec.confirmed);
        assert_eq!((rec.last_seen, rec.last_detected), (now, now));
    }
    assert_eq!(ids(&s), vec![id]);
}

#[test]
fn it_is_followed_no_further_than_its_bearer_walks() {
    // One look later the reach is four widths of the narrowest bearer,
    // 0.08 of the frame; one box of its own kind further is another thing.
    let (mut s, id) = held_twice();
    let ev = s.ingest_detections(t(2.0), &[det("microphone", mic(0.59, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)], "0.09 is out of reach");
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.5));
    let (mut s, id) = held_twice();
    let ev = s.ingest_detections(t(2.0), &[det("microphone", mic(0.575, 0.5))]);
    assert!(created(&ev).is_empty(), "0.075 is within it: {ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.575, 0.5));
    // A look that comes two seconds after the last one allows for two
    // seconds of walking, and no later look for more.
    for (after, x, taken) in [(2.0, 0.63, true), (2.0, 0.65, false), (4.0, 0.65, false)] {
        let (mut s, id) = held_twice();
        let ev = s.ingest_detections(t(1.0 + after), &[det("microphone", mic(x, 0.5))]);
        assert_eq!(created(&ev).is_empty(), taken, "{after} s, {x}");
        assert_eq!(s.record(id).unwrap().subject.bbox == mic(x, 0.5), taken);
    }
}

#[test]
fn nor_higher_or_lower_than_a_hand_lifts_it() {
    // 0.08 of the frame's height up or down is a hand's doing.
    let (mut s, id) = held_twice();
    let ev = s.ingest_detections(t(2.0), &[det("microphone", mic(0.5, 0.425))]);
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.425));
    // More is another thing, on another level of the stage.
    let (mut s, id) = held_twice();
    let ev = s.ingest_detections(t(2.0), &[det("microphone", mic(0.5, 0.41))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.5));
    // So is a box of the same prompt three times as high, however near.
    let (mut s, id) = held_twice();
    let stand = Rect::from_center(Point { x: 0.51, y: 0.5 }, 0.008, 0.17);
    let ev = s.ingest_detections(t(2.0), &[det("microphone", stand)]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.5));
}

#[test]
fn a_subject_found_where_it_was_is_not_taken_along() {
    // The detector finds the microphone where its subject is, and a
    // second one beside it: that is a second microphone.
    let (mut s, id) = held();
    let pass = [
        det("microphone", mic(0.53, 0.5)),
        det("microphone", mic(0.5, 0.5)),
    ];
    let ev = s.ingest_detections(t(1.0), &pass);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.5));
    assert_eq!(s.record(SubjectId(2)).unwrap().subject.bbox, mic(0.53, 0.5));
}

#[test]
fn a_subject_with_a_tracker_is_not_taken_along() {
    // A tracker holds this one where it is; a box beside it is another
    // thing, whatever the detector missed.
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("microphone", mic(0.5, 0.5))]);
    let id = SubjectId(1);
    s.ingest_tracks(t(0.9), &[track(id, mic(0.5, 0.5))]);
    s.tick(t(1.0));
    let ev = s.ingest_detections(t(1.0), &[det("microphone", mic(0.53, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.5));
}

#[test]
fn a_person_without_a_tracker_walks_at_their_own_width() {
    // A whole person whose tracker could not start (a dark frame): wider
    // than any bearer, so the walk is measured in their own widths, four
    // of them a second after the last look.
    for (x, taken) in [(0.68, true), (0.72, false)] {
        let mut s = store();
        let id = SubjectId(1);
        for now in [0.0, 1.0] {
            s.ingest_detections(t(now), &[person_det("person", person(0.3, 0.5))]);
            s.tracker_failed(id);
        }
        let ev = s.ingest_detections(t(2.0), &[person_det("person", person(x, 0.5))]);
        assert_eq!(created(&ev).is_empty(), taken, "{x}");
        assert_eq!((cx(&s, id) - x).abs() < 1e-9, taken, "{x}");
    }
}

#[test]
fn someone_far_away_walking_on_keeps_one_id() {
    // A person at the back of a deep stage, 19 x 72 px of a 1280 x 720
    // picture, walks on at three of their widths a second. No tracker can
    // hold a box that narrow, and no two of their boxes overlap.
    let far = |x: f64| Rect::from_center(Point { x, y: 0.3 }, 0.015, 0.1);
    let mut s = store();
    let ev = s.ingest_detections(t(0.0), &[person_det("person", far(0.1))]);
    let id = created(&ev)[0];
    s.tracker_failed(id);
    for i in 1..=10 {
        let x = 0.1 + 0.045 * f64::from(i);
        let ev = s.ingest_detections(t(f64::from(i)), &[person_det("person", far(x))]);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        s.tracker_failed(id);
        s.tick(t(f64::from(i)));
    }
    assert_eq!(ids(&s), vec![id]);
    assert!((cx(&s, id) - 0.55).abs() < 1e-9);
}

#[test]
fn a_hidden_or_on_air_one_is_not_carried_off() {
    // Hidden: left alone, so the detection is a new, visible subject.
    let (mut s, id) = held_twice();
    s.set_hidden(id, true).unwrap();
    let ev = s.ingest_detections(t(2.0), &[det("microphone", mic(0.53, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.5, 0.5));
    assert!(!s.record(SubjectId(2)).unwrap().hidden);
    // On air or pinned: only a box right beside it (one bearer's width,
    // 0.02) moves the shot.
    for flag in 0..2 {
        for (x, taken) in [(0.515, true), (0.53, false)] {
            let (mut s, id) = held_twice();
            if flag == 0 {
                s.set_pinned(id, true).unwrap();
            } else {
                s.set_protected(&HashSet::from([id]));
            }
            let ev = s.ingest_detections(t(2.0), &[det("microphone", mic(x, 0.5))]);
            assert_eq!(created(&ev).is_empty(), taken, "flag {flag}, {x}");
            assert_eq!(s.record(id).unwrap().subject.bbox == mic(x, 0.5), taken);
        }
    }
}

#[test]
fn one_look_is_lost_by_the_next_that_does_not_find_it() {
    // Admitted by one look, without a tracker, and the next look finds
    // nothing there or near by: it is lost at once, not kept as a box on
    // nothing for as long as a subject seen twice may go unseen.
    let (mut s, id) = held();
    let ev = s.ingest_detections(t(1.0), &[]);
    // No tracker ran, so none is stopped.
    assert_eq!(ev, vec![StoreEvent::Lost { id }]);
    assert_eq!(s.record(id).unwrap().lost_since, Some(t(1.0)));
    assert!(!s.record(id).unwrap().followed);
    // Nothing finds it again: it goes when a subject is no longer
    // expected back.
    assert!(s.tick(t(4.9)).is_empty());
    let ev = s.tick(t(5.0));
    assert_eq!(retired_for(&ev, RetireReason::Unconfirmed), vec![id]);
    assert!(s.is_empty());
    // The thing turned up out of reach: the old subject is lost, and what
    // was found is admitted in the same batch.
    let (mut s, id) = held();
    let ev = s.ingest_detections(t(1.0), &[det("microphone", mic(0.8, 0.5))]);
    assert!(ev.contains(&StoreEvent::Lost { id }), "{ev:?}");
    assert!(retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
}

/// The detector finds a thing at the edge of what it can see on every
/// other pass. Retired by each pass that missed it, it was a new subject
/// every two seconds.
#[test]
fn found_again_where_it_was_a_lost_look_is_the_same_subject() {
    let (mut s, id) = held();
    for pass in 1..=20 {
        let now = t(f64::from(pass));
        let ev = if pass % 2 == 0 {
            s.ingest_detections(now, &[det("microphone", mic(0.5, 0.5))])
        } else {
            s.ingest_detections(now, &[])
        };
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        if pass == 1 {
            assert_eq!(ev, vec![StoreEvent::Lost { id }]);
        }
        if pass == 2 {
            assert_eq!(recovered(&ev), vec![id]);
        }
        s.tracker_failed(id);
        assert!(retired(&s.tick(now)).is_empty());
    }
    // The second look confirmed it: from then on a missed pass does not
    // lose it.
    let rec = s.record(id).unwrap();
    assert!(rec.confirmed && rec.is_tracking());
    assert_eq!(ids(&s), vec![id]);
}

#[test]
fn at_capacity_the_slot_it_leaves_is_the_one_its_thing_needs() {
    // A full store: two microphones on stands and one in a hand, which
    // one look admitted and the next finds across the stage.
    let mut s = capped(3);
    let pass = [
        scored("microphone", mic(0.2, 0.2), 0.62),
        scored("microphone", mic(0.3, 0.2), 0.60),
        scored("microphone", mic(0.5, 0.5), 0.66),
    ];
    let ev = s.ingest_detections(t(0.0), &pass);
    for id in created(&ev) {
        s.tracker_failed(id);
    }
    // Best first: the hand-held one is subject 1.
    let hand = SubjectId(1);
    let mut pass = pass.to_vec();
    pass[2] = scored("microphone", mic(0.9, 0.5), 0.66);
    let ev = s.ingest_detections(t(1.0), &pass);
    // Lost by this look, its slot is free, and its thing takes it.
    assert!(ev.contains(&StoreEvent::Lost { id: hand }), "{ev:?}");
    assert_eq!(retired(&ev), vec![hand]);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![hand]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(ids(&s), vec![SubjectId(2), SubjectId(3), SubjectId(4)]);
}

#[test]
fn seen_twice_it_is_kept_through_missed_passes() {
    let (mut s, id) = held_twice();
    for now in [2.0, 3.0] {
        let ev = s.ingest_detections(t(now), &[]);
        assert!(ev.is_empty(), "{ev:?}");
        s.tick(t(now));
    }
    assert!(s.record(id).unwrap().is_tracking());
    // It is lost only by its own, longer clock.
    let ev = s.tick(t(4.0));
    assert_eq!(ev, vec![StoreEvent::Lost { id }]);
}

#[test]
fn what_else_observes_or_keeps_a_subject_spares_it() {
    // A tracker that runs vouches for a subject seen by one look.
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("microphone", mic(0.5, 0.5))]);
    let ev = s.ingest_detections(t(0.5), &[]);
    assert!(ev.is_empty(), "{ev:?}");
    // The operator's hand does: pinned, on air, hidden, or placed.
    for flag in 0..4 {
        let (mut s, id) = held();
        match flag {
            0 => s.set_pinned(id, true).unwrap(),
            1 => s.set_protected(&HashSet::from([id])),
            2 => s.set_hidden(id, true).unwrap(),
            _ => {
                s.reacquire(id, mic(0.5, 0.5), t(0.5)).unwrap();
                s.tracker_failed(id);
            }
        }
        let ev = s.ingest_detections(t(1.0), &[]);
        assert!(ev.is_empty(), "flag {flag}: {ev:?}");
        assert_eq!(s.get(id).unwrap().state, TrackState::Tracking);
    }
    // A result about an older frame, or the same one, says nothing about
    // a subject admitted since.
    let (mut s, id) = held();
    for now in [0.0, 0.0, 0.0] {
        assert!(s.ingest_detections(t(now), &[]).is_empty());
    }
    let mut late = store();
    late.ingest_detections(t(2.0), &[det("microphone", mic(0.5, 0.5))]);
    late.tracker_failed(id);
    assert!(late.ingest_detections(t(1.0), &[]).is_empty());
    assert_eq!(ids(&s), vec![id]);
    assert_eq!(ids(&late), vec![id]);
}

#[test]
fn the_same_frame_seen_twice_is_one_look() {
    let (mut s, id) = held();
    // A second result about the frame that admitted it finds it there,
    // as it must, and is no second look.
    let ev = s.ingest_detections(t(0.0), &[det("microphone", mic(0.5, 0.5))]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    s.tracker_failed(id);
    assert!(!s.record(id).unwrap().confirmed);
    let ev = s.ingest_detections(t(1.0), &[]);
    assert_eq!(ev, vec![StoreEvent::Lost { id }]);
}

#[test]
fn an_orphan_goes_for_its_query_not_for_want_of_a_second_look() {
    // On air when the operator removed its prompt, it is kept for the
    // shot; taken off air, it is retired by the next frame for that
    // reason, whatever a detector result says in between.
    let (mut s, id) = held();
    s.set_protected(&HashSet::from([id]));
    s.remove_query(&q("microphone"));
    assert!(s.record(id).unwrap().orphaned);
    s.set_protected(&HashSet::new());
    let ev = s.ingest_detections(t(1.0), &[]);
    assert!(ev.is_empty(), "{ev:?}");
    let ev = s.tick(t(1.0));
    assert_eq!(retired_for(&ev, RetireReason::QueryRemoved), vec![id]);
}
