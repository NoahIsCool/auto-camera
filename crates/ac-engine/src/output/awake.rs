//! Keeping the machine awake while an output session is live.
//!
//! # Theory
//!
//! A session is live from [`OutputController::start`] until it is
//! `Finished` or `Failed`: while it is `Starting` (the encoder probe runs),
//! `Running`, and `Stopping` (ffmpeg flushes the recording), so the machine
//! sleeps neither before the first frame nor before the file is final. A
//! failed session whose encoder is about to be started again (`restart`)
//! stays live through the wait: the show is still on.
//! [`SessionAwake`] holds one [`KeepAwake`] (macOS `caffeinate`, see
//! [`ac_output::keep_awake`]) for that span: the start takes it, the first
//! poll that finds the session over releases it, and so do shutdown and
//! drop, after the encoder has finished. Taking and releasing a hold is a
//! spawn, or a kill and a reap, about a millisecond each, so both run on the
//! engine thread, unlike the encoder's start and finish. The spawn waits
//! while another thread starts a program of its own (`ac_proc`: one start
//! at a time), which is as short as a rule; that wait is what keeps
//! `caffeinate` from inheriting a pipe of the other program's. It lasts a
//! twentieth of a second at most ([`ac_output::keep_awake::TURN`]), a tick
//! or two: a start that is still under way then (an overloaded machine,
//! or a start that the system does not finish: a first launch that it
//! checks for seconds, a program on a drive that stopped answering) is
//! not waited for, and the hold counts as one that could not be started
//! (see below). A session's start takes the hold before it launches the
//! helper that asks ffmpeg its first question, so the engine thread never
//! waits for that start, the one that always fell into the same instant.
//!
//! The hold is best effort and never touches the output. On a platform
//! without `caffeinate` the session runs on and the view says why
//! ([`KeepAwakeState::NotHeld`]). With the hold turned off
//! ([`Caffeinate::Off`]) the caller holds the machine awake itself, and the
//! view says so ([`KeepAwakeState::HeldByCaller`]) while a session is live.
//!
//! What is kept awake is fixed when the engine starts: the display too when
//! program feeds one
//! ([`MonitorSettings::feeds_display`](crate::MonitorSettings::feeds_display)).
//!
//! # A hold that is lost
//!
//! `caffeinate` can end in the middle of a show (something kills it, or it
//! fails), and a Mac nothing holds awake may sleep as soon as its idle
//! delay has run out, which an hour into a show without a key press it
//! long has: the stream stops with nobody near. So while the session is
//! live, every poll looks after the hold. A `caffeinate` that has ended is
//! reaped and a new one is started in the same poll, a tick after the
//! loss; the view shows the new one. Only when the new one does not last
//! either (it ends within [`HELD_AFTER`], or cannot be started) does the
//! next attempt wait: a second, then twice as long each time up to thirty
//! ([`restart::delay`], the waits of the encoder's own restarts), for as
//! long as the session is live. Between attempts the view says why the
//! session is not held. A `caffeinate` that could not be started when the
//! session began is tried again the same way. A hold that has lasted
//! [`HELD_AFTER`] ends the count, so its loss is again made good at once.
//!
//! One failure is never followed by an attempt at the next poll: a start
//! that waited for another program's to no end. The other start is as
//! likely still under way a tick later, and the engine thread would only
//! stand still for it again, so the next attempt comes a second later at
//! the earliest.
//!
//! The waits are engine time, the ticks the controller counts, so nothing
//! here reads a clock.
//!
//! # Invariants
//!
//! * At most one `caffeinate` of a controller runs, and none unless its
//!   session is live: a hold that ended is reaped before another is taken,
//!   and the release ends both the hold and the attempts to take it.
//! * While a session is live on a machine that has `caffeinate`, either a
//!   hold runs or an attempt to take it is due within [`restart::MAX_DELAY`].
//! * An attempt is one spawn on the engine thread, which waits a
//!   twentieth of a second at most for another program's start, and an
//!   attempt that did wait that long is followed by the next a second
//!   later or more. So the wait for its turn costs the tick nothing as
//!   a rule, and at worst a tick or two at a time, a second apart and
//!   then ever further, for as long as some other start is not
//!   finished. The spawn itself, and the kill and reap that end a hold,
//!   take about a millisecond each and have no limit of their own: a
//!   system that is slow over one holds the engine thread up as long.

use std::time::Duration;

use ac_output::{AwakeMode, Caffeinate, KeepAwake, NotHeld};

use super::{OutputController, restart};
use crate::snapshot::{KeepAwakeState, OutputState};

/// How long a hold must last to count as taken: the loss of one that did is
/// made good at once, the loss of a younger one after a wait (see the
/// module docs).
const HELD_AFTER: Duration = Duration::from_secs(5);

