//! Locating the ffmpeg tools and probing media files with `ffprobe`.
//!
//! The tools are found once, the same way for decoding and for the program
//! encoder: the `AC_FFMPEG` / `AC_FFPROBE` variables, else the bare name on
//! `PATH`. On macOS an app started from Finder, the Dock or launchd gets a
//! `PATH` without Homebrew's directories, so a name that is not on `PATH`
//! is also looked for in `/opt/homebrew/bin` and `/usr/local/bin`.
//!
//! Probing runs `ffprobe -print_format json -show_streams -show_format` once
//! when a file is opened and reads the first real video stream and the first
//! audio stream. Cover art (a video stream with the `attached_pic`
//! disposition) is not a picture source and is skipped. An audio-only input
//! ([`crate::audio_input`]) reads the first audio stream alone
//! ([`probe_audio`]), whatever else the file holds.
//!
//! A probe has a time limit ([`PROBE_TIMEOUT`]). It runs on the thread that
//! opens the file: a source's supervisor, at every open and every
//! reconnect. Reading a file's header takes milliseconds on a healthy disk,
//! but a file on a network share or a USB disk that stopped answering makes
//! ffprobe wait for as long as the mount does, and a probe without a limit
//! made the supervisor wait with it, and then whoever stopped the source
//! and joined that thread: quitting the app hung. So ffprobe runs under the
//! bounded-run helper the camera listings use
//! ([`run_listing`](crate::capture::inventory::run_listing)): past the limit
//! it is killed, and the probe fails with an error that says the file
//! could not be read in time, which the supervisor reports and retries
//! like any other failed open. The helper also keeps at most a megabyte of
//! what ffprobe prints, hundreds of times a description's size.
//!
//! # Invariants
//!
//! * A probe returns within [`PROBE_TIMEOUT`] plus the time the system
//!   takes to start and to kill ffprobe, whatever the file or its disk
//!   does. The start waits its turn behind another program's that is
//!   under way, ten seconds at most ([`ac_proc::TURN`]); a probe that did
//!   not get its turn fails with words that say so, not with words about
//!   the file.
//! * An ffprobe that ran into its limit has been sent a kill, with its
//!   process group, when the probe returns. As a rule it is gone and
//!   waited on by then. One that the system does not let die yet (it sits
//!   in a read from the very disk that stopped answering) is given a
//!   second ([`ac_proc::REAP`]) and then left to a thread that waits for
//!   it, so it is no zombie once it goes.
//! * A terminal's interrupt does not reach ffprobe, which runs in a
//!   process group of its own: whoever waits for a probe waits to its
//!   end or its limit.
//!
//! Parsing is separate from running the tool ([`parse_probe`]), so it is
//! tested against canned ffprobe output without ffmpeg installed.
//!
//! Start times: a container's timestamps need not start at zero (an MPEG-TS
//! recording often starts a second or more in), and its video need not start
//! where the container does. Both are read, as seconds, so a
//! [`Segment`](crate::segment::Segment) can find its frames on the file's own
//! timeline.
//!
//! Frame rate: ffprobe reports `avg_frame_rate` (the measured average) and
//! `r_frame_rate` (the timebase-derived "real" rate, which for variable-rate
//! phone footage can be a meaningless 90000/1). The average is preferred; the
//! decoder later resamples to this rate with constant frame timing, so PTS can
//! be derived from frame numbers.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use ac_media::MediaError;
use ac_proc::RunError;
use serde::Deserialize;

use crate::capture::inventory::{not_run, run_listing};
use crate::frame_rate::FrameRate;

/// Environment variable overriding the `ffmpeg` executable.
pub const FFMPEG_ENV: &str = "AC_FFMPEG";
/// Environment variable overriding the `ffprobe` executable.
pub const FFPROBE_ENV: &str = "AC_FFPROBE";

