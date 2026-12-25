//! A tracker that let go of its subject, found something again and let go
//! of that too: a look about a frame of the first silence takes the
//! subject along from where the tracker last held it
//! ([`crate::associate::reidentify`], "A tracker that stayed behind").
//! And a tracker that never fell silent, and then takes back what it
//! reported for a while: the frames it takes back are a silence too.
//!
//! The scene is the one measured on a real stage. A speaker walks, the
//! tracker loses them and says so for most of a second, then settles on a
//! piece of the stage behind them, and a moment later says that this is
//! nothing either. The answer about a frame of the first silence arrives
//! after all of that. It is played as an engine plays it: ten frames a
//! second, the tracker's word on each, the detector answering late.

use ac_core::{Rect, SubjectId};

use super::stayed_behind::{frame, run};
use crate::testkit::*;
use crate::{StoreEvent, SubjectStore, TrackObservation};

/// What the tracker says of the subject on one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Says {
    /// It holds the subject at this centre.
    Sure(f64),
    /// It reports, and does not vouch for the box.
    Unsure,
    /// It reports, does not vouch for the box, and takes back what it
    /// said from this frame on.
    TakesBack(u32),
    /// It is not asked: a frame that was skipped, or a catch-up.
    Nothing,
}

/// The frame the late look is about.
const LOOKED: u32 = 17;
/// The last frame before the look's answer arrives.
const NOW: u32 = 25;
/// Where the tracker settles after its first silence: behind the walker.
const BEHIND: f64 = 0.45;

/// Where the walker of [`walked_on`] is on frame `n`: found at 0.3, a
/// fifth of a box width further right on every frame.
fn walker(n: u32) -> f64 {
    0.3 + 0.02 * f64::from(n)
}

/// A person (subject 1) is found on frame 0 and walks right. The tracker
/// follows them up to frame 10, where it has them at 0.5, and from then
/// to frame 25 says what `after` gives. Then the look about frame 17
/// arrives, with a person at `found`. Returns whether it took the subject
/// along: the subject is at the look's box, its tracker is started there,
/// and nobody new was made.
fn walked_on(after: impl Fn(u32) -> Says, pinned: bool, found: f64) -> bool {
    let mut s = store();
    let id = SubjectId(1);
    let ev = s.ingest_detections(frame(0), &[det("person", person(walker(0), 0.5))]);
    assert_eq!(created(&ev), vec![id]);
    s.set_pinned(id, pinned).unwrap();
    run(&mut s, 1..=10, |n| vec![track(id, person(walker(n), 0.5))]);
    let said = |n: u32| -> Vec<TrackObservation> {
        match after(n) {
            Says::Sure(x) => vec![track(id, person(x, 0.5))],
            Says::Unsure => vec![(id, person(walker(10), 0.5), 0.3).into()],
            Says::TakesBack(since) => vec![TrackObservation {
                unsure_since: Some(frame(since)),
                ..(id, person(walker(10), 0.5), 0.3).into()
            }],
            Says::Nothing => Vec::new(),
        }
    };
    let ev = run(&mut s, 11..=NOW, said);
    assert!(s.record(id).unwrap().is_tracking(), "{ev:?}");
    let before = s.get(id).unwrap().bbox;
    let looked: Rect = person(found, 0.5);
    let ev = s.ingest_detections(frame(LOOKED), &[det("person", looked)]);
    let theirs = s.get(id).unwrap().bbox == looked;
    let start = StoreEvent::NeedsTrackerStart {
        id,
        bbox: looked,
        pts: frame(LOOKED),
    };
    assert_eq!(ev.contains(&start), theirs, "{ev:?}");
    assert_eq!(created(&ev).is_empty(), theirs, "{ev:?}");
    assert!(recovered(&ev).is_empty(), "it was not lost: {ev:?}");
    if !theirs {
        assert_eq!(s.get(id).unwrap().bbox, before, "{ev:?}");
    }
    theirs
}

