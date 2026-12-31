//! Finishing and teardown: every way a [`ProgramEncoder`] ends reaps ffmpeg
//! and joins its threads.
//!
//! [`ProgramEncoder::finish_with_timeout`] closes both inputs (the writers
//! drain their queues and settle their debts first), polls for ffmpeg's
//! exit every `EXIT_POLL` until the deadline and kills it after that.
//! Dropping an encoder does not wait: it closes the queues and kills ffmpeg
//! at once. Either way the stop flag is raised before anything is killed,
//! so the broken pipes of the teardown are not recorded as errors; the
//! child is reaped and every thread joined before the call returns, and a
//! thread that panicked is reported in `last_error`. Last of all, a
//! recording that is still the empty file which took its name is removed
//! (ffmpeg never wrote to it; see [`crate::record_path`]).
//!
//! No finish leaves the recording in doubt. Once ffmpeg is gone nothing
//! writes to the file any more, and its end says whether ffmpeg finished
//! it ([`crate::recording_end`]). The final statistics carry that
//! ([`EncoderStats::recording_end`]) whichever way ffmpeg went: those of
//! a clean exit, and those that come with the error of an ffmpeg that
//! exited badly ([`OutputError::Failed`]) or had to be killed
//! ([`TimedOut`]). No way of ending says it by itself. An ffmpeg that was
//! killed while it closed its stream has finished the recording long
//! before; so has one that was sent a signal of its own and exits with a
//! failure's status. And an ffmpeg 6.1 or 7.1 whose last writes to the
//! recording failed (the fragment it was at, the index) exits well and
//! logs nothing: its MP4 muxer answers the trailer with the size of the
//! index, and ffmpeg looks at the error of the writes only where a muxer
//! answers zero (read in their sources and measured with 6.1; ffmpeg 9.1
//! says so, by a line of the tee beside a stream and by its exit alone:
//! `tests/recording.rs`).
//!
//! What ffmpeg said of the recording stands over what the file ends
//! with. A recording ffmpeg had given up during the encode
//! ([`ProgramEncoder::recording_failure`]) ends where its failure left
//! it, and an index at its end would not make it the whole show: its end
//! is that failure, and the file is not asked. And a recording that
//! ffmpeg, in an encode which only records, said it could not write
//! ([`crate::recording::fatal`]) is not complete even if ffmpeg closed
//! the file with an index as it ended: the encode ended at that failure.
//!
//! The look at the file is a call to the recording's drive, like giving
//! an empty file's name back, and that drive may be why ffmpeg had to be
//! killed. Both are therefore done once, together and for a second at
//! most ([`crate::recording_end::settle_within`]), and the drop that
//! ends the finish does not touch the drive again.
//!
//! The writers and the two readers end with ffmpeg and its pipes, so they
//! are joined without a limit. The size reader is different: it may be
//! inside a read of the recording's size that the drive does not answer,
//! and nothing can end that call. It is joined last, once the progress
//! reader that wakes it has ended, and for at most [`SIZE_JOIN_LIMIT`].
//! On a drive that answers it has made its last measurement well within
//! that, so the final stats carry the recording's final bitrate. On one
//! that does not, the thread is left behind (it holds no pipe and no
//! process, and ends when the drive answers or with the process) and the
//! stats carry the last figure it measured.

use std::process::ExitStatus;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::{DEFAULT_FINISH_TIMEOUT, EXIT_POLL, EncoderStats, ProgramEncoder};
use crate::recording_end::{END_CHECK_LIMIT, RecordingEnd, settle_within};
use crate::transport::{SIZE_JOIN_LIMIT, join_within};
use crate::{OutputError, record_path};

/// What is known of an encode whose ffmpeg did not exit within the finish
/// timeout and was killed ([`OutputError::Timeout`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TimedOut {
    /// How long the finish waited for ffmpeg to exit by itself.
    pub after: Duration,
    /// The encode's final statistics: ffmpeg is gone, its log was read to
    /// its end, and how the recording ended is among them
    /// ([`EncoderStats::recording_end`]).
    pub stats: EncoderStats,
}

impl TimedOut {
    /// What became of ffmpeg, as a clause that says nothing of the
    /// recording: the first words of the error, and what a caller says
    /// when it tells of the recording in words of its own.
    pub fn in_words(&self) -> String {
        format!(
            "ffmpeg did not finish within {} s and was killed",
            self.after.as_secs_f32()
        )
    }
}

impl EncoderStats {
    /// What the recording's end means for the operator, as the tail of a
    /// sentence on how ffmpeg went ("; the recording is complete");
    /// nothing when there is no recording to speak of.
    pub(crate) fn recording_words(&self) -> String {
        let end = self.recording_end.as_ref();
        end.map_or_else(String::new, |end| format!("; {}", end.in_words()))
    }
}

