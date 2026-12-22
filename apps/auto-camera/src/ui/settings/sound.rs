//! The Settings panel's Sound tab: where program sound comes from.
//!
//! # Theory
//!
//! Program sound has one origin, and the tab offers the four there are: the
//! video file's own sound track (when the studio plays a video file), an
//! audio input device (the soundboard's USB interface, a microphone), an
//! audio file played as a live feed, or none. The operator never types a
//! device's identity: the tab lists the input devices macOS reports, each
//! with its channels and rate and the default input marked, and the form
//! keeps the UID of the one they pick. A device with more than two channels
//! (a board sending every channel over USB) needs to know which two carry
//! the main mix, so two boxes pick left and right; a device with one or two
//! needs no question.
//!
//! Listing asks the audio system, which can take a moment while a device
//! wakes up, so it runs on a thread of its own (`ac-list-audio`) and the
//! form polls for its answer; Refresh lists again after a cable is plugged
//! in. A copy of the app that cannot open audio devices says so in the list's
//! place instead of showing an empty list.
//!
//! # Invariants
//!
//! * A form the operator did not touch gives back exactly the sound it
//!   opened on, whether or not its device is connected or its file is still
//!   there: the studio's device stays in the list, marked, while unplugged.
//! * A changed choice is only given when it can work: a device that is in
//!   the list with channels it has, or a path to an existing file.
//! * A path is returned absolute, read against the working folder as one
//!   typed on the command line.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use ac_sources::AudioDevice;
use eframe::egui::{self, RichText, Ui};

use super::{Lister, hint};
use crate::setup::{AudioDevices, Device, Sound, Unlisted, absolute};
use crate::ui::theme;

/// Which kind of program sound the form holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The video file's own sound.
    Video,
    /// An audio input device.
    Device,
    /// An audio file.
    File,
    /// No sound.
    Silent,
}

impl Kind {
    /// The choice's label.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Video => "The video's own sound",
            Kind::Device => "A soundboard or microphone",
            Kind::File => "An audio file",
            Kind::Silent => "No sound",
        }
    }
}

/// The kinds, in the order the tab offers them.
const KINDS: [Kind; 4] = [Kind::Video, Kind::Device, Kind::File, Kind::Silent];

/// Why the video's own sound is greyed in a studio that plays no video
/// file.
pub const NO_VIDEO: &str = "Only a video file has sound of its own, and this studio plays none.";
/// What the list says while the audio inputs are listed.
pub const LOOKING: &str = "Looking for audio inputs…";
/// What the list says in a copy of the app that cannot open audio devices.
pub const UNSUPPORTED: &str = "This copy of Auto Camera was built without audio device support. \
                               Run the installer again to get one that has it.";
/// What the list says when no audio input is connected.
pub const NONE_FOUND: &str = "No audio inputs found. Plug in the soundboard's USB cable and \
                              press Refresh.";
/// What the form asks for while no device is picked.
pub const CHOOSE_DEVICE: &str = "Choose an audio input.";
/// What the form asks for while no file is named.
pub const CHOOSE_FILE: &str = "Choose an audio file.";
/// The audio file field's label.
pub const FILE_FIELD: &str = "Audio file path";
/// The tallest the device list grows before it scrolls, in points.
const LIST_HEIGHT: f32 = 170.0;
/// The extensions the Open panel offers as audio.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const AUDIO_EXTENSIONS: [&str; 8] = ["wav", "aif", "aiff", "caf", "flac", "mp3", "m4a", "aac"];

/// The audio input listing, as far as it has got.
#[derive(Debug)]
enum Listing {
    /// Running on its thread.
    Waiting(Receiver<AudioDevices>),
    /// The input devices connected when it ran.
    Ready(Vec<AudioDevice>),
    /// This copy of the app cannot open audio devices.
    Unsupported,
    /// macOS did not answer; why.
    Failed(String),
}

