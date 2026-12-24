//! Places: a detection goes to what the store already knows at its place,
//! a narrow subject or a bystander, with the batch taken as a whole; a
//! second box on a narrow thing is no second thing; and whoever is found
//! beside a bystander is not the bystander.

use std::time::Duration;

use ac_core::{Point, Rect, SubjectId};

use super::{body, capped, low_floor, scored, second, second_unseen};
use crate::associate::places::beside;
use crate::testkit::*;
use crate::{Detection, StoreConfig, StoreEvent, SubjectRecord, SubjectStore};

/// `px` pixels of a picture 1280 wide, as a fraction of its width.
fn px(px: f64) -> f64 {
    px / 1280.0
}

/// A microphone's box centred at `(x, y)`: ten pixels wide in a picture
/// of 1280, too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// Microphone A, the best-scoring, found `dx` pixels right of its place.
fn a(dx: f64) -> Detection {
    scored("microphone", mic(0.290 + px(dx), 0.4), 0.60)
}

/// Microphone B, whose place is nineteen pixels to the right of A's,
/// found `dx` pixels right of it.
fn b(dx: f64) -> Detection {
    scored("microphone", mic(0.290 + px(19.0 + dx), 0.4), 0.40)
}

/// Microphone C, far from both.
fn c() -> Detection {
    scored("microphone", mic(0.600, 0.4), 0.50)
}

/// Two slots, held by A (subject 1) and C (subject 2), while B stands by
/// beside A. Five looks have found all three where they are.
fn neighbours() -> SubjectStore {
    let mut s = capped(2);
    for look in 0..5 {
        second(&mut s, f64::from(look), &[a(0.0), b(0.0), c()]);
    }
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
    assert_eq!(s.bystanders.len(), 1);
    s
}

/// Subjects created and retired by `events`.
fn changes(events: &[StoreEvent]) -> (Vec<SubjectId>, Vec<SubjectId>) {
    (created(events), retired(events))
}

/// A microphone fourteen pixels wide, just wide enough for a tracker,
/// found `dx` pixels right of its place.
fn tracked(dx: f64) -> Detection {
    let at = Point {
        x: 0.290 + px(dx),
        y: 0.4,
    };
    scored("microphone", Rect::from_center(at, px(14.0), 0.055), 0.60)
}

/// Another such microphone, far from the first.
fn far() -> Detection {
    let at = Point { x: 0.600, y: 0.4 };
    scored("microphone", Rect::from_center(at, px(14.0), 0.055), 0.50)
}

/// Two slots, held by the two microphones wide enough for a tracker
/// (subjects 1 and 2), after five looks.
fn two_tracked() -> SubjectStore {
    let mut s = capped(2);
    for look in 0..5 {
        second(&mut s, f64::from(look), &[tracked(0.0), far()]);
    }
    assert!(s.records().all(|r| r.tracker_running), "both are tracked");
    s
}

/// One detector pass at `now` seconds and the nine frames after it, in
/// which every running tracker has its subject where `tracker` says.
fn second_with(
    s: &mut SubjectStore,
    now: f64,
    dets: &[Detection],
    tracker: impl Fn(&SubjectRecord) -> Rect,
) -> Vec<StoreEvent> {
    let mut events = s.ingest_detections(t(now), dets);
    for frame in 1..10 {
        let at = t(now + 0.1 * f64::from(frame));
        let tracks: Vec<_> = s
            .records()
            .filter(|r| r.tracker_running)
            .map(|r| track(r.id(), tracker(r)))
            .collect();
        s.ingest_tracks(at, &tracks);
        events.extend(s.tick(at));
    }
    events
}

/// A tracker that has subject 1 at `bbox` and holds every other subject
/// where it is.
fn first_at(bbox: Rect) -> impl Fn(&SubjectRecord) -> Rect {
    move |r| {
        if r.id() == SubjectId(1) {
            bbox
        } else {
            r.subject.bbox
        }
    }
}

/// A person's box centred at `x`.
fn someone(x: f64) -> Rect {
    Rect::from_center(Point { x, y: 0.5 }, 0.10, 0.3)
}

