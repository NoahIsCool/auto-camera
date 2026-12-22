//! Bystanders: a thing that already stood there without a subject is never
//! taken for a subject that moved, and the memory of such things is
//! bounded.

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{capped, retired_for, scored};
use crate::associate::bystanders::MAX_BYSTANDERS;
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreEvent, SubjectStore};

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// Applies `pass` at `now` seconds and plays the engine's part for boxes
/// this small: no tracker starts.
fn look(s: &mut SubjectStore, now: f64, pass: &[Detection]) -> Vec<StoreEvent> {
    let ev = s.ingest_detections(t(now), pass);
    for e in &ev {
        if let StoreEvent::NeedsTrackerStart { id, .. } = e {
            s.tracker_failed(*id);
        }
    }
    s.tick(t(now));
    ev
}

/// Three microphones on stands, the third two bearer's widths from the
/// first, in a store with two slots: the third never gets one. Returns the
/// store after three passes and the pass that finds all three.
fn three_stands() -> (SubjectStore, Vec<Detection>) {
    let mut s = capped(2);
    let pass = vec![
        scored("microphone", mic(0.30, 0.3), 0.62),
        scored("microphone", mic(0.60, 0.3), 0.60),
        scored("microphone", mic(0.34, 0.3), 0.56),
    ];
    for now in 0..3 {
        let ev = look(&mut s, f64::from(now), &pass);
        assert_eq!(created(&ev).len(), if now == 0 { 2 } else { 0 });
    }
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
    assert_eq!(s.bystanders.len(), 1);
    (s, pass)
}

#[test]
fn the_stand_next_to_a_missed_microphone_is_not_that_microphone() {
    let (mut s, pass) = three_stands();
    // The detector misses the first microphone on one pass. The third is
    // unmatched, of the same prompt and size, at the same level and well
    // within a walk: everything a subject that moved would be.
    let ev = look(&mut s, 3.0, &pass[1..]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, mic(0.30, 0.3));
    // Found again on the next pass, it is where it always was.
    let ev = look(&mut s, 4.0, &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(1)).unwrap().last_detected, t(4.0));
}

#[test]
fn something_that_turns_up_only_then_is_taken_for_it() {
    // The same pass, but what turns up near the missed microphone was not
    // there before: the microphone moved.
    let (mut s, pass) = three_stands();
    let mut moved = pass[1..].to_vec();
    moved.push(scored("microphone", mic(0.26, 0.3), 0.62));
    let ev = look(&mut s, 3.0, &moved);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, mic(0.26, 0.3));
}

#[test]
fn what_was_first_left_over_after_the_subject_was_last_seen_may_be_it() {
    // One slot, held by a microphone in a hand, seen twice.
    let mut s = capped(1);
    let here = scored("microphone", mic(0.5, 0.5), 0.66);
    look(&mut s, 0.0, std::slice::from_ref(&here));
    look(&mut s, 1.0, &[here]);
    let id = SubjectId(1);
    // It turns up six bearer's widths away: out of reach after one
    // second, and it beats nobody, so it is left over.
    let there = scored("microphone", mic(0.62, 0.5), 0.66);
    let ev = look(&mut s, 2.0, std::slice::from_ref(&there));
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].since, t(2.0));
    // A second later it is still there, a bystander by now, and within
    // two seconds' walk of where the subject was last seen. It was first
    // left over *after* that, so it may well be the subject's own thing.
    let ev = look(&mut s, 3.0, &[there]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.62, 0.5));
}

