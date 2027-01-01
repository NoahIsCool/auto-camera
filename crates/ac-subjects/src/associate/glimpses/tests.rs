//! Glimpses: whom a faint box may speak for, what it leaves alone, and
//! the clock of a subject that only the detector observes.

use ac_core::{Extent, Point, Rect, SubjectId, TrackState};

use super::super::places::same_place;
use crate::testkit::*;
use crate::{Detection, StoreConfig, StoreEvent, SubjectStore};

/// A guitar's box centred at `(x, y)`.
fn guitar(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.12, 0.2)
}

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// A faint box of `query` at `bbox`, boxing an object: a detection that
/// scored under its threshold.
fn faint(query: &str, bbox: Rect) -> Detection {
    Detection {
        score: 0.2,
        ..det(query, bbox)
    }
}

/// A faint box of `query` at `bbox`, boxing a whole person.
fn faint_person(query: &str, bbox: Rect) -> Detection {
    Detection {
        score: 0.1,
        ..person_det(query, bbox)
    }
}

/// A store whose one subject the passes at 0 s and 1 s found at the box
/// of `found`, so that it is confirmed. Its tracker runs.
fn seen_twice(found: &Detection) -> (SubjectStore, SubjectId) {
    let mut s = store();
    let id = created(&s.ingest_detections(t(0.0), std::slice::from_ref(found)))[0];
    s.ingest_detections(t(1.0), std::slice::from_ref(found));
    let rec = s.record(id).expect("a live subject");
    assert!(rec.confirmed && rec.is_tracking() && rec.tracker_running);
    (s, id)
}

/// Everything the store holds, as text, with every glimpse taken out:
/// what a glimpse must leave as it was.
fn but_for_glimpses(s: &SubjectStore) -> String {
    let mut s = s.clone();
    for rec in s.subjects.values_mut() {
        rec.last_glimpsed = None;
    }
    format!("{s:?}")
}

/// When subject `id` was last glimpsed.
fn glimpsed_at(s: &SubjectStore, id: SubjectId) -> Option<std::time::Duration> {
    s.record(id).expect("a live subject").last_glimpsed
}

/// The pass at 2 s does not find the guitar that two passes found, and
/// has a faint guitar a little aside of it: the subject is glimpsed.
/// Nothing but the time of its last glimpse changes, in its record or
/// anywhere in the store.
#[test]
fn a_faint_box_where_a_missed_subject_stands_glimpses_it() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    s.ingest_detections(t(2.0), &[]);
    let before = s.clone();

    let glimpsed = s.ingest_glimpses(t(2.0), &[], &[faint("guitar", guitar(0.32, 0.5))]);

    assert_eq!(glimpsed, [id]);
    let rec = s.record(id).expect("a live subject");
    assert_eq!(rec.last_glimpsed, Some(t(2.0)));
    assert_eq!(rec.last_vouched(), t(2.0));
    assert_eq!(rec.last_detected, t(1.0), "a glimpse is no detection");
    let mut want = before.record(id).expect("a live subject").clone();
    assert_eq!(want.last_vouched(), t(1.0));
    want.last_glimpsed = Some(t(2.0));
    assert_eq!(*rec, want, "only the glimpse's time changed");
    assert_eq!(but_for_glimpses(&s), but_for_glimpses(&before));
}

/// Faint boxes where no subject is change nothing at all, however often
/// they come: no subject, no bystander, no score.
#[test]
fn faint_boxes_where_no_subject_is_change_nothing() {
    let (mut s, _) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let before = format!("{s:?}");
    let elsewhere = [
        faint("guitar", guitar(0.7, 0.5)),
        faint("guitar", guitar(0.3, 0.85)),
        faint("microphone", mic(0.5, 0.3)),
    ];
    for pass in 2..12 {
        let glimpsed = s.ingest_glimpses(t(f64::from(pass)), &[], &elsewhere);
        assert!(glimpsed.is_empty(), "pass {pass}: {glimpsed:?}");
    }
    assert_eq!(format!("{s:?}"), before);
    assert_eq!(ids(&s).len(), 1);
}

/// A pass without faint boxes glimpses nobody, whatever it found.
#[test]
fn a_pass_without_faint_boxes_changes_nothing() {
    let found = det("guitar", guitar(0.3, 0.5));
    let (mut s, _) = seen_twice(&found);
    let before = format!("{s:?}");
    assert!(s.ingest_glimpses(t(2.0), &[], &[]).is_empty());
    assert!(s.ingest_glimpses(t(2.0), &[found], &[]).is_empty());
    assert_eq!(format!("{s:?}"), before);
}

/// A subject that the pass found needs no glimpse and gets none, also
/// when the caller names nothing as found: the record says which pass
/// found it last.
#[test]
fn a_subject_the_pass_found_is_not_glimpsed() {
    let found = det("guitar", guitar(0.3, 0.5));
    let (mut s, id) = seen_twice(&found);
    s.ingest_detections(t(2.0), std::slice::from_ref(&found));
    // Wider than the guitar, so no part of what was found (less than half
    // of it lies inside), and on it all the same.
    let wide = faint(
        "guitar",
        Rect::from_center(guitar(0.3, 0.5).center(), 0.26, 0.2),
    );
    assert!(same_place(&guitar(0.3, 0.5), &wide.bbox, 0.3).is_some());

    for named in [vec![], vec![found]] {
        let glimpsed = s.ingest_glimpses(t(2.0), &named, std::slice::from_ref(&wide));
        assert!(glimpsed.is_empty(), "{glimpsed:?}");
    }
    assert_eq!(glimpsed_at(&s, id), None);
    // The next pass misses it, and the same box is its glimpse.
    assert_eq!(s.ingest_glimpses(t(3.0), &[], &[wide]), [id]);
}

