//! The program encoder: one ffmpeg child and its lifecycle.
//!
//! # Lifecycle
//!
//! [`ProgramEncoder::start`] validates the config, resolves the H.264
//! encoder from `ffmpeg -encoders`, asks ffmpeg which parts of the command
//! line it takes (mux statistics, when the encode streams, and queue
//! lengths before an input: [`crate::abilities`]), binds the loopback
//! audio listener (when audio is configured), takes a free name for the
//! recording (the wanted one, or a numbered sibling when it exists:
//! [`crate::record_path`]; the last step that can fail before ffmpeg, so
//! an earlier failure leaves no file behind), spawns ffmpeg (in a process
//! group of its own, so that a terminal's Ctrl-C reaches only the app,
//! which then finishes ffmpeg like any other stop: an ffmpeg that takes
//! the signal itself finishes the file and exits with a status that
//! reads as a failure) and starts four threads (video writer, audio
//! writer, progress reader, stderr reader, which owns the stream monitor
//! and watches for the recording being given up, or failing as the only
//! destination) and, for a recording, a fifth, the size reader: the only
//! thread that touches the recording's drive while the encode runs, so
//! that a drive which does not answer holds up none of the others (see
//! the transport module). The handle is assembled
//! before the threads start, so a failure at any later step drops it and
//! kills ffmpeg. [`ProgramEncoder::config`] names the recording really
//! used.
//!
//! The engine then calls [`ProgramEncoder::push_video`] exactly once per
//! program tick and [`ProgramEncoder::push_audio`] with the matching audio;
//! for ticks it had to skip it owes repeats with
//! [`ProgramEncoder::repeat_frames`], so the frame count stays on its clock.
//! Neither blocks: a full queue drops the input, counts it in
//! [`EncoderStats`] and returns [`Push::Dropped`]; the writer repays the gap
//! with a repeated frame or silence so timing is preserved. When audio is
//! configured the caller must keep pushing it (silence if nothing else),
//! because ffmpeg interleaves by timestamp and waits for the slower stream.
//!
//! [`ProgramEncoder::finish`] closes both inputs (the writers drain their
//! queues and settle debts first), waits for ffmpeg to flush and exit, and
//! kills it if the timeout passes; the recording stays playable either way
//! because it is fragmented. Dropping a running encoder kills ffmpeg
//! immediately. In every case the child is reaped and all threads joined
//! before the call returns, so no process outlives the handle, and a
//! recording ffmpeg never wrote to (still the empty file that took its
//! name) is removed again. One thread is joined with a limit: a size
//! reader whose read of the recording's size hangs on its drive is left
//! behind after a second (the transport module's `SIZE_JOIN_LIMIT`),
//! holding neither a pipe nor the process (see `finish`).
//!
//! This module holds the handle, its start (with the encoder probe) and its
//! stats; the non-blocking submission (`push_*`, `repeat_frames`) is in the
//! private `push` module and finishing and teardown (`finish`, `Drop`) in
//! `finish`.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ac_proc::RunError;

use crate::OutputError;
use crate::abilities::{
    Abilities, encoder_listing, encoder_works, input_queues_supported, mux_stats_supported,
};
use crate::args::{
    RTMP_IO_TIMEOUT_SECONDS, build_ffmpeg_args, isolated_recording_slave, rtmp_slave_index,
};
use crate::config::{Encoder, EncoderChoice, OutputConfig, choose_working_encoder};
use crate::progress::Progress;
use crate::record_path;
use crate::recording_end::RecordingEnd;
use crate::stream::{StreamHealth, StreamMonitor, settle_time};
use crate::transport::{
    self, AUDIO_ACCEPT_TIMEOUT, AUDIO_QUEUE_BLOCKS, Shared, VIDEO_QUEUE_FRAMES,
};

mod finish;
mod push;

pub use finish::TimedOut;

