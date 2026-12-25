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
//! counted against it (things nobody covers, subjects too many on a
//! thing, subjects on nothing, boxes that jump onto nothing, things that
//! change their number, trackers that doubt a subject that is there).
//! This module is what goes around the counting, as text in and text out,
//! so that all of it is tested without a file:
//!
//! * the arguments ([`ScoreCli`]), with a tolerance per metric;
//! * the detection log read into looks that remember their lines
//!   ([`looks`]), so that a fault in the log is named by file and line;
//! * [`score`], which refuses what cannot be a run and its log (a trace
//!   without records; a log none of whose passes is on a frame of the
//!   trace) rather than report zeros for it;
//! * the comparison with a baseline ([`against`]) and the exit status it
//!   comes to ([`exit_status`]);
//! * what a person reads ([`text`]): the table of a report, and the
//!   comparison with each change told once.
//!
//! The binary (`src/bin/eval-score.rs`) owns the files.
//!
//! # The exit status
//!
//! A nightly check acts on the status alone, so each answer has its own:
//!
//! * [`PASSES`] (0): scored, and there is no baseline, or no fault count
//!   rose above the baseline's by more than its tolerance.
//! * [`FAULT_ROSE`] (1): scored, and on the baseline's input a fault
//!   count rose.
//! * [`UNUSABLE`] (2): a file or an argument cannot be used, and nothing
//!   was scored; arguments that do not parse exit with it as well.
//! * [`OTHER_INPUT`] (3): scored, and the baseline is of other input: an
//!   input count differs, a source or a query is in one of the two
//!   reports only, or the baseline has the counts of certainty and this
//!   run's trace carried no confidences. That says nothing about the
//!   build: the footage, the log, the trace or the baseline is not the
//!   one the check was set up with.
//!
//! # Certainty
//!
//! A trace that `eval-runner --trace` wrote carries the fast tracker's
//! confidence in each subject (`ac_eval::trace::confidence`), and [`score`]
//! reads it from the same text as the records. A trace without it (the
//! app's, or an older runner's) scores all the same; its report counts
//! nothing as unsure, the table says so, and a comparison with a report
//! that has those counts leaves them out and says that too. Against a
//! baseline without them a run passes on the other counts. Against a
//! baseline with them a run without is [`OTHER_INPUT`]: one of the three
//! is a fault count, and a check must not drop a fault because the trace
//! came from the wrong program.
//!
//! # Invariants
//!
//! * Equal texts give equal reports and equal tables, to the byte: nothing
//!   here reads a clock, the environment or a file.
//! * No text makes anything here panic. Every refusal is a message that
//!   begins with the name of the file it is about and gives the line where
//!   there is one.
//! * The exit status is the comparison's outcome and nothing else
//!   ([`exit_status`]); what is printed is worded from the same outcome.

use std::path::PathBuf;

use ac_eval::consistency::{
    self, Comparison, Found, Kind, Look, Metric, Outcome, Report, Rules, ScoreError, Tolerances,
    compare,
};
use ac_eval::trace::{parse_confidences, parse_trace};
use ac_vision::{PassLogError, PassRecord};
use clap::Parser;

pub mod text;

/// The exit status of a run that was scored and passes: there is no
/// baseline, or no fault count rose.
pub const PASSES: u8 = 0;

/// The exit status of a report in which a fault count rose above the
/// baseline's by more than its tolerance.
pub const FAULT_ROSE: u8 = 1;

/// The exit status for a file or an argument that cannot be used.
pub const UNUSABLE: u8 = 2;

/// The exit status of a report that is not of its baseline's input.
pub const OTHER_INPUT: u8 = 3;

/// The exit status that answers for a run that was scored and, where
/// there is a baseline, compared; see the module docs.
pub fn exit_status(comparison: Option<&Comparison>) -> u8 {
    match comparison.map(Comparison::outcome) {
        None | Some(Outcome::Passes) => PASSES,
        Some(Outcome::FaultRose) => FAULT_ROSE,
        Some(Outcome::OtherInput) => OTHER_INPUT,
    }
}

/// What `--help` says under the options: the exit statuses, and every
/// metric a tolerance can be given for, by what a change of it means.
fn after_help() -> String {
    let names = |kind: Kind| -> String {
        let of_kind = Metric::ALL.into_iter().filter(|m| m.kind() == kind);
        of_kind.map(Metric::name).collect::<Vec<_>>().join(", ")
    };
    format!(
        "Exit status: {PASSES} with no baseline, or when no fault count rose above the \
         baseline's by more than its tolerance; {FAULT_ROSE} when a fault count rose; \
         {OTHER_INPUT} when the baseline is of other input (an input count differs, a \
         source or a query is in one report only, or the baseline has the counts of \
         certainty and this trace carries no confidences); {UNUSABLE} when a file or an \
         argument cannot be used.\n\n\
         Metrics, for --tolerance. Input, where a difference means other footage: {}. Faults, \
         where a count that rose fails: {}. Information, compared and never failed for: {}. \
         What each one means: docs/headless.md, \"Scoring a replay\".",
        names(Kind::Input),
        names(Kind::Fault),
        names(Kind::Information)
    )
}

/// The arguments of `eval-score`; see the module docs.
#[derive(Debug, Clone, PartialEq, Parser)]
#[command(
    name = "eval-score",
    version,
    about = "Scores a run's trace against the detection log it recorded, with no labels, and \
             compares the report with a baseline",
    after_help = after_help()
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
/// default rules, with the trackers' confidences where the trace carries
/// them. An error names the file and the line; see the module docs for
/// what is refused.
pub fn score(trace: Named<'_>, passes: Named<'_>) -> Result<Report, String> {
    let records = parse_trace(trace.text).map_err(|e| format!("{}: {e}", trace.name))?;
    if records.is_empty() {
        return Err(format!("{}: the trace has no records", trace.name));
    }
    let confidences = parse_confidences(trace.text).map_err(|e| format!("{}: {e}", trace.name))?;
    let numbered = looks(passes.text).map_err(|e| format!("{}: {e}", passes.name))?;
    let (lines, looks): (Vec<usize>, Vec<Look>) = numbered.into_iter().unzip();
    let report = consistency::score(&records, &confidences, &looks, &Rules::default())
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

#[cfg(test)]
mod testkit;

#[cfg(test)]
mod tests;
