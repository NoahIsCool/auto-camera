//! The arguments, the log's lines, the refusals and the printed text of
//! `eval-score`, on runs of a few ticks written out by hand.

use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId, TrackState};
use ac_eval::trace::{
    FrameTag, SourceTrace, SubjectTrace, SwitcherTrace, TRACE_VERSION, TraceRecord,
};
use ac_vision::Detection;
use clap::CommandFactory;

use super::*;

/// Parses `args` after the program name.
fn parse(args: &[&str]) -> Result<ScoreCli, clap::Error> {
    ScoreCli::try_parse_from(std::iter::once("eval-score").chain(args.iter().copied()))
}

/// The time of tick `n`, and the PTS of the frame it shows.
fn at(n: u64) -> Duration {
    Duration::from_millis(n * 100)
}

/// A person's box with its left edge at `x`.
fn person(x: f64) -> Rect {
    Rect::new(x, 0.3, 0.1, 0.4)
}

/// Source `id` on tick `n`, with a tracking subject of `query` per box.
fn source(id: &str, n: u64, query: &str, boxes: &[Rect]) -> SourceTrace {
    SourceTrace {
        id: SourceId(id.into()),
        frame: Some(FrameTag { seq: n, pts: at(n) }),
        subjects: boxes
            .iter()
            .zip(1..)
            .map(|(bbox, id)| SubjectTrace {
                id: SubjectId(id),
                query: QueryId(query.into()),
                bbox: *bbox,
                state: TrackState::Tracking,
            })
            .collect(),
    }
}

/// The trace line of tick `n` with `sources`.
fn record(n: u64, sources: Vec<SourceTrace>) -> String {
    let record = TraceRecord {
        version: TRACE_VERSION,
        tick: n,
        pts: at(n),
        late: false,
        skipped: 0,
        sources,
        shots: Vec::new(),
        switcher: SwitcherTrace {
            program: None,
            preview: None,
            transition: None,
        },
    };
    record.to_json_line()
}

/// The log line of the pass on `source`'s frame of tick `n`, which looked
/// for `query` and found `boxes`.
fn pass(source: &str, n: u64, query: &str, boxes: &[Rect]) -> String {
    let query = QueryId(query.into());
    let detections = boxes
        .iter()
        .map(|bbox| Detection {
            query: query.clone(),
            bbox: *bbox,
            score: 0.9,
            extent: Default::default(),
        })
        .collect();
    PassRecord::new(SourceId(source.into()), n, at(n), vec![query], detections).to_json_line()
}

/// A run of four ticks of the source `stage`: one person, found at every
/// tick's look, with a subject on them from the second tick. Its trace
/// and its detection log.
fn run() -> (String, String) {
    let there = [person(0.3)];
    let trace: String = (1..=4)
        .map(|n| {
            let subjects = if n == 1 { &[][..] } else { &there[..] };
            record(n, vec![source("stage", n, "person", subjects)])
        })
        .collect();
    let passes: String = (1..=4)
        .map(|n| pass("stage", n, "person", &there))
        .collect();
    (trace, passes)
}

/// The trace `text`, called `run.jsonl`.
fn trace_of(text: &str) -> Named<'_> {
    Named {
        name: "run.jsonl",
        text,
    }
}

/// The detection log `text`, called `passes.jsonl`.
fn passes_of(text: &str) -> Named<'_> {
    Named {
        name: "passes.jsonl",
        text,
    }
}

/// The baseline `text`, called `base.json`.
fn baseline_of(text: &str) -> Named<'_> {
    Named {
        name: "base.json",
        text,
    }
}

/// The report of [`run`].
fn scored() -> Report {
    let (trace, passes) = run();
    score(trace_of(&trace), passes_of(&passes)).expect("the run scores")
}

