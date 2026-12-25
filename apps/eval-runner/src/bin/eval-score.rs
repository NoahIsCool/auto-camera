//! `eval-score`: scores a run's trace against the detection log it
//! recorded, and compares the report with a baseline; see
//! `eval_runner::score` and `ac_eval::consistency`.
//!
//! The binary owns the files. It reads the trace, the log and the
//! baseline, then scores and compares, so input that cannot be used fails
//! before anything is written or printed. It writes the report where
//! `--out` says (refusing a file that exists, as the runner refuses to
//! overwrite a trace) and prints the table and the comparison on stdout.
//!
//! The exit status is the answer a nightly check acts on
//! (`eval_runner::score`, "The exit status"):
//!
//! * 0: scored, and there is no baseline or no fault count rose above
//!   the baseline's by more than its tolerance;
//! * 1: scored, and on the baseline's input a fault count rose;
//! * 3: scored, and the baseline is of other input: an input count
//!   differs, a source or a query is in one of the two reports only, or
//!   the baseline has the counts of certainty and this trace carries no
//!   confidences;
//! * 2: a file could not be read or is not what it should be, or the
//!   report could not be written; the message on stderr names the file
//!   and, where there is one, the line. Arguments that do not parse exit
//!   with 2 as well.
//!
//! With 1 and 3 the report is still written and the table printed, with
//! the comparison under it.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser;
use eval_runner::score::{self, Named, ScoreCli};

/// Parses the arguments, scores, and answers with the exit status; see
/// the module docs.
fn main() -> ExitCode {
    let cli = ScoreCli::parse();
    match run(&cli) {
        Ok(status) => ExitCode::from(status),
        Err(message) => {
            eprintln!("eval-score: {message}");
            ExitCode::from(score::UNUSABLE)
        }
    }
}

/// Scores and compares what `cli` asks for, writes and prints the result,
/// and returns the exit status that answers for it; see the module docs.
fn run(cli: &ScoreCli) -> Result<u8, String> {
    let tolerances = cli.tolerances()?;
    let trace = read(&cli.trace, "trace")?;
    let passes = read(&cli.passes, "detection log")?;
    let (trace_name, passes_name) = (called(&cli.trace), called(&cli.passes));
    let report = score::score(
        Named {
            name: &trace_name,
            text: &trace,
        },
        Named {
            name: &passes_name,
            text: &passes,
        },
    )?;
    let comparison = match &cli.baseline {
        None => None,
        Some(path) => {
            let (name, text) = (called(path), read(path, "baseline")?);
            let baseline = Named {
                name: &name,
                text: &text,
            };
            let comparison = score::against(baseline, &report, &tolerances)?;
            Some((name, comparison))
        }
    };
    if let Some(path) = &cli.out {
        write_new(path, &report.to_json())?;
    }
    let mut text = score::text::table(&report);
    if let Some((name, comparison)) = &comparison {
        text.push('\n');
        text.push_str(&score::text::verdict(comparison, name));
    }
    // A reader that went away (a closed pipe) does not change the answer.
    let _ = std::io::stdout().write_all(text.as_bytes());
    Ok(score::exit_status(comparison.as_ref().map(|(_, c)| c)))
}

/// What the file at `path` is called in a message.
fn called(path: &Path) -> String {
    path.display().to_string()
}

/// The text of the `what` file at `path`.
fn read(path: &Path, what: &str) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read the {what} {}: {e}", path.display()))
}

/// Writes `text` to a new file at `path`, which must not exist yet. A file
/// that could not be written whole is removed.
fn write_new(path: &Path, text: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("cannot create the report {}: {e}", path.display()))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.flush())
        .map_err(|e| {
            let _ = std::fs::remove_file(path);
            format!("cannot write the report {}: {e}", path.display())
        })
}