/// A pass about an older frame than the subject's last finding says
/// nothing of it: a later pass has spoken. One about a frame between its
/// last finding and a later glimpse counts, and does not move the time of
/// the last glimpse back.
#[test]
fn a_late_pass_glimpses_only_those_no_later_pass_found() {
    let found = det("guitar", guitar(0.3, 0.5));
    let there = faint("guitar", guitar(0.3, 0.5));
    let (mut s, id) = seen_twice(&found);
    s.ingest_detections(t(3.0), std::slice::from_ref(&found));

    for late in [2.0, 3.0] {
        let glimpsed = s.ingest_glimpses(t(late), &[], std::slice::from_ref(&there));
        assert!(glimpsed.is_empty(), "the pass about {late} s: {glimpsed:?}");
    }
    assert_eq!(glimpsed_at(&s, id), None);

    assert_eq!(
        s.ingest_glimpses(t(5.0), &[], std::slice::from_ref(&there)),
        [id]
    );
    assert_eq!(s.ingest_glimpses(t(4.0), &[], &[there]), [id]);
    assert_eq!(glimpsed_at(&s, id), Some(t(5.0)), "never backwards");
    assert_eq!(s.record(id).expect("live").last_vouched(), t(5.0));
}

/// The later of the last finding and the last glimpse speaks for a
/// subject, whichever came last.
#[test]
fn the_last_word_for_a_subject_is_the_later_of_finding_and_glimpse() {
    let found = det("guitar", guitar(0.3, 0.5));
    let (mut s, id) = seen_twice(&found);
    let vouched = |s: &SubjectStore| s.record(id).expect("live").last_vouched();
    assert_eq!(vouched(&s), t(1.0), "never glimpsed: its last finding");
    s.ingest_glimpses(t(2.0), &[], &[faint("guitar", guitar(0.3, 0.5))]);
    assert_eq!(vouched(&s), t(2.0));
    s.ingest_detections(t(3.0), &[found]);
    assert_eq!(vouched(&s), t(3.0), "found after the glimpse");
    assert_eq!(glimpsed_at(&s, id), Some(t(2.0)));
}

/// One look is not a subject, and faint boxes do not make it one: a
/// subject that a single pass found is not glimpsed. Once the operator
/// has taken it up it is.
#[test]
fn a_subject_seen_by_one_look_is_not_glimpsed() {
    let mut s = store();
    let at = guitar(0.3, 0.5);
    let id = created(&s.ingest_detections(t(0.0), &[det("guitar", at)]))[0];
    assert!(!s.record(id).expect("live").confirmed);
    let there = faint("guitar", at);

    let glimpsed = s.ingest_glimpses(t(0.5), &[], std::slice::from_ref(&there));
    assert!(glimpsed.is_empty(), "{glimpsed:?}");
    assert_eq!(glimpsed_at(&s, id), None);

    s.reacquire(id, at, t(0.6)).expect("a live subject");
    assert_eq!(s.ingest_glimpses(t(0.7), &[], &[there]), [id]);
}

/// A lost subject is not glimpsed, and a faint box where it was lost
/// does not bring it back.
#[test]
fn a_lost_subject_is_neither_glimpsed_nor_recovered() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let events = s.tick(t(2.5));
    assert!(events.contains(&StoreEvent::Lost { id }), "{events:?}");
    let before = format!("{s:?}");

    let glimpsed = s.ingest_glimpses(t(3.0), &[], &[faint("guitar", guitar(0.3, 0.5))]);

    assert!(glimpsed.is_empty(), "{glimpsed:?}");
    assert_eq!(s.get(id).expect("kept").state, TrackState::Lost);
    assert_eq!(format!("{s:?}"), before);
}

/// An orphan, kept only because it is on air after its query was
/// removed, is not held by faint boxes of that query.
#[test]
fn an_orphan_is_not_glimpsed() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    s.set_protected(&[id].into());
    s.remove_query(&q("guitar"));
    assert!(s.record(id).expect("kept while on air").orphaned);

    let glimpsed = s.ingest_glimpses(t(2.0), &[], &[faint("guitar", guitar(0.3, 0.5))]);

    assert!(glimpsed.is_empty(), "{glimpsed:?}");
    assert_eq!(glimpsed_at(&s, id), None);
}

/// A faint box speaks for a subject of its own query and extent only.
#[test]
fn a_faint_box_of_another_query_or_extent_glimpses_nobody() {
    let at = guitar(0.3, 0.5);
    let (mut s, id) = seen_twice(&det("guitar", at));
    let others = [
        faint("microphone", at),
        faint("a guitar", at),
        faint_person("guitar", at),
    ];
    for other in others {
        let glimpsed = s.ingest_glimpses(t(2.0), &[], std::slice::from_ref(&other));
        assert!(glimpsed.is_empty(), "{other:?}: {glimpsed:?}");
    }
    assert_eq!(glimpsed_at(&s, id), None);
    assert_eq!(s.ingest_glimpses(t(2.0), &[], &[faint("guitar", at)]), [id]);
}

/// A subject that two prompts found is glimpsed by a faint box of either,
/// and once by a pass that has both.
#[test]
fn a_subject_of_two_queries_is_glimpsed_by_either_and_once() {
    let at = person(0.3, 0.5);
    let both = [person_det("person", at), person_det("guitarist", at)];
    let mut s = store();
    s.ingest_detections(t(0.0), &both);
    s.ingest_detections(t(1.0), &both);
    assert_eq!(ids(&s).len(), 1, "one person, two prompts");
    let id = ids(&s)[0];
    let queries = ["person", "guitarist"];
    assert!(
        queries
            .iter()
            .all(|name| s.record(id).expect("live").answers(&q(name)))
    );

    for (pass, name) in (2..).zip(queries) {
        let glimpsed = s.ingest_glimpses(t(f64::from(pass)), &[], &[faint_person(name, at)]);
        assert_eq!(glimpsed, [id], "a faint {name}");
    }
    let of_both = [faint_person("person", at), faint_person("guitarist", at)];
    assert_eq!(s.ingest_glimpses(t(4.0), &[], &of_both), [id]);
    assert_eq!(glimpsed_at(&s, id), Some(t(4.0)));
}

