//! Promotion and removal: when the operator removes a subject's primary
//! query, the looks choose the alias that takes its place, and one that
//! is stale, or whose claim has lapsed, never does; removing an alias's
//! query forgets what the looks said of it and of nothing else.

use super::*;
use crate::RetireReason;

/// The singer prompt's box of the person at `bbox`.
fn singer(bbox: Rect) -> Detection {
    det("singer", bbox)
}

/// The aliases of subject `id`, by name, sorted.
fn aliases(s: &SubjectStore, id: SubjectId) -> Vec<&str> {
    let rec = s.record(id).expect("live subject");
    rec.aliases.iter().map(|query| query.0.as_str()).collect()
}

/// When the next look of [`put_down`]'s store is due, in seconds.
const NEXT: f64 = 3.0 + STALE_LOOKS as f64;

/// [`player`] after 120 more looks, from 3 s on, that found the speaker
/// without the guitar: the alias is stale. The next look is at [`NEXT`].
fn put_down() -> SubjectStore {
    let mut s = player();
    for n in 0..STALE_LOOKS {
        look(&mut s, 3.0 + f64::from(n), &[speaker(home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker"]);
    assert_eq!(aliases(&s, ONE), ["guitarist"]);
    s
}

/// The primary query makes shots whatever the looks said, so an alias
/// that one stray box made must not take its place while another has
/// earned its shots, though the stray one sorts first.
#[test]
fn an_alias_that_makes_shots_is_promoted_before_a_stray_one() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    for time in [1.0, 2.0] {
        look(&mut s, time, &[speaker(home()), singer(home())]);
    }
    let stray = [speaker(home()), singer(home()), guitarist(home())];
    look(&mut s, 3.0, &stray);
    assert_eq!(aliases(&s, ONE), ["guitarist", "singer"]);
    assert_eq!(shots(&s, ONE), ["speaker", "singer"]);
    let stray_looks = said(&s, ONE).seen[&q("guitarist")];
    let events = s.remove_query(&q("speaker"));
    assert_eq!(events, vec![StoreEvent::QueriesChanged { id: ONE }]);
    let rec = s.record(ONE).unwrap();
    assert_eq!(rec.subject.query, q("singer"));
    // The scores it held were the removed query's.
    assert_eq!(rec.primary_score(), None);
    assert_eq!(aliases(&s, ONE), ["guitarist"]);
    assert_eq!(shots(&s, ONE), ["singer"]);
    // The looks keep nothing about a primary query, and the stray alias
    // is where it was: found once, and one more look makes its shots.
    let looks = said(&s, ONE);
    assert_eq!(looks.seen.keys().collect::<Vec<_>>(), [&q("guitarist")]);
    assert_eq!(looks.seen[&q("guitarist")], stray_looks);
    look(&mut s, 4.0, &[singer(home()), guitarist(home())]);
    assert_eq!(shots(&s, ONE), ["singer", "guitarist"]);
    assert_eq!(s.len(), 1);
}

/// Of several aliases that make shots, the first in sorted order is
/// promoted, whichever was found first.
#[test]
fn of_the_aliases_that_make_shots_the_first_in_sorted_order_is_promoted() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    for time in [1.0, 2.0] {
        look(&mut s, time, &[speaker(home()), det("bass", home())]);
    }
    for time in [3.0, 4.0] {
        let all = [speaker(home()), det("bass", home()), det("alto", home())];
        look(&mut s, time, &all);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "alto", "bass"]);
    s.remove_query(&q("speaker"));
    assert_eq!(s.record(ONE).unwrap().subject.query, q("alto"));
    assert_eq!(shots(&s, ONE), ["alto", "bass"]);
}

/// An alias that makes shots is promoted for as long as it keeps them:
/// 119 looks after the last that found it, the guitarist prompt takes
/// over the speaker who put the guitar down.
#[test]
fn an_alias_that_keeps_its_shots_is_promoted_long_after_it_was_found() {
    let mut s = player();
    for n in 1..STALE_LOOKS {
        look(&mut s, 2.0 + f64::from(n), &[speaker(home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
    let events = s.remove_query(&q("speaker"));
    assert_eq!(events, vec![StoreEvent::QueriesChanged { id: ONE }]);
    assert_eq!(s.record(ONE).unwrap().subject.query, q("guitarist"));
    assert_eq!(shots(&s, ONE), ["guitarist"]);
}

/// With no alias that makes shots, one that a look found a moment ago is
/// promoted: its prompt may be about to earn its shots, and the subject
/// would otherwise be retired and admitted again under a new number. As
/// the primary query it makes shots at once. On air it is the same.
#[test]
fn an_alias_found_a_moment_ago_is_promoted_for_want_of_a_better() {
    for on_air in [false, true] {
        let mut s = store();
        look(&mut s, 0.0, &[speaker(home())]);
        look(&mut s, 1.0, &[speaker(home()), guitarist(home())]);
        // Seven looks without it: its claim stands.
        for n in 1..EARN_WITHIN {
            look(&mut s, 1.0 + f64::from(n), &[speaker(home())]);
        }
        assert_eq!(shots(&s, ONE), ["speaker"]);
        if on_air {
            s.set_protected(&HashSet::from([ONE]));
        }
        let events = s.remove_query(&q("speaker"));
        assert_eq!(events, vec![StoreEvent::QueriesChanged { id: ONE }]);
        let rec = s.record(ONE).unwrap();
        assert_eq!(rec.subject.query, q("guitarist"));
        assert!(!rec.orphaned && rec.aliases.is_empty());
        assert_eq!(shots(&s, ONE), ["guitarist"]);
        assert!(said(&s, ONE).seen.is_empty());
    }
}

/// An alias that one look found, eight looks ago or more, is never
/// promoted: its claim has lapsed, however far it is from the 120 looks
/// that end an alias's shots. So is one that a late result made as long
/// ago and no look has found. The subject goes with its query.
#[test]
fn an_alias_whose_claim_has_lapsed_is_never_promoted() {
    for by_a_look in [true, false] {
        let mut s = store();
        look(&mut s, 0.0, &[speaker(home())]);
        look(&mut s, 1.0, &[speaker(home())]);
        if by_a_look {
            look(&mut s, 2.0, &[speaker(home()), guitarist(home())]);
        } else {
            s.ingest_detections(t(0.5), &[guitarist(home())]);
            look(&mut s, 2.0, &[speaker(home())]);
        }
        assert_eq!(aliases(&s, ONE), ["guitarist"]);
        // By a look: found by the look at 2 s, and eight without it. By
        // a late result: made after the look at 1 s, and eight since.
        let without = EARN_WITHIN - u32::from(!by_a_look);
        for n in 0..without {
            look(&mut s, 3.0 + f64::from(n), &[speaker(home())]);
        }
        let events = s.remove_query(&q("speaker"));
        let retired = StoreEvent::Retired {
            id: ONE,
            reason: RetireReason::QueryRemoved,
        };
        assert!(events.contains(&retired), "{by_a_look}: {events:?}");
        assert!(s.is_empty());
    }
}

/// A stale alias is never promoted: its prompt has stopped finding the
/// subject, so the subject was matched by the removed query alone, and
/// goes with it, pinned or not. What the other prompt finds there later
/// is a new subject.
#[test]
fn a_stale_alias_is_never_promoted() {
    for pinned in [false, true] {
        let mut s = put_down();
        s.set_pinned(ONE, pinned).unwrap();
        let events = s.remove_query(&q("speaker"));
        assert_eq!(
            events,
            vec![
                StoreEvent::NeedsTrackerStop { id: ONE },
                StoreEvent::Retired {
                    id: ONE,
                    reason: RetireReason::QueryRemoved
                },
            ]
        );
        assert!(s.is_empty());
        let events = look(&mut s, NEXT, &[guitarist(home())]);
        assert_eq!(created(&events), vec![TWO]);
        assert_eq!(shots(&s, TWO), ["guitarist"]);
    }
}

/// On air, a subject whose only alias is stale becomes an orphan, like
/// one without an alias: it keeps its removed query and its aliases as
/// they are, and is retired when it leaves the air.
#[test]
fn a_stale_alias_leaves_a_subject_on_air_an_orphan() {
    let mut s = put_down();
    s.set_protected(&HashSet::from([ONE]));
    assert!(s.remove_query(&q("speaker")).is_empty());
    let rec = s.record(ONE).unwrap();
    assert!(rec.orphaned && rec.tracker_running);
    assert_eq!(rec.subject.query, q("speaker"));
    assert_eq!(aliases(&s, ONE), ["guitarist"]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    // An orphan matches nothing: the guitarist's box there is a new
    // subject, and the orphan's alias stays stale.
    let events = look(&mut s, NEXT - 0.5, &[guitarist(home())]);
    assert_eq!(created(&events), vec![TWO]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    s.set_protected(&HashSet::new());
    let events = s.tick(t(NEXT - 0.4));
    assert_eq!(
        events,
        vec![
            StoreEvent::NeedsTrackerStop { id: ONE },
            StoreEvent::Retired {
                id: ONE,
                reason: RetireReason::QueryRemoved
            },
        ]
    );
}

/// A stale alias is passed over for one found a moment ago, though the
/// stale one sorts first and once made shots; it stays an alias, stale.
#[test]
fn a_stale_alias_is_passed_over_for_one_found_a_moment_ago() {
    let mut s = store();
    look(&mut s, 0.0, &[speaker(home())]);
    for time in [1.0, 2.0] {
        look(&mut s, time, &[speaker(home()), det("alto", home())]);
    }
    assert_eq!(shots(&s, ONE), ["speaker", "alto"]);
    for n in 0..STALE_LOOKS {
        look(&mut s, 3.0 + f64::from(n), &[speaker(home())]);
    }
    look(&mut s, NEXT, &[speaker(home()), det("bass", home())]);
    assert_eq!(aliases(&s, ONE), ["alto", "bass"]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    s.remove_query(&q("speaker"));
    assert_eq!(s.record(ONE).unwrap().subject.query, q("bass"));
    assert_eq!(aliases(&s, ONE), ["alto"]);
    assert_eq!(shots(&s, ONE), ["bass"]);
    assert!(said(&s, ONE).has_lapsed(&q("alto")));
}

/// Removing an alias's query takes its shots at once and forgets what
/// the looks said of it: a prompt added again under the same name starts
/// over, with two looks.
#[test]
fn removing_an_alias_s_query_forgets_what_the_looks_said_of_it() {
    let mut s = player();
    let events = s.remove_query(&q("guitarist"));
    assert_eq!(events, vec![StoreEvent::QueriesChanged { id: ONE }]);
    assert_eq!(shots(&s, ONE), ["speaker"]);
    assert!(aliases(&s, ONE).is_empty() && said(&s, ONE).seen.is_empty());
    // Removing it again, or a query nobody answers, changes nothing.
    assert!(s.remove_query(&q("guitarist")).is_empty());
    assert!(s.remove_query(&q("drums")).is_empty());
    let both = [speaker(home()), guitarist(home())];
    let events = look(&mut s, 3.0, &both);
    assert!(events.contains(&StoreEvent::QueriesChanged { id: ONE }));
    assert_eq!(shots(&s, ONE), ["speaker"]);
    look(&mut s, 4.0, &both);
    assert_eq!(shots(&s, ONE), ["speaker", "guitarist"]);
}

/// Removing one alias's query leaves what the looks said of the others.
#[test]
fn removing_a_query_leaves_the_other_aliases_as_they_were() {
    let mut s = player();
    look(&mut s, 3.0, &[speaker(home()), singer(home())]);
    let (guitar, song) = (q("guitarist"), q("singer"));
    let before = said(&s, ONE);
    s.remove_query(&guitar);
    let after = said(&s, ONE);
    assert_eq!(after.seen.keys().collect::<Vec<_>>(), [&song]);
    assert_eq!(after.seen[&song], before.seen[&song]);
    assert_eq!(
        (after.newest, after.counted),
        (before.newest, before.counted)
    );
    assert_eq!(shots(&s, ONE), ["speaker"]);
    look(&mut s, 4.0, &[speaker(home()), singer(home())]);
    assert_eq!(shots(&s, ONE), ["speaker", "singer"]);
}
