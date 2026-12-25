//! The report's sums, its derived values and its JSON.

use super::*;
use crate::consistency::testkit::{
    CAM, PERSON, SPEAKER, confidences, look, made, person, report, report_with, subject, tick,
};

/// A tally whose every field has another number, counted up from `base`.
fn every(base: u64) -> Tally {
    Tally {
        looks: base + 1,
        looks_unplaced: base + 2,
        things: base + 3,
        boxes_ignored: base + 4,
        created: base + 5,
        retired: base + 6,
        retired_late: base + 7,
        lost: base + 8,
        recovered: base + 9,
        jumps: base + 10,
        corrections: base + 11,
        wrong_jumps: base + 12,
        tracked: base + 13,
        unsure: base + 14,
        unsure_on_a_thing: base + 15,
        uncovered: base + 16,
        without_own_prompt: base + 17,
        doubled: base + 18,
        on_nothing: base + 19,
        on_nothing_episodes: base + 20,
        on_nothing_longest: base + 21,
        chains: base + 22,
        new_numbers: base + 23,
    }
}

#[test]
fn a_sum_adds_every_count_and_takes_the_longest_episode() {
    let mut sum = every(0);
    sum.add(&every(100));
    let expected = Tally {
        looks: 102,
        looks_unplaced: 104,
        things: 106,
        boxes_ignored: 108,
        created: 110,
        retired: 112,
        retired_late: 114,
        lost: 116,
        recovered: 118,
        jumps: 120,
        corrections: 122,
        wrong_jumps: 124,
        tracked: 126,
        unsure: 128,
        unsure_on_a_thing: 130,
        uncovered: 132,
        without_own_prompt: 134,
        doubled: 136,
        on_nothing: 138,
        on_nothing_episodes: 140,
        // The larger of 21 and 121, not their sum.
        on_nothing_longest: 121,
        chains: 144,
        new_numbers: 146,
    };
    assert_eq!(sum, expected);
    sum.add(&Tally::default());
    assert_eq!(sum, expected, "adding nothing changes nothing");
}

#[test]
fn a_sum_too_large_for_its_type_stays_at_the_top() {
    // The largest tally `every` can make: its last field is the largest
    // number there is.
    let mut sum = every(u64::MAX - 23);
    sum.add(&every(100));
    assert_eq!(
        (sum.looks, sum.jumps, sum.uncovered, sum.new_numbers),
        (u64::MAX, u64::MAX, u64::MAX, u64::MAX),
        "no count wraps round to a small one"
    );
    assert_eq!(sum.on_nothing_longest, u64::MAX - 2, "still the larger");
}

#[test]
fn the_jumps_not_judged_are_those_that_are_neither_correction_nor_wrong() {
    let of = |jumps: u64, corrections: u64, wrong_jumps: u64| Tally {
        jumps,
        corrections,
        wrong_jumps,
        ..Tally::default()
    };
    assert_eq!(Tally::default().jumps_unjudged(), 0);
    assert_eq!(of(5, 2, 1).jumps_unjudged(), 2);
    assert_eq!(of(5, 5, 0).jumps_unjudged(), 0);
    assert_eq!(of(5, 0, 0).jumps_unjudged(), 5);
    // A tally nobody counted, with more judged than there are: nothing
    // is left, and nothing wraps round.
    assert_eq!(of(1, 5, 0).jumps_unjudged(), 0);
    assert_eq!(of(1, 1, u64::MAX).jumps_unjudged(), 0);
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
    // and 2 + 102); a report made by hand has nothing else under two
    // prompts, so everything else adds up.
    assert_eq!((cam.total.looks, cam.total.looks_unplaced), (101, 102));
    assert_eq!((cam.total.things, cam.total.new_numbers), (106, 146));
    assert_eq!(cam.total.on_nothing_longest, 121);
    assert_eq!(cam.ticks, 10);
}

