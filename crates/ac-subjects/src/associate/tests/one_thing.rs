//! One thing, one subject ([`crate::associate::one_thing`]): a box that a
//! tracking subject is on is not handed to a lost subject that lies
//! there, and what one look boxes under two prompts is one subject's.
//!
//! The scenes are played as an engine plays them: ten frames a second,
//! every tracker reporting on each, and the detector answering about a
//! frame, some of them a few frames late.

use std::collections::HashSet;

use ac_core::{Rect, SubjectId, TrackState};

use super::stayed_behind::{frame, run};
use crate::testkit::*;
use crate::{StoreEvent, SubjectStore};

/// The first subject of a scene.
const ONE: SubjectId = SubjectId(1);
/// The second.
const TWO: SubjectId = SubjectId(2);

/// Where the walker of these scenes is on frame `n`: at 0.7 until frame
/// 30, then walking left at two box widths a second, and at 0.3 from
/// frame 50 on.
///
/// The places are whole hundredths, so that the box they arrive in is the
/// very box of whoever stood there: a tie, as two prompts' boxes of one
/// look are.
pub(super) fn walker(n: u32) -> Rect {
    person(f64::from(70 - 2 * (n.clamp(30, 50) - 30)) / 100.0, 0.5)
}

/// The subject whose box is `bbox`.
pub(super) fn on_box(s: &SubjectStore, bbox: Rect) -> SubjectId {
    let mut there = s.subjects().filter(|x| x.bbox == bbox);
    let id = there.next().expect("a subject on the box").id;
    assert!(there.next().is_none(), "two subjects on {bbox:?}");
    id
}

/// The state of subject `id`.
pub(super) fn state(s: &SubjectStore, id: SubjectId) -> TrackState {
    s.get(id).expect("live subject").state
}

/// Ids of the subjects `events` report lost.
pub(super) fn lost(events: &[StoreEvent]) -> Vec<SubjectId> {
    events
        .iter()
        .filter_map(|e| match e {
            StoreEvent::Lost { id } => Some(*id),
            _ => None,
        })
        .collect()
}

