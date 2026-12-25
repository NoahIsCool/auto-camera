//! Placing looks, and the counts taken at a look: uncovered, doubled and
//! on nothing.

use super::*;
use crate::consistency::testkit::*;
use crate::consistency::{Found, Report, score};
use crate::trace::{Confidences, TraceRecord};

/// One tick per element of `ticks`, from tick 1, each with its subjects
/// and a look that found its boxes for [`PERSON`]: the counts of
/// [`PERSON`].
fn run(ticks: Vec<(Vec<SubjectTrace>, Vec<Rect>)>) -> Tally {
    let mut trace = Vec::new();
    let mut looks = Vec::new();
    for (n, (subjects, found)) in (1..).zip(ticks) {
        trace.push(tick(n, subjects));
        looks.push(look(n, &found));
    }
    counts(&trace, &looks)
}

/// One tick of [`seen`]: its subjects, and the boxes its look found, each
/// with its prompt.
type Shown<'a> = (Vec<SubjectTrace>, Vec<(&'a str, Rect)>);

/// One tick per element of `ticks`, from tick 1, each with its subjects
/// and a look for [`PERSON`] and [`SPEAKER`] that found its boxes, each
/// with its prompt: the report.
fn seen(ticks: Vec<Shown<'_>>) -> Report {
    let mut trace = Vec::new();
    let mut looks = Vec::new();
    for (n, (subjects, found)) in (1..).zip(ticks) {
        trace.push(tick(n, subjects));
        looks.push(look_on(CAM, at(n), &[PERSON, SPEAKER], &found));
    }
    report(&trace, &looks)
}

/// The total of [`CAM`] in `report`.
fn total(report: &Report) -> Tally {
    report.source(CAM).expect("the source is there").total
}