/// A look puts both A's and B's box six pixels to the right. A's is then
/// nearer to where B was last found than B's own, and nearer to that
/// than to A's subject. Taken for B it was barred from its subject,
/// known by B's looks, and given C's slot.
#[test]
fn a_subjects_own_box_a_few_pixels_aside_is_not_the_stand_beside_it() {
    let mut s = neighbours();
    let ev = second(&mut s, 5.0, &[a(-2.5), b(-6.0), c()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    let ev = second(&mut s, 6.0, &[a(6.0), b(6.0), c()]);
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    // A's subject is on A's box, found by this look.
    let first = s.record(SubjectId(1)).unwrap();
    assert_eq!(first.subject.bbox, a(6.0).bbox);
    assert_eq!(first.last_detected, t(6.0));
    // And B is the one thing standing by, as it has since the first look.
    assert_eq!(s.bystanders.len(), 1);
    let stander = &s.bystanders[0];
    assert_eq!(
        (stander.bbox, stander.since, stander.seen),
        (b(6.0).bbox, t(0.0), t(6.0))
    );
    for look in 7..20 {
        let ev = second(&mut s, f64::from(look), &[a(0.0), b(0.0), c()]);
        assert_eq!(changes(&ev), (vec![], vec![]), "look {look}");
    }
    assert_eq!(s.bystanders.len(), 1);
}

/// The other way round: the look misses A and finds B seven pixels to
/// the left, within reach of A's box but nearer to its own place. It is
/// B, and A's subject stays where it is.
#[test]
fn the_stand_whose_box_shifted_is_not_the_microphone_the_look_missed() {
    let mut s = neighbours();
    let ev = second(&mut s, 5.0, &[b(-7.0), c()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    let first = s.record(SubjectId(1)).unwrap();
    assert_eq!(
        (first.subject.bbox, first.last_detected),
        (a(0.0).bbox, t(4.0))
    );
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].bbox, b(-7.0).bbox);
    // With no stand beside it, the same box is the microphone itself,
    // found a few pixels aside.
    let mut s = capped(2);
    for look in 0..5 {
        second(&mut s, f64::from(look), &[a(0.0), c()]);
    }
    let ev = second(&mut s, 5.0, &[b(-7.0), c()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    let first = s.record(SubjectId(1)).unwrap();
    assert_eq!(
        (first.subject.bbox, first.last_detected),
        (b(-7.0).bbox, t(5.0))
    );
    assert!(s.bystanders.is_empty());
}

/// A microphone fourteen pixels wide is just wide enough for a tracker.
/// Found eight pixels aside, its box shares 6/22 of its area with its
/// subject's, under `match_iou`: it was left over as a new thing, and
/// known the second time that happened.
#[test]
fn a_narrow_subject_with_a_tracker_is_found_a_few_pixels_aside() {
    let mut s = two_tracked();
    assert!(tracked(0.0).bbox.iou(&tracked(8.0).bbox) < s.config().match_iou);
    for look in 5..9 {
        let dx = if look % 2 == 1 { 8.0 } else { 0.0 };
        let ev = second(&mut s, f64::from(look), &[tracked(dx), far()]);
        assert_eq!(changes(&ev), (vec![], vec![]), "look {look}");
        assert_eq!(
            s.record(SubjectId(1)).unwrap().last_detected,
            t(f64::from(look))
        );
        assert!(s.bystanders.is_empty(), "look {look}");
    }
}

/// Such a subject is where the detector last put it or where its tracker
/// has it, as in matching, and a box a few pixels from either is its
/// own.
///
/// So it is for a subject whose shots the operator hid, and there the
/// place alone says so: a subject that a look did not find where its
/// tracker has it goes with a box of its prompt within a width
/// ([`crate::associate::reidentify`]), but a hidden one is left alone.
#[test]
fn a_narrow_subject_is_found_beside_where_the_detector_or_its_tracker_has_it() {
    // The tracker has slid six pixels to the right, and the look finds
    // the microphone eight pixels left of where the last one put it; or
    // the tracker has carried it twenty pixels to the right, and the look
    // finds it eight pixels further on.
    for (tracker, found, hidden) in [
        (6.0, -8.0, false),
        (20.0, 28.0, false),
        (6.0, -8.0, true),
        (20.0, 28.0, true),
    ] {
        let mut s = two_tracked();
        s.set_hidden(SubjectId(1), hidden).unwrap();
        let dets = [tracked(0.0), far()];
        second_with(&mut s, 5.0, &dets, first_at(tracked(tracker).bbox));
        let (rec, found) = (s.record(SubjectId(1)).unwrap(), tracked(found));
        let (here, anchor) = (rec.predicted(t(6.0)), rec.motion.anchor);
        // One of the two places explains the box, and the other does not.
        assert!(beside(&here, &found.bbox).is_some() != beside(&anchor, &found.bbox).is_some());
        let ev = second(&mut s, 6.0, &[found.clone(), far()]);
        assert_eq!(changes(&ev), (vec![], vec![]), "{tracker} {hidden}");
        assert!(s.bystanders.is_empty(), "{tracker} {hidden}");
        let rec = s.record(SubjectId(1)).unwrap();
        assert_eq!((rec.subject.bbox, rec.last_detected), (found.bbox, t(6.0)));
    }
}

/// Of two boxes near such a subject it takes the one nearest to either
/// place it may be at.
#[test]
fn of_two_boxes_a_narrow_subject_takes_the_one_nearest_to_either_place() {
    let mut s = two_tracked();
    let dets = [tracked(0.0), far()];
    second_with(&mut s, 5.0, &dets, first_at(tracked(4.0).bbox));
    // The left one is 8.5 pixels from where the detector last put it and
    // 12.5 from where the tracker has it; the right one is 10.5 pixels
    // from the tracker's place, and too far from the detector's.
    let (left, right) = (tracked(-8.5), tracked(14.5));
    let rec = s.record(SubjectId(1)).unwrap();
    let (here, anchor) = (rec.predicted(t(6.0)), rec.motion.anchor);
    assert!(beside(&here, &left.bbox).is_some() && beside(&anchor, &left.bbox).is_some());
    assert!(beside(&here, &right.bbox).is_some() && beside(&anchor, &right.bbox).is_none());
    let ev = second(&mut s, 6.0, &[right.clone(), left.clone(), far()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, left.bbox);
    // The other box is something else, first seen by this look.
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].bbox, right.bbox);
}

/// The same through another prompt that the subject answers. "A stand"
/// finds the microphone's box too, and on one look it alone finds it,
/// eight pixels aside. A subject whose shots the operator hid is found
/// so as well, and for it nothing but its place makes the box its own.
#[test]
fn a_narrow_subject_is_found_a_few_pixels_aside_by_another_of_its_prompts() {
    for hidden in [false, true] {
        let mut s = capped(2);
        let stand = |dx: f64| Detection {
            query: q("stand"),
            score: 0.50,
            ..tracked(dx)
        };
        for look in 0..5 {
            let all = [tracked(0.0), stand(0.0), far()];
            second(&mut s, f64::from(look), &all);
        }
        assert_eq!(s.len(), 2);
        assert!(s.record(SubjectId(1)).unwrap().answers(&q("stand")));
        s.set_hidden(SubjectId(1), hidden).unwrap();
        let ev = second(&mut s, 5.0, &[stand(8.0), far()]);
        assert_eq!(changes(&ev), (vec![], vec![]), "{hidden}");
        assert!(s.bystanders.is_empty(), "{hidden}");
        let rec = s.record(SubjectId(1)).unwrap();
        assert_eq!(
            (rec.subject.bbox, rec.last_detected),
            (stand(8.0).bbox, t(5.0))
        );
    }
}

/// A lost subject on a narrow thing is found again by a box a few pixels
/// aside, as it would be by one that overlaps it; of a tracking and a
/// lost subject about as near, the tracking one keeps the box.
#[test]
fn a_lost_narrow_subject_is_found_again_a_few_pixels_aside() {
    let mut s = capped(2);
    for look in 0..2 {
        second(&mut s, f64::from(look), &[a(0.0), c()]);
    }
    // Nothing finds A for ten seconds: its subject is lost, for longer
    // than re-identification would bring it back.
    for look in 2..12 {
        second(&mut s, f64::from(look), &[c()]);
    }
    let lost = s.record(SubjectId(1)).unwrap().lost_since.expect("lost");
    assert!(t(12.0) - lost > s.config().reidentify_within);
    let ev = second(&mut s, 12.0, &[a(7.0), c()]);
    assert_eq!(recovered(&ev), vec![SubjectId(1)]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, a(7.0).bbox);

    // A lost subject six pixels to one side of a box and a tracking one
    // eight pixels to the other: it is the tracking one's, as in
    // matching, where being lost costs as much as a tenth of overlap.
    let mut s = capped(3);
    let (left, right) = (a(0.0), a(14.0));
    second(&mut s, 0.0, &[left.clone(), right.clone()]);
    second(&mut s, 1.0, &[left.clone(), right.clone()]);
    for look in 2..7 {
        second(&mut s, f64::from(look), std::slice::from_ref(&right));
    }
    assert!(!s.record(SubjectId(1)).unwrap().is_tracking());
    let ev = second(&mut s, 7.0, &[a(6.0)]);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(2)).unwrap().subject.bbox, a(6.0).bbox);
}

/// A second box on a subject's microphone, six pixels aside, which a
/// detector's own suppression lets through for a box this narrow. It was
/// left over, known the second time, and took C's slot.
#[test]
fn a_second_box_on_a_narrow_thing_is_no_second_thing() {
    let mut s = capped(2);
    let twin = scored("microphone", mic(0.290 + px(6.0), 0.4), 0.58);
    assert!(a(0.0).bbox.iou(&twin.bbox) < s.config().match_iou);
    for look in 0..5 {
        second(&mut s, f64::from(look), &[a(0.0), c()]);
    }
    for look in 5..11 {
        let mut dets = vec![a(0.0), c()];
        if look % 2 == 1 {
            dets.push(twin.clone());
        }
        let ev = second(&mut s, f64::from(look), &dets);
        assert_eq!(changes(&ev), (vec![], vec![]), "look {look}");
        assert!(s.bystanders.is_empty(), "look {look}");
    }
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, a(0.0).bbox);
}

