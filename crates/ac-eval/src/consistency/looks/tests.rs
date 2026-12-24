//! Placing looks, and the counts taken at a look: uncovered, doubled and
//! on nothing.

use super::*;
use crate::consistency::testkit::*;
use crate::consistency::{Found, score};
use crate::trace::TraceRecord;

/// One tick per element of `subjects`, from tick 1, each with a look that
/// found `found[i]` for [`PERSON`]: the counts of [`PERSON`].
fn run(ticks: Vec<(Vec<crate::trace::SubjectTrace>, Vec<Rect>)>) -> Tally {
    let mut trace = Vec::new();
    let mut looks = Vec::new();
    for (n, (subjects, found)) in (1..).zip(ticks) {
        trace.push(tick(n, subjects));
        looks.push(look(n, &found));
    }
    counts(&trace, &looks)
}

/// The tick `n` of a source that shows the frame of tick `frame`.
fn showing(n: u64, frame: u64, subjects: Vec<crate::trace::SubjectTrace>) -> TraceRecord {
    record(n, vec![source(CAM, Some(at(frame)), subjects)])
}

#[test]
fn a_look_is_judged_on_the_first_tick_that_shows_its_frame() {
    // A source at a third of the tick rate: each frame shows for three
    // ticks. The look at the first frame is answered on tick 2, while
    // that frame still shows, and makes the subject.
    let s = || vec![subject(1, person(0.3))];
    let trace = [
        showing(1, 1, vec![]),
        showing(2, 1, s()),
        showing(3, 1, s()),
        showing(4, 4, s()),
        showing(5, 4, s()),
    ];
    let looks = [look(1, &[person(0.3)]), look(4, &[person(0.3)])];
    let t = counts(&trace, &looks);
    assert_eq!((t.looks, t.detections), (2, 2));
    // Nobody could have covered it when the first frame arrived.
    assert_eq!(t.uncovered, 1);
}

#[test]
fn a_look_of_no_frame_of_the_trace_is_counted_and_left_out() {
    let s = || vec![subject(1, person(0.3))];
    let mut trace: Vec<TraceRecord> = (5..=8).map(|n| tick(n, s())).collect();
    // Before its first frame a source shows none.
    trace.insert(0, record(4, vec![source(CAM, None, vec![])]));
    let mut between = look(6, &[person(0.7)]);
    between.pts += Duration::from_millis(50);
    let looks = [
        look(2, &[person(0.7)]),
        look(6, &[person(0.3)]),
        look(20, &[person(0.7)]),
        between,
        look(4, &[person(0.7)]),
    ];
    let report = report(&trace, &looks);
    let cam = report.source(CAM).unwrap();
    assert_eq!((cam.total.looks, cam.total.looks_unplaced), (1, 4));
    let t = cam.query(PERSON).unwrap();
    assert_eq!((t.looks, t.looks_unplaced), (1, 4));
    // Only the placed look's box is a detection, and it is covered.
    assert_eq!((t.detections, t.uncovered, t.on_nothing), (1, 0, 0));
    assert_eq!(report.total.looks_unplaced, 4);
}

#[test]
fn a_look_of_a_source_the_trace_lacks_is_unplaced() {
    let trace = [tick(1, vec![subject(1, person(0.3))])];
    let looks = [
        look(1, &[person(0.3)]),
        look_on("side", at(1), &[PERSON], &[(PERSON, person(0.3))]),
    ];
    let report = report(&trace, &looks);
    let side = report.source("side").unwrap();
    assert_eq!(
        (side.ticks, side.total.looks, side.total.looks_unplaced),
        (0, 0, 1)
    );
    assert_eq!(side.query(PERSON).unwrap().looks_unplaced, 1);
    assert_eq!(report.source(CAM).unwrap().total.looks, 1);
    assert_eq!((report.total.looks, report.total.looks_unplaced), (1, 1));
}

#[test]
fn a_detection_is_uncovered_without_a_tracking_subject_of_its_query() {
    let subjects = vec![
        subject(1, person(0.30)),
        lost(subject(2, person(0.60))),
        subject_of("singer", 3, person(0.80)),
    ];
    let found = vec![
        person(0.30), // subject 1 is on it
        person(0.60), // only a lost subject holds a box there
        person(0.80), // only another prompt's subject is on it
        person(0.05), // nobody is
    ];
    let t = run(vec![(subjects, found)]);
    assert_eq!((t.looks, t.detections), (1, 4));
    assert_eq!((t.uncovered, t.uncovered_under_other), (3, 1));
    assert_eq!(t.coverage(), Some(0.25));
    assert_eq!(t.doubled, 0);
}

