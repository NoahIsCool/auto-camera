//! Whose slot it is at capacity: a lost subject's goes back to its own
//! prompt first, one poor look does not cost a subject its slot, and a
//! candidate with a claim takes a box on nothing before a subject the
//! detector has just found.

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{capped, low_floor, retired_for, scored};
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreConfig, StoreEvent};

/// Three guitars on stands, best first, and two microphones.
fn guitars_and_microphones() -> Vec<Detection> {
    vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.70),
        scored("guitar", person(0.5, 0.3), 0.53),
        scored("microphone", person(0.1, 0.8), 0.62),
        scored("microphone", person(0.3, 0.8), 0.60),
    ]
}

/// Two prompts share four slots, two each, and the third guitar has been
/// waiting for one. Then one microphone is lost and found again somewhere
/// else, too far to be re-identified. The slot it gives up is the
/// microphone's, not the waiting guitar's: taking it for the guitar left
/// guitar with three and microphone with one, the fair share took a slot
/// back from a guitar that had done nothing, and a second later that
/// guitar took its slot back in turn.
#[test]
fn the_slot_of_a_lost_subject_goes_back_to_its_own_prompt() {
    let mut s = low_floor(4);
    let pass = guitars_and_microphones();
    let ev = s.ingest_detections(t(0.0), &pass);
    // Round-robin, best first: guitar 0.79, microphone 0.62, guitar 0.70,
    // microphone 0.60. The third guitar is left over.
    assert_eq!(created(&ev).len(), 4);
    let (strong, weak, lost) = (SubjectId(1), SubjectId(3), SubjectId(4));
    assert_eq!(s.get(weak).unwrap().query, q("guitar"));
    assert_eq!(s.get(lost).unwrap().query, q("microphone"));
    // The trackers hold three of them; the second microphone gets away.
    let held: Vec<_> = (1..=3)
        .map(|i| track(SubjectId(i), s.get(SubjectId(i)).unwrap().bbox))
        .collect();
    s.ingest_tracks(t(0.9), &held);
    s.tick(t(1.0));
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
    // It turns up at the other end of the stage, on another level.
    let mut next = pass.clone();
    next[4] = scored("microphone", person(0.9, 0.3), 0.60);
    let ev = s.ingest_detections(t(1.0), &next);
    assert_eq!(retired(&ev), vec![lost], "{ev:?}");
    assert_eq!(retired_for(&ev, RetireReason::Evicted), vec![lost]);
    let newcomer = created(&ev);
    assert_eq!(newcomer, vec![SubjectId(5)]);
    assert_eq!(s.get(newcomer[0]).unwrap().query, q("microphone"));
    // Both guitars are who they were, and stay so.
    for i in 0..5 {
        let now = 2.0 + f64::from(i);
        let ev = s.ingest_detections(t(now), &next);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        s.tick(t(now));
    }
    assert_eq!(ids(&s), vec![strong, SubjectId(2), weak, SubjectId(5)]);
}

#[test]
fn a_lost_subject_that_cannot_be_evicted_still_counts_for_its_prompt() {
    // The same stage, but the microphone that got away is pinned: its
    // slot is not free, so microphone still holds two and nothing moves.
    let mut s = low_floor(4);
    let pass = guitars_and_microphones();
    s.ingest_detections(t(0.0), &pass);
    let lost = SubjectId(4);
    s.set_pinned(lost, true).unwrap();
    let held: Vec<_> = (1..=3)
        .map(|i| track(SubjectId(i), s.get(SubjectId(i)).unwrap().bbox))
        .collect();
    s.ingest_tracks(t(0.9), &held);
    s.tick(t(1.0));
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
    let mut next = pass.clone();
    next[4] = scored("microphone", person(0.9, 0.3), 0.60);
    let ev = s.ingest_detections(t(1.0), &next);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.len(), 4);
}

/// Three guitars hold the three slots and a fourth, a steady 0.53, waits.
/// `third` is what the weakest of the three scores on each pass.
fn fourth_guitar_against(config: StoreConfig, third: &[f32]) -> Vec<Vec<StoreEvent>> {
    let mut s = store_with(config);
    let mut log = Vec::new();
    for (i, &score) in third.iter().enumerate() {
        let now = i as f64;
        let pass = [
            scored("guitar", person(0.1, 0.5), 0.79),
            scored("guitar", person(0.3, 0.5), 0.75),
            scored("guitar", person(0.5, 0.5), score),
            scored("guitar", person(0.7, 0.5), 0.53),
        ];
        let ev = s.ingest_detections(t(now), &pass);
        let held: Vec<_> = s.records().map(|r| track(r.id(), r.subject.bbox)).collect();
        s.ingest_tracks(t(now + 0.5), &held);
        s.tick(t(now + 0.5));
        log.push(ev);
    }
    log
}