/// One device the list offers: connected now, or the studio's own while it
/// is not.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    /// Its UID.
    uid: String,
    /// The name shown.
    name: String,
    /// Its input channels, when it is connected.
    channels: Option<u16>,
    /// What the list says beside the name.
    note: String,
}

/// The Sound tab's form; see the module docs.
#[derive(Debug)]
pub struct Form {
    /// The kind of sound chosen.
    pub kind: Kind,
    /// The picked device's UID; empty while none is.
    pub uid: String,
    /// The channels the operator picked for left and right, from 1; `None`
    /// until they do (the studio's own for its device, else the first two).
    pub pick: Option<(u16, u16)>,
    /// The audio file path as typed.
    pub path: String,
    /// The sound the studio file has now.
    stored: Sound,
    /// Whether the studio plays a video file.
    video: bool,
    /// The connected audio inputs.
    listing: Listing,
    /// How they are listed.
    lister: Lister,
}

impl Form {
    /// A form opened on `now`, the studio's sound, in a studio that plays a
    /// `video` file or not, listing audio inputs with `lister`.
    pub fn new(now: &Sound, video: bool, lister: Lister) -> Self {
        let (kind, uid, path) = match now {
            Sound::Video => (Kind::Video, String::new(), String::new()),
            Sound::Device(device) => (Kind::Device, device.uid.clone(), String::new()),
            Sound::File(path) => (Kind::File, String::new(), path.display().to_string()),
            Sound::Silent => (Kind::Silent, String::new(), String::new()),
        };
        Self {
            kind,
            uid,
            pick: None,
            path,
            stored: now.clone(),
            video,
            listing: list(lister),
            lister,
        }
    }

    /// The sound the form holds, or why it cannot be applied yet.
    pub fn value(&self) -> Result<Sound, String> {
        match self.kind {
            Kind::Video if self.video_offered() => Ok(Sound::Video),
            Kind::Video => Err(NO_VIDEO.into()),
            Kind::Device => self.device().map(Sound::Device),
            Kind::File => self.file().map(Sound::File),
            Kind::Silent => Ok(Sound::Silent),
        }
    }

    /// Whether the video's own sound can be chosen: the studio plays a
    /// video file, or already has it.
    fn video_offered(&self) -> bool {
        self.video || self.stored == Sound::Video
    }

    /// The studio's own device, while the picked one is it.
    fn own(&self) -> Option<&Device> {
        match &self.stored {
            Sound::Device(device) if device.uid == self.uid => Some(device),
            _ => None,
        }
    }

    /// The channels shown for left and right: the operator's pick, else the
    /// studio's for its own device, else the first two.
    fn pair(&self) -> (u16, u16) {
        self.pick
            .or(self.own().and_then(|d| d.channels))
            .unwrap_or((1, 2))
    }

    /// The device the form holds, or why it cannot be applied yet.
    fn device(&self) -> Result<Device, String> {
        let row = self.rows().into_iter().find(|r| r.uid == self.uid);
        let Some(row) = row.filter(|_| !self.uid.is_empty()) else {
            return Err(CHOOSE_DEVICE.into());
        };
        let pair = self.pair();
        let own = self.own();
        // Untouched, the studio's device is given back as the file has it.
        if let Some(device) = own
            && (self.pick.is_none() || device.channels == Some(pair))
        {
            return Ok(device.clone());
        }
        let channels = (pair != (1, 2)).then_some(pair);
        if let (Some((left, right)), Some(count)) = (channels, row.channels)
            && (left.max(right) > count || left.min(right) == 0)
        {
            return Err(format!(
                "{} has {}: pick left and right among them.",
                row.name,
                channel_count(count)
            ));
        }
        Ok(Device {
            uid: row.uid,
            name: own.map_or(row.name, |d| d.name.clone()),
            channels,
        })
    }

    /// The audio file the form holds, or why it cannot be applied yet.
    fn file(&self) -> Result<PathBuf, String> {
        let typed = self.path.trim();
        if typed.is_empty() {
            return Err(CHOOSE_FILE.into());
        }
        let path = absolute(Path::new(typed));
        if let Sound::File(stored) = &self.stored
            && *stored == path
        {
            return Ok(stored.clone());
        }
        if !path.is_file() {
            return Err(format!("There is no file at {}.", path.display()));
        }
        Ok(path)
    }

