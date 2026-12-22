//! Places where a subject that never stayed found was given up. The first
//! time the place is only remembered. The second time it owes: what the
//! detector finds there owes five looks running before it takes
//! anybody's slot, and is offered room or a free slot last. A subject
//! that stayed found gives no place up, and clears one by being found
//! there; a candidate that walks owes nothing; and the memory is of one
//! prompt at one place, for as long as something keeps turning up there.

use ac_core::{Extent, Point, Rect, SubjectId, TrackState};

use super::{body, capped, scored, second, second_unseen};
use crate::associate::given_up::{GivenUp, MAX_GIVEN_UP, PROOF_LOOKS};
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreEvent, SubjectStore};

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// Subjects created and retired by `events`.
fn changes(events: &[StoreEvent]) -> (Vec<SubjectId>, Vec<SubjectId>) {
    (created(events), retired(events))
}

/// Nothing created and nothing retired.
fn nothing() -> (Vec<SubjectId>, Vec<SubjectId>) {
    (vec![], vec![])
}

/// The two microphone stands that every look finds, the better first.
fn stands() -> Vec<Detection> {
    vec![
        scored("microphone", mic(0.5, 0.3), 0.60),
        scored("microphone", mic(0.8, 0.3), 0.55),
    ]
}

/// The third microphone: the best-scoring of the three, and found only
/// now and then.
fn faint() -> Detection {
    scored("microphone", mic(0.2, 0.3), 0.70)
}

/// The stands and the third microphone.
fn all_three() -> Vec<Detection> {
    let mut dets = stands();
    dets.push(faint());
    dets
}

/// The third microphone's place as the store remembers it after a
/// subject was given up there at `at` seconds.
fn place(at: f64, owes: bool) -> GivenUp {
    GivenUp {
        query: q("microphone"),
        bbox: mic(0.2, 0.3),
        extent: Extent::Object,
        at: t(at),
        owes,
        look: 0,
        running: 0,
    }
}

/// Two slots, held by the stands. Looks 2 and 3 find the third
/// microphone too: known, it takes the weaker stand's slot (subject 3).
/// Then no look finds it: its subject is lost at 6 s, its slot is free
/// at 10 s, and the stand that waited has it back (subject 4). Returns
/// the store after the look at 10 s, with the third microphone's place
/// remembered.
fn third_given_up() -> SubjectStore {
    let mut s = capped(2);
    for now in [0.0, 1.0] {
        second(&mut s, now, &stands());
    }
    second(&mut s, 2.0, &all_three());
    let ev = second(&mut s, 3.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(3)], vec![SubjectId(2)]));
    assert!(s.given_up.is_empty(), "a displacement gives no place up");
    for now in 4..10 {
        let ev = second(&mut s, f64::from(now), &stands());
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
    }
    assert_eq!(s.get(SubjectId(3)).unwrap().state, TrackState::Lost);
    assert!(s.given_up.is_empty(), "a lost subject is not given up yet");
    let ev = second(&mut s, 10.0, &stands());
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
    assert_eq!(s.given_up, [place(10.0, false)]);
    s
}

/// [`third_given_up`], and the same once more: looks 11 and 12 find the
/// third microphone, a newcomer again, which takes the weaker stand's
/// slot with the second (subject 5); its subject is lost at 15 s, the
/// slot is free at 19 s, and the stand has it back (subject 6). Returns
/// the store after the look at 19 s: the place owes.
fn third_given_up_twice() -> SubjectStore {
    let mut s = third_given_up();
    let ev = second(&mut s, 11.0, &all_three());
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, 12.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
    for now in 13..19 {
        let ev = second(&mut s, f64::from(now), &stands());
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
        assert!(!s.given_up[0].owes, "{now}");
    }
    let ev = second(&mut s, 19.0, &stands());
    assert_eq!(changes(&ev), (vec![SubjectId(6)], vec![SubjectId(5)]));
    assert_eq!(s.given_up, [place(19.0, true)]);
    s
}

/// The weaker stand's subject once the place owes, and its score.
const WEAKER: (SubjectId, f32) = (SubjectId(6), 0.55);

#[test]
fn a_place_counts_the_looks_running_that_find_something_there() {
    assert_eq!(PROOF_LOOKS, 5);
    let mut g = place(10.0, true);
    // No look has found anything here yet: whichever does is the first.
    assert_eq!((g.running_with(1), g.running_with(7)), (1, 1));
    (g.look, g.running) = (7, 3);
    // A further result of the same look, the look after it, and a look
    // after one that found nothing.
    assert_eq!(g.running_with(7), 3);
    assert_eq!(g.running_with(8), 4);
    assert_eq!((g.running_with(9), g.running_with(40)), (1, 1));
    g.running = u32::MAX;
    assert_eq!(g.running_with(8), u32::MAX);
}

#[test]
fn a_place_is_one_prompt_and_extent_where_the_subject_was() {
    let place = place(10.0, false);
    let holds = |query: &str, bbox: Rect, extent| place.holds(&q(query), &bbox, extent, 0.3);
    assert!(holds("microphone", mic(0.2, 0.3), Extent::Object));
    // A few pixels aside is the same place for a box this narrow.
    assert!(holds("microphone", mic(0.205, 0.3), Extent::Object));
    // Another prompt, another kind of box, another place.
    assert!(!holds("guitar", mic(0.2, 0.3), Extent::Object));
    assert!(!holds("microphone", mic(0.2, 0.3), Extent::Person));
    assert!(!holds("microphone", mic(0.25, 0.3), Extent::Object));
    assert!(!holds("microphone", mic(0.2, 0.5), Extent::Object));
}

/// The reviewer's scenario for the largest finding of the third review:
/// two slots, three microphones, the best-scoring found by two looks
/// running of every ten. Each time round it took the weaker stand's
/// slot, lost it seven seconds later, and the stand took it back: two
/// subjects made and two retired every ten seconds. Now it has two
/// rounds, and no third.
#[test]
fn a_thing_found_now_and_then_costs_a_stage_its_subjects_twice() {
    let mut s = capped(2);
    let (mut made, mut gone) = (Vec::new(), Vec::new());
    for pass in 0..90 {
        let mut dets = stands();
        if pass >= 10 && pass % 10 < 2 {
            dets.push(faint());
        }
        let ev = second(&mut s, f64::from(pass), &dets);
        made.extend(created(&ev).into_iter().map(|id| (pass, id)));
        gone.extend(retired(&ev).into_iter().map(|id| (pass, id)));
    }
    let id = SubjectId;
    assert_eq!(
        made,
        [
            (0, id(1)),
            (0, id(2)),
            (11, id(3)),
            (18, id(4)),
            (21, id(5)),
            (28, id(6))
        ]
    );
    assert_eq!(gone, [(11, id(2)), (18, id(3)), (21, id(4)), (28, id(5))]);
    assert_eq!(ids(&s), [id(1), id(6)]);
    assert!(s.given_up[0].owes);
}