/// How long [`ProgramEncoder::finish`] waits for ffmpeg before killing it:
/// the stream's I/O timeout and three seconds more. ffmpeg closes the
/// recording first and then the stream, whose thread may be in the middle
/// of an attempt to reach an ingest that does not answer; that attempt
/// ends within [`RTMP_IO_TIMEOUT_SECONDS`], and ffmpeg then exits by
/// itself. A shorter wait would kill it for nothing worse than a stream
/// that was down when the show ended. The wait does not cover every such
/// ffmpeg: the first attempt that fails is followed by a second at once,
/// so one told to end during the first seconds of an outage takes ten
/// seconds, and is killed. Its recording was closed long before, which
/// the finish reads from the file ([`crate::recording_end`]).
pub const DEFAULT_FINISH_TIMEOUT: Duration =
    Duration::from_secs(RTMP_IO_TIMEOUT_SECONDS as u64 + 3);

/// Interval between exit checks while finishing.
const EXIT_POLL: Duration = Duration::from_millis(10);

/// What happened to a pushed frame or audio buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    /// Queued for ffmpeg.
    Queued,
    /// The queue was full; the input was dropped, counted, and will be
    /// replaced by a repeated frame or silence.
    Dropped,
}

/// A snapshot of the encoder's health (spec M14: encoder status, drops,
/// visible errors).
#[derive(Debug, Clone, PartialEq)]
pub struct EncoderStats {
    /// Encoder in use.
    pub encoder: EncoderChoice,
    /// Valid frames pushed.
    pub frames_in: u64,
    /// Frames not queued because the queue was full or ffmpeg had stopped.
    pub frames_dropped: u64,
    /// Repeats of the previous frame written in place of dropped frames.
    pub frames_repeated: u64,
    /// Frames written to ffmpeg, repeats included.
    pub frames_written: u64,
    /// Valid samples pushed (all channels).
    pub audio_samples_in: u64,
    /// Samples not queued.
    pub audio_samples_dropped: u64,
    /// Zero samples written in place of dropped samples.
    pub audio_silence_samples: u64,
    /// Samples written to ffmpeg, silence included.
    pub audio_samples_written: u64,
    /// True once ffmpeg has opened the audio input.
    pub audio_connected: bool,
    /// True while the ffmpeg process is running.
    pub ffmpeg_alive: bool,
    /// ffmpeg's exit code once it has exited (`None` if killed by a signal).
    pub exit_code: Option<i32>,
    /// Newest error line from ffmpeg or a pipe, stream key redacted, as
    /// `context: message`. When the stream reconnects, an error of the
    /// stream is cleared (an older error of anything else shows again);
    /// other errors stay, so read them together with the counters. When a
    /// recording that is the only destination cannot be written, this is
    /// the reason in the operator's words instead of the lines ffmpeg
    /// ends on ([`crate::recording::fatal`]).
    pub last_error: Option<String>,
    /// The error lines that came in one go with the newest, oldest first:
    /// those within ten seconds of the first of them, the stream's lines
    /// and the others each for themselves. All of three or fewer; of
    /// more, the first two, `…` for the rest, and the last. An ffmpeg
    /// that cannot go on names the cause first and what came of it after,
    /// so these tell why it ended where `last_error` alone does not
    /// ([`EncoderStats::ended_on`]). Once ffmpeg has exited they are what
    /// it ended on: the lines that were not the stream's (a stream that
    /// fails ends no ffmpeg), or the stream's when there are no others,
    /// and nothing unless ffmpeg wrote them as it ended. Lines from
    /// earlier in the show are no reason for an exit that came without a
    /// word, and neither is a pipe that broke because ffmpeg went. A
    /// reason in the operator's words stands alone, whatever its age.
    pub error_burst: Vec<String>,
    /// How the recording ended: `None` while ffmpeg runs, and for an
    /// encode that does not record. A finish fills it in once ffmpeg is
    /// gone, from the end of the recording's file, or with ffmpeg's reason
    /// for a recording it gave up
    /// ([`ProgramEncoder::recording_failure`]). Nothing else says whether
    /// a recording was written to its end: an ffmpeg whose last writes to
    /// it failed still exits well, without a word
    /// ([`crate::recording_end`]).
    pub recording_end: Option<RecordingEnd>,
    /// True once ffmpeg's log was read to its end: no line of ffmpeg's
    /// can follow, so `error_burst` is all of what ffmpeg ended on. The
    /// log ends when ffmpeg exits, but its reader gets there on a thread
    /// of its own: a snapshot can find ffmpeg gone and this still false,
    /// with ffmpeg's last lines on their way. It stays false for as long
    /// as another process holds ffmpeg's error output open.
    pub errors_final: bool,
    /// Newest `-progress` report: encoded frames, fps, bitrate, speed.
    /// With a recording its bitrate is the recording's average as last
    /// measured from the file's size, on a thread of its own: while the
    /// recording's drive does not answer it is the last one measured (or
    /// `None`), and nothing else in these stats waits for that drive.
    pub progress: Progress,
    /// The stream's connection and bitrate, when the encode streams (see
    /// the stream module); `Down` once ffmpeg has exited.
    pub stream: Option<StreamHealth>,
}

