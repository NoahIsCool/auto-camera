//! The ffmpeg command line for one program encode.
//!
//! [`build_ffmpeg_args`] is a pure function of the config, the resolved
//! encoder, the audio input URL and what the ffmpeg at hand takes
//! ([`Abilities`]), so the whole contract with ffmpeg is unit-tested here
//! without running it. The command has four parts:
//!
//! 1. **Reporting.** `-progress pipe:1` writes `key=value` blocks to stdout
//!    every half second (parsed by the progress module); `-nostdin` because
//!    stdin carries video. `-loglevel repeat+level+info` tags every stderr
//!    line with its severity and keeps repeated lines: the stderr reader
//!    keeps the errors and gives every line to the stream monitor, whose
//!    reconnection messages are info lines (see the logline and stream
//!    modules). When the encode streams and ffmpeg can, `-stats_mux_pre`
//!    adds a line per muxed packet to stdout, from which the stream's
//!    bitrate is measured (see the progress module).
//! 2. **Inputs.** Input 0 is `rawvideo` RGBA on `pipe:0` with a fixed
//!    `-framerate`, so the frame count is the clock. Input 1, when audio is
//!    configured, is `f32le` from the audio URL. Both use the minimum probe
//!    (`-probesize 32 -analyzeduration 0`): the formats are fully specified,
//!    and the default 5 s analysis would hold ffmpeg on the audio input while
//!    the video pipe backs up. Where ffmpeg takes a queue length before
//!    an input (`-thread_queue_size`: up to 9.0, and with an effect only
//!    up to 6.1; see [`crate::abilities`]), small queues push
//!    back-pressure into this crate's queues, where drops are counted,
//!    instead of buffering seconds of frames inside ffmpeg. A newer ffmpeg
//!    has short queues of its own there, of a length nobody can set, and
//!    refuses the option: it is left out.
//! 3. **Encode.** `scale` converts full-range RGB to limited-range BT.709
//!    `yuv420p` (swscale defaults to the BT.601 matrix); the stream is tagged
//!    BT.709 both in the codec parameters and, via `h264_metadata`, in the SPS
//!    VUI (VideoToolbox can omit it). No B-frames, a fixed GOP of
//!    `keyframe_seconds * fps` and VBV-capped bitrate suit live ingest. Audio
//!    is AAC at 48 kHz stereo. `+global_header` is set explicitly because the
//!    tee muxer cannot negotiate it for its FLV and MP4 slaves.
//! 4. **Outputs.** One `tee` output so a single encode feeds every
//!    destination. The MP4 slave comes first and is fragmented
//!    (`+frag_keyframe+empty_moov+default_base_moof`) and flushes every
//!    packet (`flush_packets=1`): the file is playable up to the last
//!    fragment written even if the process dies. Without the flush ffmpeg's
//!    file protocol writes in pieces of up to 256 KiB, which is a fraction
//!    of a second of a busy picture but minutes of a still one (a black
//!    program, a title, an empty stage encode at a few dozen kbit/s): the
//!    end-to-end test of a killed encoder found only the 28-byte header on
//!    disk after six seconds. A fragment is one `write` either way, so the
//!    flush costs one system call per packet. The tee closes slaves in order, so the
//!    recording is finalised before a slow RTMP slave is shut down. The RTMP
//!    slave is FLV wrapped in the `fifo` muxer with `onfail=ignore`: the fifo
//!    runs the network I/O on its own thread with a bounded queue that drops
//!    packets on overflow and reconnects with `restart_with_keyframe`, so an
//!    unreachable, slow or dropped ingest never blocks or ends the recording.
//!    Its queue length is set explicitly ([`FIFO_QUEUE_PACKETS`], ffmpeg's
//!    default) because the stream monitor infers a working connection from
//!    the queue not overflowing. Beside a stream the MP4 slave has a fifo
//!    as well, of another kind (see "Neither destination ends the other").
//!
//! # A silent network is an error
//!
//! A connection that goes quiet without being closed (a cable pulled
//! further up, a firewall that drops packets, an ingest that accepts and
//! never answers) reports nothing: a send or a handshake read then blocks
//! until the operating system gives the connection up, which takes
//! minutes, and the fifo's thread sits in it the whole time, so no
//! reconnection starts and ffmpeg cannot even exit. The RTMP slave
//! therefore carries `rw_timeout` ([`RTMP_IO_TIMEOUT_SECONDS`], given in
//! microseconds), the I/O layer's own option for every protocol: a read
//! or write that makes no progress for that long fails with `Connection
//! timed out`, and the fifo recovers as from any other error. It is
//! spelled as a plain slave option on purpose. The tee keeps the options
//! it knows (`f`, `onfail`, `use_fifo`, `fifo_options`) and hands the rest
//! to the fifo as its `format_opts`, which the fifo applies each time it
//! opens the ingest, at a reconnection too; the `rtmp` protocol passes
//! the generic option on to the TCP (or TLS) connection under it. Inside
//! `fifo_options` it would be an option of the fifo muxer itself, which
//! has none of that name.
//!
//! # Neither destination ends the other
//!
//! With both destinations the MP4 slave has `onfail=ignore` too: when the
//! disk fills, the drive is unplugged or the file reaches the largest size
//! its file system allows, the tee gives the recording up, says so in one
//! log line (which the recording module reads) and goes on streaming.
//! ffmpeg 6.1 and 7.1 happen to go on without the option as well (their
//! tee applies its documented default, `abort`, only when `onfail` is
//! given), but an encode that must survive a full disk does not rest on
//! that. With the recording as the only destination nothing is left to go
//! on with: the tee fails and ffmpeg exits, which ends the session (the
//! recording module reads the reason for that from the log as well).
//!
//! A drive that stops answering is the other way a recording can take the
//! stream with it. Its write does not fail, it just does not return, and
//! the tee writes its slaves in turn on one thread: a plain MP4 slave that
//! waits for its drive keeps every packet from the stream too (measured
//! with a recording whose writes block: the stream stops within a second).
//! Beside a stream the MP4 slave therefore runs behind a fifo of its own
//! (`use_fifo=1`), so that its writes wait on another thread, behind a
//! queue of [`RECORDING_QUEUE_SECONDS`] of packets
//! ([`recording_queue_packets`]). A drive that answers again within that
//! time (a disk that spins up, a busy USB bus) costs neither destination
//! anything: the stream never notices, the queue is written out, and the
//! file is the same as without the fifo (byte for byte, in a comparison
//! made with ffmpeg 6.1). Unlike the stream's, this fifo neither drops nor
//! reconnects (ffmpeg's defaults, left alone). A recording with holes
//! would be the worse loss, a file cannot be reconnected to, and ffmpeg's
//! log names both fifos alike, so an overflow could not be told from the
//! stream's. Once the queue is full the tee waits for the drive after
//! all, and the stream with it (the engine then sees the encoder fall
//! behind and drop frames, as it does for any ffmpeg that waits). A write
//! that fails is still the tee's to report, in the same line, one packet
//! later: the fifo's thread ends with the error and the tee is told at its
//! next packet. The one line of its own this fifo can log, that the file
//! cannot be opened, is the recording's and not the stream's (the stream
//! module keeps them apart by the `file:` in it).
//!
//! Tee slave strings are escaped for ffmpeg's two parsing levels: each slave
//! is wrapped in single quotes for the `|`-separated list, and the `:` inside
//! `fifo_options` is backslash-escaped for the slave option parser. Recording
//! paths get a `file:` prefix so a `:` in a file name is never taken for a
//! protocol.

