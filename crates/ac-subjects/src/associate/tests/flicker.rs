//! Things the detector finds now and then. A real detector misses a small
//! or faint thing on a share of its looks, and nothing that follows from
//! that may cost a subject its number: two things do not trade a slot, a
//! subject does not hop onto a neighbour that was merely missed for a
//! while, a slot kept for a lost subject does not go to something that
//! has stood by, a thing's own trail does not bar it from its subject,
//! and a crowd does not push what has stood by longest out of the memory.

use ac_core::{Point, Rect, SubjectId, TrackState};

use super::{body, capped, scored, second};
use crate::associate::bystanders::MAX_BYSTANDERS;
use crate::testkit::*;
use crate::{Detection, StoreEvent, SubjectStore};

/// A microphone's box centred at `(x, y)`: too narrow for a tracker.
fn mic(x: f64, y: f64) -> Rect {
    Rect::from_center(Point { x, y }, 0.008, 0.055)
}

/// The live subject whose box is centred at `x`.
fn at_x(s: &SubjectStore, x: f64) -> SubjectId {
    let found = s
        .subjects()
        .find(|sub| (sub.bbox.center().x - x).abs() < 1e-9);
    found.expect("a subject there").id
}

/// Ids of the `Lost` events in `events`.
fn lost(events: &[StoreEvent]) -> Vec<SubjectId> {
    events
        .iter()
        .filter_map(|e| match e {
            StoreEvent::Lost { id } => Some(*id),
            _ => None,
        })
        .collect()
}

/// One detector pass at `now` and the second after it, in which the
/// trackers of the subjects in `hidden` find nothing (somebody stands in
/// front of their things) and every other tracker holds.
fn second_without(
    s: &mut SubjectStore,
    now: f64,
    dets: &[Detection],
    hidden: &[SubjectId],
) -> Vec<StoreEvent> {
    let mut events = s.ingest_detections(t(now), dets);
    for frame in 1..10 {
        let at = t(now + 0.1 * f64::from(frame));
        let tracks: Vec<_> = s
            .records()
            .filter(|r| r.tracker_running && !hidden.contains(&r.id()))
            .map(|r| track(r.id(), r.subject.bbox))
            .collect();
        s.ingest_tracks(at, &tracks);
        events.extend(s.tick(at));
    }
    events
}

/// Two slots, three microphones on stands, none wide enough for a
/// tracker. The two that every pass finds hold the slots; the third
/// scores best, but only every other pass finds it.
///
/// When one look was enough to take a slot, each look that found it
/// displaced the weaker stand; the next look missed it, so its subject,
/// seen once, was lost and its slot free at once, and the stand took the
/// slot back as a new subject. Two subjects made and two retired every
/// two seconds, on a stage where nothing moves.
#[test]
fn two_things_do_not_trade_a_slot() {
    let mut s = capped(2);
    let best = scored("microphone", mic(0.2, 0.3), 0.70);
    let steady = [
        scored("microphone", mic(0.5, 0.3), 0.60),
        scored("microphone", mic(0.8, 0.3), 0.55),
    ];
    let (mut made, mut gone) = (Vec::new(), Vec::new());
    for pass in 0..40 {
        let mut dets = steady.to_vec();
        if pass >= 2 && pass % 2 == 0 {
            dets.push(best.clone());
        }
        let ev = second(&mut s, f64::from(pass), &dets);
        made.extend(created(&ev).into_iter().map(|id| (pass, id)));
        gone.extend(retired(&ev).into_iter().map(|id| (pass, id)));
        assert!(lost(&ev).is_empty(), "{pass}: {ev:?}");
    }
    // The stands get their subjects. The second look that finds the best
    // microphone takes the weaker stand's slot, for a subject that has
    // been seen twice and is kept through the looks that miss it. And
    // that is that.
    let (weaker, third) = (SubjectId(2), SubjectId(3));
    assert_eq!(made, [(0, SubjectId(1)), (0, weaker), (4, third)]);
    assert_eq!(gone, [(4, weaker)]);
    assert_eq!(s.get(third).unwrap().bbox, mic(0.2, 0.3));
}

