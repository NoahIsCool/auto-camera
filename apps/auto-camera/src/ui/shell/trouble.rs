//! The trouble card: what the window shows when the studio it was to open
//! did not load or did not start, and the ways out it offers.
//!
//! # Theory
//!
//! An app that answers a broken studio file by not opening is a dead end
//! for an operator: nothing on the screen says why, and the buttons that
//! could repair it (Sources…, Settings…) are inside the window that did
//! not come. So the window opens anyway, on a card that says in plain words
//! what happened, gives the loader's or the engine's own reason under it
//! (for whoever is asked for help), and offers the ways out that fit the
//! studio file as it is ([`Ways::of`]):
//!
//! * **Sources…** and **Settings…**, the forms the console's header opens,
//!   when the file can be read as a TOML document. Each rewrites the part
//!   it is about (the sources; the sound, the detector, the output) and
//!   refuses a result that would not load, so they repair a studio whose
//!   fault is in their part, most often a detector that cannot run here.
//!   When there is no file at all, Sources… makes one, as on a first run.
//! * **Start a fresh studio**, when something is there: the source picker,
//!   empty, which writes a new studio file in the old one's place. The old
//!   file is moved aside under a free name beside it ([`set_aside`]) at
//!   the moment the new one is written, and moved back if the new studio
//!   does not start ([`put_back`]). This way out works whatever is wrong
//!   inside the old file, which need not even be text.
//! * **Try again**, always: what the launch asked for is read once more (a
//!   drive plugged in since, a file put back). A try that comes to the
//!   same says so ([`Trouble::again`]), so that the button never looks
//!   dead.
//!
//! The demo studio and a JSON studio are not changed from the window
//! (their Sources and Settings are off in the console too), so they get
//! Try again and the reason.
//!
//! The card has a third beginning besides a launch: a change applied over
//! a running studio that left none running, because neither the changed
//! studio nor the old one started ([`Trouble::stopped`]). The program is
//! off then, so the card says that first, and gives the two reasons under
//! names of their own ([`WITH_CHANGE`], [`AS_BEFORE`]): which of the two
//! is about the change and which about the studio as it was is what tells
//! the operator where to look.
//!
//! What the shell does when a way out is pressed is in [`super::recover`].
//!
//! # Invariants
//!
//! * Showing the card changes nothing on disk, and neither does pressing a
//!   way out: only a form's own Apply writes.
//! * The old studio file is never deleted and never written over: it is
//!   renamed to a name no file has, and named in the window afterwards.
//! * The card's own words never tell the operator to edit a file or to run
//!   a command. The reason under them is the loader's or the engine's
//!   message as it is, which never quotes a stream address (config errors
//!   are redacted where they are made).

use std::path::{Path, PathBuf};

use ac_engine::ConfigError;
use eframe::egui::{self, RichText, Ui};

use crate::ui::{header, picker, theme};

/// The label of the way out that reads the studio again.
pub const TRY_AGAIN: &str = "Try again";
/// The label of the way out that sets up a new studio.
pub const FRESH: &str = "Start a fresh studio";
/// The card's heading when the studio file did not load.
pub const NOT_OPENED: &str = "The studio did not open";
/// The card's heading when the studio loaded but its engine did not start.
pub const NOT_STARTED: &str = "The studio did not start";
/// What the card says after Try again came to the same.
pub const STILL: &str = "Tried again: it is still as it was.";
/// What comes before the reason the changed studio did not start, on the
/// card of a change that left no studio running.
pub const WITH_CHANGE: &str = "With the change: ";
/// What comes before the reason the studio as it was did not start again,
/// on the same card.
pub const AS_BEFORE: &str = "As it was before: ";
/// What the card of a change that left no studio running says first.
pub const STOPPED: &str = "The studio did not start with the change, and it did not start \
                           again as it was before either. No studio is running now.";
/// What that card says of the studio file when it was put back.
pub const FILE_AS_BEFORE: &str = "The studio file is as it was before the change.";
/// What that card says of what the stopped engine held: it is gone with
/// the engine, and a studio started from the card opens as a launch does,
/// with the show Save show wrote, if any.
pub const SHOW_NOT_KEPT: &str = "The prompts and choices made in the window were not kept, \
                                 except what Save show had saved.";

/// What stands in the way; it decides the exit status of a window closed
/// on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The studio file did not load: a configuration error.
    Config,
    /// The studio loaded, but its engine did not start.
    Engine,
}

/// A way out the operator chose on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Open the source picker on the studio file.
    Sources,
    /// Open the Settings panel on the studio file.
    Settings,
    /// Open the source picker, empty, to make a new studio file.
    Fresh,
    /// Read the launch's file again.
    Retry,
}

