//! Whose slot it is at capacity: a lost subject's goes back to its own
//! prompt first, one poor look does not cost a subject its slot, a
//! candidate with a claim takes a box on nothing before a subject the
//! detector has just found, and of several subjects it has a claim on,
//! which one gives way.

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{TRACKABLE, body, capped, low_floor, retired_for, scored, second};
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
    // slot once a second look has found it there; the slot it takes is
    // the one of the subject that these passes did not find, its own old
    // box, not a stand's.
    let (mut s, stands) = stands_and_a_hand();
    let mut pass = stands.clone();
    pass.push(scored("microphone", mic(0.9, 0.5), 0.66));
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(3.0), &pass);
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
    // even that of the subject nothing vouches for right now, and not
    // on its second look either.
    let (mut s, stands) = stands_and_a_hand();
    let mut pass = stands.clone();
    pass.push(scored("microphone", mic(0.4, 0.2), 0.56));
    for now in [2.0, 2.5] {
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    // Nor does one that only equals the weakest stand.
    pass[2] = scored("microphone", mic(0.4, 0.2), 0.62);
    let ev = s.ingest_detections(t(3.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2), SubjectId(3)]);
}

#[test]
fn a_result_about_an_older_frame_takes_nobody_for_a_box_on_nothing() {
    // The same stage, last seen at t = 1 s, and results about two older
    // frames that arrive late. Both show a fourth microphone across the
    // stage that beats the weaker stand; the first is one look, and
    // takes no slot.
    let (mut s, stands) = stands_and_a_hand();
    let fourth = scored("microphone", mic(0.9, 0.5), 0.66);
    let mut pass = stands.clone();
    pass.push(scored("microphone", mic(0.5, 0.5), 0.66));
    pass.push(fourth.clone());
    let ev = s.ingest_detections(t(0.25), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // The frame at 0.5 s did not show the microphone in the hand where
    // its subject is, but the subject was seen there since. The stand
    // goes, as it would with every subject found.
    let mut pass = stands.clone();
    pass.push(fourth);
    let ev = s.ingest_detections(t(0.5), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(3)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    // The stand stands by now, as something that has been there: it was
    // a subject, whatever frame the result that displaced it was about.
    assert_eq!(s.bystanders.len(), 1);
    let stand = &s.bystanders[0];
    assert_eq!((stand.bbox, stand.found), (mic(0.3, 0.2), 0b111));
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
    // A fourth, better than the weakest, turns up: one look, no slot.
    let fourth = scored("guitar", person(0.8, 0.5), 0.70);
    let mut all = pass.to_vec();
    all.push(fourth.clone());
    let ev = s.ingest_detections(t(1.0), &all);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    s.ingest_tracks(t(1.9), &held);
    // The second look that finds it misses the best one. Its tracker
    // still holds that one: it is no box on nothing, and the weakest
    // goes as ever.
    let next = [pass[1].clone(), pass[2].clone(), fourth];
    let ev = s.ingest_detections(t(2.0), &next);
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
    // A better guitar turns up on passes that miss the second
    // microphone. Its claim, once a second look has found it, is on the
    // guitar it beats. The microphone's box may be on nothing, but it is
    // another prompt's slot, and "microphone" holds no more than its
    // share.
    let pass = [guitar, scored("guitar", person(0.8, 0.7), 0.60), first];
    let ev = s.ingest_detections(t(2.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    s.ingest_tracks(t(2.5), &[track(SubjectId(1), person(0.2, 0.7))]);
    let ev = s.ingest_detections(t(3.0), &pass);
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

/// Three slots: a hand-held microphone (subject 1, the best of its
/// prompt) and two on stands; a fourth stand has stood by all along. On
/// one pass the detector misses the hand-held one, and the fourth stand
/// has a look that beats the weakest stand by the margin. A box on
/// nothing goes first only for a candidate that may be its thing, and
/// the stand that stood by is not.
#[test]
fn a_stand_that_stood_by_does_not_take_the_slot_of_a_microphone_missed_once() {
    let mut s = capped(3);
    let hand = scored("microphone", mic(0.5, 0.5), 0.66);
    let first = scored("microphone", mic(0.2, 0.2), 0.62);
    let weak = scored("microphone", mic(0.3, 0.2), 0.50);
    let fourth = |score: f32| scored("microphone", mic(0.4, 0.2), score);
    for now in 0..4 {
        let pass = [hand.clone(), first.clone(), weak.clone(), fourth(0.48)];
        let ev = second(&mut s, f64::from(now), &pass);
        assert_eq!(created(&ev).len(), if now == 0 { 3 } else { 0 });
    }
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, mic(0.5, 0.5));
    assert_eq!(s.get(SubjectId(3)).unwrap().bbox, mic(0.3, 0.2));
    let ev = second(&mut s, 4.0, &[first.clone(), weak.clone(), fourth(0.56)]);
    // The stand it beat is the one to go.
    assert_eq!(retired(&ev), vec![SubjectId(3)], "{ev:?}");
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    // And the speaker's microphone, found again, is the subject it was.
    let ev = second(&mut s, 5.0, &[hand, first, weak, fourth(0.48)]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, mic(0.5, 0.5));
}

/// Three slots, all "a person": a singer at the back of a deep stage
/// (too small to track, the best-scoring, subject 1) and two audience
/// heads. A performer walks on at the front, a whole lit body ten times
/// the singer's size, and the second pass that finds them misses the
/// singer.
#[test]
fn a_candidate_of_another_size_does_not_take_the_slot_of_a_subject_missed_once() {
    let mut s = low_floor(3);
    let far = Rect::from_center(Point { x: 0.5, y: 0.3 }, 0.009, 0.06);
    let singer = body("person", far, 0.45);
    let heads = [
        body("person", Rect::new(0.10, 0.80, 0.05, 0.10), 0.30),
        body("person", Rect::new(0.30, 0.80, 0.05, 0.10), 0.22),
    ];
    let mut all = vec![singer];
    all.extend(heads.iter().cloned());
    for now in 0..4 {
        second(&mut s, f64::from(now), &all);
    }
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, far);
    // One look at the performer takes no slot.
    let entrant = body("person", person(0.8, 0.5), 0.40);
    all.push(entrant.clone());
    let ev = second(&mut s, 4.0, &all);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    // The second, which misses the singer, takes the weakest head's: the
    // performer is nobody's thing that small.
    let mut pass = heads.to_vec();
    pass.push(entrant);
    let ev = second(&mut s, 5.0, &pass);
    assert_eq!(retired(&ev), vec![SubjectId(3)], "{ev:?}");
    let ev = second(&mut s, 6.0, &all);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, far);
}

/// Guitars on stands, found on every pass and held by their trackers,
/// hold more slots than the microphones. A hand-held microphone that two
/// passes saw then gets away: from the third pass on it is found across
/// the stage, out of reach. With `stand`, a weaker microphone on a stand
/// has a slot too, which the hand-held one beats by the margin. Returns
/// the store after ten more passes, the hand-held microphone's first
/// subject, the guitars' subjects, and the passes that retired or
/// created anyone with whom.
#[allow(clippy::type_complexity)]
fn the_microphone_gets_away(
    stand: bool,
) -> (
    crate::SubjectStore,
    SubjectId,
    Vec<SubjectId>,
    Vec<(i32, Vec<SubjectId>, Vec<SubjectId>)>,
) {
    let mut things = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.75),
        scored("guitar", person(0.5, 0.3), 0.70),
    ];
    if stand {
        things.push(scored("guitar", person(0.7, 0.3), 0.53));
        things.push(scored("microphone", mic(0.95, 0.8), 0.56));
    }
    let mut s = capped(things.len() + 1);
    let with_hand = |x: f64| {
        let mut pass = things.clone();
        pass.push(scored("microphone", mic(x, 0.8), 0.66));
        pass
    };
    for now in 0..2 {
        second(&mut s, f64::from(now), &with_hand(0.2));
    }
    let hand = s.subjects().find(|x| x.bbox == mic(0.2, 0.8)).unwrap().id;
    let guitars: Vec<SubjectId> = s
        .subjects()
        .filter(|x| x.bbox.w > TRACKABLE)
        .map(|x| x.id)
        .collect();
    let mut log = Vec::new();
    for now in 2..12 {
        let ev = second(&mut s, f64::from(now), &with_hand(0.6));
        if !retired(&ev).is_empty() || !created(&ev).is_empty() {
            log.push((now, retired(&ev), created(&ev)));
        }
    }
    (s, hand, guitars, log)
}

