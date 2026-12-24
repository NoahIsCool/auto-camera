//! Known apart ([`crate::associate::one_thing`]): two subjects that one
//! look found as two things stay two when the things stand overlapped
//! and a look boxes only one of them. The lost one comes back to its own
//! box beside the tracked one, whichever prompt's turn comes first; the
//! box stays the tracked one's where they may have walked there, where it
//! is not clearly more the lost one's, and where no look ever told the
//! two apart.
//!
//! Scenes run as in [`super::one_thing`], ten frames a second. The lost
//! subject has been lost for longer than re-identification reaches back:
//! it comes back by these rules or not at all.

use ac_core::{Rect, SubjectId, TrackState};

use super::one_thing::{lost, on_box, restarted, state, two_on_one};
use super::stayed_behind::{frame, run};
use crate::testkit::*;
use crate::{StoreEvent, SubjectStore};

/// Where the performer who stays stands.
fn stays() -> Rect {
    person(0.3, 0.5)
}

/// Where the other comes to stand: a third of a width beside the first,
/// their boxes overlapping by more than half.
fn beside() -> Rect {
    person(0.33, 0.5)
}

/// Where the other is first found, clear of the first.
fn far() -> Rect {
    person(0.6, 0.5)
}

/// A stage up to frame 20. Two performers are found apart on frames 0
/// and 10, one as `first` at [`stays`] and one as `second` at [`far`],
/// and the second then walks up to stand at `at`. Both trackers report
/// on every frame. Returns the store, the first's subject and the
/// second's.
fn met(first: &str, second: &str, at: Rect) -> (SubjectStore, SubjectId, SubjectId) {
    let mut s = store();
    let apart = [person_det(first, stays()), person_det(second, far())];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    let (kept, gone) = (on_box(&s, stays()), on_box(&s, far()));
    run(&mut s, 1..=10, |_| {
        vec![track(kept, stays()), track(gone, far())]
    });
    s.ingest_detections(frame(10), &apart);
    let comes = |n: u32| match n {
        20 => at,
        _ => person(
            far().x + (at.x - far().x) * f64::from(n - 10) / 10.0 + 0.05,
            0.5,
        ),
    };
    run(&mut s, 11..=20, |n| {
        vec![track(kept, stays()), track(gone, comes(n))]
    });
    (s, kept, gone)
}

/// [`met`], and on to frame 79. With `found`, the look about frame 20
/// finds the second performer at `at`, as `second`. From then on every
/// look finds the first alone, whose tracker holds [`stays`]. The
/// second's tracker reports `drifts` on frames 21 to 25, where that is a
/// box, and is silent from then on: its subject is lost within a second
/// and a half.
fn left_alone(
    (first, second): (&str, &str),
    at: Rect,
    found: bool,
    drifts: Option<Rect>,
) -> (SubjectStore, SubjectId, SubjectId) {
    let (mut s, kept, gone) = met(first, second, at);
    if found {
        let ev = s.ingest_detections(frame(20), &[person_det(second, at)]);
        assert!(ev.contains(&StoreEvent::Updated { id: gone }), "{ev:?}");
    }
    let ev = run(&mut s, 21..=35, |n| {
        let mut held = vec![track(kept, stays())];
        held.extend(drifts.filter(|_| n <= 25).map(|to| track(gone, to)));
        held
    });
    assert_eq!(lost(&ev), [gone]);
    for look in [30, 40, 50, 60, 70] {
        run(&mut s, look.max(36)..=look.max(35), |_| {
            vec![track(kept, stays())]
        });
        let ev = s.ingest_detections(frame(look), &[person_det(first, stays())]);
        assert!(
            created(&ev).is_empty() && recovered(&ev).is_empty(),
            "{ev:?}"
        );
        run(&mut s, (look + 1).max(36)..=look + 9, |_| {
            vec![track(kept, stays())]
        });
    }
    assert!(frame(80) - frame(35) > s.config().reidentify_within);
    assert_eq!(state(&s, gone), TrackState::Lost);
    (s, kept, gone)
}

