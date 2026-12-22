//! A lost subject is expected back: for a few seconds its slot is kept
//! for it, and goes to nothing but what may be its own thing. A subject
//! that one look admitted and nothing saw again is not waited for.

use std::time::Duration;

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{body, low_floor, retired_for, scored, second};
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore};

/// Four guitars on stands, best first; the store has room for three.
fn guitars() -> Vec<Detection> {
    vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.75),
        scored("guitar", person(0.5, 0.3), 0.70),
        scored("guitar", person(0.7, 0.3), 0.53),
    ]
}

/// Three guitars hold the three slots of a store with `config`'s rules,
/// each with a tracker, all seen twice; the fourth has stood by all
/// along. Then someone walks in front of the third: from t = 2 s on
/// neither the detector nor its tracker finds it. Returns the store at
/// t = 2.9 s, when that subject (id 3) is lost.
fn third_guitar_hidden(config: StoreConfig) -> SubjectStore {
    let mut s = store_with(StoreConfig {
        max_subjects: 3,
        ..config
    });
    for now in [0.0, 1.0] {
        let ev = second(&mut s, now, &guitars());
        assert_eq!(created(&ev).len(), if now == 0.0 { 3 } else { 0 });
    }
    assert!(s.records().all(|r| r.confirmed && r.tracker_running));
    hidden_second(&mut s, 2.0);
    let third = s.record(SubjectId(3)).unwrap();
    assert_eq!(third.subject.state, TrackState::Lost);
    assert_eq!(third.lost_since, Some(t(2.9)));
    s
}

/// The pass at `now` seconds and the second after it while the third
/// guitar is hidden: the detector finds the other three, and the trackers
/// of the first two hold them. Returns what the pass reported.
fn hidden_second(s: &mut SubjectStore, now: f64) -> Vec<StoreEvent> {
    let seen = [
        guitars()[0].clone(),
        guitars()[1].clone(),
        guitars()[3].clone(),
    ];
    let ev = s.ingest_detections(t(now), &seen);
    for frame in 1..10 {
        let at = t(now + 0.1 * f64::from(frame));
        let held = [
            track(SubjectId(1), person(0.1, 0.3)),
            track(SubjectId(2), person(0.3, 0.3)),
        ];
        s.ingest_tracks(at, &held);
        s.tick(at);
    }
    ev
}

/// On a real stage a speaker walked past a guitar on its stand. The
/// guitar's slot went to the fourth guitar, which had been waiting, and
/// three seconds later the guitar took it back by its better score: two
/// subjects made and two retired, with their shots, for one walk past.
#[test]
fn the_slot_of_a_subject_hidden_for_a_moment_is_kept_for_it() {
    let mut s = third_guitar_hidden(StoreConfig::default());
    for now in [3.0, 4.0, 5.0] {
        let ev = hidden_second(&mut s, now);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    // The walker has passed: the guitar is found where it was, and is
    // the subject it always was.
    let ev = second(&mut s, 6.0, &guitars());
    assert_eq!(recovered(&ev), vec![SubjectId(3)]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2), SubjectId(3)]);
}

#[test]
fn it_is_given_up_once_the_subject_is_no_longer_expected_back() {
    let mut s = third_guitar_hidden(StoreConfig::default());
    // Lost at 2.9 s and expected back for four seconds.
    for now in [3.0, 4.0, 5.0, 6.0] {
        let ev = hidden_second(&mut s, now);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = hidden_second(&mut s, 7.0);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, person(0.7, 0.3));
    // With nothing expected back, the slot is free the moment the
    // subject is lost.
    let mut s = third_guitar_hidden(StoreConfig {
        reidentify_within: Duration::ZERO,
        ..StoreConfig::default()
    });
    let ev = hidden_second(&mut s, 3.0);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
}

#[test]
fn what_may_be_its_own_thing_has_the_slot_on_its_second_look() {
    // A guitar turns up where none was, on another level of the stage:
    // further than a lost subject is followed, but of its prompt and
    // size, and not something that stood by while it was found. The
    // third guitar, carried there, most likely. One look may be a fluke
    // and takes nobody's slot; the second has it.
    let mut s = third_guitar_hidden(StoreConfig::default());
    let mut pass = vec![
        guitars()[0].clone(),
        guitars()[1].clone(),
        guitars()[3].clone(),
    ];
    pass.push(scored("guitar", person(0.9, 0.8), 0.70));
    let ev = s.ingest_detections(t(3.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(4.0), &pass);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, person(0.9, 0.8));
    // Its thing has a subject there: no place was given up.
    assert!(s.given_up.is_empty());
    // What is much narrower, much wider, much lower or much higher than
    // the guitar is not it, nor is a person where the guitar was an
    // object: each waits for the slot like anything else.
    let there = |w: f64, h: f64| Rect::from_center(Point { x: 0.8, y: 0.8 }, w, h);
    let high = Rect::from_center(Point { x: 0.9, y: 0.6 }, 0.1, 0.62);
    let others = [
        scored("guitar", there(0.03, 0.3), 0.70),
        scored("guitar", there(0.35, 0.3), 0.70),
        scored("guitar", there(0.1, 0.14), 0.70),
        scored("guitar", high, 0.70),
        body("guitar", there(0.1, 0.3), 0.70),
    ];
    for other in others {
        let mut s = third_guitar_hidden(StoreConfig::default());
        pass[3] = other;
        for now in [3.0, 4.0] {
            let ev = s.ingest_detections(t(now), &pass);
            assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        }
    }
}

