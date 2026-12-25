//! Shot-query tests: an alias holds for matching from its first box, makes
//! shots once two looks, fewer than eight apart, have found the subject
//! under it, and stops when 120 looks running have found the subject
//! without it. What a look is and what it counts, in the scenes the rule
//! was made for and at its edges. Promotion is in [`promotion`], a
//! sequence that was measured on footage in [`measured`], and the rule
//! under random input in [`random`] and, against a model, in
//! `tests/shot_queries.rs`.

use std::collections::HashSet;

use ac_core::{Extent, Point, QueryId, Rect, SourceId, SubjectId, TrackState};

use super::{AliasLooks, EARN_WITHIN, SHOT_LOOKS, STALE_LOOKS};
use crate::testkit::*;
use crate::{Detection, StoreEvent, SubjectRecord, SubjectStore};

mod measured;
mod promotion;
mod random;

/// The first subject of a scene.
const ONE: SubjectId = SubjectId(1);
/// The second.
const TWO: SubjectId = SubjectId(2);

/// The queries that make subject `id`'s shots, by name.
fn shots(s: &SubjectStore, id: SubjectId) -> Vec<&str> {
    let rec = s.record(id).expect("live subject");
    rec.shot_queries().map(|query| query.0.as_str()).collect()
}

/// What the looks said of subject `id`'s aliases.
fn said(s: &SubjectStore, id: SubjectId) -> AliasLooks {
    s.record(id).expect("live subject").alias_looks.clone()
}

/// One look at `time` seconds that finds `dets`, then the tick of that
/// frame.
fn look(s: &mut SubjectStore, time: f64, dets: &[Detection]) -> Vec<StoreEvent> {
    let mut events = s.ingest_detections(t(time), dets);
    events.extend(s.tick(t(time)));
    events
}

/// Where the one person of most scenes stands.
fn home() -> Rect {
    person(0.4, 0.5)
}

/// The speaker prompt's box of the person at `bbox`.
fn speaker(bbox: Rect) -> Detection {
    det("speaker", bbox)
}

/// The guitarist prompt's box of the person at `bbox`.
fn guitarist(bbox: Rect) -> Detection {
    det("guitarist", bbox)
}