/// Ids of the subjects `events` ask a tracker start for, sorted.
pub(super) fn restarted(events: &[StoreEvent]) -> Vec<SubjectId> {
    let mut ids: Vec<SubjectId> = events
        .iter()
        .filter_map(|e| match e {
            StoreEvent::NeedsTrackerStart { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    ids.sort();
    ids
}

/// Two subjects of "person", found twice at `a` and at `b` (frames 0 and
/// 10) with their trackers on them up to frame 10: the one at `a`, then
/// the one at `b`.
pub(super) fn pair(a: Rect, b: Rect) -> (SubjectStore, SubjectId, SubjectId) {
    let mut s = store();
    let both = [person_det("person", a), person_det("person", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &both)).len(), 2);
    let (first, second) = (on_box(&s, a), on_box(&s, b));
    run(&mut s, 1..=10, |_| vec![track(first, a), track(second, b)]);
    s.ingest_detections(frame(10), &both);
    (s, first, second)
}

/// A stage up to frame 49 with two subjects: one found as `left` at
/// `person(0.3, 0.5)` on frames 0 and 10, whose thing then went (its
/// tracker is silent from frame 11, and it is lost on frame 20), and the
/// subject of a walker found as `walks` on every tenth frame, whose
/// tracker follows them: they set out on frame 30 and reach the first
/// one's place on frame 50. Returns the store, the lost subject and the
/// walker's.
pub(super) fn walked_up(left: &str, walks: &str) -> (SubjectStore, SubjectId, SubjectId) {
    let mut s = store();
    let home = person(0.3, 0.5);
    let first = [person_det(left, home), person_det(walks, walker(0))];
    assert_eq!(created(&s.ingest_detections(frame(0), &first)).len(), 2);
    let (gone, with) = (on_box(&s, home), on_box(&s, walker(0)));
    run(&mut s, 1..=10, |n| {
        vec![track(gone, home), track(with, walker(n))]
    });
    s.ingest_detections(frame(10), &first);
    let follows = |n: u32| vec![track(with, walker(n))];
    let ev = run(&mut s, 11..=20, follows);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30, 40] {
        let ev = s.ingest_detections(frame(look), &[person_det(walks, walker(look))]);
        assert!(
            created(&ev).is_empty() && recovered(&ev).is_empty(),
            "{ev:?}"
        );
        run(&mut s, look + 1..=look + 9, follows);
    }
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert_eq!(s.get(with).unwrap().bbox, walker(49));
    (s, gone, with)
}

/// What a look about frame 50, where the walker stands on the old place
/// of the lost subject `gone`, must leave: the walker's subject `with`
/// on the walker, found, and `gone` lost where it was.
pub(super) fn assert_walker_kept(
    s: &SubjectStore,
    ev: &[StoreEvent],
    gone: SubjectId,
    with: SubjectId,
) {
    assert!(recovered(ev).is_empty() && created(ev).is_empty(), "{ev:?}");
    assert!(ev.contains(&StoreEvent::Updated { id: with }), "{ev:?}");
    assert_eq!(state(s, gone), TrackState::Lost);
    assert_eq!(state(s, with), TrackState::Tracking);
    assert_eq!(s.record(with).unwrap().last_detected, frame(50));
    assert_eq!(s.record(gone).unwrap().last_detected, frame(10));
    assert_eq!(s.get(gone).unwrap().bbox, person(0.3, 0.5));
}

/// The fault the stage clips showed with one prompt. A lost subject's
/// box is its anchor, and the subject of someone who walked has its
/// anchor a walk behind: by cost alone the lost subject took the box,
/// and the walker's own subject became its shadow and was lost.
#[test]
fn a_walker_keeps_their_subject_where_a_lost_one_lies() {
    let (mut s, gone, with) = walked_up("person", "person");
    run(&mut s, 50..=50, |n| vec![track(with, walker(n))]);
    let ev = s.ingest_detections(frame(50), &[person_det("person", walker(50))]);
    assert_walker_kept(&s, &ev, gone, with);
    // And so on every look while they stand there.
    for look in [60, 70, 80] {
        run(&mut s, look - 9..=look, |n| vec![track(with, walker(n))]);
        let ev = s.ingest_detections(frame(look), &[person_det("person", walker(look))]);
        assert!(
            recovered(&ev).is_empty() && lost(&ev).is_empty(),
            "{look}: {ev:?}"
        );
    }
    assert_eq!(state(&s, gone), TrackState::Lost);
}

/// With two prompts on the walker the lost subject took one prompt's
/// box and the walker's subject kept the other's: two subjects on one
/// person from then on. Whichever of the two prompts each subject came
/// from, the walker's subject now gets both boxes.
#[test]
fn two_prompts_on_a_walker_do_not_wake_a_second_subject() {
    for (left, walks) in [("person", "speaker"), ("speaker", "person")] {
        let (mut s, gone, with) = walked_up(left, walks);
        run(&mut s, 50..=50, |n| vec![track(with, walker(n))]);
        let both = [
            person_det("person", walker(50)),
            person_det("speaker", walker(50)),
        ];
        let ev = s.ingest_detections(frame(50), &both);
        assert_walker_kept(&s, &ev, gone, with);
        let kept = s.record(with).unwrap();
        assert!(kept.answers(&q("person")) && kept.answers(&q("speaker")));
        assert!(
            ev.contains(&StoreEvent::QueriesChanged { id: with }),
            "{ev:?}"
        );
    }
}

/// The look finds the walker only under the lost subject's prompt, which
/// the walker's subject does not answer yet. The box is still the thing
/// that subject is on: it is that subject seen through another prompt,
/// not the lost one come back.
#[test]
fn another_prompt_alone_on_a_tracked_thing_is_that_subject() {
    for (left, walks) in [("speaker", "person"), ("person", "speaker")] {
        let (mut s, gone, with) = walked_up(left, walks);
        run(&mut s, 50..=50, |n| vec![track(with, walker(n))]);
        let ev = s.ingest_detections(frame(50), &[person_det(left, walker(50))]);
        assert_walker_kept(&s, &ev, gone, with);
        assert!(s.record(with).unwrap().answers(&q(left)));
    }
}

/// The answer is late, and the walker has stopped since its frame: they
/// are judged by where they were on that frame, which the store
/// remembers. Taken back along their speed of the last moment, which is
/// none, they would not have been there at all, and the lost subject
/// that lies on the way would have taken the box.
#[test]
fn a_late_answer_meets_the_walker_where_they_were() {
    // The walker sets out on frame 30, passes the other one's place on
    // frame 40 and stops on frame 44.
    let at = |n: u32| person(0.7 - 0.02 * f64::from(n.clamp(30, 44) - 30), 0.5);
    let (mut s, gone, with) = pair(at(40), at(0));
    let ev = run(&mut s, 11..=52, |n| vec![track(with, at(n))]);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30] {
        s.ingest_detections(frame(look), &[person_det("person", at(look))]);
    }
    // The look at frame 40 is answered on frame 52.
    let ev = s.ingest_detections(frame(40), &[person_det("person", at(40))]);
    assert!(
        recovered(&ev).is_empty() && created(&ev).is_empty(),
        "{ev:?}"
    );
    // It agrees with the tracker: no restart, and the newer box stays.
    assert!(restarted(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(with).unwrap().bbox, at(52));
    assert_eq!(s.record(with).unwrap().last_detected, frame(40));
    assert_eq!(state(&s, gone), TrackState::Lost);
}

/// Being on a box is not being near it. A performer comes back beside a
/// tracked neighbour whom this look misses: their box overlaps the
/// neighbour's by a third, enough for a match, but the neighbour's
/// tracker is not on it, and the lost subject that lies there takes it.
#[test]
fn a_lost_subject_still_comes_back_beside_a_tracked_one() {
    let (stays, back) = (person(0.3, 0.5), person(0.35, 0.5));
    let (mut s, kept, gone) = pair(stays, back);
    assert!(stays.iou(&back) >= s.config().match_iou && stays.iou(&back) < 0.5);
    // The second performer is hidden for three seconds.
    let ev = run(&mut s, 11..=40, |_| vec![track(kept, stays)]);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30] {
        let ev = s.ingest_detections(frame(look), &[person_det("person", stays)]);
        assert!(recovered(&ev).is_empty(), "{ev:?}");
    }
    // They are back, on a look that misses the first.
    let ev = s.ingest_detections(frame(40), &[person_det("person", back)]);
    assert_eq!(recovered(&ev), [gone], "{ev:?}");
    assert_eq!(restarted(&ev), [gone], "{ev:?}");
    assert_eq!(s.get(kept).unwrap().bbox, stays);
    assert_eq!(s.record(kept).unwrap().last_detected, frame(30));
}

