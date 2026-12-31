//! How late this machine's sleeps end, measured while a show runs.
//!
//! # Theory
//!
//! A file source hands out a picture when a sleep until the picture's
//! time ends, and its sound in the same way. On a machine whose sleeps
//! end late (a busy one, a CI runner, any command under
//! `scripts/coarse_timer.py`) both come late by up to as much, and the app
//! counts neither: a tick that starts late is the engine's own, a source
//! that hands out late is to the engine a source whose pictures are those
//! times. What a viewer gets is then off in two ways. A picture handed
//! out late is shown late, with the sound of its tick in its place, so
//! its sound is early by as much. And a session takes the sound a source
//! has handed out when it begins for the sound of its first frame, so
//! sound that was late then stays that late for the session.
//!
//! The end-to-end claims are about a machine that keeps time. So the test
//! measures how well this one did: a thread of the test's own process
//! sleeps [`PROBE`] over and over while a show runs and keeps the worst
//! overshoot. The app is a child of this process, on the same machine and
//! with the same timer slack, so that is how late a sleep of a source's
//! may have ended, and every window of the sync check is widened to match
//! (`Load::slop`). On a quiet machine the worst sleep of a show ends 0.4
//! to 3 ms late, so the windows are EBU R37's and a few milliseconds.
//!
//! # Invariants
//!
//! * One probe thread a test process, started with the first show. It
//!   sleeps and counts, holds nothing, and ends with the process.
//! * [`worst_ms`] is the worst overshoot since the latest [`begin`], which
//!   a show's start calls: one show at a time, so it is that show's.

use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The sleep the probe repeats: the longest a file source sleeps at a
/// time while it waits for a picture's time (`ac_sources`' sleep slice).
const PROBE: Duration = Duration::from_millis(10);

/// The worst overshoot of a probe sleep since [`begin`], in microseconds.
static WORST_US: AtomicU64 = AtomicU64::new(0);

/// Starts the probe with the first call, and forgets what it measured
/// before this one.
pub fn begin() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        std::thread::Builder::new()
            .name("timer-probe".into())
            .spawn(|| {
                loop {
                    let before = Instant::now();
                    std::thread::sleep(PROBE);
                    let late = before.elapsed().saturating_sub(PROBE);
                    let late = u64::try_from(late.as_micros()).unwrap_or(u64::MAX);
                    WORST_US.fetch_max(late, Ordering::Relaxed);
                }
            })
            .expect("the timer probe starts");
    });
    WORST_US.store(0, Ordering::Relaxed);
}

/// The worst overshoot of a sleep since the latest [`begin`], in
/// milliseconds.
pub fn worst_ms() -> f64 {
    WORST_US.load(Ordering::Relaxed) as f64 / 1000.0
}