#[test]
fn a_subject_covers_at_an_overlap_of_three_tenths() {
    let s = || vec![subject(1, person(0.30))];
    // 0.05 aside: the boxes share half their width, an IoU of 1/3.
    assert_eq!(run(vec![(s(), vec![person(0.35)])]).uncovered, 0);
    // 0.06 aside: 0.04 / 0.16 = 0.25.
    assert_eq!(run(vec![(s(), vec![person(0.36)])]).uncovered, 1);
    // One subject covers every detection it is on.
    let t = run(vec![(s(), vec![person(0.27), person(0.33)])]);
    assert_eq!((t.detections, t.uncovered), (2, 0));
}

#[test]
fn narrow_things_are_covered_by_a_subject_near_them() {
    let s = || vec![subject(1, mic(0.500))];
    // Six thousandths aside the boxes overlap by a seventh.
    assert_eq!(run(vec![(s(), vec![mic(0.506)])]).uncovered, 0);
    // The next microphone, fifteen thousandths away, is not covered.
    assert_eq!(run(vec![(s(), vec![mic(0.515)])]).uncovered, 1);
    // With the rule off, overlap alone decides.
    let rules = Rules {
        narrow_width: 0.0,
        ..Rules::default()
    };
    let report = score(&[tick(1, s())], &[look(1, &[mic(0.506)])], &rules).unwrap();
    assert_eq!(report.total.uncovered, 1);
}

#[test]
fn a_second_subject_plainly_on_a_thing_is_one_too_many() {
    let two = |second: f64| vec![subject(1, person(0.30)), subject(2, person(second))];
    // 0.02 aside: 0.08 / 0.12, two thirds.
    let t = run(vec![(two(0.32), vec![person(0.30)])]);
    assert_eq!((t.doubled, t.uncovered), (1, 0));
    // 0.04 aside: 0.06 / 0.14 is under a half. It covers, and no more.
    let t = run(vec![(two(0.34), vec![person(0.30)])]);
    assert_eq!((t.doubled, t.uncovered), (0, 0));
    // Three subjects on one thing are two too many.
    let mut three = two(0.31);
    three.push(subject(3, person(0.29)));
    assert_eq!(run(vec![(three, vec![person(0.30)])]).doubled, 2);
    // A lost subject and another prompt's are no second number.
    let others = vec![
        subject(1, person(0.30)),
        lost(subject(2, person(0.30))),
        subject_of("singer", 3, person(0.30)),
    ];
    assert_eq!(run(vec![(others, vec![person(0.30)])]).doubled, 0);
    // Two things, each with its subject, are not doubled.
    let apart = vec![subject(1, person(0.30)), subject(2, person(0.50))];
    let t = run(vec![(apart, vec![person(0.30), person(0.50)])]);
    assert_eq!((t.doubled, t.uncovered), (0, 0));
    // No detections, nobody too many: those subjects are on nothing.
    let t = run(vec![(two(0.32), vec![])]);
    assert_eq!((t.doubled, t.on_nothing), (0, 2));
}

#[test]
fn people_who_cross_are_not_doubled() {
    // Two people passing each other: their boxes overlap by two thirds,
    // so each detection has both subjects on it, and each subject has a
    // detection of its own.
    let crossing = || vec![subject(1, person(0.30)), subject(2, person(0.32))];
    let both = vec![person(0.30), person(0.32)];
    let t = run(vec![(crossing(), both.clone())]);
    assert_eq!((t.detections, t.doubled, t.uncovered), (2, 0, 0));
    // A third subject on them is one too many.
    let mut three = crossing();
    three.push(subject(3, person(0.31)));
    assert_eq!(run(vec![(three, both)]).doubled, 1);
    // Where the detector gives the two of them one box, one of their
    // subjects is counted: the detector is taken to be right.
    assert_eq!(run(vec![(crossing(), vec![person(0.31)])]).doubled, 1);
    // The count does not depend on who is paired with whom: the first
    // subject is on the first box only, the third on the second only,
    // and the one between them on both. Whichever two are paired, one
    // is left.
    let row = vec![
        subject(1, person(0.27)),
        subject(2, person(0.32)),
        subject(3, person(0.37)),
    ];
    let t = run(vec![(row, vec![person(0.30), person(0.34)])]);
    assert_eq!((t.doubled, t.uncovered), (1, 0));
}

#[test]
fn two_subjects_near_one_narrow_thing_are_a_double() {
    let two = vec![subject(1, mic(0.500)), subject(2, mic(0.506))];
    assert_eq!(run(vec![(two, vec![mic(0.503)])]).doubled, 1);
    // Two microphones fifteen thousandths apart, one subject each.
    let apart = vec![subject(1, mic(0.500)), subject(2, mic(0.515))];
    let t = run(vec![(apart, vec![mic(0.500), mic(0.515)])]);
    assert_eq!((t.doubled, t.uncovered), (0, 0));
}