/// The keep-awake hold of the current session; see the module docs.
#[derive(Debug)]
pub(super) struct SessionAwake {
    /// How the machine is held awake.
    caffeinate: Caffeinate,
    /// What is kept awake.
    mode: AwakeMode,
    /// Ticks per second of engine time, for the waits.
    fps: u32,
    /// The hold of the live session, while `caffeinate` runs.
    hold: Option<KeepAwake>,
    /// The tick the running hold was taken at.
    since: u64,
    /// Holds lost young and starts that failed, one after the other, since
    /// a hold last lasted [`HELD_AFTER`] or the session began.
    failures: u32,
    /// The tick at which the hold is taken again, while none runs and the
    /// session is live.
    due: Option<u64>,
    /// What the view says.
    state: KeepAwakeState,
}

impl SessionAwake {
    /// Holds sessions awake with `caffeinate` in `mode`; `fps` ticks of
    /// engine time are a second.
    pub(super) fn new(caffeinate: Caffeinate, mode: AwakeMode, fps: u32) -> Self {
        Self {
            caffeinate,
            mode,
            fps,
            hold: None,
            since: 0,
            failures: 0,
            due: None,
            state: KeepAwakeState::Idle,
        }
    }

    /// Takes the hold for a new session at tick `now`, ending one still
    /// held.
    pub(super) fn hold(&mut self, now: u64) {
        self.release();
        self.take(now);
    }

    /// Once per poll, at tick `now`: releases the hold once the session is
    /// over (`live` is false); while it is live, reaps a `caffeinate` that
    /// ended by itself and takes the hold again when that is due (see the
    /// module docs).
    pub(super) fn check(&mut self, live: bool, now: u64) {
        if !live {
            self.release();
            return;
        }
        if let Some(hold) = &mut self.hold {
            let ended = match hold.try_wait() {
                Ok(None) => {
                    if now.saturating_sub(self.since) >= restart::ticks(HELD_AFTER, self.fps) {
                        self.failures = 0;
                    }
                    return;
                }
                Ok(Some(status)) => format!("caffeinate exited with {status}"),
                Err(e) => format!("cannot watch caffeinate: {e}"),
            };
            // Dropping the hold reaps it; one that could not be watched is
            // no longer this process's child to wait for, so it is let go
            // without a signal (see `KeepAwake::stop`).
            self.hold = None;
            self.lost(ended, now, false);
        }
        if self.due.is_some_and(|due| now >= due) {
            self.take(now);
        }
    }

    /// Starts `caffeinate` at tick `now`. One that cannot be started is
    /// tried again later, unless there is none to start on this platform
    /// or the hold is the caller's.
    fn take(&mut self, now: u64) {
        self.due = None;
        match self.caffeinate.hold(self.mode) {
            Ok(hold) => {
                self.state = KeepAwakeState::Held(hold.pid());
                self.hold = Some(hold);
                self.since = now;
            }
            Err(NotHeld::Off) => self.state = KeepAwakeState::HeldByCaller,
            Err(why @ NotHeld::Unsupported) => {
                self.state = KeepAwakeState::NotHeld(why.to_string())
            }
            Err(why @ NotHeld::Spawn { .. }) => {
                let waited = why.waited_for_a_turn();
                self.lost(why.to_string(), now, waited);
            }
        }
    }

    /// The session is not held at tick `now`, because of `why`: plans the
    /// next attempt, at once after a first failure and after the restarts'
    /// waits from the second on. A failure that `waited` for another
    /// program's start to no end is never followed at once (see the module
    /// docs).
    fn lost(&mut self, why: String, now: u64, waited: bool) {
        self.failures = self.failures.saturating_add(1);
        let wait = match self.failures {
            1 if !waited => Duration::ZERO,
            n => restart::delay((n - 1).max(1)),
        };
        self.due = Some(now.saturating_add(restart::ticks(wait, self.fps)));
        self.state = KeepAwakeState::NotHeld(why);
    }

    /// Ends the hold, if any, and the attempts to take it: `caffeinate` is
    /// killed and reaped.
    pub(super) fn release(&mut self) {
        if let Some(hold) = self.hold.take() {
            hold.stop();
        }
        self.failures = 0;
        self.due = None;
        self.state = KeepAwakeState::Idle;
    }

    /// What the view says.
    pub(super) fn state(&self) -> KeepAwakeState {
        self.state.clone()
    }
}

impl OutputController {
    /// Holds the machine awake in `mode` with `caffeinate` while each
    /// session is live; see the `awake` module. A controller built without
    /// this leaves that to its caller ([`Caffeinate::Off`]).
    pub fn with_keep_awake(mut self, caffeinate: Caffeinate, mode: AwakeMode) -> Self {
        self.awake = SessionAwake::new(caffeinate, mode, self.settings.fps);
        self
    }

    /// True from a start until the session is finished or failed for
    /// good: also while a failed session waits to be started again.
    pub(super) fn live(&self) -> bool {
        matches!(
            self.state,
            OutputState::Starting | OutputState::Running | OutputState::Stopping
        ) || self.restart_waits()
    }
}

#[cfg(test)]
mod tests;
