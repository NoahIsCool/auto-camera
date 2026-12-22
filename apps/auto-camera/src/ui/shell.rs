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
//!    prompt being written);
//! 2. the change is written into the studio file ([`crate::setup::save`]),
//!    which refuses a result that would not load, leaving the file as it
//!    was;
//! 3. the file is read as a launch reads it and the show is laid over it
//!    ([`crate::setup::lay_over`]);
//! 4. the running engine, if any, is shut down (both buttons are off while
//!    output is live, so no recording is cut short), and a new one is
//!    started with a console of its own, which gets back what was typed.
//!
//! Until step 4 the old studio runs on, so a mistake in a form never takes
//! the program off. If the new engine does not start, the studio file is
//! put back as it was ([`crate::setup::restore`]) and the old studio is
//! started again with what the operator had built, so a setting that does
//! not work here (a detector that will not load) costs a restart and
//! nothing else; the form stays open with the reason.
//!
//! # Which file
//!
//! The picker and the Settings panel write the studio file that is open:
//! the one the launch read, or the one a show it opened lies over
//! ([`Opened::file`]), and for a window opened without any,
//! [`Setup::studio`]. Two studios are not changed from the window, and
//! their Sources and Settings buttons are off with the reason: the demo
//! (`--demo`), which is the app's own file and no operator's studio, and a
//! studio written as JSON, which cannot be edited in place with its
//! comments kept.
//!
//! The first engine gets the run's [`EngineOptions`] (the trace and
//! detection log of `--trace` and `--record-detections`); an engine started
//! after a change gets the defaults, so those files cover the first studio
//! only.
//!
//! # Invariants
//!
//! * At most one engine runs, and the old one has stopped before the new
//!   one starts (they would open the same cameras).
//! * While a form is open over a studio, the console's shortcuts are off,
//!   so a key typed at the form never cuts.
//! * A failed Apply leaves the studio file byte for byte as it was.

mod restart;

use std::path::PathBuf;

use ac_engine::{Engine, EngineOptions, LoadedConfig, StudioConfig};
use eframe::egui;

use super::app::OperatorApp;
use super::close_guard;
use super::header;
use super::picker::{self, Picker};
use super::settings::{self, Panel};
use super::theme;
use crate::logs::Watch;
use crate::setup::{self, Change};
use crate::show::ShowTarget;
use crate::signals::QuitSignal;

/// Why Sources and Settings are off in the demo studio.
pub const DEMO_LOCKED: &str = "This is the demo studio, which stays as it is. Start Auto Camera \
                               without --demo to set up your own studio.";
/// Why Sources and Settings are off for a studio written as JSON.
pub const JSON_LOCKED: &str = "This studio is a JSON file, which the window cannot change. \
                               Sources and Settings work on a studio the window made.";

/// What the window starts on.
#[derive(Debug)]
pub enum Start {
    /// A studio loaded from the command line's config (boxed: a config
    /// is large).
    Studio(Box<Opened>),
    /// No studio file yet: the source picker.
    Picker,
}

/// A studio loaded from the command line's config.
#[derive(Debug)]
pub struct Opened {
    /// Its config.
    pub config: StudioConfig,
    /// The config's load warnings, for the status bar.
    pub warnings: Vec<String>,
    /// Where Save show writes, or why it cannot.
    pub show: Result<ShowTarget, String>,
    /// The studio file the config was read from, which Sources and
    /// Settings write, or why the window cannot change it (see the module
    /// docs).
    pub file: Result<PathBuf, String>,
    /// That file's config as read, before any show was laid over it.
    pub base: StudioConfig,
}

impl Opened {
    /// The studio a launch read as `loaded`, saving shows to `show`;
    /// `demo` when it is the demo studio.
    pub fn new(loaded: LoadedConfig, show: Result<ShowTarget, String>, demo: bool) -> Self {
        let file = if demo {
            Err(DEMO_LOCKED.to_owned())
        } else if loaded.studio.extension().is_some_and(|e| e == "json") {
            Err(JSON_LOCKED.to_owned())
        } else {
            Ok(loaded.studio)
        };
        Self {
            config: loaded.config,
            warnings: loaded.warnings,
            show,
            file,
            base: loaded.base,
        }
    }
}

