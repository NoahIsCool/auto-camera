//! The operator window's application state and frame loop.
//!
//! Each frame [`OperatorApp`] takes the newest engine snapshot (an `Arc`,
//! never blocking the engine), has the [`Console`] draw it (shortcuts,
//! panels, monitors, multiview, the status bar's notice), and posts every
//! command the operator asked for. Commands are posted, not sent: their
//! replies are polled on later frames ([`OperatorApp::poll`]), so a slow
//! command never freezes the window, and the notices they deserve go to
//! the console with the next frame ([`super::notices`]). Once no reply is
//! outstanding, the app tells the console from which snapshot tick on
//! everything it sent shows ([`Console::answered`]): the engine applies
//! commands at the start of a tick and publishes that tick's snapshot at
//! its end, so the snapshot read after the last reply may still predate
//! them, but the next tick's cannot. The window repaints at about the
//! monitor rate while the engine runs.
//!
//! The config's load warnings (a missing `schema` key) open the studio as
//! a notice in the status bar, raised by the shell with whatever else it
//! has to say about the studio it opened ([`OperatorApp::raise`]). The show
//! in the reply to Save show goes to the [`ShowSaver`], which writes it off
//! this thread and raises its notice once written ([`super::save`]).
//!
//! When the operator changes the sources or the settings, the shell
//! restarts the studio ([`super::shell`]) and takes from this app what must
//! survive that: the engine's show as it stands ([`OperatorApp::export`],
//! the one command the app waits for, since the engine is about to be
//! stopped) and what is typed in the forms ([`OperatorApp::typed`]). The
//! wait has three ends ([`Exported`]), and the shell must tell them apart:
//! an engine that has stopped has no show left to lose, while one that
//! runs and does not answer still holds it, so restarting that one would
//! throw the operator's work away behind their back.
//!
//! A restart also takes how the output ended, which the stopped engine
//! alone knew ([`OperatorApp::recall`]), and gives it to the app of the
//! studio that starts ([`OperatorApp::recalling`]). That app lays it over
//! every snapshot it reads, for a frame and for its own shutdown, until
//! its engine's output has a session of its own ([`super::recall`]): the
//! Output card goes on saying where the show's recording is, and the
//! farewell of a window closed later still knows what its operator has
//! read of that end, before the restart and after.
//!
//! An output session the engine cannot hold awake (no `caffeinate` on this
//! platform, or one that cannot start or ends early) is noted on stderr and
//! in the log each time the output view turns to it, and so is a hold that
//! followed and has lasted ([`crate::awake::SessionNotes`]).
//!
//! An engine that hangs publishes nothing, so its last snapshot would be
//! drawn as if live for good. The app therefore times the snapshots it
//! reads ([`watchdog`]): when the newest has stayed the same for over two
//! seconds while it says the engine runs, a red banner across the top of
//! the window says that the engine has stopped responding, until a new
//! snapshot comes; both changes are noted on stderr and in the log.
//!
//! Closing the window shuts the engine down, which finishes a running
//! recording before the process exits; while the output is live the
//! console asks first ([`super::close_guard`]). A termination signal
//! (Ctrl-C in the terminal, `SIGTERM`, `SIGHUP`; [`crate::signals`]) closes
//! the window the same way, without asking. Shutting down waits for the
//! engine, for up to half a minute when a part of it hangs, so the shell
//! does it behind a notice once the console has let a close request
//! through ([`OperatorApp::take_closing`], [`super::shell`]). A shutdown
//! says how the output ended when the operator has not had that in
//! front of them ([`super::farewell`]; every frame tells its witness
//! what it shows, and whether the window is the one in front): on
//! stderr, and to its caller, which is how a window that the operator
//! closed can say it before it goes.

mod watchdog;

use std::sync::Arc;
use std::time::{Duration, Instant};

use ac_core::{Rect, SourceId};
use ac_engine::runtime::SHUTDOWN_TIMEOUT;
use ac_engine::{
    CommandReply, Engine, EngineCommand, EngineHandle, EngineSnapshot, PendingReply, Show,
    StudioConfig,
};
use eframe::egui;