/// The ways out that fit a studio file, besides Try again; see the module
/// docs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ways {
    /// The source picker can open on the file, or make it.
    pub sources: bool,
    /// The Settings panel can open on the file.
    pub settings: bool,
    /// The file is there to be moved aside for a new one.
    pub fresh: bool,
}

impl Ways {
    /// The ways out for `file`, the studio file the window may change (or
    /// why it may not), as that file is now.
    pub fn of(file: &Result<PathBuf, String>) -> Self {
        let Ok(path) = file else {
            return Self::default();
        };
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let document = text.parse::<toml_edit::DocumentMut>().is_ok();
                Self {
                    sources: document,
                    settings: document,
                    fresh: true,
                }
            }
            // No file yet: the picker makes one, as on a first run.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self {
                sources: true,
                ..Self::default()
            },
            // Something is there that cannot be read (not text, or not
            // this user's to read): it can still be moved aside.
            Err(_) => Self {
                fresh: path.exists(),
                ..Self::default()
            },
        }
    }
}

/// What is wrong, as the card shows it; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    /// What stands in the way.
    kind: Kind,
    /// What happened, in plain words.
    text: String,
    /// The loader's or the engine's own reason.
    detail: String,
    /// The ways out offered besides Try again.
    ways: Ways,
    /// Why the window cannot change the studio file, when it cannot.
    locked: Option<String>,
    /// What became of the last way out tried, when it did not work.
    said: Option<String>,
}

impl Trouble {
    /// The card for a launch whose config did not load, `error`, given the
    /// studio `file` the window may change.
    pub fn load(error: &ConfigError, file: &Result<PathBuf, String>) -> Self {
        let text = match error {
            ConfigError::Io { path, source } if source.kind() == std::io::ErrorKind::NotFound => {
                format!("There is no studio file at {}.", path.display())
            }
            ConfigError::Io { path, .. } => {
                format!("Auto Camera could not read {}.", path.display())
            }
            ConfigError::Parse { path, .. } => format!(
                "Auto Camera cannot read {} as a studio: something in it is not written the \
                 way a studio file is.",
                path.display()
            ),
            ConfigError::Invalid(_) => "The studio file asks for something that does not fit \
                                        together, so the studio cannot run as it is written."
                .to_owned(),
        };
        Self::new(Kind::Config, text, error.to_string(), file)
    }

    /// The card for a studio that loaded but whose engine did not start,
    /// for the reason `error`, given the studio `file` the window may
    /// change.
    pub fn start(error: &str, file: &Result<PathBuf, String>) -> Self {
        let text = "The studio file was read, but the studio could not be started on this \
                    computer as it is set up."
            .to_owned();
        Self::new(Kind::Engine, text, error.to_owned(), file)
    }

    /// The card for a change applied over a running studio that left none
    /// running: the changed studio did not start for the reason `change`,
    /// and the studio as it was did not start again for the reason
    /// `before`. `restored` says whether the studio `file` was put back as
    /// it was before the change (when it was not, `change` says why).
    pub fn stopped(
        change: &str,
        before: &str,
        restored: bool,
        file: &Result<PathBuf, String>,
    ) -> Self {
        let said = [
            Some(STOPPED),
            restored.then_some(FILE_AS_BEFORE),
            Some(SHOW_NOT_KEPT),
        ];
        let text = said.into_iter().flatten().collect::<Vec<_>>().join(" ");
        let detail = format!("{WITH_CHANGE}{change}\n{AS_BEFORE}{before}");
        Self::new(Kind::Engine, text, detail, file)
    }

    /// A card of `kind` saying `text` over the reason `detail`, with the
    /// ways out `file` allows.
    fn new(kind: Kind, text: String, detail: String, file: &Result<PathBuf, String>) -> Self {
        Self {
            kind,
            text,
            detail,
            ways: Ways::of(file),
            locked: file.as_ref().err().cloned(),
            said: None,
        }
    }

    /// What stands in the way.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The ways out offered besides Try again.
    #[cfg(test)]
    pub fn ways(&self) -> Ways {
        self.ways
    }

    /// The reason given under the card's words.
    #[cfg(test)]
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// Shows `text` on the card: what became of a way out that did not
    /// work.
    pub fn say(&mut self, text: String) {
        self.said = Some(text);
    }

    /// Says [`STILL`] when this card, made by Try again, tells what the
    /// card `before` it told: without it a press that changed nothing
    /// would look like a button that does nothing.
    pub fn again(&mut self, before: &Self) {
        if (self.kind, &self.text, &self.detail) == (before.kind, &before.text, &before.detail) {
            self.say(STILL.to_owned());
        }
    }

