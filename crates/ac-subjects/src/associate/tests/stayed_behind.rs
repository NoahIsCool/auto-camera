//! A fast tracker that stayed behind: it reports a box that its
//! subject's thing has left, and what the detector finds right beside
//! that box takes the subject along
//! ([`crate::associate::reidentify`], "A tracker that stayed behind").
//!
//! The scenes here are played as an engine plays them: ten frames a
//! second, every tracker reporting on each, and the detector answering
//! about a frame some frames back.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::time::Duration;

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{body, capped, retired_for, scored};
use crate::testkit::*;
use crate::{RetireReason, StoreConfig, StoreEvent, SubjectStore, TrackObservation};

/// The PTS of frame `n` of a source that delivers ten a second.
pub(super) fn frame(n: u32) -> Duration {
    ms(100 * u64::from(n))
}

/// The engine's part on each of `frames`: the trackers report the boxes
/// `held` gives for the frame, and time passes. Returns what the store
/// reported.
pub(super) fn run(
    s: &mut SubjectStore,
    frames: RangeInclusive<u32>,
    held: impl Fn(u32) -> Vec<TrackObservation>,
) -> Vec<StoreEvent> {
    let mut events = Vec::new();
    for n in frames {
        events.extend(s.ingest_tracks(frame(n), &held(n)));
        events.extend(s.tick(frame(n)));
    }
    events
}

/// The tracker starts the store asked for in `events`.
fn starts(events: &[StoreEvent]) -> Vec<&StoreEvent> {
    let start = |e: &&StoreEvent| matches!(e, StoreEvent::NeedsTrackerStart { .. });
    events.iter().filter(start).collect()
}

/// A store with one subject (id 1) of "person" at `person(0.5, 0.5)`,
/// found on frame 0, whose tracker has reported that box on every frame
/// up to frame 13.
fn held_in_place() -> (SubjectStore, SubjectId) {
    let mut s = store();
    let ev = s.ingest_detections(frame(0), &[det("person", person(0.5, 0.5))]);
    let id = created(&ev)[0];
    run(&mut s, 1..=13, |_| vec![track(id, person(0.5, 0.5))]);
    assert_eq!(s.record(id).unwrap().last_seen, frame(13));
    (s, id)
}

/// Where the speaker of [`turned`] is on frame `n`: at the middle of the
/// stage until frame 10, then walking right at two thirds of a box width
/// a second.
fn speaker(n: u32) -> Rect {
    person(0.5 + 0.0066 * f64::from(n.saturating_sub(10)), 0.5)
}

/// A speaker (subject 1) and a picture on the screen that their prompt
/// also finds (subject 2), in a store with two slots. On frame 10 the
/// speaker turns and walks on; the tracker keeps the piece of stage where
/// they turned, and reports it until the store asks for a new start. The
/// detector looks at every tenth frame and answers three frames later.
/// Returns the store after frame 43 and what it reported from the first
/// frame on.
fn turned(config: StoreConfig) -> (SubjectStore, Vec<StoreEvent>) {
    let mut s = store_with(StoreConfig {
        max_subjects: 2,
        min_score: 0.15,
        ..config
    });
    let screen = person(0.1, 0.5);
    let pass = |n: u32| {
        [
            body("speaker", speaker(n), 0.25),
            body("speaker", screen, 0.19),
        ]
    };
    let ev = s.ingest_detections(frame(0), &pass(0));
    assert_eq!(created(&ev), vec![SubjectId(1), SubjectId(2)]);
    // The trackers that follow the speaker, and the one that stays.
    let (mut on, mut stayed) = (vec![SubjectId(1)], None);
    let mut log = Vec::new();
    for n in 1..=43 {
        if n == 11 {
            stayed = on.pop();
        }
        let mut tracks = vec![track(SubjectId(2), screen)];
        tracks.extend(on.iter().map(|&id| track(id, speaker(n))));
        tracks.extend(stayed.map(|id| track(id, speaker(10))));
        log.extend(s.ingest_tracks(frame(n), &tracks));
        log.extend(s.tick(frame(n)));
        if n % 10 != 3 {
            continue;
        }
        let ev = s.ingest_detections(frame(n - 3), &pass(n - 3));
        // Whatever the store starts a tracker on here is the speaker.
        for e in &ev {
            if let StoreEvent::NeedsTrackerStart { id, .. } = e {
                stayed = stayed.filter(|was| was != id);
                on.push(*id);
            }
        }
        log.extend(ev);
    }
    (s, log)
}

