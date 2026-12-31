//! Headless runs: the engine for a fixed time, optionally recording, with a
//! JSON summary.
//!
//! A run goes through these phases, each with its own time limit so a broken
//! setup fails with a message instead of hanging:
//!
//! 1. **Start** the engine on the wall clock with monitors and multiview
//!    tiles off (nobody is watching), and with `--trace` its trace writer
//!    first, so that the trace has every tick from the first. From here
//!    until the engine has shut down, the run holds the system awake (macOS
//!    `caffeinate`, see [`crate::awake`]), the detector load and the
//!    recording included; while it holds, the engine's own hold for the
//!    output is turned off. Elsewhere, or when `caffeinate` cannot start,
//!    the hold is skipped with a note on stderr.
//! 2. **Signal**: wait for a wide shot to become available. A headless run
//!    has no operator, so unless the director is in Auto mode (which
//!    establishes a shot by itself) the first wide is cut to program. A
//!    source that cannot be opened (a file that is not there) does not stop
//!    the engine, which keeps retrying it, so this phase waits for it like
//!    for any source and, when none delivers, says what keeps each offline
//!    ([`no_picture`]).
//! 3. **Detector**: when a source has discovery, wait until no source's
//!    detector is preparing, for at most [`DETECTOR_TIMEOUT`] (a cold
//!    CoreML compile of OWLv2 takes two to three minutes, and every new
//!    build pays CoreML's own part of it again), or, on a sidecar, for at
//!    least its `startup_timeout_s` ([`detector_limit`]), since the window
//!    would keep preparing that long too. Timing the run from the first
//!    wide would spend a short run on the load, and ending the process
//!    mid-compile would throw the compile away, since CoreML keeps only a
//!    compile that finished; so the run waits, and fails with "still
//!    loading" rather than reporting a detector that never ran.
//! 4. **Output**: with `--record`, start the program output and wait until
//!    ffmpeg runs. The output also streams when the config sets an RTMP URL.
//! 5. **Run** for the requested time, sampling snapshots to log program
//!    changes, the largest subject count and each shot's crop size range.
//!    An output that stops by itself in the middle of this is the
//!    engine's to start again (`ac_engine::output::restart`), as in a show
//!    nobody is watching: while a restart is under way
//!    (`OutputView::restart`) the run goes on, and counts it ([`sampler`]).
//!    Only an output that failed for good (a start that failed at once,
//!    which the engine does not retry) ends the run there. A run whose
//!    time is up while the output is still down has failed too
//!    ([`still_down`]): it would otherwise pass with nothing going out.
//! 6. **Stop** the output and wait for the recording to be finalized, check
//!    that every source delivered a picture at some point, then shut the
//!    engine down, which joins every thread and reaps ffmpeg, wait for the
//!    trace writer to write the last record, and end the hold, which reaps
//!    `caffeinate` (and notes one that had ended early). Nobody watches a
//!    headless run, so a source that stayed off the air throughout (a file
//!    that never appeared) fails it, with what kept it offline
//!    ([`never_delivered`]), instead of passing unseen.
//!
//! The run ends even when its engine does not: a shutdown that gives a
//! hung engine up fails the run, and the trace and the detection log that
//! engine still holds open are closed a few seconds later with what it
//! wrote before it hung ([`trace::LEFT_OPEN`]). The summary's `error`
//! names the first thing that failed; what failed after it (the shutdown,
//! a trace cut short) goes to stderr and the log ([`first`]).
//!
//! A termination signal (Ctrl-C, `SIGTERM`, `SIGHUP`) ends whichever phase
//! is running; the engine is then shut down as after a normal run (which
//! also finishes a running recording and ends the detector sidecar), and
//! the summary says [`INTERRUPTED`].
//!
//! The summary ([`summary`]) is always produced; `ok` is false and `error`
//! says why when a phase failed. It reports how each query's prompt was
//! read (what the detector was asked for, the shot words' sizes, the basis
//! and any notices) and what the newest detector pass on each source found
//! for it (the match count and best score, spec M2), so a prompt that does
//! not mean what the operator thought, or that the detector does not
//! understand, shows up in a headless run too. Snapshots are sampled every
//! [`SAMPLE`] from the detector phase on, so two program changes closer
//! together than that show as one, and a crop range can miss a single
//! tick's extreme. The output's part says how often it was started again
//! (`restarts`) and why last (`restart_error`): a run that got through a
//! restart is `ok`, and these are how a soak test learns that it had to.
//! Every restart is a new session, with its recording in a numbered file
//! beside the one before, so the output's other counts are those of the
//! last session.
//!
//! With `--trace`, the summary's `trace` gives the lines written, one per
//! tick, so it equals `ticks` unless the writer fell behind (`missing`);
//! a trace that cannot be created or written fails the run. A run whose
//! engine does not start removes its empty trace file and reports no
//! `trace`, so that the path is free when the command is run again. A run
//! whose source never delivered a picture did start, so it reports and
//! keeps its trace, as every run that ticked does.
//!
//! `--record-detections` works the same way ([`crate::detections`]): the
//! summary's `detections` gives the passes written, one per pass the
//! engine applied, so it equals the sources' `applied` passes in all
//! unless the writer fell behind (`missing`).
//!
//! This module runs the phases; the run's flags ([`HeadlessOptions`]) are
//! in `flags`, what it keeps of the snapshots it samples in [`sampler`],
//! and the summary's types in [`summary`] and its building
//! from the run's snapshots in `report` (the sidecar's part in `sidecar`,
//! the audio inputs' and their drift correction in `audio_inputs`).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::awake;
use crate::detections;
use crate::signals::QuitSignal;
use crate::trace::{self, TraceFile};
use ac_core::ShotId;
use ac_director::{CandidateKind, DirectorMode};
use ac_engine::{
    DetectorSettings, Engine, EngineCommand, EngineHandle, EngineOptions, EngineSnapshot,
    MonitorSettings, OutputState, OutputView, StudioConfig,
};
use ac_output::AwakeMode;