/// Stands between the lines of [`EncoderStats::ended_on`].
pub const BETWEEN_LINES: &str = " / ";

impl EncoderStats {
    /// What ffmpeg wrote as it ended, in one line for the operator: the
    /// lines of `error_burst` with [`BETWEEN_LINES`] between them, the
    /// cause first. `None` when it wrote nothing as it ended, so an error
    /// from earlier in the show is never given as the reason: `exit_code`
    /// then says how it ended. It is meant for an ffmpeg that has exited
    /// and whose log was read to its end (`errors_final`): while ffmpeg
    /// runs these are only its newest errors, and between its exit and
    /// the end of its log they can be fewer lines than it wrote.
    pub fn ended_on(&self) -> Option<String> {
        (!self.error_burst.is_empty()).then(|| self.error_burst.join(BETWEEN_LINES))
    }
}

/// A running program encode. See the module docs for the lifecycle.
pub struct ProgramEncoder {
    /// The validated configuration.
    config: OutputConfig,
    /// The resolved encoder.
    encoder: EncoderChoice,
    /// The ffmpeg process; locked only for non-blocking status checks.
    child: Mutex<Child>,
    /// ffmpeg's process id.
    pid: u32,
    /// Counters and snapshots shared with the threads.
    shared: Arc<Shared>,
    /// Video queue; `None` once closed.
    video_tx: Option<SyncSender<Vec<u8>>>,
    /// Audio queue; `None` without audio or once closed.
    audio_tx: Option<SyncSender<Vec<f32>>>,
    /// Writer and reader threads, joined on shutdown.
    threads: Vec<JoinHandle<()>>,
    /// The size reader, when the encode records; joined on shutdown for at
    /// most [`SIZE_JOIN_LIMIT`](transport::SIZE_JOIN_LIMIT), because a read
    /// of the recording's size can hang on its drive.
    size_thread: Option<JoinHandle<()>>,
    /// True once a finish has read how the recording ended and given an
    /// empty file's name back, within its limit: the drop that follows
    /// then leaves the drive alone, which may be one that hangs.
    settled: bool,
}

