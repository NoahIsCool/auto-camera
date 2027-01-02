//! The Subjects card of the side panel: every subject on a row, with its
//! state and its Pin and Hide buttons.
//!
//! # Theory
//!
//! The side panel is as wide as the operator made it. An egui panel grows
//! to hold what does not wrap, and this one then stays that wide (see
//! [`super::console`]), so rows that are as wide as their texts happen to
//! be take the monitors' room the moment a long name comes up, or a
//! subject goes on air and gets its mark. A grid is such a layout, and
//! its columns also move the buttons of every row when the text of one
//! grows.
//!
//! So a row is laid out within the card's width, in two parts. The
//! buttons are the right part: Pin and Hide stand at the card's right
//! edge on the row's first line, each as wide as the longer of its two
//! labels, so that nothing a row says, and no press that turns Pin into
//! Unpin, moves a button. What the row says is the left part: the
//! subject's name, its state and the mark of a subject on air. It has the
//! width that the buttons leave, less what a row of flowing text keeps
//! free ([`theme::FLOW_RESERVE`]), and wraps within it piece by piece: a
//! state or a mark that has no room beside the name goes under it, whole,
//! and only a name longer than the part itself is broken.
//!
//! While every row has room on one line, the names share a column as wide
//! as the longest, so that the states stand under one another as in a
//! table ([`column()`]). Where one row has not (a narrow panel, a long
//! name, several cameras), the rows give the column up and each is as
//! long as its own name: padding a row that wraps anyway would only wrap
//! more of it.
//!
//! # Invariants
//!
//! * Nothing of a row is drawn past the card's right edge, at any width
//!   of the card that holds the two buttons.
//! * The buttons of every row stand in the same two places along the
//!   card's right edge, whatever the rows say.
//! * Nothing is left out or cut short: what has no room wraps.

use std::sync::Arc;

use ac_core::TrackState;
use ac_engine::{EngineCommand, EngineSnapshot, SubjectView};
use eframe::egui::{self, Align, Layout, RichText, TextStyle, Ui, WidgetText};

use super::text::percent;
use super::theme;

#[cfg(test)]
mod tests;

/// What the card says while no subject is listed.
pub const NONE: &str = "No subjects found yet.";

/// The mark of a subject that has a shot on program or on preview.
pub const ON_AIR: &str = "on air";

/// The padding left and right of a row's button's label, in points: less
/// than a button's elsewhere, so that a row with the mark has room on
/// one line in the side panel as it opens.
const BUTTON_PADDING: f32 = 6.0;

/// The room between two rows, in points.
const ROW_GAP: f32 = 4.0;

/// The room between two lines of one row, in points: less than between
/// two rows, so that a state under its name reads as that name's.
const LINE_GAP: f32 = 2.0;

/// `text` laid out on one line in the font of `style`, as a label or a
/// button draws it.
fn line(ui: &Ui, text: impl Into<WidgetText>, style: TextStyle) -> Arc<egui::Galley> {
    text.into()
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, style)
}

/// The name of subject `s` in the list: its query's and its number, after
/// its camera's in a studio with `several` cameras.
pub fn name(s: &SubjectView, several: bool) -> String {
    let name = format!("{} #{}", s.query.0, s.id.0);
    if several {
        format!("{} · {name}", s.source.0)
    } else {
        name
    }
}

/// The state of subject `s` as the list says it.
fn state(s: &SubjectView) -> RichText {
    match s.state {
        TrackState::Tracking => {
            RichText::new(format!("tracking {}", percent(f64::from(s.confidence)))).weak()
        }
        TrackState::Lost => RichText::new("lost").color(theme::AMBER),
    }
}

/// The mark of a subject on air.
fn mark() -> RichText {
    RichText::new(ON_AIR)
        .size(theme::SMALL)
        .strong()
        .color(theme::RED_TEXT)
}

/// The width of the names' column for rows given as the widths of their
/// name and of what they say after it, in a left part `left` wide with
/// `gap` between two pieces: the longest name's, while every row then has
/// room on one line, and `None` as soon as one has not.
fn column(rows: &[(f32, f32)], left: f32, gap: f32) -> Option<f32> {
    let longest = rows.iter().map(|row| row.0).fold(0.0, f32::max);
    rows.iter()
        .all(|row| longest + gap + row.1 <= left)
        .then_some(longest)
}

