//! Where "spoken for" ends ([`crate::associate::one_thing`]): how much
//! of a box a subject must be on, what counts as its thing left behind,
//! which boxes under another prompt are the same thing, and who speaks
//! at all. Each scene is the one in which the rule decides alone.
//!
//! Scenes run as in [`super::one_thing`], ten frames a second. A subject
//! that must come back by matching, and by nothing else, has been lost
//! for longer than re-identification reaches back.
//!
//! A lost subject that is held back from a box of its own prompt gets it
//! a phase later all the same, by its place, when nobody took the box.
//! So most scenes are also run with the box under a prompt the lost
//! subject does not answer yet: then it is found again by aliasing or
//! not at all, and a box wrongly spoken for shows.

use std::collections::HashSet;

use ac_core::{Rect, SubjectId, TrackState};

use super::one_thing::{lost, pair, state, walked_up, walker};
use super::stayed_behind::{frame, run};
use crate::testkit::*;
use crate::{StoreEvent, SubjectStore};

/// The place of the scenes that need one.
fn place() -> Rect {
    person(0.5, 0.5)
}

/// A stage up to frame 69 with a tracked subject and a lost one: both
/// found at frames 0 and 10, `tracked` as `first` and the other as
/// `second`; the second's tracker is silent from frame 11, so it is
/// lost from frame 20 on, for nearly five seconds, while every look
/// finds the first. Returns the store, the tracked subject and the lost.
fn one_lost_long(
    first: &crate::Detection,
    second: &crate::Detection,
) -> (SubjectStore, SubjectId, SubjectId) {
    let mut s = store();
    let both = [first.clone(), second.clone()];
    assert_eq!(created(&s.ingest_detections(frame(0), &both)).len(), 2);
    let (kept, gone) = match s.subjects().find(|x| x.query == first.query) {
        Some(x) => (x.id, ids(&s).into_iter().find(|&i| i != x.id).unwrap()),
        None => unreachable!("the first detection made a subject"),
    };
    let held = first.bbox;
    run(&mut s, 1..=10, |_| {
        vec![track(kept, held), track(gone, second.bbox)]
    });
    s.ingest_detections(frame(10), &both);
    let ev = run(&mut s, 11..=20, |_| vec![track(kept, held)]);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30, 40, 50, 60] {
        let ev = s.ingest_detections(frame(look), std::slice::from_ref(first));
        assert!(
            created(&ev).is_empty() && recovered(&ev).is_empty(),
            "{ev:?}"
        );
        run(&mut s, look + 1..=look + 9, |_| vec![track(kept, held)]);
    }
    assert!(frame(70) - frame(20) > s.config().reidentify_within);
    (s, kept, gone)
}

/// "On" a box is the overlap from which a match no longer restarts the
/// tracker, not that of one thing boxed twice: the detector puts its box
/// a third of a width beside the tracker's, exactly where a lost subject
/// lies, and the box is still the walker's.
#[test]
fn a_box_a_little_beside_the_tracker_is_still_the_walkers() {
    let (mut s, gone, with) = walked_up("person", "person");
    let beside = person(0.33, 0.5);
    let overlap = beside.iou(&walker(50));
    assert!(overlap >= s.config().reseed_iou && overlap < s.config().alias_iou);
    run(&mut s, 50..=50, |_| vec![track(with, beside)]);
    let ev = s.ingest_detections(frame(50), &[person_det("person", walker(50))]);
    assert!(
        recovered(&ev).is_empty() && created(&ev).is_empty(),
        "{ev:?}"
    );
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert_eq!(s.record(with).unwrap().last_detected, frame(50));
    assert_eq!(s.get(with).unwrap().bbox, walker(50));
}

/// A thing "stayed behind" when the detector finds it where it last
/// found the subject, by the same half. Someone who strolls is found
/// each time a little on from the last, overlapping it: that is the
/// stroller, not a thing left behind, and the box where a lost subject
/// lies is theirs when they get there.
#[test]
fn a_stroller_keeps_their_subject_too() {
    // Under half a width with every look, from 0.39 to 0.3.
    let at = |n: u32| person(f64::from(3900 - 45 * (n.clamp(20, 40) - 20)) / 10000.0, 0.5);
    let (mut s, gone, with) = pair(at(40), at(0));
    let ev = run(&mut s, 11..=40, |n| vec![track(with, at(n))]);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30] {
        s.ingest_detections(frame(look), &[person_det("person", at(look))]);
    }
    let last = at(40).iou(&at(30));
    assert!(last >= s.config().match_iou && last < s.config().reseed_iou);
    let ev = s.ingest_detections(frame(40), &[person_det("person", at(40))]);
    assert!(
        recovered(&ev).is_empty() && created(&ev).is_empty(),
        "{ev:?}"
    );
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert_eq!(s.record(with).unwrap().last_detected, frame(40));
}