/// Unsure from frame 11 to 18, sure of the place behind from 19 to 22,
/// unsure again from 23 on.
fn lost_settled_and_took_it_back(n: u32) -> Says {
    match n {
        19..=22 => Says::Sure(BEHIND),
        _ => Says::Unsure,
    }
}

#[test]
fn a_look_about_the_first_silence_takes_the_subject_from_where_it_was_last_held() {
    // On frame 17 the tracker had been silent for 0.7 s, since it held
    // the subject at 0.5: the look reaches 1 + 3 x 0.7 = 3.1 widths from
    // there, to either side.
    let scene = |found: f64| walked_on(lost_settled_and_took_it_back, false, found);
    assert!(scene(walker(LOOKED)));
    for (found, theirs) in [(0.80, true), (0.82, false), (0.20, true), (0.18, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
}

#[test]
fn a_tracker_that_is_sure_now_keeps_its_subject_within_one_width() {
    // It found something again and stands by it. On frame 17 the box was
    // on its way there, at 0.461 on the line from 0.5 to 0.45: the look
    // reaches one width from that and no further. (Only the far side is
    // asked: a box one width nearer overlaps where the subject was first
    // found, and is matched by that.)
    let stands_by_it = |n: u32| match n {
        11..=18 => Says::Unsure,
        _ => Says::Sure(BEHIND),
    };
    assert!(!walked_on(stands_by_it, false, walker(LOOKED)));
    for (found, theirs) in [(0.55, true), (0.57, false)] {
        assert_eq!(walked_on(stands_by_it, false, found), theirs, "{found}");
    }
}

#[test]
fn a_tracker_that_held_the_subject_on_the_looks_frame_gave_it_no_time_to_walk() {
    // Silent before the frame and silent now, but sure on the frame
    // itself: no time had passed on it in which the entity could walk.
    let held_then = |n: u32| match n {
        15..=22 => Says::Sure(BEHIND),
        _ => Says::Unsure,
    };
    assert!(!walked_on(held_then, false, walker(LOOKED)));
    for (found, theirs) in [(0.54, true), (0.56, false)] {
        assert_eq!(walked_on(held_then, false, found), theirs, "{found}");
    }
}

#[test]
fn a_gap_without_a_word_is_not_a_silence() {
    // Nobody asked the tracker on frames 11 to 18 (it was catching up, or
    // the frames were skipped): where the box was on frame 17 is the line
    // between the boxes around it, as before, and the look reaches one
    // width from there.
    let not_asked = |n: u32| match n {
        11..=18 => Says::Nothing,
        19..=22 => Says::Sure(BEHIND),
        _ => Says::Unsure,
    };
    assert!(!walked_on(not_asked, false, walker(LOOKED)));
    for (found, theirs) in [(0.55, true), (0.57, false)] {
        assert_eq!(walked_on(not_asked, false, found), theirs, "{found}");
    }
}

#[test]
fn a_pinned_subject_is_given_one_width_from_where_it_was_last_held() {
    // No walk for a subject the operator pinned, silent or not: one
    // width, from the box the tracker last held it in (0.5), and not from
    // the line towards what the tracker took back (0.461).
    let scene = |found: f64| walked_on(lost_settled_and_took_it_back, true, found);
    assert!(!scene(walker(LOOKED)));
    for (found, theirs) in [(0.59, true), (0.61, false), (0.41, true), (0.39, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
}

/// The box stays where the tracker lost the walker, and the tracker
/// stands by it from frame 11 to 22: it never fell silent. From frame 23
/// on it takes back what it said since frame `since`.
fn stayed_and_took_back(since: u32) -> impl Fn(u32) -> Says {
    move |n| match n {
        11..=22 => Says::Sure(walker(10)),
        _ => Says::TakesBack(since),
    }
}

#[test]
fn a_tracker_that_takes_back_what_it_held_gives_the_walker_that_time() {
    // It names frame 11: it last held the subject on frame 10, at 0.5,
    // and the look's frame is 0.7 s after that. The look reaches
    // 1 + 3 x 0.7 = 3.1 widths from there, to either side.
    let scene = |found: f64| walked_on(stayed_and_took_back(11), false, found);
    assert!(scene(walker(LOOKED)));
    for (found, theirs) in [(0.80, true), (0.82, false), (0.20, true), (0.18, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
    // A tracker that is unsure from frame 23 on and takes nothing back
    // held the subject on the look's frame: one width.
    let only_unsure = |n: u32| match n {
        11..=22 => Says::Sure(walker(10)),
        _ => Says::Unsure,
    };
    assert!(!walked_on(only_unsure, false, walker(LOOKED)));
    for (found, theirs) in [(0.59, true), (0.61, false)] {
        assert_eq!(walked_on(only_unsure, false, found), theirs, "{found}");
    }
}

#[test]
fn a_take_back_that_begins_after_the_looks_frame_gives_no_time_to_walk() {
    // The tracker stands by what it said up to frame 19, the look's
    // frame included: one width from where it had the subject then.
    let scene = |found: f64| walked_on(stayed_and_took_back(20), false, found);
    assert!(!scene(walker(LOOKED)));
    for (found, theirs) in [(0.59, true), (0.61, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
    // Taken back from the look's own frame on, the subject was last held
    // a frame before it: 1 + 3 x 0.1 = 1.3 widths.
    let scene = |found: f64| walked_on(stayed_and_took_back(LOOKED), false, found);
    for (found, theirs) in [(0.62, true), (0.64, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
}

#[test]
fn a_pinned_subject_is_given_one_width_from_where_it_was_held_before_the_take_back() {
    let scene = |found: f64| walked_on(stayed_and_took_back(11), true, found);
    assert!(!scene(walker(LOOKED)));
    for (found, theirs) in [(0.59, true), (0.61, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
}

/// A person (subject 1) stands at 0.5, found on frame 0 and held there
/// by the tracker on every frame up to 22. On frames 23 to 25 the
/// tracker takes back what it said since frame `since`.
fn held_and_taken_back(since: u32, borne_out: Option<u32>) -> (SubjectStore, SubjectId) {
    let mut s = store();
    let id = SubjectId(1);
    let here: Rect = person(0.5, 0.5);
    let ev = s.ingest_detections(frame(0), &[det("person", here)]);
    assert_eq!(created(&ev), vec![id]);
    for n in 1..=22 {
        run(&mut s, n..=n, |_| vec![track(id, here)]);
        // A look that finds the person in the box, two frames late.
        if let Some(looked) = borne_out.filter(|b| b + 2 == n) {
            let ev = s.ingest_detections(frame(looked), &[det("person", here)]);
            assert_eq!(ev, vec![StoreEvent::Updated { id }]);
        }
    }
    let unsure = TrackObservation {
        unsure_since: Some(frame(since)),
        ..(id, here, 0.3).into()
    };
    let before = s.record(id).unwrap().clone();
    let ev = run(&mut s, 23..=NOW, |_| vec![unsure]);
    // A tracker's second thoughts move nothing and report nothing.
    assert!(ev.is_empty(), "{ev:?}");
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject, before.subject);
    assert_eq!(rec.last_seen, before.last_seen);
    assert!(rec.is_tracking() && rec.tracker_running);
    (s, id)
}

#[test]
fn what_a_look_bore_out_is_not_taken_back() {
    // The tracker names frame 5, and a look found the person in the box
    // on frame 14: the subject was last held there for certain, 0.3 s
    // before the look's frame, and the look reaches 1 + 3 x 0.3 = 1.9
    // widths. Without that look the subject was last held on frame 4,
    // and the look reaches 1 + 3 x 1.3 = 4.9 widths.
    let scene = |borne_out: Option<u32>, found: f64| {
        let (mut s, id) = held_and_taken_back(5, borne_out);
        let looked: Rect = person(found, 0.5);
        s.ingest_detections(frame(LOOKED), &[det("person", looked)]);
        s.get(id).unwrap().bbox == looked
    };
    for (found, theirs) in [(0.68, true), (0.70, false)] {
        assert_eq!(scene(Some(14), found), theirs, "{found}");
    }
    assert!(scene(None, 0.70));
    assert!(scene(None, 0.95));
}

#[test]
fn a_tracker_that_does_not_run_has_no_word_about_a_silence() {
    // The tracker takes back what it said since frame 12 and is then
    // called failed. The subject is on its detections alone: a look
    // about frame 24 measures as for any subject without a tracker, from
    // its box and the 0.2 s since it was last seen (1 + 3 x 0.2 = 1.6
    // widths), and not from the frame the tracker named.
    let scene = |found: f64| {
        let (mut s, id) = held_and_taken_back(12, None);
        s.tracker_failed(id);
        let looked: Rect = person(found, 0.5);
        s.ingest_detections(frame(24), &[det("person", looked)]);
        s.get(id).unwrap().bbox == looked
    };
    for (found, theirs) in [(0.65, true), (0.67, false)] {
        assert_eq!(scene(found), theirs, "{found}");
    }
}

#[test]
fn a_take_back_costs_a_subject_that_is_found_where_it_is_nothing() {
    // The tracker thinks again about the last second, wrongly: the
    // person is in the box, and the next look finds them there.
    let (mut s, id) = held_and_taken_back(12, None);
    let here: Rect = person(0.5, 0.5);
    let ev = s.ingest_detections(frame(LOOKED), &[det("person", here)]);
    // Theirs by overlap: no new subject, and the tracker that had let
    // go is started again on the look's box (`renewed`).
    let start = StoreEvent::NeedsTrackerStart {
        id,
        bbox: here,
        pts: frame(LOOKED),
    };
    assert_eq!(ev, vec![StoreEvent::Updated { id }, start]);
    assert_eq!(s.subjects().count(), 1);
    assert_eq!(s.get(id).unwrap().bbox, here);
    // The tracker is sure again on the next frame, and the box follows.
    let ev = run(&mut s, 26..=26, |_| vec![track(id, person(0.51, 0.5))]);
    assert_eq!(ev, vec![StoreEvent::Updated { id }]);
    assert_eq!(s.get(id).unwrap().bbox, person(0.51, 0.5));
}

#[test]
fn only_an_observation_the_store_does_not_act_on_takes_anything_back() {
    // A confident box that names a frame is a confident box: the whole
    // record is what it is after the same box without a frame named.
    let records = |s: &SubjectStore| s.records().cloned().collect::<Vec<_>>();
    let (mut s, id) = held_and_taken_back(12, None);
    let (mut plain, _) = held_and_taken_back(12, None);
    let sure = TrackObservation {
        unsure_since: Some(frame(3)),
        ..track(id, person(0.52, 0.5))
    };
    let ev = run(&mut s, 26..=26, |_| vec![sure]);
    assert_eq!(ev, vec![StoreEvent::Updated { id }]);
    run(&mut plain, 26..=26, |_| vec![track(id, person(0.52, 0.5))]);
    assert_eq!(records(&s), records(&plain));
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.bbox, person(0.52, 0.5));
    assert_eq!(rec.last_seen, frame(26));
    // And a take-back for a subject that is lost, or unknown, is ignored.
    let (mut s, id) = held_and_taken_back(12, None);
    run(&mut s, 26..=40, |_| Vec::new());
    assert!(!s.record(id).unwrap().is_tracking());
    let before = records(&s);
    let unsure = |id: u32| TrackObservation {
        unsure_since: Some(frame(1)),
        ..(SubjectId(id), person(0.5, 0.5), 0.3).into()
    };
    assert!(
        s.ingest_tracks(frame(41), &[unsure(1), unsure(9)])
            .is_empty()
    );
    assert_eq!(records(&s), before);
}
