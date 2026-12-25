//! What `eval-score` prints: the table of a report, and its comparison
//! with a baseline in lines.
//!
//! # The table
//!
//! One line says how much was measured (ticks, time, looks, things). Two
//! grids follow with the same rows, one per query of a source, with a
//! source's totals where it has more than one query and the report's
//! where it has more than one source:
//!
//! * **faults**: the counts a build is judged by, where fewer is better;
//! * **information**: the denominators, and the counts that explain the
//!   faults, where more is not worse.
//!
//! No share is shown. "Covered 40%" reads as "the app follows two things
//! in five", and it says no such thing: the things it is a share of
//! include every box the detector made that has no subject by design, so
//! the share measures the prompts and the store's settings rather than
//! the build. The table gives the count, and two lines under the grids,
//! which are always there, say what is in it ([`UNCOVERED`]). A count
//! means something only against the same footage, and that is what the
//! comparison is for.
//!
//! A count that does not exist is a dash and not a zero: the late
//! retirements per minute of a trace no longer than the warm-up, and the
//! three counts made from the tracker's confidence in a report whose
//! trace carried none.
//!
//! Then one line for each thing a reader could otherwise miss, where it
//! applies: passes left out, boxes ignored, jumps that no look could
//! judge, things that are in more than one row, and a trace without
//! confidences.
//!
//! # The comparison
//!
//! [`verdict`] words the outcome as what was counted, not as a grade: a
//! build with two fault counts up and nine down is not "worse" by 2 to
//! 9, it is "2 fault counts rose, 9 fell", and the lines say which. Each
//! line is one count of one row, and says what its change means:
//!
//! * `differs`: an input count; the two reports are of other input;
//! * `rose`: a fault count above its baseline, which is what fails;
//! * `fell`: a fault count below it;
//! * `info`: an information count that differs, which decides nothing.
//!
//! A change is told once, in the row furthest down that shows it: a
//! source's total does not repeat what one of its queries shows going the
//! same way, nor the report's total what a source shows. What a source
//! counts once (a thing two prompts boxed, with its chain) is in the row
//! of each of those prompts, so one such change is a line per prompt.
//! Rows that only one report has are listed, and so is the fact that the
//! counts of certainty were left out because one trace lacked them (when
//! it is this run's, the first line calls that other input, as the exit
//! status does). Counts that differ within a tolerance are no lines; the
//! first line says how many there are, so that it never says "no count
//! differs" of two reports that differ.
//!
//! # Invariants
//!
//! * A table shows what the report holds and nothing else, and a
//!   comparison what the [`Comparison`] holds; equal reports give equal
//!   text.
//! * The first line of a comparison is worded from
//!   [`Comparison::outcome`], which the exit status is taken from, so the
//!   two cannot say different things. Where a fault count rose, a line
//!   that says `rose` is shown.
//! * Ids are shown with their control characters replaced, so a file
//!   cannot draw on the terminal.

use ac_eval::consistency::{Comparison, Delta, Kind, Metric, Outcome, Report, Side, Tally};

/// What the table says under its grids about the count that is most
/// easily misread; see the module docs.
pub const UNCOVERED: &str = "\
uncovered: things a look found that no tracking subject of any prompt was on
it includes things with no subject by design: below the store's score floor, beyond its capacity
";

/// `text` with its control characters replaced, for a terminal.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// What a row of counts is called: `source / query`, `source / (all)` for
/// a source's totals, `(all)` for the report's.
fn label(source: Option<&str>, query: Option<&str>) -> String {
    match (source, query) {
        (Some(source), Some(query)) => format!("{} / {}", plain(source), plain(query)),
        (Some(source), None) => format!("{} / (all)", plain(source)),
        (None, _) => "(all)".to_string(),
    }
}