/// Two slots: a microphone on a stand and a guitar. A second stand three
/// bearer's widths from the first has no slot, and the detector finds it
/// once in a while only. When it was forgotten after three seconds, the
/// pass that found it again and happened to miss the first stand took it
/// for the first stand, moved: the subject, with its number and its
/// shots, hopped onto the neighbour.
#[test]
fn a_stand_found_now_and_then_is_not_its_neighbours_subject() {
    let mut s = capped(2);
    let first = scored("microphone", mic(0.30, 0.3), 0.62);
    let neighbour = scored("microphone", mic(0.36, 0.3), 0.56);
    let guitar = scored("guitar", person(0.7, 0.6), 0.75);
    let both = [first.clone(), guitar.clone()];
    for now in 0..3 {
        second(&mut s, f64::from(now), &both);
    }
    let id = at_x(&s, 0.30);
    assert!(s.record(id).unwrap().confirmed && s.record(id).unwrap().is_untracked());
    // Two looks find the neighbour, and leave it over: no slot.
    for now in [3.0, 4.0] {
        let all = [first.clone(), neighbour.clone(), guitar.clone()];
        let ev = second(&mut s, now, &all);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
    assert_eq!(s.bystanders.len(), 1);
    // Then it is missed for longer than anything observed by the
    // detector alone may go unseen.
    for now in 5..9 {
        second(&mut s, f64::from(now), &both);
    }
    // Now a pass finds it again, and happens to miss the first stand. It
    // is remembered as something that stood there while the first stand
    // was found.
    let ev = second(&mut s, 9.0, &[neighbour, guitar.clone()]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.30, 0.3));
    let ev = second(&mut s, 10.0, &both);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(id).unwrap().last_detected, t(10.0));
}

/// Three guitars, best first, and a fourth at `fourth` that has no slot.
fn guitars(fourth: Rect) -> Vec<Detection> {
    vec![
        scored("guitar", person(0.1, 0.3), 0.79),
        scored("guitar", person(0.3, 0.3), 0.75),
        scored("guitar", person(0.5, 0.3), 0.70),
        scored("guitar", fourth, 0.53),
    ]
}

/// Three slots, held by the first three of `all`; the fourth is found by
/// the first two passes and then missed for four seconds, as the weakest
/// thing of a prompt is. Then someone walks in front of the third
/// guitar. Returns the store at t = 6.9 s, when that subject is lost,
/// and its id.
fn third_hidden_and_a_fourth_seen_earlier(all: &[Detection]) -> (SubjectStore, SubjectId) {
    let mut s = capped(3);
    for now in [0.0, 1.0] {
        second(&mut s, now, all);
    }
    for now in 2..6 {
        second(&mut s, f64::from(now), &all[..3]);
    }
    assert!(s.records().all(|r| r.confirmed && r.tracker_running));
    let third = at_x(&s, 0.5);
    second_without(&mut s, 6.0, &all[..2], &[third]);
    assert_eq!(s.get(third).unwrap().state, TrackState::Lost);
    (s, third)
}

/// The fourth guitar stands on a riser at the back. The passes that
/// find it again while the third is hidden do not take it for the third
/// guitar, carried there: it stood there while the third was found, and
/// the slot stays kept. When it was forgotten after three seconds, the
/// slot went to it, and the third guitar took it back by score when the
/// walker had passed: two subjects made and two retired for one walk
/// past a guitar.
#[test]
fn what_waited_and_is_found_again_gets_no_slot_kept_for_a_lost_subject() {
    let all = guitars(person(0.9, 0.8));
    let (mut s, third) = third_hidden_and_a_fourth_seen_earlier(&all);
    let with_fourth = [all[0].clone(), all[1].clone(), all[3].clone()];
    let mut log = second_without(&mut s, 7.0, &with_fourth, &[third]);
    log.extend(second_without(&mut s, 8.0, &with_fourth, &[third]));
    // The walker has passed.
    log.extend(second(&mut s, 9.0, &all[..3]));
    assert_eq!((created(&log), retired(&log)), (vec![], vec![]), "{log:?}");
    assert_eq!(recovered(&log), vec![third]);
    assert_eq!(s.get(third).unwrap().bbox, person(0.5, 0.3));
}

