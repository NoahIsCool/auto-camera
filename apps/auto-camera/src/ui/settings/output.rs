//! The Settings panel's Output tab: the program's picture, its encoder,
//! and where it is streamed and recorded.
//!
//! # Theory
//!
//! These are the values an operator sets once for a venue: the picture size
//! and frame rate the streaming service asks for, the video bitrate the
//! uplink carries, the encoder, and the two destinations. The size and the
//! rate are offered as the common presets, plus the studio's own when it is
//! another, since a free number field invites sizes no encoder takes.
//!
//! The destinations are the ones the Output panel opens with. Typed there
//! they last for the session; stored here they are in the studio file, so
//! the stream address does not have to be found and pasted before every
//! show. That address ends in the stream key, a password, so its field is
//! masked exactly as the Output panel's is. A recording path may start with
//! `~` for the home folder and is stored absolute, so it means the same
//! wherever the app is started from.
//!
//! # Invariants
//!
//! * An untouched form gives back exactly the output it opened on.
//! * The stream address is drawn masked and left out of the form's `Debug`.
//! * A changed stream address is one the encoder takes
//!   ([`ac_output::config::validate_rtmp_url`]) or empty for none; the
//!   reason it is not never repeats what was typed.
//! * A changed recording path is in a folder that exists and names no file
//!   that does, since recordings are never overwritten.

use std::path::{Path, PathBuf};

use ac_engine::EncoderSetting;
use eframe::egui::{self, RichText, Ui};

use super::hint;
use crate::setup::{BITRATES, Output, RATES, SIZES, hidden};

/// Why a stream address is refused, without repeating it.
pub const STREAM_FORMAT: &str = "The stream address must look like rtmp://server/app/stream-key \
                                 (or rtmps://), without spaces.";
/// The stream address field's label.
pub const STREAM_FIELD: &str = "Stream address with its stream key";
/// The recording file field's label.
pub const RECORD_FIELD: &str = "Recording file path";
/// Room kept for the grid's labels, in points.
const LABELS: f32 = 120.0;

/// The Output tab's form; see the module docs.
#[derive(Clone, PartialEq, Eq)]
pub struct Form {
    /// Picture width and height in pixels.
    pub size: (u32, u32),
    /// Frames per second.
    pub fps: u32,
    /// Video bitrate in kbit/s.
    pub bitrate: u32,
    /// The H.264 encoder.
    pub encoder: EncoderSetting,
    /// The stream address as typed.
    pub stream: String,
    /// The recording file as typed.
    pub recording: String,
    /// The output the studio file has now.
    stored: Output,
}

impl std::fmt::Debug for Form {
    /// Like a derived `Debug`, but without the stream address as typed,
    /// which ends in the stream key ([`hidden`]).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Form")
            .field("size", &self.size)
            .field("fps", &self.fps)
            .field("bitrate", &self.bitrate)
            .field("encoder", &self.encoder)
            .field("stream", &hidden(&self.stream))
            .field("recording", &self.recording)
            .field("stored", &self.stored)
            .finish()
    }
}

/// The encoders, in the order the tab offers them.
const ENCODERS: [EncoderSetting; 3] = [
    EncoderSetting::Auto,
    EncoderSetting::Videotoolbox,
    EncoderSetting::Libx264,
];

/// An encoder's name in plain words.
fn encoder_label(encoder: EncoderSetting) -> &'static str {
    match encoder {
        EncoderSetting::Auto => "Automatic",
        EncoderSetting::Videotoolbox => "Hardware (VideoToolbox)",
        EncoderSetting::Libx264 => "Software (x264)",
    }
}

/// A picture size as the tab names it: "1920×1080 (1080p)".
pub(super) fn size_label((width, height): (u32, u32)) -> String {
    match (width, height) {
        (1920, 1080) => "1920×1080 (1080p)".into(),
        (1280, 720) => "1280×720 (720p)".into(),
        _ => format!("{width}×{height}"),
    }
}

/// `presets` with `own` after them when it is not one of them.
pub(super) fn offered<T: Copy + PartialEq>(presets: &[T], own: T) -> Vec<T> {
    let mut all = presets.to_vec();
    if !all.contains(&own) {
        all.push(own);
    }
    all
}

/// `typed`, a recording path as the operator wrote it, as the studio file
/// stores it: a leading `~` is the `home` folder (when there is one) and a
/// relative path is read against the working folder.
pub(super) fn tidy(typed: &str, home: Option<&Path>) -> PathBuf {
    let path = match (typed.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(typed),
    };
    crate::setup::absolute(&path)
}

/// The operator's home folder, when the environment names one.
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

impl Form {
    /// A form opened on `now`, the studio's output.
    pub fn new(now: &Output) -> Self {
        Self {
            size: (now.width, now.height),
            fps: now.fps,
            bitrate: now.video_bitrate_kbps,
            encoder: now.encoder,
            stream: now.stream.clone(),
            recording: now.recording.clone(),
            stored: now.clone(),
        }
    }

