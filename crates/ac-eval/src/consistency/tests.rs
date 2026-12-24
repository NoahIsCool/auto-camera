//! The scorer as a whole: a run with one of each fault, and the runs with
//! nothing in them. What must hold on any run is checked on generated
//! ones in [`generated`].

use super::testkit::*;
use super::*;
use crate::trace::SubjectTrace;

mod generated;

#[test]
fn a_run_with_one_of_each_fault_counts_each_once() {
    // One person stands at 0.30 and is found there at all eight looks,
    // one look a tick.
    let on_it = |id: u32| subject(id, person(0.30));
    let trace = [
        // A walk-on: nobody can cover them yet.
        tick(1, vec![]),
        tick(2, vec![on_it(1)]),
        tick(3, vec![on_it(1)]),
        tick(4, vec![on_it(1)]),
        // A second subject lands on them: doubled.
        tick(5, vec![on_it(1), subject(2, person(0.31))]),
        // The first is retired: the person has a new number.
        tick(6, vec![on_it(2)]),
        // The second jumps away, and leaves them uncovered.
        tick(7, vec![subject(2, person(0.70))]),
        // It stays there: on nothing, from the second look.
        tick(8, vec![subject(2, person(0.70))]),
    ];
    let looks: Vec<Look> = (1..=8).map(|n| look(n, &[person(0.30)])).collect();
    let expected = Tally {
        looks: 8,
        detections: 8,
        created: 2,
        retired: 1,
        jumps: 1,
        uncovered: 3,
        doubled: 1,
        on_nothing: 1,
        on_nothing_episodes: 1,
        on_nothing_longest: 1,
        chains: 1,
        new_numbers: 1,
        ..Tally::default()
    };
    assert_eq!(counts(&trace, &looks), expected);
    let report = report(&trace, &looks);
    assert_eq!(report.total, expected);
    assert_eq!((report.ticks, report.span_ns), (8, 700_000_000));
    assert_eq!(report.total.coverage(), Some(0.625));
}

#[test]
fn an_empty_run_scores_to_an_empty_report() {
    let report = report(&[], &[]);
    assert_eq!((report.ticks, report.span_ns), (0, 0));
    assert!(report.sources.is_empty());
    assert_eq!(report.total, Tally::default());
    assert_eq!(report.total.coverage(), None);
    assert_eq!(report.retired_per_minute(&report.total), None);
    assert_eq!(Report::from_json(&report.to_json()), Ok(report));
}

#[test]
fn a_trace_without_looks_counts_what_the_trace_says() {
    let trace = [
        tick(1, vec![subject(1, person(0.1))]),
        tick(2, vec![subject(1, person(0.6))]),
        tick(3, vec![]),
    ];
    let expected = Tally {
        created: 1,
        retired: 1,
        jumps: 1,
        ..Tally::default()
    };
    assert_eq!(counts(&trace, &[]), expected);
    let scored = report(&trace, &[]);
    assert_eq!((scored.ticks, scored.span_ns), (3, 200_000_000));
    assert_eq!(scored.total, expected);
    assert_eq!(scored.total.coverage(), None);
    // A source that never had a subject nor a look has ticks and no row.
    let idle = report(&[tick(1, vec![])], &[]);
    let cam = idle.source(CAM).expect("the source is in the report");
    assert_eq!((cam.ticks, cam.queries.len()), (1, 0));
}

#[test]
fn looks_without_a_trace_are_all_unplaced() {
    let looks = [look(1, &[person(0.3)]), look(2, &[person(0.3)])];
    let scored = report(&[], &looks);
    assert_eq!(scored.ticks, 0);
    let cam = scored
        .source(CAM)
        .expect("a look's source is in the report");
    assert_eq!(
        (cam.ticks, cam.total.looks, cam.total.looks_unplaced),
        (0, 0, 2)
    );
    let row = cam.query(PERSON).expect("the query was looked for");
    assert_eq!(
        (row.looks_unplaced, row.detections, row.uncovered),
        (2, 0, 0)
    );
}

