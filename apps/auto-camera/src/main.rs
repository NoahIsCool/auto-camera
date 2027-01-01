//! `auto-camera`: the operator app.
//!
//! The app is a thin shell around [`ac_engine::Engine`], which runs the
//! whole pipeline (sources, discovery, tracking, framing, switching,
//! compositing, output) on its own threads. The shell reads the engine's
//! immutable snapshots and sends it commands; it owns no studio state of its
//! own beyond what the operator is typing. It runs in one of two ways:
//!
//! - **Window** (default, [`ui`]): a native eframe/egui operator console with
//!   preview and program monitors, the multiview, transition controls, the
//!   query, director and output panels and a status bar.
//! - **Headless** (`--headless`, [`headless`]): runs the engine for a fixed
//!   time, optionally recording program, and prints a JSON summary, for
//!   demos, CI and soak tests.
//!
//! - **Check** (`--check`, [`check`]): starts nothing; lists the problems
//!   with the config and the files, tools and folders it names, so a show
//!   does not find them at its start.
//! - **Audio devices** (`--list-audio-devices`, [`audio_devices`]): starts
//!   nothing and reads no config; lists the Mac's audio input devices with
//!   the UIDs a `kind = "device"` audio input names.
//!
//! `--config` opens a studio file or a show saved from one ([`show`]);
//! without it the app opens `config/show.toml`, the operator's own studio,
//! in the app's home: the working folder when the studio or the example
//! configs are there, else the checkout the executable was built in, which
//! the launch then moves to ([`home`]), so that the studio is found from
//! the Finder, the Dock or any folder of a terminal.
//! When that is missing the window opens on the source picker, which
//! writes it from the video file or cameras the operator chooses
//! ([`setup`]; the window's Sources button opens the same picker later),
//! and a headless run says how to make one and exits 2. Neither falls back
//! to the demo, which needs `--demo` ([`cli`]). The
//! window's Save show writes the queries, director and transition to a
//! show file (`--save-show PATH`, or a default one), which opens again as
//! its studio file with the show laid over it. The window of a launch
//! that named nothing opens the default one by itself, so what the
//! operator saved is there the next day ([`ui`]); a headless run reads
//! the studio file alone, since a scripted run names what it runs. A
//! `--save-show` path the
//! window cannot save to (the studio file itself) is a usage error before
//! anything starts.
//!
//! A config that does not load, or a studio whose engine does not start
//! (a detector that cannot run here), ends a headless run, which has no
//! way to put it right. The window opens all the same, on a card that says
//! what is wrong and offers the ways out ([`ui`]): an operator is never
//! left with an app that will not open and a file to edit. Closing the
//! window with the studio still not open gives the status the headless
//! run gives.
//!
//! Ctrl-C, `SIGTERM` and `SIGHUP` shut the engine down as closing the
//! window does ([`signals`]), so the detector sidecar never outlives the
//! app; a second signal exits at once. Warnings about the config (a missing
//! `schema` key) go to stderr, and the window shows them in its status bar.
//!
//! In either mode `--trace PATH` writes the engine's per-tick trace as JSON
//! Lines ([`trace`]): the file is created before the engine starts, the
//! engine is given its channel, and the app waits for the last line once
//! the engine has stopped. In the window it is the trace of the first
//! engine that starts. A run in which no engine started (a setup no
//! retry mends, such as a detector sidecar whose program is missing, in a
//! headless run or in a window closed on its trouble card)
//! removes the empty file, so that the same command works once the cause
//! is fixed. A source that cannot be opened does not stop the engine (it
//! starts offline and is retried), so a run with a missing source file
//! ticks and, like every run that ticked, keeps its trace.
//! `--record-detections PATH` writes every detector pass the engine
//! applied the same way ([`detections`]), for the eval runner to replay.
//!
//! Quitting does not wait for an engine that will not stop. The engine's
//! own shutdown gives a hung engine thread up after half a minute and
//! says so on stderr and in the log; the thread keeps the trace's and the
//! detection log's channels open, so the wait for their last lines is
//! bounded too ([`trace::LEFT_OPEN`]): each file is closed with what the
//! engine wrote before it hung, the app says that it was cut short, and
//! the run ends with status 1.
//!
//! On macOS the system is kept awake while output runs in the window, and
//! for the whole of a headless run ([`awake`]); elsewhere a note on stderr
//! and in the log says it is not. For the whole of either run macOS is
//! also told not to nap the app, so that the program keeps its time while
//! the window is covered, minimized or behind the lock screen ([`nap`]).
//!
//! Every window and headless run keeps a log and writes a crash report on
//! a panic ([`logs`]); a check writes none. The warnings and errors the app
//! prints on stderr go to the log too.
//!
//! Exit status: 0 on success, 1 when the engine, the output, the trace or
//! the detection log failed (or the audio devices could not be listed, or
//! the window could not open), 2 for usage and configuration errors and
//! when `--check` found a problem, 130 after a termination signal.