mod audio_inputs;
mod flags;
mod report;
mod sampler;
mod sidecar;
mod summary;

pub use flags::HeadlessOptions;
pub use summary::{
    DetectionsSummary, DirectorSummary, LoudnessSummary, MatchSummary, OutputSummary,
    ProgramSummary, QuerySummary, RecordingSummary, RetiredSummary, ShotSummary, SourceSummary,
    StreamSummary, SubjectSummary, Summary, TimingSummary, TraceSummary,
};

use report::{Totals, failed_to_start, summarize};
use sampler::Sampler;

/// Interval between snapshot samples.
const SAMPLE: Duration = Duration::from_millis(20);
/// Longest wait for a source to deliver its first frames.
const SIGNAL_TIMEOUT: Duration = Duration::from_secs(15);
/// Longest wait for the detectors to load, unless a sidecar's own startup
/// deadline is longer ([`detector_limit`]): a cold CoreML compile of OWLv2
/// took 140 to 176 s on an M3 Max, so this leaves room for a slower Mac.
const DETECTOR_TIMEOUT: Duration = Duration::from_secs(300);
/// Longest wait for ffmpeg to start.
const OUTPUT_START_TIMEOUT: Duration = Duration::from_secs(15);
/// Longest wait for the recording to be finalized.
const OUTPUT_STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs `config` headless on the wall clock; see the module docs.
pub fn run(
    config: StudioConfig,
    path: &Path,
    options: &HeadlessOptions,
    quit: &QuitSignal,
) -> Summary {
    run_with(
        config,
        path,
        options,
        EngineOptions::default(),
        quit,
        awake::log,
    )
}

