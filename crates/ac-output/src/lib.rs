//! Program output: one H.264/AAC encode of the program feed, fanned out to an
//! RTMP stream and a local MP4 recording (spec M11).
//!
//! # Design
//!
//! * **The ffmpeg CLI as a child process.** Nothing is linked; the encoder
//!   runs in its own address space, so an encoder crash cannot take the engine
//!   down, and any ffmpeg build on the `PATH` (or at [`OutputConfig::ffmpeg`])
//!   works.
//! * **Constant frame rate by construction.** Video goes to ffmpeg's stdin as
//!   raw RGBA with a fixed `-framerate`, so frame `n` has presentation time
//!   `n / fps`. The engine pushes exactly one frame per program tick, which
//!   makes the tick counter the program clock: no wall clock, no arrival-time
//!   jitter and no ffmpeg-side frame-rate resampling.
//! * **Audio on its own pipe.** Interleaved `f32le` samples go over a
//!   loopback TCP connection that ffmpeg opens as its second input; sample
//!   `n` has time `n / sample_rate`. Both timelines are counts, so audio and
//!   video stay in sync exactly as long as the caller pushes them in step.
//!   TCP rather than a FIFO because opening a FIFO blocks the writer, forever
//!   if ffmpeg dies first, and only a raw `open(2)` flag (`unsafe` here) could
//!   avoid that; the private `transport` module has the full argument.
//! * **Bounded, non-blocking submission.** [`ProgramEncoder::push_video`] and
//!   [`ProgramEncoder::push_audio`] never block the engine tick. When a queue
//!   is full the input is dropped and counted, and the writer later repeats
//!   the previous frame (or writes silence) once per dropped frame (or
//!   sample), so the counts and therefore A/V sync survive an encoder hiccup.
//!   See [`encoder`].
//! * **One encode, two outputs.** The tee muxer feeds a fragmented MP4 (crash
//!   safe: every keyframe closes a self-contained fragment) and an FLV/RTMP
//!   stream that is isolated behind ffmpeg's `fifo` muxer with
//!   `onfail=ignore`, so a slow, failing or unreachable ingest never stalls or
//!   stops the recording. See [`args`].
//! * **A lost recording does not end the stream.** Beside a stream the MP4
//!   slave has `onfail=ignore` too: when the disk fills or the drive goes
//!   away, ffmpeg gives the recording up, says so in its log and goes on
//!   streaming, and [`ProgramEncoder::recording_failure`] has the reason in
//!   plain words. An encode that only records ends instead, with the reason
//!   as its error. See [`recording`].
//! * **A drive that stalls does not hold the stream.** Beside a stream the
//!   recording is written on a thread of its own, behind a queue of half a
//!   minute of packets (a second `fifo`, which never drops): a drive that
//!   answers again in that time costs neither destination a frame. See
//!   [`args`]. This crate's own threads keep to the same rule: the only
//!   one that touches the recording's drive while an encode runs reads
//!   the file's size for the recording's bitrate, and no other thread
//!   waits for it (the private `transport` module).
//! * **Stream health from the log.** ffmpeg's log lines say when the
//!   stream's connection fails, is being reopened and is open again; the
//!   [`stream`] monitor turns them into [`StreamState`]s (connecting,
//!   connected, reconnecting with the attempt number, down) and measures
//!   the stream's bitrate from per-packet mux statistics. A reconnection
//!   clears the stream's error. Every line also goes to the app's log as a
//!   `tracing` event (target `ac_output::ffmpeg`, at ffmpeg's severity,
//!   stream key redacted); the crate installs no subscriber.
//! * **Broadcast-legal picture.** Full-range RGBA is converted to limited-range
//!   BT.709 `yuv420p` and tagged as such in the container and the H.264 VUI;
//!   no B-frames; a fixed GOP of `keyframe_seconds * fps` frames.
//! * **A recording is never overwritten, and never a reason not to start.**
//!   When the recording's name is taken, the encoder records to the next
//!   free name beside it (`show.mp4`, `show-2.mp4`, …), creates the folder
//!   if it is missing, and [`ProgramEncoder::config`] names the file really
//!   used. See [`record_path`].
//! * **No orphans.** [`ProgramEncoder::finish`] closes both inputs, waits with
//!   a timeout and then kills; dropping an unfinished encoder kills ffmpeg.
//!   Either way the child is reaped before the call returns.
//! * **How ffmpeg went is not how the recording ended.** An ffmpeg that had
//!   to be killed while it closed its stream has left a whole recording,
//!   and one whose last writes to the recording failed exits well without
//!   a word. So every finish reads the end of the recording's file once
//!   ffmpeg is gone, however it went, and its final statistics say how
//!   the recording ended ([`EncoderStats::recording_end`]). See
//!   [`recording_end`].
//! * **Signals go to the app.** The ffmpeg that encodes leads a process
//!   group of its own, as `caffeinate` does: a terminal's Ctrl-C reaches
//!   the app, which finishes the encode as for any stop, and not ffmpeg,
//!   which would end with a status that reads as a failure. An ffmpeg
//!   whose app is gone ends by itself when its inputs close.
//! * **Awake while live.** On macOS, [`Caffeinate::hold`] runs `caffeinate`
//!   as a supervised child, so neither the system nor (when program feeds
//!   one) the display sleeps while a session runs. The caller owns the
//!   [`KeepAwake`]; it is killed and reaped like ffmpeg, and `-w` ends it
//!   with the app. See [`keep_awake`].
//!
//! # Limitations
//!
//! * The RTMP URL, stream key included, is an ffmpeg argument and therefore
//!   visible to local users through the process list. Logs and `Debug`
//!   output redact it.
//! * ffmpeg cannot report a bitrate for tee output; the progress report's
//!   bitrate is the recording's average, and there is none when only
//!   streaming. It is the newest one measured: while the recording's
//!   drive does not answer it stays what it was. The stream's own bitrate
//!   comes from mux statistics, which need ffmpeg 6.0 or newer.
//! * Nothing is logged when the stream's first connection succeeds, so
//!   "connected" is inferred from a few seconds of media without a
//!   complaint (see [`stream`]).
//! * The frame rate is a whole number (no 29.97).

