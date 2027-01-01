//! The window's way out: closing behind a notice, and staying to say how
//! the output ended.
//!
//! # Theory
//!
//! Closing shuts the engine down in order, which ends the stream and
//! finishes the recording, and which waits up to half a minute for an
//! engine of which a part hangs. The window does not answer meanwhile, so
//! it says so first, the way a restart does ([`super::busy`]): the frame
//! in which the console lets a close request through (nothing live to ask
//! about, or the close guard's question answered) holds that request back,
//! covers itself with the closing notice and asks for another frame; that
//! one shuts the engine down, lets the studio go and asks the window to
//! close, which then goes through, since no console is left to ask about
//! it. From the first of those frames on the window is leaving
//! ([`Shell::closing`]): it starts no second shutdown, and no other job
//! is begun.
//!
//! The shutdown knows how the output ended, and whether the operator has
//! had that in front of them ([`crate::ui::farewell`]). The console that
//! would have said it is gone with its engine, so when that end is
//! anything but a clean one, the window the operator closed does not go
//! yet: it stays up on a card that says it, until they press the card's
//! one button or close the window once more.
//!
//! The card comes up at the end of a wait in which the window did not
//! answer, for as long as ffmpeg took to end. Whatever the operator
//! pressed during that wait reaches the window only now: a second click
//! on the close button, a Cmd-Q that was held down, a click where the
//! close question's button had been. None of that answers a card nobody
//! has seen. So the card settles first ([`SETTLE`], counted from the
//! first frame after the one that waited, which is the first whose time
//! is after the wait): until then a close request is held back and the
//! card's button is not live. From then on either lets the window go,
//! and neither is asked about, since no console is left to lose.
//!
//! A new close request does, that is: one press, made at a card that is
//! there to be read. A quit key that is held down is no new press
//! however long it is held, and how soon and how fast it repeats is the
//! system's setting, anything up to seconds; no wait can tell its
//! repeats from an answer. So while the card is up the repeats of the
//! close keys are taken out of each frame's events before egui makes
//! close requests of them ([`repeats_a_close_key`]): egui marks as a
//! repeat every press of a key that it has not seen released, so the
//! key's first press is the only one that asks. And someone who presses
//! again and again while the window says it is closing goes on pressing
//! when the card is up: a request that follows one that was held back
//! by less than [`BURST`] is part of the same hammering and is held
//! back as well, whenever it comes. A request made after a pause closes
//! the window. The button has no such rule: a settled card can always
//! be answered.
//!
//! What that costs: egui learns that a key was released from the
//! window's events. Should a release ever not reach it, the key's next
//! press looks like a repeat and asks nothing; that press's own release
//! puts things right, and the card's button answers all the while. (A
//! window that loses the keyboard, which is where a release goes
//! missing, has egui forget every key, so even that takes more.)
//!
//! # A window that is not seen
//!
//! eframe draws no frame for a window that is minimized or wholly covered
//! by other windows: it runs the app's `logic` and leaves its `ui` out.
//! A close request can still reach such a window: its quit key when
//! something that floats above every window covers it, a taskbar's Close
//! on systems that have one, a script. The console that would ask about
//! it is not drawn, and a request that nobody holds back closes the
//! window in that very pass: a show on air would end unasked. So the
//! shell answers in `logic` what no frame will ([`Shell::unseen`]): a
//! request that the close guard would ask about is held back, the window
//! is brought up from where it was and to the front, and the guard's
//! question is open in the first frame that is drawn. A request that the
//! guard lets through (nothing on air, closing confirmed before, or a
//! termination signal) closes the window as before, without a notice
//! that nobody could see; the engine is shut down in order all the same,
//! as for the ways out below. On an X server this is tried with a real
//! window (`tests/x11_window.rs`).
//!
//! A termination signal takes the card away whenever it comes, and keeps
//! it from coming up at all: whoever sent it expects the app to be gone.
//! What the system ends without asking the window (the Dock's Quit on the
//! Mac, logging out; see [`crate::ui`]) comes with no frame to say
//! anything in: eframe calls `on_exit`, which shuts the engine down all
//! the same, and how the output ended is on stderr and in the log.
//!
//! # Invariants
//!
//! * The engine is shut down once.
//! * A close request is never let through for want of a frame: what a
//!   drawn window would be asked about, a window that is not seen is
//!   asked about once it is.
//! * A close request is held back in the one frame that paints the
//!   closing notice, and after it only by a farewell card that has not
//!   settled or that held another back less than [`BURST`] before;
//!   never once a termination signal has come or the card's button was
//!   pressed.
//! * While the card is up and unanswered, a close key that is held down
//!   makes no close request with its repeats.
//! * The farewell card is up only in a window that is leaving and has no
//!   studio, only for an end that keeps the window
//!   ([`Farewell::keeps_the_window`]), and alone: no form is open beside
//!   it, and the shell draws no other card in its frame.
//! * Once the card has settled, its button lets the window go, and so
//!   does a close request that follows none held back within
//!   [`BURST`]; a termination signal does at any time.