/// Two guitars and two microphones share four slots, all seen twice, and
/// a third guitar waits. Returns the store at t = 2.9 s, when the second
/// microphone (id 4), which its tracker lost at 2 s, is lost; and the
/// pass that finds everything but that microphone.
fn second_microphone_lost() -> (SubjectStore, Vec<Detection>) {
    let mut s = low_floor(4);
    let pass = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.70),
        scored("guitar", person(0.5, 0.3), 0.53),
        scored("microphone", person(0.1, 0.8), 0.62),
        scored("microphone", person(0.3, 0.8), 0.60),
    ];
    for now in [0.0, 1.0] {
        second(&mut s, now, &pass);
    }
    let lost = SubjectId(4);
    assert_eq!(s.get(lost).unwrap().bbox, person(0.3, 0.8));
    assert!(s.records().all(|r| r.confirmed));
    let rest = pass[..4].to_vec();
    s.ingest_detections(t(2.0), &rest);
    for frame in 1..10 {
        let at = t(2.0 + 0.1 * f64::from(frame));
        let held: Vec<_> = (1..=3)
            .map(|i| track(SubjectId(i), s.get(SubjectId(i)).unwrap().bbox))
            .collect();
        s.ingest_tracks(at, &held);
        s.tick(at);
    }
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
    (s, rest)
}

/// On a real stage a lost subject's slot went to another prompt's thing
/// that had been waiting; a second later its own prompt found something
/// and took a slot back by fair share. Two subjects for one loss.
#[test]
fn another_prompts_thing_waits_while_the_slot_is_kept() {
    let (mut s, rest) = second_microphone_lost();
    // The third guitar is found, as on every pass: no slot for it. Nor
    // for a guitar nobody has seen before, of the microphone's very size:
    // it is another prompt's thing, not the microphone come back.
    let mut pass = rest.clone();
    pass.push(scored("guitar", person(0.9, 0.3), 0.45));
    let ev = s.ingest_detections(t(3.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // "microphone" finds something across the stage. With the second
    // look that finds it, its lost subject's slot is the one it takes,
    // and both guitars are who they were.
    let mut pass = rest.clone();
    pass.push(scored("microphone", person(0.9, 0.3), 0.60));
    let ev = s.ingest_detections(t(4.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(5.0), &pass);
    assert_eq!(retired(&ev), vec![SubjectId(4)]);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(4)]);
    assert_eq!(created(&ev), vec![SubjectId(5)]);
    assert_eq!(s.get(SubjectId(5)).unwrap().query, q("microphone"));
    assert_eq!(
        ids(&s),
        vec![SubjectId(1), SubjectId(2), SubjectId(3), SubjectId(5)]
    );
}

#[test]
fn a_slot_given_up_is_nobodys_and_goes_to_whoever_waits() {
    let (mut s, rest) = second_microphone_lost();
    // Lost at 2.9 s; nothing of "microphone" turns up.
    for now in [3.0, 4.0, 5.0, 6.0] {
        let ev = s.ingest_detections(t(now), &rest);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = s.ingest_detections(t(7.0), &rest);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(4)]);
    assert_eq!(created(&ev), vec![SubjectId(5)]);
    assert_eq!(s.get(SubjectId(5)).unwrap().query, q("guitar"));
}

