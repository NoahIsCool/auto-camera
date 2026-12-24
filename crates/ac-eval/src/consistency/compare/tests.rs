//! Verdicts, tolerances, and rows that only one report has.

use super::*;
use crate::consistency::testkit::{CAM, PERSON, made};

/// The counts of a quiet run: twenty looks, forty detections in two
/// chains, two subjects created and no fault.
fn quiet() -> Tally {
    Tally {
        looks: 20,
        detections: 40,
        chains: 2,
        created: 2,
        ..Tally::default()
    }
}

/// The report of 200 ticks of [`CAM`] with one query, [`PERSON`], that
/// counted `tally`.
fn one(tally: Tally) -> Report {
    made(200, vec![(CAM, vec![(PERSON, tally)])])
}

/// `tally` with the count named `metric` set to `value`.
fn with(tally: Tally, metric: Metric, value: u64) -> Tally {
    let mut json = serde_json::to_value(tally).expect("a tally serializes");
    json[metric.name()] = value.into();
    serde_json::from_value(json).expect("a tally with one count changed")
}

/// The comparison of `current` with `baseline`, with no tolerance.
fn exact(baseline: &Report, current: &Report) -> Comparison {
    compare(baseline, current, &Tolerances::exact()).expect("the reports compare")
}

/// Each delta of `comparison` in a line: `source/query metric
/// baseline->current verdict`, with `*` for a row of totals.
fn told(comparison: &Comparison) -> Vec<String> {
    comparison
        .deltas
        .iter()
        .map(|d| {
            format!(
                "{}/{} {} {}->{} {}",
                d.source.as_ref().map_or("*", |s| &s.0),
                d.query.as_ref().map_or("*", |q| &q.0),
                d.metric,
                d.baseline,
                d.current,
                d.verdict.name()
            )
        })
        .collect()
}

#[test]
fn a_report_compared_with_itself_is_equal() {
    let report = one(quiet());
    let same = exact(&report, &report);
    assert!(same.passes());
    assert_eq!(same.verdict(), Verdict::Equal);
    assert!(same.deltas.is_empty() && same.absent.is_empty());
    // The totals and the source have seventeen counts each, the query
    // sixteen: its row has no ticks.
    assert_eq!(same.compared, 17 + 17 + 16);
    assert_eq!(same.count(Verdict::Equal), 50);
    for verdict in [Verdict::Worse, Verdict::Changed, Verdict::Better] {
        assert_eq!(same.count(verdict), 0);
    }
    // Two reports with nothing in them are equal too.
    let empty = made(0, Vec::new());
    let same = exact(&empty, &empty);
    assert!(same.passes());
    assert_eq!(same.compared, 17);
}

#[test]
fn a_fault_count_that_went_up_is_worse_in_every_row_that_holds_it() {
    let before = one(quiet());
    let now = one(Tally {
        uncovered: 3,
        ..quiet()
    });
    let worse = exact(&before, &now);
    assert_eq!(
        told(&worse),
        [
            "*/* uncovered 0->3 worse",
            "cam/* uncovered 0->3 worse",
            "cam/person uncovered 0->3 worse",
        ]
    );
    assert!(!worse.passes());
    assert_eq!(worse.verdict(), Verdict::Worse);
    assert_eq!(
        (worse.count(Verdict::Worse), worse.count(Verdict::Equal)),
        (3, 47)
    );
    // The other way round it is better, which passes.
    let better = exact(&now, &before);
    assert_eq!(better.count(Verdict::Better), 3);
    assert!(better.passes());
    assert_eq!(better.verdict(), Verdict::Better);
    // One count better does not make up for one that is worse.
    let mixed = one(Tally {
        uncovered: 0,
        jumps: 1,
        ..quiet()
    });
    let mixed = exact(&now, &mixed);
    assert_eq!(
        (mixed.count(Verdict::Better), mixed.count(Verdict::Worse)),
        (3, 3)
    );
    assert!(!mixed.passes());
    assert_eq!(mixed.verdict(), Verdict::Worse);
}