use std::time::Duration;

use eframe::egui;

use super::Shell;
use super::busy::Job;
use super::card::dialog;
use crate::ui::close_guard::CLOSE_SHORTCUTS;
use crate::ui::farewell::Farewell;

/// How long a farewell card is up before it can be answered, in seconds
/// of egui's time: long enough that what was pressed while the window
/// waited for its engine has arrived and been dropped, and that the card
/// has been seen before a press can count as its answer.
pub(super) const SETTLE: f64 = 1.5;

/// How soon after a close request that was held back another counts as
/// more of the same pressing and is held back too, in seconds of egui's
/// time: longer than the pause between two presses of someone who
/// hammers a key or the close button, and shorter than anyone takes to
/// look at a card and press once more.
pub(super) const BURST: f64 = 0.5;

/// Whether `event` is the repeat of a key that is held down and that
/// asks the window to close ([`CLOSE_SHORTCUTS`], matched as egui
/// matches them): egui marks as a repeat every press of a key that it
/// has not seen released since the press before.
fn repeats_a_close_key(event: &egui::Event) -> bool {
    let egui::Event::Key {
        key,
        modifiers,
        pressed: true,
        repeat: true,
        ..
    } = event
    else {
        return false;
    };
    let asks = |shortcut: &egui::KeyboardShortcut| {
        *key == shortcut.logical_key && modifiers.matches_logically(shortcut.modifiers)
    };
    CLOSE_SHORTCUTS.iter().any(asks)
}

/// The farewell card of a window that stays up, and since when.
#[derive(Debug)]
pub(super) struct Parting {
    /// What the card says.
    farewell: Farewell,
    /// The frame that shut the engine down and put the card up.
    came: u64,
    /// The time of the first frame after that one, from which the card
    /// settles.
    since: Option<f64>,
    /// The time of the newest close request that was held back.
    held: Option<f64>,
    /// The card's button was pressed: the window is asked to close, and
    /// the card stays drawn until it has.
    answered: bool,
}

impl Parting {
    /// The card for `farewell`, put up in frame `came`.
    fn new(farewell: Farewell, came: u64) -> Self {
        Self {
            farewell,
            came,
            since: None,
            held: None,
            answered: false,
        }
    }

    /// Takes in frame `frame`, at egui time `now`; true once the card
    /// has settled.
    fn settled(&mut self, frame: u64, now: f64) -> bool {
        if frame != self.came {
            self.since.get_or_insert(now);
        }
        self.since.is_some_and(|since| now - since >= SETTLE)
    }

    /// Takes in a close request that came with frame `frame`, at egui
    /// time `now`; true when it is held back: the card has not settled,
    /// or the request follows one that was held back by less than
    /// [`BURST`]. Each request held back begins that wait again, so
    /// presses that follow each other that fast are held back one and
    /// all.
    fn holds_back(&mut self, frame: u64, now: f64) -> bool {
        let quiet = self.held.is_none_or(|held| now - held >= BURST);
        let held = !(self.settled(frame, now) && quiet);
        if held {
            self.held = Some(now);
        }
        held
    }

    /// How long the card still settles at egui time `now`: nothing in
    /// the frame that put it up, whose next frame begins the count.
    fn wait(&self, now: f64) -> Duration {
        let left = self.since.map_or(0.0, |since| SETTLE - (now - since));
        Duration::from_secs_f64(left.max(0.0))
    }
}