    /// Makes the audio file at `path` (one dropped on the window) the
    /// sound.
    pub fn take_file(&mut self, path: &Path) {
        self.kind = Kind::File;
        self.path = path.display().to_string();
    }

    /// The device rows: connected ones in macOS's order, then the studio's
    /// device when it is not connected.
    fn rows(&self) -> Vec<Row> {
        let connected: &[AudioDevice] = match &self.listing {
            Listing::Ready(devices) => devices,
            _ => &[],
        };
        let mut rows: Vec<Row> = connected
            .iter()
            .map(|device| {
                let mut note = format!(
                    "{} · {}",
                    channel_count(device.input_channels),
                    rate(device.sample_rate)
                );
                if device.default_input {
                    note.push_str(" · default input");
                }
                // Two interfaces of one model share a name: tell them apart.
                if connected.iter().filter(|d| d.name == device.name).count() > 1 {
                    note.push_str(&format!(" · {}", device.uid));
                }
                Row {
                    uid: device.uid.clone(),
                    name: device.name.clone(),
                    channels: Some(device.input_channels),
                    note,
                }
            })
            .collect();
        if let Sound::Device(device) = &self.stored
            && !connected.iter().any(|d| d.uid == device.uid)
        {
            rows.push(Row {
                uid: device.uid.clone(),
                name: device.name.clone(),
                channels: None,
                note: "not connected".into(),
            });
        }
        rows
    }

