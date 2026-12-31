//! The engine runtime: threads, channels, mailboxes and the master clock.
//!
//! [`Engine::start`] opens every source, builds one detector per source
//! ([`Detectors::build`]; a sidecar detector starts its one shared process
//! here), and spawns:
//!
//! * one **supervisor** per source (`ac-supervise-<source>`, see
//!   `ac_sources::supervisor`), which owns the source's current connection
//!   and opens it again, with a backoff of 0.5 s doubling to 8 s, whenever
//!   it fails, and one per audio input (`ac-audio-supervise-<input>`, see
//!   [`crate::program_audio`]), the same for an audio-only feed;
//! * the **engine thread** (`ac-engine`), which owns the [`EngineCore`],
//!   the sources, the discovery workers' inboxes, the sidecar service (if
//!   any) and the [`OutputController`], and runs the master clock: one tick
//!   per output frame on the injected [`Clock`]
//!   ([`TickSchedule`](crate::schedule::TickSchedule));
//! * one **discovery worker** per source with a detector
//!   (`ac-discovery-<source>`);
//! * whatever the sources, the sidecar service and the output spawn
//!   internally (decoders, the sidecar process and its `ac-sam-*` threads,
//!   ffmpeg pipes, and on macOS `caffeinate` while output runs), owned by
//!   those objects.
//!
//! A source that cannot be opened at start (a file that is not there yet)
//! does not stop the engine: it starts offline, described by its
//! placeholder ([`crate::config::SourceEntry::placeholder_info`]), its
//! snapshot says why ([`crate::SourceView::error`]), and its supervisor
//! keeps trying, so it goes on air once the input appears. The other
//! sources run meanwhile. Once it delivers, its description is the input's
//! own (`VideoSource::current_info`): the core takes its size and rate,
//! and an output started from then on carries its audio when it is the
//! program audio source (an output already running keeps the format it
//! started with). Only a configuration mistake that no retry can mend
//! fails the start ([`StudioConfig::validate`]).
//!
//! Communication is by message passing only:
//!
//! | From → to | Channel | Policy |
//! |---|---|---|
//! | source → engine | [`ac_media::LatestFrame`] inside the source | newest frame only, read at every wake; a source other than the phase reference keeps up to 4 in its [`PresentationBuffer`] |
//! | audio input → engine | bounded [`ac_media::AudioRing`] inside the input | drained every tick; oldest block dropped when full |
//! | engine → worker | [`Slot`](crate::mailbox::Slot) per worker | newest request only |
//! | worker → engine | `mpsc` channel | drained every tick; stale results dropped |
//! | worker → engine | `mpsc` channel per worker | one "loaded" message, read every tick |
//! | caller → engine | `mpsc` channel of [`EngineCommand`] + reply channel | applied in order at tick start |
//! | engine → callers | [`Latest`]`<Arc<EngineSnapshot>>` | newest snapshot only |
//! | engine → encoder | bounded queues inside [`ac_output::ProgramEncoder`] | drop and repay |
//! | engine → trace writer | bounded [`TraceSender`] of [`EngineOptions::trace`] | never waits: a full channel drops the record ([`crate::trace`]) |
//! | engine → detection log writer | bounded [`PassSender`] of [`EngineOptions::detections`] | never waits: a full channel drops the pass ([`crate::detection_log`]) |
//!
//! No lock is shared between threads except inside these mailboxes, and none
//! is held across I/O. [`Engine::shutdown`] (or dropping the [`Engine`])
//! sends [`EngineCommand::Shutdown`]; the engine thread then, in this
//! order, finishes the encoder (the recording is finalized; at most
//! [`crate::output::SHUTDOWN_LIMIT`]) and publishes a snapshot that says
//! how the output ended, stops the sidecar (interrupting a
//! pass or a load in progress, so the workers end at once; see
//! [`crate::detectors`]; its final status stays readable for the final
//! snapshot), stops and joins the workers (one after the other, each for
//! at most [`crate::discovery::STOP_TIMEOUT`]: a pass that hangs is left
//! behind), stops every source and audio input, publishes a final
//! snapshot with `running == false` and exits, and `shutdown` joins it.
//! No thread or child process outlives an engine that stops.
//!
//! Stopping must end even when a part of the engine does not: quitting the
//! app runs through `shutdown`, and an app that cannot be quit is worse
//! than a thread left behind. Most steps above have a time limit of their
//! own (a few seconds each), but a step can still hang in a call nobody
//! bounded (a probe of a destination or a device that never answers). So
//! `shutdown` waits for the engine thread for at most
//! [`SHUTDOWN_TIMEOUT`], several times what all the steps of a healthy
//! studio take together, and then gives the thread up: it returns
//! [`EngineError::ShutdownTimedOut`] and detaches the thread, which keeps
//! what it owns and finishes by itself if its call ever returns. The
//! snapshots then still say `running`, since only the engine thread
//! publishes them; the error is how the caller learns of it. Of the
//! output they say the truth all the same: its end, once the encoder
//! was finished, which is the first step and has a snapshot of its own.
//! Of a session that still reads as under way the thread had published
//! no end when it was given up: it had not come to that step, though a
//! Stop that was under way may have finished the encoder beside it.
//!
//! That limit is why the encoder is finished first. The steps add up: a
//! studio whose detectors all hang in a pass waits five seconds for each,
//! and with enough sources the sum passes any fixed limit. Whatever the
//! limit cuts short must therefore not be the one step the operator cannot
//! get back, the end of the recording: a file that was not finished may
//! not play. Finished first, the encoder has its whole time
//! ([`crate::output::SHUTDOWN_LIMIT`], at most half of
//! [`SHUTDOWN_TIMEOUT`], which the build checks) before any step that can
//! hang begins, however many sources there are; what the limit can still
//! cut short is only the wait for parts that hang.
//!
//! The engine thread can also die: a bug that panics anywhere in a tick or
//! a command unwinds it. Unwinding drops what the thread owned, the output
//! first for the same reason (the encoder is finished, then sources stop
//! and the workers are joined), and the thread then publishes a last
//! snapshot with `running == false` and [`EngineSnapshot::fatal`] saying
//! why, before the panic continues to [`Engine::shutdown`] (which reports
//! [`EngineError::Panicked`]). Every reader therefore learns that the engine
//! is gone from the snapshots alone: the operator window shows it,
//! [`EngineHandle::wait_until`] returns at once and a headless run fails,
//! instead of watching a frozen "running" snapshot forever. That last
//! snapshot stays on screen and nobody acts on it any more, so it promises
//! nothing: its output is not live, no restart of the output is announced
//! ([`OutputView::restart`] is cleared) and the machine is not held awake.
//!
//! This module starts and stops the engine and owns the state the engine
//! thread is given; the loop that thread runs is in the private
//! `engine_thread` module, and the callers' side, [`EngineHandle`], in
//! `handle`.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use ac_media::{SourceInfo, VideoSource};
use ac_output::{AwakeMode, Caffeinate};
use ac_sidecar::SidecarService;
use ac_sources::{Backoff, Clock, WallClock, open_supervised};
use thiserror::Error;

