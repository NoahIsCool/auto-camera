//! The window's outer state: the source picker before a studio exists, the
//! operator console once one runs, and the switch from one studio to the
//! next when the operator changes its sources or its settings.
//!
//! # Theory
//!
//! A bare launch without a studio file opens the window on the source
//! picker ([`super::picker`]). Over a running studio the console's Sources
//! button opens the same picker and its Settings button the Settings panel
//! ([`super::settings`]). Either way Apply goes through one path
//! ([`Shell::open`], with the steps in [`restart`]):
//!
//! 1. the running engine is asked for what the operator built in the
//!    window (its show: prompts, the director's mode, the transition), and
//!    the console for what they typed (the Output panel's destinations, a
//!    prompt being written); an engine that runs and does not answer keeps
//!    its show, so the change stops here and the form says so;
//! 2. the change is written into the studio file ([`crate::setup::save`]),
//!    which refuses a result that would not load, leaving the file as it
//!    was;
//! 3. the file is read as a launch reads it and the show is laid over it
//!    ([`crate::setup::lay_over`]);
//! 4. the running engine, if any, is shut down, and a new one is started
//!    with a console of its own, which gets back what was typed.
//!
//! No recording is cut short by this: the header's two buttons are off
//! while the output is live, and since a button drawn off is no guard, the
//! press that opens a form and the Apply that restarts each ask again
//! ([`forms`]), and say why nothing happened.
//!
//! Steps 2 to 4 run on the window's thread and can take seconds, so the
//! frame in which Apply was pressed only says that the studio is
//! restarting, and the next one does the work ([`busy`]); Try again on the
//! trouble card, which starts an engine too, goes the same way.
//!
//! Until step 4 the old studio runs on, so a mistake in a form never takes
//! the program off. If the new engine does not start, the studio file is
//! put back as it was ([`crate::setup::restore`]) and the old studio is
//! started again with what the operator had built, so a setting that does
//! not work here (a detector that will not load) costs a restart and
//! nothing else; the form stays open with the reason. Should the old
//! studio not start again either, the window goes to its trouble card,
//! which says that no studio runs now and gives both reasons
//! ([`recover`]).
//!
//! A third form goes another way: the one that marks areas of a camera's
//! picture to ignore ([`super::areas`], held here in [`marking`]). The
//! engine takes those by command, so its Apply restarts nothing, and it
//! opens and applies while the output is live. What it marked is kept by
//! every restart above, for each camera that stayed.
//!
//! # Which file
//!
//! The picker and the Settings panel write the studio file that is open:
//! the one the launch read, or the one a show it opened lies over
//! ([`Opened::file`]), and for a window opened without any, the file the
//! launch named ([`Launch::config`]). Two studios are not changed from the
//! window, and their Sources and Settings buttons are off with the reason:
//! the demo (`--demo`), which is the app's own file and no operator's
//! studio, and a studio written as JSON, which cannot be edited in place
//! with its comments kept.
//!
//! The first engine that starts gets the run's [`EngineOptions`] (the trace
//! and detection log of `--trace` and `--record-detections`); an engine
//! started after it gets the defaults, so those files cover the first
//! studio only.
//!
//! # When no studio can be opened
//!
//! A launch whose config does not load, or whose engine does not start,
//! still opens the window, on a card that says what is wrong and offers
//! the ways out that fit ([`trouble`]): the same two forms on the studio
//! file, a fresh studio in its place, or reading it again. What each way
//! does to the window's state is in [`recover`]. The card is drawn only
//! while no studio runs and no form is open, and a form opened from it has
//! a Cancel that leads back to it.
//!
//! # Closing
//!
//! Closing shuts the engine down in order, behind a notice, and a window
//! that the operator closed in mid-show stays up to say how the output
//! ended when that needs a look: see [`leaving`], also for a close request
//! that reaches a window which is minimized or covered, and so not drawn.
//!
//! # Invariants
//!
//! * At most one engine runs, and the old one has stopped before the new
//!   one starts (they would open the same cameras).
//! * While a form is open over a studio, the console's shortcuts are off,
//!   so a key typed at the form never cuts.
//! * A studio whose output is live is never restarted from the window.
//! * A failed Apply leaves the studio file byte for byte as it was.
//! * At most one form is open, and none opens over another.
//! * There is a trouble card only while no studio runs: whatever starts a
//!   studio takes the card away.
//! * The window always has a way on: the console, a form, or a card (the
//!   trouble card, or on the way out the farewell card).

mod busy;
mod card;
mod forms;
mod leaving;
mod marking;
mod open;
mod recover;
mod restart;
mod trouble;

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use ac_engine::{Engine, EngineOptions, StudioConfig};
use eframe::egui;

