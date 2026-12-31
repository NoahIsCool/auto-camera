//! The threads that move data between the engine and the ffmpeg child.
//!
//! Each pipe has exactly one owner thread: the video writer owns ffmpeg's
//! stdin, the audio writer owns the audio socket, and two readers own stdout
//! (progress and mux statistics) and stderr (the log, errors and the stream
//! monitor); the readers are in the `readers` child module, and the
//! stderr lines' way into the app's log in `forward`. The engine talks to the
//! writers only through bounded channels; the threads publish counters and
//! snapshots into [`Shared`], whose locks are held for a copy and never
//! across I/O.
//!
//! A fifth thread owns no pipe. The size reader is the only thread that
//! touches the recording's drive while an encode runs: it reads the size
//! of the recording, from which the recording's bitrate is worked out, and
//! no other thread waits for it, so a drive that does not answer holds up
//! neither the progress reports nor the stream (`recording_size` child
//! module).
//!
//! # Errors
//!
//! [`Shared`] keeps the newest error line, and with it the lines that came
//! in one go, so that an ffmpeg which ends is reported with what it ended
//! on and not with its last line alone ([`ErrorLog`]; the `errors` child
//! module has the rules). ffmpeg's exit can be seen before its last lines
//! are read, so the record also knows when the error output was read to
//! its end ([`Shared::error_output_ended`]), and a report of the exit
//! waits for that. Why the tee gave the recording up, if it did
//! while the stream goes on, is kept apart from them
//! ([`Shared::recording_failure`]): it is final for the encode, and no
//! later error or reconnection may hide it. One error is not a line of
//! ffmpeg's: when a recording that is the only destination cannot be
//! written, the stderr reader records why in the operator's words
//! ([`Shared::record_cause`]), and again for every error line after it, so
//! that it alone is what ffmpeg's exit is reported with.
//!
//! # Drops keep the clock
//!
//! ffmpeg timestamps raw input by count: frame `n` is at `n / fps`, sample
//! `n` at `n / rate`. Losing an input would therefore shift everything after
//! it earlier and break A/V sync for the rest of the program. So a drop
//! records a *debt*: before writing its next frame the video writer repeats
//! the previous one once per dropped frame, and after each block the audio
//! writer writes one zero sample per dropped sample. Debt still owed when the
//! input closes is settled before end of file. Output stutters (or goes
//! briefly silent) instead of drifting. Debts are capped at [`MAX_DEBT_SECONDS`] so a stalled ffmpeg
//! cannot cause an unbounded burst when it recovers; beyond the cap, sync is
//! lost and the drop counters say so.
//!
//! # Audio over loopback TCP, not a FIFO
//!
//! ffmpeg opens its second input only after it has read the first video
//! frame. Opening a FIFO for writing blocks until the reader opens it, and if
//! ffmpeg dies first the writer stays stuck in `open(2)` forever: killing
//! ffmpeg does not release it, and a non-blocking open needs `libc` (this
//! workspace forbids `unsafe`). A listener on `127.0.0.1` with an ephemeral
//! port instead accepts with a deadline that is abandoned when ffmpeg exits,
//! needs no filesystem node to clean up, works on every OS, and writes fail
//! with an error rather than hanging once ffmpeg is gone. The listener only
//! accepts one connection, from the local host.