/// A tracked subject speaks for one box, the one it is most on. Its
/// neighbour comes back so close that their box overlaps the tracked
/// subject's by more than half, on a look that finds both: the tracked
/// subject has its own box, and the neighbour's is the lost subject's.
#[test]
fn a_tracked_subject_speaks_for_its_own_box_only() {
    let (stays, back) = (person(0.3, 0.5), person(0.33, 0.5));
    let (mut s, kept, gone) = pair(stays, back);
    assert!(stays.iou(&back) > 0.5 && stays.iou(&back) < s.config().alias_iou);
    // The second performer is hidden for five seconds.
    let ev = run(&mut s, 11..=60, |_| vec![track(kept, stays)]);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30, 40, 50] {
        s.ingest_detections(frame(look), &[person_det("person", stays)]);
    }
    let both = [person_det("person", stays), person_det("person", back)];
    let ev = s.ingest_detections(frame(60), &both);
    assert_eq!(recovered(&ev), [gone], "{ev:?}");
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(kept).unwrap().bbox, stays);
    assert_eq!(s.get(gone).unwrap().bbox, back);
}

/// The tracker has left its thing: it slid onto a neighbour who had come
/// back, while the look finds the subject's own performer where the
/// detector last found the subject. The box under the tracker is then
/// not spoken for. The lost subject that lies there takes it, and the
/// tracked subject goes back to its performer, as before.
#[test]
fn a_tracker_that_slid_onto_a_neighbour_does_not_speak_for_them() {
    let (own, other) = (person(0.3, 0.5), person(0.45, 0.5));
    let (mut s, slid, gone) = pair(own, other);
    // The neighbour is hidden, and their subject lost.
    let ev = run(&mut s, 11..=30, |_| vec![track(slid, own)]);
    assert_eq!(lost(&ev), [gone]);
    for look in [20, 30] {
        s.ingest_detections(frame(look), &[person_det("person", own)]);
    }
    // They come back, and the first subject's tracker slides onto them,
    // a little with every frame.
    let slides = |n: u32| match n {
        40 => other,
        _ => person(0.3 + 0.015 * f64::from(n - 30), 0.5),
    };
    run(&mut s, 31..=40, |n| vec![track(slid, slides(n))]);
    assert_eq!(s.get(slid).unwrap().bbox, other);
    let both = [person_det("person", own), person_det("person", other)];
    let ev = s.ingest_detections(frame(40), &both);
    assert_eq!(recovered(&ev), [gone], "{ev:?}");
    assert_eq!(s.get(slid).unwrap().bbox, own);
    assert_eq!(s.get(gone).unwrap().bbox, other);
    assert_eq!(restarted(&ev), [slid.min(gone), slid.max(gone)], "{ev:?}");
}