/// `rows` as lines of columns two spaces apart: the first `left` columns
/// flush left, the others flush right.
fn grid(rows: &[Vec<String>], left: usize) -> String {
    let width = |column: usize| {
        let cells = rows.iter().filter_map(|row| row.get(column));
        cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
    };
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns).map(width).collect();
    let mut out = String::new();
    for row in rows {
        let mut line = String::new();
        for (cell, (column, width)) in row.iter().zip(widths.iter().enumerate()) {
            if column > 0 {
                line.push_str("  ");
            }
            if column < left {
                line.push_str(&format!("{cell:<width$}"));
            } else {
                line.push_str(&format!("{cell:>width$}"));
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// The rows of `report` to show, each with its label, its source's ticks
/// and its counts: every query, a source's totals unless it has just one
/// query, and the report's totals unless it has just one source.
fn rows(report: &Report) -> Vec<(String, u64, &Tally)> {
    let mut rows = Vec::new();
    for source in &report.sources {
        let id = Some(source.source.0.as_str());
        for query in &source.queries {
            let name = label(id, Some(&query.query.0));
            rows.push((name, source.ticks, &query.counts));
        }
        if source.queries.len() != 1 {
            rows.push((label(id, None), source.ticks, &source.total));
        }
    }
    if report.sources.len() != 1 {
        rows.push((label(None, None), report.ticks, &report.total));
    }
    rows
}

/// The lines under the grids of `report`'s table for what applies to it;
/// see the module docs.
fn notes(report: &Report) -> Vec<String> {
    let total = &report.total;
    let counted = [
        (
            "passes on no frame of the trace, left out",
            total.looks_unplaced,
        ),
        (
            "boxes ignored (not finite, without a size, or with a score that is no number)",
            total.boxes_ignored,
        ),
        (
            "jumps with no look in reach to judge them by",
            total.jumps_unjudged(),
        ),
    ];
    let mut notes: Vec<String> = counted
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(what, count)| format!("{what}: {count}"))
        .collect();
    let shared = report.sources.iter().any(|source| {
        let in_rows: u64 = source.queries.iter().map(|q| q.counts.things).sum();
        in_rows > source.total.things
    });
    if shared {
        notes.push(
            "a thing that several prompts boxed is in the row of each, and once in (all)".into(),
        );
    }
    if !report.certain() {
        notes.push(
            "no tracker confidence in the trace: tracked, unsure and unsure_on_a_thing are not \
             counted"
                .into(),
        );
    }
    notes
}

/// The report as a short table for a person: the fault counts, the
/// counts that explain them, what uncovered means, and a line for each
/// thing left out; see the module docs.
pub fn table(report: &Report) -> String {
    let total = &report.total;
    let seconds = report.span_ns as f64 / 1e9;
    let mut out = format!(
        "{} ticks over {seconds:.1} s: {} looks, {} things\n\n",
        report.ticks, total.looks, total.things
    );
    let head = |titles: &[&str]| -> Vec<String> { titles.iter().map(|t| t.to_string()).collect() };
    let mut faults = vec![head(&[
        "faults",
        "uncovered",
        "doubled",
        "on_nothing",
        "episodes",
        "longest",
        "new_numbers",
        "wrong_jumps",
        "lost",
        "retired_late",
        "per_min",
        "unsure_on_a_thing",
    ])];
    let mut information = vec![head(&[
        "information",
        "ticks",
        "looks",
        "things",
        "chains",
        "without_own_prompt",
        "created",
        "retired",
        "recovered",
        "jumps",
        "corrections",
        "tracked",
        "unsure",
    ])];
    let dash = || "-".to_string();
    // A count made from the tracker's confidence: none where the trace
    // carried none.
    let sure = |count: u64| {
        if report.certain() {
            count.to_string()
        } else {
            dash()
        }
    };
    for (name, ticks, t) in rows(report) {
        let per_minute = report.retired_per_minute(t).map(|r| format!("{r:.2}"));
        let mut row = vec![name.clone()];
        row.extend(
            [
                t.uncovered,
                t.doubled,
                t.on_nothing,
                t.on_nothing_episodes,
                t.on_nothing_longest,
                t.new_numbers,
                t.wrong_jumps,
                t.lost,
                t.retired_late,
            ]
            .map(|n| n.to_string()),
        );
        row.extend([per_minute.unwrap_or_else(dash), sure(t.unsure_on_a_thing)]);
        faults.push(row);
        let mut row = vec![name];
        row.extend(
            [
                ticks,
                t.looks,
                t.things,
                t.chains,
                t.without_own_prompt,
                t.created,
                t.retired,
                t.recovered,
                t.jumps,
                t.corrections,
            ]
            .map(|n| n.to_string()),
        );
        row.extend([sure(t.tracked), sure(t.unsure)]);
        information.push(row);
    }
    out.push_str(&grid(&faults, 1));
    out.push('\n');
    out.push_str(&grid(&information, 1));
    out.push('\n');
    out.push_str(UNCOVERED);
    for note in notes(report) {
        out.push_str(&note);
        out.push('\n');
    }
    out
}

/// What a line of the comparison says of its count, in the order the
/// lines are shown; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Told {
    /// An input count that differs.
    Differs,
    /// A fault count that rose.
    Rose,
    /// A fault count that fell.
    Fell,
    /// An information count that differs.
    Info,
}

impl Told {
    /// What a line says of `delta`.
    fn of(delta: &Delta) -> Self {
        match (delta.kind(), delta.rose()) {
            (Kind::Input, _) => Told::Differs,
            (Kind::Fault, true) => Told::Rose,
            (Kind::Fault, false) => Told::Fell,
            (Kind::Information, _) => Told::Info,
        }
    }

    /// The word the line begins with.
    fn name(self) -> &'static str {
        match self {
            Told::Differs => "differs",
            Told::Rose => "rose",
            Told::Fell => "fell",
            Told::Info => "info",
        }
    }
}