use super::areas::Ask;
use super::close_guard::{self, Verdict};
use super::console::{Console, Typed};
use super::farewell::{self, Farewell, Witness};
use super::notices::notice_for;
use super::recall::Recalled;
use super::save::ShowSaver;
use crate::awake::{self, SessionNotes};
use crate::show::ShowTarget;
use crate::signals::QuitSignal;
use watchdog::Watchdog;

/// Repaint interval while running (about 30 Hz, the monitor rate).
const REPAINT: Duration = Duration::from_millis(30);

/// How long [`OperatorApp::export`] waits for the engine's show. An engine
/// that runs answers within a tick; one that is busy (a slow disk, a
/// machine under load) may take a second or two, and its show is worth
/// that wait, which the window has announced ([`super::shell`]). Past this
/// the engine counts as not answering.
const EXPORT_WAIT: Duration = Duration::from_secs(5);

/// How long [`OperatorApp::export`] waits, once the engine has answered,
/// for the snapshot of the tick it answered in.
const SETTLE_WAIT: Duration = Duration::from_secs(1);

/// What came of asking the engine for its show ([`OperatorApp::export`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Exported {
    /// The show as the engine holds it now.
    Show(Box<Show>),
    /// The engine has stopped: its thread has ended, so there is no show
    /// to ask for and none that a restart could lose.
    Stopped,
    /// The engine runs, as far as anyone can tell, and did not answer in
    /// time: it still holds the show.
    Silent,
}

/// The operator window; see the module docs.
pub struct OperatorApp {
    /// The engine, until the window closes.
    engine: Option<Engine>,
    /// Commands and snapshots.
    handle: EngineHandle,
    /// What the window draws and reads.
    console: Console,
    /// Replies not yet arrived, with their command names.
    pending: Vec<(&'static str, PendingReply)>,
    /// Termination signals; when one has come the window closes.
    quit: QuitSignal,
    /// Notes on output sessions that are not held awake.
    awake: SessionNotes,
    /// Where notes go: stderr and the log ([`awake::log`]); tests collect
    /// them.
    log: Box<dyn FnMut(&str)>,
    /// Writes the shows Save show exports.
    saver: ShowSaver,
    /// Says when the engine has stopped responding.
    watchdog: Watchdog,
    /// The time now, for the watchdog: the system's monotonic clock;
    /// tests give readings of their own.
    now: Box<dyn Fn() -> Instant>,
    /// How long [`Self::export`] waits for the show: [`EXPORT_WAIT`]; tests
    /// of an engine that does not answer wait less.
    export_wait: Duration,
    /// What the frames showed of the output's end, for the farewell.
    witness: Witness,
    /// How the output ended in the engine that this app's engine
    /// replaced, laid over each snapshot read here until the output has a
    /// session of its own.
    recalled: Recalled,
    /// What the studio that replaces this one recalls of its output:
    /// how it had ended when this app was shut down.
    ended: Recalled,
    /// Where a farewell goes whose words the log has already
    /// ([`Self::shutdown`]): stderr; tests collect them.
    stderr: Box<dyn FnMut(&str)>,
    /// How long [`Self::shutdown`] waits for the engine:
    /// [`SHUTDOWN_TIMEOUT`]; tests of an engine that does not stop wait
    /// less.
    shutdown_wait: Duration,
}

impl std::fmt::Debug for OperatorApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OperatorApp")
            .field("pending", &self.pending.len())
            .field("console", &self.console)
            .finish_non_exhaustive()
    }
}