/// A stage with two subjects that one performer left behind, a "person"
/// one (subject 1) at `person(0.3, 0.5)` and a "speaker" one (subject 2)
/// a little beside it (their boxes do not coincide), both found on
/// frames 0, 10 and 20. With `held`, their trackers report those boxes
/// up to frame 29; without, both are silent from frame 21 and lost on
/// frame 30.
pub(super) fn two_on_one(held: bool) -> SubjectStore {
    let mut s = store();
    let (a, b) = (person(0.3, 0.5), person(0.34, 0.5));
    assert!(a.iou(&b) < s.config().alias_iou);
    let both = [person_det("person", a), person_det("speaker", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &both)).len(), 2);
    assert_eq!((on_box(&s, a), on_box(&s, b)), (ONE, TWO));
    for look in [10, 20] {
        run(&mut s, look - 9..=look, |_| {
            vec![track(ONE, a), track(TWO, b)]
        });
        s.ingest_detections(frame(look), &both);
    }
    let reports = |_| {
        if held {
            vec![track(ONE, a), track(TWO, b)]
        } else {
            vec![]
        }
    };
    assert!(lost(&run(&mut s, 21..=29, reports)).is_empty());
    if !held {
        assert_eq!(lost(&run(&mut s, 30..=30, reports)).len(), 2);
    }
    s
}

/// A performer comes back to where two of their old subjects lie, and
/// the look boxes them once under each prompt. The first prompt's box
/// brings one subject back; the second prompt's box is the same thing,
/// and that subject seen through it, not the other subject's return.
#[test]
fn one_thing_brings_one_lost_subject_back() {
    // Found where both lie, and found a walk away (re-identification).
    for x in [0.32, 0.5] {
        let mut s = two_on_one(false);
        let seen = person(x, 0.5);
        let both = [person_det("person", seen), person_det("speaker", seen)];
        let ev = s.ingest_detections(frame(40), &both);
        assert_eq!(recovered(&ev), [ONE], "{x}: {ev:?}");
        assert!(created(&ev).is_empty(), "{x}: {ev:?}");
        assert_eq!(state(&s, TWO), TrackState::Lost, "{x}");
        assert!(s.record(ONE).unwrap().answers(&q("speaker")), "{x}");
        assert_eq!(s.get(ONE).unwrap().bbox, seen);
    }
}

/// Two tracked subjects on one performer, each matched by its own prompt
/// on every look, lasted for good. Now the second prompt's box is the
/// first subject seen through it; the second subject is found no more,
/// stands on a found one, and is lost as its shadow by the next look.
/// After that the box is spoken for, and does not wake it.
#[test]
fn two_tracked_subjects_on_one_thing_become_one() {
    let mut s = two_on_one(true);
    let on = |n: u32| person(0.3 + 0.002 * f64::from(n - 30), 0.5);
    let both = |n: u32| [person_det("person", on(n)), person_det("speaker", on(n))];
    let twins = |n: u32| vec![track(ONE, on(n)), track(TWO, on(n))];
    run(&mut s, 30..=30, twins);
    let ev = s.ingest_detections(frame(30), &both(30));
    assert!(lost(&ev).is_empty(), "{ev:?}");
    assert!(s.record(ONE).unwrap().answers(&q("speaker")));
    assert_eq!(s.record(TWO).unwrap().last_detected, frame(20));
    run(&mut s, 31..=40, twins);
    let ev = s.ingest_detections(frame(40), &both(40));
    assert_eq!(lost(&ev), [TWO], "{ev:?}");
    assert!(
        ev.contains(&StoreEvent::NeedsTrackerStop { id: TWO }),
        "{ev:?}"
    );
    for look in [50, 60] {
        run(&mut s, look - 9..=look, |n| vec![track(ONE, on(n))]);
        let ev = s.ingest_detections(frame(look), &both(look));
        assert!(
            recovered(&ev).is_empty() && created(&ev).is_empty(),
            "{ev:?}"
        );
    }
    assert_eq!(state(&s, ONE), TrackState::Tracking);
    assert_eq!(state(&s, TWO), TrackState::Lost);
}

