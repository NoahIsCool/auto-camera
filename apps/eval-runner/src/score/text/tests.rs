//! The table and the comparison as `eval-score` prints them, on runs of
//! a few ticks written out by hand.

use ac_core::Rect;
use ac_eval::consistency::{Tolerances, compare};

use super::*;
use crate::score::testkit::*;
use crate::score::{FAULT_ROSE, OTHER_INPUT, PASSES, against, exit_status, score};

/// The table of [`scored`]: a trace without confidences, shorter than
/// the warm-up.
const PLAIN: &str = "\
4 ticks over 0.3 s: 4 looks, 4 things

faults          uncovered  doubled  on_nothing  episodes  longest  new_numbers  wrong_jumps  lost  retired_late  per_min  unsure_on_a_thing
stage / person          1        0           0         0        0            0            0     0             0        -                  -

information     ticks  looks  things  chains  without_own_prompt  created  retired  recovered  jumps  corrections  tracked  unsure
stage / person      4      4       4       1                   1        1        0          0      0            0        -       -

uncovered: things a look found that no tracking subject of any prompt was on
it includes things with no subject by design: below the store's score floor, beyond its capacity
no tracker confidence in the trace: tracked, unsure and unsure_on_a_thing are not counted
";

#[test]
fn the_table_shows_the_counts_of_a_run() {
    assert_eq!(table(&scored()), PLAIN);
}

#[test]
fn the_table_shows_the_counts_of_certainty_where_the_trace_carries_them() {
    let text = table(&report_of(&sure_run()));
    // The same run with its tracker's confidences: the three counts made
    // from them are numbers, and the line about their absence is gone.
    let expected = PLAIN
        .replace(
            "       -                  -\n",
            "       -                  1\n",
        )
        .replace("      -       -\n", "      3       1\n")
        .replace(
            "no tracker confidence in the trace: tracked, unsure and unsure_on_a_thing are not \
             counted\n",
            "",
        );
    assert_ne!(expected, PLAIN);
    assert_eq!(text, expected);
    assert!(text.ends_with(UNCOVERED), "{text}");
}

#[test]
fn the_table_says_what_uncovered_means_and_shows_no_share() {
    let empty = score(trace_of(&record(1, vec![])), passes_of("")).expect("it scores");
    for report in [scored(), report_of(&sure_run()), empty] {
        let text = table(&report);
        // Both lines, in every table, straight under the grids.
        assert!(text.contains(&format!("\n\n{UNCOVERED}")), "{text}");
        // No percentage, and no column that reads as a share.
        assert!(!text.contains('%'), "{text}");
        let words: Vec<&str> = text.split_whitespace().collect();
        assert!(!words.contains(&"covered") && !words.contains(&"coverage"));
    }
    let lines: Vec<&str> = UNCOVERED.lines().collect();
    assert_eq!(lines.len(), 2, "one line each");
    assert!(lines[0].starts_with("uncovered: things a look found"));
    assert!(lines[0].contains("no tracking subject of any prompt"));
    assert!(lines[1].contains("no subject by design"));
    assert!(lines[1].contains("score floor") && lines[1].contains("capacity"));
}