/// Nor is it in a store that re-identifies nobody, where the phase
/// after this one is skipped.
#[test]
fn a_second_box_is_dropped_where_nobody_is_reidentified() {
    let mut s = store_with(StoreConfig {
        max_subjects: 2,
        reidentify_within: Duration::ZERO,
        ..StoreConfig::default()
    });
    let twin = scored("microphone", mic(0.290 + px(6.0), 0.4), 0.58);
    for look in 0..5 {
        second(&mut s, f64::from(look), &[a(0.0), c()]);
    }
    let ev = second(&mut s, 5.0, &[a(0.0), twin, c()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    assert!(s.bystanders.is_empty());
}

/// A second box is nothing, so nothing is a second box of it: a third
/// box ten pixels beyond it, twenty from the subject's own, is a thing
/// by itself.
#[test]
fn a_box_beside_a_second_box_only_is_a_thing_of_its_own() {
    let mut s = capped(2);
    for look in 0..5 {
        second(&mut s, f64::from(look), &[a(0.0), c()]);
    }
    let twin = scored("microphone", mic(0.290 + px(10.0), 0.4), 0.58);
    let third = scored("microphone", mic(0.290 + px(20.0), 0.4), 0.40);
    let ev = second(&mut s, 5.0, &[a(0.0), third.clone(), twin, c()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].bbox, third.bbox);
}

/// Two boxes on one narrow thing that nothing knows yet: the better one
/// is the thing, whatever order the detector names them in.
#[test]
fn of_two_new_boxes_on_one_narrow_thing_the_better_is_the_thing() {
    for swapped in [false, true] {
        let mut s = store();
        let weak = scored("microphone", mic(0.3, 0.4), 0.5);
        let strong = scored("microphone", mic(0.3 + px(6.0), 0.4), 0.6);
        let mut dets = vec![weak, strong.clone()];
        if swapped {
            dets.swap(0, 1);
        }
        let ev = second(&mut s, 0.0, &dets);
        assert_eq!(created(&ev), vec![SubjectId(1)], "{swapped}");
        assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, strong.bbox);
        assert!(s.bystanders.is_empty());
    }
    // Equal scores: the first named.
    let mut s = store();
    let pair = [
        scored("microphone", mic(0.3, 0.4), 0.5),
        scored("microphone", mic(0.3 + px(6.0), 0.4), 0.5),
    ];
    second(&mut s, 0.0, &pair);
    assert_eq!(s.len(), 1);
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, pair[0].bbox);
}

