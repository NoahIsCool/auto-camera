//! Everything the operator window draws and reads, one snapshot at a time.
//!
//! [`Console`] owns the window's own state (textures, the T-bar, the forms,
//! the close guard, the status bar's notice and alarms). Given a snapshot it
//! draws one frame (status bar, side panel, monitors, multiview, and the
//! guard's question when one is open) and returns the commands the operator
//! asked for. It never talks to the engine: [`super::app::OperatorApp`]
//! feeds it snapshots, the notices of the replies that arrived and word
//! that every command was answered, and posts its commands. So the whole
//! window is tested here, headless, through its accessibility tree, on
//! snapshots built by a real engine core, and on a live core that the tests
//! tick themselves (`tests/switching.rs`).
//!
//! # Notices
//!
//! The status bar shows one notice ([`super::notices`]). The console raises
//! the reply notices it is handed, then reads the snapshot, which raises
//! one for a take the switcher dropped since the last frame (a queued take
//! is answered when it is queued, so its drop is only in the snapshots),
//! one for a take that waited for preview to settle and was dropped, and
//! one for a suggestion the director held back for the operator's shot,
//! and clears a notice that has been shown long enough, by egui's clock.
//! The app can raise one outside a frame ([`Console::raise_at`]): as the
//! window opens, for the config's load warnings, and as a studio restarts
//! after a change of sources or settings, for what that change has to say.
//!
//! # Alarms
//!
//! Above the status line the console lists its alarms ([`super::alarms`]):
//! what is wrong on air for as long as it lasts, read from every snapshot
//! by the console's own [`Alarms`] model. Acknowledge marks one as seen in
//! that model, which keeps it listed until its cause clears; no command
//! goes to the engine.
//!
//! # What the operator saw
//!
//! Cut and Auto carry the preview the operator saw, and Accept and Skip
//! the suggestion they saw; the engine refuses Cut, Auto and Accept when
//! that has changed by the time they arrive ([`ac_engine::command`]). A
//! press handled on a frame was made looking at the previous frame, so
//! that is what the console sends: the suggestion the last frame drew, and
//! the preview it drew or a shot the operator staged (with no transition
//! running, so it went straight to preview) whose picture that frame could
//! not show yet. A shot staged earlier in the same frame counts too, so 2
//! and Space in one frame cut tile 2, and so do a click on tile 2 and
//! Space: what one frame brings is weighed in the order in which it came,
//! and a key that follows a release of the button waits until the frame
//! has judged that click.
//!
//! The engine applies a staging at the start of its next tick, a frame or
//! two after the frame that sent it, so frames drawing older snapshots can
//! follow, and they cannot show the shot either. So a staged shot stays
//! the preview seen until a drawn snapshot shows it on preview, or, when
//! none does (the engine refused it, or the director staged over it on the
//! tick that applied it), until the engine has answered every command the
//! console sent ([`Console::answered`]) and a snapshot that late is drawn.
//! Anything else that changed preview since (the director restaging it,
//! above all) makes the engine refuse the take, and the window says so: Cut
//! and Auto never put on air a shot the operator did not see on preview,
//! nor Accept a suggestion they did not see. The T-bar is not fenced: its
//! first move starts a transition to whatever preview holds then.
//!
//! The tiles are fenced in the window itself, for what moves there is
//! the window's own layout ([`super::places`]): a click, a double click
//! or a number key counts only for the shot that stood at that place, or
//! carried that number, through the moment before the press. One that
//! does not count does nothing, the status bar says so, and for a moment
//! after it a take takes nothing either, by key or by the CUT or AUTO
//! button.
//!
//! # Keyboard focus
//!
//! The shortcuts ([`super::keys`]) belong to the switcher, but a focused
//! widget owns the keyboard: Space in a prompt is a space, Enter in the
//! duration field ends the edit. So while any widget has focus, or the
//! guard's question is open, the shortcuts are paused and the status bar
//! says [`super::keys::PAUSED`]. A text field or number takes focus when
//! clicked, any widget by Tab; clicking anywhere else gives it up. Escape
//! always does: the console drops the focus whichever widget holds it.
//!
//! Focus is read once per frame, after Escape and before any widget sees
//! that frame's keys. So the key that ends an edit (Enter) is never also a
//! take, and a frame that presses Escape already takes its other keys as
//! shortcuts.
//!
//! # Closing
//!
//! A close request (the window's close button, or the window's own
//! `Close` after a termination signal or a confirmed question) goes to the
//! [`CloseGuard`] before anything is drawn; while the output is live it is
//! cancelled and becomes a question, drawn over the window at the end of
//! the frame. A confirmed close sends `Close`; a confirmed Stop sends
//! `StopOutput`. A question whose output ends first goes away unanswered,
//! and the window stays open. Termination signals reach the console as
//! `quitting`, and with it every close goes through.
//!
//! A close request the guard lets through is not cancelled here, and the
//! console says that it let one through ([`Console::take_closing`]): what
//! closing then means for the engine is the app's and the shell's to
//! arrange ([`super::shell`] shuts it down behind a notice first).
//!
//! What such a window owes its operator depends on what they can have
//! read ([`super::farewell`]), so the console says of every frame
//! whether what the Output panel says of the output's end was in sight
//! in it ([`Console::end_in_sight`]): drawn at the foot of the side
//! panel (`side`), which scrolls within itself only when those words
//! are more than its share of the panel, and with no form over the
//! console.