/// A store of three slots with the studio's floor, under which a poor
/// look still counts as a look.
fn three_slots() -> StoreConfig {
    StoreConfig {
        max_subjects: 3,
        min_score: 0.15,
        ..StoreConfig::default()
    }
}

#[test]
fn one_poor_look_does_not_cost_a_subject_its_slot() {
    // Someone walks in front of the third guitar: 0.34 on one pass, as
    // measured on a real stage, and 0.70 again on the next.
    let looks = [0.70, 0.70, 0.34, 0.70, 0.41, 0.36, 0.70, 0.70];
    let log = fourth_guitar_against(three_slots(), &looks);
    for (i, ev) in log.iter().enumerate().skip(1) {
        assert!(
            created(ev).is_empty() && retired(ev).is_empty(),
            "{i}: {ev:?}"
        );
    }
    // Held against the newest score alone, the fourth guitar took the
    // slot on the first poor look.
    let config = StoreConfig {
        score_memory: std::time::Duration::ZERO,
        ..three_slots()
    };
    let log = fourth_guitar_against(config, &looks);
    assert_eq!(
        retired_for(&log[2], RetireReason::Displaced),
        vec![SubjectId(3)]
    );
}

#[test]
fn a_subject_that_has_scored_poorly_for_as_long_as_the_memory_is_held_to_that() {
    // The third guitar is turned away for good: 0.34 from the third pass
    // on. For ten seconds it still defends the 0.70 of the second pass
    // (t = 1 s); the pass at t = 12 s is the first for which that look is
    // too old.
    let mut looks = vec![0.70, 0.70];
    looks.resize(14, 0.34);
    let log = fourth_guitar_against(three_slots(), &looks);
    for (i, ev) in log.iter().enumerate().take(12).skip(1) {
        assert!(
            created(ev).is_empty() && retired(ev).is_empty(),
            "{i}: {ev:?}"
        );
    }
    assert_eq!(
        retired_for(&log[12], RetireReason::Displaced),
        vec![SubjectId(3)]
    );
    assert_eq!(created(&log[12]), vec![SubjectId(4)]);
    // And the guitar it replaced does not take the slot back.
    assert!(created(&log[13]).is_empty() && retired(&log[13]).is_empty());
}

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// Three slots: two microphones on stands (subjects 2 and 3) and one in a
/// hand (subject 1, the best-scoring), none of which a tracker can hold,
/// all seen twice. Returns the store at t = 1 s and the two stands.
fn stands_and_a_hand() -> (crate::SubjectStore, Vec<Detection>) {
    let mut s = capped(3);
    let pass = vec![
        scored("microphone", mic(0.2, 0.2), 0.62),
        scored("microphone", mic(0.3, 0.2), 0.60),
        scored("microphone", mic(0.5, 0.5), 0.66),
    ];
    for now in [0.0, 1.0] {
        s.ingest_detections(t(now), &pass);
        for id in 1..=3 {
            s.tracker_failed(SubjectId(id));
        }
    }
    assert!(s.records().all(|r| r.confirmed && r.is_untracked()));
    assert_eq!(s.record(SubjectId(1)).unwrap().subject.bbox, mic(0.5, 0.5));
    (s, pass[..2].to_vec())
}

#[test]
fn a_candidate_with_a_claim_takes_the_box_on_nothing_first() {
    // The hand-held microphone turns up across the stage, out of reach.
    // It outscores the weaker stand by the margin, which entitles it to a
    // slot; the slot it takes is the one of the subject that this pass
    // did not find, its own old box, not a stand's.
    let (mut s, stands) = stands_and_a_hand();
    let mut pass = stands.clone();
    pass.push(scored("microphone", mic(0.9, 0.5), 0.66));
    let ev = s.ingest_detections(t(2.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(retired(&ev).len(), 1);
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(ids(&s), vec![SubjectId(2), SubjectId(3), SubjectId(4)]);
}

#[test]
fn a_missed_pass_alone_gives_nobody_a_claim() {
    // A fourth microphone on a stand, weaker than all three, while the
    // hand-held one is missed: it beats no one, so it takes no slot, not
    // even that of the subject nothing vouches for right now.
    let (mut s, stands) = stands_and_a_hand();
    let mut pass = stands.clone();
    pass.push(scored("microphone", mic(0.4, 0.2), 0.56));
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // Nor does one that only equals the weakest stand.
    pass[2] = scored("microphone", mic(0.4, 0.2), 0.62);
    let ev = s.ingest_detections(t(2.5), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2), SubjectId(3)]);
}