use self::leaving::Parting;
use super::app::OperatorApp;
use super::areas::AreasForm;
use super::close_guard;
use super::header;
use super::picker::{self, Picker};
use super::settings::{self, Panel};
use super::theme;
use crate::logs::Watch;
use crate::setup::Change;
use crate::show::ShowTarget;
use crate::signals::QuitSignal;
use busy::{Job, Pending};
use card::dialog;
use forms::Answer;
use trouble::{Trouble, Way};

pub use open::{Launch, Opened, Start, load};
pub use trouble::Kind;

/// What the shell needs to open studios; see the module docs.
#[derive(Debug)]
pub struct Setup {
    /// What the launch asked the window to open, which Try again reads
    /// once more; its config is also the studio file the picker writes
    /// when the window opens without one.
    pub launch: Launch,
    /// `--save-show`, for the Save show of a studio opened here.
    pub save_show: Option<PathBuf>,
    /// The folder shows are saved in by default
    /// ([`crate::show::shows_dir`]), or why there is none.
    pub shows: Result<PathBuf, String>,
    /// What a window without a studio says above its picker when the app's
    /// own folder was not found ([`crate::home::Settled::lost`]): the
    /// studio made here will be a new one, somewhere else than the
    /// operator's.
    pub lost: Option<String>,
    /// The run's engine options, kept until an engine has started with
    /// them.
    pub options: Option<EngineOptions>,
    /// How the picker lists cameras.
    pub lister: picker::Lister,
    /// How the Settings panel lists audio inputs.
    pub audio: settings::Lister,
}

/// How the window ended, for the run's exit status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ended {
    /// What stood in the way of a studio, when the window was closed with
    /// its trouble card still to be dealt with.
    pub trouble: Option<Kind>,
    /// Whether an engine started at any time while the window was open.
    pub started: bool,
}

/// A running studio: its console (which owns the engine), its log watcher,
/// and what a restart needs to know about it.
struct Studio {
    /// The console and engine.
    app: OperatorApp,
    /// Its name in the window title.
    title: String,
    /// Logs the engine's notes while it runs.
    _watch: Watch,
    /// What it was started from.
    parts: Parts,
}

/// What a studio is started from.
struct Parts {
    /// The config its engine starts with.
    config: StudioConfig,
    /// The studio file's config as read for it, before any show was laid
    /// over it.
    base: StudioConfig,
    /// Where it saves shows, or why it cannot.
    show: Result<ShowTarget, String>,
}

/// The window's state; see the module docs.
pub struct Shell {
    /// The running studio, if any.
    studio: Option<Studio>,
    /// The source picker, while it is open.
    picker: Option<Picker>,
    /// The Settings panel, while it is open.
    settings: Option<Panel>,
    /// The form that marks areas to ignore, while it is open
    /// ([`marking`]).
    areas: Option<AreasForm>,
    /// The areas that are in use and not in the studio file
    /// ([`marking::Unkept`]).
    unkept: Vec<marking::Unkept>,
    /// What stands in the way of a studio, while none could be opened: the
    /// card drawn when no form is open.
    trouble: Option<Trouble>,
    /// The open picker is making a fresh studio: the studio file there now
    /// is moved aside when it applies.
    fresh: bool,
    /// What the next frame does before it draws, which the frame that
    /// asked for it says on its notice ([`busy`]).
    job: Pending,
    /// A close request went through: the engine is shut down at the start
    /// of the next frame, behind the closing notice, and the window closes
    /// after it, unless it stays to say how the output ended. Never unset.
    leaving: bool,
    /// The card on which the window stays up to say how the output ended
    /// in the studio that closing shut down ([`leaving`]).
    parting: Option<Parting>,
    /// The studio file Sources and Settings write, or why the window
    /// cannot change it.
    file: Result<PathBuf, String>,
    /// How studios are opened.
    setup: Setup,
    /// Termination signals.
    quit: QuitSignal,
    /// The window title last asked for.
    titled: String,
    /// Whether an engine has started in this window.
    started: bool,
    /// Where the window says how it ended, once.
    ended: Option<Sender<Ended>>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("studio", &self.studio.is_some())
            .field("picker", &self.picker)
            .field("settings", &self.settings)
            .field("areas", &self.areas)
            .field("unkept", &self.unkept.len())
            .field("trouble", &self.trouble)
            .field("fresh", &self.fresh)
            .field("job", &self.job)
            .field("leaving", &self.leaving)
            .field("parting", &self.parting)
            .field("file", &self.file)
            .field("setup", &self.setup)
            .finish()
    }
}

