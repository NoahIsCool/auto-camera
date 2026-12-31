//! The per-tick trace from a running engine: one record per tick, in order,
//! with the clock's late and skipped ticks, and a writer that cannot keep
//! up never holding up the master clock.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

use ac_engine::{Engine, EngineOptions, EngineReport, TraceRecord};
use ac_sources::Clock;

use common::{SPEED, WAIT, fast_time, studio};

/// Room for every record of these short runs.
const ROOM: usize = 100_000;

/// Runs `engine` until its snapshot says `ticks` ticks ran, then shuts it
/// down.
fn run_ticks(engine: Engine, ticks: u64) -> EngineReport {
    engine
        .handle()
        .wait_until(WAIT, |s| s.tick >= ticks)
        .expect("the engine ticks");
    engine.shutdown().expect("the engine stops")
}

/// Every record of a closed channel.
fn drain(rx: &Receiver<TraceRecord>) -> Vec<TraceRecord> {
    rx.iter().collect()
}

#[test]
fn the_runtime_sends_one_record_per_tick_in_order() {
    let (tx, rx) = sync_channel(ROOM);
    let engine = Engine::start_with(
        studio(2),
        EngineOptions {
            trace: Some(tx),
            ..fast_time()
        },
    )
    .unwrap();
    engine
        .handle()
        .wait_until(WAIT, |s| s.subjects.len() == 2)
        .expect("two subjects");
    let report = engine.shutdown().unwrap();
    // The engine's sender went with its thread, so the channel has closed.
    let records = drain(&rx);
    assert_eq!(records.len() as u64, report.ticks);
    let ticks: Vec<u64> = records.iter().map(|r| r.tick).collect();
    assert_eq!(ticks, (1..=report.ticks).collect::<Vec<u64>>());
    assert!(records.windows(2).all(|w| w[0].pts < w[1].pts));
    let timing = report.final_snapshot.timing;
    let late = records.iter().filter(|r| r.late).count() as u64;
    let skipped: u64 = records.iter().map(|r| r.skipped).sum();
    assert_eq!((late, skipped), (timing.late_ticks, timing.skipped_ticks));
    let last = records.last().unwrap();
    assert_eq!(last.pts, report.final_snapshot.media_time);
    assert_eq!(last.sources[0].subjects.len(), 2);
    assert!(
        last.shots
            .iter()
            .any(|s| s.target.is_some() && s.subject.is_some())
    );
}

/// Real time sped up by [`SPEED`], which jumps five seconds ahead once
/// told to, as a suspended laptop would.
#[derive(Debug)]
struct JumpClock {
    /// The instant that reads as zero.
    origin: Instant,
    /// The jump has happened.
    jumped: AtomicBool,
}

impl Clock for JumpClock {
    fn now(&self) -> Duration {
        let jump = if self.jumped.load(Ordering::SeqCst) {
            Duration::from_secs(5)
        } else {
            Duration::ZERO
        };
        self.origin.elapsed() * SPEED + jump
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration / SPEED);
    }
}

/// The clock's jump in ticks: five seconds at thirty ticks a second.
const JUMP: u64 = 150;

/// The fewest ticks skipped by the tick that sees the jump. The schedule
/// skips the whole periods the clock is past its next tick, and that tick
/// can have been due a period and a half after the last reading before
/// the jump: a period after the tick before it, and the half period that
/// a phase shift adds.
const JUMP_AT_LEAST: u64 = JUMP - 2;