/// The same across prompts. Six slots: four guitars and two microphone
/// stands that every look finds, and a third microphone, the
/// best-scoring, found by two looks running of every twelve. It took
/// the weaker stand's slot, the stand took the fourth guitar's by share,
/// and the guitar had the third microphone's slot back when that was
/// free: three subjects made and three retired every twelve seconds.
#[test]
fn nor_does_its_trade_reach_another_prompt_a_third_time() {
    let mut s = capped(6);
    let mut steady: Vec<Detection> = [0.79, 0.75, 0.70, 0.66]
        .iter()
        .enumerate()
        .map(|(i, &score)| scored("guitar", person(0.1 + 0.2 * i as f64, 0.3), score))
        .collect();
    steady.push(scored("microphone", mic(0.3, 0.8), 0.60));
    steady.push(scored("microphone", mic(0.6, 0.8), 0.50));
    let best = scored("microphone", mic(0.8, 0.8), 0.70);
    let mut log = Vec::new();
    for pass in 0..96 {
        let mut dets = steady.clone();
        if pass >= 12 && pass % 12 < 2 {
            dets.push(best.clone());
        }
        let ev = second(&mut s, f64::from(pass), &dets);
        if pass >= 12 && changes(&ev) != nothing() {
            log.push((pass, changes(&ev)));
        }
    }
    // Subjects 4 and 6 are the weaker stand and the fourth guitar; 7 is
    // the third microphone's. The second round is the first again, with
    // the numbers the first left behind.
    let id = SubjectId;
    assert_eq!(
        log,
        [
            (13, (vec![id(7)], vec![id(4)])),
            (14, (vec![id(8)], vec![id(6)])),
            (20, (vec![id(9)], vec![id(7)])),
            (25, (vec![id(10)], vec![id(8)])),
            (26, (vec![id(11)], vec![id(9)])),
            (32, (vec![id(12)], vec![id(10)])),
        ]
    );
}

/// A share is no way round it. Four slots, four guitars, and a faint
/// box of another prompt that three looks running of every twelve find:
/// steady by its third look, it took the fourth guitar's slot by share
/// each time round, and gave it back seven seconds later.
#[test]
fn what_owes_takes_no_share() {
    let mut s = capped(4);
    let guitars: Vec<Detection> = [0.79, 0.75, 0.70, 0.53]
        .iter()
        .enumerate()
        .map(|(i, &score)| scored("guitar", person(0.1 + 0.2 * i as f64, 0.3), score))
        .collect();
    let faint = scored("microphone", mic(0.5, 0.8), 0.6);
    let mut log = Vec::new();
    for pass in 0..84 {
        let mut dets = guitars.clone();
        if pass >= 12 && pass % 12 < 3 {
            dets.push(faint.clone());
        }
        let ev = second(&mut s, f64::from(pass), &dets);
        if pass >= 12 && changes(&ev) != nothing() {
            log.push((pass, changes(&ev)));
        }
    }
    let id = SubjectId;
    assert_eq!(
        log,
        [
            (14, (vec![id(5)], vec![id(4)])),
            (21, (vec![id(6)], vec![id(5)])),
            (26, (vec![id(7)], vec![id(6)])),
            (33, (vec![id(8)], vec![id(7)])),
        ]
    );
}

/// The first time a subject is given up at a place, the place is only
/// remembered: what turns up there is a newcomer like any other.
#[test]
fn the_first_time_a_place_is_only_remembered() {
    let mut s = third_given_up();
    let ev = second(&mut s, 11.0, &all_three());
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    // A candidate found standing there is news, and a look.
    assert_eq!(
        s.given_up,
        [GivenUp {
            look: s.look,
            running: 1,
            ..place(11.0, false)
        }]
    );
    let ev = second(&mut s, 12.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
    assert!(s.record(SubjectId(5)).unwrap().confirmed);
    // And so is the subject it got.
    assert_eq!(
        s.given_up,
        [GivenUp {
            look: s.look,
            running: 2,
            ..place(12.0, false)
        }]
    );
}

#[test]
fn the_fifth_look_running_takes_a_slot_and_none_before_it() {
    let mut s = third_given_up_twice();
    for now in 20..24 {
        let ev = second(&mut s, f64::from(now), &all_three());
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
        // The place has news, and is remembered from now.
        let g = &s.given_up[0];
        assert_eq!((g.at, g.running), (t(f64::from(now)), now - 19));
    }
    let ev = second(&mut s, 24.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
    let rec = s.record(SubjectId(7)).unwrap();
    assert_eq!(rec.subject.bbox, mic(0.2, 0.3));
    assert!(rec.confirmed);
    // The looks paid for the slot. The place still owes.
    assert_eq!(
        s.given_up,
        [GivenUp {
            look: s.look,
            running: 5,
            ..place(24.0, true)
        }]
    );
}

#[test]
fn a_look_that_misses_it_starts_the_five_again() {
    let mut s = third_given_up_twice();
    for now in 20..30 {
        let dets = if now == 24 { stands() } else { all_three() };
        let ev = second(&mut s, f64::from(now), &dets);
        let fifth_running = now == 29;
        assert_eq!(created(&ev).is_empty(), !fifth_running, "{now}: {ev:?}");
    }
}

/// The place is forgotten by a subject that stays found there: the thing
/// has shown, as a subject, what its two before did not.
#[test]
fn a_subject_that_stays_found_there_clears_the_place() {
    let mut s = third_given_up_twice();
    for now in 20..25 {
        second(&mut s, f64::from(now), &all_three());
    }
    let third = SubjectId(7);
    assert_eq!(s.record(third).unwrap().found_running, 1);
    // Four more looks find the subject: the fifth of them clears it.
    for now in 25..28 {
        second(&mut s, f64::from(now), &all_three());
        assert_eq!(s.given_up.len(), 1, "{now}");
        assert!(!s.record(third).unwrap().stayed_found());
    }
    second(&mut s, 28.0, &all_three());
    assert!(s.record(third).unwrap().stayed_found());
    assert!(s.given_up.is_empty());
}

/// One that gives its five looks, takes a slot and lets that subject
/// down too owes again from the next look that finds it.
#[test]
fn letting_a_third_subject_down_owes_again_at_once() {
    let mut s = third_given_up_twice();
    for now in 20..25 {
        second(&mut s, f64::from(now), &all_three());
    }
    // Lost at 27 s, its slot free at 31 s, and the stand has it back.
    for now in 25..31 {
        let ev = second(&mut s, f64::from(now), &stands());
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
    }
    let ev = second(&mut s, 31.0, &stands());
    assert_eq!(changes(&ev), (vec![SubjectId(8)], vec![SubjectId(7)]));
    assert_eq!(s.given_up, [place(31.0, true)]);
    for now in 32..36 {
        let ev = second(&mut s, f64::from(now), &all_three());
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
    }
    let ev = second(&mut s, 36.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(9)], vec![SubjectId(8)]));
}

