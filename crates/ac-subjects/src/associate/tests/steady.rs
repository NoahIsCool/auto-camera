//! Another prompt's slot is only for a thing that has been there: found
//! by three of the latest four looks, where it stands or as it walks.
//! What comes and goes costs nobody a subject, and someone who walks on
//! is not kept waiting until they stand still, nor for a look that
//! missed them.

use ac_core::{Point, Rect, SubjectId};

use super::{body, capped, low_floor, retired_for, scored, second};
use crate::associate::bystanders::STEADY_LOOKS;
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreEvent, SubjectStore};

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// Four guitars on stands, wide enough for a tracker, best first.
fn guitars() -> Vec<Detection> {
    vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.75),
        scored("guitar", person(0.5, 0.3), 0.70),
        scored("guitar", person(0.7, 0.3), 0.53),
    ]
}

/// A store of four slots, all held by the [`guitars`] after the pass at
/// t = 0.
fn four_guitars() -> SubjectStore {
    let mut s = capped(4);
    let ev = second(&mut s, 0.0, &guitars());
    assert_eq!(created(&ev).len(), 4);
    s
}

/// The guitars and `extra`.
fn with(extra: Detection) -> Vec<Detection> {
    let mut pass = guitars();
    pass.push(extra);
    pass
}

/// Subjects created and retired by `events`.
fn changes(events: &[StoreEvent]) -> (Vec<SubjectId>, Vec<SubjectId>) {
    (created(events), retired(events))
}

/// Which looks found each bystander's thing, in the order first left
/// over: bit 0 is the bystander's newest look.
fn found(s: &SubjectStore) -> Vec<u8> {
    s.bystanders.iter().map(|b| b.found).collect()
}

#[test]
fn three_looks_running_take_a_fair_share_and_fewer_do_not() {
    let mut s = four_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    assert_eq!(STEADY_LOOKS, 3);
    for now in [1.0, 2.0] {
        let ev = second(&mut s, now, &with(lectern.clone()));
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    let ev = second(&mut s, 3.0, &with(lectern));
    // The weakest guitar, the fourth, makes room.
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(4)]
    );
    assert_eq!(created(&ev), vec![SubjectId(5)]);
    assert_eq!(s.get(SubjectId(5)).unwrap().query, q("lectern"));
}