impl Shell {
    /// A shell on `start`, opening studios with `setup` and closing on
    /// `quit`. A [`Start::Studio`] starts its engine here; when that does
    /// not start, or the launch's config did not load
    /// ([`Start::Unloaded`]), the shell is on its trouble card.
    pub fn new(start: Start, setup: Setup, quit: QuitSignal) -> Self {
        let mut shell = Self {
            studio: None,
            picker: None,
            settings: None,
            areas: None,
            unkept: Vec::new(),
            trouble: None,
            fresh: false,
            job: Pending::default(),
            leaving: false,
            parting: None,
            file: Ok(setup.launch.config.clone()),
            setup,
            quit,
            titled: String::new(),
            started: false,
            ended: None,
        };
        match start {
            Start::Studio(opened) => shell.start(*opened, 0.0),
            Start::Picker => shell.picker = shell.new_picker(false),
            Start::Unloaded(error) => recover::unloaded(&mut shell, &error),
        }
        shell.titled = shell.title();
        shell
    }

    /// The same shell, saying how it ended to `ended` as the window goes.
    pub fn reporting(mut self, ended: Sender<Ended>) -> Self {
        self.ended = Some(ended);
        self
    }

    /// Starts the studio `opened` at egui time `now`: its engine, and a
    /// console that opens saying how the studio was opened (its saved
    /// show laid over it) and the loader's warnings. When the engine does
    /// not start, the window is on its trouble card instead.
    fn start(&mut self, opened: Opened, now: f64) {
        let Opened {
            config,
            warnings,
            notes,
            show,
            file,
            base,
        } = opened;
        self.file = file;
        match self.run(Parts { config, base, show }) {
            Ok(mut studio) => {
                if let Some(text) = restart::opening_notice(notes, &warnings) {
                    studio.app.raise(text, false, now);
                }
                // Nothing at a launch; after Try again on the trouble
                // card, the areas the window could not save.
                marking::hand_on(&mut self.unkept, &mut studio);
                self.studio = Some(studio);
                self.trouble = None;
            }
            Err(why) => {
                eprintln!("auto-camera: the studio did not start: {why}");
                tracing::error!("the studio did not start: {why}");
                self.trouble = Some(Trouble::start(&why, &self.file));
            }
        }
    }

    /// A studio running an engine started from `parts`, with the run's
    /// options when no engine has had them yet; the error says why the
    /// engine did not start.
    fn run(&mut self, parts: Parts) -> Result<Studio, String> {
        let options = self.setup.options.clone().unwrap_or_default();
        let engine =
            Engine::start_with(parts.config.clone(), options).map_err(|e| e.to_string())?;
        // An engine has the run's trace and detection log now: letting go
        // of them here closes each file when that engine stops.
        self.setup.options = None;
        self.started = true;
        let locked = self.file.as_ref().err().cloned();
        Ok(studio(engine, parts, locked, &self.quit))
    }

    /// The window title for the studio running now, the open form's, or
    /// the app's alone on the trouble card.
    pub fn title(&self) -> String {
        match (&self.studio, &self.settings, &self.picker) {
            (Some(s), ..) => format!("Auto Camera · {}", s.title),
            (None, Some(_), _) => "Auto Camera · Settings".into(),
            (None, None, Some(_)) => "Auto Camera · Sources".into(),
            (None, None, None) => "Auto Camera".into(),
        }
    }

    /// Whether a studio runs.
    #[cfg(test)]
    pub fn running(&self) -> bool {
        self.studio.is_some()
    }

    /// Whether the picker is open.
    #[cfg(test)]
    pub fn picking(&self) -> bool {
        self.picker.is_some()
    }

    /// Applies `change` (see the module docs); the error says why the
    /// studio did not change.
    fn open(&mut self, change: &Change, ctx: &egui::Context) -> Result<(), String> {
        let path = self.file.clone()?;
        let now = ctx.input(|i| i.time);
        recover::apply(self, &path, change, now)
    }

    /// Does `job`, which the frame before announced. A change that could
    /// not be applied leaves its form open with the reason.
    fn work(&mut self, job: Job, ctx: &egui::Context) {
        let change = match job {
            Job::Apply(change) => change,
            Job::Retry => return recover::take(self, Way::Retry, ctx.input(|i| i.time)),
            Job::Close => return self.leave(ctx),
        };
        match self.open(&change, ctx) {
            Ok(()) => self.close_forms(),
            Err(e) => {
                eprintln!("auto-camera: {e}");
                tracing::error!("{e}");
                // Cancel stays while there is something to go back to.
                let back = self.studio.is_some() || self.trouble.is_some();
                if let Some(picker) = &mut self.picker {
                    picker.fail(e, back);
                } else if let Some(panel) = &mut self.settings {
                    panel.fail(e, back);
                }
            }
        }
    }