/// The widths that a frame lays its rows out by, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Widths {
    /// Of a row's left part: what the buttons leave of the card, less
    /// the reserve of a row of flowing text ([`theme::FLOW_RESERVE`]).
    left: f32,
    /// Of the Pin button, which is also Unpin.
    pin: f32,
    /// Of the Hide button, which is also Show.
    hide: f32,
    /// Of the names' column, while the rows have one ([`column()`]).
    column: Option<f32>,
}

impl Widths {
    /// The widths for the subjects of `snap` in a card as wide as `ui`
    /// has room.
    fn of(ui: &Ui, snap: &EngineSnapshot) -> Self {
        let gap = ui.spacing().item_spacing.x;
        let button = |a: &str, b: &str| {
            let text = |label: &str| line(ui, label, TextStyle::Button).size().x;
            text(a).max(text(b)) + 2.0 * BUTTON_PADDING
        };
        let (pin, hide) = (button("Pin", "Unpin"), button("Hide", "Show"));
        let room = ui.available_width() - pin - hide - 2.0 * gap;
        let left = (room - theme::FLOW_RESERVE).max(0.0);
        let several = snap.sources.len() > 1;
        let rows: Vec<(f32, f32)> = snap
            .subjects
            .iter()
            .map(|s| {
                let mut said = line(ui, state(s), TextStyle::Body).size().x;
                if s.protected {
                    said += gap + line(ui, mark(), TextStyle::Body).size().x;
                }
                let name = line(ui, name(s, several), TextStyle::Body).size().x;
                (name, said)
            })
            .collect();
        Self {
            left,
            pin,
            hide,
            column: column(&rows, left, gap),
        }
    }
}

/// Draws the card for `snap` and returns the commands asked for: a row
/// for every subject, the hidden ones too (so that they can be shown
/// again), or [`NONE`].
pub fn show(ui: &mut Ui, snap: &EngineSnapshot) -> Vec<EngineCommand> {
    let mut commands = Vec::new();
    if snap.subjects.is_empty() {
        ui.label(RichText::new(NONE).weak());
        return commands;
    }
    let widths = Widths::of(ui, snap);
    let several = snap.sources.len() > 1;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        for s in &snap.subjects {
            commands.extend(row(ui, s, several, widths));
        }
    });
    commands
}

/// Draws the row of subject `s` by `widths` and returns the command that
/// a press on one of its buttons asks for.
fn row(ui: &mut Ui, s: &SubjectView, several: bool, widths: Widths) -> Option<EngineCommand> {
    let mut command = None;
    let height = ui.spacing().interact_size.y;
    ui.horizontal_top(|ui| {
        // What the row says, on lines as high as their text and as wide
        // as the left part: a piece that has no room on a line begins the
        // next. The first line is on the middle of the row's height,
        // where the buttons are.
        let text = theme::line_height(ui, &TextStyle::Body);
        let part = egui::vec2(widths.left, height);
        ui.allocate_ui_with_layout(part, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = LINE_GAP;
            ui.add_space(((height - text) / 2.0).max(0.0));
            let lines = Layout::left_to_right(Align::Center).with_main_wrap(true);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), text), lines, |ui| {
                let name = RichText::new(name(s, several)).color(theme::TEXT_STRONG);
                let named = ui.label(name).rect.width();
                if let Some(column) = widths.column {
                    // The states begin under one another, past the
                    // longest name.
                    ui.add_space((column - named).max(0.0));
                }
                ui.label(line(ui, state(s), TextStyle::Body));
                if s.protected {
                    ui.label(line(ui, mark(), TextStyle::Body));
                }
            });
        });
        // The buttons, on the first line at the card's right edge.
        let gap = ui.spacing().item_spacing.x;
        let buttons = widths.pin + gap + widths.hide;
        ui.add_space((ui.available_width() - buttons).max(0.0));
        let on_the_line = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(buttons, height), on_the_line, |ui| {
            ui.spacing_mut().button_padding.x = BUTTON_PADDING;
            let button = |label: &'static str, width: f32| {
                egui::Button::new(label)
                    .small()
                    .min_size(egui::vec2(width, 0.0))
            };
            let pin = if s.pinned { "Unpin" } else { "Pin" };
            if ui.add(button(pin, widths.pin)).clicked() {
                command = Some(EngineCommand::Pin {
                    source: s.source.clone(),
                    subject: s.id,
                    pinned: !s.pinned,
                });
            }
            let hide = if s.hidden { "Show" } else { "Hide" };
            if ui.add(button(hide, widths.hide)).clicked() {
                command = Some(EngineCommand::Hide {
                    source: s.source.clone(),
                    subject: s.id,
                    hidden: !s.hidden,
                });
            }
        });
    });
    command
}