#[test]
fn the_trace_and_the_passes_are_enough() {
    let cli = parse(&["--trace", "t.jsonl", "--passes", "p.jsonl"]).unwrap();
    assert_eq!(cli.trace, PathBuf::from("t.jsonl"));
    assert_eq!(cli.passes, PathBuf::from("p.jsonl"));
    assert_eq!((&cli.out, &cli.baseline), (&None, &None));
    assert!(cli.tolerance.is_empty());
    assert_eq!(cli.tolerances(), Ok(Tolerances::exact()));
}

#[test]
fn every_option_is_read() {
    let cli = parse(&[
        "--trace",
        "t.jsonl",
        "--passes",
        "p.jsonl",
        "--out",
        "r.json",
        "--baseline",
        "b.json",
        "--tolerance",
        "uncovered=2",
        "jumps=5",
        "--tolerance",
        "lost=1",
    ])
    .unwrap();
    assert_eq!(cli.out, Some(PathBuf::from("r.json")));
    assert_eq!(cli.baseline, Some(PathBuf::from("b.json")));
    assert_eq!(
        cli.tolerance,
        [
            (Metric::Uncovered, 2),
            (Metric::Jumps, 5),
            (Metric::Lost, 1)
        ]
    );
    let tolerances = cli.tolerances().unwrap();
    let of = |metric| tolerances.of(metric);
    assert_eq!(
        (
            of(Metric::Uncovered),
            of(Metric::Jumps),
            of(Metric::Lost),
            of(Metric::Doubled)
        ),
        (2, 5, 1, 0)
    );
}

#[test]
fn missing_or_malformed_arguments_are_refused() {
    assert!(parse(&["--passes", "p.jsonl"]).is_err(), "no trace");
    assert!(parse(&["--trace", "t.jsonl"]).is_err(), "no passes");
    let base = ["--trace", "t.jsonl", "--passes", "p.jsonl"];
    let with = |extra: &[&str]| parse(&[&base[..], extra].concat());
    assert!(with(&["--rules", "r.toml"]).is_err(), "no such option");
    assert!(with(&["more.jsonl"]).is_err(), "no such argument");
    assert!(
        with(&["--tolerance", "jumps=1"]).is_err(),
        "needs --baseline"
    );
    assert!(with(&["--baseline", "b.json", "--tolerance"]).is_err());
    for bad in [
        "jumps",
        "jumps=",
        "jumps=-1",
        "jumps=1.5",
        "jumps=many",
        "jumps=1=2",
        "jumps = 1",
        "Jumps=1",
        "=3",
        "coverage=1",
        "recovered=1",
        "jumps=18446744073709551616",
    ] {
        let parsed = with(&["--baseline", "b.json", "--tolerance", bad]);
        assert!(parsed.is_err(), "{bad:?}");
    }
    // An unknown metric is answered with the ones there are.
    let err = with(&["--baseline", "b.json", "--tolerance", "coverage=1"]).unwrap_err();
    let text = err.to_string();
    assert!(text.contains("no metric is named \"coverage\""), "{text}");
    assert!(text.contains("uncovered") && text.contains("new_numbers"));
    assert_eq!(err.exit_code(), 2);
    // A metric given twice parses, and is refused when it is asked for.
    let cli = with(&["--baseline", "b.json", "--tolerance", "jumps=1", "jumps=2"]).unwrap();
    assert_eq!(
        cli.tolerances(),
        Err("--tolerance gives jumps twice".to_string())
    );
}

#[test]
fn the_help_names_every_metric_and_what_the_exit_status_says() {
    let help = ScoreCli::command().render_long_help().to_string();
    for metric in Metric::ALL {
        assert!(help.contains(metric.name()), "{metric} is not in the help");
    }
    for part in [
        "--trace <PATH>",
        "--passes <PATH>",
        "--out <PATH>",
        "--baseline <PATH>",
        "--tolerance <METRIC=N>...",
        "Exit status: 0",
        "the file must not exist",
    ] {
        assert!(help.contains(part), "{part:?} is not in:\n{help}");
    }
}