#[test]
fn skipped_ticks_are_marked_on_the_tick_after_them() {
    let clock = Arc::new(JumpClock {
        origin: Instant::now(),
        jumped: AtomicBool::new(false),
    });
    let (tx, rx) = sync_channel(ROOM);
    // The engine's first tick is due no earlier than this reading.
    let started = clock.now();
    let engine = Engine::start_with(
        studio(1),
        EngineOptions {
            clock: clock.clone(),
            trace: Some(tx),
            ..EngineOptions::default()
        },
    )
    .unwrap();
    let h = engine.handle();
    h.wait_until(WAIT, |s| s.tick >= 10).unwrap();
    // Which tick sees the jump is a matter of threads, but it is one of
    // a few that this thread can name. A tick shown before the jump read
    // the clock before it. Of the ticks not yet shown at a look after the
    // jump, the first may have read the clock before it and the second
    // has not. So the engine is watched from here until that second tick
    // is shown, and the clock is read whenever more ticks are: each of
    // them read the clock before that reading.
    let shown = h.snapshot().tick;
    clock.jumped.store(true, Ordering::SeqCst);
    let mut seen = Vec::new();
    let mut last = None;
    let deadline = Instant::now() + WAIT;
    loop {
        let tick = h.snapshot().tick;
        seen.resize((tick - shown) as usize, clock.now());
        if tick >= *last.get_or_insert(tick + 2) {
            break;
        }
        assert!(Instant::now() < deadline, "the engine ticks");
        std::thread::sleep(Duration::from_millis(1));
    }
    let report = run_ticks(engine, shown + seen.len() as u64 + 10);
    let records = drain(&rx);
    assert_eq!(records.len() as u64, report.ticks);
    let ticks: Vec<u64> = records.iter().map(|r| r.tick).collect();
    assert_eq!(
        ticks,
        (1..=report.ticks).collect::<Vec<u64>>(),
        "skipped ticks have no record"
    );
    // Media time went on over every skipped tick, the jump's and any that
    // a busy machine skipped of its own: a tick is a period after the tick
    // before it, and a period more for each tick skipped between the two.
    let period = Duration::from_secs_f64(1.0 / 30.0);
    for pair in records.windows(2) {
        let gap = u32::try_from(pair[1].skipped + 1).unwrap();
        let passed = pair[1].pts - pair[0].pts;
        assert_eq!(passed, period * gap, "tick {}", pair[1].tick);
    }
    // One of the ticks watched took the jump whole.
    let watched = &records[shown as usize..shown as usize + seen.len()];
    let skips: Vec<u64> = watched.iter().map(|r| r.skipped).collect();
    assert!(skips.iter().any(|&s| s >= JUMP_AT_LEAST), "{skips:?}");
    // And it skipped no more than the clock had gone. No tick is due
    // before the clock has gone the tick's media time since the engine
    // started, so none of them is ahead of the clock as this thread read
    // it once the tick was shown. That holds the count to the jump on a
    // machine that keeps time, within a tick or two, and follows the
    // machine on one that does not: an engine that is behind when the
    // clock jumps skips that as well, and beside sixteen busy loops on
    // this fast clock it was a second behind (181 ticks skipped, where
    // this test once allowed 160 on any machine).
    for (record, &seen) in watched.iter().zip(&seen) {
        let gone = seen - started;
        assert!(
            record.pts <= gone,
            "tick {} is at {:?} and the clock had gone {gone:?}: {skips:?}",
            record.tick,
            record.pts
        );
    }
    let skipped: u64 = records.iter().map(|r| r.skipped).sum();
    assert_eq!(skipped, report.final_snapshot.timing.skipped_ticks);
}

#[test]
fn a_writer_that_falls_behind_never_holds_up_the_engine() {
    // Room for one record, and nobody reading.
    let (tx, rx) = sync_channel(1);
    let engine = Engine::start_with(
        studio(1),
        EngineOptions {
            trace: Some(tx),
            ..fast_time()
        },
    )
    .unwrap();
    let report = run_ticks(engine, 40);
    assert!(report.ticks >= 40);
    let ticks: Vec<u64> = drain(&rx).iter().map(|r| r.tick).collect();
    assert_eq!(ticks, [1], "the rest were dropped, not queued");

    // A writer that is gone ends the trace, not the engine.
    let (tx, rx) = sync_channel(ROOM);
    drop(rx);
    let engine = Engine::start_with(
        studio(1),
        EngineOptions {
            trace: Some(tx),
            ..fast_time()
        },
    )
    .unwrap();
    assert!(run_ticks(engine, 20).ticks >= 20);
}