#[test]
fn a_free_slot_goes_before_one_that_is_kept() {
    // Three slots. Two people seen twice, and a third whom one look
    // admitted.
    let mut s = low_floor(3);
    let (a, c, b) = (
        scored("person", person(0.1, 0.3), 0.5),
        scored("person", person(0.5, 0.3), 0.5),
        scored("person", person(0.9, 0.3), 0.5),
    );
    s.ingest_detections(t(0.0), &[a.clone(), c.clone()]);
    s.ingest_detections(t(1.0), &[a, c, b]);
    let (first, kept, once) = (SubjectId(1), SubjectId(2), SubjectId(3));
    assert!(s.record(first).unwrap().confirmed && !s.record(once).unwrap().confirmed);
    // Someone turns up on another level, and finds no slot.
    let newcomer = scored("person", person(0.3, 0.8), 0.5);
    let ev = s.ingest_detections(t(1.2), std::slice::from_ref(&newcomer));
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // The first is lost at 2 s; the third, held a little longer by its
    // tracker, at 2.5 s.
    for (now, held) in [
        (1.5, vec![kept, once]),
        (2.0, vec![kept]),
        (2.5, vec![kept]),
    ] {
        let tracks: Vec<_> = held
            .iter()
            .map(|&id| track(id, s.get(id).unwrap().bbox))
            .collect();
        s.ingest_tracks(t(now), &tracks);
        s.tick(t(now));
    }
    assert_eq!(s.record(first).unwrap().lost_since, Some(t(2.0)));
    assert_eq!(s.record(once).unwrap().lost_since, Some(t(2.5)));
    // The newcomer is found again: seen before, and left over since
    // either was last found, they may be either, and may have the slot
    // kept for the first. The slot that goes is the one nobody is
    // expected back for, although the other has been lost for longer.
    let ev = s.ingest_detections(t(3.0), &[newcomer]);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![once]);
    assert_eq!(ids(&s), vec![first, kept, SubjectId(4)]);
    assert_eq!(s.get(first).unwrap().state, TrackState::Lost);
}

#[test]
fn a_kept_slot_still_counts_for_its_prompt() {
    // Five slots: three guitars and two microphones, and a third
    // microphone that has stood by all along. While the second
    // microphone is expected back, "microphone" holds two slots, one
    // fewer than "guitar": the one that stood by, which is not the lost
    // one come back either, gets no fair share out of the loss.
    let mut s = low_floor(5);
    let pass = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.70),
        scored("guitar", person(0.5, 0.3), 0.66),
        scored("microphone", person(0.1, 0.8), 0.62),
        scored("microphone", person(0.3, 0.8), 0.60),
        scored("microphone", person(0.5, 0.8), 0.40),
    ];
    for now in [0.0, 1.0] {
        second(&mut s, now, &pass);
    }
    let lost = SubjectId(4);
    assert_eq!(s.get(lost).unwrap().bbox, person(0.3, 0.8));
    assert_eq!(s.len(), 5);
    let mut rest = pass.clone();
    rest.remove(4);
    for now in [2.0, 3.0, 4.0, 5.0] {
        let ev = s.ingest_detections(t(now), &rest);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        for frame in 1..10 {
            let at = t(now + 0.1 * f64::from(frame));
            let held: Vec<_> = [1, 2, 3, 5]
                .map(|i| track(SubjectId(i), s.get(SubjectId(i)).unwrap().bbox))
                .to_vec();
            s.ingest_tracks(at, &held);
            s.tick(at);
        }
    }
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
}

/// Whose turn it is goes by the slots each prompt holds, and a slot kept
/// for a lost subject is still its prompt's.
#[test]
fn a_prompt_with_a_slot_kept_for_it_does_not_go_first() {
    // Four slots, three of them in use: two guitars and a microphone.
    let mut s = low_floor(4);
    let mut pass = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.70),
        scored("microphone", person(0.1, 0.8), 0.62),
    ];
    for now in [0.0, 1.0] {
        second(&mut s, now, &pass);
    }
    // Someone stands in front of the second guitar: lost at 2.9 s.
    let lost = SubjectId(3);
    assert_eq!(s.get(lost).unwrap().bbox, person(0.3, 0.3));
    pass.remove(1);
    s.ingest_detections(t(2.0), &pass);
    for frame in 1..10 {
        let at = t(2.0 + 0.1 * f64::from(frame));
        let held: Vec<_> = [1, 2]
            .map(|i| track(SubjectId(i), s.get(SubjectId(i)).unwrap().bbox))
            .to_vec();
        s.ingest_tracks(at, &held);
        s.tick(at);
    }
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
    // The next look finds something new for each prompt: a rack of
    // guitars, far too wide to be the lost one, and a microphone. There
    // is room for one. "guitar" holds two slots and "microphone" one,
    // so the microphone has it.
    let rack = Rect::from_center(Point { x: 0.7, y: 0.3 }, 0.35, 0.3);
    pass.push(scored("guitar", rack, 0.60));
    pass.push(scored("microphone", person(0.7, 0.8), 0.50));
    let ev = s.ingest_detections(t(3.0), &pass);
    assert_eq!(created(&ev), vec![SubjectId(4)], "{ev:?}");
    assert_eq!(s.get(SubjectId(4)).unwrap().query, q("microphone"));
    assert!(retired(&ev).is_empty(), "{ev:?}");
}