#[test]
fn a_subject_is_on_nothing_from_the_second_look_that_finds_nothing_near() {
    let s = || vec![subject(1, person(0.3))];
    let seen = || vec![person(0.3)];
    let ticks = vec![
        (s(), seen()), // on its thing
        (s(), vec![]), // missed once: the look before found it
        (s(), vec![]), // on nothing
        (s(), vec![]), // still
        (s(), seen()), // found again
        (s(), vec![]), // missed once
        (s(), vec![]), // on nothing, a second time
    ];
    let t = run(ticks.clone());
    assert_eq!(
        (t.on_nothing, t.on_nothing_episodes, t.on_nothing_longest),
        (3, 2, 2)
    );
    let t = run(ticks[..5].to_vec());
    assert_eq!(
        (t.on_nothing, t.on_nothing_episodes, t.on_nothing_longest),
        (2, 1, 2)
    );
    assert_eq!(run(ticks[..2].to_vec()).on_nothing, 0);
}

#[test]
fn the_first_look_has_no_look_before_it_to_stand_on() {
    let t = run(vec![(vec![subject(1, person(0.3))], vec![])]);
    assert_eq!(
        (t.on_nothing, t.on_nothing_episodes, t.on_nothing_longest),
        (1, 1, 1)
    );
    // Two subjects on nothing at one look are two episodes of one look.
    let two = vec![subject(1, person(0.1)), subject(2, person(0.6))];
    let t = run(vec![(two, vec![])]);
    assert_eq!(
        (t.on_nothing, t.on_nothing_episodes, t.on_nothing_longest),
        (2, 2, 1)
    );
}

#[test]
fn a_walker_missed_once_is_judged_by_where_they_were() {
    // Three widths a look. The look in the middle misses them: the box
    // of the look before is nowhere near the subject now, but it is
    // where the subject was then.
    let t = run(vec![
        (vec![subject(1, person(0.1))], vec![person(0.1)]),
        (vec![subject(1, person(0.4))], vec![]),
        (vec![subject(1, person(0.7))], vec![person(0.7)]),
    ]);
    assert_eq!(t.on_nothing, 0);
    // Missed twice running, they are counted, though they are there:
    // the detector is taken to be right.
    let t = run(vec![
        (vec![subject(1, person(0.1))], vec![person(0.1)]),
        (vec![subject(1, person(0.4))], vec![]),
        (vec![subject(1, person(0.7))], vec![]),
    ]);
    assert_eq!(t.on_nothing, 1);
}

#[test]
fn a_subject_made_from_the_look_before_stands_on_that_look() {
    let t = run(vec![
        (vec![], vec![person(0.3)]),
        // Admitted since; this look misses it.
        (vec![subject(1, person(0.3))], vec![]),
    ]);
    assert_eq!((t.uncovered, t.on_nothing), (1, 0));
    // A subject that was lost at the look before stands on it the same
    // way, by where it is now.
    let t = run(vec![
        (vec![lost(subject(1, person(0.3)))], vec![person(0.3)]),
        (vec![subject(1, person(0.3))], vec![]),
        (vec![subject(1, person(0.3))], vec![]),
    ]);
    assert_eq!(t.on_nothing, 1);
}

#[test]
fn an_episode_ends_when_the_subject_is_not_tracking_at_a_look() {
    let s = || subject(1, person(0.3));
    let t = run(vec![
        (vec![s()], vec![]),
        (vec![lost(s())], vec![]),
        (vec![s()], vec![]),
        (vec![], vec![]),
        (vec![s()], vec![]),
    ]);
    assert_eq!(
        (t.on_nothing, t.on_nothing_episodes, t.on_nothing_longest),
        (3, 3, 1)
    );
}

#[test]
fn a_subject_beside_its_thing_is_near_it() {
    // 0.08 aside: an IoU of 0.02 / 0.18. The thing is uncovered, and the
    // subject is not on nothing.
    let t = run(vec![
        (vec![subject(1, person(0.30))], vec![person(0.38)]),
        (vec![subject(1, person(0.30))], vec![person(0.38)]),
    ]);
    assert_eq!((t.uncovered, t.on_nothing), (2, 0));
    // Two widths away it is on nothing.
    let t = run(vec![(vec![subject(1, person(0.30))], vec![person(0.51)])]);
    assert_eq!((t.uncovered, t.on_nothing), (1, 1));
}

