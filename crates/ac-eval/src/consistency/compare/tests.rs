//! What rose and what fell, the three outcomes, tolerances, certainty,
//! and rows that only one report has.

use super::*;
use crate::consistency::Rules;
use crate::consistency::testkit::{CAM, PERSON, made};

/// The counts of a quiet run: twenty looks, forty things in two chains,
/// two subjects created, tracked with a confidence on five hundred
/// ticks, and no fault.
fn quiet() -> Tally {
    Tally {
        looks: 20,
        things: 40,
        chains: 2,
        created: 2,
        tracked: 500,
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
/// baseline->current kind rose|fell`, with `*` for a row of totals.
fn told(comparison: &Comparison) -> Vec<String> {
    comparison
        .deltas
        .iter()
        .map(|d| {
            let kind = match d.kind() {
                Kind::Input => "input",
                Kind::Fault => "fault",
                Kind::Information => "info",
            };
            format!(
                "{}/{} {} {}->{} {kind} {}",
                d.source.as_ref().map_or("*", |s| &s.0),
                d.query.as_ref().map_or("*", |q| &q.0),
                d.metric,
                d.baseline,
                d.current,
                if d.rose() { "rose" } else { "fell" }
            )
        })
        .collect()
}

/// The three kinds of count.
const KINDS: [Kind; 3] = [Kind::Input, Kind::Fault, Kind::Information];

#[test]
fn a_report_compared_with_itself_passes_with_no_delta() {
    let report = one(quiet());
    let same = exact(&report, &report);
    assert!(same.passes());
    assert_eq!(same.outcome(), Outcome::Passes);
    assert!(same.deltas.is_empty() && same.absent.is_empty());
    assert_eq!((same.uncertain, same.tolerated), (None, 0));
    assert!(!same.lacks_certainty());
    // The totals and the source have twenty-four counts each, the query
    // twenty-three: its row has no ticks.
    assert_eq!(same.compared, 24 + 24 + 23);
    for kind in KINDS {
        assert_eq!((same.rose(kind), same.fell(kind)), (0, 0));
        assert_eq!(same.of(kind).count(), 0);
    }
    // Two reports with nothing in them pass too.
    let empty = made(0, Vec::new());
    let same = exact(&empty, &empty);
    assert!(same.passes());
    assert_eq!(same.compared, 24);
    assert_eq!(Comparison::default().outcome(), Outcome::Passes);
}

#[test]
fn a_fault_count_that_rose_fails_in_every_row_that_holds_it() {
    let before = one(quiet());
    let now = one(Tally {
        uncovered: 3,
        ..quiet()
    });
    let worse = exact(&before, &now);
    assert_eq!(
        told(&worse),
        [
            "*/* uncovered 0->3 fault rose",
            "cam/* uncovered 0->3 fault rose",
            "cam/person uncovered 0->3 fault rose",
        ]
    );
    assert!(!worse.passes());
    assert_eq!(worse.outcome(), Outcome::FaultRose);
    assert_eq!((worse.rose(Kind::Fault), worse.fell(Kind::Fault)), (3, 0));
    assert_eq!(worse.compared, 71);
    // The other way round it fell, which passes.
    let better = exact(&now, &before);
    assert_eq!((better.rose(Kind::Fault), better.fell(Kind::Fault)), (0, 3));
    assert!(better.passes());
    assert_eq!(better.outcome(), Outcome::Passes);
    // One count that fell does not make up for one that rose.
    let mixed = one(Tally {
        uncovered: 0,
        jumps: 1,
        wrong_jumps: 1,
        ..quiet()
    });
    let mixed = exact(&now, &mixed);
    assert_eq!((mixed.rose(Kind::Fault), mixed.fell(Kind::Fault)), (3, 3));
    assert_eq!(
        (mixed.rose(Kind::Information), mixed.fell(Kind::Information)),
        (3, 0)
    );
    assert!(!mixed.passes());
    assert_eq!(mixed.outcome(), Outcome::FaultRose);
}

#[test]
fn a_fault_fails_when_it_rose_an_input_when_it_differs_and_information_never() {
    let before = one(quiet());
    for metric in Metric::ALL {
        if metric == Metric::Ticks {
            continue;
        }
        // More than any count of the quiet run.
        let now = one(with(quiet(), metric, 777));
        let (up, down) = (exact(&before, &now), exact(&now, &before));
        for delta in up.deltas.iter().chain(&down.deltas) {
            assert_eq!((delta.metric, delta.kind()), (metric, metric.kind()));
        }
        // The totals, the source and the query.
        assert_eq!(up.deltas.len(), 3, "{metric}");
        assert_eq!(down.deltas.len(), 3, "{metric}");
        let kind = metric.kind();
        assert_eq!((up.rose(kind), up.fell(kind)), (3, 0), "{metric}");
        assert_eq!((down.rose(kind), down.fell(kind)), (0, 3), "{metric}");
        let outcomes = (up.outcome(), down.outcome());
        let expected = match kind {
            Kind::Fault => (Outcome::FaultRose, Outcome::Passes),
            Kind::Input => (Outcome::OtherInput, Outcome::OtherInput),
            Kind::Information => (Outcome::Passes, Outcome::Passes),
        };
        assert_eq!(outcomes, expected, "{metric}");
        assert_eq!(up.passes(), kind == Kind::Information, "{metric}");
        assert_eq!(down.passes(), kind != Kind::Input, "{metric}");
    }
}

#[test]
fn an_input_count_that_differs_is_other_input_whatever_the_faults_did() {
    let before = one(Tally {
        uncovered: 3,
        ..quiet()
    });
    // A log that does not belong to the trace: fewer looks placed, and
    // nothing uncovered at them. It is not an improvement.
    let fewer = one(Tally {
        looks: 12,
        things: 0,
        uncovered: 0,
        ..quiet()
    });
    let unlike = exact(&before, &fewer);
    assert_eq!(unlike.fell(Kind::Fault), 3);
    assert_eq!(unlike.fell(Kind::Input), 6);
    assert_eq!(unlike.outcome(), Outcome::OtherInput);
    assert!(!unlike.passes());
    // Nor is it the build's fault when the fault counts rose.
    let more = one(Tally {
        looks: 21,
        uncovered: 9,
        ..quiet()
    });
    let unlike = exact(&before, &more);
    assert_eq!((unlike.rose(Kind::Fault), unlike.rose(Kind::Input)), (3, 3));
    assert_eq!(unlike.outcome(), Outcome::OtherInput);
}

#[test]
fn the_counts_that_explain_others_are_listed_and_never_fail() {
    let before = one(Tally {
        jumps: 6,
        corrections: 5,
        wrong_jumps: 1,
        ..quiet()
    });
    // A store that puts its subjects back: more jumps, all of them
    // corrections, and one subject kept under another prompt's name.
    let now = one(Tally {
        jumps: 9,
        corrections: 9,
        wrong_jumps: 0,
        recovered: 4,
        without_own_prompt: 7,
        created: 1,
        ..quiet()
    });
    let compared = exact(&before, &now);
    assert_eq!(
        told(&compared)[12..],
        [
            "cam/person wrong_jumps 1->0 fault fell",
            "cam/person without_own_prompt 0->7 info rose",
            "cam/person created 2->1 info fell",
            "cam/person recovered 0->4 info rose",
            "cam/person jumps 6->9 info rose",
            "cam/person corrections 5->9 info rose",
        ]
    );
    assert_eq!(compared.deltas.len(), 18);
    assert_eq!(
        (
            compared.rose(Kind::Information),
            compared.fell(Kind::Information)
        ),
        (12, 3)
    );
    assert_eq!(
        (compared.rose(Kind::Fault), compared.fell(Kind::Fault)),
        (0, 3)
    );
    assert!(compared.passes());
    // Turned round, the information fell and rose, and only the wrong
    // jump fails it.
    let back = exact(&now, &before);
    assert_eq!(
        (back.rose(Kind::Information), back.fell(Kind::Information)),
        (3, 12)
    );
    assert_eq!(back.outcome(), Outcome::FaultRose);
    let only = one(Tally {
        wrong_jumps: 0,
        corrections: 6,
        ..before.total
    });
    assert!(exact(&now, &only).passes());
}

#[test]
fn ticks_are_compared_for_the_trace_and_for_each_source() {
    let before = one(quiet());
    let now = made(201, vec![(CAM, vec![(PERSON, quiet())])]);
    let longer = exact(&before, &now);
    assert_eq!(
        told(&longer),
        [
            "*/* ticks 200->201 input rose",
            "cam/* ticks 200->201 input rose"
        ]
    );
    assert!(!longer.passes());
    assert_eq!(longer.outcome(), Outcome::OtherInput);
    let mut tolerances = Tolerances::exact();
    tolerances.set(Metric::Ticks, 1);
    let close = compare(&before, &now, &tolerances).expect("the reports compare");
    assert!(close.passes() && close.deltas.is_empty());
}

#[test]
fn a_tolerance_is_a_band_around_the_baseline() {
    let wrong = |wrong_jumps: u64| {
        one(Tally {
            jumps: 20,
            wrong_jumps,
            ..quiet()
        })
    };
    let before = wrong(10);
    let mut tolerances = Tolerances::exact();
    assert_eq!(tolerances.set(Metric::WrongJumps, 2), None);
    assert_eq!(tolerances.of(Metric::WrongJumps), 2);
    for (now, rose) in [
        (7, Some(false)),
        (8, None),
        (10, None),
        (12, None),
        (13, Some(true)),
    ] {
        let compared = compare(&before, &wrong(now), &tolerances).expect("the reports compare");
        assert_eq!(compared.deltas.first().map(Delta::rose), rose, "{now}");
        assert_eq!(compared.passes(), now <= 12, "{now}");
        // Inside the band a count that differs is no delta, and is not
        // forgotten either: it is counted, once for each of the three
        // rows that hold it. A count that is the same is neither.
        let within = if rose.is_none() && now != 10 { 3 } else { 0 };
        assert_eq!(compared.tolerated, within, "{now}");
        let differ = compared.deltas.len() as u64 + compared.tolerated;
        assert_eq!(differ, if now == 10 { 0 } else { 3 }, "{now}");
    }
    // It is that count's alone.
    let lost = one(Tally {
        jumps: 20,
        wrong_jumps: 12,
        lost: 1,
        ..quiet()
    });
    let compared = compare(&before, &lost, &tolerances).expect("the reports compare");
    assert_eq!(
        told(&compared),
        [
            "*/* lost 0->1 fault rose",
            "cam/* lost 0->1 fault rose",
            "cam/person lost 0->1 fault rose"
        ]
    );
    // An input count takes one too, and so does information.
    let more = one(Tally {
        things: 45,
        recovered: 5,
        ..quiet()
    });
    let unlike = exact(&one(quiet()), &more);
    assert_eq!(
        (unlike.rose(Kind::Input), unlike.rose(Kind::Information)),
        (3, 3)
    );
    assert_eq!(unlike.outcome(), Outcome::OtherInput);
    let mut loose = Tolerances::exact();
    loose.set(Metric::Things, 5);
    loose.set(Metric::Recovered, 5);
    let compared = compare(&one(quiet()), &more, &loose).expect("the reports compare");
    assert!(compared.passes() && compared.deltas.is_empty());
    assert_eq!(compared.tolerated, 6, "two counts in three rows");
    // Without a tolerance nothing is tolerated, whatever differs.
    assert_eq!(unlike.tolerated, 0);
    // Setting a tolerance again replaces it.
    assert_eq!(tolerances.set(Metric::WrongJumps, 0), Some(2));
    assert_eq!(
        (
            tolerances.of(Metric::WrongJumps),
            tolerances.of(Metric::Lost)
        ),
        (0, 0)
    );
}

#[test]
fn a_count_beyond_its_tolerance_rose_or_fell_and_its_kind_decides_the_outcome() {
    use Metric::{Lost, Recovered, Things};
    use Outcome::{FaultRose, OtherInput, Passes};
    for (metric, baseline, current, tolerance, rose, outcome) in [
        (Lost, 3, 3, 0, None, Passes),
        (Lost, 3, 4, 0, Some(true), FaultRose),
        (Lost, 4, 3, 0, Some(false), Passes),
        (Lost, 3, 4, 1, None, Passes),
        (Lost, 4, 3, 1, None, Passes),
        (Lost, 3, 5, 1, Some(true), FaultRose),
        (Lost, 0, u64::MAX, u64::MAX, None, Passes),
        (Lost, 0, u64::MAX, u64::MAX - 1, Some(true), FaultRose),
        (Lost, u64::MAX, 0, 0, Some(false), Passes),
        (Things, 3, 3, 0, None, Passes),
        (Things, 3, 4, 0, Some(true), OtherInput),
        (Things, 4, 3, 0, Some(false), OtherInput),
        (Things, 3, 4, 1, None, Passes),
        (Things, u64::MAX, 0, u64::MAX - 1, Some(false), OtherInput),
        (Recovered, 3, 3, 0, None, Passes),
        (Recovered, 3, 4, 0, Some(true), Passes),
        (Recovered, 4, 3, 0, Some(false), Passes),
        (Recovered, 0, u64::MAX, u64::MAX - 1, Some(true), Passes),
    ] {
        let case = format!("{metric} {baseline} -> {current} within {tolerance}");
        let mut tolerances = Tolerances::exact();
        tolerances.set(metric, tolerance);
        let before = one(with(quiet(), metric, baseline));
        let now = one(with(quiet(), metric, current));
        let compared = compare(&before, &now, &tolerances).expect("the reports compare");
        let deltas: Vec<Option<bool>> = compared.deltas.iter().map(|d| Some(d.rose())).collect();
        // In the totals, the source and the query, or in none of them.
        let expected = if rose.is_some() {
            vec![rose; 3]
        } else {
            Vec::new()
        };
        assert_eq!(deltas, expected, "{case}");
        assert_eq!(compared.outcome(), outcome, "{case}");
        for delta in &compared.deltas {
            assert_eq!(
                (delta.baseline, delta.current),
                (baseline, current),
                "{case}"
            );
            assert_eq!(delta.kind(), metric.kind(), "{case}");
        }
    }
}

#[test]
fn counts_of_certainty_are_not_compared_when_one_trace_lacks_them() {
    // The baseline's trace carried no confidence; tonight's does.
    let without = one(Tally {
        tracked: 0,
        ..quiet()
    });
    let with = one(Tally {
        tracked: 900,
        unsure: 40,
        unsure_on_a_thing: 12,
        ..quiet()
    });
    assert!(!without.certain() && with.certain());
    let gained = exact(&without, &with);
    assert_eq!(gained.uncertain, Some(Side::Baseline));
    assert!(gained.deltas.is_empty(), "{:?}", told(&gained));
    assert!(gained.passes());
    // Three counts fewer in each of the three rows.
    assert_eq!(gained.compared, 71 - 9);
    assert!(!gained.lacks_certainty());
    // The other way round nothing fell either: an absence is no zero.
    // But the report cannot show a fault count its baseline has, and is
    // not passed for that: other input, with nothing else differing.
    let dropped = exact(&with, &without);
    assert_eq!(dropped.uncertain, Some(Side::Current));
    assert!(dropped.deltas.is_empty() && dropped.absent.is_empty());
    assert!(dropped.lacks_certainty());
    assert_eq!(dropped.outcome(), Outcome::OtherInput);
    assert_eq!(dropped.compared, 62);
    // The other counts are compared as ever.
    let lost = one(Tally {
        tracked: 900,
        unsure_on_a_thing: 12,
        lost: 1,
        ..quiet()
    });
    let compared = exact(&without, &lost);
    assert_eq!(compared.uncertain, Some(Side::Baseline));
    assert_eq!(
        told(&compared),
        [
            "*/* lost 0->1 fault rose",
            "cam/* lost 0->1 fault rose",
            "cam/person lost 0->1 fault rose"
        ]
    );
    assert_eq!(compared.outcome(), Outcome::FaultRose);
}

#[test]
fn counts_of_certainty_are_compared_when_both_traces_carry_them_or_neither() {
    let doubts = |unsure: u64, unsure_on_a_thing: u64| {
        one(Tally {
            tracked: 900,
            unsure,
            unsure_on_a_thing,
            ..quiet()
        })
    };
    let compared = exact(&doubts(43, 10), &doubts(182, 150));
    assert_eq!(compared.uncertain, None);
    assert_eq!(
        told(&compared),
        [
            "*/* unsure_on_a_thing 10->150 fault rose",
            "*/* unsure 43->182 info rose",
            "cam/* unsure_on_a_thing 10->150 fault rose",
            "cam/* unsure 43->182 info rose",
            "cam/person unsure_on_a_thing 10->150 fault rose",
            "cam/person unsure 43->182 info rose",
        ]
    );
    assert_eq!(compared.outcome(), Outcome::FaultRose);
    assert_eq!(compared.compared, 71);
    // More doubts about boxes on nothing are information, and pass.
    let right = exact(&doubts(43, 10), &doubts(182, 10));
    assert_eq!(
        (right.rose(Kind::Information), right.rose(Kind::Fault)),
        (3, 0)
    );
    assert!(right.passes());
    // Fewer ticks with a confidence is not a trace without one.
    let fewer = one(Tally {
        tracked: 1,
        ..quiet()
    });
    let compared = exact(&one(quiet()), &fewer);
    assert_eq!(compared.uncertain, None);
    assert_eq!(compared.fell(Kind::Information), 3);
    // Neither trace carried one: the three counts are compared, and are
    // equal at nothing.
    let none = one(Tally {
        tracked: 0,
        ..quiet()
    });
    let compared = exact(&none, &none);
    assert_eq!((compared.uncertain, compared.compared), (None, 71));
    assert!(compared.deltas.is_empty());
}

#[test]
fn a_source_that_one_report_lacks_is_listed_and_is_other_input() {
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
    assert_eq!(gone.outcome(), Outcome::OtherInput);
    // Its looks are missing from the totals as well.
    assert!(told(&gone).contains(&"*/* looks 40->20 input fell".to_string()));
    // The other way round it is the baseline that lacks it.
    let come = exact(&alone, &both);
    assert_eq!(come.absent.len(), 1);
    assert_eq!(come.absent[0].from, Side::Baseline);
    assert!(!come.passes());
    // A source with nothing counted on it is still a source: with every
    // count equal, the two are of other input for it alone.
    let idle = made(200, vec![cam(), ("side", Vec::new())]);
    let gone = exact(&idle, &alone);
    assert!(gone.deltas.is_empty());
    assert_eq!(gone.absent.len(), 1);
    assert!(!gone.passes());
    assert_eq!(gone.outcome(), Outcome::OtherInput);
}

#[test]
fn a_query_that_one_report_lacks_is_listed_and_is_other_input() {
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
    assert_eq!(gone.outcome(), Outcome::OtherInput);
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
    let none = Tolerances::exact();
    for version in [0, 1, 3] {
        let mut old = good.clone();
        old.version = version;
        let err = compare(&old, &good, &none).unwrap_err();
        assert_eq!(
            err,
            CompareError::Version {
                which: "baseline",
                found: version
            }
        );
        assert_eq!(
            err.to_string(),
            format!(
                "the baseline is of format version {version}, and this build compares version 2"
            )
        );
        assert_eq!(
            compare(&good, &old, &none),
            Err(CompareError::Version {
                which: "report",
                found: version
            })
        );
    }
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
    // Each of the newer thresholds is a rule like the others.
    for change in [
        (|r: &mut Rules| r.thing_iou = 0.6) as fn(&mut Rules),
        |r| r.look_reach_ns = 1_000_000_000,
        |r| r.unsure_below = 0.4,
    ] {
        let mut other = good.clone();
        change(&mut other.rules);
        let err = compare(&good, &other, &none).unwrap_err();
        assert!(matches!(err, CompareError::Rules(_)), "{err}");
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
    // The ticks are a report's and a source's, not a tally's; every
    // count of a tally is compared.
    assert!(names.remove("ticks"));
    assert_eq!(names, fields);
    for metric in Metric::ALL {
        assert_eq!(Metric::named(metric.name()), Some(metric));
        assert_eq!(metric.to_string(), metric.name());
    }
    // No name of the version before, and nothing that is not a count.
    for unknown in [
        "",
        "coverage",
        "covered",
        "Looks",
        "looks ",
        "detections",
        "detections_ignored",
        "uncovered_under_other",
    ] {
        assert_eq!(Metric::named(unknown), None, "{unknown:?}");
    }
}

#[test]
fn every_metric_is_of_one_kind_in_the_order_they_are_compared() {
    let of = |kind: Kind| -> Vec<&str> {
        let metrics = Metric::ALL.into_iter().filter(|m| m.kind() == kind);
        metrics.map(Metric::name).collect()
    };
    assert_eq!(
        of(Kind::Input),
        [
            "ticks",
            "looks",
            "looks_unplaced",
            "things",
            "boxes_ignored"
        ]
    );
    assert_eq!(
        of(Kind::Fault),
        [
            "uncovered",
            "doubled",
            "on_nothing",
            "on_nothing_episodes",
            "on_nothing_longest",
            "new_numbers",
            "wrong_jumps",
            "lost",
            "retired_late",
            "unsure_on_a_thing",
        ]
    );
    assert_eq!(
        of(Kind::Information),
        [
            "chains",
            "without_own_prompt",
            "created",
            "retired",
            "recovered",
            "jumps",
            "corrections",
            "tracked",
            "unsure",
        ]
    );
    // The inputs come first, then the faults, then the information.
    let order = |kind: Kind| KINDS.iter().position(|k| *k == kind);
    let kinds: Vec<Option<usize>> = Metric::ALL.into_iter().map(|m| order(m.kind())).collect();
    assert!(kinds.windows(2).all(|w| w[0] <= w[1]), "{kinds:?}");
    // The counts made from the tracker's confidence.
    let certainty: Vec<&str> = Metric::ALL
        .into_iter()
        .filter(|m| m.of_certainty())
        .map(Metric::name)
        .collect();
    assert_eq!(certainty, ["unsure_on_a_thing", "tracked", "unsure"]);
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
        assert_eq!(compared.compared, 71);
    }
}