/// A slot that comes free goes to what owes nothing, not back to the
/// thing that let two subjects down, whatever the two score.
#[test]
fn a_free_slot_goes_first_to_what_owes_nothing() {
    let mut s = third_given_up_twice();
    // The weaker stand is carried off: its subject is lost, and its
    // slot is free seven seconds after its last look.
    let first = &stands()[..1];
    for now in 20..26 {
        let ev = second(&mut s, f64::from(now), first);
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
    }
    // The look that finds the slot free finds the third microphone
    // again, and a fourth one, weaker, for the first time.
    let fourth = scored("microphone", mic(0.35, 0.6), 0.40);
    let dets = [first[0].clone(), faint(), fourth.clone()];
    let ev = second(&mut s, 26.0, &dets);
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
    assert_eq!(s.get(SubjectId(7)).unwrap().bbox, fourth.bbox);
}

/// With nothing else waiting it has the free slot, and although two
/// looks have found it by then, as a subject that one look saw: lost by
/// the first look that misses it. The subject is found standing at the
/// place, which is news of it and a look.
#[test]
fn what_owes_has_a_free_slot_that_nobody_else_wants() {
    let mut s = third_given_up_twice();
    let first = &stands()[..1];
    for now in 20..25 {
        second(&mut s, f64::from(now), first);
    }
    let with_third = [first[0].clone(), faint()];
    let ev = second(&mut s, 25.0, &with_third);
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, 26.0, &with_third);
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
    let rec = s.record(SubjectId(7)).unwrap();
    assert_eq!(rec.subject.bbox, mic(0.2, 0.3));
    assert!(!rec.confirmed);
    let ev = second(&mut s, 27.0, &with_third);
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let g = &s.given_up[0];
    assert_eq!((g.at, g.running, g.owes), (t(27.0), 3, true));
    let mut s = {
        let mut s = third_given_up_twice();
        for now in 20..25 {
            second(&mut s, f64::from(now), first);
        }
        second(&mut s, 25.0, &with_third);
        second(&mut s, 26.0, &with_third);
        s
    };
    let ev = second(&mut s, 27.0, first);
    assert!(
        ev.contains(&StoreEvent::Lost { id: SubjectId(7) }),
        "{ev:?}"
    );
}

/// A place is remembered once for each prompt its subject answered. A
/// subject given up there again makes it owe, and is where it is from
/// then on; one that stayed found gives nothing up.
#[test]
fn giving_up_twice_makes_one_place_that_owes() {
    let mut s = capped(4);
    let singer = person(0.7, 0.5);
    let dets = [
        scored("microphone", mic(0.2, 0.3), 0.70),
        scored("microphone", mic(0.5, 0.3), 0.60),
        body("person", singer, 0.60),
        body("singer", singer, 0.90),
    ];
    second(&mut s, 0.0, &dets);
    second(&mut s, 1.0, &dets);
    let (first, person, second_mic) = (SubjectId(1), SubjectId(2), SubjectId(3));
    assert_eq!(ids(&s), [first, person, second_mic]);
    s.give_up(first, t(2.0));
    s.give_up(second_mic, t(3.0));
    s.give_up(person, t(4.0));
    // A subject that is not there gives nothing up.
    s.give_up(SubjectId(9), t(5.0));
    let places = |s: &SubjectStore| -> Vec<_> {
        s.given_up
            .iter()
            .map(|g| (g.query.clone(), g.bbox, g.extent, g.at, g.owes))
            .collect()
    };
    let (object, body) = (Extent::Object, Extent::Person);
    assert_eq!(
        places(&s),
        [
            (q("microphone"), mic(0.2, 0.3), object, t(2.0), false),
            (q("microphone"), mic(0.5, 0.3), object, t(3.0), false),
            (q("person"), singer, body, t(4.0), false),
            (q("singer"), singer, body, t(4.0), false),
        ]
    );
    // The first microphone has been found a few pixels aside meanwhile,
    // and is given up again: one place, which owes, where it is now.
    let aside = mic(0.205, 0.3);
    s.subjects.get_mut(&first).unwrap().subject.bbox = aside;
    (s.given_up[0].look, s.given_up[0].running) = (2, 2);
    s.give_up(first, t(6.0));
    assert_eq!(
        places(&s),
        [
            (q("microphone"), mic(0.5, 0.3), object, t(3.0), false),
            (q("person"), singer, body, t(4.0), false),
            (q("singer"), singer, body, t(4.0), false),
            (q("microphone"), aside, object, t(6.0), true),
        ]
    );
    let again = s.given_up.last().unwrap();
    assert_eq!((again.look, again.running), (0, 0));
    // Once it owes, it owes.
    s.give_up(first, t(7.0));
    assert_eq!(s.given_up.last().unwrap().at, t(7.0));
    assert!(s.given_up.last().unwrap().owes);
    assert_eq!(s.given_up.len(), 4);
    // A subject that stayed found gives nothing up, and one that only
    // one look saw neither.
    let before = s.given_up.clone();
    s.subjects.get_mut(&person).unwrap().found_running = PROOF_LOOKS;
    s.give_up(person, t(8.0));
    let rec = s.subjects.get_mut(&second_mic).unwrap();
    rec.confirmed = false;
    s.give_up(second_mic, t(9.0));
    assert_eq!(s.given_up, before);
    // One look short of having stayed found, it does.
    s.subjects.get_mut(&person).unwrap().found_running = PROOF_LOOKS - 1;
    s.give_up(person, t(10.0));
    assert_eq!(
        places(&s)[2..],
        [
            (q("person"), singer, body, t(10.0), true),
            (q("singer"), singer, body, t(10.0), true),
        ]
    );
}

/// One look that missed a subject seen once says little: a thing that
/// three looks in four find would be on its way to owing after a single
/// miss. Two slots; the first look finds the best-scoring microphone
/// and the better stand, the second misses the microphone, and the
/// other stand, which waited, has its slot.
#[test]
fn a_subject_that_one_look_saw_gives_no_place_up() {
    let mut s = capped(2);
    let ev = second(&mut s, 0.0, &all_three());
    assert_eq!(created(&ev), [SubjectId(1), SubjectId(2)]);
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, mic(0.2, 0.3));
    let ev = second(&mut s, 1.0, &stands());
    assert_eq!(changes(&ev), (vec![SubjectId(3)], vec![SubjectId(1)]));
    assert!(s.given_up.is_empty());
}

