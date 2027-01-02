//! The side panel: a column of cards that scrolls, over the output's
//! controls, which stay.
//!
//! # Theory
//!
//! The side panel holds more than a window shows: the director, the
//! queries, a list of subjects that grows and shrinks with the stage,
//! and the output. Most of it can scroll, but not the output's controls
//! ([`output::controls`]). Start puts the show on air and Stop ends it,
//! and a hand that goes for either must find it where it was. As one
//! more card at the end of the column they were under the fold of the
//! window as it opens as soon as four subjects were listed, and a step
//! further up or down whenever a subject came or went.
//!
//! So the panel has a foot. The controls stand there, under the column,
//! and the column scrolls above them: nothing listed in it can push them
//! out of the window or move them. What the column ends with instead is
//! the output's statistics ([`output::statistics`]), which nobody has to
//! reach in a hurry, and only while they have something to say.
//!
//! The foot is as high as what it holds, which is little (two fields, a
//! button and a line) and grows only by what an output left that ended by
//! itself: its reason, a note, its files. It takes no more than
//! [`FOOT_SHARE`] of the panel, and scrolls within itself past that, so
//! the column keeps room in every window, however a show ended.
//!
//! A panel has to be placed before its content is drawn, so the foot is
//! given the height that its content had on the frame before
//! ([`Console::foot`]) and asks for another frame when that has changed.
//! The one frame on which the content grows therefore scrolls its last
//! lines out, and the next shows all of it. Before the first frame
//! there is nothing to go by but [`FOOT_GUESS`].
//!
//! The panel's width is the operator's: 360 points as the window opens,
//! and from then on what they drag it to. An egui panel is as wide as
//! its contents were on the frame before: what does not wrap widens it,
//! and contents that fill their panel, as these do, then keep it that
//! wide. So every card wraps what it says within the width it is given
//! ([`panels`], [`subjects`]), to the fraction of a point
//! ([`theme::flowing`], [`theme::whole`]): a long prompt or a long name
//! costs the column height, which scrolls, and never the monitors their
//! room.
//!
//! # Invariants
//!
//! * The controls are drawn on every frame, whole, in the same place
//!   whatever the column holds: their place depends on the window and on
//!   their own content alone.
//! * The panel is as wide as it opened or was dragged, whatever it
//!   lists.
//! * Whether the words about the output's end were in sight
//!   ([`Console::end_in_sight`]) is read where they are drawn, so it is
//!   false only when the foot scrolls them out, or a form is open over
//!   the console.

use ac_core::ShotId;
use ac_engine::{EngineCommand, EngineSnapshot};
use eframe::egui::{self, Ui};

use super::Console;
use crate::ui::{areas, output, panels, subjects, theme};

/// The side panel's width as the window opens, in points.
pub(super) const SIDE_WIDTH: f32 = 360.0;
/// The narrowest the operator can drag the side panel.
const SIDE_MIN_WIDTH: f32 = 300.0;
/// The most of the side panel's height that its foot takes; past it the
/// foot scrolls within itself.
pub(super) const FOOT_SHARE: f32 = 0.6;
/// The foot's height on a console's first frame, in points: what the
/// controls of an idle output take.
pub(super) const FOOT_GUESS: f32 = 143.0;

impl Console {
    /// Draws the side panel for `snap`, with `suggested` as the
    /// suggestion the last frame drew, and returns the commands asked
    /// for. Sets whether the output's end was in sight on this frame.
    pub(super) fn side(
        &mut self,
        ui: &mut Ui,
        snap: &EngineSnapshot,
        suggested: Option<&ShotId>,
    ) -> Vec<EngineCommand> {
        let mut commands = Vec::new();
        egui::Panel::right("side")
            .default_size(SIDE_WIDTH)
            .min_size(SIDE_MIN_WIDTH)
            .resizable(true)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                let most = (ui.available_height() * FOOT_SHARE).floor();
                let height = self.foot.unwrap_or(FOOT_GUESS).min(most);
                // The foot first: a panel within the panel, whose line
                // parts it from the column.
                let drawn = egui::Panel::bottom("side-foot")
                    .frame(egui::Frame::new())
                    .exact_size(height)
                    .show(ui, |ui| {
                        let foot = egui::ScrollArea::vertical().id_salt("foot");
                        foot.show(ui, |ui| {
                            let (asked, in_sight) = theme::foot(ui, "Output", |ui| {
                                output::controls(ui, snap, &mut self.output_form, &mut self.guard)
                            });
                            commands.extend(asked);
                            self.end_in_sight = in_sight && !self.blocked;
                        })
                        .content_size
                        .y
                    })
                    .inner;
                if self.foot != Some(drawn) {
                    self.foot = Some(drawn);
                    ui.ctx().request_repaint();
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    commands.extend(theme::section(ui, "Director", |ui| {
                        panels::director(ui, snap, suggested)
                    }));
                    commands.extend(theme::section(ui, "Prompts", |ui| {
                        panels::queries(ui, snap, &mut self.query_form, &self.prompts)
                    }));
                    commands.extend(theme::section_with(
                        ui,
                        "Subjects",
                        |ui| areas::open_button(ui, snap, &mut self.asked),
                        |ui| subjects::show(ui, snap),
                    ));
                    if output::has_statistics(snap) {
                        theme::section(ui, output::STATISTICS, |ui| {
                            output::statistics(ui, snap);
                        });
                    }
                });
            });
        commands
    }
}