mod audio_devices;
mod awake;
mod check;
mod cli;
mod detections;
mod headless;
mod home;
mod logs;
mod nap;
mod setup;
mod show;
mod signals;
#[cfg(test)]
mod testing;
mod trace;
mod ui;

use std::path::Path;
use std::process::ExitCode;

use ac_engine::{EngineOptions, StudioConfig};
use clap::Parser;

use cli::Cli;
use signals::QuitSignal;

/// Parses the command line, then checks the studio, or loads the config
/// and runs the window or a headless run; see the module docs for the exit
/// status.
fn main() -> ExitCode {
    let mut cli = Cli::parse();
    // First, before a path is read or a thread started: a launch from
    // another folder moves to the app's home.
    let settled = home::settle(&mut cli);
    if let Some(note) = &settled.note {
        eprintln!("auto-camera: {note}");
    }
    let config = cli.config_path();
    let default_config = cli.default_config();
    if cli.check {
        return check::run(&config, default_config);
    }
    if cli.list_audio_devices {
        return audio_devices::run();
    }
    let first_run = default_config && !config.exists();
    if first_run && cli.headless {
        // A bare headless launch with no studio of its own yet: say how to
        // make one rather than fall back to the demo.
        eprintln!("auto-camera: no studio config at {}", cli::DEFAULT_CONFIG);
        eprintln!("{}", check::DEFAULT_CONFIG_HINT);
        return ExitCode::from(2);
    }
    let mut log = logs::LogSession::start(cli.log_dir.as_deref());
    if let Some(note) = &settled.note {
        tracing::info!("{note}");
    }
    // Before the engine: from here to the end of the process macOS is not
    // to nap the app, whatever covers its window.
    let _awake_to_its_clock = nap::hold();
    let quit = QuitSignal::new();
    if let Err(e) = quit.install() {
        eprintln!("auto-camera: {e}");
        tracing::error!("{e}");
    }
    if cli.headless {
        return run_headless(cli, &config, &mut log, &quit);
    }
    let launch = ui::Launch {
        config,
        demo: cli.demo,
        plain: default_config,
    };
    let start = if first_run {
        // The window opens on the source picker, which writes the studio.
        tracing::info!(
            "no studio config at {}: opening the source picker",
            cli::DEFAULT_CONFIG
        );
        ui::Start::Picker
    } else {
        match ui::load(&launch, cli.save_show.as_deref(), show::shows_dir()) {
            Ok(found) => {
                warn(&found.loaded.warnings);
                log.studio(&found.path, &found.loaded);
                if let (Some(_), Err(e)) = (&cli.save_show, &found.show) {
                    eprintln!("auto-camera: --save-show: {e}");
                    tracing::error!("--save-show: {e}");
                    return ExitCode::from(2);
                }
                ui::Start::Studio(Box::new(ui::Opened::found(found, cli.demo)))
            }
            Err(e) => {
                // The window opens all the same, on a card that says this
                // and offers the ways to put it right.
                eprintln!("auto-camera: {e}");
                tracing::error!("{e}");
                ui::Start::Unloaded(e)
            }
        }
    };
    let setup = ui::Setup {
        launch,
        save_show: cli.save_show,
        shows: show::shows_dir(),
        lost: settled.lost,
        options: None,
        lister: ui::LIST_CAMERAS,
        audio: ui::LIST_AUDIO,
    };
    let passes = cli.record_detections.as_deref();
    run_window(start, setup, cli.trace.as_deref(), passes, &quit)
}