/// The same when the performer walks and the answers are late: whether
/// the second subject stands on the first is asked on the look's frame,
/// where the look found the first, not where its tracker has it by now,
/// a box width on.
#[test]
fn a_twin_of_a_walker_is_its_shadow_on_the_looks_frame() {
    let mut s = two_on_one(true);
    let on = |n: u32| person(0.3 + 0.02 * f64::from(n - 30), 0.5);
    let both = |n: u32| [person_det("person", on(n)), person_det("speaker", on(n))];
    let twins = |n: u32| vec![track(ONE, on(n)), track(TWO, on(n))];
    run(&mut s, 30..=35, twins);
    assert!(on(30).iou(&on(35)) == 0.0);
    let ev = s.ingest_detections(frame(30), &both(30));
    assert!(lost(&ev).is_empty() && restarted(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(TWO).unwrap().shadowed_since, Some(frame(30)));
    run(&mut s, 36..=45, twins);
    let ev = s.ingest_detections(frame(40), &both(40));
    assert_eq!(lost(&ev), [TWO], "{ev:?}");
    assert_eq!(s.get(ONE).unwrap().bbox, on(45));
}

/// The operator pinned, hid or took on air the second of two subjects
/// on one performer. Its prompt's box stays its own: a subject in the
/// operator's hands is not starved of its detections for a twin.
#[test]
fn a_retained_subject_keeps_its_own_prompts_box() {
    for kept in 0..3 {
        let mut s = two_on_one(true);
        match kept {
            0 => s.set_pinned(TWO, true).unwrap(),
            1 => s.set_hidden(TWO, true).unwrap(),
            _ => s.set_protected(&HashSet::from([TWO])),
        }
        let on = person(0.3, 0.5);
        let both = [person_det("person", on), person_det("speaker", on)];
        for look in [30, 40, 50] {
            run(&mut s, look - 9..=look, |_| {
                vec![track(ONE, on), track(TWO, on)]
            });
            let ev = s.ingest_detections(frame(look), &both);
            assert!(lost(&ev).is_empty(), "{kept} {look}: {ev:?}");
            assert_eq!(s.record(TWO).unwrap().last_detected, frame(look), "{kept}");
        }
        assert_eq!(state(&s, TWO), TrackState::Tracking, "{kept}");
    }
}

/// What a look boxes under a second prompt, on a subject it has just
/// found under the first, is that subject. A subject of the second
/// prompt that stands beside it and was missed by this look overlaps
/// the box enough for a match; it used to take it, and jumped onto its
/// neighbour.
#[test]
fn a_neighbour_does_not_jump_onto_a_box_seen_under_another_prompt() {
    let mut s = store();
    let (a, b) = (person(0.3, 0.5), person(0.35, 0.5));
    assert!(a.iou(&b) >= s.config().match_iou);
    let apart = [person_det("person", a), person_det("speaker", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    assert_eq!((on_box(&s, a), on_box(&s, b)), (ONE, TWO));
    run(&mut s, 1..=10, |_| vec![track(ONE, a), track(TWO, b)]);
    s.ingest_detections(frame(10), &apart);
    run(&mut s, 11..=20, |_| vec![track(ONE, a), track(TWO, b)]);
    // This look finds the first performer under both prompts, and
    // misses the second.
    let both = [person_det("person", a), person_det("speaker", a)];
    let ev = s.ingest_detections(frame(20), &both);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(TWO).unwrap().bbox, b);
    assert_eq!(s.record(TWO).unwrap().last_detected, frame(10));
    assert!(s.record(ONE).unwrap().answers(&q("speaker")));
}