#[test]
fn a_result_about_an_older_frame_takes_nobody_for_a_box_on_nothing() {
    // The same stage, last seen at t = 1 s, and a result about the frame
    // at 0.5 s that arrives late: the stands, and a microphone across the
    // stage that beats the weaker one. That frame did not show the
    // microphone in the hand where its subject is, but the subject was
    // seen there since. The stand goes, as it would with every subject
    // found.
    let (mut s, stands) = stands_and_a_hand();
    let mut pass = stands.clone();
    pass.push(scored("microphone", mic(0.9, 0.5), 0.66));
    let ev = s.ingest_detections(t(0.5), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(3)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
}

#[test]
fn a_tracker_vouches_for_a_subject_a_pass_missed() {
    // Three guitars hold the three slots, each with a tracker.
    let mut s = capped(3);
    let pass = [
        scored("guitar", person(0.1, 0.5), 0.79),
        scored("guitar", person(0.3, 0.5), 0.75),
        scored("guitar", person(0.5, 0.5), 0.60),
    ];
    s.ingest_detections(t(0.0), &pass);
    let held: Vec<_> = (1..=3)
        .map(|i| track(SubjectId(i), s.get(SubjectId(i)).unwrap().bbox))
        .collect();
    s.ingest_tracks(t(0.9), &held);
    // A fourth, better than the weakest, turns up on a pass that misses
    // the best one. Its tracker still holds that one: it is no box on
    // nothing, and the weakest goes as ever.
    let next = [
        pass[1].clone(),
        pass[2].clone(),
        scored("guitar", person(0.8, 0.5), 0.70),
    ];
    let ev = s.ingest_detections(t(1.0), &next);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(3)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
}

#[test]
fn a_claim_on_one_prompt_takes_no_slot_of_another() {
    // Three slots: a guitar with a tracker, and two microphones that
    // only the detector observes.
    let mut s = capped(3);
    let guitar = scored("guitar", person(0.2, 0.7), 0.50);
    let first = scored("microphone", mic(0.5, 0.3), 0.62);
    let second = scored("microphone", mic(0.6, 0.3), 0.60);
    for now in [0.0, 1.0] {
        s.ingest_detections(t(now), &[guitar.clone(), first.clone(), second.clone()]);
        s.tracker_failed(SubjectId(2));
        s.tracker_failed(SubjectId(3));
        s.ingest_tracks(t(now + 0.5), &[track(SubjectId(1), person(0.2, 0.7))]);
    }
    assert_eq!(s.get(SubjectId(1)).unwrap().query, q("guitar"));
    // A better guitar turns up on a pass that misses the second
    // microphone. Its claim is on the guitar it beats. The microphone's
    // box may be on nothing, but it is another prompt's slot, and
    // "microphone" holds no more than its share.
    let pass = [guitar, scored("guitar", person(0.8, 0.7), 0.60), first];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(retired(&ev).len(), 1);
    assert_eq!(ids(&s), vec![SubjectId(2), SubjectId(3), SubjectId(4)]);
}

#[test]
fn outscoring_a_subject_that_cannot_be_displaced_is_no_claim() {
    // Two slots: a microphone in a hand, and a weaker one on a stand
    // that the operator pinned.
    let mut s = capped(2);
    let pass = [
        scored("microphone", mic(0.5, 0.5), 0.66),
        scored("microphone", mic(0.2, 0.2), 0.50),
    ];
    for now in [0.0, 1.0] {
        s.ingest_detections(t(now), &pass);
        s.tracker_failed(SubjectId(1));
        s.tracker_failed(SubjectId(2));
    }
    s.set_pinned(SubjectId(2), true).unwrap();
    // A third beats the pinned one, whose slot is not to be had, and not
    // the one in the hand, which this pass happens to miss. It has a
    // claim on nobody's slot, so the missed one keeps its own.
    let next = [pass[1].clone(), scored("microphone", mic(0.9, 0.5), 0.60)];
    let ev = s.ingest_detections(t(2.0), &next);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
}