/// The looks that find a subject are counted from the one that admitted
/// it, whichever of its prompts finds it; a look that misses it starts
/// them again until it has stayed found, and a result about an older
/// frame is no look.
#[test]
fn the_looks_that_find_a_subject_are_counted_from_its_admission() {
    let mut s = capped(4);
    let singer = person(0.7, 0.5);
    let both = [body("person", singer, 0.60), body("singer", singer, 0.90)];
    let running = |s: &SubjectStore| s.record(SubjectId(1)).unwrap().found_running;
    // The thing was found before it had a subject: that does not count.
    second(&mut s, 0.0, &both);
    assert_eq!(running(&s), 1);
    // Its alias alone finds it, then its own prompt alone.
    second(&mut s, 1.0, &both[1..]);
    second(&mut s, 2.0, &both[..1]);
    assert_eq!(running(&s), 3);
    // A late result finds it: no look. And one more look.
    s.ingest_detections(t(1.5), &both);
    assert_eq!(running(&s), 3);
    second(&mut s, 3.0, &both);
    assert_eq!(running(&s), 4);
    // Both results of one look find it: one look.
    s.ingest_detections(t(3.0), &both);
    assert_eq!(running(&s), 4);
    assert!(!s.record(SubjectId(1)).unwrap().stayed_found());
    // A look misses it, though its tracker holds it: the count starts
    // again.
    second(&mut s, 4.0, &[]);
    assert_eq!(s.get(SubjectId(1)).unwrap().state, TrackState::Tracking);
    for now in 5..10 {
        assert!(!s.record(SubjectId(1)).unwrap().stayed_found(), "{now}");
        second(&mut s, f64::from(now), &both);
        assert_eq!(running(&s), now - 4);
    }
    // It has stayed found, and a look that misses it changes nothing.
    second(&mut s, 10.0, &[]);
    second(&mut s, 11.0, &both);
    assert!(s.record(SubjectId(1)).unwrap().stayed_found());
    assert_eq!(running(&s), PROOF_LOOKS);
}

/// A result about an older frame may admit a subject where there is
/// room, and is no look that found it: its five begin with the next look.
#[test]
fn a_subject_that_a_late_result_admits_has_no_look_yet() {
    let mut s = capped(4);
    let (stay, edge) = people();
    second(&mut s, 0.0, &stay);
    second(&mut s, 1.0, &stay);
    let ev = s.ingest_detections(t(0.5), std::slice::from_ref(&edge));
    assert_eq!(created(&ev), [SubjectId(3)]);
    let late = s.record(SubjectId(3)).unwrap();
    assert_eq!((late.found_look, late.found_running), (0, 0));
    let mut all = stay.to_vec();
    all.push(edge);
    for look in 1..=PROOF_LOOKS {
        assert!(!s.record(SubjectId(3)).unwrap().stayed_found(), "{look}");
        second(&mut s, 1.0 + f64::from(look), &all);
        assert_eq!(s.record(SubjectId(3)).unwrap().found_running, look);
    }
    assert!(s.record(SubjectId(3)).unwrap().stayed_found());
}

#[test]
fn a_place_without_news_is_forgotten_after_the_retirement_time() {
    let mut s = third_given_up_twice();
    for now in 20..50 {
        second(&mut s, f64::from(now), &stands());
        // Given up at 19 s, and remembered for 30.
        assert_eq!(s.given_up, [place(19.0, true)], "{now}");
    }
    second(&mut s, 50.0, &stands());
    assert!(s.given_up.is_empty());
    // What turns up there now is new: known with its second look.
    let ev = second(&mut s, 51.0, &all_three());
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, 52.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
}

#[test]
fn what_keeps_turning_up_keeps_the_place_remembered() {
    let mut s = third_given_up_twice();
    for now in 20..70 {
        // One look in twenty finds it, and two running at the end.
        let found = now == 40 || now == 60 || now >= 68;
        let dets = if found { all_three() } else { stands() };
        let ev = second(&mut s, f64::from(now), &dets);
        assert_eq!(changes(&ev), nothing(), "{now}: {ev:?}");
    }
    let g = &s.given_up[0];
    assert_eq!((g.at, g.running, g.owes), (t(69.0), 2, true));
}

/// The bar is the place's, for the prompt that had the subjects there.
#[test]
fn another_place_or_prompt_owes_nothing() {
    // The third microphone turns up a hand's breadth from where it was
    // given up: new there, and known with its second look.
    let mut s = third_given_up_twice();
    let moved = scored("microphone", mic(0.26, 0.3), 0.70);
    let mut dets = stands();
    dets.push(moved);
    assert_eq!(changes(&second(&mut s, 20.0, &dets)), nothing());
    let ev = second(&mut s, 21.0, &dets);
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
    // The place is still remembered, without news.
    assert_eq!(s.given_up, [place(19.0, true)]);

    // Another prompt finds something where the microphone was given up,
    // and takes its share with its third look, as anywhere.
    let mut s = third_given_up_twice();
    let mut dets = stands();
    dets.push(scored("cable", mic(0.2, 0.3), 0.5));
    let mut log = Vec::new();
    for now in 20..23 {
        log.push(changes(&second(&mut s, f64::from(now), &dets)));
    }
    assert_eq!(
        log,
        [nothing(), nothing(), (vec![SubjectId(7)], vec![WEAKER.0])]
    );
    assert_eq!(s.given_up, [place(19.0, true)]);
}

/// Three people, the best-scoring at the edge of the picture, and two
/// slots. Returns the detections of the two who stay (the one with a
/// slot first) and of the one at the edge.
fn people() -> ([Detection; 2], Detection) {
    let stay = [
        body("person", person(0.30, 0.5), 0.60),
        body("person", person(0.60, 0.5), 0.50),
    ];
    (stay, body("person", person(0.90, 0.5), 0.65))
}

/// Where the tracker last had the person at the edge: a few hundredths
/// further out than the detector last found them.
fn wings() -> Rect {
    person(0.90 + 0.005 * 8.0, 0.5)
}

/// Two slots, held by the person at the edge (subject 1) and the better
/// of the two who stay (subject 2). The one at the edge walks off: after
/// the look at 2 s their tracker follows them to [`wings`], and from 3 s
/// on nothing finds them. Their subject is lost, and when its slot is
/// free the third person, who waited, has it (subject 3). Three looks
/// had found the one who left, so the place is remembered. Returns the
/// store, and the time of the next look. `also` is found with the
/// person at the edge, in the very same box.
fn left_by_the_wings(also: Option<&str>) -> (SubjectStore, f64) {
    let (stay, edge) = people();
    let mut s = capped(2);
    let mut dets = stay.to_vec();
    dets.push(edge.clone());
    dets.extend(also.map(|query| body(query, edge.bbox, 0.9)));
    for now in [0.0, 1.0] {
        second(&mut s, now, &dets);
    }
    assert_eq!(ids(&s), [SubjectId(1), SubjectId(2)]);
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, edge.bbox);
    s.ingest_detections(t(2.0), &dets);
    for frame in 1..10 {
        let at = t(2.0 + 0.1 * f64::from(frame));
        let x = 0.90 + 0.005 * f64::from(frame.min(8));
        let seen = [
            track(SubjectId(1), person(x, 0.5)),
            track(SubjectId(2), stay[0].bbox),
        ];
        s.ingest_tracks(at, &seen);
        s.tick(at);
    }
    let mut now = 3.0;
    while s.given_up.is_empty() {
        assert!(now < 12.0, "never given up");
        second_unseen(&mut s, now, &stay, &[SubjectId(1)]);
        now += 1.0;
    }
    assert_eq!(ids(&s), [SubjectId(2), SubjectId(3)]);
    // The place is where the subject last was, not where the detector
    // last found it.
    assert!(
        s.given_up.iter().all(|g| g.bbox == wings() && !g.owes),
        "{:?}",
        s.given_up
    );
    (s, now)
}