/// The plain scene: [`left_alone`] with the second performer found at
/// [`beside`] and their tracker silent from frame 21.
fn overlapped(first: &str, second: &str) -> (SubjectStore, SubjectId, SubjectId) {
    left_alone((first, second), beside(), true, None)
}

/// What the look about frame 80 must leave when its box, at `at`, is the
/// second performer's: their subject `gone` back on them with its
/// tracker restarted, nobody new, and the first's subject `kept` where
/// it stands, which this look did not find.
fn assert_back(
    s: &SubjectStore,
    ev: &[StoreEvent],
    (kept, gone): (SubjectId, SubjectId),
    at: Rect,
) {
    assert_eq!(recovered(ev), [gone], "{ev:?}");
    assert_eq!(restarted(ev), [gone], "{ev:?}");
    assert!(created(ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(gone).unwrap().bbox, at);
    assert_eq!(s.get(kept).unwrap().bbox, stays());
    assert_eq!(s.record(kept).unwrap().motion.anchor, stays());
    assert_eq!(s.record(kept).unwrap().last_detected, frame(70));
}

/// What it must leave when the box is the first performer's after all:
/// their subject `kept` found by it, and `gone` lost as it was.
fn assert_taken(s: &SubjectStore, ev: &[StoreEvent], kept: SubjectId, gone: SubjectId) {
    assert!(recovered(ev).is_empty() && created(ev).is_empty(), "{ev:?}");
    assert!(ev.contains(&StoreEvent::Updated { id: kept }), "{ev:?}");
    assert_eq!(state(s, gone), TrackState::Lost);
    assert_eq!(s.record(kept).unwrap().last_detected, frame(80));
}

/// The fault the review of the eighth round built, with one prompt. Two
/// singers stand overlapped and the detector boxes one of them a look.
/// The tracked one is on the other's box by half or by two thirds, spoke
/// for it, and took it for good: two people, one subject. They were
/// found apart when they came, the box is where the lost one lies, and
/// the tracked one has not moved: it is the lost one's.
#[test]
fn a_lost_neighbour_comes_back_beside_a_tracked_one() {
    for at in [beside(), person(0.32, 0.5)] {
        let (mut s, kept, gone) = left_alone(("person", "person"), at, true, None);
        let overlap = stays().iou(&at);
        assert!(overlap >= s.config().reseed_iou && overlap < s.config().alias_iou);
        run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
        let ev = s.ingest_detections(frame(80), &[person_det("person", at)]);
        assert_back(&s, &ev, (kept, gone), at);
    }
}

/// The same with a prompt each, whichever prompt's turn comes first. The
/// tracked one's prompt came first once, they took the box in their
/// turn, and the second box, the same thing under the other prompt,
/// followed it.
#[test]
fn the_order_of_the_prompts_does_not_decide_whose_box_it_is() {
    for (first, second) in [("person", "singer"), ("singer", "person")] {
        let (mut s, kept, gone) = overlapped(first, second);
        run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
        let both = [person_det(first, beside()), person_det(second, beside())];
        let ev = s.ingest_detections(frame(80), &both);
        assert_back(&s, &ev, (kept, gone), beside());
        assert!(s.record(gone).unwrap().answers(&q(first)), "{first}");
        assert!(!s.record(kept).unwrap().answers(&q(second)), "{first}");
    }
}

/// The look boxes the second performer under the first one's prompt
/// alone, which their own subject has never answered. It is their box
/// all the same: nothing matches it, and aliasing gives it to the
/// subject that lies there.
#[test]
fn a_box_under_the_neighbours_prompt_alone_is_the_lost_ones_too() {
    let (mut s, kept, gone) = overlapped("person", "singer");
    assert!(!s.record(gone).unwrap().answers(&q("person")));
    run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
    let ev = s.ingest_detections(frame(80), &[person_det("person", beside())]);
    assert_back(&s, &ev, (kept, gone), beside());
    assert!(s.record(gone).unwrap().answers(&q("person")));
}

/// A lost subject lies in two places: where its tracker left it and
/// where the detector last found it. Here the second performer walked up
/// after the detector last found them, far off, and was lost beside the
/// first: the box where the tracker left them is theirs, under their own
/// prompt and under the first one's, which aliasing gives them.
#[test]
fn where_its_tracker_left_it_is_a_lost_subjects_place() {
    for second in ["person", "singer"] {
        let (mut s, kept, gone) = left_alone(("person", second), beside(), false, None);
        assert_eq!(s.record(gone).unwrap().motion.anchor, far());
        assert_eq!(s.get(gone).unwrap().bbox, beside());
        run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
        let ev = s.ingest_detections(frame(80), &[person_det("person", beside())]);
        assert_back(&s, &ev, (kept, gone), beside());
    }
}

/// And here their tracker slid off them after the detector found them
/// beside the first, and gave up a width and a half away: the box where
/// the detector last found them is theirs. With a prompt each, the first
/// one's turn comes before the lost subject has had its own.
#[test]
fn where_the_detector_last_found_it_is_a_lost_subjects_place() {
    let slid = person(0.48, 0.5);
    for (first, second) in [("person", "person"), ("person", "singer")] {
        let (mut s, kept, gone) = left_alone((first, second), beside(), true, Some(slid));
        assert_eq!(s.record(gone).unwrap().motion.anchor, beside());
        assert_eq!(s.get(gone).unwrap().bbox, slid);
        run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
        let mut look = vec![person_det(first, beside())];
        if first != second {
            look.push(person_det(second, beside()));
        }
        let ev = s.ingest_detections(frame(80), &look);
        assert_back(&s, &ev, (kept, gone), beside());
    }
}

/// Only a look tells two things apart. Here the same boxes come to the
/// same two subjects, but no look ever found the two together: the one
/// was lost before the other came. For all the store knows the lost one
/// is an older number of the person it tracks, and the box that person
/// is on by half stays theirs.
#[test]
fn subjects_no_look_found_together_are_not_kept_apart() {
    let mut s = store();
    let there = [person_det("singer", beside())];
    let gone = created(&s.ingest_detections(frame(0), &there))[0];
    run(&mut s, 1..=10, |_| vec![track(gone, beside())]);
    s.ingest_detections(frame(10), &there);
    let ev = run(&mut s, 11..=20, |_| Vec::new());
    assert_eq!(lost(&ev), [gone]);
    let here = [person_det("person", stays())];
    let kept = created(&s.ingest_detections(frame(20), &here))[0];
    for look in [30, 40, 50, 60, 70] {
        run(&mut s, look - 9..=look, |_| vec![track(kept, stays())]);
        let ev = s.ingest_detections(frame(look), &here);
        assert!(
            created(&ev).is_empty() && recovered(&ev).is_empty(),
            "{ev:?}"
        );
    }
    assert!(s.record(kept).unwrap().apart.is_empty());
    assert!(s.record(gone).unwrap().apart.is_empty());
    run(&mut s, 71..=80, |_| vec![track(kept, stays())]);
    let ev = s.ingest_detections(frame(80), &[person_det("person", beside())]);
    assert_taken(&s, &ev, kept, gone);
}

/// The tracked one has moved since the detector last found them, a sixth
/// of a width towards the place. Someone on their way there is who the
/// box may be, however exactly it lies on the lost subject: the walker
/// keeps it.
#[test]
fn the_box_is_the_tracked_ones_when_they_moved_since_they_were_found() {
    let (mut s, kept, gone) = overlapped("person", "person");
    let leans = person(0.315, 0.5);
    assert!(leans.iou(&stays()) <= s.config().alias_iou);
    // Clearly less on the box than the lost subject, which lies in it.
    assert!(1.0 > leans.iou(&beside()) + (1.0 - s.config().alias_iou));
    run(&mut s, 80..=80, |_| vec![track(kept, leans)]);
    let ev = s.ingest_detections(frame(80), &[person_det("person", beside())]);
    assert_taken(&s, &ev, kept, gone);
}

/// Whether the tracked one stood is asked on the look's frame. This
/// answer is half a second late, and they have set off the other way
/// since: on the frame it is about they stood where they were found, and
/// the box beside them is the lost one's.
#[test]
fn who_stood_is_asked_on_the_looks_frame() {
    let (mut s, kept, gone) = overlapped("person", "person");
    let off = |n: u32| person(0.3 - 0.015 * f64::from(n - 80), 0.5);
    assert_eq!(off(80), stays());
    assert!(off(85).iou(&stays()) < s.config().match_iou);
    run(&mut s, 80..=85, |n| vec![track(kept, off(n))]);
    let ev = s.ingest_detections(frame(80), &[person_det("person", beside())]);
    assert_eq!(recovered(&ev), [gone], "{ev:?}");
    assert_eq!(s.get(kept).unwrap().bbox, off(85));
    assert_eq!(s.record(kept).unwrap().last_detected, frame(70));
}

/// The box must be clearly more where the lost one lies than where the
/// tracked one stands, by what two boxes of one thing may differ. One
/// that lies between the two, nearer to the lost one, is cheaper for the
/// lost one by the cost of matching; it is still the box of the one the
/// detector finds on every look.
#[test]
fn a_box_between_the_two_is_the_tracked_ones() {
    let (mut s, kept, gone) = overlapped("person", "person");
    run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
    let between = person(0.32, 0.5);
    let (here, lies) = (between.iou(&stays()), between.iou(&beside()));
    let clearly = 1.0 - s.config().alias_iou;
    // Cheaper for the lost subject, its penalty included, and not
    // clearly its own.
    assert!(lies > here + 0.1 && lies < here + clearly, "{here} {lies}");
    let ev = s.ingest_detections(frame(80), &[person_det("person", between)]);
    assert_taken(&s, &ev, kept, gone);
}

/// How much the tracked one is on the box is asked of where their
/// tracker had them, as for everyone who speaks for a box. They have
/// leant a tenth of a width towards the lost one's place, which still
/// counts as standing, and the box is found another fifth on, a tenth
/// short of the place: they are on it by two thirds, and it is theirs.
/// Measured from where the detector last found them it would be the lost
/// one's.
#[test]
fn how_much_the_tracked_one_is_on_the_box_is_asked_of_their_tracker() {
    let lies_at = person(0.34, 0.5);
    let (mut s, kept, gone) = left_alone(("person", "person"), lies_at, true, None);
    let (leans, found) = (person(0.31, 0.5), person(0.33, 0.5));
    let clearly = 1.0 - s.config().alias_iou;
    assert!(leans.iou(&stays()) > s.config().alias_iou);
    let lies = found.iou(&lies_at);
    assert!(lies < found.iou(&leans) + clearly && lies > found.iou(&stays()) + clearly);
    run(&mut s, 80..=80, |_| vec![track(kept, leans)]);
    let ev = s.ingest_detections(frame(80), &[person_det("person", found)]);
    assert_taken(&s, &ev, kept, gone);
}

/// And how much they are on it is asked of their tracker alone, not of
/// where the detector last found them. Here they have leant away from
/// the lost one's place, a tenth of a width, which still counts as
/// standing. The box is less than half where their tracker has them and
/// two thirds where the lost one lies: it is the lost one's, though the
/// tracked one, last found nearer by, would be the cheaper match.
#[test]
fn a_tracked_one_who_leant_away_is_less_on_the_box() {
    let lies_at = person(0.35, 0.5);
    let (mut s, kept, gone) = left_alone(("person", "person"), lies_at, false, None);
    let (leans, found) = (person(0.29, 0.5), person(0.33, 0.5));
    let clearly = 1.0 - s.config().alias_iou;
    assert!(leans.iou(&stays()) > s.config().alias_iou);
    let lies = found.iou(&lies_at);
    assert!(lies > found.iou(&leans) + clearly && lies < found.iou(&stays()) + clearly);
    // Nobody speaks for the box: the tracked one is on less than half.
    assert!(found.iou(&leans) < s.config().reseed_iou);
    run(&mut s, 80..=80, |_| vec![track(kept, leans)]);
    let ev = s.ingest_detections(frame(80), &[person_det("person", found)]);
    assert_eq!(recovered(&ev), [gone], "{ev:?}");
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(gone).unwrap().bbox, found);
    assert_eq!(s.record(kept).unwrap().last_detected, frame(70));
}

