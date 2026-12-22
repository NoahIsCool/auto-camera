//! The recording's size, read on a thread that nothing waits for.
//!
//! # Theory
//!
//! ffmpeg reports no bitrate for a tee (see [`crate::progress`]), so the
//! recording's average bitrate is worked out here: the size of the file
//! over the media time of the newest progress report. Reading that size is
//! a `stat` of the recording, and a `stat` blocks for as long as the drive
//! takes to answer: an external disk that went to sleep, a network share
//! that stalled. Nothing can end such a call early.
//!
//! The progress reader must never make that call. It is the thread that
//! empties ffmpeg's stdout. While it waits, no progress report is
//! published, so the media time at which the stream's health is judged
//! stands still (see [`crate::stream`]): a stream that is connecting is
//! never found connected, and one that stalled is never found to take
//! packets again. And the pipe fills, in some seconds when ffmpeg writes
//! a line of mux statistics for every packet: ffmpeg then blocks on its
//! next write to it and the encode stops, stream and all. A drive that is
//! only slow would take the stream down, which is what the recording's
//! own queue in ffmpeg exists to prevent ([`crate::args`]).
//!
//! So the size is read by a thread of its own, the *size reader*
//! ([`size_reader`]). The progress reader publishes its report and then
//! wakes it ([`Wake::wake`]), which cannot block: a wake is a token in a
//! mailbox that holds one. A wake that finds the mailbox full is dropped,
//! because the token already there asks for the same thing, the size as it
//! is now. For each token the size reader reads the size, holding no lock,
//! then takes the media time of the newest report (by then at least as new
//! as the report the token was sent for) and publishes the bitrate of the
//! two in [`Shared::recording_kbps`]. However long one read takes, the
//! next starts from the newest state, and nothing queues up behind it.
//!
//! [`Shared::progress`] gives that figure out as the report's bitrate when
//! ffmpeg reported none. While a read hangs the figure is the last one
//! measured, or none when the first read has not come back. It is an
//! average since the start, so an old one is still roughly right; a drive
//! that does not answer costs the status this one figure's freshness and
//! nothing else.
//!
//! # Ending
//!
//! The size reader ends when the progress reader does. Returning drops the
//! [`Wake`], and the size reader leaves its loop once it has served the
//! token that may still wait, so its last figure is of a read begun after
//! the last report that asked for one was published. Whoever tears the
//! encoder down joins it with [`join_within`] for at most
//! [`SIZE_JOIN_LIMIT`]. A thread that is still inside a read by then is
//! left behind (detached). It holds no pipe and no process, only the path
//! and the shared state, and it ends by itself when the drive answers, or
//! with the process.
//!
//! # Invariants
//!
//! * [`Wake::wake`] never blocks, whatever the size reader is doing.
//! * The size reader holds no lock while it reads the size.
//! * At most one read is under way and at most one more is owed, however
//!   many reports arrive meanwhile.
//! * Once the progress reader has ended and the size reader was joined,
//!   the figure is of a read begun after the last report that asked for
//!   one was published.
//! * [`join_within`] returns at most [`JOIN_POLL`] after its limit.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Shared, lock};
use crate::progress::average_kbps;

/// How long tearing an encoder down waits for the size reader to end. On a
/// drive that answers it ends within a `stat` of the progress reader, so
/// the limit is only ever reached by a read that hangs; it is then what
/// the hang adds to a finish, once.
pub const SIZE_JOIN_LIMIT: Duration = Duration::from_secs(1);

/// How long [`join_within`] sleeps between two looks at the thread.
pub const JOIN_POLL: Duration = Duration::from_millis(1);

/// The progress reader's end of the size reader's mailbox. Dropping it
/// ends the size reader.
#[derive(Debug)]
pub struct Wake(SyncSender<()>);

impl Wake {
    /// Asks for the recording's size to be read. Never blocks: see the
    /// module docs.
    pub fn wake(&self) {
        // Full: the token that waits stands for this wake as well.
        // Disconnected: the size reader is gone, and there is no one to
        // wake. Neither is the caller's concern.
        let _ = self.0.try_send(());
    }
}

/// A mailbox of one wake: its sending end for the progress reader and its
/// receiving end for [`size_reader`].
pub fn size_mailbox() -> (Wake, Receiver<()>) {
    let (tx, rx) = sync_channel(1);
    (Wake(tx), rx)
}

/// The size in bytes of the file at `path`: one `stat`, which takes as
/// long as the drive does to answer.
pub fn file_size(path: &Path) -> io::Result<u64> {
    std::fs::metadata(path).map(|meta| meta.len())
}

/// Runs the size reader until the [`Wake`] of `wakes` is dropped: for each
/// wake it reads the size of the recording at `path` with `size`
/// ([`file_size`], or a test's own) and publishes the recording's average
/// bitrate at the newest report's media time in
/// [`Shared::recording_kbps`]. A size that cannot be read, and a report
/// without a media time, leave no figure. See the module docs.
pub fn size_reader(
    wakes: Receiver<()>,
    shared: Arc<Shared>,
    path: PathBuf,
    mut size: impl FnMut(&Path) -> io::Result<u64>,
) {
    while wakes.recv().is_ok() {
        // As long as the drive takes; no lock is held meanwhile.
        let bytes = size(&path);
        let time = lock(&shared.progress).out_time;
        let kbps = match (bytes, time) {
            (Ok(bytes), Some(time)) => average_kbps(bytes, time),
            _ => None,
        };
        *lock(&shared.recording_kbps) = kbps;
    }
}

/// Waits at most `limit` for `thread` to end. Returns its result once it
/// has ended (`Err` inside is its panic, as from `JoinHandle::join`), or
/// gives the handle back while it still runs: dropping it detaches the
/// thread. `std` has no timed join, so the wait looks at the thread every
/// [`JOIN_POLL`]. A thread that has ended is joined even with a zero
/// limit.
pub fn join_within(
    thread: JoinHandle<()>,
    limit: Duration,
) -> Result<std::thread::Result<()>, JoinHandle<()>> {
    let deadline = Instant::now() + limit;
    while !thread.is_finished() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(thread);
        }
        std::thread::sleep(left.min(JOIN_POLL));
    }
    Ok(thread.join())
}

#[cfg(test)]
mod tests;