/// The cells of the row of `text` that begins with `label`, after the
/// label: the first such row (in the faults) or the last (in the
/// information).
fn cells(text: &str, label: &str, last: bool) -> Vec<String> {
    let mut found = text.lines().filter(|line| line.starts_with(label));
    let line = if last {
        found.next_back()
    } else {
        found.next()
    };
    let cells = line.unwrap_or("")[label.len()..].split_whitespace();
    cells.map(str::to_string).collect()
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
        text.starts_with("3 ticks over 0.2 s: 4 looks, 4 things\n\n"),
        "{text}"
    );
    // A row per query, a source's sum where it has two, and the sum of
    // both sources; the same rows in both grids.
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
    assert_eq!(labels("faults")[1..], rows);
    assert_eq!(labels("information")[1..], rows);
    // The microphone has a subject on it, whatever prompt that subject
    // is listed under: it is not uncovered, and it is without a subject
    // of its own prompt. (ticks, looks, things, chains, without.)
    assert_eq!(cells(&text, "side / mic", false)[0], "0");
    assert_eq!(
        cells(&text, "side / mic", true)[..5],
        ["3", "1", "1", "0", "1"]
    );
    assert_eq!(
        cells(&text, "side / person", true)[..6],
        ["3", "0", "0", "0", "0", "1"]
    );
    assert_eq!(
        cells(&text, "side / (all)", true)[..6],
        ["3", "1", "1", "0", "1", "1"]
    );
    assert_eq!(
        cells(&text, "(all)", true)[..6],
        ["3", "4", "4", "1", "1", "2"]
    );
    // A rate over no time is a dash, and so is a count made from a
    // confidence the trace does not carry.
    for label in rows {
        assert_eq!(cells(&text, label, false)[9..], ["-", "-"], "{label}");
        assert_eq!(cells(&text, label, true)[10..], ["-", "-"], "{label}");
    }
    // Each thing left out has its line under what uncovered means.
    let notes = format!(
        "\n\n{UNCOVERED}passes on no frame of the trace, left out: 1\n\
         boxes ignored (not finite, without a size, or with a score that is no number): 1\n\
         no tracker confidence in the trace: tracked, unsure and unsure_on_a_thing are not \
         counted\n"
    );
    assert!(text.ends_with(&notes), "{text}");
}

#[test]
fn a_thing_two_prompts_boxed_is_in_both_rows_and_once_in_the_totals() {
    // One person, found as a person and as a speaker at every look, with
    // a subject listed as a person on them from the second tick.
    let both = [("person", person(0.30)), ("speaker", person(0.31))];
    let (trace, _) = run();
    let passes: String = (1..=4)
        .map(|n| pass_of("stage", n, &["person", "speaker"], &both))
        .collect();
    let report = score(trace_of(&trace), passes_of(&passes)).expect("the run scores");
    let text = table(&report);
    assert!(
        text.starts_with("4 ticks over 0.3 s: 4 looks, 4 things\n\n"),
        "{text}"
    );
    // Uncovered at the first look, under both prompts and once in all.
    for label in ["stage / person", "stage / speaker", "stage / (all)"] {
        assert_eq!(cells(&text, label, false)[0], "1", "{label}");
    }
    // ticks, looks, things, chains, without_own_prompt.
    assert_eq!(
        cells(&text, "stage / person", true)[..5],
        ["4", "4", "4", "1", "1"]
    );
    assert_eq!(
        cells(&text, "stage / speaker", true)[..5],
        ["4", "4", "4", "1", "4"]
    );
    assert_eq!(
        cells(&text, "stage / (all)", true)[..5],
        ["4", "4", "4", "1", "5"]
    );
    assert!(
        text.contains(
            "\na thing that several prompts boxed is in the row of each, and once in (all)\n"
        ),
        "{text}"
    );
    // Where no thing is under two prompts, the table does not say so.
    assert!(!table(&scored()).contains("several prompts"));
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
    // ..., lost, retired_late, per_min, unsure_on_a_thing.
    assert_eq!(
        cells(&text, "stage / person", false)[7..],
        ["0", "1", "0.50", "-"]
    );
    // ticks, looks, things, chains, without_own_prompt, created, retired.
    assert_eq!(
        cells(&text, "stage / person", true)[..7],
        ["181", "0", "0", "0", "0", "1", "1"]
    );
}

#[test]
fn jumps_that_no_look_could_judge_have_their_line() {
    // A subject that leaps, in a run whose detector never answered.
    let trace: String = [0.1, 0.1, 0.6, 0.6]
        .into_iter()
        .zip(1..)
        .map(|(x, n)| record(n, vec![source("stage", n, "person", &[person(x)])]))
        .collect();
    let report = score(trace_of(&trace), passes_of("")).expect("it scores");
    assert_eq!(
        (
            report.total.jumps,
            report.total.wrong_jumps,
            report.total.corrections
        ),
        (1, 0, 0)
    );
    let text = table(&report);
    assert!(
        text.contains("\njumps with no look in reach to judge them by: 1\n"),
        "{text}"
    );
    assert!(!table(&scored()).contains("no look in reach"));
}

