//! `eval-score`: a run's trace scored against its own detection log, with
//! no labels.
//!
//! ```text
//! eval-score --trace run.jsonl --passes passes.jsonl [--out report.json]
//!            [--baseline baseline.json [--tolerance METRIC=N ...]]
//! ```
//!
//! The counting is `ac_eval::consistency`'s: every detector pass in the
//! log is a *look*, taken as the truth of its frame, and the trace is
//! counted against it (things nobody covers, things with two subjects,
//! subjects on nothing, boxes that jump, things that change their number).
//! This module is what goes around the counting, as text in and text out,
//! so that all of it is tested without a file:
//!
//! * the arguments ([`ScoreCli`]), with a tolerance per metric;
//! * the detection log read into looks that remember their lines
//!   ([`looks`]), so that a fault in the log is named by file and line;
//! * [`score`], which refuses what cannot be a run and its log (a trace
//!   without records; a log none of whose passes is on a frame of the
//!   trace) rather than report zeros for it;
//! * the table a person reads ([`table`]), and the comparison with a
//!   baseline with each change told once ([`verdicts`]).
//!
//! The binary (`src/bin/eval-score.rs`) owns the files and the exit
//! status.
//!
//! # Invariants
//!
//! * Equal texts give equal reports and equal tables, to the byte: nothing
//!   here reads a clock, the environment or a file.
//! * No text makes anything here panic. Every refusal is a message that
//!   begins with the name of the file it is about and gives the line where
//!   there is one.
//! * A table shows what the report holds and nothing else; ids are shown
//!   with their control characters replaced, so a file cannot draw on the
//!   terminal.

use std::path::PathBuf;

use ac_eval::consistency::{
    self, Comparison, Delta, Found, Look, Metric, Report, Rules, ScoreError, Side, Tally,
    Tolerances, Verdict, compare,
};
use ac_eval::trace::parse_trace;
use ac_vision::{PassLogError, PassRecord};
use clap::Parser;

/// The arguments of `eval-score`; see the module docs.
#[derive(Debug, Clone, PartialEq, Parser)]
#[command(
    name = "eval-score",
    version,
    about = "Scores a run's trace against the detection log it recorded, with no labels, and \
             compares the report with a baseline",
    after_help = "Exit status: 0 with no baseline, or when no count is worse than the \
                  baseline's; 1 when a fault count is worse, an input count changed, or a \
                  source or query is in one report only; 2 when a file cannot be used.\n\n\
                  Metrics, for --tolerance: ticks, looks, looks_unplaced, detections, \
                  detections_ignored and chains count the input, and any change of them fails; \
                  created, retired, retired_late, lost, jumps, uncovered, doubled, on_nothing, \
                  on_nothing_episodes, on_nothing_longest and new_numbers count faults, and \
                  more is worse. What each one means: docs/headless.md, \"Scoring a replay\"."
)]
pub struct ScoreCli {
    /// The run's trace, as `eval-runner --trace` or the app's `--trace`
    /// wrote it.
    #[arg(long, value_name = "PATH")]
    pub trace: PathBuf,
    /// The detection log the same run wrote with `--record-detections`.
    #[arg(long, value_name = "PATH")]
    pub passes: PathBuf,
    /// Write the report here, as JSON (the file must not exist).
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Compare with this report of an earlier run over the same input.
    #[arg(long, value_name = "PATH")]
    pub baseline: Option<PathBuf>,
    /// With --baseline: let METRIC differ from the baseline by up to N
    /// (default 0: a replay is exact). May be given more than once.
    #[arg(long, value_name = "METRIC=N", requires = "baseline", num_args = 1..,
          value_parser = tolerance)]
    pub tolerance: Vec<(Metric, u64)>,
}

impl ScoreCli {
    /// The tolerances asked for; refuses a metric given twice.
    pub fn tolerances(&self) -> Result<Tolerances, String> {
        let mut tolerances = Tolerances::exact();
        for (metric, count) in &self.tolerance {
            if tolerances.set(*metric, *count).is_some() {
                return Err(format!("--tolerance gives {metric} twice"));
            }
        }
        Ok(tolerances)
    }
}

/// Reads one `METRIC=N` of `--tolerance`.
fn tolerance(text: &str) -> Result<(Metric, u64), String> {
    let (name, count) = text
        .split_once('=')
        .ok_or_else(|| "expected METRIC=N".to_string())?;
    let metric = Metric::named(name).ok_or_else(|| {
        let names: Vec<&str> = Metric::ALL.into_iter().map(Metric::name).collect();
        format!(
            "no metric is named {name:?}; there are {}",
            names.join(", ")
        )
    })?;
    let count = count
        .parse::<u64>()
        .map_err(|_| format!("the tolerance of {metric} must be a whole number, at least 0"))?;
    Ok((metric, count))
}

