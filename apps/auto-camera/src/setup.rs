//! The studio file as the window edits it: the source picker's choice of
//! video file or cameras, the Settings panel's sound, detector and
//! output, and the areas of a camera's picture marked to ignore, written
//! into the operator's studio file.
//!
//! # Theory
//!
//! The operator should never need to edit TOML to say "play this file",
//! "use these two cameras", "the sound comes from the soundboard" or
//! "stream to this address". The window's source picker asks for a
//! [`Choice`] and its Settings panel for [`Settings`] ([`crate::ui`]), and
//! [`save`] turns either [`Change`] into the studio file's text. Everything
//! else in that file (queries, tuning, the operator's comments) is kept as
//! it is: the file is edited as a TOML document ([`edit`]), not
//! re-serialised, so a hand-tuned studio survives a change of cameras or of
//! detector. When there is no studio file yet, the new one starts from the
//! file-source example, whose comments explain every setting, with its
//! detector turned off when this build or this machine cannot run it (no
//! `onnx` feature, or the model files are not where the example says);
//! [`Saved::note`] then says so, for the window to show once.
//!
//! What this machine has (its cameras, its audio input devices, which
//! detectors can run) is asked in [`machine`], so that the panels offer
//! only what will work and say why the rest is greyed.
//!
//! A change restarts the studio, and what the operator built in the window
//! must survive that: the prompts they added, the director's mode, the
//! transition. The running engine exports it as a show ([`ac_engine::Show`])
//! and [`lay_over`] puts it back over the file as just written. What the
//! change itself rewrote wins over what was carried: new sources replace
//! the carried ones, a new recording file the carried one.
//!
//! The areas a camera ignores are the one thing written without a
//! restart ([`save_areas`]): the engine takes them by command as the
//! operator marks them, and the file is written so that the next launch
//! has them too. No show is laid over that write, since no engine starts
//! from it.
//!
//! # Invariants
//!
//! * A studio file that would not load is never written: the new text is
//!   parsed, its paths resolved, the carried show laid over it and the
//!   result validated as the engine would before it replaces the old file,
//!   and it replaces it atomically ([`crate::show::disk::write_atomic`]),
//!   so the file is always the old studio or the new one. [`restore`] puts
//!   the old one back when the new studio then does not start.
//! * A studio file may hold the stream address, which ends in the stream
//!   key: a file written here is readable by its owner only (that same
//!   atomic write makes it so), and no error or `Debug` output of this
//!   module repeats the address.
//! * Sources that stay keep their table as it was (id, name, any tuning
//!   and comments); only their capture mode follows the picker. New
//!   sources get the lowest free `cam-N` id.
//! * Program audio never points at a source that is gone: an
//!   `audio_source` naming an audio input stays; one naming a video source
//!   follows the new video file, or is removed for cameras (which carry no
//!   audio).
//! * Paths are compared as the loader resolves them (against the studio
//!   file's folder as its path was given), so "the file's sources did not
//!   change" means the same here as in a show's export.

mod edit;
mod machine;
mod settings;
#[cfg(test)]
mod tests;

use std::path::{Component, Path, PathBuf};

use ac_core::{Rect, SourceId};
use ac_engine::{Show, StudioConfig};

use crate::show::disk::{SystemDisk, write_atomic};

pub use edit::{current, current_settings, settings_text, studio_text};
pub use machine::{detectors, list_audio_devices, list_cameras};
pub use settings::{
    AudioDevices, BITRATES, Detector, Detectors, Device, Output, RATES, SIZES, SOUND_DELAYS,
    Settings, Sound, Unlisted, hidden,
};

/// The example a new studio file starts from (see the module docs), which
/// also carries the OWLv2 detector's table.
pub const TEMPLATE: &str = include_str!("../../../config/file-source.example.toml");

/// The example that carries the SAM 3.1 detector's table.
pub const SAM_EXAMPLE: &str = include_str!("../../../config/sam3-sidecar.example.toml");

/// What an Apply writes into the studio file.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// The source picker's choice.
    Sources(Choice),
    /// The Settings panel's settings.
    Settings(Settings),
}

/// What the operator built in the window on the studio that is restarting,
/// to lay over the file as it is read again; see the module docs. It has
/// no `Debug`: a studio's config prints its stream address.
#[derive(Clone, Copy)]
pub struct Carry<'a> {
    /// The running engine's export: queries, director, transition, and
    /// the sources and recording file it was started with.
    pub show: &'a Show,
    /// The studio file's config as the running studio read it, before any
    /// show was laid over it.
    pub base: &'a StudioConfig,
}

/// What [`save`] did.
#[derive(Clone, PartialEq, Eq)]
pub struct Saved {
    /// The file's text before, for [`restore`]; `None` when there was no
    /// file.
    pub before: Option<String>,
    /// What the operator should be told once about what was written (the
    /// detector left off in a new studio), in plain words.
    pub note: Option<String>,
}

impl std::fmt::Debug for Saved {
    /// Like a derived `Debug`, but with the old text's length in place of
    /// the text, which may hold the stream address.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("before", &self.before.as_ref().map(String::len))
            .field("note", &self.note)
            .finish()
    }
}

/// What the studio reads; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    /// One video file, played in a loop with its audio.
    File(PathBuf),
    /// One or more cameras, each asked for `mode`.
    Cameras {
        /// The cameras, in the order of their sources.
        cameras: Vec<Camera>,
        /// The picture every camera is asked for.
        mode: Mode,
    },
}

/// A camera as the picker shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Camera {
    /// Its name, as macOS gives it.
    pub name: String,
    /// Its unique ID, which a capture source names it by.
    pub unique_id: String,
}

/// A capture mode: the picture a camera is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Frames per second.
    pub fps: f64,
}