/// Prints the loader's `warnings` on stderr and writes them to the log.
fn warn(warnings: &[String]) {
    for warning in warnings {
        eprintln!("auto-camera: warning: {warning}");
        tracing::warn!("{warning}");
    }
}

/// Loads the studio at `config` and runs it headless as `cli` says,
/// printing the summary; see the module docs for the exit status. A config
/// that does not load ends the run with status 2: there is no window to
/// put it right in.
fn run_headless(
    cli: Cli,
    config: &Path,
    log: &mut logs::LogSession,
    quit: &QuitSignal,
) -> ExitCode {
    let loaded = match StudioConfig::load_with_warnings(config) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("auto-camera: {e}");
            tracing::error!("{e}");
            if cli.default_config() {
                eprintln!("{}", check::DEFAULT_CONFIG_HINT);
            }
            return ExitCode::from(2);
        }
    };
    warn(&loaded.warnings);
    log.studio(config, &loaded);
    let options = headless::HeadlessOptions {
        seconds: cli.seconds,
        record: cli.record,
        trace: cli.trace,
        record_detections: cli.record_detections,
    };
    let summary = headless::run(loaded.config, config, &options, quit);
    match &summary.error {
        Some(e) => tracing::error!("headless run failed: {e}"),
        None => tracing::info!("headless run done"),
    }
    match serde_json::to_string_pretty(&summary) {
        Ok(json) => println!("{json}"),
        Err(e) => {
            eprintln!("auto-camera: cannot print the summary: {e}");
            tracing::error!("cannot print the summary: {e}");
        }
    }
    if quit.requested() {
        ExitCode::from(signals::INTERRUPTED)
    } else if summary.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs the operator window on `start` until it is closed, opening studios
/// as `setup` says, and writing the per-tick trace of the first engine
/// that starts to `trace` and its applied detector passes to `log` if
/// given. See the module docs for the exit status.
fn run_window(
    start: ui::Start,
    setup: ui::Setup,
    trace: Option<&Path>,
    log: Option<&Path>,
    quit: &QuitSignal,
) -> ExitCode {
    let (trace, options) = match trace::attach(trace, EngineOptions::default()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("auto-camera: {e}");
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let (log, options) = match detections::attach(log, options) {
        Ok(d) => d,
        Err(e) => {
            // The trace's sender went with the options: its file is empty.
            let _ = trace.map(trace::TraceFile::discard_if_empty);
            eprintln!("auto-camera: {e}");
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let setup = ui::Setup {
        options: Some(options),
        ..setup
    };
    let unloaded = matches!(start, ui::Start::Unloaded(_));
    let result = ui::run(start, setup, quit.clone());
    // The window's engine has stopped, and its senders with it; an engine
    // that would not stop was left behind, and the writers do not wait on
    // it for long. A window in which no engine started (it did not open,
    // or stayed on its trouble card) leaves no empty trace or log behind.
    let ticked = result.as_ref().is_ok_and(|ended| ended.started);
    let report = trace.map(|t| match ticked {
        true => t.finish(),
        false => t.discard_if_empty(),
    });
    let log_report = log.map(|l| match ticked {
        true => l.finish(),
        false => l.discard_if_empty(),
    });
    let trace_error = report.and_then(|r| r.error);
    let log_error = log_report.and_then(|r| r.error);
    if let Err(e) = &result {
        eprintln!("auto-camera: {e}");
        tracing::error!("{e}");
    }
    for e in trace_error.iter().chain(&log_error) {
        eprintln!("auto-camera: {e}");
        tracing::error!("{e}");
    }
    let failed = trace_error.is_some() || log_error.is_some();
    match result {
        Ok(_) if quit.requested() => ExitCode::from(signals::INTERRUPTED),
        Ok(ended) if !failed => match ended.trouble {
            // Closed with the studio still not open: what stood in the way
            // decides the status, as it does for a headless run.
            Some(ui::Kind::Config) => ExitCode::from(2),
            Some(ui::Kind::Engine) => ExitCode::FAILURE,
            None => ExitCode::SUCCESS,
        },
        // No window to show the config's error in: it is the error still.
        Err(_) if unloaded => ExitCode::from(2),
        _ => ExitCode::FAILURE,
    }
}
