//! The steps of a trace and the counts taken from them alone, on traces
//! of a few ticks.

use ac_core::{QueryId, Rect};

use super::*;
use crate::consistency::testkit::*;
use crate::consistency::{Rules, Tally};
use crate::trace::{parse_confidences, parse_trace};

/// The steps of `trace`, which carries no confidences.
fn plain(trace: &[TraceRecord]) -> Result<BTreeMap<&SourceId, Vec<Step<'_>>>, ScoreError> {
    steps(trace, &Confidences::new())
}

/// What `trace` says by itself about [`CAM`], by `rules`: one tally per
/// query.
fn rows_by(trace: &[TraceRecord], rules: &Rules) -> BTreeMap<QueryId, Tally> {
    let by_source = plain(trace).expect("the trace is in order");
    let late_from = trace
        .first()
        .map(|first| first.pts.saturating_add(rules.warm_up()));
    let mut counts = Counts::default();
    if let Some(steps) = by_source.get(&SourceId(CAM.into())) {
        lifecycle(steps, late_from, &mut counts);
    }
    counts.rows().clone()
}

/// The tally of [`PERSON`] on [`CAM`] in `trace`, by the default rules.
fn people(trace: &[TraceRecord]) -> Tally {
    rows_by(trace, &Rules::default())
        .get(&QueryId(PERSON.into()))
        .copied()
        .unwrap_or_default()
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
fn a_subject_recovered_somewhere_else_was_lost_and_recovered() {
    let near = || subject(1, person(0.1));
    let far = || subject(1, person(0.6));
    let trace = [
        tick(1, vec![near()]),
        tick(2, vec![lost(near())]),
        tick(3, vec![far()]),
    ];
    let t = people(&trace);
    assert_eq!((t.created, t.lost, t.recovered, t.retired), (1, 1, 1, 0));
    // The steps count nothing but these four: jumps are judged by the
    // looks around them (`moves`).
    assert_eq!(
        t,
        Tally {
            created: 1,
            lost: 1,
            recovered: 1,
            ..Tally::default()
        }
    );
}

#[test]
fn records_out_of_order_or_with_a_source_twice_are_refused() {
    let trace = [tick(1, vec![]), tick(3, vec![]), tick(3, vec![])];
    assert_eq!(
        plain(&trace).unwrap_err(),
        ScoreError::TickOrder {
            record: 3,
            tick: 3,
            previous: 3
        }
    );
    let err = plain(&[tick(2, vec![]), tick(1, vec![])]).unwrap_err();
    assert_eq!(
        err.to_string(),
        "record 2 has tick 1, which does not come after tick 2"
    );
    let twice = record(
        1,
        vec![source(CAM, None, vec![]), source(CAM, Some(at(1)), vec![])],
    );
    let err = plain(&[tick(1, vec![]), twice.clone()]).unwrap_err();
    assert!(matches!(err, ScoreError::TickOrder { .. }), "{err}");
    let mut second = twice;
    second.tick = 2;
    let err = plain(&[tick(1, vec![]), second]).unwrap_err();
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
    assert_eq!((t.created, t.retired), (1, 0));
    let by_source = plain(&trace).unwrap();
    let step = &by_source[&SourceId(CAM.into())][0];
    assert_eq!(step.subjects().len(), 1);
    assert_eq!(step.subject(SubjectId(1)).unwrap().bbox, person(0.1));
    assert!(step.subject(SubjectId(2)).is_none());
}

#[test]
fn a_subject_listed_twice_in_a_file_is_its_first_entry_throughout() {
    // The two readers of one file agree on the entry: the box of the
    // first is judged by the confidence of the first.
    let record = tick(1, vec![subject(1, person(0.1)), subject(1, person(0.6))]);
    let line = record.to_json_line_with(&confidences(&[(1, 1, 0.25)]));
    let second = line.rfind("\"confidence\":0.25").expect("written twice");
    assert_ne!(Some(second), line.find("\"confidence\":0.25"));
    let text = format!(
        "{}{}",
        &line[..second],
        line[second..].replace("0.25", "0.75")
    );
    let trace = parse_trace(&text).expect("a trace");
    let sure = parse_confidences(&text).expect("with confidences");
    let by_source = steps(&trace, &sure).unwrap();
    let step = &by_source[&SourceId(CAM.into())][0];
    let confident: Vec<(Rect, f32)> = step.confident().map(|(s, c)| (s.bbox, c)).collect();
    assert_eq!(confident, [(person(0.1), 0.25)]);
    // With no confidence on the first entry the subject has none,
    // whatever the second says.
    let first = line.find(",\"confidence\":0.25").expect("written");
    let text = format!(
        "{}{}",
        &line[..first],
        &line[first + ",\"confidence\":0.25".len()..]
    );
    let trace = parse_trace(&text).expect("a trace");
    assert!(text.contains("\"confidence\":0.25"), "the second entry's");
    let sure = parse_confidences(&text).expect("with a confidence");
    let by_source = steps(&trace, &sure).unwrap();
    let step = &by_source[&SourceId(CAM.into())][0];
    assert_eq!(step.subjects().len(), 1);
    assert_eq!(step.confident().count(), 0);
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
    let by_source = plain(&trace).unwrap();
    let step = &by_source[&SourceId(CAM.into())][0];
    let ids: Vec<u32> = step.subjects().iter().map(|s| s.id.0).collect();
    assert_eq!(ids, [2, 4, 7]);
    assert_eq!(step.subject(SubjectId(7)).unwrap().bbox, person(0.7));
    let tracking: Vec<u32> = step.tracking().map(|s| s.id.0).collect();
    assert_eq!(tracking, [4, 7]);
    assert_eq!((step.tick, step.pts, step.frame), (1, at(1), Some(at(1))));
    // A subject is tracked when it is there and tracking.
    assert_eq!(step.tracked(SubjectId(4)).map(|s| s.id.0), Some(4));
    assert!(step.tracked(SubjectId(2)).is_none(), "lost");
    assert!(step.tracked(SubjectId(5)).is_none(), "not there");
}

#[test]
fn a_step_holds_the_confidence_of_each_subject_that_carries_one() {
    let trace = [
        tick(
            1,
            vec![
                subject(7, person(0.7)),
                lost(subject(2, person(0.2))),
                subject(4, person(0.4)),
            ],
        ),
        tick(2, vec![subject(4, person(0.4))]),
    ];
    // Subject 4 carries one on the first tick, the lost subject 2 one
    // that nobody asked for, and subject 9 is not in the trace.
    let sure = confidences(&[(1, 4, 0.25), (1, 2, 0.75), (1, 9, 0.5), (3, 4, 0.5)]);
    let by_source = steps(&trace, &sure).unwrap();
    let cam = &by_source[&SourceId(CAM.into())];
    let confident = |step: &Step<'_>| -> Vec<(u32, f32)> {
        step.confident().map(|(s, c)| (s.id.0, c)).collect()
    };
    // Only tracking subjects are tracked: the lost one is left out.
    assert_eq!(confident(&cam[0]), [(4, 0.25)]);
    assert!(confident(&cam[1]).is_empty(), "none on the second tick");
    // Without a table nobody carries one.
    let by_source = plain(&trace).unwrap();
    assert!(confident(&by_source[&SourceId(CAM.into())][0]).is_empty());
    // A confidence of another source's subject of the same number is
    // not this one's.
    let mut other = Confidences::new();
    other.set(1, &SourceId("side".into()), SubjectId(4), 0.1);
    let by_source = steps(&trace, &other).unwrap();
    assert!(confident(&by_source[&SourceId(CAM.into())][0]).is_empty());
}

#[test]
fn a_record_without_the_source_is_no_step_of_it() {
    let trace = [
        tick(1, vec![subject(1, person(0.1))]),
        record(2, vec![source("side", Some(at(2)), vec![])]),
        tick(3, vec![subject(1, person(0.6))]),
    ];
    let by_source = plain(&trace).unwrap();
    assert_eq!(by_source[&SourceId(CAM.into())].len(), 2);
    assert_eq!(by_source[&SourceId("side".into())].len(), 1);
    // The subject was there on both of the source's steps: neither
    // retired nor created again.
    let t = people(&trace);
    assert_eq!((t.created, t.retired), (1, 0));
}

#[test]
fn an_empty_trace_has_no_steps_and_no_rows() {
    assert!(plain(&[]).unwrap().is_empty());
    assert!(rows_by(&[], &Rules::default()).is_empty());
    // A source that never has a subject has steps and no row.
    let trace = [tick(1, vec![]), tick(2, vec![])];
    assert_eq!(plain(&trace).unwrap().len(), 1);
    assert!(rows_by(&trace, &Rules::default()).is_empty());
}