#[test]
fn a_source_counts_once_what_several_prompts_share() {
    // Three looks for both prompts found three things: one that both
    // boxed, uncovered, in a chain that changed its number, and one more
    // of each prompt, the person's in a chain.
    let shared = Tally {
        looks: 3,
        things: 2,
        uncovered: 1,
        without_own_prompt: 1,
        chains: 1,
        new_numbers: 1,
        ..Tally::default()
    };
    let mut counts = Counts::default();
    *counts.row(&QueryId(PERSON.into())) = Tally {
        chains: 2,
        created: 2,
        doubled: 1,
        on_nothing: 2,
        on_nothing_episodes: 1,
        on_nothing_longest: 2,
        ..shared
    };
    *counts.row(&QueryId(SPEAKER.into())) = Tally {
        created: 1,
        on_nothing: 1,
        on_nothing_episodes: 1,
        on_nothing_longest: 1,
        ..shared
    };
    *counts.whole() = Tally {
        looks: 3,
        things: 3,
        uncovered: 1,
        chains: 2,
        new_numbers: 1,
        // Nothing else of the source's own counts is read.
        created: 99,
        without_own_prompt: 99,
        doubled: 99,
        ..Tally::default()
    };
    let cam = SourceScore::new(SourceId(CAM.into()), 30, counts);
    assert_eq!(
        cam.total,
        Tally {
            // The source's own: not 6, 4, 2, 3 and 2.
            looks: 3,
            things: 3,
            uncovered: 1,
            chains: 2,
            new_numbers: 1,
            // The sums of the rows, and the longest of them.
            created: 3,
            without_own_prompt: 2,
            doubled: 1,
            on_nothing: 3,
            on_nothing_episodes: 2,
            on_nothing_longest: 2,
            ..Tally::default()
        }
    );
    assert_eq!(cam.queries.len(), 2);
    assert_eq!(cam.ticks, 30);
    // A source nothing was counted on has no rows and no counts.
    let idle = SourceScore::new(SourceId(CAM.into()), 0, Counts::default());
    assert_eq!((idle.total, idle.queries.len()), (Tally::default(), 0));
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
    assert_eq!(report.total.things, 3 + 13 + 103);
    assert_eq!(report.total.on_nothing_longest, 121);
    assert_eq!((report.version, report.ticks), (CONSISTENCY_VERSION, 10));
    assert_eq!(report.span_ns, 1_000_000_000);
    assert_eq!(report.rules, Rules::default());
    // No sources: nothing counted.
    let empty = made(0, Vec::new());
    assert_eq!((empty.total, empty.sources.len()), (Tally::default(), 0));
}

#[test]
fn a_report_is_certain_when_its_trace_carried_a_confidence() {
    let trace = [
        tick(1, vec![subject(1, person(0.3))]),
        tick(2, vec![subject(1, person(0.3))]),
    ];
    let looks = [look(1, &[person(0.3)])];
    let without = report(&trace, &looks);
    assert!(!without.certain());
    assert_eq!((without.total.tracked, without.total.unsure), (0, 0));
    // One confidence on one tick is enough, sure or not.
    for confidence in [0.9, 0.1] {
        let with = report_with(&trace, &confidences(&[(2, 1, confidence)]), &looks);
        assert!(with.certain(), "{confidence}");
        assert_eq!(with.total.tracked, 1);
    }
    // A confidence for a subject the trace does not have is none.
    let other = report_with(&trace, &confidences(&[(2, 7, 0.9), (9, 1, 0.9)]), &looks);
    assert!(!other.certain());
    // A report made by hand goes by its count.
    let tracked = Tally {
        tracked: 1,
        ..Tally::default()
    };
    assert!(made(3, vec![(CAM, vec![(PERSON, tracked)])]).certain());
    assert!(!made(3, vec![(CAM, vec![(PERSON, Tally::default())])]).certain());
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
    assert_eq!(value["version"], 2);
    assert_eq!(value["ticks"], 2);
    assert_eq!(value["span_ns"], 100_000_000);
    assert_eq!(value["rules"]["on_iou"], 0.3);
    assert_eq!(value["rules"]["thing_iou"], 0.5);
    assert_eq!(value["rules"]["look_reach_ns"], 3_000_000_000_u64);
    assert_eq!(value["rules"]["unsure_below"], 0.5);
    assert_eq!(value["rules"]["warm_up_ns"], 60_000_000_000_u64);
    let rules = value["rules"].as_object().expect("the rules are an object");
    assert_eq!(rules.len(), 9);
    assert_eq!(value["total"]["things"], 2);
    assert_eq!(value["sources"][0]["source"], CAM);
    assert_eq!(value["sources"][0]["ticks"], 2);
    let row = &value["sources"][0]["queries"][0];
    assert_eq!(row["query"], PERSON);
    assert_eq!(row["counts"]["uncovered"], 1);
    assert_eq!(row["counts"]["created"], 1);
    // Every count of a tally is in the file, and nothing else.
    let counts = row["counts"].as_object().expect("the counts are an object");
    assert_eq!(counts.len(), 23);
    assert!(counts.values().all(serde_json::Value::is_u64));
}