#[test]
fn every_fault_is_worse_when_higher_and_every_input_changed_when_other() {
    let before = one(quiet());
    for metric in Metric::ALL {
        if metric == Metric::Ticks {
            continue;
        }
        let now = one(with(quiet(), metric, 77));
        let (up, down) = (exact(&before, &now), exact(&now, &before));
        for delta in up.deltas.iter().chain(&down.deltas) {
            assert_eq!(delta.metric, metric);
        }
        assert_eq!(up.deltas.len(), 3, "{metric}");
        assert_eq!(down.deltas.len(), 3, "{metric}");
        match metric.kind() {
            Kind::Fault => {
                assert_eq!(up.count(Verdict::Worse), 3, "{metric}");
                assert_eq!(down.count(Verdict::Better), 3, "{metric}");
                assert!(!up.passes() && down.passes(), "{metric}");
            }
            Kind::Input => {
                assert_eq!(up.count(Verdict::Changed), 3, "{metric}");
                assert_eq!(down.count(Verdict::Changed), 3, "{metric}");
                assert!(!up.passes() && !down.passes(), "{metric}");
                assert_eq!(down.verdict(), Verdict::Worse, "{metric}");
            }
        }
    }
}

#[test]
fn the_counts_that_explain_others_are_not_compared() {
    let before = one(quiet());
    let now = one(Tally {
        recovered: 9,
        uncovered_under_other: 9,
        ..quiet()
    });
    assert_ne!(before, now);
    let same = exact(&before, &now);
    assert!(same.deltas.is_empty() && same.passes());
}

#[test]
fn ticks_are_compared_for_the_trace_and_for_each_source() {
    let before = one(quiet());
    let now = made(201, vec![(CAM, vec![(PERSON, quiet())])]);
    let longer = exact(&before, &now);
    assert_eq!(
        told(&longer),
        ["*/* ticks 200->201 changed", "cam/* ticks 200->201 changed"]
    );
    assert!(!longer.passes());
    let mut tolerances = Tolerances::exact();
    tolerances.set(Metric::Ticks, 1);
    let close = compare(&before, &now, &tolerances).expect("the reports compare");
    assert!(close.passes() && close.deltas.is_empty());
}

#[test]
fn a_tolerance_is_a_band_around_the_baseline() {
    let jumps = |jumps: u64| one(Tally { jumps, ..quiet() });
    let before = jumps(10);
    let mut tolerances = Tolerances::exact();
    assert_eq!(tolerances.set(Metric::Jumps, 2), None);
    assert_eq!(tolerances.of(Metric::Jumps), 2);
    for (now, verdict) in [
        (7, Some(Verdict::Better)),
        (8, None),
        (10, None),
        (12, None),
        (13, Some(Verdict::Worse)),
    ] {
        let compared = compare(&before, &jumps(now), &tolerances).expect("the reports compare");
        assert_eq!(compared.deltas.first().map(|d| d.verdict), verdict, "{now}");
        assert_eq!(compared.passes(), now <= 12, "{now}");
    }
    // It is that count's alone.
    let lost = one(Tally {
        jumps: 12,
        lost: 1,
        ..quiet()
    });
    let compared = compare(&before, &lost, &tolerances).expect("the reports compare");
    assert_eq!(
        told(&compared),
        [
            "*/* lost 0->1 worse",
            "cam/* lost 0->1 worse",
            "cam/person lost 0->1 worse"
        ]
    );
    // An input count takes one too.
    let more = one(Tally {
        detections: 45,
        ..quiet()
    });
    assert_eq!(exact(&one(quiet()), &more).count(Verdict::Changed), 3);
    let mut loose = Tolerances::exact();
    loose.set(Metric::Detections, 5);
    let compared = compare(&one(quiet()), &more, &loose).expect("the reports compare");
    assert!(compared.passes() && compared.deltas.is_empty());
    // Setting a tolerance again replaces it.
    assert_eq!(tolerances.set(Metric::Jumps, 0), Some(2));
    assert_eq!(
        (tolerances.of(Metric::Jumps), tolerances.of(Metric::Lost)),
        (0, 0)
    );
}