/// The exit status and the printed comparison of `report` against the
/// baseline `text`, with no tolerance.
fn told(baseline: &str, report: &Report) -> (u8, String) {
    let compared =
        against(baseline_of(baseline), report, &Tolerances::exact()).expect("it compares");
    (
        exit_status(Some(&compared)),
        verdict(&compared, "base.json"),
    )
}

#[test]
fn a_comparison_tells_each_change_once() {
    let report = scored();
    let text = report.to_json();
    assert_eq!(
        told(&text, &report),
        (PASSES, "against base.json: no count differs\n".to_string())
    );
    // The baseline had nothing uncovered: a fault count rose, and the
    // change is told in its query's row, not again in the totals.
    let better = text.replace("\"uncovered\": 1", "\"uncovered\": 0");
    assert_eq!(better.matches("\"uncovered\": 0").count(), 3);
    assert_eq!(
        told(&better, &report),
        (
            FAULT_ROSE,
            "against base.json: 1 fault count rose, 0 fell\n  \
             rose  stage / person  uncovered  0  ->  1\n"
                .to_string()
        )
    );
    // The baseline had more of them: it fell, which passes.
    let worse = text.replace("\"uncovered\": 1", "\"uncovered\": 12");
    assert_eq!(
        told(&worse, &report),
        (
            PASSES,
            "against base.json: no fault count rose, 1 fell\n  \
             fell  stage / person  uncovered  12  ->  1\n"
                .to_string()
        )
    );
    // Information that differs is told, and decides nothing.
    let other = text.replace("\"created\": 1", "\"created\": 2");
    assert_eq!(
        told(&other, &report),
        (
            PASSES,
            "against base.json: no fault count differs; 1 information count differs\n  \
             info  stage / person  created  2  ->  1\n"
                .to_string()
        )
    );
    // Another trace length: the ticks are a source's and the report's,
    // and the source's row tells it.
    let longer = text.replace("\"ticks\": 4", "\"ticks\": 5");
    assert_eq!(
        told(&longer, &report),
        (
            OTHER_INPUT,
            "against base.json: not the same input (1 input count differs)\n  \
             differs  stage / (all)  ticks  5  ->  4\n"
                .to_string()
        )
    );
}

#[test]
fn the_lines_of_a_comparison_are_in_the_order_of_what_they_say() {
    // Against this baseline the run has more uncovered and a new number
    // (two fault counts rose), nothing doubled any more (one fell), one
    // subject fewer created, and jumps it did not have.
    let report = scored();
    let baseline = report
        .to_json()
        .replace("\"uncovered\": 1", "\"uncovered\": 0")
        .replace("\"doubled\": 0", "\"doubled\": 3")
        .replace("\"created\": 1", "\"created\": 2")
        .replace("\"jumps\": 0", "\"jumps\": 2");
    let mut now = report.clone();
    now.total.new_numbers = 1;
    now.sources[0].total.new_numbers = 1;
    now.sources[0].queries[0].counts.new_numbers = 1;
    assert_eq!(
        told(&baseline, &now),
        (
            FAULT_ROSE,
            "against base.json: 2 fault counts rose, 1 fell; 2 information counts differ\n  \
             rose  stage / person  uncovered    0  ->  1\n  \
             rose  stage / person  new_numbers  0  ->  1\n  \
             fell  stage / person  doubled      3  ->  0\n  \
             info  stage / person  created      2  ->  1\n  \
             info  stage / person  jumps        2  ->  0\n"
                .to_string()
        )
    );
    // On other input the lines that say so come first, and the first
    // line counts nothing else.
    let longer = baseline.replace("\"ticks\": 4", "\"ticks\": 9");
    let (status, text) = told(&longer, &now);
    assert_eq!(status, OTHER_INPUT);
    assert!(
        text.starts_with(
            "against base.json: not the same input (1 input count differs)\n  \
             differs  stage / (all)   ticks        9  ->  4\n  \
             rose     stage / person  uncovered    0  ->  1\n"
        ),
        "{text}"
    );
}

