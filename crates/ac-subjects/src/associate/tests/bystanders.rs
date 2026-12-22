//! Bystanders: a thing that already stood there without a subject is never
//! taken for a subject that moved, and the memory of such things is
//! bounded.

use std::collections::HashSet;
use std::time::Duration;

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{body, capped, low_floor, retired_for, scored, second, second_unseen};
use crate::associate::bystanders::MAX_BYSTANDERS;
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore};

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
    let both = [track(one, first), track(two, second)];
    s.ingest_tracks(t(0.9), &both);
    // A better guitar turns up across the stage and, with the second
    // look that finds it, takes the weaker one's slot. The guitar that
    // subject was on is still there.
    let mut with_third = pass.to_vec();
    with_third.push(scored("guitar", person(0.8, 0.5), 0.80));
    let ev = s.ingest_detections(t(1.0), &with_third);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    s.ingest_tracks(t(1.9), &both);
    let ev = s.ingest_detections(t(2.0), &with_third);
    assert_eq!(retired_for(&ev, RetireReason::Displaced), vec![two]);
    assert_eq!(created(&ev), vec![SubjectId(3)]);
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(
        (s.bystanders[0].bbox, s.bystanders[0].since),
        (second, t(0.0))
    );
    // The first guitar is carried off: its tracker loses it, and the next
    // pass finds only the other two.
    s.ingest_tracks(t(2.9), &[track(SubjectId(3), person(0.8, 0.5))]);
    s.tick(t(3.0));
    assert_eq!(s.get(one).unwrap().state, TrackState::Lost);
    let ev = s.ingest_detections(t(3.5), &with_third[1..]);
    // The guitar that lost its slot is a step from where the first one
    // was lost, but it stood there all along: it is not the first one
    // found again, and not what the first one's slot is kept for.
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(one).unwrap().state, TrackState::Lost);
    // Once the first one is no longer expected back, it gets that slot,
    // as a subject of its own.
    s.ingest_tracks(t(6.9), &[track(SubjectId(3), person(0.8, 0.5))]);
    let ev = s.ingest_detections(t(7.0), &with_third[1..]);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![one]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, second);
    // With a subject of its own it stands by no longer.
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
}

/// Having been a subject, a displaced thing has been there long enough:
/// the next look that finds it may take its prompt's fair share.
#[test]
fn a_displaced_subject_need_not_be_found_three_times_again() {
    // Six slots: four guitars, and two heads in the audience that
    // "a person" finds.
    let mut s = low_floor(6);
    let (head, weakest) = (Rect::new(0.30, 0.80, 0.05, 0.10), person(0.7, 0.3));
    let mut stage = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.75),
        scored("guitar", person(0.5, 0.3), 0.70),
        scored("guitar", weakest, 0.66),
        body("person", Rect::new(0.10, 0.80, 0.05, 0.10), 0.30),
        body("person", head, 0.26),
    ];
    for now in [0.0, 1.0] {
        second(&mut s, now, &stage);
    }
    assert_eq!(s.len(), 6);
    // A performer walks on and, scoring better, takes the weaker head's
    // slot with the second look that finds them.
    stage.push(body("person", person(0.6, 0.8), 0.45));
    let ev = second(&mut s, 2.0, &stage);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = second(&mut s, 3.0, &stage);
    assert_eq!(retired_for(&ev, RetireReason::Displaced).len(), 1);
    assert!(s.subjects().all(|x| x.bbox != head));
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].bbox, head);
    // "a person" now finds three things and holds two slots of six. The
    // head is no newcomer that might be gone again by the next look: the
    // look after takes its share, from the weakest guitar.
    let ev = second(&mut s, 4.0, &stage);
    assert_eq!(retired_for(&ev, RetireReason::Displaced).len(), 1);
    assert!(s.subjects().all(|x| x.bbox != weakest));
    let back = s.subjects().find(|x| x.bbox == head).expect("a subject");
    assert_eq!(created(&ev), vec![back.id]);
    assert!(s.record(back.id).unwrap().confirmed);
    // And that settles it: three each.
    for now in [5.0, 6.0, 7.0] {
        let ev = second(&mut s, now, &stage);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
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
    // It stands there: several looks found it. Missed for as long as a
    // lost subject is kept (thirty seconds), it is still remembered;
    // after that it is not, and when it is found again it is new.
    look(&mut s, 33.0, &pass[..2]);
    assert_eq!(s.bystanders.len(), 1);
    look(&mut s, 33.5, &pass[..2]);
    assert!(s.bystanders.is_empty());
    look(&mut s, 34.0, &pass);
    assert_eq!(s.bystanders[0].since, t(34.0));
    // What a single look found is remembered only for as long as a thing
    // without a tracker may go unseen (three seconds).
    look(&mut s, 37.0, &pass[..2]);
    assert_eq!(s.bystanders.len(), 1);
    look(&mut s, 37.5, &pass[..2]);
    assert!(s.bystanders.is_empty());
}