/// What the shell needs to open studios; see the module docs.
#[derive(Debug)]
pub struct Setup {
    /// The studio file the picker writes when the window opens without
    /// one ([`crate::cli::DEFAULT_CONFIG`]).
    pub studio: PathBuf,
    /// `--save-show`, for the Save show of a studio opened here.
    pub save_show: Option<PathBuf>,
    /// What a window without a studio says above its picker when the app's
    /// own folder was not found ([`crate::home::Settled::lost`]): the
    /// studio made here will be a new one, somewhere else than the
    /// operator's.
    pub lost: Option<String>,
    /// The next engine's options, taken by the first engine started.
    pub options: Option<EngineOptions>,
    /// How the picker lists cameras.
    pub lister: picker::Lister,
    /// How the Settings panel lists audio inputs.
    pub audio: settings::Lister,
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

/// What a form answered, whichever form it was.
#[derive(Debug, Clone, PartialEq)]
enum Answer {
    /// Leave the studio as it is.
    Cancel,
    /// Write this change and restart the studio.
    Apply(Change),
}

/// The window's state; see the module docs.
pub struct Shell {
    /// The running studio, if any.
    studio: Option<Studio>,
    /// The source picker, while it is open.
    picker: Option<Picker>,
    /// The Settings panel, while it is open.
    settings: Option<Panel>,
    /// The studio file Sources and Settings write, or why the window
    /// cannot change it.
    file: Result<PathBuf, String>,
    /// How studios are opened.
    setup: Setup,
    /// Termination signals.
    quit: QuitSignal,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("studio", &self.studio.is_some())
            .field("picker", &self.picker)
            .field("settings", &self.settings)
            .field("file", &self.file)
            .field("setup", &self.setup)
            .finish()
    }
}

impl Shell {
    /// A shell on `start`, opening studios with `setup` and closing on
    /// `quit`. A [`Start::Studio`] starts its engine here; the error says
    /// why it did not start.
    pub fn new(start: Start, mut setup: Setup, quit: QuitSignal) -> Result<Self, String> {
        let mut shell = match start {
            Start::Studio(opened) => {
                let Opened {
                    config,
                    warnings,
                    show,
                    file,
                    base,
                } = *opened;
                let options = setup.options.take().unwrap_or_default();
                let engine =
                    Engine::start_with(config.clone(), options).map_err(|e| e.to_string())?;
                let parts = Parts { config, base, show };
                let locked = file.as_ref().err().cloned();
                let studio = studio(engine, parts, locked, &warnings, &quit);
                Self {
                    studio: Some(studio),
                    picker: None,
                    settings: None,
                    file,
                    setup,
                    quit,
                }
            }
            Start::Picker => Self {
                studio: None,
                picker: None,
                settings: None,
                file: Ok(setup.studio.clone()),
                setup,
                quit,
            },
        };
        if shell.studio.is_none() {
            shell.picker = shell.new_picker();
        }
        Ok(shell)
    }