    /// The card's heading.
    fn title(&self) -> &'static str {
        match self.kind {
            Kind::Config => NOT_OPENED,
            Kind::Engine => NOT_STARTED,
        }
    }

    /// What the operator can do, one sentence for each way out offered.
    fn advice(&self) -> Vec<String> {
        let (sources, settings) = (header::SOURCES, header::SETTINGS);
        let mut lines = Vec::new();
        if let Some(why) = &self.locked {
            lines.push(why.clone());
        }
        match (self.ways.sources, self.ways.settings, self.kind) {
            (true, true, Kind::Engine) => lines.push(format!(
                "If the reason is about the detector or the sound, {settings} can turn it off \
                 or choose another. If it is about a camera or the video file, {sources} \
                 chooses others."
            )),
            (true, true, Kind::Config) => lines.push(format!(
                "{sources} and {settings} write their parts of the studio file again, which \
                 puts right a mistake in those parts."
            )),
            (true, false, _) => lines.push(format!(
                "{sources} makes the studio from a video file or the cameras you choose."
            )),
            _ => {}
        }
        if self.ways.fresh {
            lines.push(format!(
                "{FRESH} sets up a new one from a video file or cameras. The studio file you \
                 have now is kept beside it under another name."
            ));
        }
        lines.push(format!("{TRY_AGAIN} reads the studio once more."));
        lines
    }

    /// Draws the card into `ui` and returns the way out the operator chose
    /// this frame, if any.
    pub fn show(&self, ui: &mut Ui) -> Option<Way> {
        ui.set_width(picker::WIDTH);
        ui.label(theme::caps(ui, "Studio"));
        ui.add_space(2.0);
        ui.label(theme::semibold(ui, self.title(), theme::LARGE).color(theme::TEXT_STRONG));
        ui.add_space(4.0);
        ui.label(&self.text);
        ui.add_space(8.0);
        egui::Frame::new()
            .fill(theme::WELL)
            .corner_radius(theme::RADIUS)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(&self.detail)
                        .monospace()
                        .size(theme::MONO)
                        .color(theme::TEXT),
                );
            });
        ui.add_space(10.0);
        for line in self.advice() {
            ui.label(
                RichText::new(line)
                    .color(theme::TEXT_WEAK)
                    .size(theme::SMALL),
            );
        }
        ui.add_space(10.0);
        if let Some(said) = &self.said {
            ui.label(RichText::new(said).color(theme::RED_TEXT));
            ui.add_space(6.0);
        }
        let mut way = None;
        let footer = egui::vec2(ui.available_width(), 28.0);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(footer, right, |ui| {
            if ui.add(theme::primary(ui, TRY_AGAIN)).clicked() {
                way = Some(Way::Retry);
            }
            if self.ways.settings && ui.button(header::SETTINGS).clicked() {
                way = Some(Way::Settings);
            }
            if self.ways.sources && ui.button(header::SOURCES).clicked() {
                way = Some(Way::Sources);
            }
            if self.ways.fresh && ui.button(FRESH).clicked() {
                way = Some(Way::Fresh);
            }
        });
        way
    }
}

/// Moves the studio file at `path` aside, to the first free name beside it
/// (`show.toml` becomes `show.kept.toml`, then `show.kept-2.toml`, and so
/// on), and returns that name; `None` when no file is there, so there is
/// nothing to keep. The file is renamed, never copied or deleted; the
/// error says why it could not be.
pub fn set_aside(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let kept = (1..=MAX_KEPT)
        .map(|n| match n {
            1 => format!("{stem}.kept{extension}"),
            n => format!("{stem}.kept-{n}{extension}"),
        })
        .map(|name| path.with_file_name(name))
        .find(|candidate| !candidate.exists())
        .ok_or_else(|| {
            format!(
                "there are already {MAX_KEPT} kept copies beside {}",
                path.display()
            )
        })?;
    std::fs::rename(path, &kept).map_err(|e| {
        format!(
            "cannot move {} aside to {}: {e}",
            path.display(),
            kept.display()
        )
    })?;
    Ok(Some(kept))
}

/// Kept copies of one studio file that [`set_aside`] makes at most.
const MAX_KEPT: u32 = 99;

/// Moves the studio file that [`set_aside`] kept as `kept` back to `path`,
/// where no file may be by now. The error says why it could not be, and
/// where the file is.
pub fn put_back(kept: &Path, path: &Path) -> Result<(), String> {
    if path.exists() {
        return Err(format!(
            "{} is in the way, so the studio file that was there stays at {}",
            path.display(),
            kept.display()
        ));
    }
    std::fs::rename(kept, path).map_err(|e| {
        format!(
            "cannot move the studio file back from {} to {}: {e}",
            kept.display(),
            path.display()
        )
    })
}

#[cfg(test)]
mod tests;