/// [`run`] with explicit engine options (tests use a faster clock or a
/// stand-in `caffeinate`, which the run holds instead of the engine), and
/// with the run's notes passed to `log` instead of stderr.
pub fn run_with(
    mut config: StudioConfig,
    path: &Path,
    options: &HeadlessOptions,
    mut engine_options: EngineOptions,
    quit: &QuitSignal,
    mut log: impl FnMut(&str),
) -> Summary {
    let started = Instant::now();
    config.monitors = MonitorSettings::disabled();
    let mode = AwakeMode::for_display(config.monitors.feeds_display());
    let awake = awake::hold_for_run(&mut engine_options.keep_awake, mode, &mut log);
    let limit = detector_limit(&config.detector);
    let (trace, engine_options) = match trace::attach(options.trace.as_deref(), engine_options) {
        Ok(t) => t,
        Err(e) => return failed_to_start(path, options, started, e),
    };
    let passes = options.record_detections.as_deref();
    let (detections, engine_options) = match detections::attach(passes, engine_options) {
        Ok(d) => d,
        Err(e) => {
            // The trace's sender went with the options: its file is empty.
            let _ = trace.map(TraceFile::discard_if_empty);
            return failed_to_start(path, options, started, e);
        }
    };
    let engine = match Engine::start_with(config, engine_options) {
        Ok(e) => e,
        Err(e) => {
            // Nothing ticked, so the trace is empty: remove it, so that the
            // same command works once the cause is fixed.
            let error = match trace.and_then(|t| t.discard_if_empty().error) {
                Some(why) => format!("{e}; the trace failed: {why}"),
                None => e.to_string(),
            };
            let error = match detections.and_then(|d| d.discard_if_empty().error) {
                Some(why) => format!("{error}; the detection log failed: {why}"),
                None => error,
            };
            return failed_to_start(path, options, started, error);
        }
    };
    let _watch = crate::logs::watch(engine.handle());
    let mut sampler = Sampler::default();
    let error = drive(&engine, options, limit, &mut sampler, quit).err();
    let (ticks, threads_joined, final_snapshot, error) = match engine.shutdown() {
        Ok(r) => (r.ticks, r.threads_joined, Some(r.final_snapshot), error),
        Err(e) => (0, 0, None, first(error, Some(e.to_string()), &mut log)),
    };
    let (trace, error) = finish_trace(trace, ticks, error, &mut log);
    let end = final_snapshot.as_deref();
    let (detections, error) = finish_detections(detections, end, error, &mut log);
    awake::end_of_run(awake, &mut log);
    let last = sampler.last.clone().or(final_snapshot.clone());
    summarize(
        path,
        options,
        started,
        error,
        Totals {
            ticks,
            threads_joined,
            trace,
            detections,
        },
        last.as_deref(),
        final_snapshot.as_deref(),
        &sampler,
    )
}

/// The failure a run's summary names: `error`, the one that came first, or
/// `also` when the run had not failed yet. A failure that follows another
/// (an engine that would not stop after a phase had failed, a trace cut
/// short after that) is passed to `log`, so that it is said somewhere.
fn first(
    error: Option<String>,
    also: Option<String>,
    log: &mut impl FnMut(&str),
) -> Option<String> {
    match (error, also) {
        (Some(error), Some(also)) => {
            log(&also);
            Some(error)
        }
        (error, also) => error.or(also),
    }
}

/// Waits for the trace writer, once the engine has stopped (its sender went
/// with its thread; a writer whose engine was left behind is stopped after
/// [`trace::LEFT_OPEN`]), and sums the trace up against the `ticks` run.
/// A trace that failed or was cut short fails the run; see [`first`] for
/// which failure the summary names.
fn finish_trace(
    file: Option<TraceFile>,
    ticks: u64,
    error: Option<String>,
    log: &mut impl FnMut(&str),
) -> (Option<TraceSummary>, Option<String>) {
    let Some(file) = file else {
        return (None, error);
    };
    let path = file.path().to_owned();
    let report = file.finish();
    let summary = TraceSummary {
        path,
        records: report.lines,
        missing: ticks.saturating_sub(report.lines),
    };
    let failed = report.error.map(|e| format!("the trace failed: {e}"));
    (Some(summary), first(error, failed, log))
}

/// Waits for the detection log's writer as [`finish_trace`] does for the
/// trace's, and sums the log up against the passes applied by the engine
/// of `end`, its final snapshot. A log that failed or was cut short fails
/// the run; see [`first`] for which failure the summary names.
fn finish_detections(
    file: Option<TraceFile<ac_engine::PassRecord>>,
    end: Option<&EngineSnapshot>,
    error: Option<String>,
    log: &mut impl FnMut(&str),
) -> (Option<DetectionsSummary>, Option<String>) {
    let Some(file) = file else {
        return (None, error);
    };
    let path = file.path().to_owned();
    let report = file.finish();
    let applied: u64 = end.map_or(0, |s| s.sources.iter().map(|v| v.discovery.applied).sum());
    let summary = DetectionsSummary {
        path,
        records: report.lines,
        missing: applied.saturating_sub(report.lines),
    };
    let failed = report
        .error
        .map(|e| format!("the detection log failed: {e}"));
    (Some(summary), first(error, failed, log))
}