/// [`left_by_the_wings`], and the same once more: someone comes on there
/// and stops (a newcomer, with a slot at their second look: subject 4,
/// for the weaker of the two who stay), is found by one look more, and
/// leaves unseen. When the slot is free the one who waited has it back
/// (subject 5), and the place owes. Returns the store, and the time of
/// the next look.
fn left_by_the_wings_twice(also: Option<&str>) -> (SubjectStore, f64) {
    let (mut s, mut now) = left_by_the_wings(also);
    let (stay, _) = people();
    let mut dets = stay.to_vec();
    dets.push(body("person", wings(), 0.80));
    dets.extend(also.map(|query| body(query, wings(), 0.9)));
    let ev = second(&mut s, now, &dets);
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, now + 1.0, &dets);
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
    let ev = second(&mut s, now + 2.0, &dets);
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let queries = 1 + usize::from(also.is_some());
    assert_eq!(s.record(SubjectId(4)).unwrap().queries().count(), queries);
    now += 3.0;
    while !s.given_up.iter().all(|g| g.owes) {
        assert!(now < 30.0, "never given up again");
        second_unseen(&mut s, now, &stay, &[SubjectId(4)]);
        now += 1.0;
    }
    assert_eq!(ids(&s), [SubjectId(2), SubjectId(5)]);
    assert_eq!(s.given_up.len(), queries);
    assert!(s.given_up.iter().all(|g| g.bbox == wings()));
    (s, now)
}

/// Looks at `dets`, one a second from `now`, until the subject `id` has
/// stayed found. Returns the time of the next look.
fn until_stayed_found(s: &mut SubjectStore, now: f64, dets: &[Detection], id: SubjectId) -> f64 {
    for look in 0..2 * PROOF_LOOKS {
        let now = now + f64::from(look);
        if s.record(id).unwrap().stayed_found() {
            return now;
        }
        second(s, now, dets);
    }
    panic!("{id:?} never stayed found");
}

/// The stage of the wings with someone at `x`, scoring 0.80.
fn with_someone_at(x: f64) -> Vec<Detection> {
    let (stay, _) = people();
    let mut dets = stay.to_vec();
    dets.push(body("person", person(x, 0.5), 0.80));
    dets
}

/// People leave by the wings, and the next to come on is first found at
/// that very place. After one who left, whoever stops there waits no
/// longer than anywhere: a slot with the second look.
#[test]
fn someone_who_stops_where_another_left_has_a_slot_with_the_second_look() {
    let (mut s, now) = left_by_the_wings(None);
    let ev = second(&mut s, now, &with_someone_at(0.93));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, now + 1.0, &with_someone_at(0.93));
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
}

/// Even where the place owes, someone who walks on from there waits no
/// longer: new with the first look, and with the second a walker a step
/// further on, who is known.
#[test]
fn someone_who_walks_on_from_a_place_that_owes_waits_no_longer() {
    let (mut s, now) = left_by_the_wings_twice(None);
    let ev = second(&mut s, now, &with_someone_at(0.93));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, now + 1.0, &with_someone_at(0.80));
    assert_eq!(changes(&ev), (vec![SubjectId(6)], vec![SubjectId(5)]));
    assert!(s.record(SubjectId(6)).unwrap().confirmed);
}

/// Nor does it matter where the walk ends. Someone first found a step
/// before a place that owes, and then in it, is a walker there: known
/// with that second look, and not what was given up at the place.
#[test]
fn someone_who_walks_into_a_place_that_owes_owes_nothing() {
    let (mut s, now) = left_by_the_wings_twice(None);
    let ev = second(&mut s, now, &with_someone_at(0.80));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    assert!(person(0.92, 0.5).iou(&wings()) >= 0.3);
    let ev = second(&mut s, now + 1.0, &with_someone_at(0.92));
    assert_eq!(changes(&ev), (vec![SubjectId(6)], vec![SubjectId(5)]));
    assert!(s.record(SubjectId(6)).unwrap().confirmed);
}

/// The price of the rule: someone who stops at a place that owes is
/// taken for what was given up there twice, and has a slot with the
/// fifth look instead of the second.
#[test]
fn someone_who_stops_at_a_place_that_owes_waits_for_the_fifth_look() {
    let (mut s, now) = left_by_the_wings_twice(None);
    for look in 0..5 {
        let ev = second(&mut s, now + f64::from(look), &with_someone_at(0.93));
        let fifth = look == 4;
        assert_eq!(created(&ev).is_empty(), !fifth, "{look}: {ev:?}");
    }
}

/// The looks are the place's. When five running have found something
/// there, whatever else is found there owes nothing either, and is known
/// with its second look like anything else.
#[test]
fn the_looks_of_one_thing_pay_for_all_at_the_place() {
    let (mut s, now) = left_by_the_wings_twice(None);
    let (stay, _) = people();
    // Two boxes that each overlap the place, and hardly each other.
    let first = person(0.89, 0.5);
    let other = Rect::from_center(Point { x: 0.96, y: 0.5 }, 0.06, 0.3);
    assert!(first.iou(&wings()) >= 0.3 && other.iou(&wings()) >= 0.3);
    assert!(first.iou(&other) < 0.1);
    let mut dets = stay.to_vec();
    dets.push(body("person", first, 0.80));
    for look in 0..3 {
        let ev = second(&mut s, now + f64::from(look), &dets);
        assert_eq!(changes(&ev), nothing(), "{look}: {ev:?}");
    }
    // The fourth look finds the second person there too, who owes with
    // the first.
    dets.push(body("person", other, 0.70));
    let ev = second(&mut s, now + 3.0, &dets);
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    // The fifth pays: the first has a slot, and the second, known since
    // the look before, the other.
    let ev = second(&mut s, now + 4.0, &dets);
    assert_eq!(
        changes(&ev),
        (
            vec![SubjectId(6), SubjectId(7)],
            vec![SubjectId(5), SubjectId(2)]
        )
    );
    assert_eq!(s.get(SubjectId(6)).unwrap().bbox, first);
    assert_eq!(s.get(SubjectId(7)).unwrap().bbox, other);
}