/// What is no second box: one of another prompt, one at another level,
/// one further aside than half a bearer's width, and any box wide enough
/// for overlap to tell two things apart.
#[test]
fn another_prompt_level_or_place_and_any_wide_box_is_a_thing_of_its_own() {
    let first = scored("microphone", mic(0.3, 0.4), 0.6);
    let others = [
        scored("cable", mic(0.3 + px(6.0), 0.4), 0.5),
        scored("microphone", mic(0.3 + px(6.0), 0.46), 0.5),
        scored("microphone", mic(0.3 + px(13.0), 0.4), 0.5),
    ];
    for other in others {
        let mut s = store();
        let ev = second(&mut s, 0.0, &[first.clone(), other.clone()]);
        assert_eq!(created(&ev).len(), 2, "{other:?}");
    }
    // Two guitars, one half covering the other.
    let mut s = store();
    let guitars = [
        scored("guitar", person(0.30, 0.3), 0.6),
        scored("guitar", person(0.33, 0.3), 0.5),
    ];
    assert_eq!(created(&second(&mut s, 0.0, &guitars)).len(), 2);
}

/// A second box on a stand that has no subject, on a look that misses
/// the microphone next to it: thirteen pixels from that one's subject,
/// well within a walk. It continues nothing, and was free to carry the
/// subject off.
#[test]
fn a_second_box_on_a_bystander_carries_no_subject_off() {
    let mut s = neighbours();
    let twin = scored("microphone", mic(0.290 + px(13.0), 0.4), 0.38);
    let ev = second(&mut s, 5.0, &[b(0.0), twin, c()]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, a(0.0).bbox);
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].bbox, b(0.0).bbox);
}