/// The same walk past the third guitar, with the fourth beside it on the
/// same level, two widths away: everything a subject that moved would
/// be. Forgotten, it took over the third guitar's subject, number and
/// shots, and the third guitar had none when the walker had passed.
#[test]
fn nor_does_it_take_over_the_lost_subject_beside_it() {
    let all = guitars(person(0.7, 0.3));
    let (mut s, third) = third_hidden_and_a_fourth_seen_earlier(&all);
    let with_fourth = [all[0].clone(), all[1].clone(), all[3].clone()];
    let ev = second_without(&mut s, 7.0, &with_fourth, &[third]);
    assert!(recovered(&ev).is_empty(), "{ev:?}");
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(third).unwrap().state, TrackState::Lost);
    // The walker has passed, and the third guitar is who it was.
    let ev = second(&mut s, 8.0, &all[..3]);
    assert_eq!(recovered(&ev), vec![third]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(third).unwrap().bbox, person(0.5, 0.3));
}

/// One slot, held by a hand-held microphone, too small for a tracker.
/// The speaker's hand goes out of reach, comes half way back, and goes
/// out again to where it was:
///
/// * t = 2 s: found six bearer's widths away, out of reach, and left
///   over there (the store is full, and it beats nobody);
/// * t = 3 s: found half way back, within reach: the subject follows;
/// * from t = 4 s: found where it was at t = 2 s, three widths from the
///   subject.
///
/// The entry the store made of it at t = 2 s was by then older than the
/// subject's last detection, so the microphone "stood by while the
/// subject was found" and was barred from its own subject for as long as
/// it stayed there. The subject framed an empty spot until it was lost.
#[test]
fn the_trail_a_thing_left_does_not_bar_it_from_its_own_subject() {
    let mut s = capped(1);
    let at = |x: f64| [scored("microphone", mic(x, 0.5), 0.66)];
    for now in [0.0, 1.0] {
        second(&mut s, now, &at(0.50));
    }
    let id = SubjectId(1);
    assert!(s.record(id).unwrap().confirmed);
    let ev = second(&mut s, 2.0, &at(0.62));
    assert!(ev.is_empty(), "out of reach, and no slot: {ev:?}");
    assert_eq!(s.bystanders.len(), 1);
    // Found again within reach, the subject is the thing that was left
    // over a second ago: that entry was its own trail.
    second(&mut s, 3.0, &at(0.56));
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.56, 0.5));
    assert!(s.bystanders.is_empty(), "{:?}", s.bystanders);
    let mut log = Vec::new();
    for now in 4..12 {
        log.extend(second(&mut s, f64::from(now), &at(0.62)));
    }
    assert_eq!(
        (created(&log), retired(&log), lost(&log)),
        (vec![], vec![], vec![]),
        "{log:?}"
    );
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.62, 0.5));
}

