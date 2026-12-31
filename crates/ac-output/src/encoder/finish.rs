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
use crate::transport::{SIZE_JOIN_LIMIT, join_within};
use crate::{OutputError, record_path};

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
    /// [`DEFAULT_FINISH_TIMEOUT`] allows for it.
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
        let stats = self.stats();
        match status? {
            None => Err(OutputError::Timeout(timeout)),
            Some(status) if status.success() => Ok(stats),
            Some(status) => Err(OutputError::Failed {
                status: status.to_string(),
                last_error: stats.ended_on(),
            }),
        }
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
    /// Idempotent after [`ProgramEncoder::finish`], which ends here too.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Closing the queues lets idle writers exit; killing ffmpeg breaks
        // the pipes of busy ones and ends the readers.
        self.video_tx = None;
        self.audio_tx = None;
        self.kill_and_reap();
        self.join_threads();
        if let Some(path) = &self.config.record_path {
            record_path::discard_if_empty(path);
        }
    }
}