use ac_core::ShotId;
use ac_engine::{Alarms, EngineCommand, EngineSnapshot, PromptReader, StudioConfig};
use eframe::egui::{self, Ui};

use super::alarms;
use super::areas::Ask;
use super::close_guard::{self, CloseGuard, Question, Verdict};
use super::header;
use super::keys;
use super::multiview;
use super::notices::Notices;
use super::output_form::OutputForm;
use super::panels;
use super::places::{self, Over, Places};
use super::query_form::QueryForm;
use super::switching::{self, SwitchState};
use super::textures::Textures;
use super::theme;

mod seen;
mod side;

use seen::{Staged, keyed, seen_after, switches, takes};

/// The frame of the header and the status bar: the panel colour with a
/// little more room than egui's default.
fn bar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::PANEL)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
}

/// The window's own state and frame; see the module docs.
#[derive(Debug)]
pub struct Console {
    /// Monitor and tile textures.
    textures: Textures,
    /// T-bar and transition selection.
    switch: SwitchState,
    /// The add-query form.
    query_form: QueryForm,
    /// How prompts are read (the lexicon and what the detector sees),
    /// built from the same config as the engine's, so the form reads
    /// prompts exactly as the engine will.
    prompts: PromptReader,
    /// The output form.
    output_form: OutputForm,
    /// Asks before closing or stopping a live output.
    guard: CloseGuard,
    /// The status bar's notice and the dropped takes already noticed.
    notices: Notices,
    /// The status bar's alarms, and which the operator acknowledged.
    alarms: Alarms,
    /// The preview the operator saw on the last frame (see the module
    /// docs).
    shown: Option<ShotId>,
    /// A shot the operator staged that the snapshots drawn may not show
    /// yet (see the module docs).
    staged: Option<Staged>,
    /// The suggestion the last frame drew, which Accept and Skip name.
    suggested: Option<ShotId>,
    /// Where the multiview's tiles stood over the last moment: what a
    /// click on one and a number key count for ([`super::places`]).
    places: Places,
    /// Program aspect ratio.
    aspect: f32,
    /// The studio's name in the header.
    title: String,
    /// Output frame rate, which the header's elapsed times count in.
    fps: u32,
    /// The operator pressed Sources (taken by [`Self::take_sources`]).
    sources: bool,
    /// The operator pressed Settings (taken by [`Self::take_settings`]).
    settings: bool,
    /// The operator asked for the form that marks areas to ignore, from
    /// the Subjects panel or a tile's menu (taken by
    /// [`Self::take_areas`]).
    asked: Option<Ask>,
    /// Why Sources and Settings are off for this studio, when its file
    /// cannot be changed from the window ([`Self::lock`]).
    locked: Option<String>,
    /// Another dialog is open over the console (the source picker or the
    /// Settings panel), so shortcuts are off.
    blocked: bool,
    /// The guard let a close request through (taken by
    /// [`Self::take_closing`]).
    closing: bool,
    /// The newest frame had what the Output panel says of the output's
    /// end in sight ([`Self::end_in_sight`]).
    end_in_sight: bool,
    /// The height that the content of the side panel's foot had on the
    /// newest frame, in points, which places the foot on the next one
    /// (`side`); `None` before the first frame.
    foot: Option<f32>,
}