/// Two places that owe may lie side by side, and a box between them is
/// at both. It owes until each of them has had its five looks: here the
/// one by the wings has had them, from someone too weak for a slot who
/// stands at its far side, and the other has not.
#[test]
fn what_is_found_at_two_places_owes_until_both_are_paid() {
    let (mut s, now) = left_by_the_wings_twice(None);
    let (stay, _) = people();
    // A second place that owes, six hundredths further in.
    let mut inner = s.given_up[0].clone();
    inner.bbox = person(0.88, 0.5);
    assert!(inner.bbox.iou(&wings()) < 0.3);
    s.given_up.push(inner.clone());
    // Someone at the far side of the place by the wings only.
    let far = Rect::from_center(Point { x: 0.96, y: 0.5 }, 0.06, 0.3);
    assert!(far.iou(&wings()) >= 0.3 && far.iou(&inner.bbox) == 0.0);
    let mut dets = stay.to_vec();
    dets.push(body("person", far, 0.40));
    for look in 0..PROOF_LOOKS {
        let ev = second(&mut s, now + f64::from(look), &dets);
        assert_eq!(changes(&ev), nothing(), "{look}: {ev:?}");
    }
    let running: Vec<_> = s.given_up.iter().map(|g| g.running).collect();
    assert_eq!(running, [PROOF_LOOKS, 0]);
    // And someone between the two, at both.
    let between = person(0.91, 0.5);
    assert!(between.iou(&wings()) >= 0.3 && between.iou(&inner.bbox) >= 0.3);
    assert!(between.iou(&far) < 0.3);
    dets.push(body("person", between, 0.80));
    let now = now + f64::from(PROOF_LOOKS);
    for look in 1..=PROOF_LOOKS {
        let ev = second(&mut s, now + f64::from(look), &dets);
        let fifth = look == PROOF_LOOKS;
        assert_eq!(created(&ev).is_empty(), !fifth, "{look}: {ev:?}");
    }
    assert_eq!(s.get(SubjectId(6)).unwrap().bbox, between);
}

/// A candidate that walks is not what a place owes for: walking through,
/// it neither counts for a look nor keeps the memory alive.
#[test]
fn a_walker_through_a_place_that_owes_leaves_its_memory_alone() {
    let (mut s, now) = left_by_the_wings_twice(None);
    let given_up = s.given_up.clone();
    // Too weak for anybody's slot: first found a step and a half before
    // the place, then in it, then a step past it.
    let step = |x: f64| {
        let (stay, _) = people();
        let mut dets = stay.to_vec();
        dets.push(body("person", person(x, 0.5), 0.40));
        dets
    };
    assert!(person(0.92, 0.5).iou(&wings()) >= 0.3);
    for (look, x) in [0.78, 0.92, 0.99].into_iter().enumerate() {
        let ev = second(&mut s, now + look as f64, &step(x));
        assert_eq!(changes(&ev), nothing(), "{look}: {ev:?}");
        assert_eq!(s.given_up, given_up, "{look}");
    }
}

/// The five are given at the place. Someone who walked for four looks
/// and arrives where the place owes has given none of them by then: the
/// looks they carry are those of their walk.
#[test]
fn the_five_looks_are_given_at_the_place() {
    let (mut s, now) = left_by_the_wings_twice(None);
    let (stay, _) = people();
    // Too weak for a slot while they walk (0.40), and good for one once
    // they stand and face the camera (0.80).
    let walk = [0.54, 0.67, 0.80, 0.93];
    for (look, x) in walk.into_iter().enumerate() {
        let mut dets = stay.to_vec();
        dets.push(body("person", person(x, 0.5), 0.40));
        let ev = second(&mut s, now + look as f64, &dets);
        assert_eq!(changes(&ev), nothing(), "{look}: {ev:?}");
    }
    assert_eq!(s.given_up[0].running, 0);
    let stops = now + walk.len() as f64;
    for look in 0..5 {
        let ev = second(&mut s, stops + f64::from(look), &with_someone_at(0.93));
        let fifth = look == 4;
        assert_eq!(created(&ev).is_empty(), !fifth, "{look}: {ev:?}");
    }
}

/// Every prompt the subjects answered owes there: what was given up may
/// turn up again under any of them.
#[test]
fn a_place_is_given_up_for_every_prompt_its_subject_answered() {
    let (s, _) = left_by_the_wings(Some("singer"));
    let queries: Vec<_> = s.given_up.iter().map(|g| g.query.clone()).collect();
    assert_eq!(queries, [q("person"), q("singer")]);
    let (mut s, now) = left_by_the_wings_twice(Some("singer"));
    let queries: Vec<_> = s.given_up.iter().map(|g| g.query.clone()).collect();
    assert_eq!(queries, [q("person"), q("singer")]);
    // "A singer" finds someone there again, and "a person" does not.
    // Steady with the third look, it would take a share; it owes five.
    let (stay, _) = people();
    let mut dets = stay.to_vec();
    dets.push(body("singer", person(0.93, 0.5), 0.9));
    for look in 0..5 {
        let ev = second(&mut s, now + f64::from(look), &dets);
        let fifth = look == 4;
        assert_eq!(created(&ev).is_empty(), !fifth, "{look}: {ev:?}");
    }
    // Its own place has the news, the other prompt's has none.
    let news: Vec<_> = s.given_up.iter().map(|g| g.running).collect();
    assert_eq!(news, [0, 5]);
}

#[test]
fn a_querys_places_are_forgotten_with_the_query() {
    let (mut s, _) = left_by_the_wings(Some("singer"));
    s.remove_query(&q("singer"));
    let queries: Vec<_> = s.given_up.iter().map(|g| g.query.clone()).collect();
    assert_eq!(queries, [q("person")]);
    s.remove_query(&q("person"));
    assert!(s.given_up.is_empty());
}

