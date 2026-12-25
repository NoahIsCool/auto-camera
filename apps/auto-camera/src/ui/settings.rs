//! The Settings panel: where program sound comes from, which detector finds
//! the subjects, and how the program is encoded and where it goes, chosen in
//! the window instead of in the studio file.
//!
//! # Theory
//!
//! The panel is a form over [`crate::setup`], like the source picker
//! ([`super::picker`]): it opens on what the studio file reads now
//! ([`crate::setup::current_settings`]), lets the operator change it, and
//! returns the [`Settings`] when they press Apply. Writing the file and
//! restarting the studio are the shell's job ([`super::shell`]); the panel
//! never writes anything.
//!
//! It has three tabs, each a form of its own that knows the value it opened
//! on: [`sound`] (the video's own sound, an audio device picked from the
//! list macOS reports, an audio file, or none; under it [`delay`], how
//! much later than the picture the sound is put), [`detector`] (off, OWLv2 or
//! SAM 3.1, each greyed with the reason when this machine cannot run it,
//! and whether OWLv2 also looks closer for small or far-away subjects)
//! and [`output`] (picture size, frame rate, bitrate, encoder, and the
//! stream address and recording file to remember). What the machine has is
//! handed in as the panel opens ([`Facts`]), except the audio devices,
//! whose listing asks the audio system and so runs on a thread of its own
//! (`ac-list-audio`) while the form polls for its answer.
//!
//! # Invariants
//!
//! * Apply is offered only for settings every tab vouches for and that
//!   differ from the studio file's; otherwise the footer says why not.
//! * A tab the operator did not touch gives back exactly the value it
//!   opened on, whatever the machine has now (an unplugged soundboard, an
//!   audio file that is gone), so it is not rewritten and never stands in
//!   the way of a change on another tab.
//! * The stream address holds the stream key: its field is drawn masked,
//!   as the Output panel's is, and no message names it.
//! * No label tells the operator to edit a file.
//! * The form is [`Panel::edited`] exactly while it holds something other
//!   than what the studio file reads: what leaving it would lose.

mod delay;
mod detector;
mod output;
mod sound;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::Duration;

use eframe::egui::{self, RichText, Ui};

use super::theme;
use crate::setup::{AudioDevices, Detectors, Settings};

/// What the operator answered.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Leave the studio as it is.
    Cancel,
    /// Write these settings and restart the studio.
    Apply(Settings),
}

/// Which part of the settings the panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Where program sound comes from.
    Sound,
    /// Which detector finds the subjects.
    Detector,
    /// The program's picture, encoder and destinations.
    Output,
}

impl Tab {
    /// The tab's name, on its button and before a reason it gives.
    pub fn name(self) -> &'static str {
        match self {
            Tab::Sound => "Sound",
            Tab::Detector => "Detector",
            Tab::Output => "Output",
        }
    }
}

/// Lists the audio input devices (blocking);
/// [`crate::setup::list_audio_devices`] in the app, a canned list in tests.
pub type Lister = fn() -> AudioDevices;

/// What the panel is told about the studio and the machine as it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// Whether each detector can run here ([`crate::setup::detectors`]).
    pub detectors: Detectors,
    /// Whether the studio plays a video file, whose own sound can be the
    /// program's.
    pub video: bool,
}

/// The Settings panel's form; see the module docs.
#[derive(Debug)]
pub struct Panel {
    /// The part shown.
    pub tab: Tab,
    /// The Sound tab.
    pub sound: sound::Form,
    /// The Sound tab's delay.
    pub delay: delay::Form,
    /// The Detector tab.
    pub detector: detector::Form,
    /// The Output tab.
    pub output: output::Form,
    /// What the studio file reads now.
    stored: Settings,
    /// Why the last Apply did not work (set by the shell).
    error: Option<String>,
    /// Whether Cancel is offered (a studio is running behind the form).
    cancellable: bool,
    /// The studio file, as shown.
    target: String,
}

/// Width of the panel's card, the source picker's.
pub const WIDTH: f32 = super::picker::WIDTH;
/// The primary button's label.
pub const APPLY: &str = "Apply";
/// The Cancel button's label.
pub const CANCEL: &str = "Cancel";
/// Why Apply is off while the form holds what the studio file reads.
pub const UNCHANGED: &str = "Nothing has changed.";

impl Panel {
    /// A form for the studio file `target`, opened on `now`, what it reads,
    /// given the `facts` about the machine and listing audio devices with
    /// `lister`.
    pub fn new(target: &Path, now: Settings, facts: Facts, lister: Lister) -> Self {
        Self {
            tab: Tab::Sound,
            sound: sound::Form::new(&now.sound, facts.video, lister),
            delay: delay::Form::new(now.sound_delay_ms),
            detector: detector::Form::new(now.detector, now.look_closer, facts.detectors),
            output: output::Form::new(&now.output),
            stored: now,
            error: None,
            cancellable: true,
            target: target.display().to_string(),
        }
    }