/// What the operator has typed into the console's forms and no engine
/// holds: the Output panel's destinations and a prompt being written. The
/// shell carries it to the console of the studio that restarts after a
/// change of sources or settings ([`Console::retype`]), so pressing Apply
/// never costs the operator what they typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Typed {
    /// The add-query form.
    query: QueryForm,
    /// The output form.
    output: OutputForm,
}

impl Console {
    /// The console of a studio started from `config`, whose snapshot is
    /// `first` as the window opens (the takes it already counts as dropped
    /// raise no notice).
    pub fn new(config: &StudioConfig, first: &EngineSnapshot) -> Self {
        Self {
            textures: Textures::default(),
            switch: SwitchState::new(config.switcher.to_transition()),
            query_form: QueryForm::default(),
            prompts: PromptReader::of(config),
            output_form: OutputForm::new(
                config.output.rtmp_url.as_deref(),
                config.output.record_path.as_deref(),
            ),
            guard: CloseGuard::default(),
            notices: Notices::new(first),
            alarms: Alarms::new(),
            shown: first.switcher.preview.clone(),
            staged: None,
            suggested: first.director.suggestion.clone(),
            places: Places::default(),
            aspect: config.output.width as f32 / config.output.height.max(1) as f32,
            title: header::studio_title(config),
            fps: config.output.fps,
            sources: false,
            settings: false,
            asked: None,
            locked: None,
            blocked: false,
            closing: false,
            end_in_sight: false,
            foot: None,
        }
    }

    /// Whether the operator pressed Sources since the last call.
    pub fn take_sources(&mut self) -> bool {
        std::mem::take(&mut self.sources)
    }

    /// Whether the operator pressed Settings since the last call.
    pub fn take_settings(&mut self) -> bool {
        std::mem::take(&mut self.settings)
    }

    /// What the operator asked the form that marks areas to ignore to
    /// open on, if they asked for it since the last call. The form is the
    /// shell's to draw: it writes the studio file ([`super::shell`]).
    pub fn take_areas(&mut self) -> Option<Ask> {
        self.asked.take()
    }

    /// Whether the guard let a close request through since the last call:
    /// the window is closing unless whoever asks cancels the request.
    pub fn take_closing(&mut self) -> bool {
        std::mem::take(&mut self.closing)
    }

    /// Turns Sources and Settings off for this studio, with `why` as their
    /// reason (its file cannot be changed from the window), or on again
    /// with `None`.
    pub fn lock(&mut self, why: Option<String>) {
        self.locked = why;
    }

    /// Turns the shortcuts off while another dialog is open over the
    /// console (`true`), or on again.
    pub fn block(&mut self, blocked: bool) {
        self.blocked = blocked;
    }

    /// The output form, for tests that type into it.
    #[cfg(test)]
    pub fn output_form(&mut self) -> &mut OutputForm {
        &mut self.output_form
    }

    /// The add-query form, for tests that type into it.
    #[cfg(test)]
    pub fn query_form(&mut self) -> &mut QueryForm {
        &mut self.query_form
    }

    /// Whether the newest frame had what the Output panel says of how
    /// the output ended in sight: its state, the note of the finish and
    /// the files, none scrolled out of the side panel's foot, and no
    /// form open over the console ([`Self::block`]).
    pub fn end_in_sight(&self) -> bool {
        self.end_in_sight
    }

    /// What the operator has typed into the forms; see [`Typed`].
    pub fn typed(&self) -> Typed {
        Typed {
            query: self.query_form.clone(),
            output: self.output_form.clone(),
        }
    }

    /// Puts back what the operator had `typed` on the console of the studio
    /// this one replaces: the prompt being written, and each of the Output
    /// panel's destinations unless the restart changed the stored one (when
    /// `stream` or `recording` is false), which then shows instead.
    pub fn retype(&mut self, typed: Typed, stream: bool, recording: bool) {
        self.query_form = typed.query;
        if stream {
            self.output_form.rtmp_url = typed.output.rtmp_url;
        }
        if recording {
            self.output_form.record_path = typed.output.record_path;
        }
    }

    /// The notice the status bar shows for `snap`, and whether it reports
    /// a failure.
    pub fn notice(&self, snap: &EngineSnapshot) -> Option<(String, bool)> {
        self.notices.shown(snap)
    }

