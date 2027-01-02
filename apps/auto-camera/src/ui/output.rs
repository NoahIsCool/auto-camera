//! The side panel's output: its controls, which stay in sight, and its
//! statistics, which scroll with the rest.
//!
//! The controls ([`controls`]) are what a show cannot do without: where
//! the output goes, Start and Stop, the state of the output, and what it
//! left when it ended (the note of the finish and the files). The side
//! panel keeps them at its foot ([`super::console`]), so that no list
//! above them can push Start or Stop out of the window or move them under
//! the pointer. Stop goes through the [`CloseGuard`], which asks before a
//! live output is stopped.
//!
//! The statistics ([`statistics`]) are everything else the engine says of
//! the output: where it really goes, the frames pushed, the encoder's
//! numbers, the stream's health, the sound's pacing, drift, offset and
//! loudness. Nothing there needs a quick hand: what is wrong on air is an
//! alarm above the status bar and a pill in the header, and both are
//! always in sight. So the statistics end the part of the side panel that
//! scrolls, under a heading of their own, and only while they have
//! something to say.
//!
//! Invariant: [`has_statistics`] is true exactly when [`statistics`]
//! draws something. The two read the same conditions in two places, so a
//! test draws every combination and compares.

use ac_engine::{EngineCommand, EngineSnapshot, OutputState, OutputView};
use eframe::egui::{self, RichText, Ui};

use super::close_guard::{self, CloseGuard};
use super::output_form::OutputForm;
use super::text::{
    Tone, destinations, drift_line, drift_notice, encoder_lines, output_status, stream_status,
};
use super::theme::{self, AMBER};

/// The heading of the statistics in the side panel.
pub const STATISTICS: &str = "Output statistics";

/// Whether all that `ui` drew from `top` down to where it stands is in
/// sight: none of it is scrolled out of the panel that clips `ui`.
fn in_sight(ui: &Ui, top: f32) -> bool {
    let clip = ui.clip_rect();
    clip.top() <= top && ui.min_rect().bottom() <= clip.bottom()
}

/// True while the output's session is not the operator's to start: it
/// runs, starts or finishes, or it died and waits for its automatic
/// restart (the session goes on, and Stop is how the operator ends it).
fn busy(out: &OutputView) -> bool {
    close_guard::restart_pending(out)
        || !matches!(
            out.state,
            OutputState::Idle | OutputState::Finished | OutputState::Failed(_)
        )
}

/// The output's controls: destinations, Start or Stop, the state of the
/// output, the note of a finish that needs a word and the files of a
/// show whose output stopped by itself. Stop asks `guard` first while
/// the output is live. Returns the commands asked for, and whether what
/// the controls say of how the output ended (its state, the note of the
/// finish and the files) was drawn in sight, all of it: a window that
/// goes later reads that to know whether its operator can have read
/// those words ([`super::farewell`]).
pub fn controls(
    ui: &mut Ui,
    snap: &EngineSnapshot,
    form: &mut OutputForm,
    guard: &mut CloseGuard,
) -> (Vec<EngineCommand>, bool) {
    let mut commands = Vec::new();
    let out = &snap.output;
    let idle = !busy(out);
    // The fields fill the card past their labels: each takes all that
    // its cell has, which is what the card has left.
    ui.add_enabled_ui(idle, |ui| {
        egui::Grid::new("output-form")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Stream").weak());
                ui.add(
                    egui::TextEdit::singleline(&mut form.rtmp_url)
                        .password(true)
                        .hint_text("rtmp://ingest/app/stream-key")
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();
                ui.label(RichText::new("Record").weak());
                ui.add(
                    egui::TextEdit::singleline(&mut form.record_path)
                        .hint_text("~/Movies/show.mp4")
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();
            });
    });
    // Wrapped: the state of an output that failed carries the reason, which
    // can be several lines of ffmpeg's.
    let top = ui.cursor().top();
    theme::flowing(ui, |ui| {
        if idle {
            let ready = form.command();
            let button = if ready.is_ok() {
                egui::Button::new(
                    theme::semibold(ui, "Start", theme::BODY)
                        .color(theme::text_on(theme::PROGRAM_RED)),
                )
                .fill(theme::PROGRAM_RED)
            } else {
                egui::Button::new("Start")
            };
            let start = ui.add_enabled(ready.is_ok(), button.min_size(egui::vec2(96.0, 30.0)));
            match ready {
                Ok(cmd) if start.clicked() => commands.push(cmd),
                Ok(_) => {}
                Err(why) => {
                    start.on_disabled_hover_text(why);
                }
            }
        } else if ui
            .add_enabled(
                out.state == OutputState::Running || close_guard::restart_pending(out),
                egui::Button::new(theme::semibold(ui, "Stop", theme::BODY))
                    .min_size(egui::vec2(96.0, 30.0)),
            )
            .clicked()
        {
            commands.extend(guard.stop_requested(close_guard::output_live(snap)));
        }
        let color = match out.state {
            OutputState::Running => theme::RED_TEXT,
            OutputState::Failed(_) => AMBER,
            _ => ui.visuals().text_color(),
        };
        ui.label(RichText::new(output_status(out)).strong().color(color));
    });
    // What the engine says of a finished session that needs a word: its
    // recording is whole although ffmpeg ended badly, or had stopped.
    if let Some(note) = &out.finish_note {
        ui.label(note);
    }
    // The files of a show whose output stopped by itself, and how each
    // ended.
    super::recordings::show(ui, &out.recordings);
    (commands, in_sight(ui, top))
}

/// Whether [`statistics`] has anything to draw for `snap`: an output
/// that is or was in use, a sound input whose drift is corrected (its
/// notice comes only with that line), or program sound that is muted,
/// offset or measured.
pub fn has_statistics(snap: &EngineSnapshot) -> bool {
    let out = &snap.output;
    busy(out)
        || out.stats.is_some()
        || out.audio.is_some()
        || drift_line(snap).is_some()
        || super::sound::says(out)
}

/// The output's statistics: where it goes and the frames pushed, the
/// encoder's numbers, the stream's health, the sound's pacing and drift,
/// and the program's sound (`super::sound`).
pub fn statistics(ui: &mut Ui, snap: &EngineSnapshot) {
    let out = &snap.output;
    if busy(out) || out.stats.is_some() {
        ui.label(RichText::new(destinations(out)).weak());
        ui.label(format!("{} frames pushed", out.frames_pushed));
    }
    if let Some(stats) = &out.stats {
        for line in encoder_lines(stats) {
            ui.label(RichText::new(line).monospace());
        }
    }
    if let Some((line, tone)) = stream_status(out) {
        ui.label(toned(RichText::new(line).monospace(), tone));
    }
    if let Some(a) = &out.audio {
        ui.label(format!(
            "audio pacing: {} pushed · {} silence · {} dropped",
            a.pushed, a.silence, a.dropped
        ));
    }
    if let Some((line, tone)) = drift_line(snap) {
        ui.label(toned(RichText::new(line), tone));
    }
    if let Some(notice) = drift_notice(snap) {
        ui.label(RichText::new(notice).weak());
    }
    super::sound::show(ui, out);
}

/// `text` in the look of `tone`.
fn toned(text: RichText, tone: Tone) -> RichText {
    match tone {
        Tone::Plain => text,
        Tone::Warning => text.color(AMBER),
        Tone::Weak => text.weak(),
    }
}

#[cfg(test)]
mod tests;