use crate::abilities::Abilities;
use crate::config::{EncoderChoice, OutputConfig};
use crate::progress::MUX_STATS_FORMAT;

/// Seconds between reconnection attempts to a failed RTMP ingest.
pub const RTMP_RECOVERY_WAIT_SECONDS: u32 = 2;

/// Packets the fifo muxer queues for the RTMP slave before it drops them.
pub const FIFO_QUEUE_PACKETS: u32 = 60;

/// Seconds a read or write on the stream's connection may make no
/// progress before ffmpeg gives the connection up and opens it again: long
/// enough for an ingest that answers slowly, short enough that a silent
/// network is reported, and retried, within seconds instead of minutes.
pub const RTMP_IO_TIMEOUT_SECONDS: u32 = 5;

/// Seconds of the program the recording's fifo queues, beside a stream,
/// while the recording's drive takes nothing: how long a drive may stall
/// before the stream is held up as well (see the module docs). The queue
/// holds encoded packets, so a full one is this many seconds of the
/// program's bitrate in memory (23 MB at 6 Mbit/s), and it is only ever
/// filled by a drive that has stopped answering.
pub const RECORDING_QUEUE_SECONDS: u32 = 30;

/// AAC packets in a second of the program's audio (48 kHz, 1024 samples a
/// packet), rounded up.
const AUDIO_PACKETS_PER_SECOND: u32 = 47;

/// ffmpeg's log level and flags: severity tags, no folding of repeated
/// lines, and the info-level reconnection messages (see the module docs).
const LOG_LEVEL: &str = "repeat+level+info";

/// Video packets buffered by ffmpeg's input thread, where ffmpeg takes a
/// queue length before an input ([`Abilities::input_queues`]).
const VIDEO_THREAD_QUEUE: &str = "4";