/// A file's text, and the name to call the file by in a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named<'a> {
    /// The file's name, as the user gave it.
    pub name: &'a str,
    /// Its text.
    pub text: &'a str,
}

/// A logged pass as a look: the frame it was on, what it looked for and
/// the boxes it found. A box's extent is left out; nothing is counted by
/// it.
pub fn look(pass: &PassRecord) -> Look {
    Look {
        source: pass.source.clone(),
        pts: pass.pts,
        queries: pass.queries.clone(),
        found: pass
            .detections
            .iter()
            .map(|d| Found {
                query: d.query.clone(),
                bbox: d.bbox,
                score: f64::from(d.score),
            })
            .collect(),
    }
}

/// The passes of a detection log's `text` as looks, each with the 1-based
/// line it is on. Blank lines are skipped, as `ac_vision::parse_pass_log`
/// skips them; the first other line that is no pass record is the error.
pub fn looks(text: &str) -> Result<Vec<(usize, Look)>, PassLogError> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| match PassRecord::from_json_line(line) {
            Ok(pass) => Ok((i + 1, look(&pass))),
            Err(e) => Err(PassLogError {
                line: Some(i + 1),
                ..e
            }),
        })
        .collect()
}

/// Scores the run in `trace` against the passes in `passes`, by the
/// default rules. An error names the file and the line; see the module
/// docs for what is refused.
pub fn score(trace: Named<'_>, passes: Named<'_>) -> Result<Report, String> {
    let records = parse_trace(trace.text).map_err(|e| format!("{}: {e}", trace.name))?;
    if records.is_empty() {
        return Err(format!("{}: the trace has no records", trace.name));
    }
    let numbered = looks(passes.text).map_err(|e| format!("{}: {e}", passes.name))?;
    let (lines, looks): (Vec<usize>, Vec<Look>) = numbered.into_iter().unzip();
    let report = consistency::score(&records, &looks, &Rules::default())
        .map_err(|e| explain(&e, trace.name, passes.name, &lines))?;
    if report.total.looks == 0 && report.total.looks_unplaced > 0 {
        return Err(format!(
            "{}: none of its {} passes is on a frame of {}; this is not the log of that run",
            passes.name, report.total.looks_unplaced, trace.name
        ));
    }
    Ok(report)
}

/// `error` as a message that names the file and the line: a record's
/// number is its line in `trace`, and look `n` is on line `lines[n - 1]`
/// of `passes`.
fn explain(error: &ScoreError, trace: &str, passes: &str, lines: &[usize]) -> String {
    let line = |look: &usize| {
        let known = look.checked_sub(1).and_then(|i| lines.get(i));
        known.copied().unwrap_or(*look)
    };
    match error {
        ScoreError::TickOrder {
            record,
            tick,
            previous,
        } => format!(
            "{trace}: trace line {record}: tick {tick} does not come after tick {previous} of \
             the line before"
        ),
        ScoreError::SourceTwice { record, id } => {
            format!("{trace}: trace line {record}: source {id:?} is listed twice")
        }
        ScoreError::LookTwice {
            first,
            second,
            id,
            pts_ns,
        } => format!(
            "{passes}: detection log line {}: a second pass on the frame at {pts_ns} ns of \
             source {id:?} (the first is on line {})",
            line(second),
            line(first)
        ),
        ScoreError::Rules(_) => error.to_string(),
    }
}

/// Reads the report in `baseline` and compares `report` with it. An error
/// names the file: text that is no report of this build's version, or a
/// report counted by other rules.
pub fn against(
    baseline: Named<'_>,
    report: &Report,
    tolerances: &Tolerances,
) -> Result<Comparison, String> {
    let earlier =
        Report::from_json(baseline.text).map_err(|e| format!("{}: {e}", baseline.name))?;
    compare(&earlier, report, tolerances).map_err(|e| format!("{}: {e}", baseline.name))
}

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

