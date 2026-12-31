//! A word before the window stops answering.
//!
//! # Theory
//!
//! Applying a change and trying a launch again stop one engine and start
//! another on the window's own thread ([`super::restart`]). That takes as
//! long as the studio's parts take to close and to open (a recording being
//! finished, a camera, a detector's process), which can be seconds, and
//! until it is done the window draws nothing and answers nothing. A window
//! that freezes without a word looks broken, and an operator who thinks so
//! clicks again, or force-quits it in the middle of a restart.
//!
//! Closing the window is the same wait without the start: the engine is
//! shut down in order, which finishes the recording, and an engine of
//! which a part hangs is waited for half a minute before it is left
//! behind (`ac_engine::runtime::SHUTDOWN_TIMEOUT`). So closing is a job
//! too ([`Job::Close`]), with a notice of its own ([`CLOSING`]).
//!
//! So the shell does not do such a job in the frame that asked for it. It
//! keeps it ([`Pending`]), covers that frame with a notice of what is
//! about to happen ([`veil`]) and asks for another frame. The job is done
//! at the start of that one, while the notice is what the screen shows,
//! and the rest of the frame draws what came of it.
//!
//! A frame is not always drawn once: egui may throw a first pass away and
//! draw the frame again at once, without its input (a layout that had to
//! change). So a job is told from the frame's number, not from the calls:
//! a second pass of the frame that asked does not do the job, and draws
//! the notice again, since what the first pass painted is gone.
//!
//! This is a notice and no more: the job still runs on the window's
//! thread, so the window does not answer until it is done. Taking the
//! restart off this thread is a larger change, since the console that owns
//! the engine is drawn from here.
//!
//! The notice has one frame to be seen in, so it is painted straight onto
//! a layer above everything, at a place worked out from the window's size.
//! egui's own floating containers (`Area`, and `Modal` on top of it) will
//! not do: the first frame of one is a sizing pass that paints nothing,
//! and the frames after it fade in, so a notice built from them would
//! still be invisible when the window stops drawing.
//!
//! # Invariants
//!
//! * A job is done once, at the start of the frame after the one that
//!   asked for it, before anything of that frame is drawn, and in no
//!   pass of the frame that asked.
//! * Every pass that ends with a job waiting shows the notice above
//!   everything else, fully drawn in that very pass.
//! * A window that closes before that frame comes, or that a termination
//!   signal is closing, does not do the job: nothing was written, and the
//!   studio is as it was. Closing itself is the one job such a window
//!   still does.

use eframe::egui;

use crate::setup::Change;
use crate::ui::theme;

/// What the notice says while a running studio is replaced.
pub const RESTARTING: &str = "Restarting the studio…";

/// What the notice says in a window that has no studio running yet.
pub const STARTING: &str = "Starting the studio…";

/// The notice's second line: what to expect meanwhile.
pub const MOMENT: &str = "This can take a few seconds.";

/// What the notice says while the engine is shut down before the window
/// goes.
pub const CLOSING: &str = "Closing Auto Camera…";

/// The closing notice's second line: the longest the shutdown waits for an
/// engine that does not stop (`ac_engine::runtime::SHUTDOWN_TIMEOUT`), so
/// that a window that seems stuck is not taken for one that is.
pub const CLOSING_MOMENT: &str = "This can take up to half a minute.";

/// Size of the notice's card, in points: its two lines with [`MARGIN`]
/// above and below them.
const CARD: egui::Vec2 = egui::vec2(340.0, 80.0);

/// Space between the card's edge and its text, in points.
const MARGIN: f32 = 18.0;

/// Something the shell does at the start of the next frame, during which
/// the window does not answer; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Job {
    /// Write this change into the studio file and restart the studio on
    /// it.
    Apply(Change),
    /// Read what the launch asked for once more and start it.
    Retry,
    /// Shut the engine down, after which the window closes, or stays up
    /// on a card that says how the output ended ([`super::leaving`]).
    Close,
}

/// The job the shell has been asked for and has not done yet, if any,
/// with the number of the frame that asked (egui's count of frames, which
/// does not move between the passes of one frame).
#[derive(Debug, Default)]
pub(super) struct Pending(Option<(Job, u64)>);

impl Pending {
    /// Keeps `job`, asked for in frame `frame`, in place of any other.
    pub(super) fn ask(&mut self, job: Job, frame: u64) {
        self.0 = Some((job, frame));
    }

    /// The job to do now, at the start of a pass of frame `frame`: the one
    /// an earlier frame asked for, which is then no longer waiting. None
    /// in the frame that asked, whichever pass of it this is.
    pub(super) fn due(&mut self, frame: u64) -> Option<Job> {
        match &self.0 {
            Some((_, asked)) if *asked != frame => self.0.take().map(|(job, _)| job),
            _ => None,
        }
    }

    /// Whether a job waits for the next frame.
    pub(super) fn waits(&self) -> bool {
        self.0.is_some()
    }

    /// The job that waits for the next frame, if any.
    pub(super) fn waiting(&self) -> Option<&Job> {
        self.0.as_ref().map(|(job, _)| job)
    }

    /// Forgets the job that waits unless it is [`Job::Close`]: what a
    /// window on its way out does with anything else asked of it.
    pub(super) fn only_close(&mut self) {
        if self.waiting().is_some_and(|job| *job != Job::Close) {
            self.0 = None;
        }
    }
}

/// The notice's two lines for `job` in a window whose studio is `running`
/// or not: what is about to happen, and what to expect meanwhile.
pub(super) fn notice(job: &Job, running: bool) -> (&'static str, &'static str) {
    match job {
        Job::Close => (CLOSING, CLOSING_MOMENT),
        _ if running => (RESTARTING, MOMENT),
        _ => (STARTING, MOMENT),
    }
}