/// Only a look counts toward the five: a result about an older frame
/// neither adds one nor starts the count again, and what it finds at a
/// place that owes, owes.
#[test]
fn a_late_result_is_no_look_toward_the_five() {
    let mut s = third_given_up_twice();
    for now in 20..24 {
        second(&mut s, f64::from(now), &all_three());
    }
    // Four looks have found it. A late result finds it too: no fifth,
    // and no news older than the place has.
    let before = s.given_up.clone();
    let ev = s.ingest_detections(t(22.5), &all_three());
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    assert_eq!(s.given_up, before);
    // And one that does not find it breaks nothing.
    let ev = s.ingest_detections(t(22.6), &stands());
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    assert_eq!(s.given_up, before);
    let ev = second(&mut s, 24.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
}

/// When five looks running have found it, a late result still pays
/// nothing: what it finds there owes.
#[test]
fn a_late_result_pays_nothing_even_after_the_five() {
    // Three slots, the third held by a weak box that the thing at the
    // place would outscore.
    let mut s = third_given_up_twice();
    for now in 20..24 {
        second(&mut s, f64::from(now), &all_three());
    }
    // The fifth look finds it with too low a score for anybody's slot.
    let mut low = stands();
    low.push(scored("microphone", mic(0.2, 0.3), 0.40));
    let ev = second(&mut s, 24.0, &low);
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    assert_eq!(s.given_up[0].running, 5);
    // A late result finds it with its usual score: it owes.
    let ev = s.ingest_detections(t(23.5), &all_three());
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    // The next look does the same, and it has the slot.
    let ev = second(&mut s, 25.0, &all_three());
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
}

/// The looks are the place's, so what the memory of bystanders makes of
/// a box found a few pixels aside does not matter. A late result finds
/// the microphone 14 px aside, outside its place, which leaves a second
/// entry there; the fifth look, 8 px aside, is nearer to that entry than
/// to the one with four looks, and still the fifth at the place.
#[test]
fn a_box_found_aside_by_a_late_result_takes_no_look_away() {
    let aside = |dx: f64| {
        let mut dets = stands();
        dets.push(scored("microphone", mic(0.2 + dx, 0.3), 0.70));
        dets
    };
    let mut s = third_given_up_twice();
    for now in 20..24 {
        second(&mut s, f64::from(now), &all_three());
    }
    let ev = s.ingest_detections(t(22.5), &aside(0.011));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, 24.0, &aside(0.006));
    assert_eq!(changes(&ev), (vec![SubjectId(7)], vec![WEAKER.0]));
}

/// A place is given up by the eviction of a subject whose slot was
/// free, and by nothing else.
#[test]
fn only_an_eviction_from_a_free_slot_gives_a_place_up() {
    // Room: the third microphone comes and goes, and expires.
    let mut s = capped(3);
    second(&mut s, 0.0, &all_three());
    second(&mut s, 1.0, &all_three());
    let mut reasons = Vec::new();
    for now in 2..40 {
        let ev = second(&mut s, f64::from(now), &stands());
        reasons.extend(ev.iter().filter_map(|e| match e {
            StoreEvent::Retired { reason, .. } => Some(*reason),
            _ => None,
        }));
    }
    assert_eq!(reasons, [RetireReason::Expired]);
    assert!(s.given_up.is_empty());
}

/// Three people of one prompt and two slots: the speaker (0.85) and
/// another performer (0.70) hold them, and someone weaker (0.50) waits.
/// After `on` looks the speaker is hidden for ten seconds, from the
/// detector and from their tracker, and then stands where they stood.
/// Returns the store as the look before their return left it, and the
/// number of the first look that finds them again.
fn hidden_for_ten_seconds(on: u32) -> (SubjectStore, u32) {
    let mut s = capped(2);
    for look in 0..on {
        second(&mut s, f64::from(look), &performers(true));
    }
    let speaker = SubjectId(1);
    assert_eq!(s.get(speaker).unwrap().bbox, person(0.2, 0.5));
    assert_eq!(
        s.record(speaker).unwrap().found_running,
        on.min(PROOF_LOOKS)
    );
    for look in on..on + 10 {
        second_unseen(&mut s, f64::from(look), &performers(false), &[speaker]);
    }
    // The one who waited has had the slot for five seconds.
    assert_eq!(ids(&s), [SubjectId(2), SubjectId(3)]);
    (s, on + 10)
}

/// The detections of [`hidden_for_ten_seconds`], with or without the
/// speaker.
fn performers(speaker: bool) -> Vec<Detection> {
    let mut dets = vec![
        body("person", person(0.5, 0.5), 0.70),
        body("person", person(0.8, 0.5), 0.50),
    ];
    if speaker {
        dets.insert(0, body("person", person(0.2, 0.5), 0.85));
    }
    dets
}

/// The largest finding of the review of the first version: a speaker
/// whom every look had found is hidden for ten seconds, and was then
/// held to five looks running. They stayed found, so nothing is given
/// up, and they are back with the second look that finds them, also
/// when a look in between misses them.
#[test]
fn a_speaker_who_stayed_found_and_was_hidden_is_back_with_the_second_look() {
    let (mut s, back) = hidden_for_ten_seconds(6);
    assert!(s.given_up.is_empty());
    let ev = second(&mut s, f64::from(back), &performers(true));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, f64::from(back + 1), &performers(true));
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));

    let (mut s, back) = hidden_for_ten_seconds(6);
    second(&mut s, f64::from(back), &performers(true));
    second(&mut s, f64::from(back + 1), &performers(false));
    let ev = second(&mut s, f64::from(back + 2), &performers(true));
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
}

/// The same for a speaker hidden two seconds after they came on. Their
/// place is remembered, since two looks had found them and not five,
/// but it does not owe: back with the second look.
#[test]
fn a_speaker_hidden_in_their_first_seconds_is_back_with_the_second_look() {
    let (mut s, back) = hidden_for_ten_seconds(2);
    assert_eq!(s.given_up.len(), 1);
    assert!(!s.given_up[0].owes);
    let ev = second(&mut s, f64::from(back), &performers(true));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    let ev = second(&mut s, f64::from(back + 1), &performers(true));
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
    // Found for four looks more, the speaker has stayed found, and the
    // place is forgotten.
    for look in back + 2..back + 6 {
        assert_eq!(s.given_up.len(), 1, "{look}");
        second(&mut s, f64::from(look), &performers(true));
    }
    assert!(s.record(SubjectId(4)).unwrap().stayed_found());
    assert!(s.given_up.is_empty());
}

/// The price, at its rarest: hidden again within their first seconds
/// back, the speaker has let two subjects down that never stayed found,
/// and waits for the fifth look.
#[test]
fn a_speaker_hidden_twice_in_their_first_seconds_waits_for_the_fifth_look() {
    let (mut s, back) = hidden_for_ten_seconds(2);
    second(&mut s, f64::from(back), &performers(true));
    second(&mut s, f64::from(back + 1), &performers(true));
    let speaker = SubjectId(4);
    assert_eq!(s.get(speaker).unwrap().bbox, person(0.2, 0.5));
    let again = back + 2;
    for look in again..again + 10 {
        second_unseen(&mut s, f64::from(look), &performers(false), &[speaker]);
    }
    assert!(s.given_up[0].owes);
    for look in 0..5 {
        let ev = second(&mut s, f64::from(again + 10 + look), &performers(true));
        let fifth = look == 4;
        assert_eq!(created(&ev).is_empty(), !fifth, "{look}: {ev:?}");
    }
}