#[test]
fn two_sources_are_scored_apart_and_summed() {
    // Subject 1 of the camera is on its person. Subject 1 of the side
    // camera is another subject (ids are a source's own), and nowhere
    // near the person found there.
    let trace: Vec<TraceRecord> = (1..=3)
        .map(|n| {
            let side = source("side", Some(at(n)), vec![subject(1, person(0.7))]);
            let cam = source(CAM, Some(at(n)), vec![subject(1, person(0.3))]);
            record(n, vec![side, cam])
        })
        .collect();
    let looks = [
        look_on("side", at(1), &[PERSON], &[(PERSON, person(0.1))]),
        look_on(CAM, at(1), &[PERSON], &[(PERSON, person(0.3))]),
        look_on("side", at(2), &[PERSON], &[(PERSON, person(0.1))]),
    ];
    let scored = report(&trace, &looks);
    let ids: Vec<&str> = scored.sources.iter().map(|s| s.source.0.as_str()).collect();
    assert_eq!(ids, [CAM, "side"]);
    let cam = Tally {
        looks: 1,
        detections: 1,
        created: 1,
        ..Tally::default()
    };
    let side = Tally {
        looks: 2,
        detections: 2,
        created: 1,
        uncovered: 2,
        on_nothing: 2,
        on_nothing_episodes: 1,
        on_nothing_longest: 2,
        ..Tally::default()
    };
    assert_eq!(scored.source(CAM).map(|s| s.total), Some(cam));
    assert_eq!(scored.source("side").map(|s| s.total), Some(side));
    assert_eq!(scored.source("side").map(|s| s.ticks), Some(3));
    let mut sum = cam;
    sum.add(&side);
    assert_eq!(scored.total, sum);
    assert_eq!(
        (scored.total.looks, scored.total.on_nothing_longest),
        (3, 2)
    );
}

#[test]
fn rules_out_of_range_are_refused() {
    let d = Rules::default();
    let iou = "on_iou must be in (0, 1]";
    let double = "double_iou must be in on_iou..=1";
    let narrow = "narrow_width must be a finite number, at least 0";
    let jump = "jump_widths must be a finite number above 0";
    #[rustfmt::skip]
    let cases = [
        (Rules { on_iou: 0.0, ..d }, iou),
        (Rules { on_iou: -0.3, ..d }, iou),
        (Rules { on_iou: 1.5, double_iou: 1.5, ..d }, iou),
        (Rules { on_iou: f64::NAN, ..d }, iou),
        (Rules { double_iou: 0.2, ..d }, double),
        (Rules { double_iou: 1.1, ..d }, double),
        (Rules { double_iou: f64::NAN, ..d }, double),
        (Rules { narrow_width: -0.1, ..d }, narrow),
        (Rules { narrow_width: f64::INFINITY, ..d }, narrow),
        (Rules { narrow_width: f64::NAN, ..d }, narrow),
        (Rules { jump_widths: 0.0, ..d }, jump),
        (Rules { jump_widths: f64::INFINITY, ..d }, jump),
        (Rules { jump_widths: f64::NAN, ..d }, jump),
        (Rules { chain_looks: 0, ..d }, "chain_looks must be at least 1"),
    ];
    for (rules, why) in cases {
        assert_eq!(rules.validate(), Err(ScoreError::Rules(why)), "{rules:?}");
        assert_eq!(score(&[], &[], &rules), Err(ScoreError::Rules(why)));
    }
    assert_eq!(
        ScoreError::Rules(iou).to_string(),
        "the rules are invalid: on_iou must be in (0, 1]"
    );
    // The ends of the ranges are in them.
    #[rustfmt::skip]
    let edges = [
        Rules { on_iou: 1.0, double_iou: 1.0, ..d },
        Rules { double_iou: 0.3, ..d },
        Rules { narrow_width: 0.0, ..d },
        Rules { warm_up_ns: 0, ..d },
        Rules { warm_up_ns: u64::MAX, chain_looks: u64::MAX, ..d },
    ];
    for rules in edges {
        assert_eq!(rules.validate(), Ok(()), "{rules:?}");
        assert!(score(&[tick(1, vec![])], &[look(1, &[])], &rules).is_ok());
    }
    assert_eq!(d.validate(), Ok(()));
    assert_eq!(d.warm_up(), Duration::from_secs(60));
}

#[test]
fn rules_are_written_by_name_and_read_back() {
    let text = serde_json::to_string(&Rules::default()).expect("rules serialize");
    assert_eq!(
        text,
        "{\"on_iou\":0.3,\"double_iou\":0.5,\"narrow_width\":0.02,\"jump_widths\":0.5,\
         \"chain_looks\":3,\"warm_up_ns\":60000000000}"
    );
    assert_eq!(
        serde_json::from_str::<Rules>(&text).ok(),
        Some(Rules::default())
    );
    // A rule this build does not have is not passed over.
    let unknown = text.replace("jump_widths", "jump_heights");
    assert!(serde_json::from_str::<Rules>(&unknown).is_err());
}

#[test]
fn a_trace_that_is_not_one_run_in_order_is_refused() {
    let err = score(&[tick(2, vec![]), tick(2, vec![])], &[], &Rules::default());
    assert_eq!(
        err,
        Err(ScoreError::TickOrder {
            record: 2,
            tick: 2,
            previous: 2
        })
    );
    let twice = record(
        1,
        vec![source(CAM, None, vec![]), source(CAM, None, vec![])],
    );
    assert!(matches!(
        score(&[twice], &[], &Rules::default()),
        Err(ScoreError::SourceTwice { record: 1, .. })
    ));
}