impl OperatorApp {
    /// An app driving `engine`, which was started from `config`.
    pub fn new(engine: Engine, config: &StudioConfig) -> Self {
        let handle = engine.handle();
        Self {
            console: Console::new(config, &handle.snapshot()),
            handle,
            engine: Some(engine),
            pending: Vec::new(),
            quit: QuitSignal::new(),
            awake: SessionNotes::default(),
            log: Box::new(awake::log),
            saver: ShowSaver::default(),
            watchdog: Watchdog::default(),
            now: Box::new(Instant::now),
            export_wait: EXPORT_WAIT,
            witness: Witness::default(),
            recalled: Recalled::default(),
            ended: Recalled::default(),
            stderr: Box::new(|line| eprintln!("auto-camera: {line}")),
            shutdown_wait: SHUTDOWN_TIMEOUT,
        }
    }

    /// The same app, saving shows to `target` (or saying why it cannot).
    pub fn with_show_target(mut self, target: Result<ShowTarget, String>) -> Self {
        self.saver = ShowSaver::new(target);
        self
    }

    /// The same app, closing its window once `quit` is requested.
    pub fn with_quit(mut self, quit: QuitSignal) -> Self {
        self.quit = quit;
        self
    }

    /// Raises `text` in the status bar, a failure when `error`, at egui
    /// time `at`: 0 as the window opens (egui's clock counts from the
    /// app's start), the time now for a studio opened later, so that it
    /// shows for as long as any other notice.
    pub fn raise(&mut self, text: String, error: bool, at: f64) {
        self.console.raise_at(text, error, at);
    }

    /// Whether the operator pressed Sources since the last call.
    pub fn take_sources(&mut self) -> bool {
        self.console.take_sources()
    }

    /// Whether the operator pressed Settings since the last call.
    pub fn take_settings(&mut self) -> bool {
        self.console.take_settings()
    }

    /// Whether the console let a close request through since the last
    /// call ([`Console::take_closing`]).
    pub fn take_closing(&mut self) -> bool {
        self.console.take_closing()
    }

    /// Turns Sources and Settings off with `why` as the reason (the
    /// studio's file cannot be changed from the window), or on with `None`.
    pub fn lock(&mut self, why: Option<String>) {
        self.console.lock(why);
    }

    /// Turns the shortcuts off while a form (the source picker, the
    /// Settings panel) is open over the console, or on again.
    pub fn block(&mut self, blocked: bool) {
        self.console.block(blocked);
    }

    /// Asks the engine for its show as it stands (the queries, the
    /// director's mode and profile, the transition) and waits up to
    /// [`EXPORT_WAIT`] for the answer; see [`Exported`] for what can come
    /// of it.
    ///
    /// The engine answers at the start of a tick and publishes that tick's
    /// snapshot at its end. This waits for that snapshot too (briefly: the
    /// engine has just shown that it ticks), so that what is read next
    /// shows every command sent before this call: an output whose start
    /// was still on its way is live by then.
    pub fn export(&self) -> Exported {
        if self.engine.is_none() {
            return Exported::Stopped;
        }
        let reply = self.handle.post(EngineCommand::ExportShow);
        match reply.wait(self.export_wait) {
            Ok(CommandReply::Show(show)) => {
                let seen = self.handle.snapshot().tick;
                self.handle.wait_until(SETTLE_WAIT, |s| s.tick > seen);
                Exported::Show(show)
            }
            _ if self.ended() => Exported::Stopped,
            _ => Exported::Silent,
        }
    }

    /// Whether the engine's thread has ended: its last snapshot says so, or
    /// its end of the command channel is closed, which a command sent now
    /// is told at once. A thread that only hangs keeps the channel open.
    fn ended(&self) -> bool {
        let probe = self.handle.post(EngineCommand::ExportShow);
        !self.handle.snapshot().running || matches!(probe.try_get(), Some(Err(_)))
    }

    /// Makes [`Self::export`] wait `wait` for the show, for tests of an
    /// engine that does not answer.
    #[cfg(test)]
    pub fn wait_for_show(&mut self, wait: Duration) {
        self.export_wait = wait;
    }

    /// Makes [`Self::shutdown`] wait `wait` for the engine, for tests of
    /// an engine that does not stop.
    #[cfg(test)]
    pub fn wait_for_stop(&mut self, wait: Duration) {
        self.shutdown_wait = wait;
    }