/// A subject that has stayed found clears a place by being found there
/// once, also on its way past. The weaker of the two who stay has had
/// their subject for five looks when they walk off by the wings, past
/// the place that owes.
#[test]
fn a_subject_that_has_stayed_found_clears_a_place_by_being_found_there() {
    let (mut s, mut now) = left_by_the_wings_twice(None);
    let (stay, _) = people();
    let walker = SubjectId(5);
    now = until_stayed_found(&mut s, now, &stay, walker);
    assert!(s.given_up[0].owes);
    // Half a width with every look: found again as the same subject.
    let step = |x: f64| [stay[0].clone(), body("person", person(x, 0.5), 0.50)];
    for x in [0.65, 0.70, 0.75, 0.80, 0.85] {
        let ev = second(&mut s, now, &step(x));
        assert_eq!(changes(&ev), nothing(), "{x}: {ev:?}");
        assert_eq!(s.given_up.len(), 1, "{x}");
        now += 1.0;
    }
    assert!(person(0.90, 0.5).iou(&wings()) >= 0.3);
    let ev = second(&mut s, now, &step(0.90));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    assert_eq!(s.get(walker).unwrap().bbox, person(0.90, 0.5));
    assert!(s.given_up.is_empty());
}

/// A look's result is about a frame that the tracker has left behind:
/// when it arrives, the subject's box may be somewhere else already. The
/// place is the detector's. What counts is where the look found the
/// subject, not where its tracker has it.
#[test]
fn a_subject_is_found_at_a_place_where_the_look_found_it() {
    let (mut s, mut now) = left_by_the_wings_twice(None);
    let (stay, _) = people();
    let walker = SubjectId(5);
    now = until_stayed_found(&mut s, now, &stay, walker);
    // They walk up to the place and stop short of it.
    let step = |x: f64| [stay[0].clone(), body("person", person(x, 0.5), 0.50)];
    for x in [0.65, 0.70, 0.75, 0.80, 0.85, 0.865] {
        second(&mut s, now, &step(x));
        now += 1.0;
    }
    let short = person(0.865, 0.5);
    assert!(short.iou(&wings()) < 0.3);
    assert_eq!(s.given_up.len(), 1);
    // The tracker holds them there in a frame newer than the one this
    // look is about, and the look found them a quarter of a width on,
    // at the place.
    let held = [track(SubjectId(2), stay[0].bbox), track(walker, short)];
    s.ingest_tracks(t(now + 0.05), &held);
    assert!(person(0.89, 0.5).iou(&wings()) >= 0.3);
    let ev = s.ingest_detections(t(now), &step(0.89));
    assert_eq!(changes(&ev), nothing(), "{ev:?}");
    assert_eq!(s.get(walker).unwrap().bbox, short);
    assert!(s.given_up.is_empty(), "{:?}", s.given_up);
}

/// A subject counts at the place of every prompt it answers. Someone
/// stops where two prompts' places owe, and both prompts find them: the
/// subject they get after five looks is "a singer" first and "a person"
/// as well. Each look that finds it is a look for both places, and when
/// it has stayed found both are forgotten.
#[test]
fn a_subject_counts_at_the_place_of_every_prompt_it_answers() {
    let (mut s, mut now) = left_by_the_wings_twice(Some("singer"));
    let (stay, _) = people();
    let mut dets = stay.to_vec();
    dets.push(body("person", wings(), 0.80));
    dets.push(body("singer", wings(), 0.9));
    let mut made = Vec::new();
    for look in 1..=PROOF_LOOKS {
        assert_eq!(s.given_up.len(), 2);
        made = created(&second(&mut s, now, &dets));
        assert_eq!(made.is_empty(), look < PROOF_LOOKS, "{look}");
        now += 1.0;
    }
    let both = s.record(made[0]).unwrap();
    let queries: Vec<_> = both.queries().cloned().collect();
    assert_eq!(queries, [q("singer"), q("person")]);
    // Admitted by the fifth look, it has stayed found four looks on.
    for looks in PROOF_LOOKS..2 * PROOF_LOOKS - 1 {
        assert!(!s.record(made[0]).unwrap().stayed_found());
        let running: Vec<_> = s.given_up.iter().map(|g| g.running).collect();
        assert_eq!(running, [looks, looks]);
        second(&mut s, now, &dets);
        now += 1.0;
    }
    assert!(s.record(made[0]).unwrap().stayed_found());
    assert!(s.given_up.is_empty(), "{:?}", s.given_up);
}

/// A limit: the thing of a lost subject whose slot is still kept for it
/// owes like anything else at a place that owes. The better stand is
/// carried to where the third microphone was given up twice. Anywhere
/// else it would have its own slot back with its second look there; here
/// it has it with the fifth.
#[test]
fn the_thing_of_a_lost_subject_owes_at_a_place_that_owes_too() {
    let carried = [
        scored("microphone", mic(0.2, 0.3), 0.60),
        scored("microphone", mic(0.8, 0.3), 0.55),
    ];
    let mut s = third_given_up_twice();
    let mut log = Vec::new();
    for now in 20..25 {
        log.push(changes(&second(&mut s, f64::from(now), &carried)));
    }
    let id = SubjectId;
    let fifth = (vec![id(7)], vec![id(1)]);
    assert_eq!(log, [nothing(), nothing(), nothing(), nothing(), fifth]);
    assert_eq!(s.get(id(7)).unwrap().bbox, mic(0.2, 0.3));

    // Carried somewhere else, it has the slot with its second look.
    let elsewhere = [
        scored("microphone", mic(0.3, 0.6), 0.60),
        scored("microphone", mic(0.8, 0.3), 0.55),
    ];
    let mut s = third_given_up_twice();
    let mut log = Vec::new();
    for now in 20..22 {
        log.push(changes(&second(&mut s, f64::from(now), &elsewhere)));
    }
    assert_eq!(log, [nothing(), (vec![id(7)], vec![id(1)])]);
}

#[test]
fn the_memory_of_given_up_places_is_bounded() {
    let mut s = third_given_up();
    let own = s.given_up[0].clone();
    // A crowd of places, each for a prompt of its own: two given up at
    // 10.001 s, the others one after another from then on.
    let crowd = 2 * MAX_GIVEN_UP;
    for n in 0..crowd {
        s.given_up.push(GivenUp {
            query: q(&format!("q{n}")),
            at: ms(10_001 + n.max(1) as u64),
            ..own.clone()
        });
    }
    second(&mut s, 11.0, &stands());
    // The ones with the oldest news went: its own, and the first half of
    // the crowd.
    let kept: Vec<_> = s.given_up.iter().map(|g| g.query.clone()).collect();
    let newest: Vec<_> = (crowd - MAX_GIVEN_UP..crowd)
        .map(|n| q(&format!("q{n}")))
        .collect();
    assert_eq!(kept, newest);
    // Of two with news as old, the one given up first goes.
    s.given_up.truncate(1);
    for n in 0..=MAX_GIVEN_UP {
        s.given_up.push(GivenUp {
            query: q(&format!("r{n}")),
            ..s.given_up[0].clone()
        });
    }
    second(&mut s, 12.0, &stands());
    let kept: Vec<_> = s.given_up.iter().map(|g| g.query.clone()).collect();
    let last: Vec<_> = (2..=MAX_GIVEN_UP + 1)
        .map(|n| q(&format!("r{}", n - 1)))
        .collect();
    assert_eq!(kept, last);
}