/// The faint box must lie where the subject's box is: overlap of the
/// matching gate, no less.
#[test]
fn a_faint_box_away_from_the_subject_glimpses_nobody() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let gate = StoreConfig::default().match_iou;
    // Shifted by 0.06 the boxes share a third of their union, by 0.07
    // not three tenths.
    let (near, far) = (guitar(0.36, 0.5), guitar(0.37, 0.5));
    assert!(guitar(0.3, 0.5).iou(&near) >= gate && guitar(0.3, 0.5).iou(&far) < gate);

    assert!(
        s.ingest_glimpses(t(2.0), &[], &[faint("guitar", far)])
            .is_empty()
    );
    assert_eq!(glimpsed_at(&s, id), None);
    assert_eq!(
        s.ingest_glimpses(t(2.0), &[], &[faint("guitar", near)]),
        [id]
    );
}

/// Two narrow boxes beside each other mark one place although they
/// hardly overlap, for a glimpse as for a detection: a microphone on its
/// stand is glimpsed by a faint box a few thousandths aside.
#[test]
fn a_narrow_thing_is_glimpsed_by_a_faint_box_beside_it() {
    let (mut s, id) = seen_twice(&det("microphone", mic(0.5, 0.3)));
    let beside = mic(0.506, 0.3);
    assert!(mic(0.5, 0.3).iou(&beside) < StoreConfig::default().match_iou);

    assert_eq!(
        s.ingest_glimpses(t(2.0), &[], &[faint("microphone", beside)]),
        [id]
    );
    let far = s.ingest_glimpses(t(3.0), &[], &[faint("microphone", mic(0.6, 0.3))]);
    assert!(far.is_empty(), "{far:?}");
}

/// The place is where the subject's box was on the pass's frame, as its
/// tracker had it, and never its anchor: the tracker has followed the
/// guitar from 0.3 to 0.6 since the frame at 2 s.
#[test]
fn the_place_is_the_subjects_box_on_the_passs_frame() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let steps = [
        (1.5, 0.3),
        (2.0, 0.3),
        (2.1, 0.36),
        (2.2, 0.42),
        (2.3, 0.48),
        (2.4, 0.54),
        (2.5, 0.6),
    ];
    for (at, x) in steps {
        s.ingest_tracks(t(at), &[track(id, guitar(x, 0.5))]);
    }
    let (old, new) = (
        faint("guitar", guitar(0.3, 0.5)),
        faint("guitar", guitar(0.6, 0.5)),
    );
    let glimpsed = |at: f64, faint: &Detection| {
        s.clone()
            .ingest_glimpses(t(at), &[], std::slice::from_ref(faint))
    };

    // The pass about the frame at 2 s, which arrives now.
    assert_eq!(glimpsed(2.0, &old), [id]);
    assert!(glimpsed(2.0, &new).is_empty());
    // The pass about the frame at 2.5 s: a faint box at the anchor, where
    // the guitar was found last, is not where its box is.
    assert!(glimpsed(2.5, &old).is_empty());
    assert_eq!(glimpsed(2.5, &new), [id]);
}

/// A store with a person at 0.3 and a twin of theirs: a second subject
/// whose tracker has drifted from 0.6 onto that person by 2 s. Both are
/// confirmed and tracked, and the pass about the frame at 2 s has not
/// been applied. Returns the store, the person's subject and the twin.
fn drifted_twin() -> (SubjectStore, SubjectId, SubjectId) {
    let (here, there) = (person(0.3, 0.5), person(0.6, 0.5));
    let both = [person_det("person", here), person_det("person", there)];
    let mut s = store();
    let made = created(&s.ingest_detections(t(0.0), &both));
    s.ingest_detections(t(1.0), &both);
    let (found_one, twin) = (made[0], made[1]);
    assert!((cx(&s, found_one) - 0.3).abs() < 1e-9);
    for step in 1..=10 {
        let at = 1.0 + 0.05 * f64::from(step);
        let x = 0.6 - 0.029 * f64::from(step);
        s.ingest_tracks(
            t(at),
            &[track(found_one, here), track(twin, person(x, 0.5))],
        );
    }
    s.ingest_tracks(
        t(2.0),
        &[track(found_one, here), track(twin, person(0.31, 0.5))],
    );
    (s, found_one, twin)
}

/// A subject on whose own box the pass found a box of its prompt, which
/// went to another, was *passed over*, and no faint box is its glimpse.
/// Here it is a twin: a second subject whose tracker has drifted onto a
/// person the pass found, which the missing detections are there to
/// remove. Neither the faint box on that person's head and shoulders
/// keeps it nor one that lies mostly beside what was found.
#[test]
fn a_subject_that_the_pass_passed_over_is_not_glimpsed() {
    let (mut s, _, twin) = drifted_twin();
    // The pass at 2 s finds the one person there is.
    let found = [person_det("person", person(0.3, 0.5))];
    s.ingest_detections(t(2.0), &found);
    let twin_now = s.record(twin).expect("still a subject");
    assert!(twin_now.is_tracking() && twin_now.last_detected < t(2.0));
    let head = faint_person(
        "person",
        Rect::from_center(Point { x: 0.3, y: 0.41 }, 0.1, 0.12),
    );
    let aside = faint_person("person", person(0.36, 0.5));
    let inside = aside
        .bbox
        .intersection(&found[0].bbox)
        .map_or(0.0, |i| i.area());
    assert!(inside / aside.bbox.area() < 0.5, "mostly beside the found");

    for faint in [head, aside] {
        // Without the word of what the pass found, the box would be the
        // twin's glimpse.
        let unnamed = s
            .clone()
            .ingest_glimpses(t(2.0), &[], std::slice::from_ref(&faint));
        assert_eq!(unnamed, [twin]);
        let glimpsed = s.ingest_glimpses(t(2.0), &found, &[faint]);
        assert!(glimpsed.is_empty(), "{glimpsed:?}");
    }
    assert_eq!(glimpsed_at(&s, twin), None);
}