#[test]
fn a_displaced_subject_stands_by_from_the_time_it_was_admitted() {
    // Two guitars hold the two slots, 1.2 widths apart.
    let mut s = capped(2);
    let (first, second) = (person(0.30, 0.5), person(0.42, 0.5));
    let pass = [
        scored("guitar", first, 0.70),
        scored("guitar", second, 0.60),
    ];
    s.ingest_detections(t(0.0), &pass);
    let (one, two) = (SubjectId(1), SubjectId(2));
    s.ingest_tracks(t(0.9), &[track(one, first), track(two, second)]);
    // A better guitar turns up across the stage and takes the weaker
    // one's slot. The guitar it was on is still there.
    let mut with_third = pass.to_vec();
    with_third.push(scored("guitar", person(0.8, 0.5), 0.80));
    let ev = s.ingest_detections(t(1.0), &with_third);
    assert_eq!(retired_for(&ev, RetireReason::Displaced), vec![two]);
    assert_eq!(created(&ev), vec![SubjectId(3)]);
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(
        (s.bystanders[0].bbox, s.bystanders[0].since),
        (second, t(0.0))
    );
    // The first guitar is carried off: its tracker loses it, and the next
    // pass finds only the other two.
    s.ingest_tracks(t(1.9), &[track(SubjectId(3), person(0.8, 0.5))]);
    s.tick(t(2.0));
    assert_eq!(s.get(one).unwrap().state, TrackState::Lost);
    let ev = s.ingest_detections(t(2.5), &with_third[1..]);
    // The guitar that lost its slot is a step from where the first one
    // was lost, but it stood there all along: it is not the first one
    // found again. It gets the slot that one gave up, as a subject of its
    // own.
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![one]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, second);
    // With a subject of its own it stands by no longer.
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
}

#[test]
fn a_bystander_is_followed_like_a_subject_and_forgotten_when_it_is_gone() {
    let (mut s, pass) = three_stands();
    assert_eq!(
        (s.bystanders[0].since, s.bystanders[0].seen),
        (t(0.0), t(2.0))
    );
    // It drifts a little from pass to pass and stays the same bystander.
    let mut drifted = pass.clone();
    drifted[2] = scored("microphone", mic(0.342, 0.31), 0.56);
    look(&mut s, 3.0, &drifted);
    assert_eq!(s.bystanders.len(), 1);
    let b = &s.bystanders[0];
    assert_eq!(
        (b.bbox, b.since, b.seen),
        (mic(0.342, 0.31), t(0.0), t(3.0))
    );
    // Missed for as long as a thing without a tracker may go unseen
    // (three seconds), it is still remembered; after that it is not, and
    // when it is found again it is new.
    look(&mut s, 6.0, &pass[..2]);
    assert_eq!(s.bystanders.len(), 1);
    look(&mut s, 6.5, &pass[..2]);
    assert!(s.bystanders.is_empty());
    look(&mut s, 7.0, &pass);
    assert_eq!(s.bystanders[0].since, t(7.0));
}

#[test]
fn bystanders_go_with_their_query_and_are_bounded() {
    // One slot, and its subject pinned: nothing else gets one.
    let mut s = capped(1);
    look(&mut s, 0.0, &[scored("person", person(0.5, 0.8), 0.9)]);
    s.set_pinned(SubjectId(1), true).unwrap();
    let pass = [
        scored("person", person(0.5, 0.8), 0.9),
        scored("microphone", mic(0.3, 0.3), 0.6),
        scored("guitar", person(0.8, 0.3), 0.7),
    ];
    let ev = look(&mut s, 1.0, &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), 2);
    s.remove_query(&q("microphone"));
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].query, q("guitar"));
    // A crowd of hundreds, none of which gets the slot either.
    let crowd: Vec<Detection> = (0..300)
        .map(|i| {
            let (col, line) = (f64::from(i % 30), f64::from(i / 30));
            let head = Rect::new(0.01 + 0.03 * col, 0.02 + 0.05 * line, 0.02, 0.04);
            scored("person", head, 0.4)
        })
        .collect();
    let ev = look(&mut s, 2.0, &crowd);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), MAX_BYSTANDERS);
    // The same crowd again continues what is remembered and adds the
    // rest, the ones seen longest ago going first: still bounded.
    look(&mut s, 3.0, &crowd);
    assert_eq!(s.bystanders.len(), MAX_BYSTANDERS);
    assert!(s.bystanders.iter().all(|b| b.seen == t(3.0)));
}