use std::io::{self, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::progress::Progress;
use crate::stream::StreamMonitor;

mod errors;
mod forward;
mod readers;
mod recording_size;

use errors::{ErrorLog, Kind};
pub use readers::{Watch, progress_reader, stderr_reader};
pub use recording_size::{
    SIZE_JOIN_LIMIT, Wake, file_size, join_within, size_mailbox, size_reader,
};

/// Frames the engine may queue ahead of the video writer.
pub const VIDEO_QUEUE_FRAMES: usize = 4;

/// Audio buffers the engine may queue ahead of the audio writer.
pub const AUDIO_QUEUE_BLOCKS: usize = 256;

/// Largest drop debt, in seconds of media, that is repaid.
pub const MAX_DEBT_SECONDS: u64 = 10;

/// How long ffmpeg has to connect to the audio input.
pub const AUDIO_ACCEPT_TIMEOUT: Duration = Duration::from_secs(30);

/// Frame buffers kept for reuse, so steady state allocates nothing.
const POOL_FRAMES: usize = VIDEO_QUEUE_FRAMES + 2;

/// Zero samples written per silence chunk.
const SILENCE_CHUNK: usize = 4096;

/// Locks `m`, ignoring poisoning (the data are plain snapshots).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// State shared between the encoder handle and its threads.
#[derive(Default)]
pub struct Shared {
    /// Valid frames pushed.
    pub frames_in: AtomicU64,
    /// Frames not queued.
    pub frames_dropped: AtomicU64,
    /// Repeated frames written to repay drops.
    pub frames_repeated: AtomicU64,
    /// Frames written to ffmpeg, repeats included.
    pub frames_written: AtomicU64,
    /// Frames currently in the video channel.
    pub video_queued: AtomicUsize,
    /// Dropped frames not yet repaid.
    pub video_debt: AtomicU64,
    /// Set when the video writer has exited.
    pub video_closed: AtomicBool,
    /// Valid samples pushed (all channels).
    pub audio_samples_in: AtomicU64,
    /// Samples not queued.
    pub audio_samples_dropped: AtomicU64,
    /// Samples written to ffmpeg, silence included.
    pub audio_samples_written: AtomicU64,
    /// Zero samples written to repay drops.
    pub audio_silence_samples: AtomicU64,
    /// Dropped samples not yet repaid.
    pub audio_debt: AtomicU64,
    /// Set once ffmpeg has connected to the audio input.
    pub audio_connected: AtomicBool,
    /// Set when the audio writer has exited.
    pub audio_closed: AtomicBool,
    /// Set when the encoder is being torn down; threads stop repaying debt.
    pub stop: AtomicBool,
    /// Set when ffmpeg's stdout reached end of file (it has exited).
    pub stdout_closed: AtomicBool,
    /// The error lines from ffmpeg or a writer, redacted: the newest, and
    /// what ffmpeg ended on.
    pub error_log: Mutex<ErrorLog>,
    /// Newest complete progress report, as ffmpeg gave it: without a
    /// bitrate for a tee. Read it with [`Shared::progress`].
    pub progress: Mutex<Progress>,
    /// The recording's average bitrate as the size reader last measured it
    /// (see the `recording_size` module): `None` before the first
    /// measurement, when the file could not be read, and without a
    /// recording.
    pub recording_kbps: Mutex<Option<f64>>,
    /// Bitrate ffmpeg muxed over the newest window, from mux statistics.
    pub muxed_kbps: Mutex<Option<f64>>,
    /// Copy of the stderr reader's stream monitor; `None` without a stream.
    pub stream: Mutex<Option<StreamMonitor>>,
    /// Why the tee gave the recording up while the encode goes on, in the
    /// operator's words (see [`crate::recording`]); `None` while it is
    /// written, and for an encode without both destinations.
    pub recording_failed: Mutex<Option<String>>,
    /// Spare frame buffers.
    pub pool: Mutex<Vec<Vec<u8>>>,
}

impl Shared {
    /// Records `msg` as the newest error, truncated to a sane length.
    pub fn record_error(&self, msg: &str) {
        self.record(msg, Kind::Other);
    }

    /// Records `msg`, an error of the stream, as the newest error; the
    /// stream's next reconnection clears it ([`Shared::clear_stream_error`]).
    pub fn record_stream_error(&self, msg: &str) {
        self.record(msg, Kind::Stream);
    }

    /// Records `msg`, why the encode cannot go on in the operator's words,
    /// as the newest error. It stands alone in what ffmpeg ended on.
    pub fn record_cause(&self, msg: &str) {
        self.record(msg, Kind::Cause);
    }

    /// True when ffmpeg has said that the encode cannot go on
    /// ([`Shared::record_cause`]): its only destination, the recording,
    /// could not be written.
    pub fn has_cause(&self) -> bool {
        lock(&self.error_log).has_cause()
    }

    /// Records a pipe failure unless an error is already known.
    ///
    /// A broken pipe is a symptom of ffmpeg exiting; ffmpeg's own stderr
    /// line says why, and stderr lines always win, so the symptom never
    /// hides the cause regardless of which thread notices first.
    pub fn record_pipe_error(&self, msg: &str) {
        self.record(msg, Kind::Pipe);
    }

    /// Records `msg` as an error line that came now. The clock is read
    /// before the lock is taken.
    fn record(&self, msg: &str, kind: Kind) {
        let at = Instant::now();
        lock(&self.error_log).record(msg, kind, at);
    }

    /// Drops the newest error if it was the stream's, so the newest other
    /// error (if any) shows again: the stream reconnected.
    pub fn clear_stream_error(&self) {
        lock(&self.error_log).clear_stream();
    }

    /// Notes that ffmpeg was seen, now, to have exited: an error from
    /// earlier in the show is from then on no part of what it ended on.
    /// Whoever sees the exit says so, and the earliest time counts.
    pub fn ffmpeg_ended(&self) {
        let at = Instant::now();
        lock(&self.error_log).end(at);
    }

    /// Notes that ffmpeg's error output was read to its end, now: ffmpeg
    /// has exited, and every error line it wrote is in the record.
    pub fn error_output_ended(&self) {
        let at = Instant::now();
        lock(&self.error_log).close(at);
    }

    /// The newest error line alone, as the tests read it.
    #[cfg(test)]
    pub fn last_error(&self) -> Option<String> {
        self.errors().0
    }

    /// The newest error line, the lines that came in one go with it as
    /// they are to be read ([`ErrorLog::burst`]), and whether ffmpeg's
    /// error output was read to its end, so that no line can follow
    /// ([`ErrorLog::is_whole`]): all three from one moment.
    pub fn errors(&self) -> (Option<String>, Vec<String>, bool) {
        let log = lock(&self.error_log);
        (log.newest(), log.burst(), log.is_whole())
    }

    /// The bitrate ffmpeg muxed over the newest window, when measured.
    pub fn muxed_kbps(&self) -> Option<f64> {
        *lock(&self.muxed_kbps)
    }

    /// The newest copy of the stream monitor.
    pub fn stream(&self) -> Option<StreamMonitor> {
        *lock(&self.stream)
    }

    /// Publishes a copy of the stream monitor.
    pub fn publish_stream(&self, monitor: StreamMonitor) {
        *lock(&self.stream) = Some(monitor);
    }

    /// Notes that the tee gave the recording up because of `why`. The
    /// first reason stays: the tee gives a slave up once.
    pub fn record_recording_failure(&self, why: String) {
        lock(&self.recording_failed).get_or_insert(why);
    }

    /// Why the tee gave the recording up, if it has.
    pub fn recording_failure(&self) -> Option<String> {
        lock(&self.recording_failed).clone()
    }

    /// The newest progress report. When ffmpeg reported no bitrate (it
    /// never does for a tee), the report's bitrate is the recording's
    /// average as it was last measured, if it has been. The two locks are
    /// taken one after the other.
    pub fn progress(&self) -> Progress {
        let mut progress = lock(&self.progress).clone();
        if progress.bitrate_kbps.is_none() {
            progress.bitrate_kbps = *lock(&self.recording_kbps);
        }
        progress
    }

    /// A spare frame buffer, or a new empty one.
    pub fn take_buffer(&self) -> Vec<u8> {
        lock(&self.pool).pop().unwrap_or_default()
    }

    /// Returns a frame buffer to the pool unless the pool is full.
    pub fn recycle(&self, buf: Vec<u8>) {
        let mut pool = lock(&self.pool);
        if pool.len() < POOL_FRAMES {
            pool.push(buf);
        }
    }

    /// True once teardown has begun.
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// Adds `n` to a debt counter, saturating at `cap`.
pub fn add_debt(debt: &AtomicU64, n: u64, cap: u64) {
    let _ = debt.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |d| {
        Some(d.saturating_add(n).min(cap))
    });
}

/// Writes frames from `rx` to ffmpeg's stdin until the channel closes.
///
/// Dropping `stdin` on return is what signals end of video to ffmpeg.
pub fn video_writer(rx: Receiver<Vec<u8>>, mut stdin: impl Write, shared: Arc<Shared>) {
    let mut last: Option<Vec<u8>> = None;
    let mut run = || -> io::Result<()> {
        while let Ok(frame) = rx.recv() {
            shared.video_queued.fetch_sub(1, Ordering::SeqCst);
            // Frames dropped since `last` was queued belong between it and
            // this frame.
            repay_video(&mut stdin, last.as_deref(), &shared)?;
            stdin.write_all(&frame)?;
            shared.frames_written.fetch_add(1, Ordering::Relaxed);
            if let Some(old) = last.replace(frame) {
                shared.recycle(old);
            }
        }
        if !shared.stopping() {
            repay_video(&mut stdin, last.as_deref(), &shared)?;
        }
        stdin.flush()
    };
    if let Err(e) = run()
        && !shared.stopping()
    {
        shared.record_pipe_error(&format!("video pipe: {e}"));
    }
    shared.video_closed.store(true, Ordering::SeqCst);
}

/// Repeats `frame` once per unpaid dropped frame. Before the first frame
/// there is nothing to repeat, so the debt waits.
fn repay_video(out: &mut impl Write, frame: Option<&[u8]>, shared: &Shared) -> io::Result<()> {
    let Some(frame) = frame else {
        return Ok(());
    };
    let owed = shared.video_debt.swap(0, Ordering::SeqCst);
    for _ in 0..owed {
        out.write_all(frame)?;
        shared.frames_repeated.fetch_add(1, Ordering::Relaxed);
        shared.frames_written.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

/// Accepts ffmpeg's audio connection, then writes samples from `rx` to it
/// as `f32le` until the channel closes.
pub fn audio_writer(
    rx: Receiver<Vec<f32>>,
    listener: TcpListener,
    shared: Arc<Shared>,
    accept_timeout: Duration,
) {
    let run = || -> io::Result<()> {
        let mut stream = accept_until(&listener, Instant::now() + accept_timeout, &shared)?;
        drop(listener);
        shared.audio_connected.store(true, Ordering::SeqCst);
        let mut bytes = Vec::new();
        while let Ok(block) = rx.recv() {
            write_samples(&mut stream, &block, &mut bytes)?;
            let n = block.len() as u64;
            shared.audio_samples_written.fetch_add(n, Ordering::Relaxed);
            repay_audio(&mut stream, &shared, &mut bytes)?;
        }
        if !shared.stopping() {
            repay_audio(&mut stream, &shared, &mut bytes)?;
        }
        stream.flush()?;
        // End of audio for ffmpeg; a peer that already left is not an error.
        match stream.shutdown(Shutdown::Write) {
            Err(e) if e.kind() != io::ErrorKind::NotConnected => Err(e),
            _ => Ok(()),
        }
    };
    if let Err(e) = run()
        && !shared.stopping()
    {
        shared.record_pipe_error(&format!("audio pipe: {e}"));
    }
    shared.audio_closed.store(true, Ordering::SeqCst);
}

/// Waits for one connection until `deadline`, giving up early when ffmpeg
/// has exited or the encoder is being torn down.
fn accept_until(
    listener: &TcpListener,
    deadline: Instant,
    shared: &Shared,
) -> io::Result<TcpStream> {
    listener.set_nonblocking(true)?;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                // Accepted sockets inherit non-blocking mode on BSD/macOS.
                stream.set_nonblocking(false)?;
                stream.set_nodelay(true)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
        if shared.stopping() || shared.stdout_closed.load(Ordering::SeqCst) {
            return Err(io::Error::other(
                "ffmpeg exited before opening the audio input",
            ));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "ffmpeg did not connect to the audio input",
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Writes `samples` as little-endian `f32`, replacing non-finite values with
/// silence so a NaN from upstream cannot reach the AAC encoder.
fn write_samples(out: &mut impl Write, samples: &[f32], bytes: &mut Vec<u8>) -> io::Result<()> {
    bytes.clear();
    bytes.reserve(samples.len() * 4);
    for s in samples {
        let s = if s.is_finite() { *s } else { 0.0 };
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    out.write_all(bytes)
}

/// Writes one zero sample per unpaid dropped sample.
fn repay_audio(out: &mut impl Write, shared: &Shared, bytes: &mut Vec<u8>) -> io::Result<()> {
    let mut owed = shared.audio_debt.swap(0, Ordering::SeqCst) as usize;
    let zeros = [0.0f32; SILENCE_CHUNK];
    while owed > 0 {
        let n = owed.min(SILENCE_CHUNK);
        write_samples(out, &zeros[..n], bytes)?;
        shared
            .audio_silence_samples
            .fetch_add(n as u64, Ordering::Relaxed);
        shared
            .audio_samples_written
            .fetch_add(n as u64, Ordering::Relaxed);
        owed -= n;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