    /// Whether the output has something to lose, as the engine's newest
    /// snapshot tells it ([`close_guard::output_live`]): what the shell
    /// asks before it opens a form that ends in a restart, and before it
    /// restarts.
    pub fn output_live(&self) -> bool {
        close_guard::output_live(&self.handle.snapshot())
    }

    /// What the operator asked the form that marks areas to ignore to
    /// open on, if they asked for it since the last call.
    pub fn take_areas(&mut self) -> Option<Ask> {
        self.console.take_areas()
    }

    /// The engine's newest snapshot: what the form that marks areas to
    /// ignore is drawn over.
    pub fn snapshot(&self) -> Arc<EngineSnapshot> {
        self.handle.snapshot()
    }

    /// Puts to use the areas the operator marked: for each source named
    /// its new list whole ([`EngineCommand::SetIgnored`]). A list the
    /// engine refuses is said in the status bar, as for any command.
    pub fn mark(&mut self, areas: Vec<(SourceId, Vec<Rect>)>) {
        for (source, areas) in areas {
            self.post(EngineCommand::SetIgnored { source, areas });
        }
    }

    /// The areas each source ignores, as the engine's newest snapshot
    /// tells them: what the old studio started again after a change that
    /// did not start is given back, since no show holds them.
    pub fn ignored(&self) -> Vec<(SourceId, Vec<Rect>)> {
        let snap = self.handle.snapshot();
        let of = |s: &ac_engine::SourceView| (s.id.clone(), s.ignore.clone());
        snap.sources.iter().map(of).collect()
    }

    /// Whether the operator has the program's sound muted, as the
    /// engine's newest snapshot tells it: what a restart of the engine
    /// carries over with [`Self::mute`], since no show holds it. A studio
    /// without program sound has nothing muted, whatever its engine was
    /// told.
    pub fn muted(&self) -> bool {
        let out = &self.handle.snapshot().output;
        out.has_sound && out.muted
    }

    /// Mutes the program's sound of an engine just started, without
    /// waiting for it: the engine takes its commands in order, so the
    /// mute is on before anything the operator asks of it next.
    pub fn mute(&self) {
        let _ = self.handle.post(EngineCommand::MuteProgram { muted: true });
    }

    /// What the operator has typed into the console's forms.
    pub fn typed(&self) -> Typed {
        self.console.typed()
    }

    /// Puts back what the operator had `typed` on the console this one
    /// replaces; see [`Console::retype`].
    pub fn retype(&mut self, typed: Typed, stream: bool, recording: bool) {
        self.console.retype(typed, stream, recording);
    }

    /// What the studio that replaces this one takes over of its output,
    /// once this app was shut down: how the output had ended, if it had
    /// ([`Recalled`]), and what this app's frames showed of that end.
    pub fn recall(&mut self) -> (Recalled, Witness) {
        let witness = std::mem::take(&mut self.witness).carried();
        (std::mem::take(&mut self.ended), witness)
    }

    /// Takes over what the app of the studio this one replaces gave with
    /// [`Self::recall`]: until this engine's output has a session, every
    /// snapshot read here shows how the output ended there, and the
    /// witness goes on from what the operator had read of it.
    pub fn recalling(&mut self, (recalled, witness): (Recalled, Witness)) {
        self.recalled = recalled;
        self.witness = witness;
    }

    /// The engine's handle, for tests that drive the engine behind the
    /// window.
    #[cfg(test)]
    pub fn handle(&self) -> EngineHandle {
        self.handle.clone()
    }

    /// The console, for tests that fill in its forms.
    #[cfg(test)]
    pub fn console_mut(&mut self) -> &mut Console {
        &mut self.console
    }

    /// Posts `command`; its reply is collected by [`Self::poll`].
    fn post(&mut self, command: EngineCommand) {
        let name = command.name();
        self.pending.push((name, self.handle.post(command)));
    }

