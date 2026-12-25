//! The arguments, the log's lines, the refusals and the exit status of
//! `eval-score`, on runs of a few ticks written out by hand. What it
//! prints is tested in `text`.

use ac_core::QueryId;
use ac_eval::consistency::Tally;
use clap::CommandFactory;

use super::testkit::*;
use super::*;

/// Parses `args` after the program name.
fn parse(args: &[&str]) -> Result<ScoreCli, clap::Error> {
    ScoreCli::try_parse_from(std::iter::once("eval-score").chain(args.iter().copied()))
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
        "covered=1",
        "detections=1",
        "uncovered_under_other=1",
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
    assert!(text.contains("wrong_jumps") && text.contains("unsure_on_a_thing"));
    assert_eq!(err.exit_code(), i32::from(UNUSABLE));
    // Every count takes a tolerance, the information as well.
    for good in [
        "recovered=1",
        "things=3",
        "wrong_jumps=0",
        "unsure=18446744073709551615",
    ] {
        let parsed = with(&["--baseline", "b.json", "--tolerance", good]);
        assert!(parsed.is_ok(), "{good:?}");
    }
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
    // The help is wrapped to the terminal: compare it word by word.
    let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "--trace <PATH>",
        "--passes <PATH>",
        "--out <PATH>",
        "--baseline <PATH>",
        "--tolerance <METRIC=N>...",
        "Exit status: 0 with no baseline, or when no fault count rose",
        "1 when a fault count rose;",
        "3 when the baseline is of other input",
        "2 when a file or an argument cannot be used.",
        "the file must not exist",
        // Each metric under what a change of it means.
        "Input, where a difference means other footage: ticks, looks, looks_unplaced, things, \
         boxes_ignored.",
        "Faults, where a count that rose fails: uncovered, doubled, on_nothing, \
         on_nothing_episodes, on_nothing_longest, new_numbers, wrong_jumps, lost, retired_late, \
         unsure_on_a_thing.",
        "Information, compared and never failed for: chains, without_own_prompt, created, \
         retired, recovered, jumps, corrections, tracked, unsure.",
    ] {
        assert!(words.contains(part), "{part:?} is not in:\n{help}");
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
    assert_eq!((total.things, total.uncovered), (4, 1));
    assert_eq!((total.created, total.chains, total.new_numbers), (1, 1, 0));
    let stage = report.source("stage").expect("the source is scored");
    assert_eq!(stage.query("person"), Some(&total));
    // The trace carries no confidence: nothing is tracked or unsure.
    assert!(!report.certain());
    assert_eq!((total.tracked, total.unsure), (0, 0));
    // A run whose detector never answered has a trace and an empty log.
    let (trace, _) = run();
    let alone = score(trace_of(&trace), passes_of("")).expect("it scores");
    assert_eq!((alone.total.looks, alone.total.created), (0, 1));
}

#[test]
fn a_trace_that_carries_confidences_scores_them() {
    let run = sure_run();
    let report = report_of(&run);
    assert!(report.certain());
    // The subject is tracking on three ticks, and its tracker doubts it
    // on one of them, while the look of that tick finds its person.
    let total = report.total;
    assert_eq!(
        (total.tracked, total.unsure, total.unsure_on_a_thing),
        (3, 1, 1)
    );
    // Every other count is that of the trace without them.
    let plain = Tally {
        tracked: 0,
        unsure: 0,
        unsure_on_a_thing: 0,
        ..total
    };
    assert_eq!(scored().total, plain);
    // A confidence that is no number is refused by file and line, though
    // the record around it reads.
    let (trace, passes) = run;
    let broken = trace.replacen("\"confidence\":0.25", "\"confidence\":\"low\"", 1);
    assert_ne!(broken, trace);
    let err = score(trace_of(&broken), passes_of(&passes)).unwrap_err();
    assert!(err.starts_with("run.jsonl: trace line 3: "), "{err}");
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
    let err = against(baseline_of("{\n  \"version\": 2,\n  oops"), &report, &none).unwrap_err();
    assert!(err.starts_with("base.json: "), "{err}");
    assert!(err.contains("line 3"), "{err}");
    // A trace is not a report.
    let (trace, _) = run();
    assert!(against(baseline_of(&trace), &report, &none).is_err());
    // A report of another version, or counted by other rules. One of
    // the version before says what to do about it.
    let newer = text.replace("\"version\": 2", "\"version\": 3");
    assert_eq!(
        against(baseline_of(&newer), &report, &none),
        Err("base.json: format version 3 is not supported (this build reads 2)".to_string())
    );
    let old = text.replace("\"version\": 2", "\"version\": 1");
    assert_eq!(
        against(baseline_of(&old), &report, &none),
        Err(
            "base.json: format version 1 is not supported (this build reads 2): its counts \
             were defined differently, so score that run again with this build"
                .to_string()
        )
    );
    let other = text.replace("\"on_iou\": 0.3", "\"on_iou\": 0.25");
    let err = against(baseline_of(&other), &report, &none).unwrap_err();
    assert!(
        err.starts_with("base.json: the baseline was counted by other rules ("),
        "{err}"
    );
}

#[test]
fn the_exit_status_is_the_outcome_of_the_comparison() {
    assert_eq!((PASSES, FAULT_ROSE, UNUSABLE, OTHER_INPUT), (0, 1, 2, 3));
    // No baseline: the run was scored, and that is all.
    assert_eq!(exit_status(None), PASSES);
    let report = scored();
    let text = report.to_json();
    let status = |baseline: &str| {
        let compared = against(baseline_of(baseline), &report, &Tolerances::exact());
        exit_status(Some(&compared.expect("it compares")))
    };
    assert_eq!(status(&text), PASSES);
    // A fault count above the baseline's, and one below it.
    assert_eq!(
        status(&text.replace("\"uncovered\": 1", "\"uncovered\": 0")),
        FAULT_ROSE
    );
    assert_eq!(
        status(&text.replace("\"uncovered\": 1", "\"uncovered\": 9")),
        PASSES
    );
    // Information that differs is no failure, whichever way.
    for created in ["0", "7"] {
        let other = text.replace("\"created\": 1", &format!("\"created\": {created}"));
        assert_ne!(other, text);
        assert_eq!(status(&other), PASSES, "{created}");
    }
    // Other input is its own answer, also where a fault count rose
    // beside it.
    let longer = text.replace("\"ticks\": 4", "\"ticks\": 5");
    assert_eq!(status(&longer), OTHER_INPUT);
    let both = longer.replace("\"uncovered\": 1", "\"uncovered\": 0");
    assert_eq!(status(&both), OTHER_INPUT);
    let fewer = text.replace("\"things\": 4", "\"things\": 3");
    assert_eq!(status(&fewer), OTHER_INPUT);
}
