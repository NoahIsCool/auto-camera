//! Joining a thread for a bounded time.
//!
//! `JoinHandle::join` waits for as long as the thread runs. A thread stuck
//! in a call that never returns (a detector pass inside a model runtime, a
//! probe of a device that does not answer) would therefore hang whoever
//! stops it, and quitting the app would never end. Nothing can make such a
//! thread return, and a thread cannot be killed; what can be bounded is how
//! long the one stopping it waits.
//!
//! [`join_within`] waits for a limit and then gives the handle back. The
//! caller drops it, which *detaches* the thread: it keeps what it owns and
//! runs on until its call returns (it then finds its mailbox closed and
//! ends by itself) or the process exits. This is how a discovery worker
//! that is still loading its model has always been left behind (see
//! [`crate::discovery`]); the limit extends the same to a thread that was
//! expected to end and did not.
//!
//! `std` has no timed join, so the wait polls `JoinHandle::is_finished`.
//! That costs a stop at most [`JOIN_POLL`] over the thread's own end, once
//! per thread at shutdown; a channel the thread closes at its end would
//! avoid it, at the price of one more channel per thread only for this.
//!
//! # Invariants
//!
//! * The wait is over at most [`JOIN_POLL`] after the limit, however long
//!   the thread runs.
//! * A thread that has ended is always joined, even with a zero limit, so
//!   its result (or its panic) is never lost to a race with the limit.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long [`join_within`] sleeps between two looks at the thread.
const JOIN_POLL: Duration = Duration::from_millis(1);

/// Waits at most `limit` for `thread` to end. Returns its result once it
/// has ended (`Err` inside is its panic, as from `JoinHandle::join`), or
/// gives the handle back when it is still running: dropping it detaches
/// the thread (see the module docs).
pub(crate) fn join_within<T>(
    thread: JoinHandle<T>,
    limit: Duration,
) -> Result<std::thread::Result<T>, JoinHandle<T>> {
    // No deadline for a limit beyond what an `Instant` can hold: wait.
    let deadline = Instant::now().checked_add(limit);
    while !thread.is_finished() {
        let left = match deadline {
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
            None => JOIN_POLL,
        };
        if left.is_zero() {
            return Err(thread);
        }
        std::thread::sleep(left.min(JOIN_POLL));
    }
    Ok(thread.join())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// Generous bound for a thread that is expected to end at once.
    const SOON: Duration = Duration::from_secs(10);

    #[test]
    fn a_thread_that_ends_is_joined_with_its_result() {
        let thread = std::thread::spawn(|| 7);
        assert_eq!(join_within(thread, SOON).unwrap().unwrap(), 7);
    }

    #[test]
    fn a_thread_that_panicked_is_joined_with_its_panic() {
        let thread = std::thread::spawn(|| panic!("boom"));
        let panic = join_within(thread, SOON).unwrap().unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"boom"));
    }

    #[test]
    fn a_thread_that_already_ended_is_joined_even_with_no_time_to_wait() {
        let thread = std::thread::spawn(|| 3);
        let deadline = Instant::now() + SOON;
        while !thread.is_finished() {
            assert!(Instant::now() < deadline, "the thread never ended");
            std::thread::sleep(JOIN_POLL);
        }
        assert_eq!(join_within(thread, Duration::ZERO).unwrap().unwrap(), 3);
    }

    #[test]
    fn a_thread_that_hangs_is_given_back_at_the_limit_and_can_be_joined_later() {
        let (release, gate) = channel::<()>();
        let thread = std::thread::spawn(move || gate.recv_timeout(Duration::from_secs(60)).is_ok());
        let started = Instant::now();
        let limit = Duration::from_millis(50);
        let thread = join_within(thread, limit).expect_err("still running");
        let waited = started.elapsed();
        assert!(waited >= limit, "it waited the whole limit: {waited:?}");
        assert!(waited < SOON, "and not for the thread: {waited:?}");
        // No time to wait at all gives it back at once.
        let thread = join_within(thread, Duration::ZERO).expect_err("still running");
        // Given back, it is the same thread: released, it ends and joins.
        release.send(()).unwrap();
        assert!(join_within(thread, SOON).unwrap().unwrap());
    }

    #[test]
    fn a_limit_too_long_to_count_waits_for_the_thread() {
        let thread = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(20)));
        assert!(join_within(thread, Duration::MAX).unwrap().is_ok());
    }
}