/// Covers the frame being drawn with the notice `lines` (what is about to
/// happen, and what to expect meanwhile): a scrim over everything drawn so
/// far, forms included, and a card in the middle of the window. All of it
/// is painted in this frame (see the module docs).
pub(super) fn veil(ctx: &egui::Context, lines: (&str, &str)) {
    let (text, moment) = lines;
    let id = egui::Id::new("shell-busy");
    let layer = egui::LayerId::new(egui::Order::Tooltip, id);
    let window = ctx.content_rect();
    let card = egui::Rect::from_center_size(window.center(), CARD);
    let painter = ctx.layer_painter(layer);
    painter.rect_filled(window, 0.0, theme::SCRIM);
    painter.rect(
        card,
        theme::CARD_RADIUS,
        theme::PANEL,
        egui::Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let inside = egui::UiBuilder::new()
        .layer_id(layer)
        .max_rect(card.shrink(MARGIN));
    let mut ui = egui::Ui::new(ctx.clone(), id, inside);
    ui.vertical_centered(|ui| {
        ui.label(theme::semibold(ui, text, theme::LARGE).color(theme::TEXT_STRONG));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(moment).color(theme::TEXT_WEAK));
    });
}

/// Whether `shapes`, what a frame painted, hold `text` drawn at full
/// strength: what a notice that has one frame to be seen in must be, and
/// what a widget in an egui sizing pass is not, though the frame's
/// accessibility tree lists it all the same.
#[cfg(test)]
pub(super) fn painted(shapes: &[egui::epaint::ClippedShape], text: &str) -> bool {
    /// Whether `shape`, or a shape in it, is `text` at full strength.
    fn holds(shape: &egui::Shape, text: &str) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| holds(s, text)),
            egui::Shape::Text(t) => t.galley.text() == text && t.opacity_factor >= 1.0,
            _ => false,
        }
    }
    shapes.iter().any(|clipped| holds(&clipped.shape, text))
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;

    use super::*;

    #[test]
    fn the_notice_says_whether_a_studio_is_replaced_started_or_closed() {
        let change = Change::Sources(crate::setup::Choice::File("clip.mp4".into()));
        for job in [Job::Apply(change), Job::Retry] {
            assert_eq!(notice(&job, true), (RESTARTING, MOMENT));
            assert_eq!(notice(&job, false), (STARTING, MOMENT));
        }
        for running in [true, false] {
            assert_eq!(notice(&Job::Close, running), (CLOSING, CLOSING_MOMENT));
        }
    }

    #[test]
    fn the_closing_notice_names_the_longest_the_shutdown_waits() {
        // Half a minute is the engine's own limit: when that changes, so
        // must the words.
        let limit = ac_engine::runtime::SHUTDOWN_TIMEOUT;
        assert_eq!(limit, std::time::Duration::from_secs(30));
        assert!(CLOSING_MOMENT.contains("half a minute"));
    }

    #[test]
    fn a_job_is_due_in_a_later_frame_than_the_one_that_asked_and_only_once() {
        let mut pending = Pending::default();
        assert!(!pending.waits() && pending.due(7).is_none());
        assert_eq!(pending.waiting(), None);
        pending.ask(Job::Retry, 7);
        assert_eq!(pending.waiting(), Some(&Job::Retry));
        // Any further pass of the frame that asked leaves it waiting.
        assert!(pending.due(7).is_none() && pending.due(7).is_none());
        assert!(pending.waits());
        assert_eq!(pending.due(8), Some(Job::Retry));
        assert!(!pending.waits() && pending.due(9).is_none());
        // A later ask takes the place of one not yet done.
        pending.ask(Job::Retry, 9);
        let change = Change::Sources(crate::setup::Choice::File("clip.mp4".into()));
        pending.ask(Job::Apply(change.clone()), 9);
        assert_eq!(pending.due(12), Some(Job::Apply(change.clone())));
        assert!(!pending.waits());
        // A window on its way out forgets every job but its own.
        pending.only_close();
        assert!(!pending.waits());
        pending.ask(Job::Close, 12);
        pending.only_close();
        assert_eq!(pending.waiting(), Some(&Job::Close));
        pending.ask(Job::Apply(change), 12);
        pending.only_close();
        assert!(!pending.waits() && pending.due(13).is_none());
    }

    #[test]
    fn the_veil_is_fully_painted_in_the_first_frame_it_is_drawn_in() {
        let size = egui::Vec2::new(900.0, 600.0);
        // Drawn only once told to, so that the frame looked at is the
        // veil's first: the harness draws some frames as it is built.
        let mut h = Harness::builder().with_size(size).build_ui_state(
            |ui, on: &mut bool| {
                theme::ensure(ui.ctx());
                if *on {
                    veil(ui.ctx(), (RESTARTING, MOMENT));
                }
            },
            false,
        );
        h.run_steps(2);
        assert!(!painted(&h.output().shapes, RESTARTING));
        *h.state_mut() = true;
        // One frame only: there is no second one before the window blocks.
        h.step();
        let shapes = &h.output().shapes;
        assert!(painted(shapes, RESTARTING) && painted(shapes, MOMENT));
        let rect = |fill, size| {
            shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(r) => r.fill == fill && r.rect.size() == size,
                _ => false,
            })
        };
        assert!(rect(theme::SCRIM, size), "the scrim covers the window");
        assert!(rect(theme::PANEL, CARD), "the card is under the text");
    }
}