#[test]
fn the_speaker_whose_tracker_stayed_where_they_turned_keeps_their_subject() {
    let (s, log) = turned(StoreConfig::default());
    // The first look after the turn finds the speaker two thirds of a
    // width from the tracker's box: a fifth of an overlap, which matches
    // nothing. It takes the subject along and restarts the tracker
    // there; every look after that finds it by overlap.
    assert!((speaker(20).iou(&speaker(10)) - 0.2).abs() < 0.01);
    let restart = StoreEvent::NeedsTrackerStart {
        id: SubjectId(1),
        bbox: speaker(20),
        pts: frame(20),
    };
    assert_eq!(starts(&log), vec![&restart], "{log:?}");
    // It never was lost, and nobody's slot was touched.
    assert!(recovered(&log).is_empty() && created(&log).is_empty());
    assert!(retired(&log).is_empty(), "{log:?}");
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
    let on_them = s.record(SubjectId(1)).unwrap();
    assert_eq!(on_them.subject.bbox, speaker(43));
    assert_eq!(on_them.last_detected, frame(40));
}

/// What the rule is for. A tracker held the speaker's subject, so the
/// speaker's box was left over; one look later it was a thing the store
/// knew, and took the picture's slot: two subjects for one speaker, the
/// first one on an empty piece of stage.
#[test]
fn without_it_the_speaker_gets_a_second_subject_in_somebody_elses_slot() {
    let (s, log) = turned(StoreConfig {
        reidentify_within: Duration::ZERO,
        ..StoreConfig::default()
    });
    assert_eq!(created(&log), vec![SubjectId(3)], "{log:?}");
    assert_eq!(
        retired_for(&log, RetireReason::Displaced),
        vec![SubjectId(2)]
    );
    let stuck = s.record(SubjectId(1)).unwrap();
    assert!(stuck.is_tracking());
    assert_eq!(stuck.subject.bbox, speaker(10));
    assert_eq!(stuck.last_detected, frame(10));
}

/// A hand-held microphone's box centred at `(x, y)`: four pixels wide at
/// the tracker's working size, the narrowest it starts on.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.011, 0.032)
}

/// The microphone of the test below on frame `n`: carried slowly to the
/// right.
fn carried(n: u32) -> Rect {
    mic(0.3 + 0.0012 * f64::from(n), 0.4)
}

#[test]
fn the_microphone_whose_tracker_slid_onto_the_hand_keeps_its_subject() {
    let mut s = capped(2);
    let id = SubjectId(1);
    let ev = s.ingest_detections(frame(0), &[det("microphone", carried(0))]);
    assert_eq!(created(&ev), vec![id]);
    // Within three frames of every start the tracker is on the hand, a
    // little to the side of the microphone and well below it, and
    // follows that.
    let hand = |n: u32| {
        let on_it = carried(n).center();
        mic(on_it.x + 0.004, on_it.y + 0.04)
    };
    let mut started = 0;
    for n in 1..=43 {
        let own = if n < started + 3 { carried(n) } else { hand(n) };
        let ev = run(&mut s, n..=n, |_| vec![track(id, own)]);
        assert!(
            ev.iter().all(|e| *e == StoreEvent::Updated { id }),
            "{ev:?}"
        );
        if n % 10 != 3 || n < 10 {
            continue;
        }
        // The look finds the microphone where it is: no overlap with
        // the tracker's box, and too far from where the look before
        // found it to be that place.
        let seen = n - 3;
        let ev = s.ingest_detections(frame(seen), &[det("microphone", carried(seen))]);
        let restart = StoreEvent::NeedsTrackerStart {
            id,
            bbox: carried(seen),
            pts: frame(seen),
        };
        assert_eq!(ev, vec![StoreEvent::Updated { id }, restart], "look {seen}");
        assert_eq!(s.get(id).unwrap().bbox, carried(seen));
        started = n;
    }
    assert_eq!(ids(&s), vec![id]);
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
}

#[test]
fn only_a_box_within_a_width_of_the_trackers_is_the_subject() {
    for (aside, theirs) in [(0.09, true), (-0.09, true), (0.11, false), (-0.11, false)] {
        let (mut s, id) = held_in_place();
        let found = person(0.5 + aside, 0.5);
        let ev = s.ingest_detections(frame(10), &[det("person", found)]);
        let rec = s.record(id).unwrap();
        if theirs {
            // The subject goes there and stays tracking: nothing is
            // found again, because nothing was lost.
            let restart = StoreEvent::NeedsTrackerStart {
                id,
                bbox: found,
                pts: frame(10),
            };
            assert_eq!(ev, vec![StoreEvent::Updated { id }, restart], "{aside}");
            assert_eq!(rec.subject.bbox, found);
            assert_eq!(rec.last_detected, frame(10));
            assert!(rec.confirmed && rec.tracker_running);
        } else {
            // Further off it is somebody else, as it always was.
            assert_eq!(created(&ev), vec![SubjectId(2)], "{aside}");
            assert_eq!(rec.subject.bbox, person(0.5, 0.5));
            assert_eq!(rec.last_detected, frame(0));
            assert_eq!(s.get(SubjectId(2)).unwrap().bbox, found);
        }
    }
}

