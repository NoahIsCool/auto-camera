//! Stopping an engine whose detectors hang: the recording comes first.
//!
//! # Theory
//!
//! A detector pass can hang inside its model runtime, and the worker that
//! runs it is then waited for [`STOP_TIMEOUT`] before it is left behind,
//! one worker after the other. Whoever stops the engine waits for the
//! whole stop for a fixed time only, so with enough hung workers ahead of
//! it the output would not be finished in time, and a recording that is
//! not finished may not play. The engine therefore finishes the output
//! before it waits for anything that can hang, on a shutdown and when its
//! thread dies (see the runtime's module docs).
//!
//! The studio here has two sources whose detectors hang in their first
//! pass until the test lets them go, and records with the stand-in ffmpeg
//! of the output controller's tests ([`FakeFfmpeg`]), which notes a run it
//! was left to finish. Each test stops the engine and then looks for that
//! note while the detectors still hang: it must be there well within the
//! wait for the first hung worker. An engine that waited for its workers
//! first would write it only after two such waits.
//!
//! Every check is made after the detectors were let go and the engine has
//! ended, so a test that fails leaves no thread and no process either.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Instant;

use ac_sources::{SourceConfig, WallClock};
use ac_vision::{Detector, ScriptedDetector};

use super::*;
use crate::config::{DetectorSettings, QuerySettings, SourceEntry};
use crate::discovery::{DetectorLoader, STOP_TIMEOUT};
use crate::output::tests::fake::{FakeFfmpeg, whole};
use crate::snapshot::OutputState;

/// How long the recording may take to be final once the engine is told to
/// stop: generous for an encoder that ends in a fraction of a second, and
/// less than the wait for one hung worker, so an engine that waits for its
/// workers first cannot meet it.
const FINAL_WITHIN: Duration = STOP_TIMEOUT.saturating_sub(Duration::from_secs(1));

/// A recording studio whose detectors hang.
struct Hung {
    /// The engine, recording, with every detector in a pass that hangs.
    engine: Engine,
    /// The stand-in ffmpeg it records with.
    fake: FakeFfmpeg,
    /// Dropping these lets the detectors' passes return.
    release: Vec<Sender<()>>,
}

/// A loader of a detector whose every pass says so on `entered` and then
/// hangs until `release` is dropped (a minute at most, so that a test
/// that fails early leaves no thread for good).
fn hanging(entered: Sender<()>) -> (DetectorLoader, Sender<()>) {
    let (release, gate) = channel::<()>();
    let loader: DetectorLoader = Box::new(move || {
        let detector = ScriptedDetector::from_fn("hangs", move |_, _| {
            let _ = entered.send(());
            let _ = gate.recv_timeout(Duration::from_secs(60));
            Ok(Vec::new())
        });
        Ok(Box::new(detector) as Box<dyn Detector>)
    });
    (loader, release)
}

/// Starts a two-source studio on `clock` that looks for one prompt with
/// detectors that hang, starts its output on a stand-in ffmpeg named after
/// `name`, and waits until it records and both detectors hang in a pass.
fn recording_with_hung_detectors(name: &str, clock: Arc<dyn Clock>) -> Hung {
    let fake = FakeFfmpeg::new(name);
    let source = SourceConfig::Synthetic {
        width: 64,
        height: 36,
        fps: 30.0,
        subjects: 1,
    };
    let mut config = StudioConfig::with_source("stage", source.clone());
    config.sources.push(SourceEntry {
        ignore: Vec::new(),
        id: "side".into(),
        name: None,
        input: source,
    });
    // Valid for synthetic sources; the detectors themselves are the
    // test's own.
    config.detector = DetectorSettings::Synthetic { score: 0.9 };
    config.queries.push(QuerySettings {
        id: None,
        name: "Speaker".into(),
        prompt: "person".into(),
        presets: None,
        literal: false,
        priority: None,
    });
    config.output = fake.settings();
    let (entered_tx, entered) = channel();
    let (loaders, release): (Vec<_>, Vec<_>) = (0..config.sources.len())
        .map(|_| hanging(entered_tx.clone()))
        .map(|(loader, release)| (Some(loader), release))
        .unzip();
    let options = EngineOptions {
        clock,
        keep_awake: Caffeinate::Off,
        ..EngineOptions::default()
    };
    let engine = Engine::start_built(config, options, |_| {
        Ok(Detectors {
            loaders,
            sidecar: None,
        })
    })
    .expect("the engine starts");
    let started = engine.send(EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(fake.path("show.mp4")),
    });
    assert_eq!(started, Ok(CommandReply::OutputStarting));
    let recording = engine.handle().wait_until(SOON, |s| {
        s.output.state == OutputState::Running && s.output.frames_pushed >= 3
    });
    assert!(recording.is_some(), "the output records");
    fake.await_run(1);
    // A detector that hangs begins no second pass, so two passes begun are
    // one of each.
    for _ in 0..release.len() {
        entered
            .recv_timeout(SOON)
            .expect("each detector begins a pass");
    }
    Hung {
        engine,
        fake,
        release,
    }
}