/// Whether `delta` only repeats a change that a row below its own shows
/// going the same way: a source's total a change in one of its queries,
/// the report's total a change in a source. A total that rose while none
/// of its rows did (each within a tolerance that their sum exceeds, or a
/// count the source makes once) repeats nothing, and is shown.
fn repeats(delta: &Delta, all: &[Delta]) -> bool {
    let same = all
        .iter()
        .filter(|other| other.metric == delta.metric && other.rose() == delta.rose());
    match (&delta.source, &delta.query) {
        (Some(_), Some(_)) => false,
        (Some(_), None) => same
            .filter(|other| other.source == delta.source)
            .any(|other| other.query.is_some()),
        (None, _) => same.into_iter().any(|other| other.source.is_some()),
    }
}

/// `n` of `what`: "1 fault count", "3 fault counts".
fn some(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

/// "differs" of one and "differ" of any other number.
fn differ(n: usize) -> &'static str {
    if n == 1 { "differs" } else { "differ" }
}

/// What a comparison holds beside its lines, for [`headline`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Beside {
    /// Rows that only one report has.
    absent: usize,
    /// Whether the report lacks the counts of certainty its baseline has
    /// ([`Comparison::lacks_certainty`]).
    lacking: bool,
    /// Counts that differ within their tolerance
    /// ([`Comparison::tolerated`]).
    tolerated: u64,
}