/// What stands by is never remembered for less time than what one look
/// found, however soon lost subjects are retired.
#[test]
fn a_short_retirement_does_not_shorten_the_memory() {
    let mut s = store_with(StoreConfig {
        max_subjects: 1,
        retire_after: Duration::from_secs(1),
        ..StoreConfig::default()
    });
    let pass = [
        scored("microphone", mic(0.3, 0.3), 0.62),
        scored("microphone", mic(0.6, 0.3), 0.56),
    ];
    for now in [0.0, 1.0] {
        look(&mut s, now, &pass);
    }
    assert_eq!(s.bystanders.len(), 1);
    look(&mut s, 4.0, &pass[..1]);
    assert_eq!(s.bystanders.len(), 1);
    look(&mut s, 4.5, &pass[..1]);
    assert!(s.bystanders.is_empty());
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
    // A second later it is ten bearer's widths away, further than it is
    // ever followed. One look there takes no slot.
    let ev = look(&mut s, 2.0, &with(0.7));
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), 1);
    // The second takes its own old slot: it beats the weaker stand, and
    // the box it left is on nothing.
    let ev = look(&mut s, 3.0, &with(0.7));
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    // Nothing stood where it was, so nothing is remembered there.
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
    // It is carried back to where it first was, a few steps a look, and
    // followed all the way. A bystander left at that spot would have
    // barred the last step, and cost it this subject too.
    for (now, x) in [(4.0, 0.63), (5.0, 0.56), (6.0, 0.5)] {
        let ev = look(&mut s, now, &with(x));
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        assert_eq!(s.record(SubjectId(4)).unwrap().subject.bbox, mic(x, 0.5));
    }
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
        let guitar = scored("guitar", person(0.3, 0.3), 0.6);
        look(&mut s, 1.0, &[singer.clone(), guitar.clone()]);
        // A second guitar is put right beside it, half covering its box.
        let beside = scored("guitar", person(0.33, 0.3), 0.6);
        let mut pass = vec![singer, guitar, beside];
        if swapped {
            pass.swap(1, 2);
        }
        look(&mut s, 2.0, &pass);
        // The one that was there is the one that has been there.
        assert_eq!(s.bystanders.len(), 2, "{swapped}");
        let (old, new) = (&s.bystanders[0], &s.bystanders[1]);
        assert_eq!(
            (old.bbox, old.since, old.seen),
            (person(0.3, 0.3), t(1.0), t(2.0))
        );
        assert_eq!((new.bbox, new.since), (person(0.33, 0.3), t(2.0)));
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
    let first = scored("guitar", person(0.3, 0.3), 0.6);
    let second = scored("guitar", person(0.33, 0.3), 0.6);
    look(&mut s, 1.0, &[singer.clone(), first, second]);
    // The next pass makes one box of the two guitars, nearer the first.
    let one = scored("guitar", person(0.31, 0.3), 0.6);
    look(&mut s, 2.0, &[singer, one]);
    // It is the first seen again. The second was missed, and will be
    // forgotten in its own time.
    let both = vec![("guitar", 1.0, 2.0), ("guitar", 1.0, 1.0)];
    assert_eq!(known(&s), both);
    assert_eq!(s.bystanders[0].bbox, person(0.31, 0.3));
    assert_eq!(s.bystanders[1].bbox, person(0.33, 0.3));
}