impl Mode {
    /// How the picker names it, as in "1280×720 at 30 fps".
    pub fn label(&self) -> String {
        format!("{}×{} at {} fps", self.width, self.height, self.fps)
    }
}

/// The modes the picker offers, the default first: 720p30 is what the
/// example studio asks for and what almost every webcam and HDMI capture
/// dongle offers.
pub const MODES: [Mode; 4] = [
    Mode {
        width: 1280,
        height: 720,
        fps: 30.0,
    },
    Mode {
        width: 1920,
        height: 1080,
        fps: 30.0,
    },
    Mode {
        width: 1280,
        height: 720,
        fps: 60.0,
    },
    Mode {
        width: 1920,
        height: 1080,
        fps: 60.0,
    },
];

/// What a studio file reads now, to open the picker on it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Current {
    /// The first video file source's path, as written.
    pub file: Option<PathBuf>,
    /// The capture sources' cameras, in order (named by the source's name,
    /// or its unique ID when it has none).
    pub cameras: Vec<Camera>,
    /// The first capture source's mode, when it is one of [`MODES`].
    pub mode: Option<Mode>,
}

/// Writes `change` into the studio file at `path` (made from [`TEMPLATE`]
/// when the picker finds none), after checking that the result, with
/// `carry` laid over it, loads; see the module docs. The error says why
/// nothing was written.
pub fn save(path: &Path, change: &Change, carry: Option<Carry<'_>>) -> Result<Saved, String> {
    let before = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let dir = absolute(&folder(path));
    let mut note = None;
    let text = match (change, &before) {
        (Change::Sources(choice), Some(text)) => studio_text(text, choice, false, &dir)?,
        (Change::Sources(choice), None) => {
            let text = studio_text(TEMPLATE, choice, true, &dir)?;
            match machine::detector_problem(&text, path) {
                Ok(()) => text,
                Err(why) => {
                    note = Some(format!(
                        "The detector is off, so prompts will not find anyone yet. {why} Then \
                         open Settings… and turn it on."
                    ));
                    edit::without_detector(&text, &why)?
                }
            }
        }
        (Change::Settings(settings), Some(text)) => {
            settings_text(text, settings, &dir, &examples_dir())?
        }
        (Change::Settings(_), None) => {
            return Err(format!(
                "there is no studio file at {} yet; choose the sources first",
                path.display()
            ));
        }
    };
    check(&text, path, carry).map_err(|e| format!("{} was not changed: {e}", path.display()))?;
    write_atomic(path, text.as_bytes(), &mut SystemDisk)?;
    Ok(Saved { before, note })
}

/// Writes the areas each source named in `areas` ignores into the studio
/// file at `path` ([`edit::areas_text`]), which the window does when the
/// operator marks them on a source's picture; the rest of the file is
/// kept, and a file whose lists are these already is not written. The
/// engine has the areas by command by then, so nothing restarts and no
/// show is laid over the result: it is checked as the file alone, and
/// written atomically as [`save`] writes. The error says why nothing was
/// written.
pub fn save_areas(path: &Path, areas: &[(SourceId, Vec<Rect>)]) -> Result<(), String> {
    let before = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let text = edit::areas_text(&before, areas)?;
    if text == before {
        return Ok(());
    }
    check(&text, path, None).map_err(|e| format!("{} was not changed: {e}", path.display()))?;
    write_atomic(path, text.as_bytes(), &mut SystemDisk)
}

/// Puts the studio file at `path` back as it was `before` a [`save`]: its
/// old text, or no file when there was none. The error says why it could
/// not be.
pub fn restore(path: &Path, before: Option<&str>) -> Result<(), String> {
    match before {
        Some(text) => write_atomic(path, text.as_bytes(), &mut SystemDisk),
        None => match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
        },
    }
}

/// The config a studio restarts with: `file`, the studio file's config as
/// just read, with what the operator built in the window laid over it.
/// The carried sources and recording file are the old run's, so each is
/// laid over only where the show had its own (it differs from the old
/// file's) and the file's did not just change; see the module docs.
pub fn lay_over(file: &StudioConfig, carry: Option<Carry<'_>>) -> StudioConfig {
    let mut config = file.clone();
    let Some(Carry { show, base }) = carry else {
        return config;
    };
    let mut show = show.clone();
    show.leave_out_repeats(base);
    if file.sources != base.sources {
        show.sources = None;
    }
    if file.output.record_path != base.output.record_path {
        show.output.record_path = None;
    }
    show.apply_to(&mut config);
    config
}

/// The folder relative paths in the file at `path` are resolved against.
pub fn folder(path: &Path) -> PathBuf {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// `path` made absolute against the working folder (as it is when that
/// cannot be read).
pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `path` without its `.` and `..` components, by name alone: no disk is
/// read, so `config/../models` is `models` whatever `config` is.
pub fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The folder the example studios' relative paths are read against: the
/// folder of the operator's own studio file, [`crate::cli::DEFAULT_CONFIG`],
/// beside which the installer puts `models` and `sidecars`. A detector
/// turned on in a studio file elsewhere gets its paths from here.
pub fn examples_dir() -> PathBuf {
    absolute(&folder(Path::new(crate::cli::DEFAULT_CONFIG)))
}

/// Parses `text` as the studio file at `path`, lays `carry` over it and
/// validates the result, as opening it will: its paths are resolved as the
/// engine's loader resolves them, against the folder of `path` as given.
fn check(text: &str, path: &Path, carry: Option<Carry<'_>>) -> Result<StudioConfig, String> {
    let mut config = StudioConfig::parse(text, false)?;
    if let Some(dir) = path.parent() {
        config.resolve_paths(dir);
    }
    let config = lay_over(&config, carry);
    config.validate().map_err(|e| e.to_string())?;
    Ok(config)
}
