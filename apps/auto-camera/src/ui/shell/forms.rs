//! The two forms that change a studio, the source picker and the Settings
//! panel: opened from the console's header or from the trouble card, drawn
//! over the console or alone, and closed. The form that marks areas to
//! ignore is drawn and left here as they are; what opens it and what its
//! Apply does is in [`super::marking`].
//!
//! # Theory
//!
//! Applying either form restarts the studio ([`super::restart`]), and a
//! restart ends the stream and the recording. The header draws its Sources
//! and Settings buttons off while the output is live, but a button drawn
//! off is no guard: the press is decided on the snapshot one frame drew,
//! and between the press and the Apply the operator may take minutes. An
//! output whose start was still on its way to the engine, or that failed
//! and is waiting to start again by itself, is live before the restart
//! comes.
//!
//! So the question is asked where the action is, with the close guard's
//! own predicate ([`crate::ui::close_guard::output_live`], which counts an
//! output that waits to start again): when a press is about to open a form
//! ([`Shell::pressed`]), and when a change is about to be applied
//! ([`super::restart::apply`], before the engine is asked for its show and
//! again once it has answered). Each refusal says in one sentence why
//! nothing happened: in the status bar for a press, in the form for an
//! Apply.
//!
//! # Leaving a form
//!
//! Over a running studio a form is a modal ([`super::card`]), and a modal
//! is dismissed by a click beside it or by Escape. That is right for a
//! form that was only looked at, and wrong for one the operator has
//! changed: a click that misses the form by a little, or an Escape meant
//! for a text field, would throw away what they set without a word. So a
//! dismissal counts as Cancel only while the form holds nothing unsaved
//! ([`Shell::forms`]); once it does ([`Panel::edited`],
//! [`Picker::edited`], [`areas::AreasForm::edited`]), a click beside it
//! and Escape do nothing, and the form's own Cancel is the one way to
//! give the changes up.
//!
//! # Invariants
//!
//! * Neither of the two forms that restart the studio opens over one
//!   whose output is live, and no change of theirs is applied to one.
//! * At most one form is open: a press that comes while one is open is
//!   dropped.
//! * A click beside a form or Escape never closes a form that holds
//!   unsaved changes: its own buttons do.

use ac_core::{Rect, SourceId};
use eframe::egui;

use super::Shell;
use super::card::{caution, dialog};
use crate::setup::{self, Change};
use crate::ui::areas;
use crate::ui::picker::{self, Picker};
use crate::ui::settings::{self, Panel};

/// Why a press on Sources opened nothing: the output is live.
pub(super) const SOURCES_HELD: &str = "Sources did not open, because the output is live and \
                                       changing the sources restarts the studio.";

/// Why a press on Settings opened nothing: the output is live.
pub(super) const SETTINGS_HELD: &str = "Settings did not open, because the output is live and \
                                        changing the settings restarts the studio.";

/// What a form answered, whichever form it was.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Answer {
    /// Leave the studio as it is.
    Cancel,
    /// Write this change and restart the studio.
    Apply(Change),
    /// Put these areas to ignore to use and keep them, which restarts
    /// nothing ([`super::marking`]).
    Mark(Vec<(SourceId, Vec<Rect>)>),
}

impl Shell {
    /// A picker on the studio file: on what it reads now, or empty when
    /// `fresh` (a new studio is being made in its place); none for a
    /// studio whose file the window cannot change. It has a Cancel when
    /// there is something to go back to: a running studio, or the trouble
    /// card.
    pub(super) fn new_picker(&self, fresh: bool) -> Option<Picker> {
        let path = self.file.as_ref().ok()?;
        let now = match std::fs::read_to_string(path) {
            Ok(text) if !fresh => setup::current(&text),
            _ => setup::Current::default(),
        };
        Some(Picker::new(
            path,
            &setup::folder(path),
            now,
            self.studio.is_some() || self.trouble.is_some(),
            self.setup.lister,
        ))
    }