    /// Collects arrived replies; returns the notices they deserve, oldest
    /// first.
    fn poll(&mut self) -> Vec<(String, bool)> {
        let mut raised = Vec::new();
        self.pending.retain(|(name, reply)| match reply.try_get() {
            Some(Ok(CommandReply::Show(show))) => {
                raised.extend(self.saver.save(*show));
                false
            }
            Some(r) => {
                raised.extend(notice_for(name, &r));
                false
            }
            None => true,
        });
        raised.extend(self.saver.poll());
        raised
    }

    /// Stops the engine (idempotent). Returns how the output ended when
    /// the operator has not had that in front of them ([`farewell::of`])
    /// and prints it on stderr. The log has its own lines of an output
    /// that ended, from its watcher; of one that had not ended when the
    /// engine was given up it has these. `None` when no engine was left
    /// to stop, and when there is nothing new to say of its output.
    ///
    /// The output is the one the frames showed: an engine that had no
    /// session of its own ends with the end it recalled, so what is said
    /// here and what the next studio recalls ([`Self::recall`]) are of
    /// the show the operator stopped before the restart.
    pub fn shutdown(&mut self) -> Option<Farewell> {
        let engine = self.engine.take()?;
        let before = self.recalled.over(self.handle.snapshot());
        let (last, unstopped) = match engine.shutdown_within(self.shutdown_wait) {
            Ok(report) => (report.final_snapshot, None),
            Err(e) => {
                eprintln!("auto-camera: engine shutdown: {e}");
                tracing::error!("engine shutdown: {e}");
                // Whatever the engine published last: its own last
                // words when its thread died, how the output ended
                // when it hangs behind that, and else what it showed
                // when it stopped answering.
                (self.handle.snapshot(), Some(e.to_string()))
            }
        };
        let last = self.recalled.over(last);
        self.ended = Recalled::of(&last.output);
        let farewell = farewell::of(&before, &last, unstopped.as_deref(), &self.witness);
        let said = farewell.as_ref();
        let open = said.is_some_and(|said| said.open);
        for line in said.map(Farewell::lines).unwrap_or_default() {
            match open {
                true => (self.log)(&line),
                false => (self.stderr)(&line),
            }
        }
        farewell
    }

    /// Whether a close request that no frame will see is to be held
    /// back: the output is live and nothing lets a close through unasked
    /// ([`Console::unseen_close`]). The close guard's question is then
    /// open for the next frame that is drawn. The snapshot is read as it
    /// is: an end recalled from before a restart is no live output.
    pub fn holds_unseen_close(&mut self) -> bool {
        let quitting = self.quit.requested();
        let snap = self.handle.snapshot();
        self.console.unseen_close(&snap, quitting) == Verdict::KeepOpen
    }

    /// Draws one frame into `ui`; asks the window to close once a
    /// termination signal came (closing shuts the engine down).
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let quitting = self.quit.requested();
        if quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let raised = self.poll();
        // Read after the replies arrived (see the module docs), with
        // the end of an output recalled from before a restart.
        let snap = self.recalled.over(self.handle.snapshot());
        if self.pending.is_empty() {
            self.console.answered(snap.tick + 1);
        }
        let now = (self.now)();
        if let Some(note) = self.awake.note(&snap.output.keep_awake, now) {
            (self.log)(&note);
        }
        if let Some(change) = self.watchdog.observe(snap.tick, snap.running, now) {
            (self.log)(&change.note());
        }
        if self.watchdog.stalled() {
            // Above the console, which draws the last snapshot as ever.
            watchdog::banner(ui);
        }
        for command in self.console.frame(ui, &snap, raised, quitting) {
            self.post(command);
        }
        // After the console: it knows what this frame had in sight. And
        // only in the window that is in front: one that is not is drawn
        // all the same, behind whatever the operator works in.
        let in_front = ctx.input(|i| i.focused);
        let on_screen = in_front && self.console.end_in_sight();
        self.witness.frame(&snap, now, on_screen);
        ctx.request_repaint_after(REPAINT);
    }
}

impl eframe::App for OperatorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

impl Drop for OperatorApp {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests;