/// The box must be the lost one's own beside everyone who speaks for it.
/// A third performer, found after the second was lost, has walked up to
/// the other side of the place and is on the box by half as well. No
/// look told them and the lost one apart, and they came walking: the box
/// may be theirs, and it is.
#[test]
fn the_box_is_a_lost_subjects_only_beside_everyone_who_speaks_for_it() {
    let (mut s, kept, gone) = overlapped("person", "person");
    let (came, other_side) = (person(0.5, 0.5), person(0.36, 0.5));
    let two = [person_det("person", stays()), person_det("person", came)];
    run(&mut s, 80..=80, |_| vec![track(kept, stays())]);
    let third = created(&s.ingest_detections(frame(80), &two))[0];
    run(&mut s, 81..=90, |_| {
        vec![track(kept, stays()), track(third, came)]
    });
    s.ingest_detections(frame(90), &two);
    let walks = |n: u32| person(0.5 - 0.014 * f64::from(n - 90), 0.5);
    assert_eq!(walks(100), other_side);
    run(&mut s, 91..=100, |n| {
        vec![track(kept, stays()), track(third, walks(n))]
    });
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert!(s.record(gone).unwrap().apart.contains(&kept));
    assert!(!s.record(gone).unwrap().apart.contains(&third));
    assert!(other_side.iou(&beside()) >= s.config().reseed_iou);
    let ev = s.ingest_detections(frame(100), &[person_det("person", beside())]);
    assert!(
        recovered(&ev).is_empty() && created(&ev).is_empty(),
        "{ev:?}"
    );
    assert_eq!(state(&s, gone), TrackState::Lost);
    assert_eq!(s.record(third).unwrap().last_detected, frame(100));
    assert_eq!(s.record(kept).unwrap().last_detected, frame(90));
}

