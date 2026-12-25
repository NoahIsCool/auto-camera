//! The `[output]` table: program picture, encoder and default destinations.
//!
//! The program rate is also the engine's: `fps` is the master clock rate
//! ([`StudioConfig::frame_period`](super::StudioConfig::frame_period)). The
//! destinations here are defaults for `StartOutput`, which may name others,
//! and [`OutputSettings::to_output_config`] builds one session's
//! [`OutputConfig`] from both. [`EncoderSetting`] is the config's spelling
//! of [`ac_output::Encoder`].
//!
//! # One set of ranges
//!
//! The encoder refuses a value outside its ranges ([`OutputConfig::validate`]:
//! even sizes up to 7680x4320, 1..=120 fps, 100..=100000 kbit/s video,
//! 32..=512 kbit/s audio, a keyframe every 1..=10 s). A config that passed
//! looser checks of its own would load and then fail when the operator
//! starts the output, possibly minutes into a show, so
//! [`OutputSettings::problems`] asks the encoder's own check
//! ([`OutputConfig::problems`], every bad value at once) instead of
//! repeating its numbers: it builds the session config a start would build,
//! with a stand-in recording path when the table names no destination and
//! a stand-in audio format so the AAC bitrate is checked whether or not
//! `audio_source` is set. The check stays pure: the recording's folder is
//! made and a free name for the file taken when the output starts (the
//! readiness check, [`crate::readiness`], looks at both beforehand).
//!
//! # The sound offset
//!
//! `audio_delay_ms` (spec M12, the manual offset) is not the encoder's: the
//! engine holds the sound or the picture back itself before either reaches
//! the encoder ([`crate::output::delay`]). Its range, [`AUDIO_DELAY_MS`], is
//! lopsided because the two sides cost differently: a second of held sound
//! is a few hundred kilobytes, while every held picture is a whole program
//! frame (8 MB at 1080p, so half a second at 30 fps is 124 MB).
//!
//! Milliseconds alone do not bound that memory: the frames held grow with
//! the frame rate and each with the picture's size, up to 8 GB for half a
//! second of the largest program the encoder takes (7680x4320 at 120
//! frames a second), which no machine this runs on has to spare in the
//! middle of a show. So the pictures held may take [`HELD_PICTURES_BYTES`]
//! at most, and a table that asks for more is refused when it is loaded,
//! in words that say what to change, rather than found out by the memory
//! running out.

use std::path::PathBuf;

use ac_output::{AudioFormat, Encoder, OutputConfig};
use serde::{Deserialize, Serialize};

use crate::output::delay::Offset;

/// The recording path checked when the table names no destination: any
/// valid one, since only the other values are in question then.
const STAND_IN_RECORDING: &str = "program.mp4";

/// The audio format checked with, a valid one, so the encoder's check
/// covers `audio_bitrate_kbps`; a session's real format comes from its
/// source when the output starts.
const STAND_IN_AUDIO: AudioFormat = AudioFormat {
    sample_rate: 48_000,
    channels: 2,
};

/// The sound offsets a studio may ask for, in milliseconds: the sound up
/// to two seconds later than the picture (a camera that arrives over a
/// network), or the picture up to half a second later than the sound; see
/// the module docs.
pub const AUDIO_DELAY_MS: std::ops::RangeInclusive<i32> = -500..=2000;

/// Most memory the pictures held back for a negative sound offset may
/// take, in bytes: one gibibyte, which half a second of a 4K program at 60
/// frames a second stays within (949 MiB); see the module docs.
pub const HELD_PICTURES_BYTES: u64 = 1 << 30;

/// Which H.264 encoder to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncoderSetting {
    /// VideoToolbox on macOS when it can encode here, otherwise libx264.
    #[default]
    Auto,
    /// The x264 software encoder.
    Libx264,
    /// Apple's hardware encoder.
    Videotoolbox,
}

impl From<EncoderSetting> for Encoder {
    fn from(e: EncoderSetting) -> Self {
        match e {
            EncoderSetting::Auto => Encoder::Auto,
            EncoderSetting::Libx264 => Encoder::Libx264,
            EncoderSetting::Videotoolbox => Encoder::VideoToolbox,
        }
    }
}