/// Its own old box, on nothing now, goes before a subject of the prompt
/// that holds the most: taken by fair share, a guitar that never moved
/// lost its subject each time the microphone got away.
#[test]
fn a_microphone_that_got_away_takes_its_own_slot_not_a_guitars() {
    // It beats the stand: a claim on the second pass that finds it
    // there.
    let (s, hand, guitars, log) = the_microphone_gets_away(true);
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!((log[0].0, &log[0].1), (3, &vec![hand]), "{log:?}");
    assert!(guitars.iter().all(|&id| s.get(id).is_some()), "{log:?}");
    assert!(s.subjects().any(|x| x.bbox == mic(0.6, 0.8)));
    // The only microphone: its claim is its prompt's fair share, which
    // takes three looks, and still costs no guitar anything.
    let (s, hand, guitars, log) = the_microphone_gets_away(false);
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!((log[0].0, &log[0].1), (4, &vec![hand]), "{log:?}");
    assert!(guitars.iter().all(|&id| s.get(id).is_some()), "{log:?}");
    assert!(s.subjects().any(|x| x.bbox == mic(0.6, 0.8)));
}

/// Eight slots: four guitars, three microphones and a singer. A second
/// person stands by until three looks have found them. Their share
/// comes out of the prompt that holds the most, although the weakest
/// microphone scores lower than any guitar.
#[test]
fn a_fair_share_comes_out_of_the_prompt_that_holds_the_most() {
    let mut s = capped(8);
    let weakest = person(0.7, 0.3);
    let mut stage = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.75),
        scored("guitar", person(0.5, 0.3), 0.70),
        scored("guitar", weakest, 0.53),
        scored("microphone", person(0.1, 0.8), 0.50),
        scored("microphone", person(0.3, 0.8), 0.45),
        scored("microphone", person(0.5, 0.8), 0.40),
        body("person", person(0.9, 0.8), 0.90),
    ];
    second(&mut s, 0.0, &stage);
    assert_eq!(s.len(), 8);
    stage.push(body("person", person(0.7, 0.8), 0.40));
    for now in [1.0, 2.0] {
        let ev = second(&mut s, now, &stage);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = second(&mut s, 3.0, &stage);
    assert_eq!(retired_for(&ev, RetireReason::Displaced).len(), 1);
    assert!(s.subjects().all(|x| x.bbox != weakest), "{ev:?}");
    let held = |query: &str| s.subjects().filter(|x| x.query == q(query)).count();
    assert_eq!(
        (held("guitar"), held("microphone"), held("person")),
        (3, 3, 2)
    );
}