    /// A Settings panel on what the studio file reads now and what this
    /// machine has; the error says why the file cannot be read or changed.
    pub(super) fn new_settings(&self) -> Result<Panel, String> {
        let path = self.file.clone()?;
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let dir = setup::absolute(&setup::folder(&path));
        let facts = settings::Facts {
            detectors: setup::detectors(&text, &path),
            video: setup::current(&text).file.is_some(),
        };
        let now = setup::current_settings(&text, &dir);
        Ok(Panel::new(&path, now, facts, self.setup.audio))
    }

    /// Whether the running studio's output is live, as the engine's newest
    /// snapshot tells it: what stands in the way of a form and of a
    /// restart (module docs).
    pub(super) fn live(&self) -> bool {
        self.studio.as_ref().is_some_and(|s| s.app.output_live())
    }

    /// Opens the form the console's header was pressed for (`sources`, or
    /// else `settings`), unless one is open, in which case the press was
    /// not for the console, or the output is live, in which case the
    /// status bar says why nothing opened (module docs).
    pub(super) fn pressed(&mut self, sources: bool, settings: bool, ctx: &egui::Context) {
        let form = self.picker.is_some() || self.settings.is_some() || self.areas.is_some();
        if form || !(sources || settings) {
            return;
        }
        if self.live() {
            let held = if sources { SOURCES_HELD } else { SETTINGS_HELD };
            return self.report(held, ctx);
        }
        if sources {
            self.picker = self.new_picker(false);
            return;
        }
        match self.new_settings() {
            Ok(panel) => self.settings = Some(panel),
            Err(e) => self.report(&format!("Settings cannot open: {e}"), ctx),
        }
    }

    /// Draws the open form, if any, and returns what the operator answered
    /// in it this frame.
    pub(super) fn forms(&mut self, ui: &mut egui::Ui) -> Option<Answer> {
        let over = self.studio.is_some();
        if let Some(picker) = &mut self.picker {
            let first = !over && self.trouble.is_none();
            let lost = self.setup.lost.as_deref().filter(|_| first);
            let (action, closed) = dialog(ui, "source-picker", over, |ui| {
                if let Some(lost) = lost {
                    caution(ui, lost, picker::WIDTH);
                }
                picker.show(ui)
            });
            match action {
                Some(picker::Action::Apply(choice)) => Some(Answer::Apply(Change::Sources(choice))),
                Some(picker::Action::Cancel) => Some(Answer::Cancel),
                // Dismissed: Cancel only for a form with nothing unsaved.
                None => (closed && !picker.edited()).then_some(Answer::Cancel),
            }
        } else if let Some(panel) = &mut self.settings {
            let (action, closed) = dialog(ui, "settings-panel", over, |ui| panel.show(ui));
            match action {
                Some(settings::Action::Apply(new)) => Some(Answer::Apply(Change::Settings(new))),
                Some(settings::Action::Cancel) => Some(Answer::Cancel),
                // Dismissed: Cancel only for a form with nothing unsaved.
                None => (closed && !panel.edited()).then_some(Answer::Cancel),
            }
        } else if let Some(form) = &mut self.areas {
            // Drawn over the studio's newest snapshot; a studio that went
            // from under the form takes the form with it.
            let Some(snap) = self.studio.as_ref().map(|s| s.app.snapshot()) else {
                return Some(Answer::Cancel);
            };
            let (action, closed) = dialog(ui, "areas-form", true, |ui| form.show(ui, &snap));
            match action {
                Some(areas::Action::Apply(lists)) => Some(Answer::Mark(lists)),
                Some(areas::Action::Cancel) => Some(Answer::Cancel),
                // Dismissed: Cancel only for a form with nothing unsaved.
                None => (closed && !form.edited()).then_some(Answer::Cancel),
            }
        } else {
            None
        }
    }

    /// Closes whichever form is open.
    pub(super) fn close_forms(&mut self) {
        self.picker = None;
        self.settings = None;
        self.areas = None;
        self.fresh = false;
    }
}