/// Both subjects are lost, and the look boxes the second performer under
/// a prompt each. The first one's prompt may have its turn first, and
/// their lost subject overlaps the box enough for a match: it is left
/// for the subject that lies in it, or the first would wake on the
/// second performer.
#[test]
fn of_two_lost_subjects_the_one_that_lies_there_comes_back() {
    for (first, second) in [("person", "singer"), ("singer", "person")] {
        let (mut s, kept, gone) = overlapped(first, second);
        let ev = run(&mut s, 80..=89, |_| Vec::new());
        assert_eq!(lost(&ev), [kept]);
        let both = [person_det(first, beside()), person_det(second, beside())];
        let ev = s.ingest_detections(frame(90), &both);
        assert_eq!(recovered(&ev), [gone], "{first}: {ev:?}");
        assert!(created(&ev).is_empty(), "{first}: {ev:?}");
        assert_eq!(state(&s, kept), TrackState::Lost, "{first}");
        assert_eq!(s.get(kept).unwrap().bbox, stays(), "{first}");
    }
}

/// Where both are lost and the box is neither's own beside the other,
/// the cost of matching decides, and a lost subject counts for where the
/// detector last found it. The look boxes that very place of the first,
/// whose tracker had slid a third of a width off before it went silent.
/// The second had walked up to within a tenth of a width of the place,
/// last found far off: nearer by its last box, and not clearly more on
/// the box than the first, which comes back.
#[test]
fn a_lost_subject_counts_for_where_the_detector_last_found_it() {
    let mut s = store();
    let apart = [person_det("person", stays()), person_det("person", far())];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    let (found, walked) = (on_box(&s, stays()), on_box(&s, far()));
    run(&mut s, 1..=10, |_| {
        vec![track(found, stays()), track(walked, far())]
    });
    s.ingest_detections(frame(10), &apart);
    let slides = |n: u32| person(0.3 + 0.0029 * f64::from(n - 10), 0.5);
    let walks = |n: u32| person(0.6 - 0.0292 * f64::from(n - 10), 0.5);
    run(&mut s, 11..=20, |n| {
        vec![track(found, slides(n)), track(walked, walks(n))]
    });
    let ev = run(&mut s, 21..=35, |_| Vec::new());
    assert_eq!(lost(&ev).len(), 2, "{ev:?}");
    let clearly = 1.0 - s.config().alias_iou;
    let (slid, came) = (stays().iou(&slides(20)), stays().iou(&walks(20)));
    // The second is nearer by its last box, clearly so, and still not
    // clearly more on the box than the first was when it was found.
    assert!(
        came > slid + clearly && came + clearly > 1.0,
        "{slid} {came}"
    );
    let ev = s.ingest_detections(frame(40), &[person_det("person", stays())]);
    assert_eq!(recovered(&ev), [found], "{ev:?}");
    assert!(created(&ev).is_empty(), "{ev:?}");
    assert_eq!(state(&s, walked), TrackState::Lost);
}