/// How long ffprobe may take to describe a file before it is killed; see
/// the module docs. Far more than a header needs, also from a slow disk or
/// over a network, and short enough that a source whose file cannot be
/// read is reported and retried instead of waited for.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Where a tool missing from `PATH` is also looked for on macOS (Homebrew on
/// Apple Silicon, then on Intel).
const MAC_TOOL_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// `name` when a directory of `search_path` holds it (or nothing does),
/// else the first of `fallbacks` that holds it, as a full path.
fn locate(name: &str, search_path: Option<&std::ffi::OsStr>, fallbacks: &[&str]) -> PathBuf {
    let on_path =
        search_path.is_some_and(|p| std::env::split_paths(p).any(|d| d.join(name).is_file()));
    if on_path {
        return PathBuf::from(name);
    }
    fallbacks
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// The default location of tool `name`; see the module docs.
fn default_tool(name: &str) -> PathBuf {
    let fallbacks: &[&str] = if cfg!(target_os = "macos") {
        &MAC_TOOL_DIRS
    } else {
        &[]
    };
    locate(name, std::env::var_os("PATH").as_deref(), fallbacks)
}

/// Locations of the `ffmpeg` and `ffprobe` executables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfmpegTools {
    /// The `ffmpeg` executable (a bare name is looked up on `PATH`).
    pub ffmpeg: PathBuf,
    /// The `ffprobe` executable (a bare name is looked up on `PATH`).
    pub ffprobe: PathBuf,
}

impl FfmpegTools {
    /// The tools named by [`FFMPEG_ENV`] and [`FFPROBE_ENV`], defaulting to
    /// `ffmpeg` and `ffprobe` on `PATH` (and, on macOS, in Homebrew's
    /// directories when they are not on `PATH`).
    pub fn from_env() -> Self {
        let pick = |var: &str, default: &str| {
            std::env::var_os(var)
                .filter(|v| !v.is_empty())
                .map_or_else(|| default_tool(default), PathBuf::from)
        };
        Self {
            ffmpeg: pick(FFMPEG_ENV, "ffmpeg"),
            ffprobe: pick(FFPROBE_ENV, "ffprobe"),
        }
    }

    /// True when both tools run: each exits successfully from `-version`
    /// within [`PROBE_TIMEOUT`]. Tests use this to skip cleanly.
    pub fn is_available(&self) -> bool {
        [&self.ffmpeg, &self.ffprobe].iter().all(|tool| {
            let mut ask = Command::new(tool);
            ask.arg("-version")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            ac_proc::status(&mut ask, PROBE_TIMEOUT).is_ok_and(|exit| exit.success())
        })
    }
}

impl Default for FfmpegTools {
    fn default() -> Self {
        Self::from_env()
    }
}

/// The video stream a file source decodes.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoStreamInfo {
    /// Absolute stream index in the container.
    pub index: u32,
    /// Coded width in pixels.
    pub width: u32,
    /// Coded height in pixels.
    pub height: u32,
    /// Frame rate the stream is decoded at.
    pub frame_rate: FrameRate,
    /// Display rotation in degrees, normalized to `0..360`.
    pub rotation: u32,
    /// ffprobe's `color_space` (the YUV matrix), such as `bt709`, if tagged.
    pub color_space: Option<String>,
    /// Timestamp of the stream's first frame in seconds, when known.
    pub start_time: Option<f64>,
}

impl VideoStreamInfo {
    /// Size of the upright picture: width and height swap for a quarter turn,
    /// matching ffmpeg's automatic rotation.
    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation % 180 == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

/// The audio stream a file source decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioStreamInfo {
    /// Absolute stream index in the container.
    pub index: u32,
    /// Samples per second per channel.
    pub sample_rate: u32,
    /// Number of channels.
    pub channels: u16,
}

/// What a file contains, as far as a source needs to know.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeInfo {
    /// The first video stream that is not cover art.
    pub video: VideoStreamInfo,
    /// The first audio stream, if any.
    pub audio: Option<AudioStreamInfo>,
    /// Container duration, when known.
    pub duration: Option<Duration>,
    /// Timestamp the container starts at in seconds, when known: where
    /// ffmpeg's `-ss` counts from.
    pub start_time: Option<f64>,
}

/// Runs ffprobe on `path`, for at most [`PROBE_TIMEOUT`], and parses the
/// result.
pub fn probe(tools: &FfmpegTools, path: &Path) -> Result<ProbeInfo, MediaError> {
    let json = run_ffprobe(tools, path, PROBE_TIMEOUT)?;
    parse_probe(&json).map_err(|e| in_file(path, e))
}