#[test]
fn the_passes_of_a_log_become_looks_that_know_their_lines() {
    let first = pass("stage", 1, "person", &[person(0.3)]);
    let second = pass("side", 2, "mic", &[]);
    let text = [first.trim_end(), "", "   ", second.trim_end()].join("\n");
    let read = looks(&text).expect("the log reads");
    let lines: Vec<usize> = read.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [1, 4]);
    let (_, look) = &read[0];
    assert_eq!((look.source.0.as_str(), look.pts), ("stage", at(1)));
    assert_eq!(look.queries, [QueryId("person".into())]);
    assert_eq!(look.found.len(), 1);
    assert_eq!(look.found[0].query, QueryId("person".into()));
    assert_eq!(look.found[0].bbox, person(0.3));
    assert!((look.found[0].score - 0.9).abs() < 1e-6);
    let (_, look) = &read[1];
    assert_eq!((look.source.0.as_str(), look.pts), ("side", at(2)));
    assert!(look.found.is_empty());
    // A line that is no record is the error, by its number in the file.
    let err = looks(&format!("{text}\nnot json\n")).unwrap_err();
    assert_eq!(err.line, Some(5));
    assert!(
        err.to_string().starts_with("detection log line 5: "),
        "{err}"
    );
    let newer = text.replacen("\"version\":1", "\"version\":9", 1);
    let err = looks(&newer).unwrap_err();
    assert_eq!(err.line, Some(1));
    assert!(err.message.contains("format version 9"), "{err}");
    // A log with nothing in it has no looks.
    assert_eq!(looks(""), Ok(Vec::new()));
    assert_eq!(looks("\n  \n\n"), Ok(Vec::new()));
}

#[test]
fn a_trace_and_its_log_score() {
    let report = scored();
    assert_eq!((report.ticks, report.span_ns), (4, 300_000_000));
    let total = report.total;
    assert_eq!((total.looks, total.looks_unplaced), (4, 0));
    assert_eq!((total.detections, total.uncovered), (4, 1));
    assert_eq!((total.created, total.chains, total.new_numbers), (1, 1, 0));
    let stage = report.source("stage").expect("the source is scored");
    assert_eq!(stage.query("person"), Some(&total));
    // A run whose detector never answered has a trace and an empty log.
    let (trace, _) = run();
    let alone = score(trace_of(&trace), passes_of("")).expect("it scores");
    assert_eq!((alone.total.looks, alone.total.created), (0, 1));
}

#[test]
fn a_trace_that_cannot_be_scored_is_refused_by_file_and_line() {
    let (trace, passes) = run();
    let err = |trace: &str| score(trace_of(trace), passes_of(&passes)).unwrap_err();
    // A line that is no record.
    let broken = trace.replacen("\"tick\":2", "\"tick\":two", 1);
    assert_ne!(broken, trace);
    let text = err(&broken);
    assert!(text.starts_with("run.jsonl: trace line 2: "), "{text}");
    // A blank line is no record either.
    let text = err(&format!("\n{trace}"));
    assert!(text.starts_with("run.jsonl: trace line 1: "), "{text}");
    // No records at all.
    for empty in ["", "\n"] {
        let text = err(empty);
        assert!(text.starts_with("run.jsonl: "), "{text}");
    }
    assert_eq!(err(""), "run.jsonl: the trace has no records");
    // Records out of order.
    let mut lines: Vec<&str> = trace.lines().collect();
    lines.swap(1, 2);
    assert_eq!(
        err(&lines.join("\n")),
        "run.jsonl: trace line 3: tick 2 does not come after tick 3 of the line before"
    );
    // A source listed twice.
    let twice = record(
        5,
        vec![
            source("stage", 5, "person", &[]),
            source("stage", 5, "person", &[]),
        ],
    );
    assert_eq!(
        err(&format!("{trace}{twice}")),
        "run.jsonl: trace line 5: source \"stage\" is listed twice"
    );
}