use crate::command::{CommandError, CommandReply, EngineCommand};
use crate::config::{ConfigError, StudioConfig};
use crate::core::EngineCore;
use crate::detection_log::{PassRecord, PassSender};
use crate::detectors::Detectors;
use crate::discovery::join::join_within;
use crate::discovery::{DiscoveryResult, DiscoveryWorker};
use crate::mailbox::Latest;
use crate::output::OutputController;
use crate::presentation::{PresentationBuffer, buffers_for, stats_by_source};
use crate::program_audio::ProgramAudio;
use crate::schedule::TickTimer;
use crate::snapshot::{EngineSnapshot, OutputView, TimingView};
use crate::trace::{TraceSender, Tracer};

mod engine_thread;
mod handle;

use engine_thread::{panic_message, publish_fatal};
use handle::Envelope;
pub use handle::{EngineHandle, PendingReply};

/// How long [`EngineHandle::send`] waits for the engine's answer.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// How long [`Engine::shutdown`] (and dropping an [`Engine`]) waits for the
/// engine thread to stop before it gives the thread up; see the module
/// docs. A healthy studio stops within a few seconds: the encoder flushes
/// in well under one, the sidecar ends in about two.
///
/// The encoder is finished first and may take up to
/// [`SHUTDOWN_LIMIT`](crate::output::SHUTDOWN_LIMIT) (twelve seconds: an
/// ffmpeg that does not end is killed after eight, and four are for a
/// start that was under way and for the kill). That is at most half of
/// this limit (the build checks it, just below), so the recording always
/// has its whole time, and the tick that was running when the stop was
/// asked for has room before it. What is left covers the sidecar and three
/// detector passes that hang (each is waited for five seconds, one after
/// the other); a studio with more hung detectors than that is given up at
/// the limit, with its recording final long before. So a limit reached
/// means a hang, not a slow stop, and the recording has had its whole
/// time by then.
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);