/// A store whose subject 1, at [`home`], answers "speaker" (its primary
/// query, from the look at 0 s) and "guitarist" (an alias that makes
/// shots, found by the looks at 1 s and 2 s). The next look is at 3 s.
fn player() -> SubjectStore {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    for time in [1.0, 2.0] {
        look(&mut s, time, &[speaker(home()), guitarist(home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    s
}

/// A record of "speaker" at [`home`], for the rule alone.
fn record() -> SubjectRecord {
    SubjectRecord::new(
        ONE,
        SourceId("cam".into()),
        q("speaker"),
        home(),
        Extent::Object,
        0.9,
        t(0.0),
    )
}

/// The queries that make `rec`'s shots, by name.
fn shot_names(rec: &SubjectRecord) -> Vec<&str> {
    rec.shot_queries().map(|query| query.0.as_str()).collect()
}

/// `rec` with `alias` made as the store makes one: by a box, in the look
/// numbered `look` or in a late result.
fn found(rec: &mut SubjectRecord, alias: &str, look: Option<u64>) {
    rec.aliases.insert(q(alias));
    rec.found_under(&q(alias), look);
}

#[test]
fn the_numbers_are_two_looks_within_eight_to_start_and_120_to_stop() {
    assert_eq!((SHOT_LOOKS, EARN_WITHIN, STALE_LOOKS), (2, 8, 120));
}

#[test]
fn the_primary_query_makes_shots_whatever_the_looks_say() {
    let mut rec = record();
    assert_eq!(shot_names(&rec), ["speaker"]);
    // Never found by a look, found by every look, found by none for long:
    // nothing is kept about it.
    for n in 1..=3 {
        rec.found_under(&q("speaker"), Some(n));
    }
    found(&mut rec, "guitarist", Some(4));
    for n in 5..40 {
        rec.found_under(&q("guitarist"), Some(n));
        assert_eq!(shot_names(&rec), ["speaker", "guitarist"]);
    }
    assert!(!rec.alias_looks.seen.contains_key(&q("speaker")));
}

#[test]
fn an_alias_makes_shots_from_its_second_look() {
    let mut rec = record();
    found(&mut rec, "guitarist", Some(1));
    assert_eq!(shot_names(&rec), ["speaker"]);
    assert!(rec.answers(&q("guitarist")));
    rec.found_under(&q("guitarist"), Some(2));
    assert_eq!(shot_names(&rec), ["speaker", "guitarist"]);
    // The aliases that make shots come in sorted order, after the
    // primary query, whenever each was found.
    found(&mut rec, "alto", Some(3));
    rec.found_under(&q("guitarist"), Some(3));
    rec.found_under(&q("alto"), Some(4));
    assert_eq!(shot_names(&rec), ["speaker", "alto", "guitarist"]);
    let all: Vec<&QueryId> = rec.queries().collect();
    assert_eq!(all, [&q("speaker"), &q("alto"), &q("guitarist")]);
}

/// Each look is counted once for a subject, whatever number of its boxes
/// are the subject's and whichever of its queries they are of.
#[test]
fn a_look_is_counted_once_however_many_boxes_it_has() {
    let mut rec = record();
    found(&mut rec, "guitarist", Some(1));
    rec.found_under(&q("guitarist"), Some(2));
    // Looks 3 to 121, 119 without the guitar, three boxes each.
    let last = 1 + u64::from(STALE_LOOKS);
    for n in 3..=last {
        for _ in 0..3 {
            rec.found_under(&q("speaker"), Some(n));
        }
        assert_eq!(shot_names(&rec), ["speaker", "guitarist"], "look {n}");
    }
    assert_eq!(rec.alias_looks.counted, last);
    rec.found_under(&q("speaker"), Some(last + 1));
    assert_eq!(shot_names(&rec), ["speaker"]);
    // And a second box of the alias in one look is no second sighting.
    let mut rec = record();
    found(&mut rec, "guitarist", Some(1));
    rec.found_under(&q("guitarist"), Some(1));
    assert_eq!(shot_names(&rec), ["speaker"]);
}

/// A box of a query the subject does not answer is never reported; if
/// one is, its look is counted and nothing is kept about the query.
#[test]
fn a_query_the_subject_does_not_answer_is_not_kept() {
    let mut rec = record();
    rec.found_under(&q("drums"), Some(1));
    rec.found_under(&q("drums"), Some(2));
    assert_eq!(shot_names(&rec), ["speaker"]);
    assert!(rec.alias_looks.seen.is_empty() && rec.aliases.is_empty());
    assert_eq!(rec.alias_looks.counted, 2);
    assert!(!rec.forget_alias(&q("drums")));
}

/// An alias the store did not make (the field is public) has no looks:
/// it makes no shots, and counts as found by none, not as lapsed,
/// however many looks find the subject.
#[test]
fn an_alias_set_by_hand_was_never_found() {
    let mut rec = record();
    rec.aliases.insert(q("guitarist"));
    let many = u64::from(STALE_LOOKS) + 20;
    for n in 1..=many {
        rec.found_under(&q("speaker"), Some(n));
    }
    assert_eq!(shot_names(&rec), ["speaker"]);
    assert!(!rec.alias_looks.has_lapsed(&q("guitarist")));
    assert!(!rec.alias_looks.makes_shots(&q("guitarist")));
    // Its first box makes the entry, and from there it is like any other.
    rec.found_under(&q("guitarist"), Some(many + 1));
    rec.found_under(&q("guitarist"), Some(many + 2));
    assert_eq!(shot_names(&rec), ["speaker", "guitarist"]);
}

/// The store's looks are numbered from one and only go up. A look
/// numbered zero, or below one already counted, is taken for a late
/// result: it counts for nothing, and nothing overflows at the far end.
#[test]
fn a_look_out_of_order_is_no_look() {
    let mut rec = record();
    found(&mut rec, "guitarist", Some(0));
    rec.found_under(&q("guitarist"), Some(0));
    assert_eq!(rec.alias_looks.counted, 0);
    assert_eq!(shot_names(&rec), ["speaker"]);
    rec.found_under(&q("guitarist"), Some(7));
    // Older looks, after look 7: neither sightings nor looks without.
    for n in [3, 6, 1, 0] {
        rec.found_under(&q("guitarist"), Some(n));
        rec.found_under(&q("speaker"), Some(n));
    }
    assert_eq!(rec.alias_looks.counted, 1);
    assert_eq!(shot_names(&rec), ["speaker"]);
    rec.found_under(&q("guitarist"), Some(u64::MAX));
    assert_eq!(shot_names(&rec), ["speaker", "guitarist"]);
    rec.found_under(&q("guitarist"), Some(u64::MAX));
    rec.found_under(&q("speaker"), None);
    assert_eq!(rec.alias_looks.counted, 2);
    assert_eq!(shot_names(&rec), ["speaker", "guitarist"]);
}

/// A guitarist whom both prompts box and a listener whom the speaker
/// prompt boxes; one look hands the guitarist's box to the listener
/// (people-first matching picked the wrong person). The listener answers
/// "guitarist" from then on, so a later guitarist box there stays theirs,
/// and it never makes a guitarist's shot.
#[test]
fn one_stray_look_makes_no_shot() {
    let mut s = store();
    let (g, a) = (person(0.3, 0.5), person(0.7, 0.5));
    let usual = [guitarist(g), speaker(g), speaker(a)];
    for n in 0..20 {
        look(&mut s, f64::from(n), &usual);
    }
    // Admission is fair across prompts: "guitarist" sorts first and takes
    // the guitarist, whose speaker box aliases on; the listener is the
    // speaker prompt's.
    let (player, listener) = (ONE, TWO);
    assert_eq!(shots(&s, player), ["guitarist", "speaker"]);
    assert_eq!(shots(&s, listener), ["speaker"]);
    let events = look(&mut s, 20.0, &[speaker(g), speaker(a), guitarist(a)]);
    assert!(events.contains(&StoreEvent::QueriesChanged { id: listener }));
    assert!(created(&events).is_empty(), "{events:?}");
    assert!(s.record(listener).unwrap().answers(&q("guitarist")));
    assert_eq!(shots(&s, listener), ["speaker"]);
    for n in 21..90 {
        look(&mut s, f64::from(n), &usual);
        assert_eq!(shots(&s, listener), ["speaker"], "look {n}");
        assert_eq!(shots(&s, player), ["guitarist", "speaker"], "look {n}");
    }
    assert_eq!(s.len(), 2);
    assert!(s.record(listener).unwrap().answers(&q("guitarist")));
}

/// The second look that finds a subject under an alias makes the alias's
/// shots. Only the first changed which queries the subject answers, so
/// only it reports that.
#[test]
fn an_alias_found_by_two_looks_makes_shots_and_no_event_says_so() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    let both = [speaker(home()), guitarist(home())];
    let events = look(&mut s, 1.0, &both);
    assert!(events.contains(&StoreEvent::QueriesChanged { id: ONE }));
    assert_eq!(shots(&s, ONE), ["speaker"]);
    let events = look(&mut s, 2.0, &both);
    assert_eq!(events, vec![StoreEvent::Updated { id: ONE }]);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    assert_eq!(s.len(), 1);
}

/// Two prompts that box the same person on every look: both make shots
/// from the second look on, without a break, whichever of them a look
/// applies first.
#[test]
fn two_prompts_that_always_box_one_person_both_make_shots() {
    let mut s = store();
    let both = [speaker(home()), guitarist(home())];
    look(&mut s, 0.0, &both);
    // "guitarist" sorts first and admitted them; "speaker" is the alias.
    assert_eq!(shots(&s, ONE), ["guitarist"]);
    let mut changes = 0;
    for n in 1..120 {
        let dets = if n % 3 == 0 {
            vec![guitarist(home()), speaker(home())]
        } else {
            both.to_vec()
        };
        let events = look(&mut s, f64::from(n), &dets);
        changes += usize::from(events.contains(&StoreEvent::QueriesChanged { id: ONE }));
        assert_eq!(shots(&s, ONE), ["guitarist", "speaker"], "look {n}");
    }
    assert_eq!((changes, s.len()), (0, 1));
}

/// A prompt that finds its subject on every other look makes shots with
/// the second look that finds it, and keeps them.
#[test]
fn an_alias_found_on_every_other_look_keeps_its_shots() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    for n in 1..80 {
        let mut dets = vec![speaker(home())];
        if n % 2 == 1 {
            dets.push(guitarist(home()));
        }
        look(&mut s, f64::from(n), &dets);
        let want: &[&str] = if n < 3 {
            &["speaker"]
        } else {
            &["speaker", "guitarist"]
        };
        assert_eq!(shots(&s, ONE), want, "look {n}");
    }
}

/// The two looks need not follow each other: seven looks without the
/// alias may lie between them, not eight, and not as many as an alias
/// that makes shots is kept for.
#[test]
fn the_two_looks_must_be_fewer_than_eight_apart() {
    let (near, far) = (EARN_WITHIN - 1, STALE_LOOKS - 1);
    let cases = [
        (0, true),
        (near - 1, true),
        (near, true),
        (near + 1, false),
        (30, false),
        (far, false),
        (far + 1, false),
    ];
    for (between, makes) in cases {
        let mut s = store();
        look(&mut s, 0.0, &[speaker(home())]);
        look(&mut s, 1.0, &[speaker(home()), guitarist(home())]);
        let mut time = 1.0;
        for _ in 0..between {
            time += 1.0;
            look(&mut s, time, &[speaker(home())]);
        }
        look(&mut s, time + 1.0, &[speaker(home()), guitarist(home())]);
        let want: &[&str] = if makes {
            &["speaker", "guitarist"]
        } else {
            &["speaker"]
        };
        assert_eq!(shots(&s, ONE), want, "{between} looks between");
        // Too far apart, the second look was a first one: the next makes
        // the shots.
        look(&mut s, time + 2.0, &[speaker(home()), guitarist(home())]);
        assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    }
}

/// A sighting that came too late to be a second one is a first one, and
/// its own claim stands for as long: the next sighting is measured from
/// it, not from the one before it.
#[test]
fn a_claim_that_lapsed_starts_over_with_the_next_sighting() {
    // The looks without the alias before its second, third and fourth
    // sighting, and whether the alias makes shots after each of them.
    let (near, far) = (EARN_WITHIN - 1, EARN_WITHIN);
    let cases = [
        ([far, near, 0], [false, true, true]),
        ([far, far, near], [false, false, true]),
        ([far, far, far], [false, false, false]),
        ([near, far, far], [true, true, true]),
    ];
    for (pauses, makes) in cases {
        let mut s = store();
        look(&mut s, 0.0, &[speaker(home())]);
        look(&mut s, 1.0, &[speaker(home()), guitarist(home())]);
        let mut time = 1.0;
        for (pause, makes) in pauses.into_iter().zip(makes) {
            for _ in 0..pause {
                time += 1.0;
                look(&mut s, time, &[speaker(home())]);
            }
            time += 1.0;
            look(&mut s, time, &[speaker(home()), guitarist(home())]);
            let made = shots(&s, ONE).contains(&"guitarist");
            assert_eq!(made, makes, "{pauses:?} at {time} s");
        }
    }
}

/// An alias that makes shots keeps them through 119 looks that find the
/// subject without it and is stale with the 120th. It still holds for
/// matching, and makes shots again after two looks, not one.
#[test]
fn an_alias_is_stale_after_120_looks_without_it_and_needs_two_to_return() {
    let mut s = player();
    let mut time = 2.0;
    for without in 1..STALE_LOOKS {
        time += 1.0;
        look(&mut s, time, &[speaker(home())]);
        assert_eq!(shots(&s, ONE), ["speaker", "guitarist"], "{without}");
    }
    time += 1.0;
    let events = look(&mut s, time, &[speaker(home())]);
    assert_eq!(events, vec![StoreEvent::Updated { id: ONE }]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    assert!(s.record(ONE).unwrap().answers(&q("guitarist")));
    for _ in 0..40 {
        time += 1.0;
        look(&mut s, time, &[speaker(home())]);
        assert_eq!(shots(&s, ONE), ["speaker"]);
    }
    let both = [speaker(home()), guitarist(home())];
    let events = look(&mut s, time + 1.0, &both);
    assert_eq!(events, vec![StoreEvent::Updated { id: ONE }]);
    assert_eq!(shots(&s, ONE), ["speaker"], "one look is not enough");
    look(&mut s, time + 2.0, &both);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
}

/// An alias that makes shots is not held to the window it earned them
/// in. It keeps them through pauses that would end a claim, and through
/// one of 119 looks: the sighting after each pause takes none away, and
/// the looks without are counted from it again.
#[test]
fn a_sighting_keeps_the_shots_and_the_count_of_looks_without_starts_again() {
    let mut s = player();
    let mut time = 2.0;
    let (near, far) = (EARN_WITHIN, STALE_LOOKS - 1);
    for pause in [near - 1, near, 3 * near, far, far, 1, far] {
        for _ in 0..pause {
            time += 1.0;
            look(&mut s, time, &[speaker(home())]);
            assert_eq!(shots(&s, ONE), ["speaker", "guitarist"], "{time} s");
        }
        time += 1.0;
        let events = look(&mut s, time, &[speaker(home()), guitarist(home())]);
        assert_eq!(events, vec![StoreEvent::Updated { id: ONE }]);
        assert_eq!(shots(&s, ONE), ["speaker", "guitarist"], "{time} s");
    }
    assert_eq!(s.len(), 1);
}

/// A look that finds the subject under the alias alone is a sighting
/// too, and a look in which only the alias finds it counts against the
/// subject's other aliases.
#[test]
fn a_look_that_only_the_alias_finds_counts_for_it_and_against_the_others() {
    let mut s = player();
    look(&mut s, 3.0, &[speaker(home()), det("singer", home())]);
    look(&mut s, 4.0, &[speaker(home()), det("singer", home())]);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist", "singer"]);
    // 118 more looks without the guitar, 120 in all.
    for n in 2..STALE_LOOKS {
        assert_eq!(shots(&s, ONE), ["speaker", "guitarist", "singer"], "{n}");
        look(&mut s, 3.0 + f64::from(n), &[det("singer", home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "singer"]);
    assert_eq!(s.len(), 1);
}

/// A guitarist walks off for 15 s (lost, not retired) while the detector
/// goes on finding someone else, and comes back in a look that finds them
/// as a speaker only. The looks in between found nothing of them and
/// count for nothing; the look that finds them again is the first one
/// without the guitar.
#[test]
fn a_lost_subject_keeps_what_the_looks_said_of_it() {
    let mut s = player();
    // Someone else, too far off and too high up to be them, walked on.
    let other = person(0.85, 0.2);
    let before = said(&s, ONE);
    let mut time = 2.0;
    for _ in 0..15 {
        for _ in 0..30 {
            time += 1.0 / 30.0;
            s.tick(t(time));
        }
        s.ingest_detections(t(time), &[speaker(other)]);
    }
    let rec = s.record(ONE).unwrap();
    assert_eq!(rec.subject.state, TrackState::Lost);
    assert_eq!(rec.alias_looks, before);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    let back = [speaker(home()), speaker(other)];
    let events = look(&mut s, time + 0.5, &back);
    assert_eq!(recovered(&events), vec![ONE]);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    // 119 looks without the guitar are not 120.
    for n in 1..STALE_LOOKS - 1 {
        look(&mut s, time + 0.5 + f64::from(n), &back);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    look(&mut s, time + 0.5 + f64::from(STALE_LOOKS - 1), &back);
    assert_eq!(shots(&s, ONE), ["speaker"]);
}

/// Cameras that take turns on one detector: a look every 4 s, the subject
/// lost by its silent tracker before each and found again by it. The
/// guitarist prompt finds them twice, 16 s apart with three looks
/// between, and makes its shots; it keeps them through 119 looks
/// without, close to eight minutes, and is stale with the 120th. Looks
/// are counted, not seconds.
#[test]
fn looks_are_counted_not_seconds() {
    let mut s = store();
    s.ingest_detections(t(0.0), &[speaker(home())]);
    let mut time = 0.0;
    // One look, 4 s after the one before; with the guitar when `hit`.
    let mut turn = |s: &mut SubjectStore, hit: bool| {
        for _ in 0..4 {
            time += 1.0;
            s.tick(t(time));
        }
        assert_eq!(s.get(ONE).unwrap().state, TrackState::Lost);
        let mut dets = vec![speaker(home())];
        if hit {
            dets.push(guitarist(home()));
        }
        let events = s.ingest_detections(t(time), &dets);
        assert_eq!(recovered(&events), vec![ONE], "at {time} s");
    };
    for hit in [true, false, false, false] {
        turn(&mut s, hit);
        assert_eq!(shots(&s, ONE), ["speaker"]);
    }
    turn(&mut s, true);
    for without in 1..STALE_LOOKS {
        assert_eq!(shots(&s, ONE), ["speaker", "guitarist"], "{without}");
        turn(&mut s, false);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    turn(&mut s, false);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    assert_eq!(s.len(), 1);
}

/// A result about an older frame, arriving late, is no look: it can make
/// an alias, and it is neither a sighting of one nor a look without one.
#[test]
fn a_late_result_is_no_look() {
    // It makes an alias, which then waits for two looks like any other.
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    look(&mut s, 1.0, &[speaker(home())]);
    let late = [speaker(home()), guitarist(home())];
    let events = s.ingest_detections(t(0.5), &late);
    assert!(events.contains(&StoreEvent::QueriesChanged { id: ONE }));
    assert!(s.record(ONE).unwrap().answers(&q("guitarist")));
    // Any number of them is no sighting.
    for _ in 0..5 {
        s.ingest_detections(t(0.5), &late);
    }
    assert_eq!(shots(&s, ONE), ["speaker"]);
    look(&mut s, 2.0, &late);
    assert_eq!(shots(&s, ONE), ["speaker"], "its first look");
    look(&mut s, 3.0, &late);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);

    // And any number of them without the alias is no look without it.
    let mut s = player();
    let before = said(&s, ONE);
    for _ in 0..3 * STALE_LOOKS {
        let events = s.ingest_detections(t(1.5), &[speaker(home())]);
        assert_eq!(events, vec![StoreEvent::Updated { id: ONE }]);
    }
    assert_eq!(said(&s, ONE), before);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
}

/// The claim of an alias that only a late result ever found lapses once
/// eight looks have found the subject without it, like the claim of one
/// that a look found once.
#[test]
fn the_claim_of_an_alias_that_only_a_late_result_found_lapses_too() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    look(&mut s, 1.0, &[speaker(home())]);
    s.ingest_detections(t(0.5), &[guitarist(home())]);
    let lapsed = |s: &SubjectStore| said(s, ONE).has_lapsed(&q("guitarist"));
    for n in 1..EARN_WITHIN {
        look(&mut s, 1.0 + f64::from(n), &[speaker(home())]);
        assert!(!lapsed(&s), "{n} looks without");
    }
    look(&mut s, 1.0 + f64::from(EARN_WITHIN), &[speaker(home())]);
    assert!(lapsed(&s));
    assert_eq!(shots(&s, ONE), ["speaker"]);
}

/// A further result about a look's frame is part of that look. What it
/// finds was found by the look: the 120th look without the guitar is no
/// such look once its second part has found the guitar, and the alias
/// has not started over.
#[test]
fn a_further_result_about_the_same_frame_is_the_same_look() {
    let mut s = player();
    let mut time = 2.0;
    for _ in 1..STALE_LOOKS {
        time += 1.0;
        look(&mut s, time, &[speaker(home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    time += 1.0;
    s.ingest_detections(t(time), &[speaker(home())]);
    assert_eq!(shots(&s, ONE), ["speaker"], "as far as this part knows");
    let counted = said(&s, ONE).counted;
    s.ingest_detections(t(time), &[guitarist(home())]);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    assert_eq!(said(&s, ONE).counted, counted, "one look, counted once");

    // Two parts of one look that both find the alias are one sighting.
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    let both = [speaker(home()), guitarist(home())];
    s.ingest_detections(t(1.0), &both);
    s.ingest_detections(t(1.0), &both);
    s.ingest_detections(t(1.0), &[guitarist(home())]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    look(&mut s, 2.0, &both);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
}

/// Two boxes of the alias's prompt on the subject in one look are one
/// sighting: the second is dropped, and counted for nothing.
#[test]
fn two_boxes_of_one_prompt_in_one_look_are_one_sighting() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    let beside = Rect {
        x: home().x + 0.005,
        ..home()
    };
    assert!(beside.iou(&home()) > s.config().alias_iou);
    let twice = [speaker(home()), guitarist(home()), guitarist(beside)];
    let events = look(&mut s, 1.0, &twice);
    assert!(created(&events).is_empty(), "{events:?}");
    assert_eq!(shots(&s, ONE), ["speaker"]);
    look(&mut s, 2.0, &twice);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    assert_eq!(s.len(), 1);
}

/// The alias goes stale while the speaker prompt keeps finding the
/// subject. Then a look in which only the guitarist prompt fires, on a
/// box that takes the guitar in (an overlap of about 0.565: a match, not
/// an alias). The subject still answers "guitarist", so the box is
/// matched to it and no twin is made: a rule that dropped the alias
/// would have admitted one.
#[test]
fn a_stale_alias_still_holds_for_matching() {
    let a = Rect::from_center(Point { x: 0.5, y: 0.5 }, 0.1, 0.4);
    let wide = Rect::from_center(Point { x: 0.53, y: 0.52 }, 0.15, 0.4);
    let mut s = store();
    look(&mut s, 0.0, &[speaker(a)]);
    for time in [1.0, 2.0] {
        look(&mut s, time, &[speaker(a), guitarist(a)]);
    }
    let (iou, config) = (wide.iou(&a), *s.config());
    assert!(iou > config.match_iou && iou <= config.alias_iou, "{iou}");
    for n in 0..STALE_LOOKS {
        look(&mut s, 3.0 + f64::from(n), &[speaker(a)]);
    }
    assert_eq!(shots(&s, ONE), ["speaker"]);
    let next = 3.0 + f64::from(STALE_LOOKS);
    let events = look(&mut s, next, &[guitarist(wide)]);
    assert!(created(&events).is_empty(), "{events:?}");
    assert!(events.contains(&StoreEvent::Updated { id: ONE }));
    assert_eq!(s.len(), 1);
    // That look was its first again.
    assert_eq!(shots(&s, ONE), ["speaker"]);
    look(&mut s, next + 1.0, &[guitarist(wide)]);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
}

/// Boxes that the store drops before matching count for nothing: a score
/// below the floor, above one or not a number, and a box with no area,
/// with a side that is not a number, or outside the picture.
#[test]
fn boxes_the_store_drops_are_no_sightings() {
    let scored = |score: f32| Detection {
        score,
        ..guitarist(home())
    };
    let boxed = |bbox: Rect| guitarist(bbox);
    let bad = [
        scored(0.1),
        scored(1.5),
        scored(f32::NAN),
        scored(-1.0),
        boxed(Rect::new(0.35, 0.35, 0.0, 0.3)),
        boxed(Rect::new(f64::NAN, 0.35, 0.1, 0.3)),
        boxed(Rect::new(0.35, 0.35, 0.1, f64::INFINITY)),
        boxed(Rect::new(1.5, 0.35, 0.1, 0.3)),
    ];
    // They make no alias,
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    for n in 1..4 {
        let mut dets = vec![speaker(home())];
        dets.extend(bad.iter().cloned());
        look(&mut s, f64::from(n), &dets);
    }
    assert!(!s.record(ONE).unwrap().answers(&q("guitarist")));
    assert_eq!((shots(&s, ONE), s.len()), (vec!["speaker"], 1));
    // and keep none: 120 looks with nothing better leave it stale.
    let mut s = player();
    for n in 0..STALE_LOOKS {
        let mut dets = vec![speaker(home())];
        dets.extend(bad.iter().cloned());
        look(&mut s, 3.0 + f64::from(n), &dets);
    }
    assert_eq!((shots(&s, ONE), s.len()), (vec!["speaker"], 1));
}

/// Pinned, hidden and on air, a subject's aliases are counted like any
/// other's: they go stale, and they are found. What a subject on air
/// keeps of its shots is the engine's business.
#[test]
fn the_operator_s_hand_changes_nothing_of_the_count() {
    let mut s = player();
    s.set_pinned(ONE, true).unwrap();
    s.set_hidden(ONE, true).unwrap();
    s.set_protected(&HashSet::from([ONE]));
    for n in 0..STALE_LOOKS {
        look(&mut s, 3.0 + f64::from(n), &[speaker(home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker"]);
    assert!(s.record(ONE).unwrap().answers(&q("guitarist")));
    for n in 0..SHOT_LOOKS {
        assert_eq!(shots(&s, ONE), ["speaker"]);
        let time = 3.0 + f64::from(STALE_LOOKS + n);
        look(&mut s, time, &[speaker(home()), guitarist(home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    assert_eq!(s.len(), 1);
}

/// Only a detection batch changes which aliases make shots: not the
/// frames in between with their ticks and tracker reports, not a pin,
/// not hiding, not going on air or leaving it.
#[test]
fn only_a_batch_changes_which_aliases_make_shots() {
    let mut s = player();
    for n in 1..STALE_LOOKS {
        look(&mut s, 2.0 + f64::from(n), &[speaker(home())]);
    }
    let before = said(&s, ONE);
    let mut time = 2.0 + f64::from(STALE_LOOKS - 1);
    for frame in 0..300 {
        time += 1.0 / 30.0;
        s.ingest_tracks(t(time), &[track(ONE, home())]);
        s.tick(t(time));
        s.set_pinned(ONE, frame % 3 == 0).unwrap();
        s.set_hidden(ONE, frame % 5 == 0).unwrap();
        let on_air = if frame % 7 == 0 {
            HashSet::from([ONE])
        } else {
            HashSet::new()
        };
        s.set_protected(&on_air);
        assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    }
    assert_eq!(said(&s, ONE), before);
    look(&mut s, time + 0.5, &[speaker(home())]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
}

/// The same calls give the same lists.
#[test]
fn the_same_calls_give_the_same_shot_queries() {
    let run = || {
        let mut s = store();
        let (a, b) = (person(0.3, 0.5), person(0.7, 0.5));
        let mut lists = Vec::new();
        // A small linear congruential generator: a fixed, varied script.
        let mut seed: u32 = 7;
        for n in 0..160u32 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let roll = (seed >> 16) % 8;
            let mut dets = vec![speaker(b)];
            if !(50..70).contains(&n) {
                dets.push(speaker(a));
                if roll < 5 {
                    dets.push(guitarist(a));
                }
            }
            if roll == 7 {
                dets.push(guitarist(b));
            }
            let events = look(&mut s, 0.5 * f64::from(n), &dets);
            let subjects: Vec<(SubjectId, Vec<QueryId>, Vec<QueryId>)> = s
                .records()
                .map(|r| {
                    let all = r.queries().cloned().collect();
                    (r.id(), all, r.shot_queries().cloned().collect())
                })
                .collect();
            lists.push((events, subjects));
        }
        lists
    };
    let first = run();
    assert_eq!(run(), first);
    // The script takes both roads: an alias that makes shots, and one
    // that holds for matching alone.
    let g = q("guitarist");
    let states = first.iter().flat_map(|(_, subjects)| subjects);
    assert!(states.clone().any(|(_, _, shot)| shot.contains(&g)));
    assert!(
        states
            .clone()
            .any(|(_, all, shot)| all.contains(&g) && !shot.contains(&g))
    );
}