/// What "stayed behind" is something of the subject's own prompts.
/// Somebody of another prompt who is found where the walker was found a
/// look ago is not the walker's thing, and takes nothing from them.
#[test]
fn someone_else_where_the_walker_was_is_not_their_thing_left_behind() {
    let (mut s, gone, with) = walked_up("person", "person");
    run(&mut s, 50..=50, |n| vec![track(with, walker(n))]);
    assert_eq!(s.record(with).unwrap().motion.anchor, walker(40));
    let look = [
        person_det("person", walker(50)),
        person_det("singer", walker(40)),
    ];
    let ev = s.ingest_detections(frame(50), &look);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert_eq!(s.record(with).unwrap().last_detected, frame(50));
    assert_eq!(s.get(with).unwrap().bbox, walker(50));
}

/// A box nobody is on is nobody's: a lost subject is found again in its
/// very place under a prompt it did not answer, as it always was.
#[test]
fn a_lost_subject_is_found_again_under_another_prompt() {
    let here = person_det("person", place());
    let there = person_det("singer", person(0.8, 0.5));
    let (mut s, kept, gone) = one_lost_long(&here, &there);
    let look = [here.clone(), person_det("speaker", there.bbox)];
    let ev = s.ingest_detections(frame(70), &look);
    assert_eq!(recovered(&ev), [gone], "{ev:?}");
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert!(s.record(gone).unwrap().answers(&q("speaker")));
    assert!(!s.record(kept).unwrap().answers(&q("speaker")));
}

/// An orphan, on air after its prompt was removed, is on its way out and
/// takes no alias: it speaks for nothing. A lost subject of another
/// prompt that lies under it comes back by the box there, of its own
/// prompt or of one it does not answer yet.
#[test]
fn an_orphan_speaks_for_nothing() {
    for prompt in ["singer", "speaker"] {
        let (mut s, gone, with) = walked_up("singer", "person");
        s.set_protected(&HashSet::from([with]));
        s.remove_query(&q("person"));
        assert!(s.record(with).unwrap().orphaned);
        run(&mut s, 50..=70, |_| vec![track(with, walker(50))]);
        assert!(frame(70) - frame(20) > s.config().reidentify_within);
        let ev = s.ingest_detections(frame(70), &[person_det(prompt, walker(50))]);
        assert_eq!(recovered(&ev), [gone], "{prompt}: {ev:?}");
        assert!(created(&ev).is_empty(), "{prompt}: {ev:?}");
        assert!(s.record(gone).unwrap().answers(&q(prompt)), "{prompt}");
    }
}

/// A drummer and their kit coincide and are two things. The tracked
/// drummer speaks for no box of the kit, under the kit's prompt or under
/// another: not when the look finds the kit alone, and not through their
/// own box when it finds both.
#[test]
fn a_tracked_person_does_not_speak_for_the_thing_they_sit_at() {
    let (drummer, kit) = (person_det("person", place()), det("drum kit", place()));
    for (prompt, alone) in [
        ("drum kit", true),
        ("drum kit", false),
        ("drums", true),
        ("drums", false),
    ] {
        let (mut s, kept, gone) = one_lost_long(&drummer, &kit);
        let found = det(prompt, place());
        let look = if alone {
            vec![found]
        } else {
            vec![drummer.clone(), found]
        };
        let ev = s.ingest_detections(frame(70), &look);
        assert_eq!(recovered(&ev), [gone], "{prompt} {alone}: {ev:?}");
        assert!(created(&ev).is_empty(), "{prompt} {alone}: {ev:?}");
        assert!(
            s.record(gone).unwrap().answers(&q(prompt)),
            "{prompt} {alone}"
        );
        assert!(
            !s.record(kept).unwrap().answers(&q(prompt)),
            "{prompt} {alone}"
        );
    }
}

/// A box is a tracked subject's only when the subject is on it, and one
/// box at most, the one it is most on. A singer comes back half behind
/// a tracked person, where the singer's lost subject lies: the box there
/// overlaps the person's by half, and it is the singer's. Under the
/// singer's prompt, under one neither answers, and under the person's
/// own; on a look that misses the person, and on one that finds them
/// too, whose box speaks for nothing but itself.
#[test]
fn someone_half_behind_a_tracked_one_is_not_them() {
    let (front, behind) = (place(), person(0.53, 0.5));
    let half = front.iou(&behind);
    assert!((0.5..0.8).contains(&half), "{half}");
    let (person, singer) = (person_det("person", front), person_det("singer", behind));
    let scenes = [
        ("singer", false),
        ("singer", true),
        ("speaker", false),
        ("speaker", true),
        ("person", true),
    ];
    for (prompt, both) in scenes {
        let (mut s, kept, gone) = one_lost_long(&person, &singer);
        let found = person_det(prompt, behind);
        let look = if both {
            vec![person.clone(), found]
        } else {
            vec![found]
        };
        let ev = s.ingest_detections(frame(70), &look);
        assert_eq!(recovered(&ev), [gone], "{prompt} {both}: {ev:?}");
        assert!(created(&ev).is_empty(), "{prompt} {both}: {ev:?}");
        assert!(
            s.record(gone).unwrap().answers(&q(prompt)),
            "{prompt} {both}"
        );
        let front_answers = s.record(kept).unwrap().answers(&q(prompt));
        assert_eq!(front_answers, prompt == "person", "{prompt} {both}");
    }
}