/// The detector's answer is some frames old, and a tracker that follows
/// something has moved on since. Which box is beside the subject is
/// measured on the frame the answer is about.
#[test]
fn the_width_is_measured_from_where_the_tracker_had_it_on_the_looks_frame() {
    // The tracker follows something to the right at two widths a second:
    // on frame 10 it was at 0.5, by frame 14 it is at 0.58.
    let moving = |n: u32| person(0.3 + 0.02 * f64::from(n), 0.5);
    let scene = |found: Rect| {
        let mut s = store();
        s.ingest_detections(frame(0), &[det("person", moving(0))]);
        run(&mut s, 1..=14, |n| vec![track(SubjectId(1), moving(n))]);
        let ev = s.ingest_detections(frame(10), &[det("person", found)]);
        (s, ev)
    };
    // 0.8 widths behind where it was on frame 10, and 1.6 behind where
    // it is now: beside it.
    let behind = person(0.42, 0.5);
    let (s, ev) = scene(behind);
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, behind);
    // 0.8 widths ahead of where it is now, and 1.6 ahead of where it
    // was on frame 10: somebody else.
    let ahead = person(0.66, 0.5);
    let (s, ev) = scene(ahead);
    assert_eq!(created(&ev), vec![SubjectId(2)], "{ev:?}");
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, moving(14));
}

#[test]
fn what_stood_beside_a_held_subject_all_along_is_not_it() {
    // One slot. Somebody stands 0.9 widths from the singer, found by
    // every look and never given a subject.
    let mut s = capped(1);
    let (singer, other) = (person(0.5, 0.5), person(0.59, 0.5));
    let both = [scored("person", singer, 0.9), scored("person", other, 0.8)];
    let id = SubjectId(1);
    let ev = s.ingest_detections(frame(0), &both);
    assert_eq!(created(&ev), vec![id]);
    run(&mut s, 1..=13, |_| vec![track(id, singer)]);
    s.ingest_detections(frame(10), &both);
    run(&mut s, 14..=23, |_| vec![track(id, singer)]);
    assert_eq!(s.bystanders.len(), 1);
    // A look misses the singer. The other one is within a width of
    // their box, of their prompt, level and size: and had stood there
    // when the detector last found the singer.
    let ev = s.ingest_detections(frame(20), &both[1..]);
    assert!(ev.is_empty(), "{ev:?}");
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.bbox, singer);
    assert_eq!(rec.last_detected, frame(10));
}

#[test]
fn a_subject_the_look_found_stays_where_it_is() {
    for other_first in [true, false] {
        let (mut s, id) = held_in_place();
        // Someone turns up 0.9 widths from a subject that the same look
        // finds in its box. The order of the two boxes does not matter.
        let mut pass = vec![
            det("person", person(0.5, 0.5)),
            det("person", person(0.59, 0.5)),
        ];
        if other_first {
            pass.reverse();
        }
        let ev = s.ingest_detections(frame(10), &pass);
        assert_eq!(created(&ev), vec![SubjectId(2)], "{ev:?}");
        assert!(starts(&ev).iter().all(|e| e.subject() == SubjectId(2)));
        assert_eq!(s.get(id).unwrap().bbox, person(0.5, 0.5));
        assert_eq!(s.get(SubjectId(2)).unwrap().bbox, person(0.59, 0.5));
    }
}

#[test]
fn a_hidden_or_orphaned_subject_is_left_with_its_tracker() {
    let beside = [det("person", person(0.59, 0.5))];
    // Hidden: what turns up beside it is a new, visible subject.
    let (mut s, id) = held_in_place();
    s.set_hidden(id, true).unwrap();
    let ev = s.ingest_detections(frame(10), &beside);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().bbox, person(0.5, 0.5));
    assert!(!s.record(SubjectId(2)).unwrap().hidden);
    // An orphan (its query was removed while it was on air) goes with
    // nothing any more.
    let (mut s, id) = held_in_place();
    s.set_protected(&HashSet::from([id]));
    s.remove_query(&q("person"));
    assert!(s.record(id).unwrap().orphaned);
    let ev = s.ingest_detections(frame(10), &beside);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().bbox, person(0.5, 0.5));
}