/// Between two subjects that are alike in everything, the one admitted
/// later gives way: the other has had its number, and its shots, longer.
#[test]
fn of_two_subjects_alike_the_newer_gives_way() {
    let mut s = capped(2);
    let mut pass = vec![
        scored("person", person(0.2, 0.5), 0.5),
        scored("person", person(0.5, 0.5), 0.5),
    ];
    second(&mut s, 0.0, &pass);
    second(&mut s, 1.0, &pass);
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
    pass.push(scored("person", person(0.8, 0.5), 0.6));
    let ev = second(&mut s, 2.0, &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = second(&mut s, 3.0, &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(2)]
    );
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(3)]);
}

/// Four slots: two guitars and two microphones, and the guitars score
/// lower than either microphone, as one prompt's things may. A person
/// stands by until three looks have found them. The two prompts hold as
/// many, and their scores are on different scales: the share comes out
/// of the prompt that was given a subject last, and of its subjects the
/// weaker goes, though it is the oldest subject of all.
#[test]
fn of_two_prompts_that_hold_as_many_the_one_given_a_subject_last_gives_way() {
    let mut s = low_floor(4);
    // One microphone first, then the guitars, then a better microphone.
    let mut stage = vec![scored("microphone", person(0.1, 0.8), 0.70)];
    second(&mut s, 0.0, &stage);
    stage.push(scored("guitar", person(0.1, 0.3), 0.30));
    stage.push(scored("guitar", person(0.3, 0.3), 0.25));
    second(&mut s, 1.0, &stage);
    stage.push(scored("microphone", person(0.3, 0.8), 0.79));
    second(&mut s, 2.0, &stage);
    let held: Vec<_> = s.subjects().map(|x| (x.id.0, x.query.0.clone())).collect();
    let expected = [
        (1, "microphone".to_owned()),
        (2, "guitar".to_owned()),
        (3, "guitar".to_owned()),
        (4, "microphone".to_owned()),
    ];
    assert_eq!(held, expected);
    stage.push(body("person", person(0.7, 0.8), 0.40));
    for now in [3.0, 4.0] {
        let ev = second(&mut s, now, &stage);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    let ev = second(&mut s, 5.0, &stage);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(created(&ev), vec![SubjectId(5)]);
}

/// Four slots, two guitars and two microphones. Two better guitars and a
/// better microphone turn up together. Each slot goes to the prompt that
/// holds the fewest at that moment, the first in name order of several:
/// a guitar that takes a guitar's slot leaves "guitar" holding two as
/// before, so the second guitar has its turn before the microphone.
#[test]
fn whose_turn_it_is_counts_a_retirement_at_once() {
    let mut s = capped(4);
    let mut stage = vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.70),
        scored("microphone", person(0.1, 0.8), 0.62),
        scored("microphone", person(0.3, 0.8), 0.60),
    ];
    for now in [0.0, 1.0] {
        second(&mut s, now, &stage);
    }
    stage.push(scored("guitar", person(0.6, 0.3), 0.90));
    stage.push(scored("guitar", person(0.8, 0.3), 0.86));
    stage.push(scored("microphone", person(0.6, 0.8), 0.70));
    // One look takes no slot.
    let ev = second(&mut s, 2.0, &stage);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = second(&mut s, 3.0, &stage);
    assert_eq!(retired_for(&ev, RetireReason::Displaced).len(), 3);
    let made: Vec<_> = created(&ev)
        .into_iter()
        .map(|id| (id, s.get(id).unwrap().query.clone()))
        .collect();
    let expected = [
        (SubjectId(5), q("guitar")),
        (SubjectId(6), q("guitar")),
        (SubjectId(7), q("microphone")),
    ];
    assert_eq!(made, expected);
}
