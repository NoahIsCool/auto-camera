//! The report's sums, its derived values and its JSON.

use super::*;
use crate::consistency::testkit::{CAM, PERSON, look, made, person, report, subject, tick};

/// A tally whose every field has another number, counted up from `base`.
fn every(base: u64) -> Tally {
    Tally {
        looks: base + 1,
        looks_unplaced: base + 2,
        detections: base + 3,
        detections_ignored: base + 4,
        created: base + 5,
        retired: base + 6,
        retired_late: base + 7,
        lost: base + 8,
        recovered: base + 9,
        jumps: base + 10,
        uncovered: base + 11,
        uncovered_under_other: base + 12,
        doubled: base + 13,
        on_nothing: base + 14,
        on_nothing_episodes: base + 15,
        on_nothing_longest: base + 16,
        chains: base + 17,
        new_numbers: base + 18,
    }
}

#[test]
fn a_sum_adds_every_count_and_takes_the_longest_episode() {
    let mut sum = every(0);
    sum.add(&every(100));
    let expected = Tally {
        looks: 102,
        looks_unplaced: 104,
        detections: 106,
        detections_ignored: 108,
        created: 110,
        retired: 112,
        retired_late: 114,
        lost: 116,
        recovered: 118,
        jumps: 120,
        uncovered: 122,
        uncovered_under_other: 124,
        doubled: 126,
        on_nothing: 128,
        on_nothing_episodes: 130,
        // The larger of 16 and 116, not their sum.
        on_nothing_longest: 116,
        chains: 134,
        new_numbers: 136,
    };
    assert_eq!(sum, expected);
    sum.add(&Tally::default());
    assert_eq!(sum, expected, "adding nothing changes nothing");
}

#[test]
fn a_sum_too_large_for_its_type_stays_at_the_top() {
    // The largest tally `every` can make: its last field is the largest
    // number there is.
    let mut sum = every(u64::MAX - 18);
    sum.add(&every(100));
    assert_eq!(
        (sum.looks, sum.jumps, sum.uncovered, sum.new_numbers),
        (u64::MAX, u64::MAX, u64::MAX, u64::MAX),
        "no count wraps round to a small one"
    );
    assert_eq!(sum.on_nothing_longest, u64::MAX - 2, "still the larger");
}

#[test]
fn a_source_counts_each_of_its_looks_once() {
    let report = made(
        10,
        vec![(CAM, vec![(PERSON, every(100)), ("mic", every(0))])],
    );
    let cam = report.source(CAM).expect("the source is there");
    // Rows are sorted by query.
    let names: Vec<&str> = cam.queries.iter().map(|q| q.query.0.as_str()).collect();
    assert_eq!(names, ["mic", PERSON]);
    assert_eq!(cam.query("mic"), Some(&every(0)));
    assert_eq!(cam.query(PERSON), Some(&every(100)));
    assert_eq!(cam.query("guitar"), None);
    // The looks are the source's own, not the sum of its rows (1 + 101
    // and 2 + 102); everything else adds up.
    assert_eq!((cam.total.looks, cam.total.looks_unplaced), (101, 102));
    assert_eq!((cam.total.detections, cam.total.new_numbers), (106, 136));
    assert_eq!(cam.total.on_nothing_longest, 116);
    assert_eq!(cam.ticks, 10);
}

#[test]
fn a_report_sums_its_sources() {
    let report = made(
        10,
        vec![
            ("side", vec![(PERSON, every(100))]),
            (CAM, vec![(PERSON, every(0)), ("mic", every(10))]),
        ],
    );
    let ids: Vec<&str> = report.sources.iter().map(|s| s.source.0.as_str()).collect();
    assert_eq!(ids, [CAM, "side"]);
    assert!(report.source("stage").is_none());
    // cam has 11 looks (its row with most) and side 101.
    assert_eq!(report.total.looks, 112);
    assert_eq!(report.total.detections, 3 + 13 + 103);
    assert_eq!(report.total.on_nothing_longest, 116);
    assert_eq!((report.version, report.ticks), (CONSISTENCY_VERSION, 10));
    assert_eq!(report.span_ns, 1_000_000_000);
    assert_eq!(report.rules, Rules::default());
    // No sources: nothing counted.
    let empty = made(0, Vec::new());
    assert_eq!((empty.total, empty.sources.len()), (Tally::default(), 0));
}