#[test]
fn a_verdict_goes_by_the_kind_of_count() {
    use Kind::{Fault, Input};
    use Verdict::{Better, Changed, Equal, Worse};
    for (kind, baseline, current, tolerance, verdict) in [
        (Fault, 3, 3, 0, Equal),
        (Fault, 3, 4, 0, Worse),
        (Fault, 4, 3, 0, Better),
        (Fault, 3, 4, 1, Equal),
        (Fault, 4, 3, 1, Equal),
        (Fault, 3, 5, 1, Worse),
        (Fault, 0, u64::MAX, u64::MAX, Equal),
        (Fault, 0, u64::MAX, u64::MAX - 1, Worse),
        (Fault, u64::MAX, 0, 0, Better),
        (Input, 3, 3, 0, Equal),
        (Input, 3, 4, 0, Changed),
        (Input, 4, 3, 0, Changed),
        (Input, 3, 4, 1, Equal),
        (Input, u64::MAX, 0, u64::MAX - 1, Changed),
    ] {
        assert_eq!(
            Verdict::of(kind, baseline, current, tolerance),
            verdict,
            "{kind:?} {baseline} -> {current} within {tolerance}"
        );
    }
    let names = [Worse, Changed, Equal, Better].map(Verdict::name);
    assert_eq!(names, ["worse", "changed", "equal", "better"]);
}

#[test]
fn a_source_that_one_report_lacks_is_listed_and_fails() {
    let cam = || (CAM, vec![(PERSON, quiet())]);
    let both = made(
        200,
        vec![cam(), ("side", vec![(PERSON, quiet()), ("mic", quiet())])],
    );
    let alone = made(200, vec![cam()]);
    let gone = exact(&both, &alone);
    // The source is listed once, its queries not again.
    assert_eq!(
        gone.absent,
        [Absent {
            source: SourceId("side".into()),
            query: None,
            from: Side::Current,
        }]
    );
    assert!(!gone.passes());
    assert_eq!(gone.verdict(), Verdict::Worse);
    // Its looks are missing from the totals as well.
    assert!(told(&gone).contains(&"*/* looks 40->20 changed".to_string()));
    // The other way round it is the baseline that lacks it.
    let come = exact(&alone, &both);
    assert_eq!(come.absent.len(), 1);
    assert_eq!(come.absent[0].from, Side::Baseline);
    assert!(!come.passes());
    // A source with nothing counted on it is still a source: with every
    // count equal, the comparison fails for it alone.
    let idle = made(200, vec![cam(), ("side", Vec::new())]);
    let gone = exact(&idle, &alone);
    assert!(gone.deltas.is_empty());
    assert_eq!(gone.absent.len(), 1);
    assert!(!gone.passes());
    assert_eq!(gone.verdict(), Verdict::Worse);
}

#[test]
fn a_query_that_one_report_lacks_is_listed_and_fails() {
    let with = made(
        200,
        vec![(CAM, vec![(PERSON, quiet()), ("mic", Tally::default())])],
    );
    let without = one(quiet());
    let gone = exact(&with, &without);
    assert!(gone.deltas.is_empty(), "every count there is, is equal");
    assert_eq!(
        gone.absent,
        [Absent {
            source: SourceId(CAM.into()),
            query: Some(QueryId("mic".into())),
            from: Side::Current,
        }]
    );
    assert!(!gone.passes());
    let come = exact(&without, &with);
    assert_eq!(come.absent[0].from, Side::Baseline);
    assert_eq!(come.absent[0].query, Some(QueryId("mic".into())));
    assert!(!come.passes());
    // Rows are compared by name, not by place: a query before it in the
    // order does not shift the rest.
    let first = made(
        200,
        vec![(CAM, vec![("guitar", Tally::default()), (PERSON, quiet())])],
    );
    let come = exact(&without, &first);
    assert!(come.deltas.is_empty());
    assert_eq!(come.absent[0].query, Some(QueryId("guitar".into())));
}

