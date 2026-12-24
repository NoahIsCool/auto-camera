//! A leap is not a walk ([`crate::store`], "Two clocks"): a tracker's
//! report that is clear of a person's box, and further off than anyone
//! gets in the time, is refused and the tracker stopped; the detector's
//! next answer brings the person back under their number.
//!
//! The scenes are played as an engine plays them, ten frames a second.
//! They are the stage clips' (2026-12-24): a speaker walks, and their
//! tracker lets go of them for a guitar on a stand that looks like them.

use std::collections::HashSet;

use ac_core::{Rect, SubjectId, TrackState};

use super::stayed_behind::{frame, run};
use crate::associate::leapt;
use crate::testkit::*;
use crate::{StoreEvent, SubjectStore};

/// Where the speaker is on frame `n`: at 0.7, and from frame 10 on
/// walking left at two box widths a second.
fn speaker(n: u32) -> Rect {
    person(0.7 - 0.02 * f64::from(n.max(10) - 10), 0.5)
}

/// The thing that looks like the speaker, far to their right.
fn thing() -> Rect {
    person(0.9, 0.5)
}

/// Ids of the subjects `events` ask a tracker start for.
fn starts(events: &[StoreEvent]) -> Vec<SubjectId> {
    let start = |e: &StoreEvent| match e {
        StoreEvent::NeedsTrackerStart { id, .. } => Some(*id),
        _ => None,
    };
    events.iter().filter_map(start).collect()
}

/// Ids of the subjects `events` ask a tracker stop for.
fn stops(events: &[StoreEvent]) -> Vec<SubjectId> {
    let stop = |e: &StoreEvent| match e {
        StoreEvent::NeedsTrackerStop { id } => Some(*id),
        _ => None,
    };
    events.iter().filter_map(stop).collect()
}

/// A stage with the speaker's subject, found as "person" on frames 0, 10
/// and 20, whose tracker is on them up to frame 21 and reports the
/// thing's place from frame 22 up to frame `end`. Returns the store, the
/// subject and what the store reported on the frames from 22 on.
fn left_for_the_thing(end: u32) -> (SubjectStore, SubjectId, Vec<StoreEvent>) {
    let mut s = store();
    let found = |n: u32| [person_det("person", speaker(n))];
    let id = created(&s.ingest_detections(frame(0), &found(0)))[0];
    let held = |n: u32| vec![track(id, if n <= 21 { speaker(n) } else { thing() })];
    run(&mut s, 1..=10, held);
    s.ingest_detections(frame(10), &found(10));
    run(&mut s, 11..=20, held);
    s.ingest_detections(frame(20), &found(20));
    run(&mut s, 21..=21, held);
    let events = run(&mut s, 22..=end, held);
    (s, id, events)
}

/// What must hold once an answer has brought the speaker's subject `id`
/// back to `at`: no other subject was made, it is the one subject there
/// is, it is on the speaker, and `events` restart its tracker there.
fn assert_back(s: &SubjectStore, events: &[StoreEvent], id: SubjectId, at: Rect) {
    assert!(created(events).is_empty(), "{events:?}");
    assert_eq!(starts(events), [id], "{events:?}");
    assert_eq!(ids(s), [id]);
    assert_eq!(s.get(id).unwrap().bbox, at);
    assert!(!s.record(id).unwrap().is_untracked());
}

#[test]
fn a_leap_is_clear_of_the_box_and_beyond_a_walk() {
    let was = person(0.5, 0.5);
    // A width and a half in a tenth of a second.
    assert!(leapt(&was, &person(0.65, 0.5), 0.1));
    // The same in the same frame, and upwards.
    assert!(leapt(&was, &person(0.65, 0.5), 0.0));
    assert!(leapt(&was, &person(0.5, 0.1), 0.1));
    // Not while the boxes overlap, however little and however fast.
    assert!(!leapt(&was, &person(0.59, 0.5), 0.0));
    assert!(!leapt(&was, &was, 0.0));
    // Not at twice a walk, six widths a second, and beyond that it is.
    assert!(!leapt(&was, &person(0.79, 0.5), 0.5));
    assert!(leapt(&was, &person(0.81, 0.5), 0.5));
    // The wider box is the measure, and a clock that ran back is no time.
    let wide = Rect::from_center(person(0.7, 0.5).center(), 0.2, 0.3);
    assert!(!leapt(&was, &wide, 0.2));
    assert!(leapt(&was, &wide, 0.15));
    assert!(leapt(&was, &person(0.65, 0.5), -1.0));
    // A box that is no box leaps nowhere.
    assert!(!leapt(&was, &Rect::new(f64::NAN, 0.3, 0.1, 0.3), 0.0));
}