#[test]
fn a_look_says_nothing_about_a_query_it_did_not_look_for() {
    let subjects = vec![
        lost(subject(1, person(0.1))),
        subject_of("singer", 2, person(0.5)),
    ];
    let trace = [tick(1, subjects.clone()), tick(2, subjects)];
    let looks = [look(1, &[]), look(2, &[])];
    let report = report(&trace, &looks);
    let cam = report.source(CAM).unwrap();
    // The lost person is not on nothing; the singer was never looked for.
    let person = cam.query(PERSON).unwrap();
    assert_eq!((person.looks, person.on_nothing), (2, 0));
    let singer = cam.query("singer").unwrap();
    assert_eq!((singer.looks, singer.on_nothing, singer.created), (0, 0, 1));
    // Looked for, the singer is on nothing at both looks.
    let looks = [
        look_on(CAM, at(1), &[PERSON, "singer"], &[]),
        look_on(CAM, at(2), &["singer"], &[]),
    ];
    let report = self::report(&trace, &looks);
    let cam = report.source(CAM).unwrap();
    let singer = cam.query("singer").unwrap();
    assert_eq!(
        (singer.looks, singer.on_nothing, singer.on_nothing_longest),
        (2, 2, 2)
    );
    assert_eq!(cam.query(PERSON).unwrap().looks, 1);
    // The source's looks are counted once each.
    assert_eq!(cam.total.looks, 2);
    assert_eq!(cam.total.on_nothing_longest, 2);
}

#[test]
fn a_query_a_look_found_a_box_for_was_looked_for() {
    let trace = [tick(1, vec![])];
    let looks = [look_on(
        CAM,
        at(1),
        &[PERSON, "guitar"],
        &[("singer", person(0.3)), ("singer", person(0.6))],
    )];
    let report = report(&trace, &looks);
    let cam = report.source(CAM).unwrap();
    let names: Vec<&str> = cam.queries.iter().map(|q| q.query.0.as_str()).collect();
    assert_eq!(names, ["guitar", PERSON, "singer"]);
    assert_eq!(cam.query("guitar").unwrap().looks, 1);
    let singer = cam.query("singer").unwrap();
    assert_eq!(
        (singer.looks, singer.detections, singer.uncovered),
        (1, 2, 2)
    );
    assert_eq!((cam.total.looks, cam.total.detections), (1, 2));
}

#[test]
fn boxes_that_cannot_be_compared_are_ignored_and_counted() {
    let mut pass = look(
        1,
        &[
            Rect::new(f64::NAN, 0.3, 0.1, 0.4),
            Rect::new(0.3, 0.3, 0.0, 0.4),
            Rect::new(0.3, 0.3, 0.1, f64::INFINITY),
            person(0.3),
            person(0.6),
        ],
    );
    pass.found[4].score = f64::NAN;
    pass.found.push(Found {
        score: f64::NEG_INFINITY,
        ..pass.found[3].clone()
    });
    let t = counts(&[tick(1, vec![subject(1, person(0.3))])], &[pass]);
    assert_eq!((t.detections, t.detections_ignored), (1, 5));
    assert_eq!((t.uncovered, t.doubled, t.on_nothing), (0, 0, 0));
    // A subject whose box is no box covers nothing and is on nothing.
    let bad = subject(1, Rect::new(0.3, f64::NAN, 0.1, 0.4));
    let t = counts(&[tick(1, vec![bad])], &[look(1, &[person(0.3)])]);
    assert_eq!((t.uncovered, t.on_nothing), (1, 1));
}

#[test]
fn two_looks_of_one_frame_are_refused() {
    let looks = [
        look(1, &[]),
        look_on("side", at(1), &[PERSON], &[]),
        look(2, &[]),
        look(1, &[person(0.3)]),
    ];
    let err = by_source(&looks).unwrap_err();
    assert_eq!(
        err,
        ScoreError::LookTwice {
            first: 1,
            second: 4,
            id: CAM.into(),
            pts_ns: 100_000_000
        }
    );
    assert_eq!(
        err.to_string(),
        "looks 1 and 4 are both of the frame at 100000000 ns of source \"cam\""
    );
    assert_eq!(score(&[], &looks, &Rules::default()), Err(err));
    // The same frame time on two sources is two looks.
    let by = by_source(&looks[..3]).unwrap();
    assert_eq!(by[&SourceId(CAM.into())].len(), 2);
    assert_eq!(by[&SourceId("side".into())].len(), 1);
}

#[test]
fn looks_are_taken_in_the_order_of_their_frames_however_they_are_listed() {
    let s = || vec![subject(1, person(0.3))];
    let trace: Vec<TraceRecord> = (1..=4).map(|n| tick(n, s())).collect();
    // Found, missed, missed, missed: on nothing at the last two.
    let mut looks = vec![
        look(1, &[person(0.3)]),
        look(2, &[]),
        look(3, &[]),
        look(4, &[]),
    ];
    let in_order = counts(&trace, &looks);
    assert_eq!((in_order.on_nothing, in_order.on_nothing_longest), (2, 2));
    looks.reverse();
    assert_eq!(counts(&trace, &looks), in_order);
    looks.swap(0, 2);
    assert_eq!(counts(&trace, &looks), in_order);
}
