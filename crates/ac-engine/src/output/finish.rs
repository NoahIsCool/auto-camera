//! Finishing encoders: on a helper thread, also when the engine stops.
//!
//! # Theory
//!
//! [`ProgramEncoder::finish`](ac_output::ProgramEncoder::finish) waits for
//! ffmpeg to flush, up to a timeout, then kills and reaps it and joins its
//! threads. That can take seconds, so a session that stops while the engine
//! runs (the operator stopped it, or ffmpeg died) is finished on an
//! `ac-output-finish` helper thread, whose [`Event::Finished`] the next poll
//! reads; stats read just before finishing stand in when the finish
//! brings none. What the result means for a session the operator stopped
//! is read in `ending`.
//!
//! [`OutputController::shutdown`] ends everything. It cancels a restart
//! that waits, has a running encoder finished the same way, and waits for
//! the helpers: the one finishing an encoder, and the one still starting
//! one, whose encoder is then finished too. A healthy ffmpeg ends in well
//! under a second, and the recording is final when it has. A start that
//! fails while the shutdown waits for it leaves the session `Failed` with
//! the reason, for the final snapshot, unless the operator had stopped
//! that session already (then it is `Finished`, as their Stop always is).
//!
//! The wait is bounded all the same ([`SHUTDOWN_LIMIT`]), because a helper
//! can be stuck for longer than anyone should wait: an ffmpeg blocked in a
//! write to a drive that stopped answering cannot even be killed before
//! the write returns, and a start whose ffmpeg hangs at every question it
//! is asked waits out each question's limit in turn (ten seconds each,
//! `ac_output`), which together are more than this wait. Quitting the app
//! must not hang on that, in front of an operator whose window will not
//! close. A helper that has not ended by the limit is left behind: its
//! thread is detached, the session is `Failed` with the reason, and the
//! thread ends by itself when what it waits for returns, or with the
//! process.
//!
//! The limit is the encoder's own finish timeout, after which the encoder
//! kills ffmpeg, plus [`SHUTDOWN_MARGIN`] for a start that was under way,
//! for the kill and the joins, and for the look at the recording's end
//! that every finish ends with. So the limit never cuts short a finish
//! that works: it only ends the wait for one that cannot end.
//!
//! # Invariants
//!
//! * `shutdown` waits at most [`SHUTDOWN_LIMIT`] for helpers, on whatever
//!   thread calls it, and so does dropping the controller, which is the
//!   same call. Beside that it only starts the helper that finishes the
//!   encoder and ends `caffeinate`.
//! * After `shutdown`, no helper thread of the controller runs unless it
//!   was stuck for the whole of the limit, and none is waited for twice: a
//!   second `shutdown` finds no helper to wait for.
//! * No encoder is lost to a helper left behind. An encoder it hands over
//!   while the controller still exists is finished or, when nothing polls
//!   any more, dropped with the controller's channel; one it hands over
//!   later is dropped where it is. Dropping an encoder kills and reaps
//!   its ffmpeg.
//! * The keep-awake hold is released last, after the encoder has finished
//!   or was given up.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ac_output::DEFAULT_FINISH_TIMEOUT;

use super::parts::EndedBy;
use super::{Event, OutputController};
use crate::snapshot::OutputState;

/// What [`OutputController::shutdown`] allows beyond the encoder's own
/// finish timeout: for a start that was under way (the encoder probe and
/// the spawn), for killing and reaping an ffmpeg that did not finish in
/// time and joining its threads, and for reading how its recording ends
/// (each of the last two waits a second at most for a drive that hangs).
pub const SHUTDOWN_MARGIN: Duration = Duration::from_secs(4);

/// The longest [`OutputController::shutdown`] waits for its helpers; see
/// the module docs.
pub const SHUTDOWN_LIMIT: Duration = DEFAULT_FINISH_TIMEOUT.saturating_add(SHUTDOWN_MARGIN);