/// Only a box of one of the subject's own prompts passes it over. The
/// guitar is glimpsed inside the box of the person who holds it, and with
/// a box of another prompt found right on it; the same box under its own
/// prompt passes it over.
#[test]
fn a_found_box_of_another_prompt_passes_nobody_over() {
    let (s, id) = seen_twice(&det("guitar", guitar(0.3, 0.55)));
    let there = faint("guitar", guitar(0.3, 0.55));
    let holder = person_det(
        "person",
        Rect::from_center(Point { x: 0.3, y: 0.5 }, 0.2, 0.6),
    );
    let bass = det("bass", guitar(0.3, 0.55));
    for other in [holder, bass] {
        assert_eq!(
            s.clone()
                .ingest_glimpses(t(2.0), &[other], std::slice::from_ref(&there)),
            [id]
        );
    }
    let own = det("guitar", guitar(0.3, 0.55));
    assert!(
        s.clone()
            .ingest_glimpses(t(2.0), &[own], &[there])
            .is_empty()
    );
}

/// A subject is passed over from the overlap of the matching gate on. A
/// found box of its prompt that overlaps its own box by less leaves the
/// faint box on it its glimpse, and one that overlaps it by the gate does
/// not, although it covers less than half of that faint box.
#[test]
fn a_subject_is_passed_over_from_the_overlap_of_the_matching_gate_on() {
    let (s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let gate = s.config().match_iou;
    let on_it = faint("guitar", guitar(0.3, 0.5));
    // Another guitar was found far away as well, and is named first.
    let far = det("guitar", guitar(0.8, 0.5));
    let run = |dx: f64| {
        let beside = det("guitar", guitar(0.3 + dx, 0.5));
        let overlap = guitar(0.3, 0.5).iou(&beside.bbox);
        let found = [far.clone(), beside];
        let glimpsed = s
            .clone()
            .ingest_glimpses(t(2.0), &found, std::slice::from_ref(&on_it));
        (overlap, glimpsed)
    };
    let (under, glimpsed) = run(0.066);
    assert!(under < gate && under > gate - 0.02, "{under}");
    assert_eq!(glimpsed, [id]);
    let (over, glimpsed) = run(0.063);
    assert!(over >= gate && over < gate + 0.02, "{over}");
    assert!(glimpsed.is_empty(), "{glimpsed:?}");
}

/// Overlap alone passes a subject over, not the nearness that makes one
/// place of two narrow boxes: two microphones beside each other are two
/// things. The one that the pass did not find is glimpsed by the faint
/// box on it although the other was found a few thousandths aside.
#[test]
fn a_narrow_thing_is_not_passed_over_by_one_found_beside_it() {
    let (s, id) = seen_twice(&det("microphone", mic(0.3, 0.5)));
    let gate = s.config().match_iou;
    let beside = det("microphone", mic(0.306, 0.5));
    assert!(mic(0.3, 0.5).iou(&beside.bbox) < gate);
    assert!(
        same_place(&mic(0.3, 0.5), &beside.bbox, gate).is_some(),
        "one place, for a detection"
    );
    let on_it = faint("microphone", mic(0.3, 0.5));
    let glimpsed = s.clone().ingest_glimpses(t(2.0), &[beside], &[on_it]);
    assert_eq!(glimpsed, [id]);
}

/// Passed over is read where the subject's box was on the pass's frame,
/// as its place is: the tracker has followed the guitar from 0.3 to 0.6
/// since the frame at 2 s. A guitar found at 0.3 by the pass about that
/// frame passes it over; by a pass about the frame at 2.5 s it does not.
#[test]
fn passed_over_is_read_on_the_passs_frame() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let steps = [
        (1.5, 0.3),
        (2.0, 0.3),
        (2.1, 0.36),
        (2.2, 0.42),
        (2.3, 0.48),
        (2.4, 0.54),
        (2.5, 0.6),
    ];
    for (at, x) in steps {
        s.ingest_tracks(t(at), &[track(id, guitar(x, 0.5))]);
    }
    let where_it_was = [det("guitar", guitar(0.3, 0.5))];
    let glimpsed = |at: f64, x: f64| {
        s.clone()
            .ingest_glimpses(t(at), &where_it_was, &[faint("guitar", guitar(x, 0.5))])
    };
    assert!(glimpsed(2.0, 0.3).is_empty());
    assert_eq!(glimpsed(2.5, 0.6), [id]);
}

/// A subject that answers two prompts is passed over by a found box of
/// either, whichever prompt the faint box on it is of.
#[test]
fn a_subject_of_two_prompts_is_passed_over_by_a_found_box_of_either() {
    let here = person(0.3, 0.5);
    let found = [person_det("person", here), person_det("singer", here)];
    let mut s = store();
    s.ingest_detections(t(0.0), &found);
    s.ingest_detections(t(1.0), &found);
    assert_eq!(ids(&s).len(), 1, "one subject of two prompts");
    let id = ids(&s)[0];
    for (found_as, faint_as) in [("person", "singer"), ("singer", "person")] {
        let faint = faint_person(faint_as, here);
        let alone = s
            .clone()
            .ingest_glimpses(t(2.0), &[], std::slice::from_ref(&faint));
        assert_eq!(alone, [id]);
        let over = [person_det(found_as, here)];
        let glimpsed = s.clone().ingest_glimpses(t(2.0), &over, &[faint]);
        assert!(glimpsed.is_empty(), "found as {found_as}: {glimpsed:?}");
    }
}