/// Checked when the crate is built: finishing the output, the first step
/// of a shutdown, takes at most half of [`SHUTDOWN_TIMEOUT`], so no limit
/// of the shutdown can cut the recording short (see the module docs).
const _: () =
    assert!(2 * crate::output::SHUTDOWN_LIMIT.as_millis() <= SHUTDOWN_TIMEOUT.as_millis());

/// Errors from starting or stopping an engine.
#[derive(Debug, Error)]
pub enum EngineError {
    /// The configuration is invalid.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// A source's supervisor could not be started (a source that cannot be
    /// opened yet starts offline instead).
    #[error("source {id}: {message}")]
    Source {
        /// The source id.
        id: String,
        /// Why.
        message: String,
    },
    /// A detector could not be built.
    #[error("detector for source {id}: {message}")]
    Detector {
        /// The source id.
        id: String,
        /// Why.
        message: String,
    },
    /// The shared detector sidecar could not be started (a program or path
    /// in its command is missing, or the process cannot be spawned).
    #[error("detector sidecar: {0}")]
    Sidecar(String),
    /// The core rejected the setup.
    #[error("engine setup: {0}")]
    Setup(String),
    /// A thread could not be spawned.
    #[error("cannot spawn thread: {0}")]
    Thread(#[from] std::io::Error),
    /// The engine thread panicked.
    #[error("the engine thread panicked")]
    Panicked,
    /// The engine thread did not stop in time and was left to finish by
    /// itself; see the module docs.
    #[error(
        "the engine did not stop within {after:?} and was left behind: a part of it hangs (a \
         detector pass, the output or a source)"
    )]
    ShutdownTimedOut {
        /// How long the stop waited for it.
        after: Duration,
    },
}

/// How an engine is run.
#[derive(Clone)]
pub struct EngineOptions {
    /// Master clock, also used to pace the sources. [`WallClock`] for real
    /// time. A faster clock runs the identical code sooner, but discovery
    /// still runs in real time, so results older than the configured maximum
    /// age (in media time) are dropped.
    pub clock: Arc<dyn Clock>,
    /// Falling further behind than this skips ticks instead of bursting.
    pub max_lag: Duration,
    /// Where the engine thread sends one trace record per tick
    /// ([`crate::trace`]); `None` for no trace. The engine's thread owns
    /// this sender, so the channel closes when the engine stops, unless a
    /// clone of these options still holds one.
    pub trace: Option<TraceSender>,
    /// Where the engine thread sends every discovery pass it applied
    /// ([`crate::detection_log`]); `None` for no log. Owned like `trace`.
    pub detections: Option<PassSender>,
    /// How the machine is held awake while output runs (the display too
    /// when the monitors show program): the system's `caffeinate` on macOS
    /// ([`Caffeinate::system`]), a stand-in in tests, or [`Caffeinate::Off`]
    /// when the caller holds it awake itself, as a headless run does for
    /// the whole run (the output view then says
    /// [`KeepAwakeState::HeldByCaller`](crate::KeepAwakeState::HeldByCaller)).
    pub keep_awake: Caffeinate,
}

impl Default for EngineOptions {
    /// Real time, a one-second lag limit, no trace, no detection log and
    /// the system's `caffeinate` while output runs.
    fn default() -> Self {
        Self {
            clock: Arc::new(WallClock::new()),
            max_lag: Duration::from_secs(1),
            trace: None,
            detections: None,
            keep_awake: Caffeinate::system(),
        }
    }
}

impl std::fmt::Debug for EngineOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineOptions")
            .field("max_lag", &self.max_lag)
            .field("trace", &self.trace.is_some())
            .field("detections", &self.detections.is_some())
            .field("keep_awake", &self.keep_awake)
            .finish_non_exhaustive()
    }
}