#[test]
fn a_look_looked_for_the_queries_it_lists_and_those_it_found() {
    let pass = look_on(
        CAM,
        at(1),
        &[PERSON, "mic", PERSON],
        &[("singer", person(0.3)), ("mic", mic(0.5))],
    );
    let names: Vec<&str> = pass.queried().into_iter().map(|q| q.0.as_str()).collect();
    assert_eq!(names, ["mic", PERSON, "singer"]);
    // A look for nothing is a look of its source, and of no query.
    let idle = look_on(CAM, at(1), &[], &[]);
    assert!(idle.queried().is_empty());
    let scored = report(&[tick(1, vec![subject(1, person(0.3))])], &[idle]);
    let cam = scored.source(CAM).expect("the source is in the report");
    assert_eq!(cam.total.looks, 1);
    let row = cam.query(PERSON).expect("the subject's query has a row");
    assert_eq!((row.looks, row.on_nothing, row.created), (0, 0, 1));
}

#[test]
fn a_subject_that_changes_query_covers_the_query_it_has_at_the_look() {
    let trace = [
        tick(1, vec![subject(1, person(0.3))]),
        tick(2, vec![subject_of("singer", 1, person(0.3))]),
    ];
    let both = [(PERSON, person(0.3)), ("singer", person(0.3))];
    let looks = [
        look_on(CAM, at(1), &[PERSON, "singer"], &both),
        look_on(CAM, at(2), &[PERSON, "singer"], &both),
    ];
    let scored = report(&trace, &looks);
    let cam = scored.source(CAM).expect("the source is in the report");
    // Each prompt's box is covered at one look, and at the other under
    // the subject while it answers the other prompt.
    for query in [PERSON, "singer"] {
        let row = cam.query(query).expect("the query has a row");
        assert_eq!(
            (row.detections, row.uncovered, row.uncovered_under_other),
            (2, 1, 1),
            "{query}"
        );
        assert_eq!(row.on_nothing, 0, "{query}");
    }
    assert_eq!(cam.total.created, 1);
    assert_eq!(cam.query(PERSON).map(|r| r.created), Some(1));
}

#[test]
fn an_id_that_comes_back_is_one_number_on_its_chain() {
    let there = || vec![subject(1, person(0.3))];
    let trace = [
        tick(1, there()),
        tick(2, vec![]),
        tick(3, there()),
        tick(4, there()),
    ];
    let looks: Vec<Look> = (1..=4).map(|n| look(n, &[person(0.3)])).collect();
    let row = counts(&trace, &looks);
    // To the trace it was created twice; the thing never had a number
    // other than 1.
    assert_eq!((row.created, row.retired, row.uncovered), (2, 1, 1));
    assert_eq!((row.chains, row.new_numbers), (1, 0));
}

#[test]
fn boxes_that_are_no_boxes_score_without_a_panic() {
    let bad = [
        Rect::new(f64::NAN, f64::NAN, f64::NAN, f64::NAN),
        Rect::new(0.0, 0.0, f64::INFINITY, 1.0),
        Rect::new(1e308, 1e308, 1e308, 1e308),
        Rect::new(0.5, 0.5, -0.1, 0.1),
        Rect::new(0.5, 0.5, 0.0, 0.0),
        Rect::new(f64::NEG_INFINITY, 0.5, 0.1, 0.1),
    ];
    let subjects = || -> Vec<SubjectTrace> {
        bad.iter()
            .zip(1..)
            .map(|(bbox, id)| subject(id, *bbox))
            .chain([subject(9, person(0.3))])
            .collect()
    };
    let trace: Vec<TraceRecord> = (1..=4).map(|n| tick(n, subjects())).collect();
    let mut found = bad.to_vec();
    found.push(person(0.3));
    let looks: Vec<Look> = (1..=4).map(|n| look(n, &found)).collect();
    let row = counts(&trace, &looks);
    // Only the one real box is a detection, and the one real subject is
    // on it. The six others are tracking with boxes that are on nothing.
    assert_eq!((row.detections, row.detections_ignored), (4, 24));
    assert_eq!((row.uncovered, row.doubled, row.jumps), (0, 0, 0));
    assert_eq!(
        (
            row.on_nothing,
            row.on_nothing_episodes,
            row.on_nothing_longest
        ),
        (24, 6, 4)
    );
    assert_eq!((row.chains, row.new_numbers), (1, 0));
}