/// The tick `n` of a source that shows the frame of tick `frame`.
fn showing(n: u64, frame: u64, subjects: Vec<SubjectTrace>) -> TraceRecord {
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
    assert_eq!((t.looks, t.things), (2, 2));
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
    // Only the placed look's box is a thing, and it is covered.
    assert_eq!((t.things, t.uncovered, t.on_nothing), (1, 0, 0));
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
fn a_thing_is_uncovered_without_a_tracking_subject_of_any_prompt() {
    let subjects = vec![
        subject(1, person(0.30)),
        lost(subject(2, person(0.60))),
        subject_of("singer", 3, person(0.80)),
    ];
    let found = vec![
        person(0.30), // subject 1 is on it
        person(0.60), // only a lost subject holds a box there
        person(0.80), // a subject listed under another prompt is on it
        person(0.05), // nobody is
    ];
    let t = run(vec![(subjects, found)]);
    assert_eq!((t.looks, t.things), (1, 4));
    // The singer's subject covers the person it is on; what it does not
    // do is bear the box's own prompt.
    assert_eq!((t.uncovered, t.without_own_prompt), (2, 3));
    assert_eq!(t.doubled, 0);
}

#[test]
fn a_thing_two_prompts_box_is_covered_by_a_subject_of_either() {
    let both = |x: f64| vec![(PERSON, person(x)), (SPEAKER, person(x + 0.01))];
    // One person, boxed twice, with one subject listed as a person.
    let report = seen(vec![(vec![subject(1, person(0.30))], both(0.30))]);
    let (people, speakers) = (row(&report, PERSON), row(&report, SPEAKER));
    assert_eq!((people.things, speakers.things), (1, 1));
    assert_eq!((people.uncovered, speakers.uncovered), (0, 0));
    // The speaker's box has no subject of its own prompt, which is
    // reported and is no fault.
    assert_eq!(
        (people.without_own_prompt, speakers.without_own_prompt),
        (0, 1)
    );
    // The source has one thing, not two.
    let cam = total(&report);
    assert_eq!(
        (cam.things, cam.uncovered, cam.without_own_prompt),
        (1, 0, 1)
    );
    // Listed as a speaker instead, the subject covers the same.
    let report = seen(vec![(
        vec![subject_of(SPEAKER, 1, person(0.30))],
        both(0.30),
    )]);
    let (people, speakers) = (row(&report, PERSON), row(&report, SPEAKER));
    assert_eq!((people.uncovered, speakers.uncovered), (0, 0));
    assert_eq!(
        (people.without_own_prompt, speakers.without_own_prompt),
        (1, 0)
    );
    // A subject on one of the two boxes only (0.36 is a quarter over the
    // person's box and over a half over a speaker's box at 0.33) is on
    // the thing.
    let apart = vec![(PERSON, person(0.30)), (SPEAKER, person(0.33))];
    let report = seen(vec![(vec![subject(1, person(0.36))], apart)]);
    assert_eq!(total(&report).uncovered, 0);
}

#[test]
fn an_uncovered_thing_counts_once_for_the_source_and_in_each_prompts_row() {
    let found = vec![
        (PERSON, person(0.30)),
        (SPEAKER, person(0.31)),
        (PERSON, person(0.70)),
    ];
    // Nobody is on the person two prompts box; a subject is on the other.
    let report = seen(vec![(vec![subject(1, person(0.70))], found)]);
    let (people, speakers) = (row(&report, PERSON), row(&report, SPEAKER));
    assert_eq!((people.things, people.uncovered), (2, 1));
    assert_eq!((speakers.things, speakers.uncovered), (1, 1));
    assert_eq!(
        (people.without_own_prompt, speakers.without_own_prompt),
        (1, 1)
    );
    // Two things, one of them uncovered: not three and two.
    let cam = total(&report);
    assert_eq!(
        (cam.things, cam.uncovered, cam.without_own_prompt),
        (2, 1, 2)
    );
    assert_eq!((report.total.things, report.total.uncovered), (2, 1));
}

#[test]
fn a_subject_covers_at_an_overlap_of_three_tenths() {
    let s = || vec![subject(1, person(0.30))];
    // 0.05 aside: the boxes share half their width, an IoU of 1/3.
    assert_eq!(run(vec![(s(), vec![person(0.35)])]).uncovered, 0);
    // 0.06 aside: 0.04 / 0.16 = 0.25.
    assert_eq!(run(vec![(s(), vec![person(0.36)])]).uncovered, 1);
    // One subject covers every thing it is on.
    let t = run(vec![(s(), vec![person(0.27), person(0.33)])]);
    assert_eq!((t.things, t.uncovered), (2, 0));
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
    let none = Confidences::new();
    let report = score(&[tick(1, s())], &none, &[look(1, &[mic(0.506)])], &rules).unwrap();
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
    // A lost subject is no second number.
    let others = vec![subject(1, person(0.30)), lost(subject(2, person(0.30)))];
    assert_eq!(run(vec![(others, vec![person(0.30)])]).doubled, 0);
    // Two things, each with its subject, are not doubled.
    let apart = vec![subject(1, person(0.30)), subject(2, person(0.50))];
    let t = run(vec![(apart, vec![person(0.30), person(0.50)])]);
    assert_eq!((t.doubled, t.uncovered), (0, 0));
    // No things, nobody too many: those subjects are on nothing.
    let t = run(vec![(two(0.32), vec![])]);
    assert_eq!((t.doubled, t.on_nothing), (0, 2));
}

#[test]
fn a_second_subject_under_another_prompt_is_one_too_many_as_well() {
    // One person, boxed as a person and as a speaker, with a subject
    // listed under each: the thing has two numbers. The later one is the
    // one too many, in the row of its own prompt.
    let both = || vec![(PERSON, person(0.30)), (SPEAKER, person(0.31))];
    let two = vec![
        subject(3, person(0.30)),
        subject_of(SPEAKER, 7, person(0.31)),
    ];
    let report = seen(vec![(two, both())]);
    assert_eq!(row(&report, PERSON).doubled, 0);
    assert_eq!(row(&report, SPEAKER).doubled, 1);
    assert_eq!((total(&report).doubled, total(&report).uncovered), (1, 0));
    // The other way round it is the person's row that has it.
    let two = vec![
        subject_of(SPEAKER, 3, person(0.31)),
        subject(7, person(0.30)),
    ];
    let report = seen(vec![(two, both())]);
    assert_eq!(
        (row(&report, PERSON).doubled, row(&report, SPEAKER).doubled),
        (1, 0)
    );
    // The same where the look found the person under one prompt only.
    let two = vec![
        subject(3, person(0.30)),
        subject_of(SPEAKER, 7, person(0.31)),
    ];
    let report = seen(vec![(two, vec![(PERSON, person(0.30))])]);
    assert_eq!(total(&report).doubled, 1);
    // Two prompts whose boxes do not coincide (0.04 apart is under a
    // half) are two things, and each takes its subject.
    let apart = vec![(PERSON, person(0.30)), (SPEAKER, person(0.34))];
    let two = vec![
        subject(3, person(0.30)),
        subject_of(SPEAKER, 7, person(0.34)),
    ];
    let report = seen(vec![(two, apart)]);
    assert_eq!((total(&report).things, total(&report).doubled), (2, 0));
}

#[test]
fn people_who_cross_are_not_doubled() {
    // Two people passing each other: their boxes overlap by two thirds,
    // so each detection has both subjects on it, and each subject has a
    // detection of its own.
    let crossing = || vec![subject(1, person(0.30)), subject(2, person(0.32))];
    let both = vec![person(0.30), person(0.32)];
    let t = run(vec![(crossing(), both.clone())]);
    assert_eq!((t.things, t.doubled, t.uncovered), (2, 0, 0));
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
fn a_subject_stands_on_a_thing_of_another_prompt_that_is_on_it() {
    // Three looks find the person as a speaker only; their subject is
    // listed as a person, and is where they are.
    let s = || vec![subject(1, person(0.30))];
    let as_speaker = || vec![(SPEAKER, person(0.31))];
    let report = seen(vec![
        (s(), as_speaker()),
        (s(), as_speaker()),
        (s(), as_speaker()),
    ]);
    assert_eq!(row(&report, PERSON).on_nothing, 0);
    assert_eq!(total(&report).uncovered, 0);
    // A box of another prompt that is merely near holds nobody up: a
    // microphone inside the box of a person who has left.
    let beside = || vec![("mic", mic(0.33))];
    let report = seen(vec![(s(), beside()), (s(), beside())]);
    let people = row(&report, PERSON);
    assert_eq!(
        (
            people.on_nothing,
            people.on_nothing_episodes,
            people.on_nothing_longest
        ),
        (2, 1, 2)
    );
    // A box of the subject's own prompt that is near does (0.08 aside
    // is an overlap of a ninth).
    let near_by = || vec![(PERSON, person(0.38))];
    let report = seen(vec![(s(), near_by()), (s(), near_by())]);
    assert_eq!(row(&report, PERSON).on_nothing, 0);
    // The look before counts for another prompt's box too: found as a
    // speaker, then missed once.
    let report = seen(vec![(s(), as_speaker()), (s(), vec![]), (s(), vec![])]);
    assert_eq!(row(&report, PERSON).on_nothing, 1);
}

#[test]
fn a_subject_on_nothing_is_counted_in_the_row_of_its_own_prompt() {
    let two = || {
        vec![
            subject(1, person(0.10)),
            subject_of(SPEAKER, 2, person(0.60)),
        ]
    };
    let report = seen(vec![(two(), vec![]), (two(), vec![])]);
    let (people, speakers) = (row(&report, PERSON), row(&report, SPEAKER));
    assert_eq!((people.on_nothing, speakers.on_nothing), (2, 2));
    let cam = total(&report);
    // Two subjects for two looks: four, in two episodes of two looks.
    assert_eq!(
        (
            cam.on_nothing,
            cam.on_nothing_episodes,
            cam.on_nothing_longest
        ),
        (4, 2, 2)
    );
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
    assert_eq!((singer.looks, singer.things, singer.uncovered), (1, 2, 2));
    assert_eq!((cam.total.looks, cam.total.things), (1, 2));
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
    assert_eq!((t.things, t.boxes_ignored), (1, 5));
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
    let none = Confidences::new();
    assert_eq!(score(&[], &none, &looks, &Rules::default()), Err(err));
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

#[test]
fn a_subject_lost_at_the_look_before_is_not_asked_where_it_was_then() {
    let t = run(vec![
        (vec![lost(subject(1, person(0.3)))], vec![person(0.3)]),
        (vec![subject(1, person(0.8))], vec![person(0.3)]),
    ]);
    assert_eq!(t.on_nothing, 1);
}

#[test]
fn the_look_before_is_the_last_that_looked_for_the_prompt() {
    let s = || vec![subject(1, person(0.3))];
    let trace = vec![tick(1, s()), tick(2, s()), tick(3, s())];
    let looks = [
        look_on(CAM, at(1), &[PERSON], &[(PERSON, person(0.3))]),
        look_on(CAM, at(2), &[SPEAKER], &[]),
        look_on(CAM, at(3), &[PERSON], &[]),
    ];
    let scored = report(&trace, &looks);
    let row = scored.source(CAM).unwrap().query(PERSON).unwrap();
    assert_eq!(row.on_nothing, 0);
}
