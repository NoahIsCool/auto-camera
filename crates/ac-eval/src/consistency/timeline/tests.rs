//! The counts taken from the trace alone, on traces of a few ticks.

use super::*;
use crate::consistency::testkit::*;

/// What `trace` says by itself about [`CAM`], by `rules`: one tally per
/// query.
fn rows_by(trace: &[TraceRecord], rules: &Rules) -> BTreeMap<QueryId, Tally> {
    let by_source = steps(trace).expect("the trace is in order");
    let late_from = trace
        .first()
        .map(|first| first.pts.saturating_add(rules.warm_up()));
    let mut rows = BTreeMap::new();
    if let Some(steps) = by_source.get(&SourceId(CAM.into())) {
        lifecycle(steps, late_from, rules, &mut rows);
    }
    rows
}

/// The tally of [`PERSON`] on [`CAM`] in `trace`, by the default rules.
fn people(trace: &[TraceRecord]) -> Tally {
    rows_by(trace, &Rules::default())
        .get(&QueryId(PERSON.into()))
        .copied()
        .unwrap_or_default()
}

/// A box 0.125 wide and 0.5 tall with its left edge at `x`: sizes that
/// are exact in binary, for tests at a threshold.
fn exact(x: f64) -> Rect {
    Rect::new(x, 0.25, 0.125, 0.5)
}

#[test]
fn a_subject_is_created_lost_recovered_and_retired() {
    let s = || subject(1, person(0.3));
    let trace = [
        tick(1, vec![]),
        tick(2, vec![s()]),
        tick(3, vec![s()]),
        tick(4, vec![lost(s())]),
        tick(5, vec![s()]),
        tick(6, vec![lost(s())]),
        tick(7, vec![]),
    ];
    let expected = Tally {
        created: 1,
        lost: 2,
        recovered: 1,
        retired: 1,
        ..Tally::default()
    };
    assert_eq!(people(&trace), expected);
    // Still there at the end: created, and not retired.
    assert_eq!(
        people(&trace[..6]),
        Tally {
            retired: 0,
            ..expected
        }
    );
    // A trace cut from the middle counts the subjects it starts with.
    assert_eq!(people(&trace[2..3]).created, 1);
}

#[test]
fn a_subject_retired_while_tracking_was_never_lost() {
    let trace = [tick(1, vec![subject(1, person(0.3))]), tick(2, vec![])];
    let t = people(&trace);
    assert_eq!((t.created, t.retired, t.lost), (1, 1, 0));
    // One that is lost when the trace begins was not lost in it.
    let trace = [
        tick(1, vec![lost(subject(1, person(0.3)))]),
        tick(2, vec![subject(1, person(0.3))]),
    ];
    let t = people(&trace);
    assert_eq!((t.created, t.lost, t.recovered), (1, 0, 1));
}

#[test]
fn retirements_after_the_warm_up_are_late() {
    let rules = Rules {
        warm_up_ns: 500_000_000,
        ..Rules::default()
    };
    let both = || vec![subject(1, person(0.1)), subject(2, person(0.5))];
    // The trace begins at 100 ms, so the warm-up ends at 600 ms: subject
    // 1 is gone on the tick at 600 ms, which is not after it, subject 2
    // on the tick at 700 ms, which is.
    let trace = [
        tick(1, both()),
        tick(5, both()),
        tick(6, vec![subject(2, person(0.5))]),
        tick(7, vec![]),
    ];
    let t = rows_by(&trace, &rules)[&QueryId(PERSON.into())];
    assert_eq!((t.retired, t.retired_late), (2, 1));
    // By the default rules a minute has not passed.
    assert_eq!(people(&trace).retired_late, 0);
    // A trace that begins at the end of time has a warm-up that is never
    // over: the sum saturates and nothing comes after it.
    let mut never = trace.to_vec();
    for record in &mut never {
        record.pts = Duration::MAX;
    }
    let t = rows_by(&never, &rules)[&QueryId(PERSON.into())];
    assert_eq!((t.retired, t.retired_late), (2, 0));
}

#[test]
fn an_id_that_comes_back_is_created_again() {
    let s = || subject(1, person(0.3));
    let trace = [
        tick(1, vec![s()]),
        tick(2, vec![s()]),
        tick(3, vec![]),
        tick(4, vec![s()]),
    ];
    let t = people(&trace);
    assert_eq!((t.created, t.retired), (2, 1));
}