    /// The output the form holds, or why it cannot be applied yet.
    pub fn value(&self) -> Result<Output, String> {
        if !BITRATES.contains(&self.bitrate) && self.bitrate != self.stored.video_bitrate_kbps {
            return Err(format!(
                "The video bitrate must be between {} and {} kbit/s.",
                BITRATES.start(),
                BITRATES.end()
            ));
        }
        Ok(Output {
            width: self.size.0,
            height: self.size.1,
            fps: self.fps,
            video_bitrate_kbps: self.bitrate,
            encoder: self.encoder,
            stream: self.stream_value()?,
            recording: self.recording_value(home().as_deref())?,
        })
    }

    /// The stream address the form holds: the stored one untouched, else
    /// what was typed, trimmed, when the encoder takes it.
    fn stream_value(&self) -> Result<String, String> {
        if self.stream == self.stored.stream {
            return Ok(self.stored.stream.clone());
        }
        let typed = self.stream.trim();
        if !typed.is_empty() && ac_output::config::validate_rtmp_url(typed).is_err() {
            return Err(STREAM_FORMAT.into());
        }
        Ok(typed.to_owned())
    }

    /// The recording file the form holds: the stored one untouched, else
    /// what was typed made a whole path (see [`tidy`], with `home`), when a
    /// recording can be made there.
    fn recording_value(&self, home: Option<&Path>) -> Result<String, String> {
        if self.recording == self.stored.recording {
            return Ok(self.stored.recording.clone());
        }
        let typed = self.recording.trim();
        if typed.is_empty() {
            return Ok(String::new());
        }
        let path = tidy(typed, home);
        if path == Path::new(&self.stored.recording) {
            return Ok(self.stored.recording.clone());
        }
        if let Some(dir) = path.parent()
            && !dir.is_dir()
        {
            return Err(format!(
                "There is no folder {} to record into.",
                dir.display()
            ));
        }
        if path.exists() {
            return Err(format!(
                "{} already exists, and recordings are never overwritten. Give the recording \
                 another name.",
                path.display()
            ));
        }
        match path.to_str() {
            Some(text) => Ok(text.to_owned()),
            None => Err("The recording file's path has characters that cannot be stored.".into()),
        }
    }

    /// Draws the tab into `ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        let width = (ui.available_width() - LABELS).max(160.0);
        let label = |ui: &mut Ui, text: &str| {
            ui.label(RichText::new(text).weak());
        };
        egui::Grid::new("settings-output")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                label(ui, "Picture size");
                egui::ComboBox::from_id_salt("settings-size")
                    .selected_text(size_label(self.size))
                    .show_ui(ui, |ui| {
                        let own = (self.stored.width, self.stored.height);
                        for size in offered(&SIZES, own) {
                            ui.selectable_value(&mut self.size, size, size_label(size));
                        }
                    });
                ui.end_row();
                label(ui, "Frame rate");
                egui::ComboBox::from_id_salt("settings-rate")
                    .selected_text(format!("{} fps", self.fps))
                    .show_ui(ui, |ui| {
                        for fps in offered(&RATES, self.stored.fps) {
                            ui.selectable_value(&mut self.fps, fps, format!("{fps} fps"));
                        }
                    });
                ui.end_row();
                label(ui, "Video bitrate");
                ui.add(
                    egui::DragValue::new(&mut self.bitrate)
                        .range(BITRATES)
                        .speed(50.0)
                        .suffix(" kbit/s"),
                )
                .on_hover_text("How much data the picture may use each second");
                ui.end_row();
                label(ui, "Encoder");
                egui::ComboBox::from_id_salt("settings-encoder")
                    .selected_text(encoder_label(self.encoder))
                    .show_ui(ui, |ui| {
                        for encoder in ENCODERS {
                            ui.selectable_value(&mut self.encoder, encoder, encoder_label(encoder));
                        }
                    });
                ui.end_row();
                label(ui, "Stream to");
                ui.add(
                    egui::TextEdit::singleline(&mut self.stream)
                        .password(true)
                        .hint_text("rtmp://ingest/app/stream-key")
                        .desired_width(width),
                )
                .on_hover_text(STREAM_FIELD);
                ui.end_row();
                label(ui, "Record to");
                ui.add(
                    egui::TextEdit::singleline(&mut self.recording)
                        .hint_text("~/Movies/show.mp4")
                        .desired_width(width),
                )
                .on_hover_text(RECORD_FIELD);
                ui.end_row();
            });
        ui.add_space(6.0);
        hint(
            ui,
            "Automatic uses the Mac's hardware encoder when it works here, and the software one \
             otherwise. The stream address is the one your streaming service gives you, with \
             its stream key; it is hidden because the key is a password. Leave a destination \
             empty to not use it.",
        );
        hint(
            ui,
            "The Output panel starts with these two destinations. Recordings are never \
             overwritten: once the file exists, give the next recording another name there \
             before pressing Start.",
        );
    }
}
