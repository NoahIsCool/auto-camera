//! Starting the encoder again after it stopped by itself.
//!
//! # Theory
//!
//! An encoder that dies in the middle of a show (ffmpeg crashed or was
//! killed, the hardware encoder gave up) must not end the show: nobody may
//! be at the controls. From the operator's Start until their Stop the
//! controller therefore remembers what was asked for ([`Wanted`]), and
//! when the encoder stops by itself it starts a new one for the same
//! destinations. That is a new session: its recording takes the next free
//! name beside the earlier one (nothing is overwritten, see
//! [`ac_output::record_path`]) and its stream connects afresh. The view
//! lists every file the show is in, with how each ended
//! ([`super::parts`]).
//!
//! Restarts back off ([`delay`]): the first comes [`FIRST_DELAY`] after
//! the stop, each further one after twice the wait before, up to
//! [`MAX_DELAY`], and they never end while the output is wanted. The
//! waits are engine time: ticks the controller counts (one per poll, plus
//! the ticks the engine skipped), so the machine reads no clock. A restart
//! that fails, in its start or by its encoder stopping again, is one more
//! attempt; the count starts over once a restarted encoder has run for
//! [`RECOVERED_AFTER`]. Until then the view shows the restart
//! ([`OutputRestart`]: the attempt, the reason, the time to the next
//! start), from which the alarms keep the operator told.
//!
//! Not every failure is worth a retry. A start the operator just asked
//! for that fails at once (ffmpeg is missing, no encoder works, the
//! recording cannot be made, ffmpeg exits within [`ESTABLISHED_AFTER`] of
//! its start) would fail the same way again, and the operator is at the
//! controls to read why: that session is `Failed`, as it always was, and
//! nothing loops behind their back. Only an output that had been running
//! for [`ESTABLISHED_AFTER`] is started again, and then every attempt of
//! the recovery is retried, whatever it fails with.
//!
//! A restart must not make things worse than the stop it mends: when the
//! recording can no longer be made (its drive is gone) and the output also
//! streams, the restarted encoder streams without a recording
//! ([`start_again`]) and the view says why the recording stopped. The next
//! restart, should there be one, tries the recording again.
//!
//! The operator stays in charge: their Stop cancels a restart that waits
//! (the output is then `Finished`, since they ended it) and one that is
//! being started (it is `Finished` as soon as that start reports, also
//! when the start fails: a start they cancelled is no failure and is not
//! tried again), and their Start during a wait starts at once and afresh.
//!
//! # Invariants
//!
//! * A restart waits or runs only while the output is wanted: between an
//!   accepted Start and the next Stop or shutdown.
//! * A restart is launched only from the `Failed` state it waited in, so
//!   there is never more than one encoder or one start helper.
//! * The wait before attempt `n` is `min(FIRST_DELAY * 2^(n-1), MAX_DELAY)`.
//! * Nothing here blocks: a restart runs on a start helper thread, like
//!   the operator's own start.

use std::path::PathBuf;
use std::time::Duration;

use ac_output::{AudioFormat, OutputConfig, OutputError, ProgramEncoder};

use super::OutputController;
use crate::snapshot::{OutputRestart, OutputState};

/// The wait before the first restart.
pub const FIRST_DELAY: Duration = Duration::from_secs(1);

/// The longest wait before a restart.
pub const MAX_DELAY: Duration = Duration::from_secs(30);

/// How long the encoder of a start the operator asked for must have run
/// for its stop to be worth a restart; a stop sooner than this is that
/// start's failure.
pub const ESTABLISHED_AFTER: Duration = Duration::from_secs(5);

/// How long a restarted encoder must have run for the recovery to be over:
/// the view drops the restart, and a later stop counts from one again.
pub const RECOVERED_AFTER: Duration = Duration::from_secs(30);

/// The wait before restart number `attempt` (1 for the first); see the
/// module docs.
pub fn delay(attempt: u32) -> Duration {
    // Sixteen doublings are far past the cap already.
    let doublings = attempt.saturating_sub(1).min(16);
    FIRST_DELAY.saturating_mul(1 << doublings).min(MAX_DELAY)
}

/// What the operator's Start asked for, kept until their Stop, so that
/// the encoder can be started again for it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wanted {
    /// The stream's URL, with its key.
    pub(super) rtmp_url: Option<String>,
    /// The recording as asked for (a leading `~` expanded): the name every
    /// session's recording is numbered from.
    pub(super) record_path: Option<PathBuf>,
    /// The program audio's format, if the output carries audio.
    pub(super) audio: Option<AudioFormat>,
}

/// A recovery under way: the restarts since the output last ran well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Recovery {
    /// Restarts so far, the one waiting or running included.
    attempt: u32,
    /// Why the output stopped last.
    error: String,
    /// The tick the next start is due at; `None` once it was launched.
    due: Option<u64>,
}