    /// Draws one frame into `ui`: the console, a form over it, or, in a
    /// window without a studio, a form or the trouble card alone; on
    /// the way out, the farewell card in place of either.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        theme::ensure(&ctx);
        // Cmd-Q and Cmd-W ask what the close button asks: the request
        // comes back with the next frame, where the console's close guard
        // decides on it.
        close_guard::install_shortcuts(&ctx);
        // The frame before said so; a window that a signal is closing
        // lets it be, unless closing is the job.
        let frame = ctx.cumulative_frame_nr();
        if let Some(job) = self.job.due(frame)
            && (job == Job::Close || !self.quit.requested())
        {
            self.work(job, &ctx);
        }
        let form = self.picker.is_some() || self.settings.is_some() || self.areas.is_some();
        let (mut sources, mut settings, mut passed) = (false, false, false);
        let mut asked = None;
        match &mut self.studio {
            Some(studio) => {
                studio.app.block(form);
                studio.app.frame(ui);
                sources = studio.app.take_sources();
                settings = studio.app.take_settings();
                asked = studio.app.take_areas();
                passed = studio.app.take_closing();
            }
            None if self.quit.requested() => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
        self.pressed(sources, settings, &ctx);
        self.asked(asked);
        let card = if self.parting.is_some() {
            // On its way out the window shows this card and no other.
            self.say_farewell(ui);
            Some(None)
        } else {
            match &self.trouble {
                Some(trouble) if self.studio.is_none() && !form => {
                    Some(dialog(ui, "trouble", false, |ui| trouble.show(ui)).0)
                }
                _ => None,
            }
        };
        let answer = match card {
            // The card filled this frame; a form it opened is drawn from
            // the next one on.
            Some(way) => {
                match way {
                    // Starts an engine, which the next frame does.
                    Some(Way::Retry) => self.job.ask(Job::Retry, frame),
                    Some(way) => {
                        recover::take(self, way, ctx.input(|i| i.time));
                        ctx.request_repaint();
                    }
                    None => {}
                }
                None
            }
            None => self.forms(ui),
        };
        match answer {
            Some(Answer::Cancel) => self.close_forms(),
            Some(Answer::Apply(change)) => self.job.ask(Job::Apply(change), frame),
            Some(Answer::Mark(lists)) => self.mark(lists, &ctx),
            None => {}
        }
        // After the forms: a close asked for in this frame takes the place
        // of a change asked for in it.
        self.closing(passed, frame, &ctx);
        match self.job.waiting() {
            // Said before the window stops answering: see `busy`.
            Some(job) => {
                busy::veil(&ctx, busy::notice(job, self.studio.is_some()));
                ctx.request_repaint();
            }
            // The engine is down, and the window is on its way out,
            // unless it stays to say how the output ended.
            None if self.leaving && self.parting.is_none() => {
                busy::veil(&ctx, busy::notice(&Job::Close, false));
            }
            None => {}
        }
        let title = self.title();
        if title != self.titled {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.titled = title;
        }
    }

    /// Tells the operator `text`, a failure, in the running studio's status
    /// bar, on stderr and in the log.
    fn report(&mut self, text: &str, ctx: &egui::Context) {
        eprintln!("auto-camera: {text}");
        tracing::error!("{text}");
        if let Some(studio) = &mut self.studio {
            studio
                .app
                .raise(text.to_owned(), true, ctx.input(|i| i.time));
        }
    }
}

/// A running studio on `engine`, started from `parts`, with Sources and
/// Settings off for the reason `locked` when its file cannot be changed.
fn studio(engine: Engine, parts: Parts, locked: Option<String>, quit: &QuitSignal) -> Studio {
    let watch = crate::logs::watch(engine.handle());
    let mut app = OperatorApp::new(engine, &parts.config)
        .with_quit(quit.clone())
        .with_show_target(parts.show.clone());
    app.lock(locked);
    Studio {
        app,
        title: header::studio_title(&parts.config),
        _watch: watch,
        parts,
    }
}

impl eframe::App for Shell {
    /// Runs in every pass, also for a window that is not drawn, where it
    /// is all that runs: a close request is answered there too.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.unseen(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    /// The window is going: the engine is shut down in order, which ends
    /// the stream and finishes the recording, and the studio is let go
    /// here, which waits for a show still being saved; then the window
    /// says how it ended. A quit the system asked for (the Dock's Quit on
    /// the Mac) ends the process right after this call, without dropping
    /// the shell, so nothing may be left to its drop. How the output
    /// ended is then on stderr, and the log has its own lines of it:
    /// there is no frame left to say it in.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop();
        // Options no engine took still hold the trace's and the detection
        // log's channels open.
        self.setup.options = None;
        if let Some(ended) = self.ended.take() {
            let _ = ended.send(Ended {
                trouble: self.trouble.as_ref().map(Trouble::kind),
                started: self.started,
            });
        }
    }
}

#[cfg(test)]
mod tests;