/// Two slots: a speaker (subject 1) and someone else (subject 2). A
/// third person, weaker than both, has stood by at x = 0.50 all along.
/// The speaker is out of sight for two looks and is found again beside
/// the one standing by, their boxes overlapping by a third (or not at
/// all). Returns what the ten looks from then on reported, and the
/// store.
fn found_beside(x: f64) -> (Vec<StoreEvent>, SubjectStore) {
    let mut s = low_floor(2);
    let other = body("person", someone(0.90), 0.50);
    let stander = body("person", someone(0.50), 0.30);
    let speaker = |x: f64| body("person", someone(x), 0.60);
    for look in 0..4 {
        let all = [speaker(0.20), other.clone(), stander.clone()];
        second(&mut s, f64::from(look), &all);
    }
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, someone(0.20));
    for look in 4..6 {
        let seen = [other.clone(), stander.clone()];
        second_unseen(&mut s, f64::from(look), &seen, &[SubjectId(1)]);
    }
    assert!(!s.record(SubjectId(1)).unwrap().is_tracking());
    let mut events = Vec::new();
    for look in 6..16 {
        let all = [speaker(x), other.clone(), stander.clone()];
        events.extend(second(&mut s, f64::from(look), &all));
    }
    (events, s)
}

/// When every detection at a bystander's place counted as the bystander,
/// the speaker was barred from their own subject, took the other
/// performer's slot a look later, and their old subject was retired.
#[test]
fn someone_found_again_beside_a_bystander_is_still_themselves() {
    for x in [0.45, 0.36] {
        let (events, s) = found_beside(x);
        assert_eq!(changes(&events), (vec![], vec![]), "x = {x}");
        assert_eq!(recovered(&events), vec![SubjectId(1)], "x = {x}");
        assert!((cx(&s, SubjectId(1)) - x).abs() < 1e-9);
        // The one standing by still does, as since the first look.
        assert_eq!(s.bystanders.len(), 1);
        assert_eq!(s.bystanders[0].since, t(0.0));
    }
}