#[test]
fn coverage_is_the_share_of_detections_with_a_subject_on_them() {
    assert_eq!(Tally::default().coverage(), None);
    let of = |detections: u64, uncovered: u64| Tally {
        detections,
        uncovered,
        ..Tally::default()
    };
    assert_eq!(of(4, 1).coverage(), Some(0.75));
    assert_eq!(of(4, 0).coverage(), Some(1.0));
    assert_eq!(of(4, 4).coverage(), Some(0.0));
    // A tally nobody counted, with more uncovered than there is: the
    // share stays in its range.
    assert_eq!(of(1, 5).coverage(), Some(0.0));
    assert_eq!(of(0, 5).coverage(), None);
}

#[test]
fn late_retirements_are_a_rate_over_the_time_after_the_warm_up() {
    // Three minutes of trace: two of them after the warm-up.
    let mut report = made(1800, Vec::new());
    let three = Tally {
        retired_late: 3,
        ..Tally::default()
    };
    assert_eq!(report.late(), Duration::from_secs(120));
    assert_eq!(report.retired_per_minute(&three), Some(1.5));
    assert_eq!(report.retired_per_minute(&Tally::default()), Some(0.0));
    // A second after the warm-up, one retirement is sixty a minute.
    report.span_ns = 61_000_000_000;
    let rate = report.retired_per_minute(&Tally {
        retired_late: 1,
        ..Tally::default()
    });
    assert!(rate.is_some_and(|r| (r - 60.0).abs() < 1e-9), "{rate:?}");
    // No longer than the warm-up: no time to divide by, so no rate.
    for span_ns in [60_000_000_000, 59_999_999_999, 0] {
        report.span_ns = span_ns;
        assert_eq!(report.late(), Duration::ZERO);
        assert_eq!(report.retired_per_minute(&three), None);
    }
    // Without a warm-up the whole trace counts.
    report.rules.warm_up_ns = 0;
    report.span_ns = 120_000_000_000;
    assert_eq!(report.retired_per_minute(&three), Some(1.5));
}

#[test]
fn a_span_too_long_for_its_field_saturates() {
    let report = Report::new(Rules::default(), 0, Duration::MAX, Vec::new());
    assert_eq!(report.span_ns, u64::MAX);
    assert_eq!(Report::from_json(&report.to_json()), Ok(report));
}

#[test]
fn a_report_reads_back_equal_from_its_json() {
    let trace = [tick(1, vec![]), tick(2, vec![subject(1, person(0.3))])];
    let looks = [look(1, &[person(0.3)]), look(2, &[person(0.3)])];
    let scored = report(&trace, &looks);
    let text = scored.to_json();
    assert!(text.ends_with("}\n"), "one document, ending in a newline");
    assert_eq!(Report::from_json(&text), Ok(scored.clone()));
    assert_eq!(report(&trace, &looks).to_json(), text, "equal bytes");
    // What a reader of the file finds, by name.
    let value: serde_json::Value = serde_json::from_str(&text).expect("the report is JSON");
    assert_eq!(value["version"], 1);
    assert_eq!(value["ticks"], 2);
    assert_eq!(value["span_ns"], 100_000_000);
    assert_eq!(value["rules"]["on_iou"], 0.3);
    assert_eq!(value["rules"]["warm_up_ns"], 60_000_000_000_u64);
    assert_eq!(value["total"]["detections"], 2);
    assert_eq!(value["sources"][0]["source"], CAM);
    assert_eq!(value["sources"][0]["ticks"], 2);
    let row = &value["sources"][0]["queries"][0];
    assert_eq!(row["query"], PERSON);
    assert_eq!(row["counts"]["uncovered"], 1);
    assert_eq!(row["counts"]["created"], 1);
    // Every count of a tally is in the file, and nothing else.
    let counts = row["counts"].as_object().expect("the counts are an object");
    assert_eq!(counts.len(), 18);
    assert!(counts.values().all(serde_json::Value::is_u64));
}