/// A subject on air or pinned is the one whose shot matters most when
/// its tracker stays behind: the program would show an empty piece of
/// stage. It goes along like any other, within the same one width.
#[test]
fn on_air_or_pinned_the_subject_goes_with_them_one_step_aside() {
    for on_air in [true, false] {
        for (aside, theirs) in [(0.08, true), (0.11, false)] {
            let (mut s, id) = held_in_place();
            if on_air {
                s.set_protected(&HashSet::from([id]));
            } else {
                s.set_pinned(id, true).unwrap();
            }
            let found = person(0.5 + aside, 0.5);
            let ev = s.ingest_detections(frame(10), &[det("person", found)]);
            assert_eq!(created(&ev).is_empty(), theirs, "{on_air} {aside}: {ev:?}");
            assert!(recovered(&ev).is_empty());
            let at = if theirs { found } else { person(0.5, 0.5) };
            assert_eq!(s.get(id).unwrap().bbox, at);
            assert_eq!(s.get(id).unwrap().state, TrackState::Tracking);
        }
    }
}

#[test]
fn a_result_no_newer_than_the_subjects_last_box_moves_nothing() {
    let beside = [det("person", person(0.59, 0.5))];
    // The look about frame 10 found the subject. A result about that
    // frame or an older one, coming in after it, says nothing about
    // where the subject went since.
    for late in [10, 5] {
        let (mut s, id) = held_in_place();
        s.ingest_detections(frame(10), &[det("person", person(0.5, 0.5))]);
        let ev = s.ingest_detections(frame(late), &beside);
        assert_eq!(created(&ev), vec![SubjectId(2)], "{late}");
        assert_eq!(s.get(id).unwrap().bbox, person(0.5, 0.5));
    }
    // Nor does a result about a frame before the one the operator put
    // the subject's box on.
    let (mut s, id) = held_in_place();
    s.reacquire(id, person(0.5, 0.5), frame(12)).unwrap();
    let ev = s.ingest_detections(frame(10), &beside);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().bbox, person(0.5, 0.5));
    // A look at a later frame is news again.
    let (mut s, id) = held_in_place();
    s.reacquire(id, person(0.5, 0.5), frame(12)).unwrap();
    run(&mut s, 14..=23, |_| vec![track(id, person(0.5, 0.5))]);
    let ev = s.ingest_detections(frame(20), &beside);
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, person(0.59, 0.5));
}

/// A tracker that has fallen silent saw its subject that long ago, and
/// the subject is within a walk of the last box it reported, as it will
/// be once the second is over and the subject is lost.
#[test]
fn a_silent_trackers_subject_is_within_a_walk_of_its_last_box() {
    // The tracker reports up to frame 15, where it has the subject at
    // 0.5 after `step` to the right on every frame, and then says
    // nothing. Returns whether the look at frame 19, 0.4 s later, takes
    // the subject along to a box `aside` of there.
    let scene = |pinned: bool, step: f64, aside: f64| {
        let moving = |n: u32| person(0.5 - step * f64::from(15 - n), 0.5);
        let mut s = store();
        let id = SubjectId(1);
        s.ingest_detections(frame(0), &[det("person", moving(0))]);
        s.set_pinned(id, pinned).unwrap();
        run(&mut s, 1..=15, |n| vec![track(id, moving(n))]);
        run(&mut s, 16..=19, |_| Vec::new());
        assert!(s.record(id).unwrap().is_tracking());
        let found = person(0.5 + aside, 0.5);
        let ev = s.ingest_detections(frame(19), &[det("person", found)]);
        assert!(recovered(&ev).is_empty(), "it was not lost: {ev:?}");
        let theirs = created(&ev).is_empty();
        let at = if theirs { found } else { moving(15) };
        assert_eq!(s.get(id).unwrap().bbox, at, "{aside}");
        theirs
    };
    // It walked at two widths a second. The look reaches 1 + 3 x 0.4 =
    // 2.2 widths from its last box: to either side, with no guess at
    // where it went on to.
    for (aside, theirs) in [(-0.21, true), (0.21, true), (-0.23, false), (0.23, false)] {
        assert_eq!(scene(false, 0.02, aside), theirs, "{aside}");
    }
    // Pinned (or on air) it is given no walk, silent or not.
    for (aside, theirs) in [(-0.09, true), (0.09, true), (-0.11, false), (0.11, false)] {
        assert_eq!(scene(true, 0.0, aside), theirs, "pinned, {aside}");
    }
}