/// A detection continues one bystander, the nearest, and only that one's
/// history counts. The speaker of [`found_beside`] is out of sight; a
/// look finds a part of somebody (a box of another kind, which is nobody
/// whole) at x = 0.58, near the one standing by at 0.50. The next look
/// misses the one standing by and finds the speaker, whole, between the
/// two places and nearer the newer. That place was first left over after
/// the speaker was last found: it bars nothing, and it is somebody's now.
#[test]
fn only_the_bystander_a_detection_continues_bars_it() {
    let mut s = low_floor(2);
    let other = body("person", someone(0.90), 0.50);
    let stander = body("person", someone(0.50), 0.30);
    for look in 0..4 {
        let all = [
            body("person", someone(0.20), 0.60),
            other.clone(),
            stander.clone(),
        ];
        second(&mut s, f64::from(look), &all);
    }
    let id = SubjectId(1);
    second_unseen(&mut s, 4.0, &[other.clone(), stander.clone()], &[id]);
    let part = scored("person", someone(0.58), 0.55);
    second_unseen(&mut s, 5.0, &[other.clone(), stander, part], &[id]);
    assert_eq!(s.bystanders.len(), 2);
    let whole = body("person", someone(0.545), 0.60);
    let ev = second(&mut s, 6.0, &[other, whole.clone()]);
    assert_eq!(recovered(&ev), vec![id]);
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, whole.bbox);
    // Only the one who has stood by since the first look still does.
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].since, t(0.0));
}

/// The same through another prompt. One slot, held by a speaker at
/// x = 0.20 (subject 1, what `stage` names first), on a stage that three
/// more looks find as `stage` shows it. The speaker is then out of sight
/// for two looks, which find the rest of the stage. `again` is what the
/// next look shows. Returns whether it brought the speaker's subject
/// back, and where that is.
fn speaker_back(stage: &[Detection], again: &[Detection]) -> (bool, f64) {
    let mut s = low_floor(1);
    second(&mut s, 0.0, &stage[..1]);
    for look in 1..4 {
        second(&mut s, f64::from(look), stage);
    }
    let id = SubjectId(1);
    assert_eq!(s.record(id).unwrap().subject.bbox, someone(0.20));
    assert_eq!(s.len(), 1);
    let rest: Vec<Detection> = stage
        .iter()
        .filter(|d| d.bbox != someone(0.20))
        .cloned()
        .collect();
    for look in 4..6 {
        second_unseen(&mut s, f64::from(look), &rest, &[id]);
    }
    assert!(!s.record(id).unwrap().is_tracking());
    let ev = second(&mut s, 6.0, again);
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    (recovered(&ev) == vec![id], cx(&s, id))
}

#[test]
fn what_another_prompt_finds_beside_a_bystander_is_not_the_bystander() {
    // "A person" and "a speaker" both find the speaker; someone "a
    // person" alone finds stands by.
    let stander = body("person", someone(0.50), 0.30);
    let stage = [
        body("person", someone(0.20), 0.60),
        body("speaker", someone(0.20), 0.50),
        stander.clone(),
    ];
    // "A speaker" finds the speaker beside the one standing by, whom
    // "a person" finds too: two boxes, two people.
    let beside = body("speaker", someone(0.45), 0.50);
    let (back, x) = speaker_back(&stage, &[stander.clone(), beside.clone()]);
    assert!(back && (x - 0.45).abs() < 1e-9, "{back} {x}");
    // "A speaker" finds the very box "a person" finds: the one standing
    // by, seen through another prompt, and not the speaker.
    let same = body("speaker", someone(0.50), 0.50);
    let (back, x) = speaker_back(&stage, &[stander.clone(), same.clone()]);
    assert!(!back && (x - 0.20).abs() < 1e-9, "{back} {x}");
    // "A person" misses the one standing by this time. Then the place is
    // all there is to go by, and a box at it is taken for them.
    let (back, x) = speaker_back(&stage, &[beside]);
    assert!(!back && (x - 0.20).abs() < 1e-9, "{back} {x}");

    // What stands by is a part of somebody, a box of another kind: the
    // whole person "a speaker" finds in that box is not that.
    let part = scored("person", someone(0.50), 0.30);
    let stage = [stage[0].clone(), stage[1].clone(), part.clone()];
    let (back, x) = speaker_back(&stage, &[part, same.clone()]);
    assert!(back && (x - 0.50).abs() < 1e-9, "{back} {x}");

    // "A person" has never found the speaker, so nothing says that what
    // it finds is what "a speaker" finds: its bystander bars nothing.
    let stage = [body("speaker", someone(0.20), 0.50), stander.clone()];
    let (back, x) = speaker_back(&stage, &[stander, same]);
    assert!(back && (x - 0.50).abs() < 1e-9, "{back} {x}");
}