/// What the engine thread reports when it ends.
#[derive(Debug, Clone)]
pub struct EngineReport {
    /// Ticks run.
    pub ticks: u64,
    /// Threads joined by the engine thread (workers and output helpers).
    pub threads_joined: usize,
    /// The final snapshot.
    pub final_snapshot: Arc<EngineSnapshot>,
}

/// A running engine; see the module docs.
pub struct Engine {
    /// Handle shared with callers.
    handle: EngineHandle,
    /// The engine thread.
    thread: Option<JoinHandle<EngineReport>>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("running", &self.thread.is_some())
            .finish_non_exhaustive()
    }
}

/// Everything the engine thread owns.
struct Runtime {
    /// Program output. Declared first so that, when a panic unwinds the
    /// thread, it is dropped first, as [`Runtime::shutdown`] stops it
    /// first: the recording is finished before any part that can hang is
    /// waited for.
    output: OutputController,
    /// The deterministic core.
    core: EngineCore,
    /// Sources, in config order, each under its supervisor.
    sources: Vec<Box<dyn VideoSource>>,
    /// Presentation buffers, by source: `None` for the phase reference,
    /// which is read as it is ([`crate::presentation`]).
    presenters: Vec<Option<PresentationBuffer>>,
    /// The detector sidecar the workers share, if any. Declared before the
    /// workers so that, when a panic unwinds the thread, it is dropped
    /// first too (see [`Runtime::shutdown`]).
    sidecar: Option<SidecarService>,
    /// Discovery workers, by source.
    workers: Vec<Option<DiscoveryWorker>>,
    /// Discovery results.
    results: Receiver<DiscoveryResult>,
    /// Commands.
    commands: Receiver<Envelope>,
    /// Snapshot mailbox.
    snapshots: Arc<Latest<Arc<EngineSnapshot>>>,
    /// Program audio's origin and the audio inputs; its format is read
    /// when an output starts ([`ProgramAudio::format`]).
    audio: ProgramAudio,
    /// Master clock.
    clock: Arc<dyn Clock>,
    /// Tick interval.
    period: Duration,
    /// Lag before skipping.
    max_lag: Duration,
    /// Tick processing time.
    timer: TickTimer,
    /// Late ticks.
    late: u64,
    /// Skipped ticks.
    skipped: u64,
    /// Where each tick's trace record goes.
    trace: Tracer,
    /// Where each applied pass goes.
    detections: Tracer<PassRecord>,
}

impl Engine {
    /// Starts an engine for `config` in real time.
    pub fn start(config: StudioConfig) -> Result<Self, EngineError> {
        Self::start_with(config, EngineOptions::default())
    }

    /// Starts an engine for `config` with `options`.
    pub fn start_with(config: StudioConfig, options: EngineOptions) -> Result<Self, EngineError> {
        Self::start_built(config, options, Detectors::build)
    }