#[test]
fn a_bystander_of_another_prompt_bars_nothing() {
    // One slot, held by a microphone in a hand. What "a guitar" finds
    // beside it gets none and stands by.
    let mut s = capped(1);
    let here = scored("microphone", mic(0.5, 0.5), 0.66);
    let beside = Rect::from_center(Point { x: 0.53, y: 0.5 }, 0.012, 0.07);
    let other = scored("guitar", beside, 0.7);
    look(&mut s, 0.0, std::slice::from_ref(&here));
    look(&mut s, 1.0, &[here, other.clone()]);
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].query, q("guitar"));
    // The microphone is then held in front of that thing, covering half
    // of its box. It stood there all along, but it is another prompt's
    // thing, and no reason to doubt that the microphone moved.
    let there = scored("microphone", mic(0.53, 0.5), 0.66);
    let ev = look(&mut s, 2.0, &[there, other]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, mic(0.53, 0.5));
    assert_eq!(s.bystanders.len(), 1);
}

#[test]
fn a_box_on_nothing_leaves_no_bystander_where_it_was() {
    // Three slots: a microphone in a hand, the best of its prompt, and
    // two on stands, all seen twice.
    let mut s = capped(3);
    let stands = [
        scored("microphone", mic(0.2, 0.2), 0.62),
        scored("microphone", mic(0.3, 0.2), 0.60),
    ];
    let with = |x: f64| {
        let mut pass = stands.to_vec();
        pass.push(scored("microphone", mic(x, 0.5), 0.66));
        pass
    };
    look(&mut s, 0.0, &with(0.5));
    look(&mut s, 1.0, &with(0.5));
    // A second later it is five bearer's widths away, further than it is
    // followed, and takes its own old slot (it beats the weaker stand,
    // and the box it left is on nothing).
    let ev = look(&mut s, 2.0, &with(0.6));
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    // Nothing stood where it was, so nothing is remembered there.
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
    // Seen once more, missed once, and then back where it first was,
    // within two seconds' reach: it is followed there. A bystander left
    // at that spot would have barred the way, and cost it this subject
    // too.
    look(&mut s, 3.0, &with(0.6));
    look(&mut s, 4.0, &stands);
    let ev = look(&mut s, 5.0, &with(0.5));
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(4)).unwrap().subject.bbox, mic(0.5, 0.5));
}

#[test]
fn a_thing_first_left_over_by_the_subjects_last_look_is_not_it() {
    // Two slots, two microphones on stands, seen twice.
    let mut s = capped(2);
    let pass = vec![
        scored("microphone", mic(0.30, 0.3), 0.62),
        scored("microphone", mic(0.60, 0.3), 0.60),
        scored("microphone", mic(0.34, 0.3), 0.56),
    ];
    look(&mut s, 0.0, &pass[..2]);
    look(&mut s, 1.0, &pass[..2]);
    // A third is put up beside the first, and the look that first finds
    // it is the last to find the first where it is.
    look(&mut s, 2.0, &pass);
    assert_eq!(s.bystanders[0].since, t(2.0));
    assert_eq!(s.record(SubjectId(1)).unwrap().last_seen, t(2.0));
    // The next look misses the first. The two were seen side by side, so
    // the third is not the first, moved.
    let ev = look(&mut s, 3.0, &pass[1..]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, mic(0.30, 0.3));
}

/// A store whose one slot a pinned singer holds (subject 1), and that
/// singer's detection: nothing else gets a subject.
fn no_room() -> (SubjectStore, Detection) {
    let mut s = capped(1);
    let singer = scored("person", person(0.5, 0.8), 0.9);
    look(&mut s, 0.0, std::slice::from_ref(&singer));
    s.set_pinned(SubjectId(1), true).unwrap();
    (s, singer)
}

/// What the store remembers: each bystander's query, first and newest
/// time left over, in the order first left over.
fn known(s: &SubjectStore) -> Vec<(&str, f64, f64)> {
    s.bystanders
        .iter()
        .map(|b| {
            (
                b.query.0.as_str(),
                b.since.as_secs_f64(),
                b.seen.as_secs_f64(),
            )
        })
        .collect()
}