#[test]
fn reports_of_another_version_or_other_rules_are_not_compared() {
    let good = one(quiet());
    let mut old = good.clone();
    old.version = 0;
    let none = Tolerances::exact();
    let err = compare(&old, &good, &none).unwrap_err();
    assert_eq!(
        err,
        CompareError::Version {
            which: "baseline",
            found: 0
        }
    );
    assert_eq!(
        err.to_string(),
        "the baseline is of format version 0, and this build compares version 1"
    );
    assert_eq!(
        compare(&good, &old, &none),
        Err(CompareError::Version {
            which: "report",
            found: 0
        })
    );
    let mut other = good.clone();
    other.rules.on_iou = 0.4;
    for (baseline, current) in [(&other, &good), (&good, &other)] {
        let err = compare(baseline, current, &none).unwrap_err();
        assert!(matches!(err, CompareError::Rules(_)));
        let text = err.to_string();
        assert!(
            text.starts_with("the baseline was counted by other rules ("),
            "{text}"
        );
        assert!(text.contains("on_iou: 0.4") && text.contains("on_iou: 0.3"));
        assert!(text.ends_with("make a new baseline"), "{text}");
    }
}

#[test]
fn metrics_are_named_as_the_report_writes_them() {
    let json = serde_json::to_value(Tally::default()).expect("a tally serializes");
    let fields: BTreeSet<&str> = json
        .as_object()
        .expect("a tally is an object")
        .keys()
        .map(String::as_str)
        .collect();
    let mut names: BTreeSet<&str> = Metric::ALL.into_iter().map(Metric::name).collect();
    assert_eq!(names.len(), Metric::ALL.len(), "no name twice");
    // The ticks are a report's and a source's, not a tally's; two of a
    // tally's counts are not compared.
    assert!(names.remove("ticks"));
    names.extend(["recovered", "uncovered_under_other"]);
    assert_eq!(names, fields);
    for metric in Metric::ALL {
        assert_eq!(Metric::named(metric.name()), Some(metric));
        assert_eq!(metric.to_string(), metric.name());
    }
    for unknown in ["", "coverage", "Looks", "looks ", "recovered"] {
        assert_eq!(Metric::named(unknown), None, "{unknown:?}");
    }
    let inputs: Vec<&str> = Metric::ALL
        .into_iter()
        .filter(|m| m.kind() == Kind::Input)
        .map(Metric::name)
        .collect();
    assert_eq!(
        inputs,
        [
            "ticks",
            "looks",
            "looks_unplaced",
            "detections",
            "detections_ignored",
            "chains"
        ]
    );
}

#[test]
fn each_metric_reads_its_own_count() {
    assert_eq!(Metric::Ticks.of(&quiet()), None);
    for (metric, value) in Metric::ALL.into_iter().zip(1000..) {
        if metric == Metric::Ticks {
            continue;
        }
        let tally = with(Tally::default(), metric, value);
        for other in Metric::ALL {
            let expected = match other {
                Metric::Ticks => None,
                other if other == metric => Some(value),
                _ => Some(0),
            };
            assert_eq!(
                other.of(&tally),
                expected,
                "{other} of a tally with {metric}"
            );
        }
    }
}

#[test]
fn of_two_rows_with_one_name_the_first_is_compared() {
    // No report this crate writes lists a source twice, and one read
    // from a file is refused; a report built in code is still compared
    // without a panic.
    let good = one(quiet());
    let mut twice = good.clone();
    let mut second = twice.sources[0].clone();
    second.total.uncovered = 9;
    second.queries[0].counts.uncovered = 9;
    twice.sources.push(second.clone());
    twice.sources[0].queries.push(second.queries[0].clone());
    for (baseline, current) in [(&good, &twice), (&twice, &good), (&twice, &twice)] {
        let compared = exact(baseline, current);
        assert!(compared.deltas.is_empty() && compared.absent.is_empty());
        assert_eq!(compared.compared, 50);
    }
}