/// The start of a report as the build before this one wrote it: version
/// 1, whose counts were of boxes and not of things.
const VERSION_1: &str = r#"{
  "version": 1,
  "rules": {
    "on_iou": 0.3,
    "double_iou": 0.5,
    "narrow_width": 0.02,
    "jump_widths": 0.5,
    "chain_looks": 3,
    "warm_up_ns": 60000000000
  },
  "ticks": 300,
  "span_ns": 9966666567,
  "total": {
    "looks": 75,
    "looks_unplaced": 0,
    "detections": 225,
    "detections_ignored": 0,
    "created": 3,
    "retired": 0,
    "retired_late": 0,
    "lost": 0,
    "recovered": 0,
    "jumps": 29,
    "uncovered": 7,
    "uncovered_under_other": 0,
    "doubled": 8,
    "on_nothing": 0,
    "on_nothing_episodes": 0,
    "on_nothing_longest": 0,
    "chains": 9,
    "new_numbers": 2
  },
  "sources": []
}
"#;

#[test]
fn a_report_of_another_version_is_refused() {
    let text = made(3, vec![(CAM, vec![(PERSON, every(0))])]).to_json();
    assert_eq!(text.matches("\"version\": 2").count(), 1);
    let with = |version: &str| text.replace("\"version\": 2", &format!("\"version\": {version}"));
    assert_eq!(
        Report::from_json(&with("3")),
        Err("format version 3 is not supported (this build reads 2)".to_string())
    );
    // An older one says what to do about it: its numbers were counted
    // by other definitions, and cannot be read as this build's.
    let older = "its counts were defined differently, so score that run again with this build";
    for version in ["1", "0"] {
        assert_eq!(
            Report::from_json(&with(version)),
            Err(format!(
                "format version {version} is not supported (this build reads 2): {older}"
            ))
        );
    }
    // Larger than a version can be: still a version this build lacks.
    let err = Report::from_json(&with("4294967297")).unwrap_err();
    assert!(err.starts_with("format version 4294967297"), "{err}");
    // No version that is a whole number.
    for bad in ["\"2\"", "-1", "1.5", "null", "[2]"] {
        assert_eq!(
            Report::from_json(&with(bad)),
            Err("no format version".to_string()),
            "{bad}"
        );
    }
    let without = text.replace("\"version\": 2,", "");
    assert_eq!(
        Report::from_json(&without),
        Err("no format version".to_string())
    );
}

#[test]
fn a_report_of_the_version_before_is_refused_for_its_version() {
    // The file itself, as the older build wrote it: it is refused for
    // its version, with what to do, and not for the first of its fields
    // that this build does not know.
    assert_eq!(
        Report::from_json(VERSION_1),
        Err(
            "format version 1 is not supported (this build reads 2): its counts were defined \
             differently, so score that run again with this build"
                .to_string()
        )
    );
    // Passed off as this build's, it is refused for what it holds.
    let passed_off = VERSION_1.replace("\"version\": 1", "\"version\": 2");
    let err = Report::from_json(&passed_off).unwrap_err();
    assert!(err.contains("missing field `thing_iou`"), "{err}");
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
    let missing = text.replacen("\"doubled\": 18,", "", 1);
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
        "{\"version\": 2}",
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