impl std::fmt::Debug for ProgramEncoder {
    /// Identity only: the config (stream key redacted), encoder and pid.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgramEncoder")
            .field("config", &self.config)
            .field("encoder", &self.encoder)
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

/// Maps a spawn failure, naming the executable when it is missing.
fn spawn_error(ffmpeg: &Path, e: std::io::Error) -> OutputError {
    if e.kind() == std::io::ErrorKind::NotFound {
        OutputError::FfmpegNotFound(ffmpeg.to_path_buf())
    } else {
        OutputError::Io(e)
    }
}

/// The start's error for a `question` that `ffmpeg` gave no answer to: an
/// ffmpeg that could not be started is named when it is missing
/// ([`spawn_error`]); one that was started says which question got no
/// answer, and why.
fn unanswered(ffmpeg: &Path, question: &'static str, e: RunError) -> OutputError {
    match e {
        RunError::Start(e) => spawn_error(ffmpeg, e),
        e => OutputError::Unanswered {
            question,
            why: e.to_string(),
        },
    }
}

/// Resolves `requested` by asking `ffmpeg -encoders` what it has.
///
/// [`Encoder::Auto`] picks VideoToolbox only on macOS, and only when a
/// one-frame test encode with it succeeds ([`encoder_works`]); see
/// [`choose_working_encoder`].
///
/// The listing has a time limit ([`encoder_listing`]): an ffmpeg that does
/// not answer is an error of the start ([`OutputError::Unanswered`]),
/// never a start that waits (see [`crate::abilities`]).
pub fn detect_encoder(ffmpeg: &Path, requested: Encoder) -> Result<EncoderChoice, OutputError> {
    let listing = encoder_listing(ffmpeg).map_err(|e| unanswered(ffmpeg, "-encoders", e))?;
    choose_working_encoder(requested, &listing, cfg!(target_os = "macos"), || {
        encoder_works(ffmpeg, EncoderChoice::VideoToolbox)
    })
}

/// Spawns a named thread.
fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<JoinHandle<()>, OutputError> {
    Ok(thread::Builder::new().name(name.into()).spawn(f)?)
}

impl ProgramEncoder {
    /// Starts ffmpeg for `config`. See the module docs for the sequence.
    pub fn start(config: OutputConfig) -> Result<Self, OutputError> {
        Self::start_measuring(config, transport::file_size)
    }