/// Why a run fails on an output that is in `state` where it should be
/// running or finished: the reason of one that failed, as the engine
/// words it, and the state itself of any other.
fn output_failed(state: &OutputState) -> String {
    match state {
        OutputState::Failed(why) => format!("the output failed: {why}"),
        other => format!("the output did not finish: it is {other:?}"),
    }
}

/// `why`, or why the engine died when it did (a dead engine also makes
/// every wait end early).
fn failure(h: &EngineHandle, why: &str) -> String {
    failure_in(&h.snapshot(), why)
}

/// `why`, or why the engine of `snap` died when it did.
fn failure_in(snap: &EngineSnapshot, why: &str) -> String {
    match &snap.fatal {
        Some(fatal) => format!("{why}: {fatal}"),
        None => why.to_owned(),
    }
}

/// Why phase 2 failed in `snap`: no source delivered a picture in time,
/// with the error of each source that has one (what keeps it offline).
fn no_picture(snap: &EngineSnapshot) -> String {
    let mut why = String::from("no source delivered a picture in time");
    for s in &snap.sources {
        if let Some(error) = &s.error {
            why.push_str(&format!("; source {}: {error}", s.id.0));
        }
    }
    why
}

/// Why a run failed in which a source of `snap` (the run's newest
/// snapshot) never delivered a picture, naming each such source with the
/// error that kept it offline, when it has one; `None` when every source
/// delivered.
fn never_delivered(snap: &EngineSnapshot) -> Option<String> {
    let silent: Vec<String> = snap
        .sources
        .iter()
        .filter(|s| s.frames == 0)
        .map(|s| match &s.error {
            Some(error) => format!("source {} never delivered a picture: {error}", s.id.0),
            None => format!("source {} never delivered a picture", s.id.0),
        })
        .collect();
    (!silent.is_empty()).then(|| silent.join("; "))
}

/// Why a run that a termination signal cut short failed.
pub const INTERRUPTED: &str = "interrupted by a termination signal";

/// How long phase 3 may wait for the detectors of `detector`: the fixed
/// [`DETECTOR_TIMEOUT`], or for a sidecar its `startup_timeout_s` plus
/// [`SIGNAL_TIMEOUT`] when that is longer. The sidecar's deadline counts
/// from its spawn at engine start, before phase 2, so this covers it with
/// room for the loaders to hand over to the core.
fn detector_limit(detector: &DetectorSettings) -> Duration {
    match detector {
        DetectorSettings::Sidecar(s) => {
            DETECTOR_TIMEOUT.max(Duration::from_secs_f64(s.startup_timeout_s) + SIGNAL_TIMEOUT)
        }
        _ => DETECTOR_TIMEOUT,
    }
}