/// While both are tracked, the box is theirs who is most on it. The
/// first is on the second's box by half, as much as speaking for a box
/// takes, and their prompt's turn may come first: they are not offered
/// the box, which goes to the subject that is on all of it, under both
/// prompts.
#[test]
fn a_box_is_theirs_who_is_most_on_it() {
    for (first, second) in [("person", "singer"), ("singer", "person")] {
        let (mut s, kept, gone) = met(first, second, beside());
        let both = [person_det(first, beside()), person_det(second, beside())];
        let ev = s.ingest_detections(frame(20), &both);
        assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
        assert_eq!(s.record(gone).unwrap().last_detected, frame(20));
        assert_eq!(s.record(kept).unwrap().last_detected, frame(10));
        assert_eq!(s.record(kept).unwrap().motion.anchor, stays());
        assert!(s.record(gone).unwrap().answers(&q(first)), "{first}");
        assert!(!s.record(kept).unwrap().answers(&q(second)), "{first}");
    }
}

/// That holds for subjects no look ever told apart, too. These two were
/// found overlapped by half from the start, under a prompt each, which
/// one thing boxed twice would look like. A look boxes the second one's
/// place under the first one's prompt alone: the first is on the box by
/// half and the second is on all of it, so it is the second seen under
/// that prompt, and the first stays where it stands.
#[test]
fn the_one_most_on_a_box_has_it_though_no_look_told_them_apart() {
    let mut s = store();
    let both = [
        person_det("person", stays()),
        person_det("singer", beside()),
    ];
    assert_eq!(created(&s.ingest_detections(frame(0), &both)).len(), 2);
    let (first, second) = (on_box(&s, stays()), on_box(&s, beside()));
    let held = |_| vec![track(first, stays()), track(second, beside())];
    run(&mut s, 1..=10, held);
    s.ingest_detections(frame(10), &both);
    run(&mut s, 11..=20, held);
    assert!(s.record(first).unwrap().apart.is_empty());
    let ev = s.ingest_detections(frame(20), &[person_det("person", beside())]);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(second).unwrap().last_detected, frame(20));
    assert!(s.record(second).unwrap().answers(&q("person")));
    assert_eq!(s.record(first).unwrap().last_detected, frame(10));
    assert_eq!(s.record(first).unwrap().motion.anchor, stays());
    assert_eq!(s.record(second).unwrap().shadowed_since, None);
}

