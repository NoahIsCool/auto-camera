//! The Settings panel's Detector tab: which detector finds the subjects.
//!
//! # Theory
//!
//! A prompt finds someone only when a detector runs. The tab offers the
//! three states an installed Auto Camera has: none (only the wide shots
//! exist), OWLv2 (in the app itself: fast, finds people and objects) and
//! SAM 3.1 (in a process of its own: slower, understands longer
//! descriptions). Whether each can run on this machine was asked as the
//! panel opened ([`crate::setup::detectors`]): one that cannot is greyed,
//! with the reason under it in plain words (this copy was built without
//! it, or its files are not installed and the installer puts them there),
//! so the operator learns it here and not from a studio that does not
//! start.
//!
//! A studio of test patterns has a detector of its own, which only such a
//! studio can use; the tab shows it when the studio has it and never offers
//! it otherwise.
//!
//! OWLv2 sees the whole picture squeezed into a square, so someone far from
//! the camera, or a small thing on the stage, is only a few dots to it and
//! is missed. Under its choice the tab therefore has one switch,
//! [`LOOK_CLOSER`], on unless it was turned off: each search then also
//! goes over enlarged parts of a wide picture
//! (`ac_vision::owl::tiles`), which finds those subjects and takes about
//! three times as long. The switch is OWLv2's alone: it is shown only while
//! OWLv2 is the choice, and the other detectors have nothing like it.
//!
//! # Invariants
//!
//! * The detector the studio has now can always be kept, whatever this
//!   machine can run; a different one is only given when it can run here.
//! * [`Form::look_closer`] is `true` whenever the choice is not OWLv2,
//!   whatever the switch last showed, as the studio file reads for such a
//!   detector: a detector without the switch never differs in it.

use eframe::egui::{self, RichText, Ui};

use crate::setup::{Detector, Detectors};
use crate::ui::theme;

/// The label of the choice of no detector.
pub const OFF: &str = "No detector";
/// The label of OWLv2's choice.
pub const OWL: &str = "OWLv2";
/// The label of SAM 3.1's choice.
pub const SAM: &str = "SAM 3.1";
/// The label of the test pattern's own detector.
pub const SYNTHETIC: &str = "Test pattern";
/// The label of OWLv2's switch for small and distant subjects. The words
/// are the engine's, because its alarms of a slow detector tell the
/// operator to untick the switch by this label
/// ([`ac_engine::alarms::LOOK_CLOSER`]): one constant, so what an alarm
/// says and what Settings shows cannot drift apart.
pub const LOOK_CLOSER: &str = ac_engine::alarms::LOOK_CLOSER;
/// What [`LOOK_CLOSER`] does and costs, under it.
pub const LOOK_CLOSER_HINT: &str = "Also searches enlarged parts of a wide picture, so each \
                                    search takes about three times as long.";

/// The Detector tab's form; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// The detector chosen.
    pub choice: Detector,
    /// What OWLv2's switch shows: whether it also looks closer. It is kept
    /// while another detector is the choice, for when OWLv2 is chosen
    /// again; [`Form::look_closer`] is the value the form gives.
    closer: bool,
    /// The detector the studio file has now.
    stored: Detector,
    /// Whether each detector can run here.
    detectors: Detectors,
}

/// A detector's label and what it does, in a few words.
fn words(detector: Detector) -> (&'static str, &'static str) {
    match detector {
        Detector::Off => (OFF, "Wide shots only: prompts find no one."),
        Detector::Owl => (OWL, "Fast. Finds people and objects."),
        Detector::Sam => (SAM, "Slower. Understands longer descriptions."),
        Detector::Synthetic => (SYNTHETIC, "Finds the test pattern's own figures."),
    }
}

impl Form {
    /// A form opened on `now`, the studio's detector, and on whether it
    /// looks closer (`look_closer`, which is `true` for a detector without
    /// the switch), given which `detectors` can run here.
    pub fn new(now: Detector, look_closer: bool, detectors: Detectors) -> Self {
        Self {
            choice: now,
            closer: look_closer,
            stored: now,
            detectors,
        }
    }

    /// Whether the detector the form holds looks closer for small or
    /// far-away subjects: OWLv2's switch, and `true` for every other
    /// detector (see the module's invariants).
    pub fn look_closer(&self) -> bool {
        self.choice != Detector::Owl || self.closer
    }

    /// Whether `detector` can be chosen, with the reason when it cannot:
    /// the studio's own always can.
    fn offered(&self, detector: Detector) -> Result<(), &str> {
        if detector == self.stored {
            return Ok(());
        }
        self.detectors.of(detector)
    }

    /// The detector the form holds, or why it cannot be applied.
    pub fn value(&self) -> Result<Detector, String> {
        self.offered(self.choice).map_err(str::to_owned)?;
        Ok(self.choice)
    }

    /// The detectors the tab lists: the three an installed app has, and the
    /// test pattern's own when the studio has it.
    fn listed(&self) -> Vec<Detector> {
        let mut listed = vec![Detector::Off, Detector::Owl, Detector::Sam];
        if self.stored == Detector::Synthetic {
            listed.push(Detector::Synthetic);
        }
        listed
    }

    /// Draws the tab into `ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        ui.label(theme::caps(ui, "Subjects are found by"));
        for detector in self.listed() {
            let (label, does) = words(detector);
            let offered = self.offered(detector).map_err(str::to_owned);
            ui.horizontal(|ui| {
                let radio = egui::RadioButton::new(self.choice == detector, label);
                if ui.add_enabled(offered.is_ok(), radio).clicked() {
                    self.choice = detector;
                }
                ui.label(
                    RichText::new(does)
                        .color(theme::TEXT_WEAK)
                        .size(theme::SMALL),
                );
            });
            if let Err(why) = &offered {
                super::reason(ui, why);
            }
            if detector == Detector::Owl && self.choice == Detector::Owl {
                self.show_look_closer(ui);
            }
        }
        ui.add_space(8.0);
        super::hint(
            ui,
            "The detector looks for the people and things your prompts describe.",
        );
    }

    /// OWLv2's switch and what it costs, indented under OWLv2's choice.
    fn show_look_closer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.checkbox(&mut self.closer, LOOK_CLOSER);
                // Indented once more, to line up with the switch's label.
                super::reason(ui, LOOK_CLOSER_HINT);
            });
        });
    }
}