/// The box a walker is most on is spoken for in every phase alike. Here
/// the look puts two boxes on the walker, who has moved on since the
/// detector last found them: one further on, which they are most on, and
/// one further back, nearer to where they were found, which matching
/// prefers. A lost subject of another prompt lies in the first. Aliasing
/// does not give it that box, and neither does admission, which asks the
/// same question again.
#[test]
fn the_box_a_walker_is_most_on_is_not_a_lost_subjects_when_matching_takes_the_other() {
    let at = |x: f64| person(x, 0.5);
    let (found, now, ahead, back) = (at(0.4331), at(0.5), at(0.525), at(0.471));
    let walker = person_det("person", found);
    let (mut s, kept, gone) = one_lost_long(&walker, &person_det("singer", ahead));
    let walks = |n: u32| at(0.4331 + (0.5 - 0.4331) * f64::from(n - 60) / 10.0);
    run(&mut s, 61..=70, |n| vec![track(kept, walks(n))]);
    let rec = s.record(kept).unwrap();
    let (on_ahead, on_back) = (
        rec.evidence(&ahead, frame(70)),
        rec.evidence(&back, frame(70)),
    );
    // Most on the box ahead, on both by half, and at the anchor by neither.
    assert!(
        on_ahead.0 > on_back.0 && on_back.0 >= 0.5,
        "{on_ahead:?} {on_back:?}"
    );
    assert!(
        on_ahead.1 < 0.5 && on_back.1 < 0.5,
        "{on_ahead:?} {on_back:?}"
    );
    assert_eq!(now.iou(&ahead), on_ahead.0);
    let look = [person_det("person", ahead), person_det("person", back)];
    let ev = s.ingest_detections(frame(70), &look);
    assert_eq!(s.record(kept).unwrap().motion.anchor, back, "{ev:?}");
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert!(!s.record(gone).unwrap().answers(&q("person")));
}

/// The walker's subject speaks for one of the two boxes a look puts on
/// them, and the other is the same thing under another prompt: spoken
/// for as well, whichever of the two the detector lists first, and
/// whichever prompt the lost subject that lies there answers.
#[test]
fn both_boxes_of_one_look_on_a_walker_are_spoken_for() {
    for (left, walks) in [("person", "speaker"), ("speaker", "person")] {
        for first in [left, walks] {
            let (mut s, gone, with) = walked_up(left, walks);
            run(&mut s, 50..=50, |n| vec![track(with, walker(n))]);
            let second = if first == left { walks } else { left };
            let both = [
                person_det(first, walker(50)),
                person_det(second, walker(50)),
            ];
            let ev = s.ingest_detections(frame(50), &both);
            assert!(recovered(&ev).is_empty(), "{left} {first}: {ev:?}");
            assert!(created(&ev).is_empty(), "{left} {first}: {ev:?}");
            assert_eq!(state(&s, gone), TrackState::Lost, "{left} {first}");
            let kept = s.record(with).unwrap();
            assert!(kept.answers(&q("person")) && kept.answers(&q("speaker")));
            assert_eq!(kept.last_detected, frame(50));
            assert!(ev.contains(&StoreEvent::Updated { id: with }), "{ev:?}");
        }
    }
}

/// The lost subject is the older one, and lies in the very box the look
/// gives: by overlap alone it ties with the walker's subject, and ties go
/// to the lower number. The box is spoken for all the same, in aliasing
/// as in matching: the lost subject neither wakes on it nor swallows it.
#[test]
fn a_lost_subject_in_the_very_box_does_not_take_it_by_its_number() {
    let (mut s, gone, with) = walked_up("person", "speaker");
    assert!(gone < with);
    run(&mut s, 50..=50, |n| vec![track(with, walker(n))]);
    assert_eq!(s.get(gone).unwrap().bbox, walker(50));
    // Under the lost subject's own prompt, and then under a third.
    for prompt in ["person", "singer"] {
        let ev = s.ingest_detections(frame(50), &[person_det(prompt, walker(50))]);
        assert!(
            recovered(&ev).is_empty() && created(&ev).is_empty(),
            "{ev:?}"
        );
        assert_eq!(state(&s, gone), TrackState::Lost, "{prompt}");
        assert!(s.record(with).unwrap().answers(&q(prompt)), "{prompt}");
        assert!(!s.record(gone).unwrap().answers(&q("singer")));
    }
}