/// Waits until the stand-in notes that its run was left to finish, for at
/// most [`FINAL_WITHIN`]; true when it did.
fn recording_is_final(fake: &FakeFfmpeg) -> bool {
    let deadline = Instant::now() + FINAL_WITHIN;
    while fake.finished() != [1] {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// Real time, on which the engine thread's next reading panics once the
/// fuse is lit: a stand-in for any bug inside a tick. It panics once, so
/// nothing that reads the clock while the thread unwinds panics again.
#[derive(Debug)]
struct Fuse {
    /// The instant that reads as zero.
    origin: Instant,
    /// The engine thread's next reading panics.
    lit: AtomicBool,
}

impl Clock for Fuse {
    fn now(&self) -> Duration {
        if std::thread::current().name() == Some("ac-engine")
            && self.lit.swap(false, Ordering::SeqCst)
        {
            panic!("injected failure inside a tick");
        }
        self.origin.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

#[test]
fn a_shutdown_finishes_the_recording_before_it_waits_for_hung_detectors() {
    let Hung {
        engine,
        fake,
        release,
    } = recording_with_hung_detectors("hung-shutdown", Arc::new(WallClock::new()));
    let handle = engine.handle();
    let stopper = std::thread::spawn(move || engine.shutdown());
    let final_while_hung = recording_is_final(&fake);
    let still_stopping = !stopper.is_finished();
    // Whatever was found: let the passes return, so that the engine ends.
    drop(release);
    let report = stopper
        .join()
        .expect("the stop does not panic")
        .expect("the engine stops");

    assert!(
        final_while_hung,
        "the recording was not finished within {FINAL_WITHIN:?} of the stop: hung detectors \
         were waited for first"
    );
    assert!(still_stopping, "the detectors still hung when it was");
    assert_eq!(report.final_snapshot.output.state, OutputState::Finished);
    assert_eq!(fake.finished(), [1], "ffmpeg ended by itself, once");
    let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
    assert_eq!(recorded, whole(1));
    assert!(
        report.threads_joined >= 3,
        "the helper that finished the encoder, and both workers once their passes returned: {}",
        report.threads_joined
    );
    assert!(!handle.snapshot().running);
    assert!(!fake.is_running(), "no ffmpeg is left");
}

#[test]
fn a_shutdown_says_how_the_output_ended_before_it_waits_for_hung_detectors() {
    let Hung {
        engine,
        fake,
        release,
    } = recording_with_hung_detectors("hung-told", Arc::new(WallClock::new()));
    let handle = engine.handle();
    let stopper = std::thread::spawn(move || engine.shutdown());
    // An engine that still runs, with an output that has ended: only the
    // snapshot between the output's stop and the workers' reads so.
    let ended = |s: &EngineSnapshot| s.running && s.output.state == OutputState::Finished;
    let told = handle.wait_until(FINAL_WITHIN, ended);
    let still_stopping = !stopper.is_finished();
    drop(release);
    let report = stopper
        .join()
        .expect("the stop does not panic")
        .expect("the engine stops");

    let told = told.expect("the output's end was published while the detectors hung");
    assert!(still_stopping, "the detectors still hung when it was");
    let files = &told.output.recordings;
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].how(), "complete");
    // Nothing of the output changed after it: the final snapshot says
    // the same of it, of an engine that has stopped.
    let last = &report.final_snapshot;
    assert!(!last.running);
    assert_eq!(last.output.state, told.output.state);
    assert_eq!(last.output.recordings, told.output.recordings);
    assert_eq!(last.output.finish_note, told.output.finish_note);
    assert!(!fake.is_running(), "no ffmpeg is left");
}

#[test]
fn an_engine_that_dies_finishes_the_recording_before_it_waits_for_hung_detectors() {
    let fuse = Arc::new(Fuse {
        origin: Instant::now(),
        lit: AtomicBool::new(false),
    });
    let Hung {
        engine,
        fake,
        release,
    } = recording_with_hung_detectors("hung-panic", fuse.clone());
    let handle = engine.handle();
    fuse.lit.store(true, Ordering::SeqCst);
    let final_while_hung = recording_is_final(&fake);
    // The last snapshot comes when the thread has dropped all it owned,
    // the hung workers among them.
    let still_unwinding = handle.snapshot().running;
    drop(release);
    let last = handle.wait_until(SOON, |s| !s.running);
    let stopped = engine.shutdown();

    assert!(
        final_while_hung,
        "the recording was not finished within {FINAL_WITHIN:?} of the panic: hung detectors \
         were waited for first"
    );
    assert!(still_unwinding, "the detectors still hung when it was");
    let last = last.expect("the engine says that it stopped");
    let fatal = last.fatal.as_deref().unwrap_or_default();
    assert!(fatal.contains("injected failure"), "{fatal:?}");
    assert!(matches!(stopped, Err(EngineError::Panicked)), "{stopped:?}");
    assert_eq!(fake.finished(), [1], "ffmpeg ended by itself, once");
    assert!(!fake.is_running(), "no ffmpeg is left");
}
