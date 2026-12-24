//! A lost subject is expected back: for a few seconds its slot is kept
//! for it. It goes to nobody when the subject was followed until it was
//! lost (a tracker held it, and the detector had found it lately), and
//! otherwise to nothing but what may be its own thing. A subject that
//! one look admitted and nothing saw again is not waited for.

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

/// On a real stage a guitarist whose tracker had lost them two seconds
/// before gave their slot to a faint box at the lower edge of the
/// picture. "A person" had found the box, and the guitarist answered
/// "a person" as well: by its prompt and size the box was what may be
/// the lost subject's own thing.
#[test]
fn a_subject_that_a_tracker_followed_keeps_its_slot_whatever_turns_up() {
    // A guitar turns up where none was, on another level of the stage:
    // of the hidden guitar's prompt and size, and not something that
    // stood by while that was found. But a tracker followed the third
    // guitar until a second ago. It is behind whoever walks past, and
    // this is another one, which waits however many looks find it.
    let mut pass = vec![
        guitars()[0].clone(),
        guitars()[1].clone(),
        guitars()[3].clone(),
    ];
    pass.push(scored("guitar", person(0.9, 0.8), 0.70));
    let mut s = third_guitar_hidden(StoreConfig::default());
    assert!(s.record(SubjectId(3)).unwrap().followed);
    for now in [3.0, 4.0, 5.0] {
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    // The walker has passed, and the guitar is the subject it was.
    let mut back = guitars();
    back.push(pass[3].clone());
    let ev = s.ingest_detections(t(6.0), &back);
    assert_eq!(recovered(&ev), vec![SubjectId(3)]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // Had it not come back, its slot would have been free four seconds
    // after it was lost, at 6.9 s: for the better of the two that wait.
    let mut s = third_guitar_hidden(StoreConfig::default());
    for now in [3.0, 4.0, 5.0, 6.0] {
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = s.ingest_detections(t(7.0), &pass);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, person(0.9, 0.8));
}

/// As [`third_guitar_hidden`], but only the detector stops finding the
/// third guitar at 2 s: its tracker reports until `last` tenths of a
/// second, as one that sits on the background does until the engine
/// stops passing its boxes on. Returns the store a second after that,
/// when the subject (id 3) is lost.
fn third_guitar_unfound(last: u32) -> SubjectStore {
    let mut s = store_with(StoreConfig {
        max_subjects: 3,
        ..StoreConfig::default()
    });
    for now in [0.0, 1.0] {
        second(&mut s, now, &guitars());
    }
    let seen = [
        guitars()[0].clone(),
        guitars()[1].clone(),
        guitars()[3].clone(),
    ];
    for tenth in 20..=last + 10 {
        let at = ms(100 * u64::from(tenth));
        if tenth % 10 == 0 {
            let ev = s.ingest_detections(at, &seen);
            assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        }
        let tracks: Vec<_> = guitars()
            .iter()
            .zip(1..)
            .take(if tenth <= last { 3 } else { 2 })
            .map(|(guitar, id)| track(SubjectId(id), guitar.bbox))
            .collect();
        s.ingest_tracks(at, &tracks);
        s.tick(at);
    }
    assert_eq!(s.get(SubjectId(3)).unwrap().state, TrackState::Lost);
    s
}

/// A tracker that sits on the background stays sure of itself, so the
/// engine stops passing its boxes on once the detector has not found the
/// subject for three seconds, and the subject is lost a second later.
/// Its thing is not where the box is: somebody carried the guitar off.
#[test]
fn a_tracker_that_the_detector_no_longer_backed_followed_nothing() {
    // The last look that found the third guitar was the one at 1 s, and
    // its tracker reported until 4.9 s. Lost at 5.9 s, the subject was
    // last found longer ago than a slot is kept.
    let mut s = third_guitar_unfound(49);
    let third = s.record(SubjectId(3)).unwrap();
    assert_eq!(third.lost_since, Some(ms(5_900)));
    assert!(!third.followed);
    // So the guitar that turns up across the stage may be it, and has
    // its slot with the second look that finds it, a second after the
    // loss. The fourth guitar stood by all along, and waits.
    let mut pass = vec![
        guitars()[0].clone(),
        guitars()[1].clone(),
        guitars()[3].clone(),
    ];
    pass.push(scored("guitar", person(0.9, 0.8), 0.70));
    let ev = s.ingest_detections(t(6.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(7.0), &pass);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, person(0.9, 0.8));
    // A tracker that fell silent three seconds after the last detection
    // was backed to the end: its subject keeps the slot like any that
    // was followed.
    let mut s = third_guitar_unfound(40);
    let third = s.record(SubjectId(3)).unwrap();
    assert_eq!(third.lost_since, Some(ms(5_000)));
    assert!(third.followed);
    for now in [6.0, 7.0, 8.0] {
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = s.ingest_detections(t(9.0), &pass);
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
}

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// Four microphones, best first; the store has room for three.
fn microphones() -> Vec<Detection> {
    vec![
        scored("microphone", mic(0.1, 0.3), 0.79),
        scored("microphone", mic(0.3, 0.3), 0.75),
        scored("microphone", mic(0.5, 0.3), 0.70),
        scored("microphone", mic(0.7, 0.3), 0.53),
    ]
}

/// Three microphones hold the three slots, none of them with a tracker,
/// all seen twice; the fourth has stood by all along. From t = 2 s on no
/// look finds the third. Returns the store at t = 4.9 s, when that
/// subject (id 3) has been lost since 4 s, and the pass that finds the
/// other three.
fn third_microphone_gone() -> (SubjectStore, Vec<Detection>) {
    let mut s = store_with(StoreConfig {
        max_subjects: 3,
        ..StoreConfig::default()
    });
    for now in [0.0, 1.0] {
        second(&mut s, now, &microphones());
    }
    assert!(s.records().all(|r| r.confirmed && r.is_untracked()));
    let rest = vec![
        microphones()[0].clone(),
        microphones()[1].clone(),
        microphones()[3].clone(),
    ];
    for now in [2.0, 3.0, 4.0] {
        let ev = second(&mut s, now, &rest);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let third = s.record(SubjectId(3)).unwrap();
    assert_eq!(third.lost_since, Some(t(4.0)));
    assert!(!third.followed);
    (s, rest)
}

#[test]
fn what_may_be_the_own_thing_of_a_subject_nothing_followed_has_its_slot() {
    // A microphone turns up where none was, across the stage and lower:
    // further than a subject adrift is followed, but of the lost one's
    // prompt and size, and not something that stood by while that was
    // found. Nothing followed the third microphone. The looks stopped
    // finding it where it was, so this is it, most likely, carried
    // there. One look may be a fluke and takes nobody's slot; the second
    // has it.
    let (mut s, rest) = third_microphone_gone();
    let mut pass = rest.clone();
    pass.push(scored("microphone", mic(0.9, 0.8), 0.70));
    let ev = s.ingest_detections(t(5.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(6.0), &pass);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![SubjectId(3)]);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, mic(0.9, 0.8));
    // Its thing has a subject there: no place was given up.
    assert!(s.given_up.is_empty());
    // What is much wider, much lower or much higher than the microphone
    // is not it, nor is a person where the microphone was an object:
    // each waits for the slot like anything else.
    let there = |w: f64, h: f64| Rect::from_center(Point { x: 0.9, y: 0.8 }, w, h);
    let others = [
        scored("microphone", there(0.03, 0.055), 0.70),
        scored("microphone", there(0.008, 0.02), 0.70),
        scored("microphone", there(0.008, 0.13), 0.70),
        body("microphone", there(0.008, 0.055), 0.70),
    ];
    for other in others {
        let (mut s, _) = third_microphone_gone();
        pass[3] = other;
        for now in [5.0, 6.0] {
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
    // "microphone" finds something across the stage. A tracker followed
    // the lost microphone until two seconds ago, so this is another one,
    // and it waits as well: seen twice it takes nobody's slot, and seen
    // three times it has no share to claim, because the slot kept for
    // the lost one still counts for "microphone".
    let mut pass = rest.clone();
    pass.push(scored("microphone", person(0.9, 0.3), 0.60));
    for now in [4.0, 5.0, 6.0] {
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    // Four seconds after the loss the slot is nobody's. "microphone"
    // holds one slot now and "guitar" two, so the microphone has it,
    // before the guitar that has waited longer, and both guitars are
    // who they were.
    let ev = s.ingest_detections(t(7.0), &pass);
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
    // Three slots. Two people seen twice, the first of them on a box no
    // tracker could start on, and a third whom one look admitted.
    let mut s = low_floor(3);
    let (a, c, b) = (
        scored("person", person(0.1, 0.3), 0.5),
        scored("person", person(0.5, 0.3), 0.5),
        scored("person", person(0.9, 0.3), 0.5),
    );
    let (first, kept, once) = (SubjectId(1), SubjectId(2), SubjectId(3));
    s.ingest_detections(t(0.0), &[a.clone(), c.clone()]);
    s.tracker_failed(first);
    s.ingest_detections(t(1.0), &[a, c, b]);
    s.tracker_failed(first);
    assert!(s.record(first).unwrap().confirmed && !s.record(once).unwrap().confirmed);
    // Someone turns up on another level, twice, and finds no slot. No
    // look finds the first any more: it is lost at 4 s, and nothing had
    // followed it. The third, held by its tracker until 3.5 s, is lost
    // at 4.5 s.
    let newcomer = scored("person", person(0.3, 0.8), 0.5);
    let held = [kept, once];
    // A look that finds the newcomer alone, or half a second of the
    // trackers of those named.
    let steps = [
        (1.2, None),
        (1.5, Some(&held[..])),
        (2.0, Some(&held[..])),
        (2.5, Some(&held[..])),
        (3.0, None),
        (3.0, Some(&held[..])),
        (3.5, Some(&held[..])),
        (4.0, Some(&held[..1])),
        (4.5, Some(&held[..1])),
    ];
    for (now, trackers) in steps {
        let Some(trackers) = trackers else {
            let ev = s.ingest_detections(t(now), std::slice::from_ref(&newcomer));
            assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
            continue;
        };
        let tracks: Vec<_> = trackers
            .iter()
            .map(|&id| track(id, s.get(id).unwrap().bbox))
            .collect();
        s.ingest_tracks(t(now), &tracks);
        s.tick(t(now));
    }
    assert_eq!(s.record(first).unwrap().lost_since, Some(t(4.0)));
    assert!(!s.record(first).unwrap().followed);
    assert_eq!(s.record(once).unwrap().lost_since, Some(t(4.5)));
    // The newcomer is found again: seen before, and left over since
    // either was last found, they may be either, and may have the slot
    // kept for the first. The slot that goes is the one nobody is
    // expected back for, although the other has been lost for longer.
    let ev = s.ingest_detections(t(5.0), &[newcomer]);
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