    /// Shows why the last Apply did not work; Cancel stays only while a
    /// studio still `running` behind the form.
    pub fn fail(&mut self, error: String, running: bool) {
        self.error = Some(error);
        self.cancellable = running;
    }

    /// The settings the form holds, or why they cannot be applied: the
    /// first tab's reason, named after its tab unless that tab is shown, or
    /// [`UNCHANGED`].
    pub fn settings(&self) -> Result<Settings, String> {
        let named = |tab: Tab, why: String| {
            if tab == self.tab {
                why
            } else {
                format!("{}: {why}", tab.name())
            }
        };
        let settings = Settings {
            sound: self.sound.value().map_err(|e| named(Tab::Sound, e))?,
            sound_delay_ms: self.delay.value(),
            detector: self.detector.value().map_err(|e| named(Tab::Detector, e))?,
            look_closer: self.detector.look_closer(),
            output: self.output.value().map_err(|e| named(Tab::Output, e))?,
        };
        if settings == self.stored {
            return Err(UNCHANGED.into());
        }
        Ok(settings)
    }

    /// Whether the form holds something the studio file does not: settings
    /// that could be applied, or a field that cannot be applied as it
    /// stands. This is what the operator would lose by leaving the form, so
    /// the shell does not take a click beside it or Escape as Cancel while
    /// it is so.
    pub fn edited(&self) -> bool {
        self.settings().err().as_deref() != Some(UNCHANGED)
    }

    /// Whether the audio device listing is still running.
    pub fn listing(&self) -> bool {
        self.sound.listing()
    }

    /// Draws the form into `ui` and returns the operator's answer, if they
    /// gave one this frame.
    pub fn show(&mut self, ui: &mut Ui) -> Option<Action> {
        self.sound.poll();
        if self.listing() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let dropped = ui
            .ctx()
            .input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(path) = dropped {
            self.tab = Tab::Sound;
            self.sound.take_file(&path);
            self.error = None;
        }
        ui.set_width(WIDTH);
        ui.label(theme::caps(ui, "Settings"));
        ui.add_space(2.0);
        ui.label(
            theme::semibold(ui, "Sound, detector and output", theme::LARGE)
                .color(theme::TEXT_STRONG),
        );
        ui.label(
            RichText::new(format!(
                "Saved to {}. Apply restarts the studio; your prompts and switching choices \
                 are kept.",
                self.target
            ))
            .color(theme::TEXT_WEAK)
            .size(theme::SMALL),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            for tab in [Tab::Sound, Tab::Detector, Tab::Output] {
                ui.selectable_value(&mut self.tab, tab, tab.name());
            }
        });
        ui.add_space(8.0);
        match self.tab {
            Tab::Sound => {
                self.sound.show(ui);
                self.delay.show(ui, self.sound.kind != sound::Kind::Silent);
            }
            Tab::Detector => self.detector.show(ui),
            Tab::Output => self.output.show(ui),
        }
        ui.add_space(10.0);
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(theme::RED_TEXT));
            ui.add_space(6.0);
        }
        self.footer(ui)
    }

    /// The footer: Apply, Cancel, and why Apply is off.
    fn footer(&mut self, ui: &mut Ui) -> Option<Action> {
        let ready = self.settings();
        let mut action = None;
        let footer = egui::vec2(ui.available_width(), 28.0);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(footer, right, |ui| {
            let apply = ui
                .add_enabled(ready.is_ok(), theme::primary(ui, APPLY))
                .on_hover_text("Save these settings and restart the studio")
                .on_disabled_hover_text(ready.as_ref().err().cloned().unwrap_or_default());
            if apply.clicked()
                && let Ok(settings) = &ready
            {
                action = Some(Action::Apply(settings.clone()));
            }
            if self.cancellable && ui.button(CANCEL).clicked() {
                action = Some(Action::Cancel);
            }
            if let Err(why) = &ready {
                ui.label(
                    RichText::new(why)
                        .color(theme::TEXT_WEAK)
                        .size(theme::SMALL),
                );
            }
        });
        action
    }
}

/// A line of small, weak text under a control: what the choice means.
fn hint(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .color(theme::TEXT_WEAK)
            .size(theme::SMALL),
    );
}

/// The reason a greyed choice cannot be made, in small text under it,
/// indented to line up with the choice's label.
fn reason(ui: &mut Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add_space(24.0);
        ui.label(
            RichText::new(text)
                .color(theme::TEXT_WEAK)
                .size(theme::SMALL),
        );
    });
}