/// The band's stage: a faint box that the detector finds for a look or
/// two at a time took a slot from somebody who had not moved each time it
/// turned up, and lost it again.
#[test]
fn what_comes_and_goes_costs_nobody_a_subject() {
    let mut s = four_guitars();
    let faint = scored("microphone", mic(0.5, 0.8), 0.6);
    // Found on every other pass, then on two passes of every four.
    for pass in 1..=20 {
        let dets = if pass % 2 == 0 {
            with(faint.clone())
        } else {
            guitars()
        };
        let ev = second(&mut s, f64::from(pass), &dets);
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    for pass in 21..=40 {
        let dets = if pass % 4 == 1 || pass % 4 == 2 {
            guitars()
        } else {
            with(faint.clone())
        };
        let ev = second(&mut s, f64::from(pass), &dets);
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    assert_eq!(ids(&s), (1..=4).map(SubjectId).collect::<Vec<_>>());
    // The passes at 39 and 40 s found it. With a third look running it
    // gets its share, and what the detector then does with it costs
    // nobody anything more: its subject was seen often enough to be kept
    // through missed passes.
    let ev = second(&mut s, 41.0, &with(faint.clone()));
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
    for pass in 42..=60 {
        let dets = if pass % 2 == 0 {
            with(faint.clone())
        } else {
            guitars()
        };
        let ev = second(&mut s, f64::from(pass), &dets);
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    assert!(s.record(SubjectId(5)).unwrap().is_tracking());
}

/// A walker is a new box some widths further on with every look. Counted
/// by place alone they were never steady before they stood still.
#[test]
fn someone_walking_on_is_steady_by_their_third_look() {
    let mut s = four_guitars();
    // 1.3 box widths a second, from the left.
    let walker = |pass: u32| body("person", person(0.07 + 0.13 * f64::from(pass), 0.8), 0.4);
    for pass in [1, 2] {
        let ev = second(&mut s, f64::from(pass), &with(walker(pass)));
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    // Left over twice, at two places: the newer entry carries both looks.
    assert_eq!(found(&s), [0b1, 0b11]);
    let ev = second(&mut s, 3.0, &with(walker(3)));
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(4)]
    );
    let id = SubjectId(5);
    assert_eq!(created(&ev), vec![id]);
    assert_eq!(s.get(id).unwrap().bbox, person(0.46, 0.8));
    // Seen three times by then: the subject needs no further look.
    assert!(s.record(id).unwrap().confirmed);
}

/// A detector misses a real thing now and then. When one missed look
/// started the count again, a walk-on found by nine looks in ten waited
/// longer than two seconds one time in five.
#[test]
fn one_look_that_misses_a_walker_does_not_start_the_count_again() {
    let walker = |x: f64| body("person", person(x, 0.8), 0.4);
    // 1.3 box widths a second from the left, missed by the second look
    // or by the third: a subject with the fourth.
    for missed in [2, 3] {
        let mut s = four_guitars();
        for pass in 1..4 {
            let x = 0.07 + 0.13 * f64::from(pass);
            let dets = if pass == missed {
                guitars()
            } else {
                with(walker(x))
            };
            let ev = second(&mut s, f64::from(pass), &dets);
            assert_eq!(changes(&ev), (vec![], vec![]), "{missed}, {pass}: {ev:?}");
        }
        let ev = second(&mut s, 4.0, &with(walker(0.59)));
        assert_eq!(
            retired_for(&ev, RetireReason::Displaced),
            vec![SubjectId(4)],
            "{missed}"
        );
        assert_eq!(created(&ev), vec![SubjectId(5)]);
        assert_eq!(s.get(SubjectId(5)).unwrap().bbox, person(0.59, 0.8));
    }
}

#[test]
fn two_looks_that_miss_start_the_count_again() {
    let walker = |x: f64| body("person", person(x, 0.8), 0.4);
    // Found, found, missed, missed, and so on across the stage; then by
    // every other look: never three looks of four.
    for found_by in [|pass: u32| pass % 4 < 2, |pass: u32| pass.is_multiple_of(2)] {
        let mut s = four_guitars();
        for pass in 0..12 {
            let x = 0.06 + 0.08 * f64::from(pass);
            let dets = if found_by(pass) {
                with(walker(x))
            } else {
                guitars()
            };
            let ev = second(&mut s, 1.0 + f64::from(pass), &dets);
            assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
        }
    }
}

/// Three audience heads hold the three slots, and a performer who
/// scores better walks on. Two looks miss them: the look that finds
/// them next, a few steps on, is the first again, and takes no slot.
#[test]
fn a_walk_on_missed_by_two_looks_is_new() {
    let mut s = low_floor(3);
    let heads = [
        body("person", Rect::new(0.10, 0.80, 0.05, 0.10), 0.30),
        body("person", Rect::new(0.30, 0.80, 0.05, 0.10), 0.26),
        body("person", Rect::new(0.50, 0.80, 0.05, 0.10), 0.22),
    ];
    second(&mut s, 0.0, &heads);
    let walk_on = |x: f64| {
        let mut pass = heads.to_vec();
        pass.push(body("person", person(x, 0.5), 0.40));
        pass
    };
    let looks = [
        (1.0, walk_on(0.90)),
        (2.0, heads.to_vec()),
        (3.0, heads.to_vec()),
        (4.0, walk_on(0.50)),
    ];
    for (now, pass) in looks {
        let ev = second(&mut s, now, &pass);
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    // Missed by one look only, they would have been known: the same
    // walk, with the look at 3 s finding them on their way.
    let ev = second(&mut s, 5.0, &walk_on(0.40));
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
    let mut s = low_floor(3);
    second(&mut s, 0.0, &heads);
    for (now, pass) in [(1.0, walk_on(0.90)), (2.0, heads.to_vec())] {
        let ev = second(&mut s, now, &pass);
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    let ev = second(&mut s, 3.0, &walk_on(0.70));
    assert_eq!(changes(&ev), (vec![SubjectId(4)], vec![SubjectId(3)]));
}

#[test]
fn looks_are_carried_on_only_by_what_may_be_the_same_thing() {
    let walker = |x: f64| body("person", person(x, 0.8), 0.4);
    let head = body("person", Rect::new(0.32, 0.75, 0.03, 0.06), 0.4);
    // What one look finds, and what the next finds instead.
    let pairs = [
        // Five widths on: further than anyone walks in a second.
        (walker(0.10), walker(0.60)),
        // A head is not the body that stood beside it: another size.
        (walker(0.20), head),
        // Nor is an object the person next to it, whatever the prompt
        // calls them both.
        (walker(0.20), scored("person", person(0.30, 0.8), 0.4)),
        // Nor does one prompt's look count for another prompt's box.
        (walker(0.20), body("singer", person(0.30, 0.8), 0.4)),
    ];
    for (first, next) in pairs {
        let mut s = four_guitars();
        second(&mut s, 1.0, &with(first.clone()));
        second(&mut s, 2.0, &with(next.clone()));
        assert_eq!(found(&s), [0b1, 0b1], "{next:?}");
        // Found in turn for as long as one likes, neither is steady.
        for now in 3..12 {
            let dets = with(if now % 2 == 1 { &first } else { &next }.clone());
            let ev = second(&mut s, f64::from(now), &dets);
            assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
        }
    }
    // A walk is: 1.3 widths on, of the prompt, the size and the kind.
    let mut s = four_guitars();
    second(&mut s, 1.0, &with(walker(0.20)));
    second(&mut s, 2.0, &with(walker(0.33)));
    assert_eq!(found(&s), [0b1, 0b11]);
}

#[test]
fn a_box_beside_a_thing_that_is_still_there_inherits_nothing() {
    let mut s = four_guitars();
    // A microphone on a stand stands by, found every time.
    let stand = scored("microphone", mic(0.30, 0.8), 0.6);
    for now in [1.0, 2.0] {
        second(&mut s, now, &with(stand.clone()));
    }
    assert_eq!(found(&s), [0b11]);
    // The third look finds it again and, for the first time, a second
    // microphone a step away, which scores better and so goes first. It
    // is not the stand, walked there: the stand is where it was. One
    // look is all it has.
    let mut pass = with(scored("microphone", mic(0.33, 0.8), 0.7));
    pass.push(stand.clone());
    let ev = second(&mut s, 3.0, &pass);
    // The stand takes the share its three looks entitle it to.
    assert_eq!(created(&ev).len(), 1);
    assert_eq!(s.get(created(&ev)[0]).unwrap().bbox, mic(0.30, 0.8));
    // It stands by no longer; the newcomer does, with its one look.
    let standing: Vec<_> = s
        .bystanders
        .iter()
        .filter(|b| b.query == q("microphone"))
        .map(|b| (b.bbox, b.found))
        .collect();
    assert_eq!(standing, [(mic(0.33, 0.8), 0b1)]);
}

#[test]
fn a_count_is_carried_on_by_one_box_only() {
    let mut s = four_guitars();
    let at = |x: f64| body("person", person(x, 0.8), 0.4);
    second(&mut s, 1.0, &with(at(0.40)));
    // The next look finds two people, one on either side of where the
    // one was: the nearer is taken for that one, the other is new.
    let mut pass = with(at(0.56));
    pass.push(at(0.30));
    second(&mut s, 2.0, &pass);
    let mut looks: Vec<(f64, u8)> = s
        .bystanders
        .iter()
        .filter(|b| b.seen == t(2.0))
        .map(|b| (b.bbox.center().x, b.found))
        .collect();
    looks.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(looks.len(), 2);
    assert!(
        (looks[0].0 - 0.30).abs() < 1e-9 && looks[0].1 == 0b11,
        "{looks:?}"
    );
    assert!(
        (looks[1].0 - 0.56).abs() < 1e-9 && looks[1].1 == 0b1,
        "{looks:?}"
    );
}

#[test]
fn a_late_or_repeated_result_is_no_further_look() {
    let mut s = four_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    let only = std::slice::from_ref(&lectern);
    for now in [1.0, 2.0] {
        second(&mut s, now, &with(lectern.clone()));
    }
    // A second result about the newest frame, and one about an older
    // frame: neither is a third look.
    for now in [2.0, 2.0, 1.5] {
        let ev = s.ingest_detections(t(now), only);
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    assert_eq!(found(&s), [0b11]);
    // The next frame is.
    let ev = s.ingest_detections(t(3.0), only);
    assert_eq!(created(&ev), vec![SubjectId(5)]);
}

/// Nor does a result about an older frame take a look away: what the
/// looks before it found is still found.
#[test]
fn a_late_result_does_not_start_the_count_again() {
    let mut s = four_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    for now in [1.0, 2.0] {
        second(&mut s, now, &with(lectern.clone()));
    }
    // The third look misses it. Then a result arrives about a frame
    // before that look, which shows it.
    second(&mut s, 3.0, &guitars());
    let ev = s.ingest_detections(t(2.5), std::slice::from_ref(&lectern));
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(found(&s), [0b11]);
    // With the next look, three of the latest four have found it.
    let ev = second(&mut s, 4.0, &with(lectern));
    assert_eq!(created(&ev), vec![SubjectId(5)]);
}

/// A store of four slots whose [`guitars`] the operator has pinned: no
/// slot is to be had, so whatever else the looks find stands by.
fn four_pinned_guitars() -> SubjectStore {
    let mut s = four_guitars();
    for id in 1..=4 {
        s.set_pinned(SubjectId(id), true).unwrap();
    }
    s
}

/// A result about an older frame takes no share, even for a thing that
/// three looks have found: it is no look at the stage as it is now.
#[test]
fn a_late_result_takes_no_share() {
    let mut s = four_pinned_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    for now in [1.0, 2.0, 3.0] {
        let ev = second(&mut s, now, &with(lectern.clone()));
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    assert_eq!(found(&s), [0b111]);
    // The operator lets the weakest guitar go.
    s.set_pinned(SubjectId(4), false).unwrap();
    let ev = s.ingest_detections(t(2.5), std::slice::from_ref(&lectern));
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    // The next look is one.
    let ev = second(&mut s, 4.0, &with(lectern));
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
}

/// The looks that count are the latest four. What three looks found long
/// ago and none since is, when it is found again, found once.
#[test]
fn looks_from_long_ago_do_not_count() {
    let mut s = four_pinned_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    for now in [1.0, 2.0, 3.0] {
        second(&mut s, now, &with(lectern.clone()));
    }
    assert_eq!(found(&s), [0b111]);
    // Seven looks miss it; it is still remembered, for it stood there.
    for now in 4..11 {
        second(&mut s, f64::from(now), &guitars());
    }
    assert_eq!(found(&s), [0b111]);
    s.set_pinned(SubjectId(4), false).unwrap();
    // The eighth look after finds it again: one look of the latest four,
    // then two.
    for now in [11.0, 12.0] {
        let ev = second(&mut s, now, &with(lectern.clone()));
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    assert_eq!(found(&s), [0b11]);
    let ev = second(&mut s, 13.0, &with(lectern));
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
}

/// What a result about an older frame shows for the first time is
/// remembered, but no look has found it yet.
#[test]
fn what_a_late_result_first_shows_has_had_no_look() {
    let mut s = four_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    second(&mut s, 2.0, &guitars());
    let ev = s.ingest_detections(t(1.0), std::slice::from_ref(&lectern));
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(found(&s), [0]);
    for now in [3.0, 4.0] {
        let ev = second(&mut s, now, &with(lectern.clone()));
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    let ev = second(&mut s, 5.0, &with(lectern));
    assert_eq!(created(&ev), vec![SubjectId(5)]);
}

/// Nor does such a result follow anybody: what it first shows, a step
/// from where the newest look left something over, has not been seen
/// before, however well it scores.
#[test]
fn what_a_late_result_first_shows_beside_a_bystander_is_new() {
    let mut s = capped(2);
    let stands = [
        scored("microphone", mic(0.2, 0.3), 0.60),
        scored("microphone", mic(0.8, 0.3), 0.62),
    ];
    let with_best = |x: f64| {
        let mut pass = stands.to_vec();
        pass.push(scored("microphone", mic(x, 0.3), 0.75));
        pass
    };
    for now in 0..3 {
        second(&mut s, f64::from(now), &stands);
    }
    let weaker = s.subjects().find(|x| x.bbox == mic(0.2, 0.3)).unwrap().id;
    let ev = second(&mut s, 3.0, &with_best(0.50));
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(found(&s), [1]);
    // Half a second earlier it was three quarters of a bearer's width
    // away: a walker's step, had a look found it there.
    let ev = s.ingest_detections(t(2.5), &with_best(0.485));
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(found(&s), [1, 0]);
    // The next look is its second, and takes the weaker stand's slot.
    let ev = second(&mut s, 4.0, &with_best(0.53));
    assert_eq!(changes(&ev), (vec![SubjectId(3)], vec![weaker]));
}

/// And nobody follows such a result. What it alone has found, no look
/// has: a better guitar that the next look finds for the first time, two
/// widths from there, is not that thing walking, and takes nobody's slot.
#[test]
fn what_only_a_late_result_found_hands_no_looks_on() {
    let mut s = capped(1);
    let held = scored("guitar", person(0.2, 0.5), 0.60);
    for now in 0..6 {
        second(&mut s, f64::from(now), std::slice::from_ref(&held));
    }
    let faint = scored("guitar", person(0.60, 0.5), 0.40);
    let ev = s.ingest_detections(t(4.5), &[held.clone(), faint]);
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(found(&s), [0]);
    let better = scored("guitar", person(0.80, 0.5), 0.90);
    let ev = second(&mut s, 6.0, &[held.clone(), better.clone()]);
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    // Its second look: it is known now, and the better guitar.
    let ev = second(&mut s, 7.0, &[held, better]);
    assert_eq!(changes(&ev), (vec![SubjectId(2)], vec![SubjectId(1)]));
}

/// A detector may answer in parts: one result for the whole picture and
/// one for its tiles, about the same frame. The second is part of the
/// same look, and what only that part ever finds has its looks too.
#[test]
fn what_only_a_second_result_about_each_frame_finds_is_steady_too() {
    let mut s = four_guitars();
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    for now in [1.0, 2.0] {
        s.ingest_detections(t(now), &guitars());
        let ev = second(&mut s, now, std::slice::from_ref(&lectern));
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    assert_eq!(found(&s), [0b11]);
    s.ingest_detections(t(3.0), &guitars());
    let ev = second(&mut s, 3.0, std::slice::from_ref(&lectern));
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
}

/// Two results about one frame are one look at it: what both find has
/// not been seen twice. Nor does a result about an older frame vouch for
/// anything, here as everywhere.
#[test]
fn only_a_later_frame_is_a_second_look() {
    let lectern = scored("lectern", person(0.4, 0.8), 0.4);
    for (again, seen_twice) in [(1.0, false), (0.5, false), (2.0, true)] {
        let mut s = four_guitars();
        let ev = s.ingest_detections(t(1.0), &with(lectern.clone()));
        assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
        // The operator hides a guitar, which frees its slot, and the
        // lectern is found again: by a second result about the same
        // frame, by one about an older frame, or by the next frame.
        s.set_hidden(SubjectId(4), true).unwrap();
        let ev = s.ingest_detections(t(again), &with(lectern.clone()));
        assert_eq!(created(&ev), vec![SubjectId(5)], "{again}: {ev:?}");
        let confirmed = s.record(SubjectId(5)).unwrap().confirmed;
        assert_eq!(confirmed, seen_twice, "{again}");
    }
    // Nor has a thing walked when a second result about the same frame
    // puts its box most of a width aside: that is one look still. The
    // next frame's is a second, there as at its place.
    let aside = scored("lectern", person(0.48, 0.8), 0.4);
    for (again, seen_twice) in [(1.0, false), (2.0, true)] {
        let mut s = four_guitars();
        s.ingest_detections(t(1.0), &with(lectern.clone()));
        s.set_hidden(SubjectId(4), true).unwrap();
        let ev = s.ingest_detections(t(again), &with(aside.clone()));
        assert_eq!(created(&ev), vec![SubjectId(5)], "{again}: {ev:?}");
        let confirmed = s.record(SubjectId(5)).unwrap().confirmed;
        assert_eq!(confirmed, seen_twice, "{again}");
    }
}

/// Someone who walks on is found by three looks, but no slot is to be
/// had until the operator lets one go; then a second result about the
/// newest frame shows them again. They are no newcomer: the looks before
/// found them on their way, and their subject is confirmed from the
/// start.
#[test]
fn a_walker_shown_twice_by_one_look_has_been_seen_before() {
    let mut s = four_pinned_guitars();
    let walker = |pass: u32| body("person", person(0.07 + 0.13 * f64::from(pass), 0.8), 0.4);
    for pass in 1..=3 {
        let ev = second(&mut s, f64::from(pass), &with(walker(pass)));
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    s.set_pinned(SubjectId(4), false).unwrap();
    let ev = s.ingest_detections(t(3.0), &with(walker(3)));
    assert_eq!(changes(&ev), (vec![SubjectId(5)], vec![SubjectId(4)]));
    assert!(s.record(SubjectId(5)).unwrap().confirmed);
}

/// Four slots, all "a person": a singer at the back of a deep stage (too
/// small to track, the best-scoring person) and three audience heads.
/// The operator adds "a guitar", and the look that makes the guitar
/// steady happens to miss the singer.
#[test]
fn a_fair_share_takes_the_weakest_subject_not_one_a_pass_missed() {
    let mut s = low_floor(4);
    let far = Rect::from_center(Point { x: 0.5, y: 0.3 }, 0.009, 0.06);
    let singer = body("person", far, 0.45);
    let heads = [
        body("person", Rect::new(0.10, 0.80, 0.05, 0.10), 0.30),
        body("person", Rect::new(0.30, 0.80, 0.05, 0.10), 0.26),
        body("person", Rect::new(0.50, 0.80, 0.05, 0.10), 0.22),
    ];
    let mut all = vec![singer];
    all.extend(heads.iter().cloned());
    for now in 0..4 {
        second(&mut s, f64::from(now), &all);
    }
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, far);
    let guitar = scored("guitar", person(0.8, 0.4), 0.70);
    all.push(guitar.clone());
    for now in [4.0, 5.0] {
        let ev = second(&mut s, now, &all);
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    let mut pass = heads.to_vec();
    pass.push(guitar);
    let ev = second(&mut s, 6.0, &pass);
    // The guitar is no person: the singer's box is not its own, and the
    // weakest head goes.
    assert_eq!(retired(&ev), vec![SubjectId(4)], "{ev:?}");
    let ev = second(&mut s, 7.0, &all);
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    assert_eq!(s.get(SubjectId(1)).unwrap().bbox, far);
}

#[test]
fn a_candidate_of_the_subjects_own_prompt_needs_two_looks_not_three() {
    // Three audience heads hold the three slots; a performer walks on, a
    // whole lit body that scores better. One look takes nobody's slot;
    // the second, a step further on, frames them.
    let mut s = low_floor(3);
    let heads = [
        body("person", Rect::new(0.10, 0.80, 0.05, 0.10), 0.30),
        body("person", Rect::new(0.30, 0.80, 0.05, 0.10), 0.26),
        body("person", Rect::new(0.50, 0.80, 0.05, 0.10), 0.22),
    ];
    second(&mut s, 0.0, &heads);
    let walk_on = |x: f64| {
        let mut pass = heads.to_vec();
        pass.push(body("person", person(x, 0.5), 0.40));
        pass
    };
    let ev = second(&mut s, 1.0, &walk_on(0.9));
    assert_eq!(changes(&ev), (vec![], vec![]), "{ev:?}");
    let ev = second(&mut s, 2.0, &walk_on(0.8));
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(3)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    assert_eq!(s.get(SubjectId(4)).unwrap().bbox, person(0.8, 0.5));
    // Two looks have seen them: the subject needs no further look.
    assert!(s.record(SubjectId(4)).unwrap().confirmed);
}

/// Three guitars and a microphone on a stand hold the four slots, and
/// every look finds them all. A second microphone is carried on, and
/// scores worse than the stand's. Its third look makes it steady: its
/// share comes from "guitar". It has nothing to do with the stand's
/// subject, which was found where it is, however alike the two are.
#[test]
fn a_walk_on_with_a_share_leaves_its_own_prompts_subject_alone() {
    let mut s = capped(4);
    let mut stage = guitars()[..3].to_vec();
    stage.push(scored("microphone", mic(0.5, 0.8), 0.66));
    for now in 0..3 {
        second(&mut s, f64::from(now), &stage);
    }
    let stand = s.subjects().find(|x| x.bbox == mic(0.5, 0.8)).unwrap().id;
    let weakest = s
        .subjects()
        .find(|x| x.bbox == person(0.5, 0.3))
        .unwrap()
        .id;
    let carried = |pass: u32| {
        let mut all = stage.clone();
        let x = 0.10 + 0.06 * f64::from(pass);
        all.push(scored("microphone", mic(x, 0.6), 0.5));
        all
    };
    for pass in 0..2 {
        let ev = second(&mut s, f64::from(3 + pass), &carried(pass));
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    let ev = second(&mut s, 5.0, &carried(2));
    assert_eq!(retired_for(&ev, RetireReason::Displaced), vec![weakest]);
    assert_eq!(created(&ev).len(), 1);
    assert_eq!(s.get(stand).unwrap().bbox, mic(0.5, 0.8));
}

/// Three guitars and a hand-held microphone hold the four slots. A
/// phone on a stand, the size of the microphone, is found from the
/// fourth look on, and the look that makes it steady misses the
/// microphone. The phone is another prompt's thing: it is not the
/// microphone turned up elsewhere, and its share comes from "guitar".
#[test]
fn a_box_on_nothing_goes_first_only_for_its_own_prompt() {
    let mut s = capped(4);
    let mut stage = guitars()[..3].to_vec();
    stage.push(scored("microphone", mic(0.5, 0.8), 0.66));
    for now in 0..3 {
        second(&mut s, f64::from(now), &stage);
    }
    let held = s.subjects().find(|x| x.bbox == mic(0.5, 0.8)).unwrap().id;
    let phone = scored("phone", mic(0.8, 0.8), 0.5);
    let mut with_phone = stage.clone();
    with_phone.push(phone.clone());
    for now in [3.0, 4.0] {
        let ev = second(&mut s, now, &with_phone);
        assert_eq!(changes(&ev), (vec![], vec![]), "{now}: {ev:?}");
    }
    let mut pass = guitars()[..3].to_vec();
    pass.push(phone);
    let ev = second(&mut s, 5.0, &pass);
    // The weakest guitar, admitted third.
    let weakest = s.subjects().all(|x| x.bbox != person(0.5, 0.3));
    assert!(weakest, "{ev:?}");
    assert_eq!(retired_for(&ev, RetireReason::Displaced).len(), 1);
    assert!(s.get(held).is_some(), "the microphone lost its subject");
}