impl ProgramEncoder {
    /// Finishes with [`DEFAULT_FINISH_TIMEOUT`].
    pub fn finish(self) -> Result<EncoderStats, OutputError> {
        self.finish_with_timeout(DEFAULT_FINISH_TIMEOUT)
    }

    /// Closes the inputs, waits up to `timeout` for ffmpeg to flush both
    /// outputs and exit, then kills it. Returns the final stats on a clean
    /// exit, [`OutputError::Failed`] on a non-zero exit, with what ffmpeg
    /// wrote as it ended ([`EncoderStats::ended_on`]), and
    /// [`OutputError::Timeout`] if ffmpeg had to be killed.
    ///
    /// A timeout does not by itself mean the recording is damaged: the MP4
    /// is finalised before the RTMP slave is closed. Closing an RTMP slave
    /// that is in the middle of an attempt to reach an ingest which does
    /// not answer waits for that attempt, which ffmpeg bounds (its connect
    /// timeout, and the I/O timeout of [`crate::args`]);
    /// [`DEFAULT_FINISH_TIMEOUT`] allows for one such attempt. Nor does a
    /// bad exit mean it, and a clean exit does not by itself mean the
    /// recording is whole (see the module docs). How the recording ended
    /// is read from its file every time and is in the statistics
    /// returned, or in those that come with either error
    /// ([`EncoderStats::recording_end`]).
    pub fn finish_with_timeout(mut self, timeout: Duration) -> Result<EncoderStats, OutputError> {
        self.video_tx = None;
        self.audio_tx = None;
        let status = self.wait_until(Instant::now() + timeout);
        // Teardown from here on: broken pipes are expected, not errors.
        self.shared.stop.store(true, Ordering::SeqCst);
        if !matches!(status, Ok(Some(_))) {
            self.kill_and_reap();
        }
        self.join_threads();
        let status = status?;
        let stats = EncoderStats {
            recording_end: self.settle_recording(),
            ..self.stats()
        };
        match status {
            Some(status) if status.success() => Ok(stats),
            Some(status) => Err(OutputError::Failed {
                status: status.to_string(),
                last_error: stats.ended_on(),
                stats: Box::new(stats),
            }),
            None => {
                let after = timeout;
                Err(OutputError::Timeout(Box::new(TimedOut { after, stats })))
            }
        }
    }

    /// How the recording ended, with an empty file's name given back:
    /// asked of the file, for at most [`END_CHECK_LIMIT`], unless ffmpeg
    /// had given the recording up, and never complete when ffmpeg said
    /// that it could not write it (see the module docs). `None` for an
    /// encode that does not record. Called once ffmpeg is reaped and its
    /// log read to the end, so nothing writes to the file any more and no
    /// failure of the recording is still on its way.
    pub(super) fn settle_recording(&mut self) -> Option<RecordingEnd> {
        let path = self.config.record_path.clone()?;
        self.settled = true;
        let given_up = self.recording_failure();
        let end = settle_within(&path, given_up, END_CHECK_LIMIT);
        let unwritten = end == RecordingEnd::Complete && self.shared.has_cause();
        Some(if unwritten { RecordingEnd::Cut } else { end })
    }

    /// Polls for ffmpeg's exit until `deadline`; `None` if still running.
    fn wait_until(&self, deadline: Instant) -> std::io::Result<Option<ExitStatus>> {
        loop {
            if let Some(status) = self.lock_child().try_wait()? {
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(EXIT_POLL);
        }
    }

    /// Kills ffmpeg if it is still running and reaps it.
    fn kill_and_reap(&self) {
        let mut child = self.lock_child();
        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
        }
        let _ = child.wait();
    }

    /// Joins every thread, recording a panic as an error. The size reader
    /// comes last and has [`SIZE_JOIN_LIMIT`] to end; one that is still
    /// inside a read of the recording's size is left behind (see the
    /// module docs).
    fn join_threads(&mut self) {
        let mut panicked = false;
        for t in self.threads.drain(..) {
            panicked |= t.join().is_err();
        }
        if let Some(t) = self.size_thread.take() {
            // `Err` gives the handle back: dropping it detaches the thread.
            panicked |= matches!(join_within(t, SIZE_JOIN_LIMIT), Ok(Err(_)));
        }
        if panicked {
            self.shared.record_error("an ac-output thread panicked");
        }
    }
}

impl Drop for ProgramEncoder {
    /// Kills ffmpeg (if still running), reaps it, joins the threads and
    /// gives back the name of a recording that was never written to.
    /// Idempotent after [`ProgramEncoder::finish`], which ends here too
    /// and has settled the recording by then.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Closing the queues lets idle writers exit; killing ffmpeg breaks
        // the pipes of busy ones and ends the readers.
        self.video_tx = None;
        self.audio_tx = None;
        self.kill_and_reap();
        self.join_threads();
        if !self.settled
            && let Some(path) = &self.config.record_path
        {
            record_path::discard_if_empty(path);
        }
    }
}