#[test]
fn each_prompt_remembers_what_it_found_itself() {
    let (mut s, singer) = no_room();
    // "a guitar" finds an instrument on one pass; "a bass" finds the same
    // one on the next, a little to one side, and "a guitar" misses it.
    let guitar = scored("guitar", person(0.2, 0.3), 0.7);
    let bass = scored("bass", person(0.22, 0.3), 0.6);
    look(&mut s, 1.0, &[singer.clone(), guitar]);
    look(&mut s, 2.0, &[singer, bass]);
    // Two prompts, two memories: "a bass" has known it for one pass only.
    assert_eq!(known(&s), vec![("guitar", 1.0, 1.0), ("bass", 2.0, 2.0)]);
}

#[test]
fn two_things_where_one_stood_by_are_two_whatever_the_detectors_order() {
    for swapped in [false, true] {
        let (mut s, singer) = no_room();
        let stand = scored("microphone", mic(0.3, 0.3), 0.6);
        look(&mut s, 1.0, &[singer.clone(), stand.clone()]);
        // A second stand is put right beside it, half covering its box.
        let beside = scored("microphone", mic(0.303, 0.3), 0.6);
        let mut pass = vec![singer, stand, beside];
        if swapped {
            pass.swap(1, 2);
        }
        look(&mut s, 2.0, &pass);
        // The one that was there is the one that has been there.
        assert_eq!(s.bystanders.len(), 2, "{swapped}");
        let (old, new) = (&s.bystanders[0], &s.bystanders[1]);
        assert_eq!(
            (old.bbox, old.since, old.seen),
            (mic(0.3, 0.3), t(1.0), t(2.0))
        );
        assert_eq!((new.bbox, new.since), (mic(0.303, 0.3), t(2.0)));
    }
}

#[test]
fn a_late_result_does_not_move_a_bystander_back() {
    let (mut s, singer) = no_room();
    let moved = |x: f64| scored("microphone", mic(x, 0.3), 0.6);
    look(&mut s, 2.0, &[singer.clone(), moved(0.302)]);
    // A result about an older frame, when it stood a little to the left:
    // it has been there since then, and is where the newer frame saw it.
    s.ingest_detections(t(1.0), &[singer, moved(0.3)]);
    assert_eq!(s.bystanders.len(), 1);
    let b = &s.bystanders[0];
    assert_eq!((b.bbox, b.since, b.seen), (mic(0.302, 0.3), t(1.0), t(2.0)));
}

#[test]
fn a_new_subject_ends_the_standing_by_of_its_own_prompt_only() {
    // One slot, held by a singer. A guitar, and what "a bass" makes of
    // the same instrument, stand by.
    let mut s = capped(1);
    let pass = [
        scored("person", person(0.5, 0.8), 0.9),
        scored("guitar", person(0.2, 0.3), 0.7),
        scored("bass", person(0.22, 0.3), 0.6),
    ];
    look(&mut s, 0.0, &pass[..1]);
    look(&mut s, 1.0, &pass);
    assert_eq!(known(&s), vec![("bass", 1.0, 1.0), ("guitar", 1.0, 1.0)]);
    // The operator hides the singer, which frees the slot. It goes to
    // "a bass", the first prompt in order with something waiting.
    s.set_hidden(SubjectId(1), true).unwrap();
    let ev = look(&mut s, 2.0, &pass);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(SubjectId(2)).unwrap().query, q("bass"));
    // Only "a bass" has a subject there now; for "a guitar" the thing
    // has stood by since the first pass that left it over.
    assert_eq!(known(&s), vec![("guitar", 1.0, 2.0)]);
}

#[test]
fn one_detection_continues_one_bystander() {
    let (mut s, singer) = no_room();
    let first = scored("microphone", mic(0.3, 0.3), 0.6);
    let second = scored("microphone", mic(0.303, 0.3), 0.6);
    look(&mut s, 1.0, &[singer.clone(), first, second]);
    // The next pass makes one box of the two stands, nearer the first.
    let one = scored("microphone", mic(0.301, 0.3), 0.6);
    look(&mut s, 2.0, &[singer, one]);
    // It is the first seen again. The second was missed, and will be
    // forgotten in its own time.
    let both = vec![("microphone", 1.0, 2.0), ("microphone", 1.0, 1.0)];
    assert_eq!(known(&s), both);
    assert_eq!(s.bystanders[0].bbox, mic(0.301, 0.3));
    assert_eq!(s.bystanders[1].bbox, mic(0.303, 0.3));
}