/// Audio packets (about 21 ms each) buffered by ffmpeg's input thread,
/// where ffmpeg takes a queue length before an input.
const AUDIO_THREAD_QUEUE: &str = "128";

/// Filter converting full-range RGB to limited-range BT.709 4:2:0
/// (swscale would otherwise use the BT.601 matrix).
const RGB_TO_BT709: &str = "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p";

/// Seconds between `-progress` reports.
const STATS_PERIOD: &str = "0.5";

/// Bitstream filter stamping BT.709 limited range into the SPS VUI.
const H264_VUI_BT709: &str = "h264_metadata=colour_primaries=1:transfer_characteristics=1:\
                              matrix_coefficients=1:video_full_range_flag=0";

/// Wraps `token` in single quotes for ffmpeg's `av_get_token`, the first
/// parsing level of a tee slave list. Inside quotes every character is
/// literal; an embedded quote closes, escapes and reopens (`'\''`).
pub fn quote_tee_token(token: &str) -> String {
    format!("'{}'", token.replace('\'', r"'\''"))
}

/// Packets the recording's fifo queues beside a stream:
/// [`RECORDING_QUEUE_SECONDS`] of a program with `fps` video frames a
/// second. Audio packets are always counted, so a program without audio
/// has a little longer.
pub fn recording_queue_packets(fps: u32) -> u32 {
    // ffmpeg takes a queue's size as an `int`.
    fps.saturating_add(AUDIO_PACKETS_PER_SECOND)
        .saturating_mul(RECORDING_QUEUE_SECONDS)
        .min(i32::MAX as u32)
}

/// The MP4 recording slave: options plus `file:` target. Beside a stream
/// (`queue` is then the length of its fifo's queue in packets) the tee is
/// told to go on without it should it fail, and its writes wait on a
/// thread of their own; see the module docs. The fifo hands the options
/// the tee does not know (`movflags`) on to the MP4 muxer.
fn mp4_slave(path: &str, queue: Option<u32>) -> String {
    let isolated = match queue {
        Some(packets) => format!("onfail=ignore:use_fifo=1:fifo_options=queue_size={packets}:"),
        None => String::new(),
    };
    format!(
        "[f=mp4:{isolated}flush_packets=1:movflags=+frag_keyframe+empty_moov+default_base_moof]file:{path}"
    )
}

/// The RTMP slave: FLV behind a dropping, self-recovering fifo, whose
/// connection gives up on a network that has gone silent (see the module
/// docs for how `rw_timeout` reaches it).
fn rtmp_slave(url: &str) -> String {
    // `\:` survives the quoting level and is unescaped by the option parser,
    // leaving `:`-separated options for the fifo muxer.
    let fifo = [
        "drop_pkts_on_overflow=1".to_owned(),
        "attempt_recovery=1".to_owned(),
        "recover_any_error=1".to_owned(),
        format!("recovery_wait_time={RTMP_RECOVERY_WAIT_SECONDS}"),
        "restart_with_keyframe=1".to_owned(),
        format!("queue_size={FIFO_QUEUE_PACKETS}"),
    ]
    .join(r"\:");
    let io_timeout_us = u64::from(RTMP_IO_TIMEOUT_SECONDS) * 1_000_000;
    format!("[f=flv:onfail=ignore:use_fifo=1:rw_timeout={io_timeout_us}:fifo_options={fifo}]{url}")
}

/// The index of the RTMP slave in the tee ([`tee_outputs`] puts the MP4
/// slave first when there is one), which ffmpeg names when it abandons it.
pub fn rtmp_slave_index(config: &OutputConfig) -> usize {
    usize::from(config.record_path.is_some())
}

/// The index of the MP4 slave in the tee when the tee goes on without it
/// should it fail, that is, when the encode also streams: the index ffmpeg
/// names when it gives the recording up. `None` for an encode that only
/// records (a failed recording ends it) or only streams.
pub fn isolated_recording_slave(config: &OutputConfig) -> Option<usize> {
    (config.record_path.is_some() && config.rtmp_url.is_some()).then_some(0)
}

/// The tee output string: MP4 first, then RTMP, each quoted.
///
/// Empty when the config has no destination (which validation rejects).
pub fn tee_outputs(config: &OutputConfig) -> String {
    let mut slaves = Vec::new();
    if let Some(path) = &config.record_path {
        let queue = isolated_recording_slave(config).map(|_| recording_queue_packets(config.fps));
        slaves.push(quote_tee_token(&mp4_slave(&path.to_string_lossy(), queue)));
    }
    if let Some(url) = &config.rtmp_url {
        slaves.push(quote_tee_token(&rtmp_slave(url)));
    }
    slaves.join("|")
}