#[test]
fn a_subject_that_changes_query_is_counted_where_it_is() {
    let trace = [
        tick(1, vec![subject(1, person(0.3))]),
        tick(2, vec![subject(1, person(0.3))]),
        tick(3, vec![subject_of("singer", 1, person(0.3))]),
        tick(4, vec![lost(subject_of("singer", 1, person(0.3)))]),
        tick(5, vec![]),
    ];
    let rows = rows_by(&trace, &Rules::default());
    let first = rows[&QueryId(PERSON.into())];
    let last = rows[&QueryId("singer".into())];
    assert_eq!((first.created, first.retired, first.lost), (1, 0, 0));
    assert_eq!((last.created, last.retired, last.lost), (0, 1, 1));
    // A query that a subject had and that saw no event still has a row.
    let quiet = [
        tick(1, vec![subject(1, person(0.3))]),
        tick(2, vec![subject_of("singer", 1, person(0.3))]),
    ];
    let rows = rows_by(&quiet, &Rules::default());
    assert_eq!(rows[&QueryId("singer".into())], Tally::default());
}

#[test]
fn a_box_jumps_when_its_centre_moves_by_more_than_half_of_it() {
    // Exactly half a width (0.0625 of 0.125) is no jump; more is.
    let trace = [
        tick(1, vec![subject(1, exact(0.25))]),
        tick(2, vec![subject(1, exact(0.3125))]),
        tick(3, vec![subject(1, exact(0.3125))]),
        tick(4, vec![subject(1, exact(0.376))]),
    ];
    assert_eq!(people(&trace[..3]).jumps, 0);
    assert_eq!(people(&trace).jumps, 1);
    // Vertically it is half the height: 0.25 of 0.5 is none, 0.26 one.
    let down = |y: f64| Rect::new(0.25, y, 0.125, 0.5);
    let trace = [
        tick(1, vec![subject(1, down(0.0))]),
        tick(2, vec![subject(1, down(0.25))]),
        tick(3, vec![subject(1, down(0.51))]),
    ];
    assert_eq!(people(&trace[..2]).jumps, 0);
    assert_eq!(people(&trace).jumps, 1);
    // Each tick's move is judged by itself: a slow walk never jumps.
    let walk: Vec<TraceRecord> = (0..20)
        .map(|n| tick(n + 1, vec![subject(1, person(0.1 + 0.03 * n as f64))]))
        .collect();
    assert_eq!(people(&walk).jumps, 0);
}

#[test]
fn a_jump_is_judged_by_the_larger_of_the_two_boxes() {
    // The centre moves 0.04: two widths of the box before, less than
    // half a width of the box after.
    let trace = [
        tick(1, vec![subject(1, Rect::new(0.30, 0.3, 0.02, 0.4))]),
        tick(2, vec![subject(1, Rect::new(0.30, 0.3, 0.10, 0.4))]),
        tick(3, vec![subject(1, Rect::new(0.30, 0.3, 0.02, 0.4))]),
    ];
    assert_eq!(people(&trace).jumps, 0);
}

#[test]
fn only_two_tracking_ticks_running_are_compared() {
    let near = || subject(1, person(0.1));
    let far = || subject(1, person(0.6));
    // Lost in between: recovered somewhere else, which is no jump.
    let trace = [
        tick(1, vec![near()]),
        tick(2, vec![lost(near())]),
        tick(3, vec![far()]),
    ];
    let t = people(&trace);
    assert_eq!((t.jumps, t.recovered), (0, 1));
    // A tick missing from the trace: nobody knows how it got there.
    assert_eq!(
        people(&[tick(1, vec![near()]), tick(3, vec![far()])]).jumps,
        0
    );
    // Ticks the clock skipped: the same.
    let mut skipped = tick(2, vec![far()]);
    skipped.skipped = 2;
    assert_eq!(people(&[tick(1, vec![near()]), skipped]).jumps, 0);
    // Tick after tick, it is one.
    assert_eq!(
        people(&[tick(1, vec![near()]), tick(2, vec![far()])]).jumps,
        1
    );
    // The largest tick numbers there are do not overflow.
    let mut last = [tick(1, vec![near()]), tick(2, vec![far()])];
    (last[0].tick, last[1].tick) = (u64::MAX - 1, u64::MAX);
    assert_eq!(people(&last).jumps, 1);
}