/// The fault itself. The store does not go with the tracker: the report
/// is refused, the tracker is asked to stop, once, and the subject stays
/// on the speaker's last believed box, observed by the detector alone.
#[test]
fn a_leap_is_refused_and_the_tracker_stopped() {
    let (mut s, id, ev) = left_for_the_thing(26);
    assert_eq!(stops(&ev), [id], "{ev:?}");
    assert!(!ev.contains(&StoreEvent::Updated { id }), "{ev:?}");
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.bbox, speaker(21));
    assert_eq!(rec.subject.state, TrackState::Tracking);
    assert!(rec.is_untracked());
    assert_eq!(rec.last_seen, frame(21));
    // The detector has its three seconds to find the speaker again.
    let ev = run(&mut s, 27..=50, |_| vec![track(id, thing())]);
    assert!(ev.is_empty(), "{ev:?}");
    let ev = run(&mut s, 51..=51, |_| Vec::new());
    assert_eq!(ev, [StoreEvent::Lost { id }]);
}

/// Four times in ten minutes on the stage clips: the tracker leaves a
/// moment after the frame the detector is looking at, and the answer
/// arrives later. The answer is the subject's, and restarts its tracker
/// on the speaker.
#[test]
fn the_answer_about_a_frame_before_the_leap_restarts_the_tracker() {
    let (mut s, id, _) = left_for_the_thing(26);
    // The speaker has walked two widths since the look before.
    assert_eq!(speaker(20).iou(&speaker(10)), 0.0);
    let ev = s.ingest_detections(frame(21), &[person_det("person", speaker(21))]);
    assert_back(&s, &ev, id, speaker(21));
    assert_eq!(s.record(id).unwrap().last_detected, frame(21));
}

/// Eight times in ten minutes: the next look is about a frame after the
/// leap, and finds the speaker further on. The subject is where they
/// left it, and moves at their pace for a second: the look finds them
/// where they would be.
#[test]
fn the_look_after_a_leap_finds_a_speaker_who_walked_on() {
    let (mut s, id, _) = left_for_the_thing(34);
    assert_eq!(speaker(30).iou(&speaker(21)), 0.0);
    let ev = s.ingest_detections(frame(30), &[person_det("person", speaker(30))]);
    assert_back(&s, &ev, id, speaker(30));
}

/// And when they turned on their heel at the leap, they are a walk from
/// where the tracker let go of them, in the time since: that is their
/// subject, as it would be had the tracker fallen silent.
#[test]
fn the_look_after_a_leap_finds_a_speaker_who_turned_back() {
    let (mut s, id, _) = left_for_the_thing(34);
    // Right again from frame 21 on, at the same pace.
    let back = person(speaker(21).center().x + 0.18, 0.5);
    let rec = s.record(id).unwrap();
    assert_eq!(rec.evidence(&back, frame(30)), (0.0, 0.0));
    let ev = s.ingest_detections(frame(30), &[person_det("person", back)]);
    assert_back(&s, &ev, id, back);
}