    /// Collects the listing's answer if it has come.
    pub fn poll(&mut self) {
        if let Listing::Waiting(rx) = &self.listing {
            self.listing = match rx.try_recv() {
                Ok(Ok(devices)) => Listing::Ready(devices),
                Ok(Err(Unlisted::Unsupported)) => Listing::Unsupported,
                Ok(Err(Unlisted::Failed(why))) => Listing::Failed(why),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Listing::Failed("the listing stopped without an answer".into())
                }
            };
        }
    }

    /// Whether the audio input listing is still running.
    pub fn listing(&self) -> bool {
        matches!(self.listing, Listing::Waiting(_))
    }

    /// Draws the tab into `ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        ui.label(theme::caps(ui, "Program sound comes from"));
        for kind in KINDS {
            let offered = kind != Kind::Video || self.video_offered();
            let radio = egui::RadioButton::new(self.kind == kind, kind.label());
            if ui.add_enabled(offered, radio).clicked() {
                self.kind = kind;
            }
            if !offered {
                super::reason(ui, NO_VIDEO);
            }
        }
        ui.add_space(8.0);
        match self.kind {
            Kind::Video => hint(
                ui,
                "The video file's sound track goes out with the program.",
            ),
            Kind::Device => self.device_form(ui),
            Kind::File => self.file_form(ui),
            Kind::Silent => hint(ui, "The program goes out without sound."),
        }
    }

    /// The device part of the tab: the list, Refresh and the channel boxes.
    fn device_form(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(theme::caps(ui, "Audio inputs"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.listing(), egui::Button::new("Refresh"))
                    .on_hover_text("List the audio inputs again, after plugging one in")
                    .clicked()
                {
                    self.listing = list(self.lister);
                }
            });
        });
        let rows = self.rows();
        egui::Frame::new()
            .fill(theme::WELL)
            .corner_radius(theme::RADIUS)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match &self.listing {
                    Listing::Waiting(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(LOOKING);
                        });
                    }
                    Listing::Unsupported => {
                        ui.label(RichText::new(UNSUPPORTED).color(theme::AMBER));
                    }
                    Listing::Failed(why) => {
                        ui.label(
                            RichText::new(format!("macOS did not list the audio inputs: {why}"))
                                .color(theme::RED_TEXT),
                        );
                    }
                    Listing::Ready(_) if rows.is_empty() => {
                        ui.label(RichText::new(NONE_FOUND).color(theme::TEXT_WEAK));
                    }
                    Listing::Ready(_) => {}
                }
                // A Mac with many inputs (virtual ones included) scrolls, so
                // the form keeps its height.
                egui::ScrollArea::vertical()
                    .max_height(LIST_HEIGHT)
                    .show(ui, |ui| {
                        for row in &rows {
                            ui.horizontal(|ui| {
                                if ui.radio(self.uid == row.uid, row.name.as_str()).clicked()
                                    && self.uid != row.uid
                                {
                                    self.uid.clone_from(&row.uid);
                                    self.pick = None;
                                }
                                let color = if row.channels.is_some() {
                                    theme::TEXT_WEAK
                                } else {
                                    theme::AMBER
                                };
                                ui.label(RichText::new(&row.note).size(theme::SMALL).color(color));
                            });
                        }
                    });
            });
        let chosen = rows.iter().find(|r| r.uid == self.uid);
        if let Some(count) = chosen.and_then(|r| r.channels).filter(|n| *n > 2) {
            ui.add_space(6.0);
            let shown = self.pair();
            let (mut left, mut right) = shown;
            ui.horizontal(|ui| {
                ui.label("Left is");
                channel_box(ui, "settings-left", &mut left, count);
                ui.label("Right is");
                channel_box(ui, "settings-right", &mut right, count);
            });
            if (left, right) != shown {
                self.pick = Some((left, right));
            }
            hint(
                ui,
                "The two channels that carry the board's main mix. The same channel on both \
                 sides plays a mono feed on both.",
            );
        } else {
            ui.add_space(6.0);
            hint(
                ui,
                "The soundboard's USB or audio interface is listed here once it is plugged \
                 into the Mac.",
            );
        }
    }

    /// The audio file part of the tab.
    fn file_form(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let browse = browse_button(ui);
            let field = egui::TextEdit::singleline(&mut self.path)
                .hint_text("Path to an audio file")
                .desired_width(ui.available_width());
            ui.add(field).on_hover_text(FILE_FIELD);
            if let Some(path) = browse {
                self.path = path.display().to_string();
            }
        });
        hint(
            ui,
            if cfg!(target_os = "macos") {
                "Choose a file, type its path, or drop it on this window. It plays in a loop \
                 as the program's sound."
            } else {
                "Type the file's path or drop it on this window. It plays in a loop as the \
                 program's sound."
            },
        );
    }
}

/// How many input channels, in words: "1 channel", "18 channels".
fn channel_count(count: u16) -> String {
    if count == 1 {
        "1 channel".into()
    } else {
        format!("{count} channels")
    }
}

/// A sample rate in kHz as an audio person reads it: "48 kHz", "44.1 kHz".
fn rate(hz: u32) -> String {
    if hz.is_multiple_of(1000) {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{:.1} kHz", f64::from(hz) / 1000.0)
    }
}

/// A box that picks one of a device's `count` channels into `channel`.
fn channel_box(ui: &mut Ui, salt: &str, channel: &mut u16, count: u16) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(format!("Channel {channel}"))
        .show_ui(ui, |ui| {
            for n in 1..=count {
                ui.selectable_value(channel, n, format!("Channel {n}"));
            }
        });
}

/// Starts listing audio inputs with `lister` on a thread of its own.
fn list(lister: Lister) -> Listing {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("ac-list-audio".into())
        .spawn(move || {
            let _ = tx.send(lister());
        });
    match spawned {
        Ok(_) => Listing::Waiting(rx),
        Err(e) => Listing::Failed(format!("cannot start the listing: {e}")),
    }
}

/// The Browse button: the Mac's Open panel for an audio file, whose choice
/// it returns. Elsewhere there is no button.
fn browse_button(ui: &mut Ui) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        if ui.button("Choose…").clicked() {
            return rfd::FileDialog::new()
                .set_title("Choose an audio file")
                .add_filter("Audio", &AUDIO_EXTENSIONS)
                .pick_file();
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ui;
        None
    }
}