    /// Raises `text`, a failure when `error`, outside a frame, at egui time
    /// `at`: 0 as the window opens (the config's load warnings), since
    /// egui's clock counts from the app's start, and the time now for a
    /// studio opened later, so it shows for as long as any other notice.
    pub fn raise_at(&mut self, text: String, error: bool, at: f64) {
        self.notices.raise(text, error, at);
    }

    /// Tells the console that the engine has answered every command it
    /// returned so far, and that the snapshots from tick `from_tick` on
    /// show what they did. The app calls it once no reply is outstanding,
    /// with the tick after the newest snapshot published by then: the
    /// engine applies commands at the start of a tick and publishes that
    /// tick's snapshot at its end. A staged shot no snapshot has shown
    /// stays the preview seen only until such a snapshot is drawn (see the
    /// module docs).
    pub fn answered(&mut self, from_tick: u64) {
        if let Some(staged) = &mut self.staged {
            staged.from_tick.get_or_insert(from_tick);
        }
    }

    /// Draws the header bar of `snap` along the top of `ui`, notes a press
    /// of Sources or Settings for the shell and returns the command its
    /// other buttons asked for. The bar is drawn by this alone, so its
    /// tests can draw it without the rest of the console.
    fn header(&mut self, ui: &mut Ui, snap: &EngineSnapshot) -> Option<EngineCommand> {
        let bar = egui::Panel::top("header").frame(bar_frame());
        let pressed = bar.show(ui, |ui| {
            let locked = self.locked.as_deref();
            header::show(ui, snap, &self.title, self.fps, locked)
        });
        self.sources |= pressed.inner.sources;
        self.settings |= pressed.inner.settings;
        pressed.inner.command
    }

    /// Decides on a close request that reached a window of which no
    /// frame is drawn (see the shell's way out): what [`Self::frame`]
    /// decides from the same facts. A request that is held back leaves
    /// the close guard's question open for the next frame that is drawn;
    /// one that may go through is left to the window, which closes
    /// without another frame.
    pub fn unseen_close(&mut self, snap: &EngineSnapshot, quitting: bool) -> Verdict {
        self.guard
            .close_requested(close_guard::output_live(snap), quitting)
    }

