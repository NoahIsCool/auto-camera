//! How the shell puts a form or a card on the window: over the running
//! console, or alone in the middle of a window that has no studio.
//!
//! # Theory
//!
//! The source picker, the Settings panel, the trouble card and the
//! farewell card each draw their own content into whatever `Ui` they
//! are given; where that `Ui`
//! is, is decided here ([`dialog`]). Over a running studio it is a modal,
//! which dims the console and takes its clicks, and which a click beside
//! it or Escape dismisses; [`dialog`] only reports that, and whether it
//! closes the form is the shell's to say, which keeps a form with unsaved
//! changes open ([`super::forms`]). Without a studio there is nothing
//! behind it to go back to, so it is a card on the window's background,
//! and only its own buttons leave it.
//!
//! # Invariants
//!
//! * At most one card is drawn in a frame of a window without a studio:
//!   each fills the window's centre, so two would lie on each other.
//!   The shell's frame chooses one: the farewell card on the way out,
//!   else a form or the trouble card.

use eframe::egui;

use crate::ui::theme;

/// Draws a form with `show`: as a modal named `id` over the running
/// console when `over`, else alone on a card in the middle of the window.
/// Returns the form's answer, and whether the operator dismissed the modal
/// (a click beside it, or Escape).
pub(super) fn dialog<A>(
    ui: &mut egui::Ui,
    id: &str,
    over: bool,
    show: impl FnOnce(&mut egui::Ui) -> Option<A>,
) -> (Option<A>, bool) {
    if over {
        let modal = egui::Modal::new(egui::Id::new(id)).show(ui.ctx(), show);
        let closed = modal.should_close();
        return (modal.inner, closed);
    }
    let central = egui::Frame::central_panel(ui.style()).fill(theme::BACKGROUND);
    egui::CentralPanel::default()
        .frame(central)
        .show(ui, |_| {});
    let answer = egui::Area::new(egui::Id::new(id).with("card"))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme::PANEL)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(24)
                .show(ui, show)
                .inner
        })
        .inner;
    (answer, false)
}

/// Draws `text` as a caution across the top of a card `width` points wide:
/// something the operator must know before they use the form under it.
pub(super) fn caution(ui: &mut egui::Ui, text: &str, width: f32) {
    ui.set_width(width);
    egui::Frame::new()
        .fill(theme::AMBER)
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::semibold(ui, text, theme::BODY).color(theme::text_on(theme::AMBER)));
        });
    ui.add_space(12.0);
}
