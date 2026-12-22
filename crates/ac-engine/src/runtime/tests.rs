//! Tests of stopping an engine: the join of the engine thread and its time
//! limit, and the order its parts are stopped in.
//!
//! An engine thread that hangs is played by [`JamClock`], a real-time
//! clock on which the engine thread's sleep can be made to block: the
//! thread then never reads its commands, as when a part it owns hangs in a
//! call. The test releases it afterwards, so no thread is left running.
//!
//! The order is what [`hung_detectors`] is about: the recording is
//! finished before any detector that hangs in a pass is waited for, when
//! the engine is shut down and when its thread dies. That no thread or
//! child process is left after a shutdown is covered by the integration
//! test `tests/shutdown.rs`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use ac_sources::SourceConfig;

use super::*;

#[cfg(unix)]
mod hung_detectors;

/// Generous real-time bound for something expected at once.
const SOON: Duration = Duration::from_secs(20);

/// Real time, on which the engine thread can be held: while jammed, its
/// next [`Clock::sleep`] does not return. Other threads (the sources pace
/// on the same clock) are never held.
#[derive(Debug)]
struct JamClock {
    /// The instant that reads as zero.
    origin: Instant,
    /// The engine thread's sleeps block while this is set.
    jammed: AtomicBool,
    /// Set by the engine thread once it is blocked.
    held: AtomicBool,
}

impl JamClock {
    /// A clock that runs freely.
    fn new() -> Arc<Self> {
        Arc::new(Self {
            origin: Instant::now(),
            jammed: AtomicBool::new(false),
            held: AtomicBool::new(false),
        })
    }

    /// Blocks the engine thread at its next sleep and waits until it is
    /// blocked there.
    fn jam(&self) {
        self.jammed.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + SOON;
        while !self.held.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "the engine thread never slept");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Lets the engine thread go on.
    fn release(&self) {
        self.jammed.store(false, Ordering::SeqCst);
    }
}

impl Clock for JamClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        let engine = std::thread::current().name() == Some("ac-engine");
        if engine && self.jammed.load(Ordering::SeqCst) {
            self.held.store(true, Ordering::SeqCst);
            while self.jammed.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            return;
        }
        std::thread::sleep(duration);
    }
}

/// A small synthetic studio without a detector, started on `clock` and
/// ticking.
fn start(clock: Arc<JamClock>) -> Engine {
    let source = SourceConfig::Synthetic {
        width: 64,
        height: 36,
        fps: 30.0,
        subjects: 0,
    };
    let mut config = StudioConfig::with_source("stage", source);
    config.output.width = 64;
    config.output.height = 36;
    let options = EngineOptions {
        clock,
        keep_awake: Caffeinate::Off,
        ..EngineOptions::default()
    };
    let engine = Engine::start_with(config, options).expect("the engine starts");
    let ticking = engine.handle().wait_until(SOON, |s| s.tick >= 2);
    assert!(ticking.is_some(), "the engine ticks");
    engine
}

#[test]
fn shutdown_joins_an_engine_that_stops_and_reports_it() {
    let engine = start(JamClock::new());
    let handle = engine.handle();
    let started = Instant::now();
    let report = engine.shutdown().expect("the engine stops");
    assert!(
        started.elapsed() < SHUTDOWN_TIMEOUT,
        "well within the limit"
    );
    assert!(report.ticks >= 2);
    assert!(!report.final_snapshot.running);
    assert!(!handle.snapshot().running, "readers see it stopped");
}

#[test]
fn stopping_twice_is_an_error_not_a_wait() {
    let mut engine = start(JamClock::new());
    assert!(engine.stop_thread().is_ok());
    let again = engine.stop_thread().unwrap_err();
    assert!(matches!(&again, EngineError::Setup(m) if m.contains("already stopped")));
}

#[test]
fn an_engine_thread_that_hangs_is_left_behind_at_the_limit() {
    let clock = JamClock::new();
    let mut engine = start(clock.clone());
    let handle = engine.handle();
    clock.jam();

    let limit = Duration::from_millis(100);
    let started = Instant::now();
    let error = engine.stop_thread_within(limit).unwrap_err();
    let waited = started.elapsed();
    assert!(waited >= limit, "the thread got its time: {waited:?}");
    assert!(
        waited < SOON,
        "and the stop did not wait for it: {waited:?}"
    );
    assert!(matches!(error, EngineError::ShutdownTimedOut { after } if after == limit));
    let text = error.to_string();
    assert!(text.contains("did not stop within 100ms"), "{text}");
    assert!(handle.snapshot().running, "only its own thread stops it");
    // Given up, not forgotten: a second stop (or the drop) does not wait
    // again.
    let again = Instant::now();
    assert!(matches!(engine.stop_thread(), Err(EngineError::Setup(_))));
    drop(engine);
    assert!(again.elapsed() < SOON);

    // Detached, not killed: once it runs again it reads the shutdown
    // command, stops its parts and says so.
    clock.release();
    let stopped = handle.wait_until(SOON, |s| !s.running);
    assert!(stopped.is_some(), "the engine thread stopped by itself");
}

#[test]
fn dropping_an_engine_stops_it() {
    let engine = start(JamClock::new());
    let handle = engine.handle();
    drop(engine);
    assert!(!handle.snapshot().running);
}