impl Shell {
    /// Answers a close request that reached a window of which no frame
    /// is drawn; see the module docs. Called in every pass, before the
    /// frame when there is one: a window that is seen, or that nobody
    /// asked to close, is left to its frame. One without a studio has
    /// nothing to lose, and one that is leaving already has a close
    /// guard that lets this request through as it let the one before.
    pub(super) fn unseen(&mut self, ctx: &egui::Context) {
        let (seen, asked) = ctx.input(|i| {
            let window = i.viewport();
            // As eframe reads it: a window that does not say is seen.
            (window.visible().unwrap_or(true), window.close_requested())
        });
        if seen || !asked {
            return;
        }
        let Some(studio) = &mut self.studio else {
            return;
        };
        if studio.app.holds_unseen_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // To where its question can be answered.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
    }

    /// Arranges the way out once the console has let a close request
    /// through in this frame (`passed`); see the module docs. The first
    /// such request is held back for this one frame, which paints the
    /// closing notice, and the shutdown is asked of the next. A window
    /// that is leaving begins no other job: once its engine is down it
    /// asks to be closed until it has gone, unless it stays to say how
    /// the output ended. Then it lets the repeats of a close key that is
    /// held down ask nothing, holds back what asks it to close while its
    /// card settles and while such requests come in a burst
    /// ([`Parting::holds_back`]), and asks to be closed once the card's
    /// button was pressed.
    pub(super) fn closing(&mut self, passed: bool, frame: u64, ctx: &egui::Context) {
        if !self.leaving {
            if passed {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.leaving = true;
                self.job.ask(Job::Close, frame);
            }
            return;
        }
        // Whatever else was asked of it in this frame is not begun.
        self.job.only_close();
        if self.job.waits() {
            return;
        }
        if self.quit.requested() {
            self.parting = None;
        }
        let unanswered = |parting: &&mut Parting| !parting.answered;
        let Some(parting) = self.parting.as_mut().filter(unanswered) else {
            // Nothing keeps the window: until it has gone.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
            return;
        };
        // Before egui makes close requests of this frame's keys, which
        // it does at the frame's end.
        ctx.input_mut(|i| i.events.retain(|event| !repeats_a_close_key(event)));
        let (asked, now) = ctx.input(|i| (i.viewport().close_requested(), i.time));
        if asked && parting.holds_back(frame, now) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    /// Does the closing job: shuts the engine down and lets the studio go.
    /// When how the output ended keeps the window, and no termination
    /// signal is closing it, the window stays up on the farewell card.
    pub(super) fn leave(&mut self, ctx: &egui::Context) {
        let farewell = self.stop();
        if self.quit.requested() {
            return;
        }
        if let Some(farewell) = farewell.filter(Farewell::keeps_the_window) {
            self.stay(farewell, ctx.cumulative_frame_nr());
            ctx.request_repaint();
        }
    }

    /// Puts the farewell card up for `farewell` in frame `frame`, alone:
    /// a form that was open is closed.
    pub(super) fn stay(&mut self, farewell: Farewell, frame: u64) {
        self.close_forms();
        self.parting = Some(Parting::new(farewell, frame));
    }

    /// Draws the farewell card while there is one, its button live once
    /// the card has settled. The button answers the card, and
    /// [`Self::closing`] then asks the window to close; the card stays
    /// drawn until the window has gone, so that its last frames do not
    /// show the closing notice once more.
    pub(super) fn say_farewell(&mut self, ui: &mut egui::Ui) {
        let Some(parting) = &mut self.parting else {
            return;
        };
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let ready = parting.settled(ctx.cumulative_frame_nr(), now);
        let said = &parting.farewell;
        let (quit, _) = dialog(ui, "farewell", false, |ui| {
            said.show(ui, ready).then_some(())
        });
        if !ready {
            // The frame that makes the button live comes without input.
            ctx.request_repaint_after(parting.wait(now));
        }
        if quit.is_some() {
            parting.answered = true;
        }
    }

    /// Stops the engine, if one runs (idempotent). Returns how the output
    /// ended, when the operator has not had that in front of them
    /// ([`crate::ui::farewell`]).
    pub fn shutdown(&mut self) -> Option<Farewell> {
        let studio = self.studio.as_mut()?;
        studio.app.shutdown()
    }

    /// Stops the engine, if one runs, and lets the studio go, which waits
    /// for a show still being saved: all that a window on its way out
    /// waits for (idempotent). Returns what [`Self::shutdown`] does.
    pub(super) fn stop(&mut self) -> Option<Farewell> {
        let farewell = self.shutdown();
        self.studio = None;
        farewell
    }
}