/// Phases 2 to 6; returns why the run failed. Phase 3 waits for the
/// detectors for at most `detector_limit`. A termination signal (`quit`)
/// ends any phase early, and the caller shuts the engine down as after a
/// normal run.
fn drive(
    engine: &Engine,
    options: &HeadlessOptions,
    detector_limit: Duration,
    sampler: &mut Sampler,
    quit: &QuitSignal,
) -> Result<(), String> {
    let h = engine.handle();
    let snap = h
        .wait_until(SIGNAL_TIMEOUT, |s| {
            quit.requested() || first_wide(s).is_some()
        })
        .ok_or_else(|| failure(&h, &no_picture(&h.snapshot())))?;
    if quit.requested() {
        return Err(INTERRUPTED.into());
    }
    sampler.record(&snap);
    if snap.director.mode != DirectorMode::Auto && snap.switcher.program.is_none() {
        let wide = first_wide(&snap).expect("checked above");
        h.send(EngineCommand::SetPreview { shot: wide.clone() })
            .and_then(|_| {
                h.send(EngineCommand::Cut {
                    preview: Some(wide),
                })
            })
            .map_err(|e| format!("cannot put a wide on program: {e}"))?;
    }
    await_detectors(|| h.snapshot(), sampler, detector_limit, quit)?;
    if let Some(record) = &options.record {
        h.send(EngineCommand::StartOutput {
            rtmp_url: None,
            record_path: Some(record.clone()),
        })
        .map_err(|e| format!("cannot start the output: {e}"))?;
        // Snapshots published before the command was applied still say
        // Idle, so wait for a state the start leads to.
        let snap = h
            .wait_until(OUTPUT_START_TIMEOUT, |s| {
                quit.requested()
                    || !matches!(s.output.state, OutputState::Idle | OutputState::Starting)
            })
            .ok_or_else(|| failure(&h, "the output did not start in time"))?;
        if quit.requested() {
            return Err(INTERRUPTED.into());
        }
        if snap.output.state != OutputState::Running {
            return Err(format!("the output did not start: {:?}", snap.output.state));
        }
    }
    run_for(|| h.snapshot(), sampler, options.seconds, quit)?;
    if options.record.is_some() {
        h.send(EngineCommand::StopOutput)
            .map_err(|e| format!("cannot stop the output: {e}"))?;
        let snap = h
            .wait_until(OUTPUT_STOP_TIMEOUT, |s| {
                !matches!(s.output.state, OutputState::Running | OutputState::Stopping)
            })
            .ok_or_else(|| failure(&h, "the recording was not finalized in time"))?;
        sampler.record(&snap);
        if snap.output.state != OutputState::Finished {
            return Err(output_failed(&snap.output.state));
        }
    }
    never_delivered(&h.snapshot()).map_or(Ok(()), Err)
}

/// Phase 5: samples `snapshot` every [`SAMPLE`] for `seconds` of real
/// time, or until the engine stops, `quit`, or the output fails for good.
/// An output that stopped by itself is waited for while the engine is
/// starting it again; a run whose time ends before it is back has failed
/// ([`still_down`]). See the module docs.
fn run_for(
    mut snapshot: impl FnMut() -> Arc<EngineSnapshot>,
    sampler: &mut Sampler,
    seconds: f64,
    quit: &QuitSignal,
) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    let mut down = None;
    while Instant::now() < end {
        std::thread::sleep(SAMPLE.min(end.saturating_duration_since(Instant::now())));
        let snap = snapshot();
        sampler.record(&snap);
        if !snap.running {
            return Err(failure_in(&snap, "the engine stopped early"));
        }
        if quit.requested() {
            return Err(INTERRUPTED.into());
        }
        if matches!(snap.output.state, OutputState::Failed(_)) && snap.output.restart.is_none() {
            return Err(output_failed(&snap.output.state));
        }
        down = still_down(&snap.output);
    }
    down.map_or(Ok(()), Err)
}

/// Why a run must not end on `output` as if all were well: it stopped by
/// itself, and the restart the engine has under way (the message says
/// which, and after what) has not brought it back yet. `None` for an
/// output that runs, and for one without a restart under way, which is
/// for others to judge.
fn still_down(output: &OutputView) -> Option<String> {
    let restart = output.restart.as_ref()?;
    (output.state != OutputState::Running).then(|| {
        format!(
            "the output was down when the run ended: it stopped by itself ({}), and restart {} \
             had not brought it back",
            restart.error, restart.attempt
        )
    })
}

/// Phase 3: samples `snapshot` until no source's detector is preparing,
/// for at most `limit` (real time), or until `quit`; see the module docs.
fn await_detectors(
    mut snapshot: impl FnMut() -> Arc<EngineSnapshot>,
    sampler: &mut Sampler,
    limit: Duration,
    quit: &QuitSignal,
) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let snap = snapshot();
        sampler.record(&snap);
        if !snap.running {
            return Err(failure_in(&snap, "the engine stopped early"));
        }
        if quit.requested() {
            return Err(INTERRUPTED.into());
        }
        if !snap.sources.iter().any(|s| s.discovery.preparing) {
            return Ok(());
        }
        if started.elapsed() >= limit {
            return Err(format!(
                "the detector was still loading after {} s",
                limit.as_secs_f64()
            ));
        }
        std::thread::sleep(SAMPLE);
    }
}

/// The first available wide shot.
fn first_wide(snap: &EngineSnapshot) -> Option<ShotId> {
    snap.shots
        .iter()
        .find(|s| s.kind == CandidateKind::Wide && s.available)
        .map(|s| s.id.clone())
}

#[cfg(test)]
mod tests;