/// Two slots, two performers, both with trackers. The singer (subject 1)
/// walks `step` to the right; the tracker stays behind on the backdrop
/// and keeps reporting, as a drifted template tracker does, until the
/// engine stops believing it at t = 1.9 s. Two passes meanwhile find the
/// singer where they now stand, and leave them over: the store is full
/// and they beat no one. Returns the store at t = 2.9 s, the singer's
/// subject lost, and what every pass finds.
fn tracker_stayed_behind(step: f64) -> (SubjectStore, Vec<Detection>) {
    let mut s = low_floor(2);
    let other = body("person", person(0.9, 0.5), 0.5);
    let first = [body("person", person(0.3, 0.5), 0.5), other.clone()];
    let ev = s.ingest_detections(t(0.0), &first);
    assert_eq!(created(&ev), vec![SubjectId(1), SubjectId(2)]);
    let moved = vec![body("person", person(0.3 + step, 0.5), 0.5), other];
    let both = [
        track(SubjectId(1), person(0.3, 0.5)),
        track(SubjectId(2), person(0.9, 0.5)),
    ];
    for frame in 1..30 {
        let now = 0.1 * f64::from(frame);
        if frame == 10 || frame == 20 {
            let ev = s.ingest_detections(t(now), &moved);
            assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        }
        let tracks = if frame < 20 { &both[..] } else { &both[1..] };
        s.ingest_tracks(t(now), tracks);
        s.tick(t(now));
    }
    assert_eq!(s.get(SubjectId(1)).unwrap().state, TrackState::Lost);
    (s, moved)
}

/// The fast tracker says where a subject's box is, not that the detector
/// still finds something in it. Measured by the tracker's last word, the
/// singer, left over a step away, had stood by while their own subject
/// was "seen", and was never let back to it.
#[test]
fn someone_left_over_since_the_detector_last_found_the_subject_may_be_it() {
    let (mut s, pass) = tracker_stayed_behind(0.2);
    assert_eq!(s.bystanders.len(), 1);
    let (singer, standing) = (s.record(SubjectId(1)).unwrap(), &s.bystanders[0]);
    // Left over after the detector's last look at the subject, though
    // before the tracker's.
    assert!(singer.last_detected < standing.since && standing.since < singer.last_seen);
    let ev = s.ingest_detections(t(3.0), &pass);
    assert_eq!(recovered(&ev), vec![SubjectId(1)], "{ev:?}");
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert!((cx(&s, SubjectId(1)) - 0.5).abs() < 1e-9);
    // Found again, they stand by no longer.
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
}

#[test]
fn on_air_or_pinned_the_subject_comes_back_to_them_one_step_aside() {
    for on_air in [true, false] {
        // 0.8 of a box width: too far to overlap, and "right beside" for
        // a subject on air or pinned.
        let (mut s, pass) = tracker_stayed_behind(0.08);
        if on_air {
            s.set_protected(&HashSet::from([SubjectId(1)]));
        } else {
            s.set_pinned(SubjectId(1), true).unwrap();
        }
        let ev = s.ingest_detections(t(3.0), &pass);
        assert_eq!(recovered(&ev), vec![SubjectId(1)], "{on_air}: {ev:?}");
        assert!((cx(&s, SubjectId(1)) - 0.38).abs() < 1e-9);
    }
}

