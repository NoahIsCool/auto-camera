//! Another prompt's slot is only for a thing that has been there: found
//! by three looks running, where it stands or as it walks. What comes and
//! goes costs nobody a subject, and someone who walks on is not kept
//! waiting until they stand still.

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
    // Found on every other pass, then on two of every three.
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
        let dets = if pass % 3 == 0 {
            guitars()
        } else {
            with(faint.clone())
        };
        let ev = second(&mut s, f64::from(pass), &dets);
        assert_eq!(changes(&ev), (vec![], vec![]), "{pass}: {ev:?}");
    }
    assert_eq!(ids(&s), (1..=4).map(SubjectId).collect::<Vec<_>>());
    // Once it is found three times running it gets its share, and what
    // the detector then does with it costs nobody anything more: its
    // subject was seen often enough to be kept through missed passes.
    let mut log = Vec::new();
    for pass in 41..=60 {
        let dets = if pass <= 43 || pass % 2 == 0 {
            with(faint.clone())
        } else {
            guitars()
        };
        log.extend(second(&mut s, f64::from(pass), &dets));
    }
    assert_eq!(changes(&log), (vec![SubjectId(5)], vec![SubjectId(4)]));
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
    let looks: Vec<u32> = s.bystanders.iter().map(|b| b.looks).collect();
    assert_eq!(looks, [1, 2]);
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

#[test]
fn a_look_that_misses_a_walker_starts_the_count_again() {
    let mut s = four_guitars();
    let walker = |x: f64| body("person", person(x, 0.8), 0.4);
    // Found, found, missed; found, found, missed: never three running.
    let path = [
        Some(0.20),
        Some(0.30),
        None,
        Some(0.50),
        Some(0.60),
        None,
        Some(0.80),
    ];
    for (i, x) in path.iter().enumerate() {
        let dets = x.map_or_else(guitars, |x| with(walker(x)));
        let ev = second(&mut s, 1.0 + i as f64, &dets);
        assert_eq!(changes(&ev), (vec![], vec![]), "{i}: {ev:?}");
    }
    assert_eq!(s.bystanders.last().map(|b| b.looks), Some(1));
    // Nor does a box further off than anyone walks in a second count as
    // the one before it: five widths on, each time.
    let mut s = four_guitars();
    for (i, x) in [0.10, 0.60, 0.10, 0.60, 0.10].iter().enumerate() {
        let ev = second(&mut s, 1.0 + i as f64, &with(walker(*x)));
        assert_eq!(changes(&ev), (vec![], vec![]), "{i}: {ev:?}");
    }
    assert!(
        s.bystanders.iter().all(|b| b.looks == 1),
        "{:?}",
        s.bystanders
    );
    // And a head is not the body that stood beside it: another size.
    let mut s = four_guitars();
    let head = Rect::new(0.32, 0.75, 0.03, 0.06);
    for (i, bbox) in [person(0.2, 0.8), head, person(0.2, 0.8), head]
        .iter()
        .enumerate()
    {
        let ev = second(&mut s, 1.0 + i as f64, &with(body("person", *bbox, 0.4)));
        assert_eq!(changes(&ev), (vec![], vec![]), "{i}: {ev:?}");
    }
    assert!(
        s.bystanders.iter().all(|b| b.looks == 1),
        "{:?}",
        s.bystanders
    );
    // Nor is an object the person next to it, whatever the prompt calls
    // them both.
    let mut s = four_guitars();
    for (i, x) in [0.20, 0.30, 0.40, 0.50].iter().enumerate() {
        let found = if i % 2 == 0 {
            walker(*x)
        } else {
            scored("person", person(*x, 0.8), 0.4)
        };
        let ev = second(&mut s, 1.0 + i as f64, &with(found));
        assert_eq!(changes(&ev), (vec![], vec![]), "{i}: {ev:?}");
    }
    assert!(
        s.bystanders.iter().all(|b| b.looks == 1),
        "{:?}",
        s.bystanders
    );
    // Nor does one prompt's count pass to another prompt's box: what
    // "a person" and "a singer" find in turn, neither finds twice
    // running.
    let mut s = four_guitars();
    for (i, x) in [0.20, 0.30, 0.40, 0.50].iter().enumerate() {
        let prompt = if i % 2 == 0 { "person" } else { "singer" };
        let found = body(prompt, person(*x, 0.8), 0.4);
        let ev = second(&mut s, 1.0 + i as f64, &with(found));
        assert_eq!(changes(&ev), (vec![], vec![]), "{i}: {ev:?}");
    }
    assert!(
        s.bystanders.iter().all(|b| b.looks == 1),
        "{:?}",
        s.bystanders
    );
}

#[test]
fn a_box_beside_a_thing_that_is_still_there_inherits_nothing() {
    let mut s = four_guitars();
    // A microphone on a stand stands by, found every time.
    let stand = scored("microphone", mic(0.30, 0.8), 0.6);
    for now in [1.0, 2.0] {
        second(&mut s, now, &with(stand.clone()));
    }
    assert_eq!(s.bystanders.len(), 1);
    assert_eq!(s.bystanders[0].looks, 2);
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
        .map(|b| (b.bbox, b.looks))
        .collect();
    assert_eq!(standing, [(mic(0.33, 0.8), 1)]);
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
    let mut looks: Vec<(f64, u32)> = s
        .bystanders
        .iter()
        .filter(|b| b.seen == t(2.0))
        .map(|b| (b.bbox.center().x, b.looks))
        .collect();
    looks.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(looks.len(), 2);
    assert!(
        (looks[0].0 - 0.30).abs() < 1e-9 && looks[0].1 == 2,
        "{looks:?}"
    );
    assert!(
        (looks[1].0 - 0.56).abs() < 1e-9 && looks[1].1 == 1,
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
    assert_eq!(s.bystanders[0].looks, 2);
    // The next frame is.
    let ev = s.ingest_detections(t(3.0), only);
    assert_eq!(created(&ev), vec![SubjectId(5)]);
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
fn a_candidate_of_the_subjects_own_prompt_needs_no_patience() {
    // Three audience heads hold the three slots; a performer walks on, a
    // whole lit body that scores better: framed on the first look.
    let mut s = low_floor(3);
    let heads = [
        body("person", Rect::new(0.10, 0.80, 0.05, 0.10), 0.30),
        body("person", Rect::new(0.30, 0.80, 0.05, 0.10), 0.26),
        body("person", Rect::new(0.50, 0.80, 0.05, 0.10), 0.22),
    ];
    second(&mut s, 0.0, &heads);
    let mut pass = heads.to_vec();
    pass.push(body("person", person(0.8, 0.5), 0.40));
    let ev = second(&mut s, 1.0, &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(3)]
    );
    assert_eq!(created(&ev), vec![SubjectId(4)]);
    // One look admitted it, so one look is all it has had.
    assert!(!s.record(SubjectId(4)).unwrap().confirmed);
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