    /// [`ProgramEncoder::start`] with the function the size reader reads
    /// the recording's size with: [`transport::file_size`] for every
    /// encoder but a test's, which gives one of its own (one that hangs,
    /// as a `stat` does on a drive that stopped answering).
    fn start_measuring(
        mut config: OutputConfig,
        size: impl FnMut(&Path) -> io::Result<u64> + Send + 'static,
    ) -> Result<Self, OutputError> {
        config.validate()?;
        let encoder = detect_encoder(&config.ffmpeg, config.encoder)?;
        let listener = match config.audio {
            Some(_) => Some(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?),
            None => None,
        };
        let audio_url = match &listener {
            Some(l) => Some(format!("tcp://{}", l.local_addr()?)),
            None => None,
        };
        let streaming = config.rtmp_url.is_some();
        let abilities = Abilities {
            // Only a stream's bitrate is measured from them.
            mux_stats: streaming && mux_stats_supported(&config.ffmpeg),
            input_queues: input_queues_supported(&config.ffmpeg),
        };
        if let Some(wanted) = &config.record_path {
            config.record_path = Some(record_path::reserve(wanted)?);
        }
        let args = build_ffmpeg_args(&config, &encoder, audio_url.as_deref(), abilities);
        let mut command = Command::new(&config.ffmpeg);
        command
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let spawned = ac_proc::spawn(&mut command);
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => {
                // No handle yet whose drop would give the name back.
                if let Some(reserved) = &config.record_path {
                    record_path::discard_if_empty(reserved);
                }
                return Err(spawn_error(&config.ffmpeg, e));
            }
        };
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (video_tx, video_rx) = sync_channel(VIDEO_QUEUE_FRAMES);
        let (audio_tx, audio_rx) = sync_channel(AUDIO_QUEUE_BLOCKS);
        let mut enc = Self {
            pid: child.id(),
            child: Mutex::new(child),
            encoder,
            shared: Arc::new(Shared::default()),
            video_tx: Some(video_tx),
            audio_tx: listener.is_some().then_some(audio_tx),
            threads: Vec::new(),
            size_thread: None,
            settled: false,
            config,
        };
        // From here on, an early return drops `enc`, which kills ffmpeg.
        let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
            return Err(OutputError::Io(std::io::Error::other(
                "ffmpeg pipes missing",
            )));
        };
        let s = enc.shared.clone();
        enc.threads.push(spawn("ac-output-video", move || {
            transport::video_writer(video_rx, stdin, s)
        })?);
        if let Some(listener) = listener {
            let s = enc.shared.clone();
            enc.threads.push(spawn("ac-output-audio", move || {
                transport::audio_writer(audio_rx, listener, s, AUDIO_ACCEPT_TIMEOUT)
            })?);
        }
        // The progress reader only wakes the size reader; it never waits
        // for the recording's drive itself.
        let wake = match enc.config.record_path.clone() {
            Some(path) => {
                let (wake, wakes) = transport::size_mailbox();
                let s = enc.shared.clone();
                enc.size_thread = Some(spawn("ac-output-size", move || {
                    transport::size_reader(wakes, s, path, size)
                })?);
                Some(wake)
            }
            None => None,
        };
        let s = enc.shared.clone();
        enc.threads.push(spawn("ac-output-progress", move || {
            transport::progress_reader(stdout, s, wake)
        })?);
        let monitor = streaming.then(|| {
            let settle = settle_time(enc.config.fps, enc.config.audio.is_some());
            StreamMonitor::new(settle, rtmp_slave_index(&enc.config))
        });
        if let Some(m) = monitor {
            enc.shared.publish_stream(m);
        }
        let watch = transport::Watch {
            rtmp_url: enc.config.rtmp_url.clone(),
            monitor,
            recording_slave: isolated_recording_slave(&enc.config),
            recording_alone: enc.config.record_path.is_some() && !streaming,
        };
        let s = enc.shared.clone();
        enc.threads.push(spawn("ac-output-stderr", move || {
            transport::stderr_reader(stderr, s, watch)
        })?);
        Ok(enc)
    }

    /// The configuration in use. Its recording path is the file really
    /// recorded to, which is a numbered sibling of the one asked for when
    /// that existed already (see [`crate::record_path`]).
    pub fn config(&self) -> &OutputConfig {
        &self.config
    }

    /// The encoder in use.
    pub fn encoder(&self) -> EncoderChoice {
        self.encoder
    }

    /// ffmpeg's process id, for diagnostics.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Why ffmpeg gave the recording up while it goes on streaming, in
    /// the operator's words ("the disk is full"); `None` while the
    /// recording is written. Final for the encode: ffmpeg does not open a
    /// recording again. Only an encode with both destinations can lose its
    /// recording and go on; one that only records ends instead (see
    /// [`crate::recording`]).
    pub fn recording_failure(&self) -> Option<String> {
        self.shared.recording_failure()
    }

    /// Locks the child handle.
    fn lock_child(&self) -> MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A snapshot of counters, ffmpeg's state, its newest progress report
    /// and the stream's health at that report's media time. A snapshot
    /// that finds ffmpeg gone says so to the error record first, so its
    /// `error_burst` is already judged as what ffmpeg ended on; it is all
    /// of that once `errors_final` is set.
    pub fn stats(&self) -> EncoderStats {
        let (ffmpeg_alive, exit_code) = match self.lock_child().try_wait() {
            Ok(None) => (true, None),
            Ok(Some(status)) => (false, status.code()),
            Err(_) => (false, None),
        };
        let s = &self.shared;
        if !ffmpeg_alive {
            s.ffmpeg_ended();
        }
        let (last_error, error_burst, errors_final) = s.errors();
        let get = |c: &std::sync::atomic::AtomicU64| c.load(Ordering::Relaxed);
        let progress = s.progress();
        let stream = s
            .stream()
            .map(|m| m.health(progress.out_time, ffmpeg_alive, s.muxed_kbps()));
        EncoderStats {
            encoder: self.encoder,
            frames_in: get(&s.frames_in),
            frames_dropped: get(&s.frames_dropped),
            frames_repeated: get(&s.frames_repeated),
            frames_written: get(&s.frames_written),
            audio_samples_in: get(&s.audio_samples_in),
            audio_samples_dropped: get(&s.audio_samples_dropped),
            audio_silence_samples: get(&s.audio_silence_samples),
            audio_samples_written: get(&s.audio_samples_written),
            audio_connected: s.audio_connected.load(Ordering::SeqCst),
            ffmpeg_alive,
            exit_code,
            last_error,
            error_burst,
            recording_end: None,
            errors_final,
            progress,
            stream,
        }
    }
}

#[cfg(test)]
mod tests;