#[test]
fn the_first_line_is_worded_from_what_was_counted() {
    use Outcome::{FaultRose, OtherInput, Passes};
    // (differs, rose, fell, info) among the lines, and what the
    // comparison holds beside them.
    let worded = |outcome: Outcome, counts: (usize, usize, usize, usize), beside: Beside| {
        let told = |told: Told| match told {
            Told::Differs => counts.0,
            Told::Rose => counts.1,
            Told::Fell => counts.2,
            Told::Info => counts.3,
        };
        headline(outcome, told, beside)
    };
    // The same with nothing beside the lines but rows absent.
    let line = |outcome: Outcome, counts: (usize, usize, usize, usize), absent: usize| {
        let beside = Beside {
            absent,
            ..Beside::default()
        };
        worded(outcome, counts, beside)
    };
    assert_eq!(line(Passes, (0, 0, 0, 0), 0), "no count differs");
    assert_eq!(
        line(Passes, (0, 0, 0, 1), 0),
        "no fault count differs; 1 information count differs"
    );
    assert_eq!(line(Passes, (0, 0, 3, 0), 0), "no fault count rose, 3 fell");
    assert_eq!(
        line(Passes, (0, 0, 3, 2), 0),
        "no fault count rose, 3 fell; 2 information counts differ"
    );
    assert_eq!(
        line(FaultRose, (0, 1, 0, 0), 0),
        "1 fault count rose, 0 fell"
    );
    assert_eq!(
        line(FaultRose, (0, 2, 9, 0), 0),
        "2 fault counts rose, 9 fell"
    );
    assert_eq!(
        line(FaultRose, (0, 2, 9, 4), 0),
        "2 fault counts rose, 9 fell; 4 information counts differ"
    );
    assert_eq!(
        line(OtherInput, (1, 0, 0, 0), 0),
        "not the same input (1 input count differs)"
    );
    assert_eq!(
        line(OtherInput, (2, 0, 0, 0), 1),
        "not the same input (2 input counts differ, 1 row in one report only)"
    );
    // What rose or fell on other input is not counted: it is unlike
    // compared with unlike.
    assert_eq!(
        line(OtherInput, (0, 5, 7, 3), 2),
        "not the same input (2 rows in one report only)"
    );
    // A report that lacks the counts of certainty its baseline has is
    // other input for that alone, and beside other reasons.
    let lacking = Beside {
        lacking: true,
        ..Beside::default()
    };
    assert_eq!(
        worded(OtherInput, (0, 0, 4, 0), lacking),
        "not the same input (this run's trace carried no tracker confidence and the baseline's \
         did)"
    );
    let both = Beside {
        absent: 1,
        ..lacking
    };
    assert_eq!(
        worded(OtherInput, (1, 0, 0, 0), both),
        "not the same input (1 input count differs, 1 row in one report only, this run's trace \
         carried no tracker confidence and the baseline's did)"
    );
    // What a tolerance let through is said after any tally, so that
    // none of them claims more than was counted.
    let within = |tolerated: u64| Beside {
        tolerated,
        ..Beside::default()
    };
    assert_eq!(
        worded(Passes, (0, 0, 0, 0), within(1)),
        "no count differs; not counting 1 count that differs within its tolerance"
    );
    assert_eq!(
        worded(Passes, (0, 0, 3, 2), within(4)),
        "no fault count rose, 3 fell; 2 information counts differ; not counting 4 counts that \
         differ within their tolerance"
    );
    assert_eq!(
        worded(FaultRose, (0, 1, 0, 0), within(2)),
        "1 fault count rose, 0 fell; not counting 2 counts that differ within their tolerance"
    );
    assert_eq!(
        worded(OtherInput, (1, 0, 0, 5), within(1)),
        "not the same input (1 input count differs); not counting 1 count that differs within \
         its tolerance"
    );
    let names = [Told::Differs, Told::Rose, Told::Fell, Told::Info].map(Told::name);
    assert_eq!(names, ["differs", "rose", "fell", "info"]);
}