/// One faint box is one thing: it glimpses one subject, the closer of
/// two; and the boxes of a pass are shared out so that as many subjects
/// as can be are glimpsed, each once.
#[test]
fn faint_boxes_are_shared_out_one_to_one() {
    let (a, b) = (guitar(0.30, 0.5), guitar(0.40, 0.5));
    let both = [det("guitar", a), det("guitar", b)];
    let mut s = store();
    let made = created(&s.ingest_detections(t(0.0), &both));
    s.ingest_detections(t(1.0), &both);
    let (left, right) = (made[0], made[1]);
    assert!(cx(&s, left) < cx(&s, right));
    let glimpsed = |boxes: &[f64]| {
        let faint: Vec<Detection> = boxes
            .iter()
            .map(|&x| faint("guitar", guitar(x, 0.5)))
            .collect();
        s.clone().ingest_glimpses(t(2.0), &[], &faint)
    };

    // Between the two and nearer the left one.
    assert_eq!(glimpsed(&[0.34]), [left]);
    assert_eq!(glimpsed(&[0.36]), [right]);
    // One each.
    assert_eq!(glimpsed(&[0.34, 0.36]), [left, right]);
    // Two boxes on one subject glimpse it once.
    assert_eq!(glimpsed(&[0.29, 0.31]), [left]);
    // The first box lies on both and the second on the left one alone:
    // both subjects are glimpsed, not the left one by its closer box only.
    assert_eq!(glimpsed(&[0.34, 0.27]), [left, right]);
}

/// A subject that only the detector observes (its box is too small for a
/// tracker) lives by the detector's word, a glimpse included: missed but
/// glimpsed by every pass it stays, and it is lost three seconds after
/// the last glimpse. Without the glimpses it is lost three seconds after
/// its last finding.
#[test]
fn a_subject_without_a_tracker_lives_by_its_glimpses() {
    let at = mic(0.5, 0.3);
    let (mut s, id) = seen_twice(&det("microphone", at));
    s.tracker_failed(id);
    let mut unglimpsed = s.clone();
    let lost_after = StoreConfig::default().lost_after_untracked;
    assert_eq!(lost_after, t(3.0));

    let mut events = Vec::new();
    let mut without = Vec::new();
    for tenth in 20..=95 {
        let now = ms(tenth * 100);
        if tenth % 10 == 0 && tenth <= 60 {
            events.extend(s.ingest_detections(now, &[]));
            assert_eq!(
                s.ingest_glimpses(now, &[], &[faint("microphone", at)]),
                [id]
            );
            without.extend(unglimpsed.ingest_detections(now, &[]));
        }
        events.extend(s.tick(now));
        without.extend(unglimpsed.tick(now));
        let tracking = s.record(id).expect("kept").is_tracking();
        assert_eq!(tracking, tenth < 90, "at {now:?}");
    }
    assert_eq!(events, [StoreEvent::Lost { id }]);
    assert_eq!(s.record(id).expect("kept").lost_since, Some(t(9.0)));
    assert_eq!(without, [StoreEvent::Lost { id }]);
    assert_eq!(
        unglimpsed.record(id).expect("kept").lost_since,
        Some(t(4.0))
    );
}

