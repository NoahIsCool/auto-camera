//! Where "seen under another prompt" ends
//! ([`crate::associate::one_thing`]): which subject a box of a further
//! prompt is, and when a subject in the operator's hands keeps the box
//! of its own prompt. Each scene is the one in which the rule decides
//! alone.
//!
//! Scenes run as in [`super::one_thing`], ten frames a second.

use std::collections::HashSet;

use ac_core::{Rect, SubjectId, TrackState};

use super::one_thing::{lost, on_box, restarted, state, two_on_one};
use super::stayed_behind::{frame, run};
use crate::SubjectStore;
use crate::testkit::*;

/// The first subject of a scene.
const ONE: SubjectId = SubjectId(1);
/// The second.
const TWO: SubjectId = SubjectId(2);

/// Where the first subject of [`two_on_one`] is.
fn home() -> Rect {
    person(0.3, 0.5)
}

/// The queries subject `id` answers, sorted.
fn answers(s: &SubjectStore, id: SubjectId) -> Vec<String> {
    let rec = s.record(id).expect("live subject");
    rec.queries().map(|query| query.0.clone()).collect()
}

/// The pair of [`two_on_one`] with the second, the "speaker" subject,
/// pinned, and from frame 30 on its tracker in `second` and the first's
/// at [`home`], up to frame `until`.
fn pinned_pair(second: Rect, until: u32) -> SubjectStore {
    let mut s = two_on_one(true);
    s.set_pinned(TWO, true).unwrap();
    run(&mut s, 30..=until, |_| {
        vec![track(ONE, home()), track(TWO, second)]
    });
    s
}