#[test]
fn a_total_that_rose_beside_rows_that_did_not_is_told() {
    // With a tolerance of one uncovered thing, four prompts with one
    // more each did not rise and a fifth with two fewer fell; their sum,
    // two more, rose. No row says so, so the total has to, and the
    // outcome is the one the exit status gives. (Every other count is
    // the same on both sides.)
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
    assert_eq!(exit_status(Some(&compared)), FAULT_ROSE);
    assert_eq!(
        verdict(&compared, "base.json"),
        "against base.json: 1 fault count rose, 1 fell; not counting 4 counts that differ within \
         their tolerance\n  \
         rose  stage / (all)   uncovered  5  ->  7\n  \
         fell  stage / person  uncovered  5  ->  3\n"
    );
    // A tolerance wide enough for the total passes, and the first line
    // does not say that nothing differs: four rows and two totals do.
    tolerances.set(Metric::Uncovered, 2);
    let compared = against(baseline_of(&before), &report, &tolerances).expect("it compares");
    assert_eq!(exit_status(Some(&compared)), PASSES);
    assert_eq!(
        verdict(&compared, "base.json"),
        "against base.json: no count differs; not counting 7 counts that differ within their \
         tolerance\n"
    );
    // Without the tolerance every row tells its own change, and the
    // totals repeat only those that rose.
    let (status, told) = told(&before, &report);
    assert_eq!(status, FAULT_ROSE);
    assert!(
        told.starts_with("against base.json: 4 fault counts rose, 1 fell\n"),
        "{told}"
    );
    assert!(!told.contains("(all)"), "{told}");
}

#[test]
fn a_comparison_lists_what_only_one_report_has() {
    let report = scored();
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
    let (status, told_text) = told(&text, &report);
    assert_eq!(status, OTHER_INPUT);
    assert!(
        told_text
            .starts_with("against base.json: not the same input (2 rows in one report only)\n"),
        "{told_text}"
    );
    // The control character in the id does not reach the terminal.
    assert!(
        told_text.contains("\n  absent   stage / mic? is only in the baseline\n"),
        "{told_text}"
    );
    assert!(
        told_text.ends_with("\n  absent   wings / (all) is only in the baseline\n"),
        "{told_text}"
    );
    // The other way round they are only in the run.
    let baseline = report.to_json();
    let fuller = Report::from_json(&text).expect("the edited report reads");
    let (status, told_text) = told(&baseline, &fuller);
    assert_eq!(status, OTHER_INPUT);
    assert!(
        told_text.contains("\n  absent   stage / mic? is only in this run\n"),
        "{told_text}"
    );
}

#[test]
fn a_comparison_says_when_the_counts_of_certainty_were_left_out() {
    let (plain, sure) = (scored(), report_of(&sure_run()));
    assert!(!plain.certain() && sure.certain());
    // Tonight's trace carries the confidences and the baseline's did
    // not: nothing rose, and the three counts are named as left out.
    let none = Tolerances::exact();
    let gained = compare(&plain, &sure, &none).expect("the reports compare");
    assert_eq!(exit_status(Some(&gained)), PASSES);
    assert_eq!(
        verdict(&gained, "base.json"),
        "against base.json: no count differs\n  \
         not compared: unsure_on_a_thing, tracked, unsure (the baseline's trace carried no \
         tracker confidence)\n"
    );
    // The other way round it is this run's trace that lacks them, and
    // with them a fault count its baseline was accepted with: that is
    // not passed, and not failed either.
    let dropped = compare(&sure, &plain, &none).expect("the reports compare");
    assert_eq!(exit_status(Some(&dropped)), OTHER_INPUT);
    assert_eq!(
        verdict(&dropped, "base.json"),
        "against base.json: not the same input (this run's trace carried no tracker confidence \
         and the baseline's did)\n  \
         not compared: unsure_on_a_thing, tracked, unsure (this run's trace carried no tracker \
         confidence)\n"
    );
    // Where both carry them they are compared, and a doubt about a
    // subject that is there is a fault count like the others.
    let all_sure = report_of(&run_with(|_| Some(0.875)));
    let doubts = compare(&all_sure, &sure, &none).expect("the reports compare");
    assert_eq!(exit_status(Some(&doubts)), FAULT_ROSE);
    assert_eq!(
        verdict(&doubts, "base.json"),
        "against base.json: 1 fault count rose, 0 fell; 1 information count differs\n  \
         rose  stage / person  unsure_on_a_thing  0  ->  1\n  \
         info  stage / person  unsure             0  ->  1\n"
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