/// Two subjects that are on a box about equally both speak for it: by
/// less than two boxes of one thing may differ, neither stands beside
/// it. These are two old numbers of one performer, a prompt each, and
/// the box lies between them, a little nearer to the second. The first
/// prompt's subject takes it in its turn as before, and the second box
/// follows.
#[test]
fn subjects_about_equally_on_a_box_both_speak_for_it() {
    let mut s = two_on_one(true);
    let (one, two) = (SubjectId(1), SubjectId(2));
    let found = person(0.325, 0.5);
    let on = |id: SubjectId| s.get(id).unwrap().bbox.iou(&found);
    let (agree, clearly) = (s.config().reseed_iou, 1.0 - s.config().alias_iou);
    assert!(on(one) >= agree && on(two) > on(one) && on(two) < on(one) + clearly);
    run(&mut s, 30..=30, |_| {
        vec![track(one, person(0.3, 0.5)), track(two, person(0.34, 0.5))]
    });
    let both = [person_det("person", found), person_det("speaker", found)];
    let ev = s.ingest_detections(frame(30), &both);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(one).unwrap().last_detected, frame(30));
    assert_eq!(s.record(two).unwrap().last_detected, frame(20));
    assert!(s.record(one).unwrap().answers(&q("speaker")));
}

/// What a look boxes under a second prompt on a performer whose subject
/// it then finds under the first is that subject's. A neighbour whose
/// prompt's turn comes before overlaps the box enough for a match, took
/// it, and jumped onto the performer; the performer's own subject, with
/// nothing left to find it, was lost as the neighbour's shadow.
#[test]
fn a_neighbour_whose_prompt_comes_first_does_not_take_a_performers_box() {
    let mut s = store();
    let (a, b) = (person(0.3, 0.5), person(0.35, 0.5));
    assert!(a.iou(&b) >= s.config().match_iou);
    let apart = [person_det("speaker", a), person_det("person", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    let (performer, neighbour) = (on_box(&s, a), on_box(&s, b));
    let held = |_| vec![track(performer, a), track(neighbour, b)];
    run(&mut s, 1..=10, held);
    s.ingest_detections(frame(10), &apart);
    run(&mut s, 11..=20, held);
    // This look finds the performer under both prompts and misses the
    // neighbour, whose prompt "person" has its turn first.
    let both = [person_det("person", a), person_det("speaker", a)];
    let ev = s.ingest_detections(frame(20), &both);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.get(neighbour).unwrap().bbox, b);
    assert_eq!(s.record(neighbour).unwrap().last_detected, frame(10));
    assert_eq!(s.record(performer).unwrap().last_detected, frame(20));
    assert!(s.record(performer).unwrap().answers(&q("person")));
}

/// A subject that the detector last found right where a box is keeps
/// its claim to it, though another speaks for the box. The performer's
/// tracker slid off them, and a neighbour's tracker let go of the
/// neighbour and sits on the performer: the neighbour's subject speaks
/// for the performer's box and has no part in its prompt's turn. The
/// performer's own subject takes it and is restarted on them, and the
/// intruder is its shadow.
#[test]
fn the_subject_last_found_there_takes_its_box_from_an_intruder() {
    let mut s = store();
    let (a, b) = (person(0.3, 0.5), person(0.6, 0.5));
    let apart = [person_det("speaker", a), person_det("person", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    let (own, intruder) = (on_box(&s, a), on_box(&s, b));
    run(&mut s, 1..=10, |_| vec![track(own, a), track(intruder, b)]);
    s.ingest_detections(frame(10), &apart);
    let slid = |n: u32| person(0.3 + 0.004 * f64::from(n - 10), 0.5);
    run(&mut s, 11..=20, |n| {
        vec![track(own, slid(n)), track(intruder, a)]
    });
    let on = slid(20).iou(&a);
    assert!(on >= s.config().match_iou && on < s.config().reseed_iou);
    let ev = s.ingest_detections(frame(20), &[person_det("speaker", a)]);
    assert_eq!(restarted(&ev), [own], "{ev:?}");
    assert_eq!(s.record(own).unwrap().last_detected, frame(20));
    assert_eq!(s.record(intruder).unwrap().last_detected, frame(10));
    assert!(!s.record(intruder).unwrap().answers(&q("speaker")));
    assert_eq!(s.record(intruder).unwrap().shadowed_since, Some(frame(20)));
}

/// And it keeps it from a tracked subject that is clearly more on the
/// box. A box is left for a lost subject only: a tracked one speaks for
/// itself, and what it speaks for under another's prompt is not kept
/// from the subject that prompt found right there a look ago. Here the
/// performer stood, their tracker leaning a tenth of a width one way,
/// and the look finds them a tenth of a width the other way, exactly
/// where the intruder's tracker sits.
#[test]
fn the_subject_last_found_there_keeps_its_box_from_one_more_on_it() {
    let mut s = store();
    let (a, b) = (person(0.3, 0.5), person(0.6, 0.5));
    let apart = [person_det("speaker", a), person_det("person", b)];
    assert_eq!(created(&s.ingest_detections(frame(0), &apart)).len(), 2);
    let (own, intruder) = (on_box(&s, a), on_box(&s, b));
    run(&mut s, 1..=10, |_| vec![track(own, a), track(intruder, b)]);
    s.ingest_detections(frame(10), &apart);
    let (leans, found) = (person(0.31, 0.5), person(0.29, 0.5));
    run(&mut s, 11..=20, |_| {
        vec![track(own, leans), track(intruder, found)]
    });
    let (alias_iou, clearly) = (s.config().alias_iou, 1.0 - s.config().alias_iou);
    assert!(leans.iou(&a) > alias_iou && found.iou(&a) > alias_iou);
    assert!(1.0 > found.iou(&leans) + clearly);
    assert!(s.record(intruder).unwrap().apart.contains(&own));
    let ev = s.ingest_detections(frame(20), &[person_det("speaker", found)]);
    assert!(restarted(&ev).is_empty() && lost(&ev).is_empty(), "{ev:?}");
    assert_eq!(s.record(own).unwrap().last_detected, frame(20));
    assert_eq!(s.record(intruder).unwrap().last_detected, frame(10));
    assert!(!s.record(intruder).unwrap().answers(&q("speaker")));
    assert_eq!(s.record(intruder).unwrap().shadowed_since, Some(frame(20)));
}

/// What a look tells apart: two subjects it gives a box each, of one
/// prompt, or of two prompts when the boxes overlap by less than a match
/// asks for. Two prompts on boxes that overlap by more may be one thing
/// boxed twice, and say nothing.
#[test]
fn a_look_tells_apart_what_it_boxes_as_two() {
    let apart = |s: &SubjectStore, id: SubjectId| -> Vec<SubjectId> {
        s.record(id).unwrap().apart.iter().copied().collect()
    };
    let a = person(0.3, 0.5);
    for (prompts, b, known) in [
        (("person", "person"), person(0.35, 0.5), true),
        (("person", "singer"), person(0.35, 0.5), false),
        (("person", "singer"), person(0.36, 0.5), true),
    ] {
        let mut s = store();
        let overlap = a.iou(&b);
        assert_eq!(overlap < s.config().match_iou, b.x > 0.305, "{overlap}");
        let look = [person_det(prompts.0, a), person_det(prompts.1, b)];
        assert_eq!(created(&s.ingest_detections(frame(0), &look)).len(), 2);
        let (one, two) = (on_box(&s, a), on_box(&s, b));
        let (of_one, of_two) = if known {
            (vec![two], vec![one])
        } else {
            (Vec::new(), Vec::new())
        };
        assert_eq!(apart(&s, one), of_one, "{prompts:?} {overlap}");
        assert_eq!(apart(&s, two), of_two, "{prompts:?} {overlap}");
        // A look that finds the two again says the same as the one that
        // made them.
        run(&mut s, 1..=10, |_| vec![track(one, a), track(two, b)]);
        let ev = s.ingest_detections(frame(10), &look);
        assert!(created(&ev).is_empty(), "{ev:?}");
        assert_eq!(apart(&s, one), of_one, "{prompts:?} {overlap}");
        assert_eq!(apart(&s, two), of_two, "{prompts:?} {overlap}");
    }
}

/// A subject that is retired is forgotten by those it was apart from:
/// the set names live subjects only, and stays as small as the store.
#[test]
fn a_retired_subject_is_apart_from_no_one() {
    let mut s = store();
    let look = [
        person_det("person", stays()),
        person_det("singer", far()),
        person_det("person", person(0.8, 0.5)),
    ];
    assert_eq!(created(&s.ingest_detections(frame(0), &look)).len(), 3);
    let (one, two) = (on_box(&s, stays()), on_box(&s, far()));
    let three = on_box(&s, person(0.8, 0.5));
    assert!(s.record(one).unwrap().apart.contains(&two));
    let ev = s.remove_query(&q("singer"));
    assert_eq!(retired(&ev), [two]);
    let left: Vec<SubjectId> = s.record(one).unwrap().apart.iter().copied().collect();
    assert_eq!(left, [three]);
    assert!(!s.record(three).unwrap().apart.contains(&two));
}