#[test]
fn a_log_that_cannot_be_scored_is_refused_by_file_and_line() {
    let (trace, passes) = run();
    let err = |passes: &str| score(trace_of(&trace), passes_of(passes)).unwrap_err();
    // A line that is no pass.
    let text = err(&format!("{passes}{{\"version\":1}}\n"));
    assert!(
        text.starts_with("passes.jsonl: detection log line 5: "),
        "{text}"
    );
    // Two passes on one frame, the second after a blank line: both lines
    // are named as they are in the file.
    let first = passes.lines().next().expect("the log has lines");
    assert_eq!(
        err(&format!("{passes}\n{first}\n")),
        "passes.jsonl: detection log line 6: a second pass on the frame at 100000000 ns of \
         source \"stage\" (the first is on line 1)"
    );
    // The log of another run: none of its frames is in the trace.
    let other = passes.replace("\"source\":\"stage\"", "\"source\":\"side\"");
    assert_ne!(other, passes);
    assert_eq!(
        err(&other),
        "passes.jsonl: none of its 4 passes is on a frame of run.jsonl; this is not the log of \
         that run"
    );
    // A log that runs on after the trace still scores: the trace was cut.
    let later = pass("stage", 9, "person", &[person(0.3)]);
    let report = score(trace_of(&trace), passes_of(&format!("{passes}{later}")));
    let total = report.expect("it scores").total;
    assert_eq!((total.looks, total.looks_unplaced), (4, 1));
}

#[test]
fn no_text_makes_scoring_panic() {
    let (trace, passes) = run();
    let texts = [
        "",
        "\n",
        "{",
        "null",
        "[]",
        "{\"version\":1}",
        "{\"version\":1,\"tick\":-1}",
        "\u{0}\u{1b}[2J",
        "{\"version\":18446744073709551616}",
        "\"version\":1",
        "ÿ",
    ];
    for text in texts {
        // Whatever the answer is, it is an answer.
        let _ = score(trace_of(text), passes_of(&passes));
        let with_log = score(trace_of(&trace), passes_of(text));
        assert_eq!(with_log.is_ok(), text.trim().is_empty(), "{text:?}");
        let _ = looks(text);
        let refused = against(baseline_of(text), &scored(), &Tolerances::exact());
        assert!(refused.is_err(), "{text:?}");
    }
    // Lines cut anywhere: a file that was not written whole.
    for cut in (0..trace.len()).step_by(7) {
        if trace.is_char_boundary(cut) {
            let _ = score(trace_of(&trace[..cut]), passes_of(&passes));
        }
    }
    for cut in (0..passes.len()).step_by(7) {
        if passes.is_char_boundary(cut) {
            let _ = score(trace_of(&trace), passes_of(&passes[..cut]));
        }
    }
}

#[test]
fn a_baseline_is_read_and_compared() {
    let report = scored();
    let none = Tolerances::exact();
    let text = report.to_json();
    let same = against(baseline_of(&text), &report, &none).expect("it compares");
    assert!(same.passes() && same.deltas.is_empty());
    // Text that is no report is refused with the place.
    let err = against(baseline_of("{\n  \"version\": 1,\n  oops"), &report, &none).unwrap_err();
    assert!(err.starts_with("base.json: "), "{err}");
    assert!(err.contains("line 3"), "{err}");
    // A trace is not a report.
    let (trace, _) = run();
    assert!(against(baseline_of(&trace), &report, &none).is_err());
    // A report of another version, or counted by other rules.
    let old = text.replace("\"version\": 1", "\"version\": 0");
    assert_eq!(
        against(baseline_of(&old), &report, &none),
        Err("base.json: format version 0 is not supported (this build reads 1)".to_string())
    );
    let other = text.replace("\"on_iou\": 0.3", "\"on_iou\": 0.25");
    let err = against(baseline_of(&other), &report, &none).unwrap_err();
    assert!(
        err.starts_with("base.json: the baseline was counted by other rules ("),
        "{err}"
    );
}