/// A microphone on a stand is ten pixels wide in a picture of 1280. Six
/// pixels to the side, its box shares a fifth of its area with where it
/// was, and by overlap alone the stand that had stood by for minutes was
/// new on that pass, and taken for the microphone next to it.
#[test]
fn a_box_ten_pixels_wide_is_the_same_bystander_a_few_pixels_aside() {
    for jitter in [0.002, 0.005, -0.005] {
        let (mut s, pass) = three_stands();
        // One pass misses the first microphone and finds the stand next
        // to it a little to one side.
        let missed = [
            pass[1].clone(),
            scored("microphone", mic(0.34 + jitter, 0.3), 0.56),
        ];
        let ev = look(&mut s, 3.0, &missed);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        let first = s.record(SubjectId(1)).unwrap();
        assert_eq!(first.subject.bbox, mic(0.30, 0.3), "jitter {jitter}");
        // One bystander still, known since the first pass.
        assert_eq!(s.bystanders.len(), 1, "jitter {jitter}");
        assert_eq!(s.bystanders[0].since, t(0.0));
        // Nudged for good, it is still not that microphone on the
        // passes that follow.
        for now in 4..10 {
            let mut nudged = pass.clone();
            nudged[2] = missed[1].clone();
            let ev = look(&mut s, f64::from(now), &nudged);
            assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        }
        assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, mic(0.30, 0.3));
    }
    // Further aside than half a bearer's width, or on another level, it
    // is another place.
    for there in [mic(0.352, 0.3), mic(0.34, 0.36)] {
        let (mut s, pass) = three_stands();
        let moved = [
            pass[0].clone(),
            pass[1].clone(),
            scored("microphone", there, 0.56),
        ];
        look(&mut s, 3.0, &moved);
        assert_eq!(s.bystanders.len(), 2);
        assert_eq!(s.bystanders[1].since, t(3.0));
    }
}

/// Overlap does say something about boxes wide enough to share area: a
/// thing found in the middle of a wide one of its prompt is another
/// thing, however well their centres agree.
#[test]
fn a_box_in_the_middle_of_a_wide_one_is_another_place() {
    let (mut s, singer) = no_room();
    // "a guitar" makes one box of a rack of guitars.
    let middle = Point { x: 0.3, y: 0.3 };
    let rack = scored("guitar", Rect::from_center(middle, 0.3, 0.3), 0.6);
    look(&mut s, 1.0, &[singer.clone(), rack]);
    // The next look finds the guitar in the middle of the rack instead:
    // a sixth of that box.
    let one = scored("guitar", Rect::from_center(middle, 0.05, 0.3), 0.6);
    look(&mut s, 2.0, &[singer, one]);
    assert_eq!(known(&s), vec![("guitar", 1.0, 1.0), ("guitar", 2.0, 2.0)]);
}

/// One slot, held by a hand-held microphone. It turns up out of reach
/// and is left over there, is followed there a second later, is lowered
/// a little, and raised again to where it had been left over. The
/// memory of that place had kept it from its own subject.
#[test]
fn a_thing_followed_to_where_it_was_left_over_stands_by_there_no_longer() {
    let mut s = capped(1);
    let at = |x: f64| [scored("microphone", mic(x, 0.5), 0.66)];
    let id = SubjectId(1);
    look(&mut s, 0.0, &at(0.5));
    look(&mut s, 1.0, &at(0.5));
    let ev = look(&mut s, 2.0, &at(0.62));
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), 1);
    look(&mut s, 3.0, &at(0.62));
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.62, 0.5));
    // The subject is on it now.
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
    look(&mut s, 4.0, &at(0.60));
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.60, 0.5));
    for now in 5..10 {
        let ev = look(&mut s, f64::from(now), &at(0.62));
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.62, 0.5));
    }
}