pub mod abilities;
pub mod args;
pub mod config;
pub mod encoder;
pub mod keep_awake;
pub mod logline;
pub mod progress;
pub mod record_path;
pub mod recording;
pub mod recording_end;
pub mod stream;
mod transport;

use std::path::PathBuf;

use thiserror::Error;

pub use abilities::{Abilities, encoder_works, input_queues_supported, mux_stats_supported};
pub use args::build_ffmpeg_args;
pub use config::{
    AudioFormat, Encoder, EncoderChoice, OutputConfig, choose_encoder, choose_working_encoder,
};
pub use encoder::{
    DEFAULT_FINISH_TIMEOUT, EncoderStats, ProgramEncoder, Push, TimedOut, detect_encoder,
};
pub use keep_awake::{AwakeMode, Caffeinate, KeepAwake, NotHeld, caffeinate_args};
pub use progress::Progress;
pub use recording_end::RecordingEnd;
pub use stream::{StreamHealth, StreamState};

/// Errors from configuring, running or stopping the program encoder.
#[derive(Debug, Error)]
pub enum OutputError {
    /// The configuration is unusable; the message names the field.
    #[error("invalid output config: {0}")]
    InvalidConfig(String),
    /// The ffmpeg executable could not be found or started.
    #[error("ffmpeg not found at {0:?}")]
    FfmpegNotFound(PathBuf),
    /// The requested H.264 encoder is not built into this ffmpeg.
    #[error("encoder {0} is not available in this ffmpeg build")]
    EncoderUnavailable(String),
    /// A video frame does not have `width * height * 4` bytes.
    #[error("video frame has {actual} bytes, expected {expected}")]
    FrameSize {
        /// Bytes required by the configured size.
        expected: usize,
        /// Bytes supplied.
        actual: usize,
    },
    /// A video frame has different dimensions from the output.
    #[error("video frame is {actual:?}, output is {expected:?}")]
    FrameDimensions {
        /// Configured `(width, height)`.
        expected: (u32, u32),
        /// Supplied `(width, height)`.
        actual: (u32, u32),
    },
    /// Audio was pushed to an encoder configured without audio.
    #[error("the encoder was started without audio")]
    AudioNotConfigured,
    /// An audio buffer is not a whole number of sample frames.
    #[error("{len} samples is not a multiple of {channels} channels")]
    AudioLength {
        /// Samples supplied.
        len: usize,
        /// Configured channel count.
        channels: u16,
    },
    /// An audio block's format differs from the configured input format.
    #[error("audio block is {actual:?}, encoder expects {expected:?}")]
    AudioFormatMismatch {
        /// Configured format.
        expected: AudioFormat,
        /// Supplied format.
        actual: AudioFormat,
    },
    /// The recording's file could not be prepared: its path is a folder,
    /// its folder cannot be created, or no file can be created there. The
    /// message is in words for the operator (see [`record_path`]).
    #[error("{0}")]
    Recording(String),
    /// ffmpeg has exited or closed the input, so nothing more can be encoded.
    #[error("the encoder has stopped")]
    Stopped,
    /// ffmpeg exited unsuccessfully. The message ends with how the
    /// recording ended, if there is one ("; the recording is complete").
    #[error(
        "ffmpeg exited with {status}: {}{}",
        last_error.as_deref().unwrap_or("no error output"),
        stats.recording_words()
    )]
    Failed {
        /// Exit status as reported by the OS.
        status: String,
        /// What ffmpeg wrote to stderr as it ended, with stream keys
        /// redacted: its last error lines in one
        /// ([`EncoderStats::ended_on`]), or why its only recording could
        /// not be written. `None` when it ended without a word.
        last_error: Option<String>,
        /// The encode's final statistics: ffmpeg is gone, its log was
        /// read to its end, and how the recording ended is among them
        /// ([`EncoderStats::recording_end`]).
        stats: Box<EncoderStats>,
    },
    /// ffmpeg did not exit within the finish timeout and was killed. What
    /// is known of the encode then comes with it ([`TimedOut`]): its final
    /// statistics, with how the recording ended, which the message says
    /// too ("; the recording is complete").
    #[error("{}{}", .0.in_words(), .0.stats.recording_words())]
    Timeout(Box<TimedOut>),
    /// ffmpeg was started for a question the encode depends on and gave
    /// no answer: it was still running at the question's limit, or could
    /// not be watched.
    #[error("ffmpeg did not answer ({question}): {why}")]
    Unanswered {
        /// The question, as ffmpeg's arguments (`-encoders`).
        question: &'static str,
        /// Why there is no answer.
        why: String,
    },
    /// An operating-system error while starting or talking to ffmpeg.
    #[error("output I/O: {0}")]
    Io(#[from] std::io::Error),
}