#[test]
fn a_report_of_another_version_is_refused() {
    let text = made(3, vec![(CAM, vec![(PERSON, every(0))])]).to_json();
    assert_eq!(text.matches("\"version\": 1").count(), 1);
    let with = |version: &str| text.replace("\"version\": 1", &format!("\"version\": {version}"));
    assert_eq!(
        Report::from_json(&with("2")),
        Err("format version 2 is not supported (this build reads 1)".to_string())
    );
    assert_eq!(
        Report::from_json(&with("0")),
        Err("format version 0 is not supported (this build reads 1)".to_string())
    );
    // Larger than a version can be: still a version this build lacks.
    let err = Report::from_json(&with("4294967297")).unwrap_err();
    assert!(err.starts_with("format version 4294967297"), "{err}");
    // No version that is a whole number.
    for bad in ["\"1\"", "-1", "1.5", "null", "[1]"] {
        assert_eq!(
            Report::from_json(&with(bad)),
            Err("no format version".to_string()),
            "{bad}"
        );
    }
    let without = text.replace("\"version\": 1,", "");
    assert_eq!(
        Report::from_json(&without),
        Err("no format version".to_string())
    );
}

#[test]
fn a_report_this_build_cannot_read_is_refused_with_the_place() {
    let text = made(3, vec![(CAM, vec![(PERSON, every(0))])]).to_json();
    // A count this build does not know: the error says where it is.
    let unknown = text.replacen("\"looks\": 1,", "\"glances\": 7, \"looks\": 1,", 1);
    assert_ne!(unknown, text);
    let err = Report::from_json(&unknown).unwrap_err();
    assert!(err.contains("unknown field `glances`"), "{err}");
    assert!(err.contains("line "), "{err}");
    // A count that is not there.
    let missing = text.replacen("\"doubled\": 13,", "", 1);
    assert_ne!(missing, text);
    let err = Report::from_json(&missing).unwrap_err();
    assert!(err.contains("missing field `doubled`"), "{err}");
    // A count is a whole number, not below zero.
    for bad in [
        "-1",
        "1.5",
        "\"5\"",
        "null",
        "1e400",
        "18446744073709551616",
    ] {
        let wrong = text.replacen("\"created\": 5", &format!("\"created\": {bad}"), 1);
        assert_ne!(wrong, text);
        assert!(Report::from_json(&wrong).is_err(), "{bad}");
    }
    // Rules no run could have been counted by.
    let rules = text.replace("\"on_iou\": 0.3", "\"on_iou\": 0.0");
    assert_eq!(
        Report::from_json(&rules),
        Err("the rules are invalid: on_iou must be in (0, 1]".to_string())
    );
    let rules = text.replace("\"chain_looks\": 3", "\"chain_looks\": 0");
    assert_eq!(
        Report::from_json(&rules),
        Err("the rules are invalid: chain_looks must be at least 1".to_string())
    );
    // Not a report at all.
    for bad in [
        "",
        "   ",
        "{",
        "[]",
        "null",
        "42",
        "{\"version\": 1}",
        "\u{0}",
    ] {
        assert!(Report::from_json(bad).is_err(), "{bad:?}");
    }
    // Two documents in one file.
    let twice = format!("{text}{text}");
    assert!(Report::from_json(&twice).is_err());
}

#[test]
fn rows_out_of_order_or_listed_twice_are_refused() {
    let two = made(
        3,
        vec![
            (CAM, vec![("mic", every(0)), (PERSON, every(10))]),
            ("side", vec![(PERSON, every(20))]),
        ],
    );
    assert_eq!(Report::from_json(&two.to_json()), Ok(two.clone()));
    let sources = "the sources are not in the order of their ids, each once";
    let mut swapped = two.clone();
    swapped.sources.swap(0, 1);
    assert_eq!(
        Report::from_json(&swapped.to_json()),
        Err(sources.to_string())
    );
    let mut twice = two.clone();
    twice.sources.push(two.sources[1].clone());
    assert_eq!(
        Report::from_json(&twice.to_json()),
        Err(sources.to_string())
    );
    let queries = "the queries of source \"cam\" are not in the order of their ids, each once";
    let mut swapped = two.clone();
    swapped.sources[0].queries.swap(0, 1);
    assert_eq!(
        Report::from_json(&swapped.to_json()),
        Err(queries.to_string())
    );
    let mut twice = two.clone();
    twice.sources[0]
        .queries
        .push(two.sources[0].queries[1].clone());
    assert_eq!(
        Report::from_json(&twice.to_json()),
        Err(queries.to_string())
    );
}