    /// [`Engine::start_with`], with the studio's detectors made by `build`
    /// once the sources and the audio inputs are open: [`Detectors::build`]
    /// for every engine but a test's, which gives detectors of its own
    /// (ones that hang, to see what stopping the engine does then).
    fn start_built(
        config: StudioConfig,
        options: EngineOptions,
        build: impl FnOnce(&StudioConfig) -> Result<Detectors, EngineError>,
    ) -> Result<Self, EngineError> {
        config.validate()?;
        let mut sources: Vec<Box<dyn VideoSource>> = Vec::new();
        let program_size = (config.output.width, config.output.height);
        for entry in &config.sources {
            let offline = entry.placeholder_info(program_size);
            let clock = options.clock.clone();
            let src =
                open_supervised(&entry.input, offline, clock, Backoff::default()).map_err(|e| {
                    EngineError::Source {
                        id: entry.id.clone(),
                        message: e.to_string(),
                    }
                })?;
            sources.push(Box::new(src));
        }
        let audio = ProgramAudio::open(&config, &options.clock)?;
        let Detectors {
            loaders: detectors,
            sidecar,
        } = build(&config)?;
        let infos: Vec<SourceInfo> = sources.iter().map(|s| s.info().clone()).collect();
        let enabled: Vec<bool> = detectors.iter().map(Option::is_some).collect();
        let mut core = EngineCore::new(&config, infos, &enabled).map_err(EngineError::Setup)?;
        let (results_tx, results) = channel();
        let mut workers = Vec::new();
        for ((entry, detector), i) in config.sources.iter().zip(detectors).zip(0..) {
            workers.push(match detector {
                Some(d) => Some(DiscoveryWorker::spawn(i, &entry.id, d, results_tx.clone())?),
                None => None,
            });
        }
        let presenters = buffers_for(
            config.sources.iter().map(|e| e.source_id()),
            audio.phase_reference(),
        );
        core.note_presentation(stats_by_source(&presenters));
        let snapshots = Arc::new(Latest::new());
        let mut first = core.snapshot(
            OutputView::default(),
            TimingView {
                budget_ms: config.frame_period().as_secs_f64() * 1e3,
                ..TimingView::default()
            },
            true,
        );
        first.sidecar = sidecar.as_ref().map(|s| s.status());
        first.audio_inputs = audio.views(None);
        let initial = Arc::new(first);
        snapshots.publish(initial.clone());
        let (tx, commands) = channel();
        let runtime = Runtime {
            core,
            sources,
            presenters,
            sidecar,
            workers,
            results,
            commands,
            snapshots: snapshots.clone(),
            output: OutputController::new(config.output.clone()).with_keep_awake(
                options.keep_awake,
                AwakeMode::for_display(config.monitors.feeds_display()),
            ),
            audio,
            clock: options.clock,
            period: config.frame_period(),
            max_lag: options.max_lag,
            timer: TickTimer::default(),
            late: 0,
            skipped: 0,
            trace: Tracer::new(options.trace),
            detections: Tracer::new(options.detections),
        };
        let last_words = snapshots.clone();
        let thread =
            std::thread::Builder::new().name("ac-engine".into()).spawn(
                move || match catch_unwind(AssertUnwindSafe(|| runtime.run())) {
                    Ok(report) => report,
                    Err(payload) => {
                        // `runtime` was dropped while unwinding: the encoder
                        // is finished and sources are stopped. Say so, then
                        // let the panic reach `join`.
                        publish_fatal(&last_words, &panic_message(payload.as_ref()));
                        resume_unwind(payload)
                    }
                },
            )?;
        Ok(Self {
            handle: EngineHandle {
                tx,
                snapshots,
                initial,
            },
            thread: Some(thread),
        })
    }

    /// A handle for commands and snapshots.
    pub fn handle(&self) -> EngineHandle {
        self.handle.clone()
    }

    /// The newest snapshot.
    pub fn snapshot(&self) -> Arc<EngineSnapshot> {
        self.handle.snapshot()
    }

    /// Sends `command` and waits for the answer.
    pub fn send(&self, command: EngineCommand) -> Result<CommandReply, CommandError> {
        self.handle.send(command)
    }

    /// Stops the engine and joins its thread, waiting at most
    /// [`SHUTDOWN_TIMEOUT`] for it: an engine that has not stopped by then
    /// is left behind with [`EngineError::ShutdownTimedOut`] (see the
    /// module docs).
    pub fn shutdown(mut self) -> Result<EngineReport, EngineError> {
        self.stop_thread()
    }

    /// [`Engine::shutdown`], waiting at most `limit` for the thread: for
    /// a caller with less time than [`SHUTDOWN_TIMEOUT`], and for tests
    /// of what follows an engine that does not stop.
    pub fn shutdown_within(mut self, limit: Duration) -> Result<EngineReport, EngineError> {
        self.stop_thread_within(limit)
    }

    /// Sends shutdown (also when every handle is gone) and joins, for at
    /// most [`SHUTDOWN_TIMEOUT`].
    fn stop_thread(&mut self) -> Result<EngineReport, EngineError> {
        self.stop_thread_within(SHUTDOWN_TIMEOUT)
    }

    /// [`Engine::stop_thread`], waiting at most `limit` for the thread.
    fn stop_thread_within(&mut self, limit: Duration) -> Result<EngineReport, EngineError> {
        let Some(thread) = self.thread.take() else {
            return Err(EngineError::Setup("the engine was already stopped".into()));
        };
        let _ = self.handle.tx.send(Envelope {
            command: EngineCommand::Shutdown,
            reply: None,
        });
        match join_within(thread, limit) {
            Ok(ended) => ended.map_err(|_| EngineError::Panicked),
            // Still running: dropping its handle detaches it.
            Err(_) => Err(EngineError::ShutdownTimedOut { after: limit }),
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = self.stop_thread();
        }
    }
}

#[cfg(test)]
mod tests;
