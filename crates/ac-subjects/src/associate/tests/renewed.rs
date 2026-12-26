//! A tracker that has let go of its subject is started again by the look
//! that finds the subject ([`crate::associate`], "A matched detection is
//! authoritative"): at the look's box and on the look's frame, whether
//! that frame is one of the silence or one before it, for a subject on
//! air or pinned like any other, and never when the tracker is sure.

use ac_core::{Rect, SubjectId};

use super::stayed_behind::{frame, run};
use crate::testkit::*;
use crate::{StoreEvent, SubjectStore, TrackObservation};

/// The subject of every scene.
const ID: SubjectId = SubjectId(1);

/// The last frame before a scene's look arrives.
const NOW: u32 = 25;

/// Where the walker of [`walked`] is on frame `n`: found at 0.3, a
/// fifth of a box width further right on every frame.
fn walker(n: u32) -> f64 {
    0.3 + 0.02 * f64::from(n)
}

/// A report on the subject at `bbox` that the tracker does not vouch
/// for.
fn unsure(bbox: Rect) -> TrackObservation {
    (ID, bbox, 0.3).into()
}

/// The start the store asks for when a look about frame `n` renews the
/// subject at `bbox`.
fn start(bbox: Rect, n: u32) -> StoreEvent {
    StoreEvent::NeedsTrackerStart {
        id: ID,
        bbox,
        pts: frame(n),
    }
}

/// A person found at 0.5 on frame 0 who stands there. The tracker holds
/// them up to frame `held` and is unsure of them from then to [`NOW`]
/// (less than the second after which the subject would be lost: frames
/// are a tenth of a second apart).
fn stood(held: u32) -> SubjectStore {
    let mut s = store();
    let here = person(0.5, 0.5);
    let ev = s.ingest_detections(frame(0), &[det("person", here)]);
    assert_eq!(created(&ev), vec![ID]);
    run(&mut s, 1..=held, |_| vec![track(ID, here)]);
    let ev = run(&mut s, held + 1..=NOW, |_| vec![unsure(here)]);
    assert!(ev.is_empty(), "{ev:?}");
    s
}

/// A person found at 0.3 on frame 0 who walks right. The tracker follows
/// them up to frame `held`, and from then to [`NOW`] says what `after`
/// gives for the frame.
fn walked(held: u32, after: impl Fn(u32) -> TrackObservation) -> SubjectStore {
    let mut s = store();
    let ev = s.ingest_detections(frame(0), &[det("person", person(walker(0), 0.5))]);
    assert_eq!(created(&ev), vec![ID]);
    run(&mut s, 1..=held, |n| {
        vec![track(ID, person(walker(n), 0.5))]
    });
    run(&mut s, held + 1..=NOW, |n| vec![after(n)]);
    assert!(s.record(ID).unwrap().is_tracking());
    s
}

#[test]
fn a_look_that_finds_the_subject_starts_a_tracker_that_let_go_again() {
    // Unsure since frame 21. The look about frame 22 finds the person in
    // their box: the same subject, and a new picture for its tracker.
    let mut s = stood(20);
    let here = person(0.5, 0.5);
    let ev = s.ingest_detections(frame(22), &[det("person", here)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }, start(here, 22)]);
    assert_eq!(ids(&s), vec![ID]);
    let rec = s.record(ID).unwrap();
    assert!(rec.is_tracking() && rec.tracker_running);
    assert_eq!(rec.subject.bbox, here);
    // The tracker holds the subject again, and the box follows.
    let ev = run(&mut s, 26..=26, |_| vec![track(ID, person(0.51, 0.5))]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }]);
    assert_eq!(s.get(ID).unwrap().bbox, person(0.51, 0.5));
}

