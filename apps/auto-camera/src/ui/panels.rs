//! The director's and the queries' cards of the side panel, and the
//! status bar. The subjects' card is [`super::subjects`], and the
//! output's controls and statistics are [`super::output`].
//!
//! Each panel draws from the snapshot and returns the [`EngineCommand`]s
//! the operator asked for; none of them talks to the engine. The only state
//! they own is what the operator is typing ([`QueryForm`], in
//! [`query_form`]), and the form validates itself into a command without a
//! window, so its rules (a query needs a name, a prompt with something to
//! frame and at least one framing) are tested directly.
//!
//! The form for a new query folds away under its own line ([`ADD`]): a
//! show adds a query now and then, and reads the subjects under the
//! queries all the time, so the form does not take their room unasked. It
//! is open as the window opens on a studio with no query, where it is all
//! the panel has to offer; from then on it is as the operator left it.
//!
//! Invariant: no card is wider than the room it is given, whatever it
//! has to say. The side panel would grow to hold a line that does not
//! wrap, and stay that wide (see [`super::console`]), and a prompt as
//! plain as "speaker upper body" makes such a line of its query. So what
//! a query says wraps beside its remove button, what each camera found
//! for it is a line of its own that wraps by itself, and a held
//! preview's line wraps before its Release button.

use ac_core::ShotId;
use ac_director::{ContentProfile, DirectorMode};
use ac_engine::{EngineCommand, EngineSnapshot, PromptReader, QueryView};
use eframe::egui::{self, Align, Color32, Layout, RichText, Ui};

use super::keys;
use super::query_form::{self, QueryForm};
use super::text::{
    Tone, dropped_line, match_lines, query_hover, query_line, shot_name, source_hover, source_line,
    source_tone, timing_line,
};
use super::theme;

/// Amber, for warnings such as a prompt with no matches.
const AMBER: Color32 = theme::AMBER;

/// Text size of the status bar.
const STATUS: f32 = 12.0;

/// A status light: a small dot of `color`, vertically centred in the row.
fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// The director panel: mode, profile, the suggestion with Accept and Skip,
/// and the operator's hold on preview with Release. Accept and Skip name
/// `seen`, the suggestion the operator saw (the console's, the one the last
/// frame drew), so a suggestion that changed meanwhile is neither the one
/// taken nor the one skipped: the engine refuses the Accept.
pub fn director(ui: &mut Ui, snap: &EngineSnapshot, seen: Option<&ShotId>) -> Vec<EngineCommand> {
    let mut commands = Vec::new();
    let d = &snap.director;
    let mut mode = d.mode;
    let mut profile = d.profile;
    egui::Grid::new("director-modes")
        .num_columns(2)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Mode").weak());
            segmented(
                ui,
                &mut mode,
                &[
                    (DirectorMode::Off, "Off"),
                    (DirectorMode::Suggest, "Suggest"),
                    (DirectorMode::Auto, "Auto"),
                ],
            );
            ui.end_row();
            ui.label(RichText::new("Profile").weak());
            segmented(
                ui,
                &mut profile,
                &[
                    (ContentProfile::Talk, "Talk"),
                    (ContentProfile::Music, "Music"),
                ],
            );
            ui.end_row();
        });
    if mode != d.mode {
        commands.push(EngineCommand::SetDirectorMode { mode });
    }
    if profile != d.profile {
        commands.push(EngineCommand::SetDirectorProfile { profile });
    }
    ui.add_space(6.0);
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(egui::CornerRadius::same(theme::CARD_RADIUS))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::caps(ui, "Next shot"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(takes_text(d.takes)).size(theme::SMALL).weak());
                });
            });
            ui.label(
                theme::semibold(ui, shot_name(snap, d.suggestion.as_ref()), theme::LARGE)
                    .color(theme::TEXT_STRONG),
            );
            if !d.reason_text.is_empty() {
                ui.label(RichText::new(&d.reason_text).size(theme::SMALL).weak());
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let can = d.mode != DirectorMode::Off && d.suggestion.is_some();
                let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                let accept = if can {
                    theme::primary(ui, "Accept")
                } else {
                    egui::Button::new("Accept")
                };
                if ui
                    .add_enabled(can, accept.min_size(egui::vec2(half, 30.0)))
                    .on_hover_text("Stage the suggestion and take it with the selected transition")
                    .clicked()
                    && let Some(shot) = seen
                {
                    commands.push(EngineCommand::AcceptSuggestion { shot: shot.clone() });
                }
                let skip = ui
                    .add_enabled(
                        can,
                        egui::Button::new("Skip").min_size(egui::vec2(half, 30.0)),
                    )
                    .on_hover_text(format!(
                        "Do not suggest this shot for {:.0} s",
                        d.skip.as_secs_f64()
                    ));
                if skip.clicked()
                    && let Some(shot) = seen
                {
                    commands.push(EngineCommand::Skip { shot: shot.clone() });
                }
            });
        });
    if let Some(held) = d
        .preview_held
        .as_ref()
        .filter(|_| d.mode != DirectorMode::Off)
    {
        // Wrapped: a shot's name is as long as its query's.
        theme::flowing(ui, |ui| {
            ui.label(
                RichText::new(format!("Preview held: {}", shot_name(snap, Some(held))))
                    .color(theme::AMBER),
            )
            .on_hover_text(HELD_HOVER);
            if ui
                .button("Release")
                .on_hover_text("Hand preview back to the director")
                .clicked()
            {
                commands.push(EngineCommand::ReleasePreview);
            }
        });
    }
    commands
}