/// Nor does what another prompt first found after the look that last
/// found the subject. The speaker steps aside faster than their tracker
/// follows: "a person" finds them at x = 0.50 while their subject is
/// still held where it was, and a look later "a speaker" alone does.
#[test]
fn what_another_prompt_first_found_since_the_subjects_last_look_bars_nothing() {
    let mut s = low_floor(1);
    let speaker = [
        body("person", someone(0.20), 0.60),
        body("speaker", someone(0.20), 0.50),
    ];
    for look in 0..4 {
        second(&mut s, f64::from(look), &speaker);
    }
    let id = SubjectId(1);
    let aside = body("person", someone(0.50), 0.30);
    let ev = second_unseen(&mut s, 4.0, &[aside], &[id]);
    assert_eq!(changes(&ev), (vec![], vec![]));
    assert_eq!(s.bystanders.len(), 1);
    assert!(!s.record(id).unwrap().is_tracking());
    let ev = second(&mut s, 5.0, &[body("speaker", someone(0.50), 0.50)]);
    assert_eq!(recovered(&ev), vec![id]);
    assert!((cx(&s, id) - 0.50).abs() < 1e-9);
    assert!(s.bystanders.is_empty());
}

/// A stage of narrow things in pairs, nineteen pixels apart, whose boxes
/// shake by up to six pixels from look to look, each found by every
/// look: nothing may change, whichever of a pair holds the slot.
#[test]
fn a_stage_of_shaking_narrow_boxes_keeps_every_subject() {
    /// The next number in `-1.0..1.0` (xorshift64*).
    fn sym(state: &mut u64) -> f64 {
        *state ^= *state >> 12;
        *state ^= *state << 25;
        *state ^= *state >> 27;
        let unit = (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64;
        2.0 * unit - 1.0
    }
    for seed in 0..40u64 {
        let mut state = seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        // Four pairs; three slots, so that most things stand by.
        let mut s = capped(3);
        let places: Vec<(f64, f32)> = (0..8u32)
            .map(|n| {
                let pair = f64::from(n / 2);
                let x = 0.1 + 0.2 * pair + px(19.0) * f64::from(n % 2);
                (x, 0.40 + 0.03 * n as f32)
            })
            .collect();
        // Each subject and the place it was admitted at.
        let mut homes: Vec<(SubjectId, f64)> = Vec::new();
        for look in 0..60u32 {
            let shake = if look < 5 { 0.0 } else { 6.0 };
            let dets: Vec<Detection> = places
                .iter()
                .map(|&(x, score)| {
                    let x = x + px(shake * sym(&mut state));
                    scored("microphone", mic(x, 0.4), score)
                })
                .collect();
            let ev = second(&mut s, f64::from(look), &dets);
            if look == 4 {
                homes = s
                    .records()
                    .map(|r| (r.id(), r.subject.bbox.center().x))
                    .collect();
                assert_eq!(homes.len(), 3);
            }
            if look >= 5 {
                assert_eq!(changes(&ev), (vec![], vec![]), "seed {seed}, look {look}");
            }
        }
        assert_eq!(s.bystanders.len(), 5, "seed {seed}");
        for (id, home) in homes {
            let rec = s.record(id).expect("still there");
            let aside = (rec.subject.bbox.center().x - home).abs();
            assert!(
                aside <= px(6.0) + 1e-12,
                "seed {seed}: {id:?} is {aside} aside"
            );
            assert_eq!(rec.last_detected, t(59.0), "seed {seed}");
        }
    }
}