/// Two slots, two microphones. The first is carried out of reach and
/// left over where it turns up; the next look follows its subject
/// there, and finds a third microphone, the best-scoring, three bearer's
/// widths further on. What was left over there was the first
/// microphone, which has its subject again: the third has not been seen
/// before, and one look takes nobody's slot.
#[test]
fn what_a_subject_is_followed_to_is_no_past_for_a_newcomer_beside_it() {
    let mut s = capped(2);
    let pass = |first: f64, third: Option<f64>| {
        let mut pass = vec![
            scored("microphone", mic(first, 0.3), 0.60),
            scored("microphone", mic(0.80, 0.3), 0.62),
        ];
        pass.extend(third.map(|x| scored("microphone", mic(x, 0.3), 0.75)));
        pass
    };
    for now in 0..3 {
        look(&mut s, f64::from(now), &pass(0.20, None));
    }
    let first = s.subjects().find(|x| x.bbox == mic(0.20, 0.3)).unwrap().id;
    let ev = look(&mut s, 3.0, &pass(0.30, None));
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(known(&s), vec![("microphone", 3.0, 3.0)]);
    let ev = look(&mut s, 4.0, &pass(0.30, Some(0.36)));
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(first).unwrap().subject.bbox, mic(0.30, 0.3));
    // Only the third stands by now, first seen by this look.
    assert_eq!(known(&s), vec![("microphone", 4.0, 4.0)]);
    // Its second look: it takes the weaker one's slot.
    let ev = look(&mut s, 5.0, &pass(0.30, Some(0.36)));
    assert_eq!(retired_for(&ev, RetireReason::Displaced), vec![first]);
    assert_eq!(created(&ev).len(), 1);
}

/// Two slots, two guitars, the second pinned. A third guitar turns up
/// while the second is hidden for ten looks, and stands by. The look
/// that finds the second again, where it was, happens to miss the third.
/// That wiped the third's history as a trail of the second: a look later
/// it was new, and what is new may be a lost subject's own thing, so it
/// was given the slot kept for the first guitar, which a walker had just
/// hidden.
#[test]
fn what_stood_by_while_a_subject_was_out_of_sight_is_no_trail_of_it() {
    let mut s = capped(2);
    let first = scored("guitar", person(0.1, 0.3), 0.79);
    let pinned = scored("guitar", person(0.3, 0.3), 0.75);
    let third = scored("guitar", person(0.9, 0.8), 0.53);
    for now in 0..2 {
        second(&mut s, f64::from(now), &[first.clone(), pinned.clone()]);
    }
    s.set_pinned(SubjectId(2), true).unwrap();
    for now in 2..12 {
        let seen = [first.clone(), third.clone()];
        second_unseen(&mut s, f64::from(now), &seen, &[SubjectId(2)]);
    }
    assert_eq!(known(&s), vec![("guitar", 2.0, 11.0)]);
    let ev = second(&mut s, 12.0, &[first.clone(), pinned.clone()]);
    assert_eq!(recovered(&ev), vec![SubjectId(2)]);
    // The second guitar was nowhere else, and the third is still known.
    assert_eq!(known(&s), vec![("guitar", 2.0, 11.0)]);
    // The first is hidden for four looks, and is back.
    let mut events = Vec::new();
    for now in 13..17 {
        let seen = [pinned.clone(), third.clone()];
        events.extend(second_unseen(
            &mut s,
            f64::from(now),
            &seen,
            &[SubjectId(1)],
        ));
    }
    for now in 17..22 {
        let all = [first.clone(), pinned.clone(), third.clone()];
        events.extend(second(&mut s, f64::from(now), &all));
    }
    assert!(
        created(&events).is_empty() && retired(&events).is_empty(),
        "{events:?}"
    );
    assert_eq!(recovered(&events), vec![SubjectId(1)]);
}