/// Program picture, encoder and default destinations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputSettings {
    /// Program width in pixels; even, `16..=7680`.
    pub width: u32,
    /// Program height in pixels; even, `16..=4320`.
    pub height: u32,
    /// Program frames per second, `1..=120`; also the master clock rate.
    pub fps: u32,
    /// Video bitrate in kbit/s, `100..=100000`.
    pub video_bitrate_kbps: u32,
    /// Seconds between keyframes, `1..=10`; 2 suits RTMP ingest.
    pub keyframe_seconds: u32,
    /// H.264 encoder.
    pub encoder: EncoderSetting,
    /// ffmpeg executable. Defaults to the one file sources decode with:
    /// `AC_FFMPEG`, else `ffmpeg` on `PATH` (on macOS also Homebrew's
    /// directories), so one setting serves both. Unlike the config's file
    /// paths, it is run as given: a bare name is looked up on `PATH` and a
    /// relative path is taken from the working folder, not the config's.
    pub ffmpeg: PathBuf,
    /// Default RTMP URL (with stream key) for `StartOutput`; `rtmp://` or
    /// `rtmps://`. Empty means none.
    pub rtmp_url: Option<String>,
    /// Default recording path for `StartOutput`. Empty means none. A file
    /// that exists is never overwritten: the recording then goes to the
    /// next free name beside it (`show-2.mp4`), and its folder is made if
    /// it is missing. Like `ffmpeg` and unlike the config's other paths, a
    /// relative one is taken from the working folder, as a path typed at
    /// Start Output is.
    pub record_path: Option<PathBuf>,
    /// Source (its embedded audio, mixed to stereo as it is decoded) or
    /// audio input (picked to stereo) whose audio becomes program audio
    /// (see [`crate::program_audio`]); silent when unset.
    pub audio_source: Option<String>,
    /// AAC bitrate in kbit/s, `32..=512`.
    pub audio_bitrate_kbps: u32,
    /// How much later than the picture the program's sound is put, in
    /// milliseconds, within [`AUDIO_DELAY_MS`]; a negative value puts the
    /// picture later instead. For a soundboard that is heard before the
    /// cameras show the same moment, or the other way round. It takes
    /// effect when the output starts ([`crate::output::delay`]).
    pub audio_delay_ms: i32,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30,
            video_bitrate_kbps: 6000,
            keyframe_seconds: 2,
            encoder: EncoderSetting::Auto,
            ffmpeg: ac_sources::FfmpegTools::from_env().ffmpeg,
            rtmp_url: None,
            record_path: None,
            audio_source: None,
            audio_bitrate_kbps: 160,
            audio_delay_ms: 0,
        }
    }
}

impl OutputSettings {
    /// Checks every value with the encoder's own ranges, as a start would,
    /// failing on the first of [`Self::problems`].
    pub fn validate(&self) -> Result<(), String> {
        self.problems().into_iter().next().map_or(Ok(()), Err)
    }

    /// Every value the encoder would refuse (see the module docs), each
    /// message naming its key; empty when the table is fine.
    pub fn problems(&self) -> Vec<String> {
        let rtmp_url = self.rtmp_url.clone().filter(|u| !u.trim().is_empty());
        let record_path = self
            .record_path
            .clone()
            .filter(|p| !p.as_os_str().is_empty());
        let record_path = match (&rtmp_url, record_path) {
            (None, None) => Some(PathBuf::from(STAND_IN_RECORDING)),
            (_, path) => path,
        };
        let mut problems: Vec<String> = self
            .to_output_config(rtmp_url, record_path, Some(STAND_IN_AUDIO))
            .problems()
            .into_iter()
            .map(|p| format!("output: {p}"))
            .collect();
        if !AUDIO_DELAY_MS.contains(&self.audio_delay_ms) {
            problems.push(format!(
                "output: audio_delay_ms = {} is outside {}..={}",
                self.audio_delay_ms,
                AUDIO_DELAY_MS.start(),
                AUDIO_DELAY_MS.end()
            ));
        } else if self.held_picture_bytes() > HELD_PICTURES_BYTES {
            problems.push(format!(
                "output: audio_delay_ms = {} holds {} pictures of {}x{} back, {} MB of memory \
                 (at most {} MB): set a shorter delay, a smaller picture or a lower frame rate",
                self.audio_delay_ms,
                self.held_pictures(),
                self.width,
                self.height,
                self.held_picture_bytes() >> 20,
                HELD_PICTURES_BYTES >> 20
            ));
        }
        problems
    }

    /// The program frames a session holds back for the sound offset: none
    /// for an offset that holds the sound. The sound's rate decides only
    /// the sound's share ([`Offset::of`]).
    pub fn held_pictures(&self) -> u32 {
        Offset::of(self.audio_delay_ms, self.fps, STAND_IN_AUDIO.sample_rate).frames
    }

    /// The memory the pictures held back for the sound offset take, in
    /// bytes: [`Self::held_pictures`] whole RGBA program frames.
    pub fn held_picture_bytes(&self) -> u64 {
        u64::from(self.held_pictures())
            .saturating_mul(u64::from(self.width))
            .saturating_mul(u64::from(self.height))
            .saturating_mul(4)
    }

    /// The encoder config for one output session.
    pub fn to_output_config(
        &self,
        rtmp_url: Option<String>,
        record_path: Option<PathBuf>,
        audio: Option<AudioFormat>,
    ) -> OutputConfig {
        OutputConfig {
            ffmpeg: self.ffmpeg.clone(),
            width: self.width,
            height: self.height,
            fps: self.fps,
            video_bitrate_kbps: self.video_bitrate_kbps,
            keyframe_seconds: self.keyframe_seconds,
            encoder: self.encoder.into(),
            rtmp_url,
            record_path,
            audio,
            audio_bitrate_kbps: self.audio_bitrate_kbps,
        }
    }
}

#[cfg(test)]
mod tests;