#[test]
fn the_table_shows_the_counts_of_a_run() {
    let expected = "\
4 ticks over 0.3 s: 4 looks, 4 detections

at the looks    looks  detections  covered  uncovered  doubled  on_nothing  episodes  longest  chains  new_numbers
stage / person      4           4    75.0%          1        0           0         0        0       1            0

in the trace    ticks  created  retired  late  per_min  lost  recovered  jumps
stage / person      4        1        0     0        -     0          0      0
";
    assert_eq!(table(&scored()), expected);
}

#[test]
fn the_table_sums_a_source_with_queries_and_a_report_with_sources() {
    // The stage has a person with a subject on them, found at every
    // look. The side camera has a subject of the people's prompt sitting
    // on a microphone; its one look was for microphones, and found that
    // one and a box that is no box. One more pass is on a frame the side
    // camera never showed.
    let mic = Rect::new(0.6, 0.4, 0.008, 0.06);
    let trace: String = (1..=3)
        .map(|n| {
            let stage = source("stage", n, "person", &[person(0.3)]);
            let side = source("side", n, "person", &[mic]);
            record(n, vec![stage, side])
        })
        .collect();
    let mut passes: String = (1..=3)
        .map(|n| pass("stage", n, "person", &[person(0.3)]))
        .collect();
    // (A box with a NaN cannot be in a log: JSON has no such number.)
    let no_box = Rect::new(0.6, 0.4, 0.0, 0.06);
    passes.push_str(&pass("side", 2, "mic", &[mic, no_box]));
    passes.push_str(&pass("side", 9, "person", &[]));
    let report = score(trace_of(&trace), passes_of(&passes)).expect("the run scores");
    let text = table(&report);
    assert!(
        text.starts_with("3 ticks over 0.2 s: 4 looks, 4 detections\n\n"),
        "{text}"
    );
    // A row per query, a source's sum where it has two, and the sum of
    // both sources; the same rows in both tables.
    let labels = |title: &str| -> Vec<String> {
        text.lines()
            .skip_while(|line| !line.starts_with(title))
            .take_while(|line| !line.is_empty())
            .map(|line| line.split("  ").next().unwrap_or("").to_string())
            .collect()
    };
    let rows = [
        "side / mic",
        "side / person",
        "side / (all)",
        "stage / person",
        "(all)",
    ];
    assert_eq!(labels("at the looks")[1..], rows);
    assert_eq!(labels("in the trace")[1..], rows);
    // A share of no detections is a dash, and so is a rate over no time.
    let row = |start: &str, last: bool| -> Vec<String> {
        let mut found = text.lines().filter(|line| line.starts_with(start));
        let line = if last {
            found.next_back()
        } else {
            found.next()
        };
        let cells = line.unwrap_or("").split_whitespace();
        cells.skip(3).map(str::to_string).collect()
    };
    assert_eq!(row("side / person", false)[..4], ["0", "0", "-", "0"]);
    assert_eq!(row("side / mic", false)[..4], ["1", "1", "0.0%", "1"]);
    assert_eq!(row("side / person", true)[..5], ["3", "1", "0", "0", "-"]);
    // Each thing left out has its line under the tables.
    assert!(
        text.ends_with(
            "\n\npasses on no frame of the trace, left out: 1\n\
             boxes ignored (not finite, without a size, or with a score that is no number): 1\n\
             uncovered detections under a subject of another prompt: 1\n"
        ),
        "{text}"
    );
}

