//! What the Settings panel edits: where program sound comes from, which
//! detector finds the subjects, and how the program is encoded and where it
//! goes.
//!
//! # Theory
//!
//! These are the choices an operator must be able to make without opening
//! the studio file: plugging in the soundboard, turning a detector on,
//! storing the stream address. [`Settings`] is their value, read from the
//! studio file's text ([`super::current_settings`]) and written back into
//! it ([`super::settings_text`]) by the same document edit the source
//! picker uses, so everything else in the file is kept. The types hold what
//! the operator chose, not how the file spells it: a device is its CoreAudio
//! UID with the name shown for it, a detector is one of the kinds the
//! installer sets up, and an empty destination means none.
//!
//! OWLv2 has one switch of its own, [`Settings::look_closer`]: whether each
//! of its passes also searches enlarged parts of a wide picture, which finds
//! people far from the camera and small objects and takes about three times
//! as long (`ac_vision::owl::tiles`; `tiles` in the studio's `[detector]`).
//! It is on unless the studio file turns it off.
//!
//! Sound and picture reach the program by different roads, and a camera's
//! is the longer one, so a clap is often heard in the stream before it is
//! seen. [`Settings::sound_delay_ms`] is the operator's correction: how
//! much later than the picture the sound is put (below zero, the picture
//! later than the sound), `audio_delay_ms` in the studio's `[output]`.
//!
//! What can be chosen depends on the machine, and the panel must say why a
//! choice is greyed instead of failing after Apply: [`Detectors`] holds, for
//! each detector, whether it can run here ([`super::detectors`]), and
//! [`AudioDevices`] is the list of audio inputs macOS reports or why there
//! is none ([`super::list_audio_devices`]).
//!
//! # Invariants
//!
//! * A value read from a studio file and written back unchanged leaves the
//!   file's text byte for byte: only a section whose value differs from the
//!   file's is written.
//! * A [`Device`] is identified by its UID alone; its name is for showing.
//! * [`Settings::look_closer`] is `true` whenever the detector is not OWLv2:
//!   a detector without the switch has one value for it, so it never counts
//!   as a change.
//! * Every reason in [`Detectors`] and [`Unlisted`] is a sentence for the
//!   operator, in plain words, that never asks them to edit a file.
//! * The stream address ends in the stream key, a password: an [`Output`]
//!   printed with `Debug` shows only that it has one ([`hidden`]).

use std::ops::RangeInclusive;
use std::path::PathBuf;

use ac_engine::EncoderSetting;
use ac_sources::AudioDevice;

/// Everything the Settings panel edits; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Where program sound comes from.
    pub sound: Sound,
    /// How many milliseconds later than the picture the program's sound is
    /// put, within [`SOUND_DELAYS`]; below zero the picture is put later
    /// instead.
    pub sound_delay_ms: i32,
    /// Which detector finds the subjects.
    pub detector: Detector,
    /// Whether OWLv2 also looks closer, at enlarged parts of a wide picture,
    /// for small or far-away subjects (slower). Only OWLv2 has the switch:
    /// with any other detector this is `true` (see the module docs).
    pub look_closer: bool,
    /// The program's picture, encoder and destinations.
    pub output: Output,
}

/// Where program sound comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    /// The video file's own sound track.
    Video,
    /// An audio input device: the soundboard's interface, or a microphone.
    Device(Device),
    /// An audio file played as a live feed (absolute, or as the studio file
    /// writes it read against the studio's folder).
    File(PathBuf),
    /// No program sound.
    Silent,
}

/// An audio input device as a studio names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Its CoreAudio UID, which stays the same when it is replugged.
    pub uid: String,
    /// The name shown for it.
    pub name: String,
    /// The channels that become left and right, counted from 1 as a board
    /// labels them; `None` for the device's first two (a mono device's one
    /// on both sides).
    pub channels: Option<(u16, u16)>,
}

/// Which detector finds the subjects the prompts describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detector {
    /// None: only the wide shots exist.
    Off,
    /// OWLv2, in this process: fast, finds people and objects.
    Owl,
    /// SAM 3.1, in a process of its own: slower, understands longer
    /// descriptions.
    Sam,
    /// The test pattern's own detector, which only a studio of test
    /// patterns has; the panel shows it when the studio has it and never
    /// offers it otherwise.
    Synthetic,
}

/// The program's picture, encoder and destinations.
#[derive(Clone, PartialEq, Eq)]
pub struct Output {
    /// Picture width in pixels.
    pub width: u32,
    /// Picture height in pixels.
    pub height: u32,
    /// Frames per second.
    pub fps: u32,
    /// Video bitrate in kbit/s.
    pub video_bitrate_kbps: u32,
    /// The H.264 encoder.
    pub encoder: EncoderSetting,
    /// The stream address with its stream key (`rtmp://` or `rtmps://`);
    /// empty for none.
    pub stream: String,
    /// The recording file; empty for none.
    pub recording: String,
}

impl std::fmt::Debug for Output {
    /// Like a derived `Debug`, but without the stream address, which ends
    /// in the stream key: no log line or failed assertion may show it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Output")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("fps", &self.fps)
            .field("video_bitrate_kbps", &self.video_bitrate_kbps)
            .field("encoder", &self.encoder)
            .field("stream", &hidden(&self.stream))
            .field("recording", &self.recording)
            .finish()
    }
}

/// What a `Debug` shows in place of a stream address: that there is one,
/// never what it is. Anything typed where an address goes may be a stream
/// key, so nothing of it is shown, address or not.
pub fn hidden(stream: &str) -> &'static str {
    if stream.trim().is_empty() {
        ""
    } else {
        "<hidden>"
    }
}

/// The sound delays the engine takes, in milliseconds
/// ([`ac_engine::AUDIO_DELAY_MS`]).
pub const SOUND_DELAYS: RangeInclusive<i32> = ac_engine::AUDIO_DELAY_MS;

/// The picture sizes the panel offers, the example studios' own first.
pub const SIZES: [(u32, u32); 2] = [(1280, 720), (1920, 1080)];

/// The frame rates the panel offers.
pub const RATES: [u32; 5] = [24, 25, 30, 50, 60];

/// The video bitrates the encoder takes, in kbit/s.
pub const BITRATES: RangeInclusive<u32> = 100..=100_000;

/// Whether each detector the panel offers can run on this machine: `Err`
/// with the reason, in plain words, when it cannot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detectors {
    /// OWLv2.
    pub owl: Result<(), String>,
    /// SAM 3.1.
    pub sam: Result<(), String>,
}

impl Detectors {
    /// Whether `detector` can run here, with the reason when it cannot; a
    /// detector that needs nothing always can.
    pub fn of(&self, detector: Detector) -> Result<(), &str> {
        match detector {
            Detector::Owl => self.owl.as_ref().map_err(String::as_str).copied(),
            Detector::Sam => self.sam.as_ref().map_err(String::as_str).copied(),
            Detector::Off | Detector::Synthetic => Ok(()),
        }
    }
}

/// Why the audio input devices cannot be listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unlisted {
    /// This copy of the app cannot open audio devices at all (it is not a
    /// Mac build with audio device support).
    Unsupported,
    /// macOS did not answer; its reason.
    Failed(String),
}

/// The audio input devices connected now, or why there is no list.
pub type AudioDevices = Result<Vec<AudioDevice>, Unlisted>;
