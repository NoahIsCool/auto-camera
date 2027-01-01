//! What a restarted studio still says of the output that ended before
//! the restart.
//!
//! # Theory
//!
//! The engine keeps how its last output session ended for as long as it
//! runs: the state, the note of the finish, the show's recording files,
//! the final statistics and the loudness all stay in its view "until the
//! next start" ([`OutputView`]). The Output card reads them there, and so
//! do the header and the farewell of a window that is closed
//! ([`super::farewell`]).
//!
//! An Apply in Sources or Settings restarts the engine
//! ([`super::shell`]), and the engine that starts has had no session: its
//! view of the output is as blank as a new window's. To the operator
//! nothing began anew. They stopped the show and changed a prompt for the
//! next one, and the card that had just told them where the recording is,
//! and that one of its files needs a look, told them nothing any more. A
//! restart is not a start.
//!
//! So the window that restarts its studio takes from the last snapshot
//! of the engine it stops what that says of an output that has ended
//! ([`Recalled::of`]), and lays it over the snapshots of the engine it
//! starts for as long as that engine's output has had no session
//! ([`Recalled::over`]). Everything in the window that reads the output
//! is given the snapshot so laid over ([`super::app`]), so the card, the
//! header, the witness of what the frames showed and the farewell at the
//! window's end all speak of one output, as they would have without the
//! restart.
//!
//! What is laid over is the session's own: its state, where it went, why
//! its recording stopped, the note of its finish, the show's files, the
//! last statistics of the encoder and of the sound's pacing, the
//! loudness, and the frames it was given. What stays the running
//! engine's is what is the operator's or the studio's now: the mute, the
//! sound offset, whether there is program sound, and whether the machine
//! is held awake. A restart under way and the sound's format are a live
//! session's, which an output that ended is not: they are none.
//!
//! The operator's Start ends it. The new engine's output then has a
//! session of its own, and from the first snapshot that shows one the
//! engine speaks for itself again, as its own rule has it: what it says
//! of an end is kept until the next start.
//!
//! # Invariants
//!
//! * Pure: what is recalled and what is shown depend on the snapshots
//!   given alone.
//! * Only an output that has ended is recalled: one that finished, or
//!   failed with no restart pending. One still in a session in an engine
//!   that was given up is not, since its card would offer a Stop that
//!   stops nothing.
//! * A snapshot whose output is in a session or has had one is passed on
//!   as it is, and from then on every snapshot is.
//! * A snapshot with nothing laid over it is the very one that came in.
//! * What is laid over a snapshot changes nothing of it but its output.

use std::sync::Arc;

use ac_engine::{EngineSnapshot, OutputState, OutputView};

/// How the output ended in the engine that a restart of the studio
/// replaced, if it had ended; see the module docs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recalled(Option<OutputView>);

impl Recalled {
    /// What the studio that comes next recalls of `last`, the output as
    /// the last snapshot of the engine that was stopped shows it: its
    /// end, and nothing of an output that never ran or had not ended.
    pub fn of(last: &OutputView) -> Self {
        let ended = matches!(last.state, OutputState::Finished | OutputState::Failed(_))
            && last.restart.is_none();
        Self(ended.then(|| last.clone()))
    }

    /// `snap` as the window shows it: with the recalled end laid over
    /// its output while that output has had no session, and as it is
    /// otherwise. The first snapshot of an output in a session forgets
    /// what was recalled.
    pub fn over(&mut self, snap: Arc<EngineSnapshot>) -> Arc<EngineSnapshot> {
        let Some(ended) = &self.0 else {
            return snap;
        };
        if snap.output.state != OutputState::Idle {
            self.0 = None;
            return snap;
        }
        Arc::new(EngineSnapshot {
            output: laid_over(ended, &snap.output),
            ..(*snap).clone()
        })
    }

    /// Whether an end is recalled.
    #[cfg(test)]
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

/// The view of an output that `ended` in another engine, in a studio
/// whose own output, `now`, has had no session: the session's own from
/// `ended`, the operator's and the studio's from `now` (module docs).
/// Every field is named, so that a new one has to be given its side.
fn laid_over(ended: &OutputView, now: &OutputView) -> OutputView {
    OutputView {
        state: ended.state.clone(),
        rtmp_url: ended.rtmp_url.clone(),
        record_path: ended.record_path.clone(),
        recording_failed: ended.recording_failed.clone(),
        finish_note: ended.finish_note.clone(),
        recordings: ended.recordings.clone(),
        restart: None,
        stats: ended.stats.clone(),
        audio: ended.audio,
        audio_format: None,
        loudness: ended.loudness,
        frames_pushed: ended.frames_pushed,
        muted: now.muted,
        audio_delay_ms: now.audio_delay_ms,
        has_sound: now.has_sound,
        keep_awake: now.keep_awake.clone(),
    }
}

#[cfg(test)]
mod tests;