/// Runs ffprobe on `path`, for at most [`PROBE_TIMEOUT`], and parses its
/// first audio stream, for an audio-only input; a file without one is an
/// error.
pub fn probe_audio(tools: &FfmpegTools, path: &Path) -> Result<AudioStreamInfo, MediaError> {
    let json = run_ffprobe(tools, path, PROBE_TIMEOUT)?;
    parse_audio_probe(&json).map_err(|e| in_file(path, e))
}

/// `e` with the name of the file it is about.
fn in_file(path: &Path, e: MediaError) -> MediaError {
    match e {
        MediaError::Open(msg) => MediaError::Open(format!("{}: {msg}", path.display())),
        other => other,
    }
}

/// ffprobe's JSON description of `path`. An ffprobe that has not finished
/// within `timeout` is killed, and the error says that the file could not
/// be read in time; see the module docs.
fn run_ffprobe(tools: &FfmpegTools, path: &Path, timeout: Duration) -> Result<String, MediaError> {
    let mut cmd = Command::new(&tools.ffprobe);
    cmd.args(["-v", "error", "-print_format", "json"])
        .args(["-show_streams", "-show_format"])
        .arg(file_url(path));
    let output = run_listing(cmd, timeout).map_err(|e| {
        MediaError::Open(match e {
            // ffprobe ran and the file kept it: the words are about the
            // file. (The reason is the run's own and not the time taken:
            // a start that waited long for another program's is no file
            // that cannot be read.)
            RunError::Unfinished { .. } => format!(
                "{} could not be read within {} s (ffprobe did not finish): check that the \
                 disk or network share it is on is still connected",
                path.display(),
                timeout.as_secs_f64()
            ),
            e => not_run(
                "cannot run",
                &tools.ffprobe,
                &format!("install ffmpeg or set {FFPROBE_ENV}"),
                &e,
            ),
        })
    })?;
    if !output.status.success() {
        return Err(MediaError::Open(format!(
            "ffprobe failed on {}: {}",
            path.display(),
            output.stderr.trim()
        )));
    }
    Ok(output.stdout)
}

/// `path` as an ffmpeg `file:` URL, so names that look like options or other
/// protocols (`-x.mp4`, `rtmp:foo`) are read as plain local files.
pub(crate) fn file_url(path: &Path) -> OsString {
    let mut url = OsString::from("file:");
    url.push(path.as_os_str());
    url
}

/// Top level of ffprobe's JSON output.
#[derive(Debug, Deserialize)]
struct RawProbe {
    /// All streams in the container.
    #[serde(default)]
    streams: Vec<RawStream>,
    /// Container-level information.
    format: Option<RawFormat>,
}

/// Container-level fields used here.
#[derive(Debug, Deserialize)]
struct RawFormat {
    /// Duration in seconds, as a decimal string.
    duration: Option<String>,
    /// Start timestamp in seconds, as a decimal string.
    start_time: Option<String>,
}

/// Stream fields used here; every field is optional in ffprobe's output.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawStream {
    /// Absolute stream index.
    index: u32,
    /// `video`, `audio`, `subtitle`, `data`, …
    codec_type: Option<String>,
    /// Coded width.
    width: Option<u32>,
    /// Coded height.
    height: Option<u32>,
    /// Average frame rate, such as `30000/1001`.
    avg_frame_rate: Option<String>,
    /// Timebase-derived frame rate.
    r_frame_rate: Option<String>,
    /// YUV matrix tag.
    color_space: Option<String>,
    /// Start timestamp in seconds, as a decimal string.
    start_time: Option<String>,
    /// Sample rate as a decimal string.
    sample_rate: Option<String>,
    /// Channel count.
    channels: Option<u16>,
    /// Stream disposition flags.
    disposition: Option<RawDisposition>,
    /// Side data, including the display matrix.
    side_data_list: Vec<RawSideData>,
    /// Free-form tags; older muxers store rotation as `rotate`.
    tags: Option<RawTags>,
}