/// Starts the encoder of a restart: for `config` as it is, or, when its
/// recording cannot be prepared and it also streams, without the
/// recording, so that a drive that is gone does not keep the stream off
/// the air as well. Returns the start's result and, when the recording
/// was left out, why.
pub(super) fn start_again(
    config: OutputConfig,
) -> (Result<ProgramEncoder, OutputError>, Option<String>) {
    match ProgramEncoder::start(config.clone()) {
        Err(OutputError::Recording(why)) if config.rtmp_url.is_some() => {
            let stream_only = OutputConfig {
                record_path: None,
                ..config
            };
            (ProgramEncoder::start(stream_only), Some(why))
        }
        result => (result, None),
    }
}

/// `time` of engine time in ticks, `fps` of them to the second, rounded
/// up.
pub(super) fn ticks(time: Duration, fps: u32) -> u64 {
    let ticks = (time.as_millis() * u128::from(fps)).div_ceil(1000);
    u64::try_from(ticks).unwrap_or(u64::MAX)
}

impl OutputController {
    /// `time` of engine time in this controller's ticks, rounded up.
    pub(super) fn ticks_in(&self, time: Duration) -> u64 {
        ticks(time, self.settings.fps)
    }

    /// Ticks the current encoder has been running for.
    fn ran(&self) -> u64 {
        self.ticks.saturating_sub(self.running_since)
    }

    /// The session ended with `why` without being asked to: its start
    /// failed, or its encoder stopped by itself. It is `Failed`, and a
    /// restart is planned when one is worth it (see the module docs).
    ///
    /// `why` is shown as it is given, so it holds no secret: a start's
    /// errors name a setting and never hold the stream's address, and
    /// what ffmpeg wrote has passed the stream key's filter where it was
    /// put into words ([`super::ended`]). A filter over the whole reason
    /// would blank the engine's own words for a key that is one of them.
    pub(super) fn session_failed(&mut self, why: &str) {
        let why = why.to_owned();
        let established =
            self.state == OutputState::Running && self.ran() >= self.ticks_in(ESTABLISHED_AFTER);
        let retry = self.wanted.is_some() && (self.recovery.is_some() || established);
        self.state = OutputState::Failed(why.clone());
        if !retry {
            self.wanted = None;
            self.recovery = None;
            return;
        }
        let attempt = self.recovery.as_ref().map_or(1, |r| r.attempt + 1);
        let due = self.ticks.saturating_add(self.ticks_in(delay(attempt)));
        self.recovery = Some(Recovery {
            attempt,
            error: why,
            due: Some(due),
        });
    }

    /// Once per poll: launches the restart that is due, and ends a
    /// recovery whose encoder has run for [`RECOVERED_AFTER`].
    pub(super) fn poll_restart(&mut self) {
        let Some(due) = self.recovery.as_ref().map(|r| r.due) else {
            return;
        };
        match (&self.state, due) {
            (OutputState::Failed(_), Some(due)) if self.ticks >= due => self.relaunch(),
            (OutputState::Running, _) if self.ran() >= self.ticks_in(RECOVERED_AFTER) => {
                self.recovery = None;
            }
            _ => {}
        }
    }

    /// Launches the waiting restart for what the operator asked for. A
    /// launch that fails (no helper thread) is one more failed attempt.
    fn relaunch(&mut self) {
        let Some(wanted) = self.wanted.clone() else {
            self.recovery = None;
            return;
        };
        if let Some(recovery) = &mut self.recovery {
            recovery.due = None;
        }
        if let Err(why) = self.launch(&wanted, true) {
            self.session_failed(&why);
        }
    }

    /// The operator ended the output: nothing is wanted any more, and a
    /// restart that waits is cancelled. True when one did wait.
    pub(super) fn cancel_restart(&mut self) -> bool {
        self.wanted = None;
        self.recovery.take().is_some()
    }

    /// True while a restart waits for its time.
    pub(super) fn restart_waits(&self) -> bool {
        self.recovery.as_ref().is_some_and(|r| r.due.is_some())
    }

    /// The recovery as the view shows it.
    pub(super) fn restart_view(&self) -> Option<OutputRestart> {
        let recovery = self.recovery.as_ref()?;
        let fps = self.settings.fps.max(1);
        Some(OutputRestart {
            attempt: recovery.attempt,
            error: recovery.error.clone(),
            retry_in: recovery
                .due
                .map(|due| Duration::from_secs(due.saturating_sub(self.ticks)) / fps),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_doubles_from_one_second_to_thirty() {
        let waits: Vec<u64> = (1..=8).map(|n| delay(n).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
        // Attempt 0 is not asked for, and huge counts do not overflow.
        assert_eq!(delay(0), FIRST_DELAY);
        assert_eq!(delay(u32::MAX), MAX_DELAY);
    }
}