/// How many takes the director has made, in words.
pub fn takes_text(takes: u64) -> String {
    match takes {
        1 => "1 take".into(),
        n => format!("{n} takes"),
    }
}

/// A row of toggle buttons choosing one of `options` into `value`, like a
/// segmented control; the selected one is filled with the accent colour.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (option, label) in options {
            let selected = *value == *option;
            let text = RichText::new(*label).color(if selected {
                theme::text_on(theme::ACCENT)
            } else {
                theme::TEXT
            });
            if ui
                .add(
                    egui::Button::new(text)
                        .selected(selected)
                        .min_size(egui::vec2(58.0, 24.0)),
                )
                .clicked()
            {
                *value = *option;
            }
        }
    });
}

/// Hover text of the operator's hold on preview.
const HELD_HOVER: &str = "You staged this shot, so the director does not stage its \
                          suggestions over it until you take it or release it.";

/// What the queries panel says while there are none.
pub const NO_QUERIES: &str = "No queries yet. Describe who to frame below, for example \
                              \"speaker upper body\".";

/// What the queries panel says, in amber, for as long as the studio runs
/// no detector: without one a prompt finds no one, and nothing else on the
/// panel would say why.
pub const NO_DETECTOR: &str = "No detector is running, so prompts cannot find anyone. Open \
                               Settings… to turn one on.";

/// True when no source of `snap` has a detector: the studio's detector is
/// off (chosen so, or left off when the studio was made because this
/// machine could not run one).
pub fn no_detector(snap: &EngineSnapshot) -> bool {
    !snap.sources.iter().any(|s| s.discovery_enabled)
}

/// The queries panel: [`NO_DETECTOR`] while the studio runs none, the live
/// queries with what the newest detector pass found for each, and the add
/// form (its prompt read with `prompts`, the engine's reader), which folds
/// under [`ADD`] (see the module docs).
pub fn queries(
    ui: &mut Ui,
    snap: &EngineSnapshot,
    form: &mut QueryForm,
    prompts: &PromptReader,
) -> Vec<EngineCommand> {
    let mut commands = Vec::new();
    if no_detector(snap) {
        ui.label(RichText::new(NO_DETECTOR).color(AMBER));
        ui.add_space(4.0);
    }
    if snap.queries.is_empty() {
        ui.label(RichText::new(NO_QUERIES).weak());
    }
    for q in &snap.queries {
        if query(ui, snap, q) {
            commands.push(EngineCommand::RemoveQuery {
                query: q.id.clone(),
            });
        }
    }
    ui.add_space(4.0);
    ui.separator();
    let fold = egui::CollapsingHeader::new(RichText::new(ADD).weak())
        .id_salt("add-query")
        .default_open(snap.queries.is_empty())
        .show_unindented(ui, |ui| query_form::show(ui, form, prompts));
    commands.extend(fold.body_returned.into_iter().flatten());
    commands
}