/// The full ffmpeg argument list (without the program name).
///
/// Audio is encoded only when both `config.audio` and `audio_input` (an
/// ffmpeg input URL such as `tcp://127.0.0.1:5000`) are present; otherwise
/// the program is video-only (`-an`). `abilities` says which parts this
/// ffmpeg takes: mux statistics are written when it can and the config
/// streams, and each input's queue length is set when it takes one there.
/// With none ([`Abilities::default`]) the command line is one every ffmpeg
/// takes. The config should have passed [`OutputConfig::validate`]; this
/// function never panics either way.
pub fn build_ffmpeg_args(
    config: &OutputConfig,
    encoder: &EncoderChoice,
    audio_input: Option<&str>,
    abilities: Abilities,
) -> Vec<String> {
    let audio = config.audio.zip(audio_input);
    let gop = config.gop_frames().to_string();
    let vkbps = config.video_bitrate_kbps;
    let (rate, buffer) = (format!("{vkbps}k"), format!("{}k", vkbps.saturating_mul(2)));
    let mut a = ArgList::default();

    a.put(&["-hide_banner", "-nostdin", "-nostats"]);
    a.put(&["-loglevel", LOG_LEVEL]);
    a.put(&["-progress", "pipe:1", "-stats_period", STATS_PERIOD]);

    // Input 0: raw RGBA video at a constant frame rate.
    if abilities.input_queues {
        a.put(&["-thread_queue_size", VIDEO_THREAD_QUEUE]);
    }
    a.put(&["-probesize", "32", "-analyzeduration", "0"]);
    a.put(&["-f", "rawvideo", "-pixel_format", "rgba"]);
    let size = format!("{}x{}", config.width, config.height);
    a.put(&["-video_size", &size, "-framerate", &config.fps.to_string()]);
    a.put(&["-i", "pipe:0"]);

    // Input 1: interleaved f32 audio.
    if let Some((format, url)) = audio {
        if abilities.input_queues {
            a.put(&["-thread_queue_size", AUDIO_THREAD_QUEUE]);
        }
        a.put(&["-probesize", "32", "-analyzeduration", "0"]);
        a.put(&["-f", "f32le", "-ar", &format.sample_rate.to_string()]);
        a.put(&["-ac", &format.channels.to_string(), "-i", url]);
    }

    a.put(&["-map", "0:v:0"]);
    if audio.is_some() {
        a.put(&["-map", "1:a:0"]);
    }

    // Video: BT.709 limited range 4:2:0, tagged in codec and bitstream.
    a.put(&["-vf", RGB_TO_BT709]);
    a.put(&["-c:v", encoder.ffmpeg_name()]);
    match encoder {
        EncoderChoice::Libx264 => {
            a.put(&["-preset", "veryfast", "-tune", "zerolatency"]);
            // Fixed GOP: no extra keyframes on scene cuts.
            a.put(&["-keyint_min", &gop, "-sc_threshold", "0"]);
        }
        EncoderChoice::VideoToolbox => a.put(&["-realtime", "1"]),
    }
    a.put(&["-profile:v", "high", "-pix_fmt", "yuv420p"]);
    a.put(&["-b:v", &rate, "-maxrate", &rate, "-bufsize", &buffer]);
    a.put(&["-g", &gop, "-bf", "0"]);
    a.put(&["-colorspace", "bt709", "-color_primaries", "bt709"]);
    a.put(&["-color_trc", "bt709", "-color_range", "tv"]);
    a.put(&["-bsf:v", H264_VUI_BT709]);

    // Audio: AAC 48 kHz stereo, resampled and remixed by ffmpeg.
    if audio.is_some() {
        let akbps = format!("{}k", config.audio_bitrate_kbps);
        a.put(&["-c:a", "aac", "-b:a", &akbps, "-ar", "48000", "-ac", "2"]);
    } else {
        a.put(&["-an"]);
    }

    a.put(&["-flags", "+global_header", "-max_muxing_queue_size", "1024"]);
    if abilities.mux_stats && config.rtmp_url.is_some() {
        a.put(&["-stats_mux_pre", "pipe:1"]);
        a.put(&["-stats_mux_pre_fmt", MUX_STATS_FORMAT]);
    }
    a.put(&["-f", "tee", &tee_outputs(config)]);
    a.0
}

/// An argument list under construction.
#[derive(Default)]
struct ArgList(Vec<String>);

impl ArgList {
    /// Appends `items`.
    fn put(&mut self, items: &[&str]) {
        self.0.extend(items.iter().map(|s| (*s).to_owned()));
    }
}

#[cfg(test)]
mod tests;