#[test]
fn a_look_about_a_frame_before_the_tracker_let_go_starts_it_there() {
    // Followed to frame 18, unsure since. The look is about frame 12,
    // when the tracker still had the walker: it is started on that frame,
    // from where it can walk to the present with a new picture.
    let mut s = walked(18, |_| unsure(person(walker(18), 0.5)));
    let seen = person(walker(12), 0.5);
    let ev = s.ingest_detections(frame(12), &[det("person", seen)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }, start(seen, 12)]);
    assert_eq!(ids(&s), vec![ID]);
    assert_eq!(s.get(ID).unwrap().bbox, seen);
    // What the restarted tracker reports for the present moves the box.
    let now = person(walker(26), 0.5);
    let ev = run(&mut s, 26..=26, |_| vec![track(ID, now)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }]);
    assert_eq!(s.get(ID).unwrap().bbox, now);
}

#[test]
fn a_look_before_a_stay_starts_the_tracker_that_took_the_stay_back() {
    // The tracker follows the walker to frame 12, stands by that place
    // up to frame 22 while they walk on, and then takes it back from
    // frame 13 on. The look about frame 11 finds the walker where the
    // tracker had them then.
    let stayed = person(walker(12), 0.5);
    let after = |n: u32| match n {
        13..=22 => track(ID, stayed),
        _ => TrackObservation {
            unsure_since: Some(frame(13)),
            ..unsure(stayed)
        },
    };
    let mut s = walked(12, after);
    let seen = person(walker(11), 0.5);
    let ev = s.ingest_detections(frame(11), &[det("person", seen)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }, start(seen, 11)]);
    assert_eq!(ids(&s), vec![ID]);
}

#[test]
fn a_tracker_that_is_sure_is_left_alone() {
    // Held on every frame: the look bears the box out and nothing more.
    let mut s = stood(NOW);
    let here = person(0.5, 0.5);
    let ev = s.ingest_detections(frame(22), &[det("person", here)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }]);
    // Unsure from frame 16 to 20 and sure again: it found the subject by
    // itself, and a look about either time leaves it alone.
    for looked in [18, 22] {
        let mut s = store();
        s.ingest_detections(frame(0), &[det("person", here)]);
        run(&mut s, 1..=NOW, |n| match n {
            16..=20 => vec![unsure(here)],
            _ => vec![track(ID, here)],
        });
        let ev = s.ingest_detections(frame(looked), &[det("person", here)]);
        assert_eq!(ev, vec![StoreEvent::Updated { id: ID }], "frame {looked}");
    }
}

#[test]
fn a_subject_on_air_or_pinned_is_given_a_new_picture_as_well() {
    // Nothing changes hands: it is the subject's own box that the look
    // found.
    let here = person(0.5, 0.5);
    let mut s = stood(20);
    s.set_pinned(ID, true).unwrap();
    let ev = s.ingest_detections(frame(22), &[det("person", here)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }, start(here, 22)]);
    let mut s = stood(20);
    s.set_protected(&[ID].into());
    let ev = s.ingest_detections(frame(22), &[det("person", here)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }, start(here, 22)]);
}

#[test]
fn a_look_older_than_what_a_later_one_bore_out_starts_nothing() {
    // The look about frame 10 arrived first. One about frame 8, late,
    // says the subject was there and no more, whatever the tracker says
    // now.
    let here = person(0.5, 0.5);
    let mut s = store();
    s.ingest_detections(frame(0), &[det("person", here)]);
    run(&mut s, 1..=12, |_| vec![track(ID, here)]);
    let ev = s.ingest_detections(frame(10), &[det("person", here)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }]);
    run(&mut s, 13..=18, |_| vec![track(ID, here)]);
    run(&mut s, 19..=NOW, |_| vec![unsure(here)]);
    let ev = s.ingest_detections(frame(8), &[det("person", here)]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: ID }]);
}

#[test]
fn a_look_that_does_not_find_the_subject_starts_nothing() {
    // Unsure, and the look finds nobody: the tracker is left to it, and
    // the subject is lost when its time is up.
    let mut s = stood(20);
    let ev = s.ingest_detections(frame(22), &[]);
    assert!(ev.is_empty(), "{ev:?}");
    let rec = s.record(ID).unwrap();
    assert!(rec.is_tracking() && rec.tracker_running);
}
