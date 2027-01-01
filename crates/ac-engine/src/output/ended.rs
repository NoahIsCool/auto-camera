//! Noticing that the encoder stopped by itself, and saying why.
//!
//! # Theory
//!
//! An ffmpeg that ends in the middle of a show has failed the session,
//! and the reason given for that has to be the right one: it stands in
//! the alarm, in the log and beside every restart, and a failed session
//! keeps the reason it was given. ffmpeg says why it ends in its last
//! error lines, the cause first ([`EncoderStats::ended_on`]). But its
//! exit can be seen before those lines are read: the process is reaped
//! on this thread, and its log is read on a thread of the encoder's. A
//! reason taken at that moment would say that ffmpeg wrote nothing, for
//! good.
//!
//! So a dead ffmpeg is acted on when its log has been read to its end
//! ([`EncoderStats::errors_final`]), which as a rule is at the poll that
//! first finds it dead. For an ffmpeg that ends as soon as it is up, that
//! can be the very poll which took its encoder over: the session then
//! goes from `Starting` to `Failed` and is never shown `Running`.
//!
//! The wait has a limit ([`LAST_WORDS`]): another process can hold
//! ffmpeg's error output open, and a session must not stay `Running` on
//! a dead encoder for that. Past the limit the reason is what was read
//! until then. The limit is counted in polls, which come a tick apart or
//! faster, and not in ticks: the ticks an engine skipped while it was
//! held up are no time the log's reader had.
//!
//! What is said ([`why`]) is ffmpeg's own lines when it exited after
//! writing them. A signal that ended it (the system took back its
//! memory, someone killed it, it crashed) is said first, and the lines
//! after it: they may be why, and they may be no more than what ffmpeg
//! was busy with. An ffmpeg that wrote nothing as it ended is reported
//! by its exit status. An error from earlier in the show is not given
//! as the reason, and neither is a pipe that broke because ffmpeg went;
//! both are rules of the encoder's error record.
//!
//! ffmpeg prints the address it streams to, so what it wrote passes the
//! stream key's filter, where it is read and once more here. The words
//! around it are the engine's own and hold no secret, and the filter
//! must not touch them: it hides a key wherever it occurs, and a key
//! can be an everyday word. With `rtmp://host/live/status` a filter over
//! the whole reason said that ffmpeg "exited with `<redacted>` 234".
//!
//! # Invariants
//!
//! * The key's filter is applied to what ffmpeg wrote and to nothing
//!   else of a reason.
//! * Only a `Running` session is watched, and it fails at most once for
//!   its encoder: the poll that fails it hands the encoder to a finish.
//! * The polls are counted anew for every encoder (`launch`).
//! * Nothing here blocks or reads a clock.

use std::time::Duration;

use ac_output::config::redact;
use ac_output::{EncoderStats, ProgramEncoder};

use super::OutputController;
use crate::snapshot::OutputState;

/// Longest wait for the log of an ffmpeg that has exited to be read to
/// its end, in polls at the engine's tick rate, before the session is
/// failed with what was read.
pub(super) const LAST_WORDS: Duration = Duration::from_secs(2);

/// What is said of an ffmpeg that a signal ended.
const KILLED: &str = "ffmpeg was killed or crashed";

impl OutputController {
    /// Marks the file of the session as interrupted when its encoder's
    /// ffmpeg is gone already. Whoever ends the session now, a Stop or
    /// a shutdown, did not end that file: it stops where ffmpeg went.
    pub(super) fn mark_if_gone(&mut self) {
        let gone = |encoder: &ProgramEncoder| !encoder.stats().ffmpeg_alive;
        if self.encoder.as_ref().is_some_and(gone) {
            self.parts.interrupted(self.session);
        }
    }

    /// Notices that the running encoder's ffmpeg has exited by itself:
    /// the session failed, and its encoder is finished (reaped) in the
    /// background. It is acted on once ffmpeg's log has been read to its
    /// end, or [`LAST_WORDS`] of polls after it was first found dead, so
    /// that the reason ([`why`]) is what ffmpeg wrote as it ended.
    pub(super) fn watch_encoder(&mut self) {
        if self.state != OutputState::Running {
            return;
        }
        let Some(stats) = self.encoder.as_ref().map(ProgramEncoder::stats) else {
            return;
        };
        if stats.ffmpeg_alive {
            return;
        }
        self.dead_polls += 1;
        if !stats.errors_final && self.dead_polls <= self.ticks_in(LAST_WORDS) {
            return;
        }
        let why = why(&stats, self.rtmp_url.as_deref());
        self.session_failed(&why);
        // What the view shows until the finish reports the final ones.
        self.last_stats = Some(stats);
        // Its file is written no more; the finish reads how it ends.
        self.parts.interrupted(self.session);
        self.finish_in_background();
    }
}

/// Why an ffmpeg that exited by itself ended, from the snapshot `stats`
/// of it: what it wrote as it ended, the cause first, when it exited
/// with a status; that it was killed or crashed when a signal ended it,
/// with what it wrote as it ended after that; and its exit status alone
/// when it wrote nothing. What it wrote is shown with the secrets of
/// `url`, where the session streams to, hidden; the words around it are
/// left as they are (see the module docs).
fn why(stats: &EncoderStats, url: Option<&str>) -> String {
    let lines = stats.ended_on().map(|lines| redact(&lines, url));
    match (stats.exit_code, lines) {
        (Some(_), Some(lines)) => lines,
        (Some(code), None) => format!("ffmpeg exited with status {code} without saying why"),
        (None, Some(lines)) => format!("{KILLED}; its last errors: {lines}"),
        (None, None) => KILLED.to_owned(),
    }
}

#[cfg(test)]
mod tests;