    /// The window title for the studio running now, or the open form's.
    pub fn title(&self) -> String {
        match (&self.studio, &self.settings) {
            (Some(s), _) => format!("Auto Camera · {}", s.title),
            (None, Some(_)) => "Auto Camera · Settings".into(),
            (None, None) => "Auto Camera · Sources".into(),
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

    /// A picker on what the studio file reads now; none for a studio whose
    /// file the window cannot change.
    fn new_picker(&self) -> Option<Picker> {
        let path = self.file.as_ref().ok()?;
        let now = std::fs::read_to_string(path)
            .map(|t| setup::current(&t))
            .unwrap_or_default();
        Some(Picker::new(
            path,
            &setup::folder(path),
            now,
            self.studio.is_some(),
            self.setup.lister,
        ))
    }

    /// A Settings panel on what the studio file reads now and what this
    /// machine has; the error says why the file cannot be read or changed.
    fn new_settings(&self) -> Result<Panel, String> {
        let path = self.file.clone()?;
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let dir = setup::absolute(&setup::folder(&path));
        let facts = settings::Facts {
            detectors: setup::detectors(&text, &path),
            video: setup::current(&text).file.is_some(),
        };
        let now = setup::current_settings(&text, &dir);
        Ok(Panel::new(&path, now, facts, self.setup.audio))
    }

    /// Applies `change` (see the module docs); the error says why the
    /// studio did not change.
    fn open(&mut self, change: &Change, ctx: &egui::Context) -> Result<(), String> {
        let path = self.file.clone()?;
        let now = ctx.input(|i| i.time);
        let result = restart::apply(self, &path, change, now);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
        result
    }

    /// Draws one frame into `ui`: the console, a form over it, or a form
    /// alone.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        theme::ensure(&ctx);
        // Cmd-Q and Cmd-W ask what the close button asks: the request
        // comes back with the next frame, where the console's close guard
        // decides on it.
        close_guard::install_shortcuts(&ctx);
        let form = self.picker.is_some() || self.settings.is_some();
        let (mut sources, mut settings) = (false, false);
        match &mut self.studio {
            Some(studio) => {
                studio.app.block(form);
                studio.app.frame(ui);
                sources = studio.app.take_sources();
                settings = studio.app.take_settings();
            }
            None if self.quit.requested() => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
        // A press that came while a form was open is not for the console.
        if sources && !form {
            self.picker = self.new_picker();
        } else if settings && !form {
            match self.new_settings() {
                Ok(panel) => self.settings = Some(panel),
                Err(e) => self.report(&format!("Settings cannot open: {e}"), &ctx),
            }
        }
        let over = self.studio.is_some();
        let answer = if let Some(picker) = &mut self.picker {
            let lost = self.setup.lost.as_deref().filter(|_| !over);
            let (action, closed) = dialog(ui, "source-picker", over, |ui| {
                if let Some(lost) = lost {
                    caution(ui, lost, picker::WIDTH);
                }
                picker.show(ui)
            });
            match action {
                Some(picker::Action::Apply(choice)) => Some(Answer::Apply(Change::Sources(choice))),
                Some(picker::Action::Cancel) => Some(Answer::Cancel),
                None => closed.then_some(Answer::Cancel),
            }
        } else if let Some(panel) = &mut self.settings {
            let (action, closed) = dialog(ui, "settings-panel", over, |ui| panel.show(ui));
            match action {
                Some(settings::Action::Apply(new)) => Some(Answer::Apply(Change::Settings(new))),
                Some(settings::Action::Cancel) => Some(Answer::Cancel),
                None => closed.then_some(Answer::Cancel),
            }
        } else {
            None
        };
        match answer {
            Some(Answer::Cancel) => self.close_forms(),
            Some(Answer::Apply(change)) => match self.open(&change, &ctx) {
                Ok(()) => self.close_forms(),
                Err(e) => {
                    eprintln!("auto-camera: {e}");
                    tracing::error!("{e}");
                    let running = self.studio.is_some();
                    if let Some(picker) = &mut self.picker {
                        picker.fail(e, running);
                    } else if let Some(panel) = &mut self.settings {
                        panel.fail(e, running);
                    }
                }
            },
            None => {}
        }
    }

    /// Closes whichever form is open.
    fn close_forms(&mut self) {
        self.picker = None;
        self.settings = None;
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

    /// Stops the engine, if one runs (idempotent).
    pub fn shutdown(&mut self) {
        if let Some(studio) = &mut self.studio {
            studio.app.shutdown();
        }
    }
}

/// A running studio on `engine`, started from `parts`, with Sources and
/// Settings off for the reason `locked` when its file cannot be changed,
/// opening with its load `warnings` when it is the one the window opens
/// with.
fn studio(
    engine: Engine,
    parts: Parts,
    locked: Option<String>,
    warnings: &[String],
    quit: &QuitSignal,
) -> Studio {
    let watch = crate::logs::watch(engine.handle());
    let mut app = OperatorApp::new(engine, &parts.config)
        .with_quit(quit.clone())
        .with_warnings(warnings)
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    /// The window is going: the engine is shut down in order, which ends
    /// the stream and finishes the recording, and the studio is let go
    /// here, which waits for a show still being saved. A quit the system
    /// asked for (the Dock's Quit on the Mac) ends the process right after
    /// this call, without dropping the shell, so nothing may be left to
    /// its drop.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
        self.studio = None;
    }
}

/// Draws `text` as a caution across the top of a card `width` points wide:
/// something the operator must know before they use the form under it.
fn caution(ui: &mut egui::Ui, text: &str, width: f32) {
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

/// Draws a form with `show`: as a modal named `id` over the running
/// console when `over`, else alone on a card in the middle of the window.
/// Returns the form's answer, and whether the operator dismissed the modal
/// (a click beside it, or Escape).
fn dialog<A>(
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

#[cfg(test)]
mod tests;