#[test]
fn late_retirements_are_shown_per_minute() {
    // Three minutes at a record a second; the subject goes after two.
    let there = [person(0.3)];
    let trace: String = (0..=1800)
        .step_by(10)
        .map(|n| {
            let there = if n < 1200 { &there[..] } else { &[] };
            record(n + 1, vec![source("stage", n + 1, "person", there)])
        })
        .collect();
    let report = score(trace_of(&trace), passes_of("")).expect("it scores");
    assert_eq!((report.total.retired, report.total.retired_late), (1, 1));
    let text = table(&report);
    let row = text
        .lines()
        .rfind(|line| line.starts_with("stage / person"))
        .expect("the row is there");
    let cells: Vec<&str> = row.split_whitespace().collect();
    // stage / person, ticks, created, retired, late, per_min, ...
    assert_eq!(cells[3..8], ["181", "1", "1", "1", "0.50"]);
}

#[test]
fn a_comparison_tells_each_change_once() {
    let report = scored();
    let none = Tolerances::exact();
    let text = report.to_json();
    let told = |baseline: &str| {
        let compared = against(baseline_of(baseline), &report, &none).expect("it compares");
        (compared.passes(), verdicts(&compared, "base.json"))
    };
    assert_eq!(
        told(&text),
        (true, "against base.json: equal\n".to_string())
    );
    // The baseline had nothing uncovered: the run is worse, and the
    // change is told in its query's row, not again in the totals.
    let better = text.replace("\"uncovered\": 1", "\"uncovered\": 0");
    assert_eq!(better.matches("\"uncovered\": 0").count(), 3);
    assert_eq!(
        told(&better),
        (
            false,
            "against base.json: worse (1 worse, 0 changed, 0 better)\n  \
             worse  stage / person  uncovered  0  ->  1\n"
                .to_string()
        )
    );
    // The baseline had more of them: better, which passes.
    let worse = text.replace("\"uncovered\": 1", "\"uncovered\": 12");
    assert_eq!(
        told(&worse),
        (
            true,
            "against base.json: better (0 worse, 0 changed, 1 better)\n  \
             better  stage / person  uncovered  12  ->  1\n"
                .to_string()
        )
    );
    // Another trace length: the ticks are a source's and the report's,
    // and the source's row tells it.
    let longer = text.replace("\"ticks\": 4", "\"ticks\": 5");
    assert_eq!(
        told(&longer),
        (
            false,
            "against base.json: not the same input (0 worse, 1 changed, 0 better)\n  \
             changed  stage / (all)  ticks  5  ->  4\n"
                .to_string()
        )
    );
}

#[test]
fn a_total_that_is_worse_beside_rows_that_are_not_is_told() {
    // With a tolerance of one uncovered detection, four prompts with one
    // more each are equal and a fifth with two fewer is better; their
    // sum, two more, is worse. No row says so, so the total has to, and
    // the outcome is the one the exit status gives. (Every other count
    // is the same on both sides.)
    let mut base: serde_json::Value = serde_json::from_str(&scored().to_json()).expect("JSON");
    let person = base["sources"][0]["queries"][0].clone();
    let queries = base["sources"][0]["queries"]
        .as_array_mut()
        .expect("the queries");
    for (i, name) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let mut row = person.clone();
        row["query"] = name.into();
        queries.insert(i, row);
    }
    let with = |rows: [u64; 5]| {
        let mut value = base.clone();
        for (i, count) in rows.into_iter().enumerate() {
            value["sources"][0]["queries"][i]["counts"]["uncovered"] = count.into();
        }
        let sum: u64 = rows.iter().sum();
        value["total"]["uncovered"] = sum.into();
        value["sources"][0]["total"]["uncovered"] = sum.into();
        serde_json::to_string_pretty(&value).expect("it serializes")
    };
    let (before, now) = (with([0, 0, 0, 0, 5]), with([1, 1, 1, 1, 3]));
    let report = Report::from_json(&now).expect("the edited report reads");
    let mut tolerances = Tolerances::exact();
    tolerances.set(Metric::Uncovered, 1);
    let compared = against(baseline_of(&before), &report, &tolerances).expect("it compares");
    assert!(!compared.passes());
    assert_eq!(
        verdicts(&compared, "base.json"),
        "against base.json: worse (1 worse, 0 changed, 1 better)\n  \
         worse   stage / (all)   uncovered  5  ->  7\n  \
         better  stage / person  uncovered  5  ->  3\n"
    );
    // Without the tolerance every row tells its own change, and the
    // totals repeat only the worse ones.
    let exact = against(baseline_of(&before), &report, &Tolerances::exact()).expect("it compares");
    let told = verdicts(&exact, "base.json");
    assert!(
        told.starts_with("against base.json: worse (4 worse, 0 changed, 1 better)\n"),
        "{told}"
    );
    assert!(!told.contains("(all)"), "{told}");
}