    /// Draws one frame of `snap` into `ui` and returns the commands the
    /// operator asked for. `raised` are the notices of the replies that
    /// arrived since the last frame, oldest first. `quitting` says a
    /// termination signal came, so a close request goes through unasked.
    pub fn frame(
        &mut self,
        ui: &mut Ui,
        snap: &EngineSnapshot,
        raised: Vec<(String, bool)>,
        quitting: bool,
    ) -> Vec<EngineCommand> {
        let ctx = ui.ctx().clone();
        theme::ensure(&ctx);
        let now = ctx.input(|i| i.time);
        for (text, error) in raised {
            self.notices.raise(text, error, now);
        }
        self.notices.observe(snap, now);
        self.alarms.observe(snap);
        let notice = self.notice(snap);
        let events = ctx.input(|i| i.events.clone());
        if keys::drops_focus(&events) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        let live = close_guard::output_live(snap);
        self.guard.observe(live, quitting);
        if ctx.input(|i| i.viewport().close_requested()) {
            match self.guard.close_requested(live, quitting) {
                Verdict::KeepOpen => ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose),
                Verdict::Close => self.closing = true,
            }
        }
        let paused =
            ctx.egui_wants_keyboard_input() || self.guard.question().is_some() || self.blocked;
        let ids: Vec<ShotId> = snap.shots.iter().map(|s| s.id.clone()).collect();
        let idle = !snap.switcher.in_transition;
        let mut seen = self.shown.clone();
        let suggested = self.suggested.clone();
        let mut commands = Vec::new();
        // The keys that follow a release of the button in this frame.
        let mut late = Vec::new();
        // Before anything is drawn, and keys and buttons in the order in
        // which they came: a press was aimed at what the frames before
        // drew, and follows what was pressed before it.
        let primary = egui::PointerButton::Primary;
        let background = egui::LayerId::background();
        let (looked, clicked) =
            ctx.input(|i| (i.pointer.interact_pos(), i.pointer.button_clicked(primary)));
        let reach = ctx.options(|o| o.input_options.max_click_dist);
        self.places.begin(looked, reach, clicked);
        for event in &events {
            if let Some((at, pressed)) = places::primary(event) {
                let over = match ctx.layer_id_at(at) {
                    // egui gives a press under a hover text to nothing.
                    Some(layer) if layer.order == egui::Order::Tooltip => Over::Hint,
                    // A press on a menu, a question or a form is not
                    // one on the tiles under it.
                    Some(layer) if layer != background => Over::Afloat,
                    _ => Over::Nothing,
                };
                self.places.button(now, at, over, pressed);
                continue;
            }
            let Some(action) = keys::action(event, paused) else {
                continue;
            };
            let counts = match action {
                // A number means the shot that the operator read it on.
                keys::Action::Preview(tile) => self.places.key(now, tile, ids.get(tile)),
                // A take right after a press that did not count was
                // meant for the shot that the press did not stage.
                keys::Action::Cut | keys::Action::Auto => !self.places.missed_lately(),
            };
            if !counts {
                continue;
            }
            if self.places.let_go() {
                // It follows a click that is judged only as the frame
                // is drawn.
                late.push(action);
            } else {
                keyed(action, &ids, idle, &mut seen, &mut commands);
            }
        }
        let said = self.places.take_missed();
        commands.extend(self.header(ui, snap));
        egui::Panel::bottom("status")
            .frame(bar_frame())
            .show(ui, |ui| {
                for cause in alarms::show(ui, &self.alarms) {
                    self.alarms.acknowledge(&cause);
                }
                let notice = notice.as_ref().map(|(text, error)| (text.as_str(), *error));
                panels::status_bar(ui, snap, paused, notice);
            });
        for command in self.side(ui, snap, suggested.as_ref()) {
            // Accept is a take as CUT and AUTO are, see below.
            if !takes(&command) || self.places.take_clicked(now) {
                commands.push(command);
            }
        }
        let central = egui::Frame::central_panel(ui.style())
            .fill(theme::BACKGROUND)
            .inner_margin(16);
        egui::CentralPanel::default().frame(central).show(ui, |ui| {
            header::stopped_banner(ui, snap);
            let height = (ui.available_height() * 0.55).clamp(160.0, 720.0);
            let switched = switching::show(
                ui,
                snap,
                &seen,
                &mut self.switch,
                &mut self.textures,
                self.aspect,
                height,
            );
            for command in switched {
                // As for the keys: CUT or AUTO right after a press that
                // did not count was meant for the shot that it did not
                // stage.
                if !takes(&command) || self.places.take_clicked(now) {
                    commands.push(command);
                }
            }
            ui.add_space(14.0);
            ui.label(theme::caps(ui, "Shots"));
            commands.extend(multiview::show(
                ui,
                snap,
                &mut self.textures,
                self.aspect,
                &mut self.asked,
                &mut self.places,
            ));
        });
        let found = self.places.take_missed();
        if !late.is_empty() {
            // The click is judged and its commands are sent first: a
            // take that follows it has seen what it staged, and takes
            // nothing when it did not count.
            seen = seen_after(&commands, idle, seen);
            for action in late {
                if !(found && matches!(action, keys::Action::Cut | keys::Action::Auto)) {
                    keyed(action, &ids, idle, &mut seen, &mut commands);
                }
            }
        }
        if said || found {
            // This frame's status bar is drawn: the next one says it.
            self.notices.raise(places::MOVED.into(), true, now);
        }
        if let Some(question) = self.guard.question()
            && let Some(answer) = close_guard::show(&ctx, question)
        {
            match self.guard.answer(answer) {
                Some(Question::Close) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Some(Question::Stop) => commands.push(EngineCommand::StopOutput),
                None => {}
            }
        }
        match commands.iter().rev().find(|c| switches(c)) {
            Some(EngineCommand::SetPreview { shot }) if idle => {
                self.staged = Some(Staged {
                    shot: shot.clone(),
                    from_tick: None,
                });
            }
            Some(_) => self.staged = None,
            None => {
                if self.staged.as_ref().is_some_and(|s| s.shown_by(snap)) {
                    self.staged = None;
                }
            }
        }
        self.shown = match &self.staged {
            Some(staged) => Some(staged.shot.clone()),
            None => snap.switcher.preview.clone(),
        };
        self.suggested = snap.director.suggestion.clone();
        self.textures.retain(|name| {
            name.starts_with("monitor/")
                || name
                    .strip_prefix("tile/")
                    .is_some_and(|id| ids.iter().any(|s| s.0 == id))
        });
        commands
    }
}

#[cfg(test)]
mod tests;