/// A subject whose tracker runs is observed by the tracker, and its clock
/// does not count glimpses: without a report for a second it is lost,
/// glimpsed or not. (Whether the tracker's reports are believed is the
/// engine's rule, which reads [`SubjectRecord::last_vouched`].)
#[test]
fn a_tracked_subjects_clock_does_not_count_glimpses() {
    let (mut s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    assert_eq!(
        s.ingest_glimpses(t(1.9), &[], &[faint("guitar", guitar(0.3, 0.5))]),
        [id]
    );
    assert!(s.tick(t(1.95)).is_empty());
    let events = s.tick(t(2.0));
    assert!(events.contains(&StoreEvent::Lost { id }), "{events:?}");
    assert_eq!(s.record(id).expect("kept").lost_since, Some(t(2.0)));
}

/// Faint boxes without a score or without a box are dropped, and a good
/// one among them still counts. Found boxes without a box hide nothing.
#[test]
fn faint_boxes_that_are_none_are_dropped() {
    let at = guitar(0.3, 0.5);
    let (mut s, id) = seen_twice(&det("guitar", at));
    let scored = |score: f32| Detection {
        score,
        ..faint("guitar", at)
    };
    let boxed = |bbox: Rect| faint("guitar", bbox);
    let nan = f64::NAN;
    let none = [
        scored(f32::NAN),
        scored(-0.01),
        scored(1.01),
        scored(f32::INFINITY),
        boxed(Rect { x: nan, ..at }),
        boxed(Rect { w: nan, ..at }),
        boxed(Rect { w: 0.0, ..at }),
        boxed(Rect { h: -0.2, ..at }),
        boxed(Rect { x: 1.5, ..at }),
        boxed(Rect {
            y: f64::INFINITY,
            ..at
        }),
    ];
    let glimpsed = s.ingest_glimpses(t(2.0), &[], &none);
    assert!(glimpsed.is_empty(), "{glimpsed:?}");
    assert_eq!(glimpsed_at(&s, id), None);

    let bad_found = [
        det("guitar", Rect { w: nan, ..at }),
        det("guitar", Rect { x: 2.0, ..at }),
    ];
    let mut with_one = none.to_vec();
    with_one.push(scored(0.0));
    assert_eq!(s.ingest_glimpses(t(2.0), &bad_found, &with_one), [id]);
}

/// A small generator of numbers that is the same on every run.
struct Dice(u64);

impl Dice {
    /// The next number in `0.0..1.0`.
    fn roll(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The next number below `n`.
    fn below(&mut self, n: usize) -> usize {
        ((self.roll() * n as f64) as usize).min(n - 1)
    }
}

/// Whatever the passes find and however many faint boxes come with them:
/// glimpses change nothing but the times of the last glimpses, which only
/// move forwards; only subjects that are tracking, confirmed, no orphans
/// and not found by that pass or a later one are glimpsed, each by a
/// faint box of a query it answers and of its extent that lies where its
/// box was; nobody whom the pass passed over; no more subjects than there
/// are faint boxes; in id order.
#[test]
fn whatever_comes_a_glimpse_changes_only_its_time() {
    let queries = ["person", "guitar", "microphone"];
    let extents = [Extent::Person, Extent::Object];
    let mut dice = Dice(0x051a_b1e5);
    let (mut glimpses, mut passed) = (0, 0);
    for scene in 0..40 {
        let mut s = store();
        // A stage of up to eight things that stand where they are.
        let things: Vec<Detection> = (0..2 + dice.below(7))
            .map(|_| {
                let (w, h) = (0.02 + 0.12 * dice.roll(), 0.05 + 0.25 * dice.roll());
                let centre = Point {
                    x: 0.1 + 0.8 * dice.roll(),
                    y: 0.2 + 0.6 * dice.roll(),
                };
                Detection {
                    query: q(queries[dice.below(3)]),
                    bbox: Rect::from_center(centre, w, h),
                    score: 0.5,
                    extent: extents[dice.below(2)],
                }
            })
            .collect();
        for pass in 0..12u32 {
            let at = t(f64::from(pass));
            // Each pass finds some of the things, and has faint boxes on
            // or near others, of their query or another, and anywhere.
            let (mut found, mut faint) = (Vec::new(), Vec::new());
            for thing in &things {
                match dice.below(4) {
                    0 | 1 => found.push(thing.clone()),
                    2 => {
                        let mut near = thing.clone();
                        near.bbox.x += 0.05 * (dice.roll() - 0.5);
                        near.score = 0.2;
                        if dice.below(5) == 0 {
                            near.query = q(queries[dice.below(3)]);
                        }
                        faint.push(near);
                    }
                    _ => {}
                }
            }
            for _ in 0..dice.below(4) {
                let centre = Point {
                    x: dice.roll(),
                    y: dice.roll(),
                };
                faint.push(Detection {
                    query: q(queries[dice.below(3)]),
                    bbox: Rect::from_center(centre, 0.1, 0.2),
                    score: 0.2,
                    extent: extents[dice.below(2)],
                });
            }
            s.ingest_detections(at, &found);
            // A late pass now and then: about the frame half a second
            // before.
            let about = if dice.below(6) == 0 && pass > 0 {
                at - ms(500)
            } else {
                at
            };
            let before = s.clone();
            let glimpsed = s.ingest_glimpses(about, &found, &faint);

            let told = format!("scene {scene}, pass {pass}: {glimpsed:?}");
            assert_eq!(but_for_glimpses(&s), but_for_glimpses(&before), "{told}");
            assert!(glimpsed.windows(2).all(|w| w[0] < w[1]), "{told}");
            assert!(glimpsed.len() <= faint.len(), "{told}");
            for was in before.records() {
                let id = was.id();
                let now = glimpsed_at(&s, id);
                if !glimpsed.contains(&id) {
                    assert_eq!(now, was.last_glimpsed, "{told}: {id:?} was not glimpsed");
                    continue;
                }
                assert!(now >= Some(about) && now >= was.last_glimpsed, "{told}");
                let may = was.is_tracking() && was.confirmed && !was.orphaned;
                assert!(may && was.last_detected < about, "{told}: {was:?}");
                let gate = StoreConfig::default().match_iou;
                let spoke = faint.iter().any(|f| {
                    was.answers(&f.query)
                        && f.extent == was.subject.extent
                        && same_place(&was.box_at(about), &f.bbox, gate).is_some()
                });
                assert!(spoke, "{told}: no faint box speaks for {was:?}");
            }
            // Whoever a found box of their prompt lies on, and was not
            // found, is passed over.
            let gate = StoreConfig::default().match_iou;
            for was in before.records() {
                let over = was.last_detected < about
                    && found
                        .iter()
                        .any(|f| was.answers(&f.query) && was.box_at(about).iou(&f.bbox) >= gate);
                if over {
                    assert!(!glimpsed.contains(&was.id()), "{told}: {was:?}");
                    passed += usize::from(was.is_tracking() && was.confirmed);
                }
            }
            glimpses += glimpsed.len();
            for frame in 1..10 {
                let now = at + ms(100 * frame);
                let tracks: Vec<_> = s
                    .records()
                    .filter(|r| r.is_tracking() && r.tracker_running)
                    .map(|r| track(r.id(), r.subject.bbox))
                    .collect();
                s.ingest_tracks(now, &tracks);
                s.tick(now);
            }
        }
    }
    assert!(
        glimpses > 100,
        "the scenes glimpsed {glimpses} times in all"
    );
    assert!(passed > 10, "the scenes passed over {passed} times in all");
}

/// A subject that a faint box of one of its prompts has glimpsed leaves
/// the faint boxes of its other prompts to its neighbours. The guitarist
/// answers two prompts and is glimpsed as "guitarist"; the faint "person"
/// box that lies on them and on the person beside them, nearer the
/// guitarist, is then that person's glimpse. By itself it is the
/// guitarist's.
#[test]
fn a_subject_glimpsed_under_one_prompt_leaves_the_rest_to_its_neighbours() {
    let wide = |x: f64| Rect::from_center(Point { x, y: 0.5 }, 0.12, 0.3);
    let found = [
        person_det("person", wide(0.30)),
        person_det("guitarist", wide(0.30)),
        person_det("person", wide(0.40)),
    ];
    let mut s = store();
    s.ingest_detections(t(0.0), &found);
    s.ingest_detections(t(1.0), &found);
    let mut live = ids(&s);
    assert_eq!(live.len(), 2, "the guitarist and the person beside them");
    live.sort_by(|a, b| cx(&s, *a).total_cmp(&cx(&s, *b)));
    let (guitarist, neighbour) = (live[0], live[1]);
    let answers = |id: SubjectId, name: &str| s.record(id).expect("live").answers(&q(name));
    assert!(answers(guitarist, "guitarist") && answers(guitarist, "person"));
    assert!(answers(neighbour, "person") && !answers(neighbour, "guitarist"));

    let between = faint_person("person", wide(0.34));
    let alone = s
        .clone()
        .ingest_glimpses(t(2.0), &[], std::slice::from_ref(&between));
    assert_eq!(alone, [guitarist], "nearer the guitarist");
    let both = [faint_person("guitarist", wide(0.30)), between];
    let mut each = vec![guitarist, neighbour];
    each.sort();
    assert_eq!(s.clone().ingest_glimpses(t(2.0), &[], &both), each);
}

/// The store's floor is above the threshold at which the detector found
/// a box: to the store that box is no detection, and it speaks as a faint
/// box does. The same box glimpses the guitar at 0.29 among the faint
/// ones and at 0.32 among the found ones; at the floor it is a detection,
/// and the subject needs no glimpse.
#[test]
fn a_box_found_under_the_stores_floor_speaks_as_a_faint_one() {
    let (s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let floor = s.config().min_score;
    assert_eq!(floor, 0.35);
    let scored = |score: f32| Detection {
        score,
        ..det("guitar", guitar(0.31, 0.5))
    };
    let run = |found: &[Detection], faint: &[Detection]| {
        let mut s = s.clone();
        s.ingest_detections(t(2.0), found);
        let glimpsed = s.ingest_glimpses(t(2.0), found, faint);
        let rec = s.record(id).expect("a live subject");
        (glimpsed, rec.last_detected, rec.last_vouched())
    };

    assert_eq!(run(&[], &[scored(0.29)]), (vec![id], t(1.0), t(2.0)));
    assert_eq!(
        run(&[scored(0.32)], &[]),
        (vec![id], t(1.0), t(2.0)),
        "found at 0.32 it says less than faint at 0.29"
    );
    assert_eq!(
        run(&[scored(floor)], &[]),
        (vec![], t(2.0), t(2.0)),
        "at the floor it is a detection"
    );
    // One glimpse, whichever list the two boxes come in.
    assert_eq!(run(&[scored(0.32)], &[scored(0.29)]).0, [id]);
}

/// What was found is what the store took as found. A box that the pass
/// found on the twin's place under the store's floor went to nobody and
/// passes nobody over: it speaks as a faint box itself, for the person,
/// and the faint box on their head is the twin's glimpse. Found at the
/// floor, the same box is the person's detection and passes the twin
/// over.
#[test]
fn a_box_found_under_the_stores_floor_passes_nobody_over() {
    let (s, found_one, twin) = drifted_twin();
    let floor = s.config().min_score;
    let head = faint_person(
        "person",
        Rect::from_center(Point { x: 0.3, y: 0.41 }, 0.1, 0.12),
    );
    let run = |score: f32| {
        let found = [Detection {
            score,
            ..person_det("person", person(0.3, 0.5))
        }];
        let mut s = s.clone();
        s.ingest_detections(t(2.0), &found);
        s.ingest_glimpses(t(2.0), &found, std::slice::from_ref(&head))
    };
    let mut both = vec![found_one, twin];
    both.sort();
    assert_eq!(run(floor - 0.03), both);
    assert!(run(floor).is_empty());
}

/// A found box without a usable score was no detection (phase 1): it
/// passes nobody over and is no glimpse. Right on the guitar's own box,
/// it leaves the faint box there the guitar's glimpse, and by itself it
/// says nothing.
#[test]
fn a_found_box_without_a_score_neither_passes_over_nor_glimpses() {
    let (s, id) = seen_twice(&det("guitar", guitar(0.3, 0.5)));
    let on_it = |score: f32| Detection {
        score,
        ..det("guitar", guitar(0.3, 0.5))
    };
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.1, 1.5] {
        let mut with_faint = s.clone();
        with_faint.ingest_detections(t(2.0), &[on_it(bad)]);
        assert_eq!(
            with_faint.ingest_glimpses(t(2.0), &[on_it(bad)], &[on_it(0.2)]),
            [id],
            "a box scored {bad} passes nobody over"
        );
        let mut alone = s.clone();
        alone.ingest_detections(t(2.0), &[on_it(bad)]);
        assert!(
            alone.ingest_glimpses(t(2.0), &[on_it(bad)], &[]).is_empty(),
            "a box scored {bad} is no glimpse"
        );
    }
}

/// The scene of
/// [`a_subject_glimpsed_under_one_prompt_leaves_the_rest_to_its_neighbours`]
/// with the performer's second prompt called `own`: the performer, who
/// answers "person" and `own`, and the person beside them, with a faint
/// box of `own` on the performer and a faint "person" box between the
/// two. Returns who was glimpsed.
fn two_prompts(own: &str) -> Vec<SubjectId> {
    let wide = |x: f64| Rect::from_center(Point { x, y: 0.5 }, 0.12, 0.3);
    let found = [
        person_det("person", wide(0.30)),
        person_det(own, wide(0.30)),
        person_det("person", wide(0.40)),
    ];
    let mut s = store();
    s.ingest_detections(t(0.0), &found);
    s.ingest_detections(t(1.0), &found);
    let mut live = ids(&s);
    assert_eq!(live.len(), 2, "the performer and the person beside them");
    live.sort_by(|a, b| cx(&s, *a).total_cmp(&cx(&s, *b)));
    let (performer, neighbour) = (live[0], live[1]);
    let answers = |id: SubjectId, name: &str| s.record(id).expect("live").answers(&q(name));
    assert!(answers(performer, own) && answers(performer, "person"));
    assert!(answers(neighbour, "person") && !answers(neighbour, own));
    let both = [
        faint_person(own, wide(0.30)),
        faint_person("person", wide(0.34)),
    ];
    let glimpsed = s.ingest_glimpses(t(2.0), &[], &both);
    let mut each = vec![performer, neighbour];
    each.sort();
    assert_eq!(glimpsed, each, "the second prompt is {own:?}");
    glimpsed
}

/// Who is glimpsed does not depend on what the prompts are called. A
/// subject that answers two prompts takes the box of the one that only
/// it answers and leaves the shared prompt's box to its neighbour,
/// whether its own prompt's name sorts before "person" or after it.
/// Taken prompt by prompt in the order of their names, "singer" came
/// after "person": the performer took the shared box first, their own
/// prompt's box was wasted, and the neighbour went without.
#[test]
fn the_name_of_a_prompt_does_not_decide_who_is_glimpsed() {
    assert_eq!(two_prompts("guitarist").len(), 2);
    assert_eq!(two_prompts("singer").len(), 2);
    assert_eq!(two_prompts("a").len(), 2);
    assert_eq!(two_prompts("zither player").len(), 2);
}

/// As many subjects are glimpsed as can be. Three people stand in a row,
/// and a faint box lies between the second and the third, nearer the
/// second. With one more on the first, the box between is the second's
/// glimpse. With another on the second itself, all three are glimpsed:
/// the box between goes on to the third, which nearest-first would have
/// left without.
#[test]
fn as_many_subjects_are_glimpsed_as_the_boxes_allow() {
    let wide = |x: f64| Rect::from_center(Point { x, y: 0.5 }, 0.12, 0.3);
    let found = [
        person_det("person", wide(0.30)),
        person_det("person", wide(0.40)),
        person_det("person", wide(0.50)),
    ];
    let mut s = store();
    s.ingest_detections(t(0.0), &found);
    s.ingest_detections(t(1.0), &found);
    let mut live = ids(&s);
    assert_eq!(live.len(), 3);
    live.sort_by(|a, b| cx(&s, *a).total_cmp(&cx(&s, *b)));
    let gate = s.config().match_iou;
    let between = wide(0.445);
    let (second, third) = (
        same_place(&wide(0.40), &between, gate).expect("at the second's place"),
        same_place(&wide(0.50), &between, gate).expect("and at the third's"),
    );
    assert!(second > third, "nearer the second");
    assert!(same_place(&wide(0.30), &between, gate).is_none());
    let sorted = |mut v: Vec<SubjectId>| {
        v.sort();
        v
    };

    let two = [
        faint_person("person", wide(0.30)),
        faint_person("person", between),
    ];
    assert_eq!(
        s.clone().ingest_glimpses(t(2.0), &[], &two),
        sorted(vec![live[0], live[1]]),
        "the box between is the second's"
    );
    let three = [
        faint_person("person", wide(0.30)),
        faint_person("person", between),
        faint_person("person", wide(0.40)),
    ];
    assert_eq!(
        s.ingest_glimpses(t(2.0), &[], &three),
        sorted(live.clone()),
        "the box between goes on to the third"
    );
}

/// A small thing inside a bigger one of its prompt, each a subject of its
/// own: the pass at 2 s finds the big one and sees the small one only
/// faintly. The faint box lies wholly inside the box that was found, and
/// it is the small one's glimpse all the same, since what was found lies
/// on another place than the small one's box.
#[test]
fn a_small_thing_inside_a_bigger_found_one_is_glimpsed() {
    let big = Rect {
        x: 0.46,
        y: 0.30,
        w: 0.12,
        h: 0.47,
    };
    let small = Rect {
        x: 0.49,
        y: 0.52,
        w: 0.05,
        h: 0.19,
    };
    let both = [det("guitar", big), det("guitar", small)];
    let mut s = store();
    let made = created(&s.ingest_detections(t(0.0), &both));
    s.ingest_detections(t(1.0), &both);
    assert_eq!(made.len(), 2, "two places, two subjects");
    let (the_big, the_small) = (made[0], made[1]);
    assert!(s.record(the_small).expect("live").confirmed);
    assert!(small.iou(&big) < s.config().match_iou);

    let found = [det("guitar", big)];
    s.ingest_detections(t(2.0), &found);
    assert_eq!(s.record(the_big).expect("live").last_detected, t(2.0));
    assert_eq!(s.record(the_small).expect("live").last_detected, t(1.0));
    let glimpsed = s.ingest_glimpses(t(2.0), &found, &[faint("guitar", small)]);
    assert_eq!(glimpsed, [the_small]);
    assert_eq!(glimpsed_at(&s, the_small), Some(t(2.0)));
}

/// Someone who stands inside a box that the pass found around the whole
/// group is glimpsed by the faint box on them: the group's box is many
/// times their own and lies on nobody's place.
#[test]
fn someone_inside_a_found_box_around_the_group_is_glimpsed() {
    let one = person(0.4, 0.5);
    let (mut s, id) = seen_twice(&person_det("person", one));
    let group = person_det(
        "person",
        Rect {
            x: 0.1,
            y: 0.15,
            w: 0.8,
            h: 0.8,
        },
    );
    assert!(one.iou(&group.bbox) < s.config().match_iou);
    let found = [group];
    s.ingest_detections(t(2.0), &found);
    assert_eq!(s.record(id).expect("live").last_detected, t(1.0));
    let glimpsed = s.ingest_glimpses(t(2.0), &found, &[faint_person("person", one)]);
    assert_eq!(glimpsed, [id]);
}