/// Draws query `q` of `snap`: its remove button, and beside it its name,
/// its caption ([`query_line`]) and what the newest detector pass found
/// for it ([`found`], spec M2). All that is said stands beside the button
/// and wraps there, so a long prompt reads on under the name and never
/// widens the card. Returns whether the button was pressed.
fn query(ui: &mut Ui, snap: &EngineSnapshot, q: &QueryView) -> bool {
    let mut remove = false;
    let height = ui.spacing().interact_size.y;
    ui.horizontal_top(|ui| {
        // The button on the middle of the first line of what is said.
        let slot = egui::vec2(ui.spacing().interact_size.x, height);
        let on_the_line = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(slot, on_the_line, |ui| {
            remove = ui
                .small_button(REMOVE)
                .on_hover_text(format!("Remove {}", q.name))
                .clicked();
        });
        ui.vertical(|ui| {
            // What is left beside the button is no whole number of points.
            ui.set_max_width(theme::whole(ui.available_width()));
            theme::flowing(ui, |ui| {
                ui.label(RichText::new(&q.name).strong().color(theme::TEXT_STRONG));
                ui.label(RichText::new(query_line(q)).weak())
                    .on_hover_text(query_hover(q));
            });
            found(ui, match_lines(snap, q));
        });
    });
    remove
}

/// The room between two cameras' lines of what was found for one query,
/// in points: less than between two queries.
const LINE_GAP: f32 = 2.0;

/// What the newest detector pass found for a query ([`match_lines`]): a
/// line for each camera, one under the other, each wrapping by itself, so
/// that what one camera found is never read as another's. With one line
/// on one row, the room it takes is a row of the card's, with the line on
/// its middle; nothing for no line.
fn found(ui: &mut Ui, lines: Vec<(String, Tone, String)>) {
    if lines.is_empty() {
        return;
    }
    let text = theme::line_height(ui, &egui::TextStyle::Small);
    let around = ((ui.spacing().interact_size.y - text) / 2.0).max(0.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = LINE_GAP;
        ui.add_space(around);
        for (text, tone, hover) in lines {
            let text = match tone {
                Tone::Plain => RichText::new(text),
                Tone::Warning => RichText::new(text).color(AMBER),
                Tone::Weak => RichText::new(text).weak(),
            };
            let label = ui.label(text.size(theme::SMALL));
            if !hover.is_empty() {
                label.on_hover_text(hover);
            }
        }
        // As much under the last line as over the first: the gap that
        // follows a line is part of it.
        ui.add_space((around - LINE_GAP).max(0.0));
    });
}

/// The line that the form for a new query folds under.
pub const ADD: &str = "Add a query";

/// The remove button's text: a multiplication sign, which the default font
/// has (it has no "✕").
const REMOVE: &str = "×";

/// The status bar: sources, tick timing, drops, [`keys::PAUSED`] while the
/// shortcuts are `paused`, and the latest notice.
pub fn status_bar(ui: &mut Ui, snap: &EngineSnapshot, paused: bool, notice: Option<(&str, bool)>) {
    ui.horizontal_wrapped(|ui| {
        for s in &snap.sources {
            let line = source_line(s, snap.media_time);
            let (text, dot) = match source_tone(s) {
                Tone::Warning => (RichText::new(line).color(AMBER), AMBER),
                Tone::Plain | Tone::Weak => (RichText::new(line), theme::PREVIEW_GREEN),
            };
            status_dot(ui, dot);
            let label = ui.label(text.size(STATUS));
            let hover = source_hover(s);
            if !hover.is_empty() {
                label.on_hover_text(hover);
            }
            ui.separator();
        }
        ui.label(RichText::new(timing_line(&snap.timing)).size(STATUS).weak());
        ui.separator();
        ui.label(RichText::new(dropped_line(snap)).size(STATUS).weak());
        if !snap.render_issues.is_empty() {
            ui.separator();
            ui.label(
                RichText::new(format!("render: {}", snap.render_issues.join("; "))).color(AMBER),
            );
        }
        if paused {
            ui.separator();
            ui.label(RichText::new(keys::PAUSED).color(AMBER))
                .on_hover_text(keys::PAUSED_HOVER);
        }
        if let Some((text, error)) = notice {
            ui.separator();
            let color = if error {
                theme::RED_TEXT
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(text).color(color));
        }
    });
}

#[cfg(test)]
mod tests;