/// A box the batch has matched is done with: it is not seen again as a
/// subject under its own prompt when the aliases have their turn. Two
/// subjects in the very same box, one of them pinned, keep each their
/// prompt and get none of the other's.
#[test]
fn a_box_that_was_matched_is_not_seen_again() {
    let mut s = pinned_pair(home(), 30);
    let both = [person_det("person", home()), person_det("speaker", home())];
    let ev = s.ingest_detections(frame(30), &both);
    assert!(lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(answers(&s, ONE), ["person"]);
    assert_eq!(answers(&s, TWO), ["speaker"]);
}

/// A box under a third prompt, after both subjects of a pinned pair were
/// found: it is the one whose box of this look it overlaps most.
#[test]
fn a_third_prompts_box_is_the_subject_it_is_most_on() {
    let beside = person(0.305, 0.5);
    let mut s = pinned_pair(beside, 30);
    assert!(home().iou(&beside) > s.config().alias_iou);
    let look = [
        person_det("person", home()),
        person_det("speaker", beside),
        person_det("zither player", beside),
    ];
    s.ingest_detections(frame(30), &look);
    assert_eq!(answers(&s, ONE), ["person"]);
    assert_eq!(answers(&s, TWO), ["speaker", "zither player"]);
}

/// A subject in the operator's hands keeps the box of a prompt it
/// answers, and no other: what a third prompt finds, before the pinned
/// subject's own turn and in that subject's very box, is the subject the
/// look has found already.
#[test]
fn a_pinned_subject_keeps_only_boxes_of_its_own_prompts() {
    let beside = person(0.305, 0.5);
    let mut s = pinned_pair(beside, 30);
    assert!(home().iou(&beside) > s.config().alias_iou);
    let look = [
        person_det("person", home()),
        person_det("singer", beside),
        person_det("speaker", beside),
    ];
    s.ingest_detections(frame(30), &look);
    assert_eq!(answers(&s, ONE), ["person", "singer"]);
    assert_eq!(answers(&s, TWO), ["speaker"]);
    assert_eq!(s.record(TWO).unwrap().last_detected, frame(30));
}

/// A subject that is lost keeps nothing, pinned or not. The first
/// subject's tracker has slid away, and the look finds the performer at
/// the old place under both prompts: the first subject is brought back
/// by its anchor, the second prompt's box is that subject too, and the
/// pinned one that lies there stays lost.
#[test]
fn a_pinned_subject_that_is_lost_keeps_no_box() {
    let mut s = store();
    let (a, b) = (home(), person(0.34, 0.5));
    let apart = [person_det("person", a), person_det("speaker", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    assert_eq!((on_box(&s, a), on_box(&s, b)), (ONE, TWO));
    run(&mut s, 1..=10, |_| vec![track(ONE, a), track(TWO, b)]);
    s.ingest_detections(frame(10), &apart);
    s.set_pinned(TWO, true).unwrap();
    // The second falls silent; the first slides off, a little a frame.
    let slides = |n: u32| person(0.3 + 0.02 * f64::from(n - 10), 0.5);
    let ev = run(&mut s, 11..=20, |n| vec![track(ONE, slides(n))]);
    assert_eq!(lost(&ev), [TWO]);
    let found = person(0.31, 0.5);
    assert!(found.iou(&a) > s.config().alias_iou && found.iou(&b) >= 0.5);
    let both = [person_det("person", a), person_det("speaker", found)];
    let ev = s.ingest_detections(frame(20), &both);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(state(&s, TWO), TrackState::Lost);
    assert_eq!(restarted(&ev), [ONE]);
    assert_eq!(answers(&s, ONE), ["person", "speaker"]);
}

/// A pinned subject that this look has already found, under its first
/// prompt, holds nothing back either: the box of its second prompt is
/// that subject, seen again, and a neighbour of the second prompt whom
/// the look missed does not jump onto it.
#[test]
fn a_pinned_subject_that_was_found_holds_no_second_box_back() {
    let mut s = store();
    let (a, b) = (home(), person(0.35, 0.5));
    assert!(a.iou(&b) >= s.config().match_iou);
    let apart = [person_det("person", a), person_det("speaker", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    assert_eq!((on_box(&s, a), on_box(&s, b)), (ONE, TWO));
    let stand = |_| vec![track(ONE, a), track(TWO, b)];
    run(&mut s, 1..=10, stand);
    // The first performer is a speaker too.
    let with_both = [
        person_det("person", a),
        person_det("speaker", a),
        person_det("speaker", b),
    ];
    s.ingest_detections(frame(10), &with_both);
    assert_eq!(answers(&s, ONE), ["person", "speaker"]);
    s.set_pinned(ONE, true).unwrap();
    run(&mut s, 11..=20, stand);
    // This look misses the neighbour.
    let ev = s.ingest_detections(frame(20), &with_both[..2]);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(TWO).unwrap().bbox, b);
    assert_eq!(s.record(TWO).unwrap().last_detected, frame(10));
}

/// Nor does a pinned subject of the prompt that is somewhere else on the
/// stage: it keeps the box it is on, not every box of its prompt.
#[test]
fn a_pinned_subject_elsewhere_holds_no_box_back() {
    let mut s = store();
    let (a, b, far) = (home(), person(0.35, 0.5), person(0.8, 0.5));
    let apart = [
        person_det("person", a),
        person_det("speaker", b),
        person_det("speaker", far),
    ];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 3);
    let (one, two, three) = (on_box(&s, a), on_box(&s, b), on_box(&s, far));
    let stand = |_| vec![track(one, a), track(two, b), track(three, far)];
    run(&mut s, 1..=10, stand);
    s.ingest_detections(frame(10), &apart);
    s.set_pinned(three, true).unwrap();
    run(&mut s, 11..=20, stand);
    // This look finds the first performer under both prompts and misses
    // the two others.
    let both = [person_det("person", a), person_det("speaker", a)];
    let ev = s.ingest_detections(frame(20), &both);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(two).unwrap().bbox, b);
    assert_eq!(answers(&s, one), ["person", "speaker"]);
}

/// The answer is late, and the pair has walked on since its frame. The
/// subject that is on air was on its prompt's box on that frame, which
/// the store remembers, and keeps it; by where it is now it would not
/// be on it, and would lose its box to its twin.
#[test]
fn a_subject_on_air_keeps_its_box_of_a_late_answer() {
    let mut s = two_on_one(true);
    s.set_protected(&HashSet::from([TWO]));
    // Both trackers follow the performer, who walks right from frame 30.
    let at = |n: u32| person(0.3 + 0.02 * f64::from(n.max(30) - 30), 0.5);
    let twins = |n: u32| vec![track(ONE, at(n)), track(TWO, at(n))];
    run(&mut s, 30..=30, twins);
    let both = |n: u32| [person_det("person", at(n)), person_det("speaker", at(n))];
    s.ingest_detections(frame(30), &both(30));
    run(&mut s, 31..=46, twins);
    assert_eq!(at(46).iou(&at(40)), 0.0);
    // The look at frame 40 is answered on frame 46.
    let ev = s.ingest_detections(frame(40), &both(40));
    assert!(lost(&ev).is_empty() && restarted(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(TWO).unwrap().last_detected, frame(40));
    assert_eq!(answers(&s, ONE), ["person"]);
    assert_eq!(s.get(TWO).unwrap().bbox, at(46));
}