/// Disposition flags used here.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawDisposition {
    /// 1 for cover art.
    attached_pic: u8,
}

/// Side data entries; only the display matrix rotation is used.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawSideData {
    /// Counter-clockwise rotation in degrees.
    rotation: Option<f64>,
}

/// Stream tags used here.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawTags {
    /// Clockwise rotation in degrees, as a decimal string.
    rotate: Option<String>,
}

/// Reads ffprobe's JSON output.
fn read_raw(json: &str) -> Result<RawProbe, MediaError> {
    serde_json::from_str(json)
        .map_err(|e| MediaError::Open(format!("unreadable ffprobe output: {e}")))
}

/// Parses the first audio stream of ffprobe JSON (from `-show_streams`);
/// one without an audio stream is an error.
pub fn parse_audio_probe(json: &str) -> Result<AudioStreamInfo, MediaError> {
    let raw = read_raw(json)?;
    let audio = raw
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("audio"))
        .ok_or_else(|| MediaError::Open("no audio stream".into()))?;
    parse_audio(audio)
}

/// Parses ffprobe JSON (from `-show_streams -show_format`).
pub fn parse_probe(json: &str) -> Result<ProbeInfo, MediaError> {
    let raw = read_raw(json)?;
    let is = |s: &RawStream, kind: &str| s.codec_type.as_deref() == Some(kind);
    let video = raw
        .streams
        .iter()
        .find(|s| is(s, "video") && s.disposition.as_ref().is_none_or(|d| d.attached_pic == 0))
        .ok_or_else(|| MediaError::Open("no video stream".into()))?;
    let audio = raw
        .streams
        .iter()
        .find(|s| is(s, "audio"))
        .map(parse_audio)
        .transpose()?;
    let duration = raw
        .format
        .as_ref()
        .and_then(|f| seconds(f.duration.as_deref()))
        .and_then(|d| Duration::try_from_secs_f64(d).ok());
    let start_time = raw
        .format
        .as_ref()
        .and_then(|f| seconds(f.start_time.as_deref()));
    Ok(ProbeInfo {
        video: parse_video(video)?,
        audio,
        duration,
        start_time,
    })
}

/// A decimal number of seconds; `None` when absent, unreadable or not
/// finite.
fn seconds(text: Option<&str>) -> Option<f64> {
    text?.trim().parse::<f64>().ok().filter(|s| s.is_finite())
}

/// Validates and converts a video stream.
fn parse_video(s: &RawStream) -> Result<VideoStreamInfo, MediaError> {
    let (width, height) = match (s.width, s.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => return Err(MediaError::Open("video stream has no picture size".into())),
    };
    let frame_rate = [&s.avg_frame_rate, &s.r_frame_rate]
        .into_iter()
        .flatten()
        .find_map(|r| FrameRate::parse(r))
        .ok_or_else(|| MediaError::Open("video stream has no usable frame rate".into()))?;
    let rotation = s
        .side_data_list
        .iter()
        .find_map(|d| d.rotation)
        .map(|ccw| -ccw)
        .or_else(|| s.tags.as_ref()?.rotate.as_ref()?.trim().parse().ok())
        .filter(|r: &f64| r.is_finite())
        .map_or(0, |r| (r.round() as i64).rem_euclid(360) as u32);
    Ok(VideoStreamInfo {
        index: s.index,
        width,
        height,
        frame_rate,
        rotation,
        color_space: s.color_space.clone(),
        start_time: seconds(s.start_time.as_deref()),
    })
}

/// Validates and converts an audio stream.
fn parse_audio(s: &RawStream) -> Result<AudioStreamInfo, MediaError> {
    let sample_rate = s
        .sample_rate
        .as_deref()
        .and_then(|r| r.trim().parse::<u32>().ok())
        .filter(|&r| r > 0);
    match (sample_rate, s.channels) {
        (Some(sample_rate), Some(channels)) if channels > 0 => Ok(AudioStreamInfo {
            index: s.index,
            sample_rate,
            channels,
        }),
        _ => Err(MediaError::Open(
            "audio stream has no sample rate or channel count".into(),
        )),
    }
}

#[cfg(test)]
mod tests;
