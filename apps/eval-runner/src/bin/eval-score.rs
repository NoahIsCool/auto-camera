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
//! The exit status is the answer a nightly check acts on:
//!
//! * 0: scored, and there is no baseline or the report passes against it;
//! * 1: scored, and a fault count is worse than the baseline's, an input
//!   count changed, or a source or a query is in one of the two reports
//!   only (the report is still written and the table printed);
//! * 2: a file could not be read or is not what it should be, or the
//!   report could not be written; the message on stderr names the file
//!   and, where there is one, the line. Arguments that do not parse exit
//!   with 2 as well.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser;
use eval_runner::score::{self, Named, ScoreCli};

/// The exit status of a report that does not pass against its baseline.
const WORSE: u8 = 1;

/// The exit status for input that cannot be used.
const UNUSABLE: u8 = 2;

/// Parses the arguments, scores, and answers with the exit status; see
/// the module docs.
fn main() -> ExitCode {
    let cli = ScoreCli::parse();
    match run(&cli) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(WORSE),
        Err(message) => {
            eprintln!("eval-score: {message}");
            ExitCode::from(UNUSABLE)
        }
    }
}

/// Scores and compares what `cli` asks for, writes and prints the result,
/// and returns whether the report passes; see the module docs.
fn run(cli: &ScoreCli) -> Result<bool, String> {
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
    let mut text = score::table(&report);
    if let Some((name, comparison)) = &comparison {
        text.push('\n');
        text.push_str(&score::verdicts(comparison, name));
    }
    // A reader that went away (a closed pipe) does not change the answer.
    let _ = std::io::stdout().write_all(text.as_bytes());
    Ok(comparison.is_none_or(|(_, comparison)| comparison.passes()))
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