#[test]
fn a_comparison_lists_what_only_one_report_has() {
    let report = scored();
    let none = Tolerances::exact();
    // A baseline with a second query on the stage and a second source.
    let mut value: serde_json::Value = serde_json::from_str(&report.to_json()).expect("JSON");
    let mut mic = value["sources"][0]["queries"][0].clone();
    mic["query"] = "mic\u{7}".into();
    value["sources"][0]["queries"]
        .as_array_mut()
        .expect("the queries")
        .insert(0, mic);
    let mut wings = value["sources"][0].clone();
    wings["source"] = "wings".into();
    value["sources"]
        .as_array_mut()
        .expect("the sources")
        .push(wings);
    let text = serde_json::to_string_pretty(&value).expect("it serializes");
    let compared = against(baseline_of(&text), &report, &none).expect("it compares");
    assert!(!compared.passes());
    let told = verdicts(&compared, "base.json");
    assert!(
        told.starts_with("against base.json: not the same input"),
        "{told}"
    );
    // The control character in the id does not reach the terminal.
    assert!(
        told.contains("\n  absent   stage / mic? is only in the baseline\n"),
        "{told}"
    );
    assert!(
        told.ends_with("\n  absent   wings / (all) is only in the baseline\n"),
        "{told}"
    );
    // The other way round they are only in the run.
    let baseline = report.to_json();
    let fuller = Report::from_json(&text).expect("the edited report reads");
    let compared = against(baseline_of(&baseline), &fuller, &none).expect("it compares");
    let told = verdicts(&compared, "base.json");
    assert!(
        told.contains("\n  absent   stage / mic? is only in this run\n"),
        "{told}"
    );
}

#[test]
fn a_grid_lines_its_columns_up() {
    let rows = |rows: &[&[&str]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.to_string()).collect())
            .collect()
    };
    let text = grid(
        &rows(&[
            &["name", "n", "share"],
            &["a", "100", "5%"],
            &["long name", "7"],
        ]),
        1,
    );
    assert_eq!(
        text,
        "name         n  share\na          100     5%\nlong name    7\n"
    );
    // Flush left up to a column, and no spaces at the ends of lines.
    let text = grid(&rows(&[&["worse", "a / b", "12"], &["ok", "c", "7"]]), 2);
    assert_eq!(text, "worse  a / b  12\nok     c       7\n");
    assert_eq!(grid(&[], 1), "");
    assert_eq!(grid(&rows(&[&[]]), 1), "\n");
    // Width is counted in characters.
    let text = grid(&rows(&[&["é", "1"], &["ee", "22"]]), 1);
    assert_eq!(text, "é    1\nee  22\n");
}

#[test]
fn labels_keep_control_characters_off_the_terminal() {
    assert_eq!(label(Some("cam"), Some("person")), "cam / person");
    assert_eq!(label(Some("cam"), None), "cam / (all)");
    assert_eq!(label(None, None), "(all)");
    assert_eq!(label(Some("a\u{1b}[2J"), Some("b\nc\t")), "a?[2J / b?c?");
    assert_eq!(plain("naïve 日本"), "naïve 日本");
}