/// A shot that is on air does not fly to the guitar either: its box
/// holds, and the operator's subject is the speaker's still when the
/// answer comes.
#[test]
fn a_leap_does_not_move_the_shot_that_is_on_air() {
    let mut s = store();
    let id = created(&s.ingest_detections(frame(0), &[person_det("person", speaker(0))]))[0];
    s.set_protected(&HashSet::from([id]));
    let ev = run(&mut s, 1..=5, |n| {
        vec![track(id, if n <= 3 { speaker(n) } else { thing() })]
    });
    assert_eq!(stops(&ev), [id], "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, speaker(3));
    let ev = s.ingest_detections(frame(5), &[person_det("person", speaker(5))]);
    assert_back(&s, &ev, id, speaker(5));
}

/// Walking is not leaping, at any pace a person has: three widths a
/// second, frame by frame, and a width and a half in one step after the
/// tracker was unsure for half a second. Nor is running at five.
#[test]
fn a_person_who_walks_is_followed() {
    let mut s = store();
    let id = created(&s.ingest_detections(frame(0), &[person_det("person", speaker(0))]))[0];
    let fast = |n: u32| person(0.7 - 0.03 * f64::from(n), 0.5);
    let ev = run(&mut s, 1..=10, |n| vec![track(id, fast(n))]);
    assert!(stops(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, fast(10));
    // Five frames without a confident report, then one a width and a
    // half on.
    let ev = run(&mut s, 11..=15, |n| match n {
        15 => vec![track(id, fast(15))],
        _ => Vec::new(),
    });
    assert_eq!(fast(15).iou(&fast(10)), 0.0);
    assert!(stops(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, fast(15));
    // Three frames unsure, then a width and a half on: five a second.
    let ran = person(fast(15).center().x - 0.15, 0.5);
    let ev = run(&mut s, 16..=18, |n| match n {
        18 => vec![track(id, ran)],
        _ => Vec::new(),
    });
    assert!(stops(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, ran);
}

/// A tracker restarted on an old frame reports next from where the
/// person is by now. That is far from the answer's box, and no leap: the
/// answer was that old.
#[test]
fn the_first_report_after_a_late_restart_is_believed() {
    let (mut s, id, _) = left_for_the_thing(26);
    let ev = s.ingest_detections(frame(21), &[person_det("person", speaker(21))]);
    assert_eq!(starts(&ev), [id]);
    // Restarted on frame 21, the tracker is on them on frame 27.
    assert_eq!(speaker(27).iou(&speaker(21)), 0.0);
    let ev = run(&mut s, 27..=27, |n| vec![track(id, speaker(n))]);
    assert!(stops(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, speaker(27));
}

/// The time a report had is the time since the box before it, and that
/// box is the answer's when a tracker was restarted: here the old
/// tracker reported until a moment ago, on a box so much smaller than
/// the detector's that the late answer restarts it. Its first report, a
/// width on from the answer's box, comes a frame after the old
/// tracker's last, and nine after the answer's frame.
#[test]
fn a_restart_is_measured_from_the_answers_frame() {
    let mut s = store();
    let found = |n: u32| {
        let at = speaker(n).center();
        [person_det("person", Rect::from_center(at, 0.16, 0.45))]
    };
    let id = created(&s.ingest_detections(frame(0), &found(0)))[0];
    let held = |n: u32| vec![track(id, speaker(n))];
    run(&mut s, 1..=10, held);
    s.ingest_detections(frame(10), &found(10));
    run(&mut s, 11..=29, held);
    assert_eq!(s.record(id).unwrap().last_seen, frame(29));
    // The look at frame 21 is answered on frame 29.
    let ev = s.ingest_detections(frame(21), &found(21));
    assert_eq!(starts(&ev), [id], "{ev:?}");
    let now = found(30)[0].bbox;
    assert_eq!(now.iou(&found(21)[0].bbox), 0.0);
    let ev = run(&mut s, 30..=30, |_| vec![track(id, now)]);
    assert!(stops(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, now);
}

/// What a hand holds moves as fast as the hand: a microphone that is
/// clear of its own small box from one frame to the next is followed.
#[test]
fn a_thing_in_a_hand_is_followed_wherever_it_goes() {
    let mic = |n: u32| Rect::new(0.4 + 0.03 * f64::from(n), 0.5, 0.012, 0.05);
    let mut s = store();
    let id = created(&s.ingest_detections(frame(0), &[det("microphone", mic(0))]))[0];
    let ev = run(&mut s, 1..=5, |n| vec![track(id, mic(n))]);
    assert_eq!(mic(1).iou(&mic(0)), 0.0);
    assert!(stops(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(id).unwrap().bbox, mic(5));
}