/// The report as a short table for a person: the counts taken at the
/// looks, the counts taken from the trace alone, and a line for each
/// thing left out of them.
pub fn table(report: &Report) -> String {
    let rows = rows(report);
    let total = &report.total;
    let seconds = report.span_ns as f64 / 1e9;
    let mut out = format!(
        "{} ticks over {seconds:.1} s: {} looks, {} detections\n\n",
        report.ticks, total.looks, total.detections
    );
    let head = |titles: &[&str]| -> Vec<String> { titles.iter().map(|t| t.to_string()).collect() };
    let mut at_looks = vec![head(&[
        "at the looks",
        "looks",
        "detections",
        "covered",
        "uncovered",
        "doubled",
        "on_nothing",
        "episodes",
        "longest",
        "chains",
        "new_numbers",
    ])];
    let mut in_trace = vec![head(&[
        "in the trace",
        "ticks",
        "created",
        "retired",
        "late",
        "per_min",
        "lost",
        "recovered",
        "jumps",
    ])];
    for (name, ticks, t) in &rows {
        let covered = t.coverage().map(|c| format!("{:.1}%", 100.0 * c));
        let per_minute = report.retired_per_minute(t).map(|r| format!("{r:.2}"));
        let dash = || "-".to_string();
        let mut row = vec![name.clone(), t.looks.to_string(), t.detections.to_string()];
        row.push(covered.unwrap_or_else(dash));
        row.extend(
            [
                t.uncovered,
                t.doubled,
                t.on_nothing,
                t.on_nothing_episodes,
                t.on_nothing_longest,
                t.chains,
                t.new_numbers,
            ]
            .map(|n| n.to_string()),
        );
        at_looks.push(row);
        let mut row = vec![name.clone()];
        row.extend([*ticks, t.created, t.retired, t.retired_late].map(|n| n.to_string()));
        row.push(per_minute.unwrap_or_else(dash));
        row.extend([t.lost, t.recovered, t.jumps].map(|n| n.to_string()));
        in_trace.push(row);
    }
    out.push_str(&grid(&at_looks, 1));
    out.push('\n');
    out.push_str(&grid(&in_trace, 1));
    let notes = [
        (
            "passes on no frame of the trace, left out",
            total.looks_unplaced,
        ),
        (
            "boxes ignored (not finite, without a size, or with a score that is no number)",
            total.detections_ignored,
        ),
        (
            "uncovered detections under a subject of another prompt",
            total.uncovered_under_other,
        ),
    ];
    if notes.iter().any(|(_, count)| *count > 0) {
        out.push('\n');
    }
    for (what, count) in notes {
        if count > 0 {
            out.push_str(&format!("{what}: {count}\n"));
        }
    }
    out
}

/// Whether `delta` only repeats a change that a row below its own shows
/// with the same verdict: a source's total a change in one of its
/// queries, the report's total a change in a source. A total that is
/// worse while its rows are equal or better (each within a tolerance that
/// their sum exceeds) repeats nothing, and is shown.
fn repeats(delta: &Delta, all: &[Delta]) -> bool {
    let same = all
        .iter()
        .filter(|other| other.metric == delta.metric && other.verdict == delta.verdict);
    match (&delta.source, &delta.query) {
        (Some(_), Some(_)) => false,
        (Some(_), None) => same
            .filter(|other| other.source == delta.source)
            .any(|other| other.query.is_some()),
        (None, _) => same.into_iter().any(|other| other.source.is_some()),
    }
}

/// The comparison with the report in the file called `baseline`, in
/// lines: the outcome, every change (once, in the row furthest down that
/// shows it), and every row that only one of the two reports has.
pub fn verdicts(comparison: &Comparison, baseline: &str) -> String {
    let shown: Vec<&Delta> = comparison
        .deltas
        .iter()
        .filter(|delta| !repeats(delta, &comparison.deltas))
        .collect();
    let count = |verdict: Verdict| shown.iter().filter(|d| d.verdict == verdict).count();
    let (worse, changed, better) = (
        count(Verdict::Worse),
        count(Verdict::Changed),
        count(Verdict::Better),
    );
    // The outcome is the comparison's, not the shown lines', so that the
    // word can never say another thing than the exit status.
    let any = |verdict: Verdict| comparison.count(verdict) > 0;
    let outcome = if any(Verdict::Changed) || !comparison.absent.is_empty() {
        "not the same input"
    } else if any(Verdict::Worse) {
        "worse"
    } else if any(Verdict::Better) {
        "better"
    } else {
        "equal"
    };
    let mut out = format!("against {baseline}: {outcome}");
    if !shown.is_empty() {
        out.push_str(&format!(
            " ({worse} worse, {changed} changed, {better} better)"
        ));
    }
    out.push('\n');
    let lines: Vec<Vec<String>> = shown
        .iter()
        .map(|d| {
            let source = d.source.as_ref().map(|s| s.0.as_str());
            let query = d.query.as_ref().map(|q| q.0.as_str());
            vec![
                format!("  {}", d.verdict.name()),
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
    out
}

#[cfg(test)]
mod tests;