/// A trail is only what was first left over after the subject was last
/// found, of its prompt and size, and not found by the pass that finds
/// the subject again.
#[test]
fn what_is_not_a_subjects_trail_is_remembered() {
    // Two slots: a guitar and a hand-held microphone, seen twice. Then a
    // pass misses the microphone and leaves `extra` over, and the next
    // finds the microphone again, a step aside. `earlier`: the second
    // pass had left `extra` over too. `again`: the last pass finds it
    // too. Returns how many bystanders are remembered then.
    let run = |extra: Detection, earlier: bool, again: bool| {
        let mut s = capped(2);
        let guitar = scored("guitar", person(0.2, 0.8), 0.75);
        let hand = |x: f64| scored("microphone", mic(x, 0.5), 0.66);
        let passes = [
            (vec![guitar.clone(), hand(0.50)], false),
            (vec![guitar.clone(), hand(0.50)], earlier),
            (vec![guitar.clone()], true),
            (vec![guitar.clone(), hand(0.53)], again),
        ];
        for (now, (mut pass, with_extra)) in passes.into_iter().enumerate() {
            if with_extra {
                pass.push(extra.clone());
            }
            let ev = second(&mut s, now as f64, &pass);
            assert_eq!(created(&ev).len(), if now == 0 { 2 } else { 0 });
            assert!(retired(&ev).is_empty(), "{ev:?}");
        }
        assert_eq!(s.record(at_x(&s, 0.53)).unwrap().last_detected, t(3.0));
        s.bystanders.len()
    };
    let far = |x: f64| scored("microphone", mic(x, 0.9), 0.5);
    // A second microphone, first left over while the first was missed
    // and not found now: it may have been the first one's own trail.
    assert_eq!(run(far(0.9), false, false), 0);
    // Left over while the subject was still found where it was, it is
    // another thing; and so it is when the pass that finds the subject
    // again finds it too.
    assert_eq!(run(far(0.9), true, false), 1);
    assert_eq!(run(far(0.9), false, true), 1);
    // Another prompt's thing is nobody's trail here, nor is a box three
    // times the microphone's height, whatever the prompt calls it.
    assert_eq!(run(scored("phone", mic(0.9, 0.9), 0.5), false, false), 1);
    let tall = Rect::from_center(Point { x: 0.9, y: 0.8 }, 0.008, 0.17);
    assert_eq!(run(scored("microphone", tall, 0.5), false, false), 1);
}

/// A subject that its tracker held while a pass missed it has left no
/// trail: what the pass found instead is something else.
#[test]
fn a_subject_its_tracker_held_leaves_no_trail() {
    let mut s = capped(1);
    let guitar = scored("guitar", person(0.2, 0.5), 0.75);
    for now in [0.0, 1.0] {
        second(&mut s, now, std::slice::from_ref(&guitar));
    }
    assert!(s.record(SubjectId(1)).unwrap().tracker_running);
    let other = scored("guitar", person(0.8, 0.5), 0.5);
    let ev = second(&mut s, 2.0, &[other]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), 1);
    let ev = second(&mut s, 3.0, &[guitar]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.bystanders.len(), 1);
}

/// One slot, held by a microphone on a stand; a second stand two
/// bearer's widths away has stood by from the start, found on every
/// pass. Then the picture fills with a crowd that three other prompts
/// find, 150 boxes a pass without a subject. The memory keeps 128. When
/// it forgot, of the entries one pass had found, the ones first left
/// over, the second stand was forgotten by the first pass that found
/// the crowd and was new on the next; a pass that then missed the first
/// stand moved its subject onto the second.
#[test]
fn a_crowd_does_not_push_out_what_has_stood_by_longest() {
    let mut s = capped(1);
    let first = scored("microphone", mic(0.30, 0.3), 0.62);
    let neighbour = scored("microphone", mic(0.34, 0.3), 0.56);
    let crowd = (0..150u32).map(|i| {
        let (col, line) = (f64::from(i % 30), f64::from(i / 30));
        let bbox = Rect::new(0.01 + 0.033 * col, 0.50 + 0.09 * line, 0.025, 0.07);
        body(["person", "singer", "guest"][i as usize % 3], bbox, 0.4)
    });
    let id = SubjectId(1);
    second(&mut s, 0.0, std::slice::from_ref(&first));
    second(&mut s, 1.0, &[first.clone(), neighbour.clone()]);
    let mut all = vec![first, neighbour];
    all.extend(crowd);
    for now in 2..8 {
        let ev = second(&mut s, f64::from(now), &all);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{now}");
        assert_eq!(s.bystanders.len(), MAX_BYSTANDERS);
        let stand = s.bystanders.iter().find(|b| b.bbox == mic(0.34, 0.3));
        assert_eq!(stand.map(|b| b.since), Some(t(1.0)), "{now}");
    }
    // A pass misses the first stand. Its neighbour is no newcomer.
    let ev = second(&mut s, 8.0, &all[1..]);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(id).unwrap().subject.bbox, mic(0.30, 0.3));
}