#[test]
fn a_box_that_is_no_box_never_jumps() {
    for bad in [
        Rect::new(f64::NAN, 0.3, 0.1, 0.4),
        Rect::new(0.1, 0.3, 0.0, 0.4),
        Rect::new(0.1, f64::INFINITY, 0.1, 0.4),
        Rect::new(0.1, 0.3, 0.1, -1.0),
    ] {
        let trace = [
            tick(1, vec![subject(1, person(0.1))]),
            tick(2, vec![subject(1, bad)]),
            tick(3, vec![subject(1, person(0.6))]),
        ];
        let t = people(&trace);
        assert_eq!((t.jumps, t.created, t.retired), (0, 1, 0), "{bad:?}");
    }
}

#[test]
fn records_out_of_order_or_with_a_source_twice_are_refused() {
    let trace = [tick(1, vec![]), tick(3, vec![]), tick(3, vec![])];
    assert_eq!(
        steps(&trace).unwrap_err(),
        ScoreError::TickOrder {
            record: 3,
            tick: 3,
            previous: 3
        }
    );
    let err = steps(&[tick(2, vec![]), tick(1, vec![])]).unwrap_err();
    assert_eq!(
        err.to_string(),
        "record 2 has tick 1, which does not come after tick 2"
    );
    let twice = record(
        1,
        vec![source(CAM, None, vec![]), source(CAM, Some(at(1)), vec![])],
    );
    let err = steps(&[tick(1, vec![]), twice.clone()]).unwrap_err();
    assert!(matches!(err, ScoreError::TickOrder { .. }), "{err}");
    let mut second = twice;
    second.tick = 2;
    let err = steps(&[tick(1, vec![]), second]).unwrap_err();
    assert_eq!(
        err,
        ScoreError::SourceTwice {
            record: 2,
            id: CAM.into()
        }
    );
    assert_eq!(err.to_string(), "record 2 lists source \"cam\" twice");
}

#[test]
fn of_two_subjects_with_one_id_the_first_is_taken() {
    let trace = [
        tick(1, vec![subject(1, person(0.1)), subject(1, person(0.6))]),
        tick(2, vec![subject(1, person(0.1))]),
    ];
    let t = people(&trace);
    assert_eq!((t.created, t.jumps), (1, 0));
    let by_source = steps(&trace).unwrap();
    let step = &by_source[&SourceId(CAM.into())][0];
    assert_eq!(step.subjects().len(), 1);
    assert_eq!(step.subject(SubjectId(1)).unwrap().bbox, person(0.1));
    assert!(step.subject(SubjectId(2)).is_none());
}

#[test]
fn subjects_are_found_by_id_whatever_their_order() {
    let trace = [tick(
        1,
        vec![
            subject(7, person(0.7)),
            lost(subject(2, person(0.2))),
            subject(4, person(0.4)),
        ],
    )];
    let by_source = steps(&trace).unwrap();
    let step = &by_source[&SourceId(CAM.into())][0];
    let ids: Vec<u32> = step.subjects().iter().map(|s| s.id.0).collect();
    assert_eq!(ids, [2, 4, 7]);
    assert_eq!(step.subject(SubjectId(7)).unwrap().bbox, person(0.7));
    let tracking: Vec<u32> = step.tracking().map(|s| s.id.0).collect();
    assert_eq!(tracking, [4, 7]);
    assert_eq!((step.tick, step.pts, step.frame), (1, at(1), Some(at(1))));
}

#[test]
fn a_record_without_the_source_is_no_step_of_it() {
    let trace = [
        tick(1, vec![subject(1, person(0.1))]),
        record(2, vec![source("side", Some(at(2)), vec![])]),
        tick(3, vec![subject(1, person(0.6))]),
    ];
    let by_source = steps(&trace).unwrap();
    assert_eq!(by_source[&SourceId(CAM.into())].len(), 2);
    assert_eq!(by_source[&SourceId("side".into())].len(), 1);
    // The subject was there on both of the source's steps: neither
    // retired nor created again, and two ticks apart is no jump.
    let t = people(&trace);
    assert_eq!((t.created, t.retired, t.jumps), (1, 0, 0));
}

#[test]
fn an_empty_trace_has_no_steps_and_no_rows() {
    assert!(steps(&[]).unwrap().is_empty());
    assert!(rows_by(&[], &Rules::default()).is_empty());
    // A source that never has a subject has steps and no row.
    let trace = [tick(1, vec![]), tick(2, vec![])];
    assert_eq!(steps(&trace).unwrap().len(), 1);
    assert!(rows_by(&trace, &Rules::default()).is_empty());
}