/// Four slots: three guitars, and a person at the back of a deep stage,
/// too small for a tracker. A second person walks on in front and is
/// found by looks 1, 2 and 4, so their share comes with the fourth look
/// ([`crate::associate::admit`], "Fair share"). It came two looks later
/// when look 2 missed the person at the back and look 3 found them
/// again, where they were: that wiped the walker's looks as a trail.
#[test]
fn a_subject_found_again_where_it_was_costs_a_walker_no_looks() {
    for far_missed in [false, true] {
        let mut s = low_floor(4);
        let far = Rect::from_center(Point { x: 0.9, y: 0.75 }, 0.009, 0.06);
        let stage = [
            scored("guitar", person(0.1, 0.3), 0.79),
            scored("guitar", person(0.3, 0.3), 0.75),
            scored("guitar", person(0.5, 0.3), 0.70),
            body("person", far, 0.45),
        ];
        for now in 0..3 {
            second(&mut s, f64::from(now), &stage);
        }
        assert_eq!(s.len(), 4);
        // 26 px wide, a step of two widths a second, far from the back.
        let walker = |look: u32| {
            let x = 0.10 + 0.04 * f64::from(look);
            body(
                "person",
                Rect::from_center(Point { x, y: 0.75 }, 0.02, 0.1),
                0.30,
            )
        };
        let mut got = None;
        for look in 1..=6u32 {
            let mut dets = stage[..3].to_vec();
            if !(far_missed && look == 2) {
                dets.push(stage[3].clone());
            }
            if look != 3 {
                dets.push(walker(look));
            }
            let ev = second(&mut s, 2.0 + f64::from(look), &dets);
            got = got.or((!created(&ev).is_empty()).then_some(look));
        }
        assert_eq!(got, Some(4), "{far_missed}");
    }
}

/// One slot. A singer at the back of a deep stage is found by "a person"
/// and by "a singer": one subject, two prompts. A choir member beside
/// them, found by "a person" on every pass, stands by. Then one pass
/// misses the singer, and "a singer" finds the choir member for the
/// first time.
#[test]
fn what_one_prompt_left_over_is_not_the_subject_another_prompt_missed() {
    let mut s = low_floor(1);
    let far = |x: f64| Rect::from_center(Point { x, y: 0.3 }, 0.009, 0.06);
    let all = [
        body("person", far(0.50), 0.45),
        body("singer", far(0.50), 0.50),
        body("person", far(0.53), 0.40),
    ];
    for now in 0..4 {
        let ev = look(&mut s, f64::from(now), &all);
        assert_eq!(created(&ev).len(), usize::from(now == 0), "{ev:?}");
    }
    let id = SubjectId(1);
    assert!(s.record(id).unwrap().answers(&q("singer")));
    let ev = look(
        &mut s,
        4.0,
        &[all[2].clone(), body("singer", far(0.53), 0.30)],
    );
    // "A person" would have matched that box to the subject, had it been
    // the singer; it left it over instead.
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, far(0.50));
    for now in 5..10 {
        look(&mut s, f64::from(now), &all);
    }
    assert_eq!(s.record(id).unwrap().subject.bbox, far(0.50));
}

/// A detector that comes round every four seconds, and what one look
/// found is remembered for three. A bystander found on every pass keeps
/// its history: the memory is tidied when the batch has continued what
/// it found, not when a displacement in the middle of it adds a
/// bystander.
#[test]
fn a_displacement_does_not_make_a_bystander_found_by_the_same_batch_new() {
    let mut s = capped(2);
    let mut pass = vec![
        scored("guitar", person(0.30, 0.5), 0.70),
        scored("guitar", person(0.42, 0.5), 0.60),
    ];
    let hold = |s: &mut SubjectStore, at: f64| {
        let held: Vec<_> = s.records().map(|r| track(r.id(), r.subject.bbox)).collect();
        s.ingest_tracks(t(at), &held);
    };
    s.ingest_detections(t(0.0), &pass);
    hold(&mut s, 3.9);
    // A third guitar and a better fourth turn up: one look, no slot.
    pass.push(scored("guitar", person(0.60, 0.5), 0.56));
    pass.push(scored("guitar", person(0.9, 0.5), 0.80));
    let ev = s.ingest_detections(t(4.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    hold(&mut s, 7.9);
    assert_eq!(s.bystanders.len(), 2);
    assert!(s.bystanders.iter().all(|b| b.since == t(4.0)));
    // The next pass finds both again, and the better one takes the
    // weaker subject's slot.
    let ev = s.ingest_detections(t(8.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(2)]
    );
    let third = s
        .bystanders
        .iter()
        .find(|b| b.bbox == person(0.60, 0.5))
        .expect("the third guitar still stands by");
    assert_eq!((third.since, third.seen), (t(4.0), t(8.0)));
}