/// The first line of a comparison that came to `outcome`, after the
/// baseline's name: what was counted among the lines shown (`told` says
/// how many lines say each thing) and what the comparison holds `beside`
/// them; see the module docs.
fn headline(outcome: Outcome, told: impl Fn(Told) -> usize, beside: Beside) -> String {
    let (differs, rose, fell, info) = (
        told(Told::Differs),
        told(Told::Rose),
        told(Told::Fell),
        told(Told::Info),
    );
    let mut parts = Vec::new();
    match outcome {
        Outcome::OtherInput => {
            let mut why = Vec::new();
            if differs > 0 {
                let counts = some(differs, "input count");
                why.push(format!("{counts} {}", differ(differs)));
            }
            if beside.absent > 0 {
                let rows = some(beside.absent, "row");
                why.push(format!("{rows} in one report only"));
            }
            if beside.lacking {
                why.push(LACKING.to_string());
            }
            parts.push(format!("not the same input ({})", why.join(", ")));
        }
        Outcome::FaultRose => {
            let faults = format!("{} rose, {fell} fell", some(rose, "fault count"));
            parts.push(faults);
        }
        Outcome::Passes if fell > 0 => parts.push(format!("no fault count rose, {fell} fell")),
        Outcome::Passes if info > 0 => parts.push("no fault count differs".to_string()),
        Outcome::Passes => parts.push("no count differs".to_string()),
    }
    if info > 0 && outcome != Outcome::OtherInput {
        let counts = some(info, "information count");
        parts.push(format!("{counts} {}", differ(info)));
    }
    // What a tolerance let through is no line and no part of the tally
    // before it, and is said so: "no count differs" alone would be false.
    match beside.tolerated {
        0 => {}
        1 => parts.push("not counting 1 count that differs within its tolerance".to_string()),
        n => parts.push(format!(
            "not counting {n} counts that differ within their tolerance"
        )),
    }
    parts.join("; ")
}

/// Why a report without the counts of certainty is other input than a
/// baseline with them, as the first line says it.
const LACKING: &str = "this run's trace carried no tracker confidence and the baseline's did";

/// The comparison with the report in the file called `baseline`, in
/// lines: what was counted, every change (once, in the row furthest down
/// that shows it), every row that only one of the two reports has, and
/// the counts that were left out; see the module docs.
pub fn verdict(comparison: &Comparison, baseline: &str) -> String {
    let mut shown: Vec<&Delta> = comparison
        .deltas
        .iter()
        .filter(|delta| !repeats(delta, &comparison.deltas))
        .collect();
    // Stable, so the lines of one kind stay in the comparison's order.
    shown.sort_by_key(|delta| Told::of(delta));
    let told = |told: Told| shown.iter().filter(|d| Told::of(d) == told).count();
    // The outcome is the comparison's, not the shown lines', so that the
    // words can never say another thing than the exit status.
    let beside = Beside {
        absent: comparison.absent.len(),
        lacking: comparison.lacks_certainty(),
        tolerated: comparison.tolerated,
    };
    let headline = headline(comparison.outcome(), told, beside);
    let mut out = format!("against {baseline}: {headline}\n");
    let lines: Vec<Vec<String>> = shown
        .iter()
        .map(|d| {
            let source = d.source.as_ref().map(|s| s.0.as_str());
            let query = d.query.as_ref().map(|q| q.0.as_str());
            vec![
                format!("  {}", Told::of(d).name()),
                label(source, query),
                d.metric.name().to_string(),
                d.baseline.to_string(),
                "->".to_string(),
                d.current.to_string(),
            ]
        })
        .collect();
    out.push_str(&grid(&lines, 3));
    for absent in &comparison.absent {
        let query = absent.query.as_ref().map(|q| q.0.as_str());
        let only_in = match absent.from {
            Side::Baseline => "this run",
            Side::Current => "the baseline",
        };
        out.push_str(&format!(
            "  absent   {} is only in {only_in}\n",
            label(Some(&absent.source.0), query)
        ));
    }
    if let Some(side) = comparison.uncertain {
        let names: Vec<&str> = Metric::ALL
            .into_iter()
            .filter(|metric| metric.of_certainty())
            .map(Metric::name)
            .collect();
        let whose = match side {
            Side::Baseline => "the baseline's",
            Side::Current => "this run's",
        };
        out.push_str(&format!(
            "  not compared: {} ({whose} trace carried no tracker confidence)\n",
            names.join(", ")
        ));
    }
    out
}

#[cfg(test)]
mod tests;