/// How often a helper that is waited for is asked whether it has ended.
const JOIN_POLL: Duration = Duration::from_millis(2);

/// Waits until `deadline` for each of `helpers` to end. Returns how many
/// ended and were joined, and how many were still at work and were left
/// behind (detached).
fn join_until(helpers: Vec<JoinHandle<()>>, deadline: Instant) -> (usize, usize) {
    let (mut joined, mut left) = (0, 0);
    for helper in helpers {
        while !helper.is_finished() && Instant::now() < deadline {
            std::thread::sleep(JOIN_POLL);
        }
        if helper.is_finished() {
            let _ = helper.join();
            joined += 1;
        } else {
            left += 1;
        }
    }
    (joined, left)
}

impl OutputController {
    /// Moves the encoder to a helper thread that finishes it.
    pub(super) fn finish_in_background(&mut self) {
        let Some(encoder) = self.encoder.take() else {
            return;
        };
        let tx = self.sender.clone();
        let session = self.session;
        let spawned = std::thread::Builder::new()
            .name("ac-output-finish".into())
            .spawn(move || {
                let before = Box::new(encoder.stats());
                let result = encoder.finish();
                let _ = tx.send(Event::Finished {
                    session,
                    result,
                    before,
                });
            });
        match spawned {
            Ok(h) => self.helpers.push(h),
            // Could not spawn: the encoder was moved into the failed closure
            // and dropped with it, which kills and reaps ffmpeg. Nobody
            // read how its recording ended.
            Err(e) => {
                let by = match self.state {
                    OutputState::Stopping => EndedBy::Stop,
                    _ => EndedBy::Itself,
                };
                self.parts.close(session, None, by);
                self.state = OutputState::Failed(format!("cannot finish output: {e}"));
            }
        }
    }

    /// Ends the output for good: cancels a restart that waits, has a
    /// running encoder finished, waits at most [`SHUTDOWN_LIMIT`] for the
    /// helpers and then releases the keep-awake hold. Returns the number
    /// of helper threads joined; one that was stuck is left behind and not
    /// counted (see the module docs).
    pub fn shutdown(&mut self) -> usize {
        self.shutdown_within(SHUTDOWN_LIMIT)
    }

    /// [`OutputController::shutdown`], waiting at most `limit`.
    pub(super) fn shutdown_within(&mut self, limit: Duration) -> usize {
        // Nothing is wanted any more: no restart may start during this.
        self.cancel_restart();
        let deadline = Instant::now() + limit;
        let (mut joined, mut left) = (0, 0);
        // Twice: first the helpers at work now, then the helper finishing
        // the encoder that a start among them has handed over.
        for _ in 0..2 {
            match self.state {
                OutputState::Running => {
                    self.mark_if_gone();
                    self.state = OutputState::Stopping;
                }
                // Its encoder is finished as soon as the start reports,
                // like one of a start the operator stops. A start that
                // fails here is still the session's failure, though: the
                // final snapshot should say what went wrong, and only the
                // operator's own Stop makes it nobody's business.
                OutputState::Starting => {
                    self.stop_after_start = true;
                    self.state = OutputState::Stopping;
                }
                _ => {}
            }
            self.finish_in_background();
            let (ended, stuck) = join_until(std::mem::take(&mut self.helpers), deadline);
            joined += ended;
            left += stuck;
            self.take_events();
        }
        // No finish reports any more: a file whose end nobody read is
        // said to be unchecked, not left as if it were being written.
        let stopping = (self.state == OutputState::Stopping).then_some(self.session);
        self.parts.give_up(stopping);
        if left > 0 && self.state == OutputState::Stopping {
            self.state = OutputState::Failed(format!(
                "the output had not finished {} s after it was told to; \
                 the end of the recording may be missing",
                limit.as_secs_f32()
            ));
        }
        self.awake.release();
        joined
    }
}

impl Drop for OutputController {
    /// Shuts the output down, within the same limit.
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests;
