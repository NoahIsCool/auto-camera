//! What the window opens: the studio a launch asked for, read at the launch
//! and again whenever the operator presses Try again on the trouble card.
//!
//! # Theory
//!
//! What a launch opens is said once, by the command line ([`Launch`]): the
//! operator's own studio, the demo, or the file `--config` names, which may
//! be a show. [`load`] reads it as the engine's loader does (a show laid
//! over the studio file it names, the result validated) and works out
//! where Save show will write. The launch and a later Try again go through
//! the same function, and so does a form's Apply in a window that has no
//! studio running ([`super::restart`]), so a studio that opens on the
//! second try is exactly the studio the launch would have opened.
//!
//! What was read becomes what the window starts on ([`Start`]): a studio
//! to run ([`Opened`]), the source picker when there is no studio file yet,
//! or the reason the config did not load, which the window shows on its
//! trouble card ([`super::trouble`]) instead of not opening at all.
//!
//! When the file does not load there is no loaded studio to ask which file
//! the window may change, so [`editable`] works it out from the launch
//! alone, by the rules a loaded studio follows ([`Opened::new`]): not the
//! demo, not a JSON file, and under a show the studio file the show names,
//! never the show itself.
//!
//! # Invariants
//!
//! * Nothing here writes, and nothing starts an engine.
//! * [`editable`] never names a show file: the source picker and the
//!   Settings panel write studio files, and a fresh studio is never put in
//!   a show's place.

use std::path::{Path, PathBuf};

use ac_engine::{ConfigError, LoadedConfig, Show, StudioConfig};

use crate::show::{self, ShowTarget};

/// Why Sources and Settings are off in the demo studio.
pub const DEMO_LOCKED: &str = "This is the demo studio, which stays as it is. Start Auto Camera \
                               without --demo to set up your own studio.";
/// Why Sources and Settings are off for a studio written as JSON.
pub const JSON_LOCKED: &str = "This studio is a JSON file, which the window cannot change. \
                               Sources and Settings work on a studio the window made.";
/// Why the window changes nothing for a show that does not say, in words
/// this build reads, which studio file it lies over.
pub const SHOW_LOCKED: &str = "This is a show, and it does not say which studio file it lies \
                               over, so the window has no studio file to change.";

/// What a launch asked the window to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The config to open: the operator's studio, the demo, or the studio
    /// or show file `--config` names. It is also the studio file the source
    /// picker writes when the window opens without one.
    pub config: PathBuf,
    /// It is the demo studio (`--demo`).
    pub demo: bool,
    /// Neither `--config` nor `--demo` was given: the operator's own
    /// studio.
    pub plain: bool,
}

/// What [`load`] read.
#[derive(Debug)]
pub struct Found {
    /// The file the config was read from.
    pub path: PathBuf,
    /// The config, with what the loader says about it.
    pub loaded: LoadedConfig,
    /// Where Save show writes, or why it cannot.
    pub show: Result<ShowTarget, String>,
}

/// Reads what `launch` asks for; see the module docs. Shows are saved to
/// `save_show` (`--save-show`) when given, else by default into
/// `shows_dir`. The error is the loader's.
pub fn load(
    launch: &Launch,
    save_show: Option<&Path>,
    shows_dir: Result<PathBuf, String>,
) -> Result<Found, ConfigError> {
    let path = launch.config.clone();
    let loaded = StudioConfig::load_with_warnings(&path)?;
    let show = ShowTarget::for_run(&loaded, &path, save_show, shows_dir);
    Ok(Found { path, loaded, show })
}

/// The studio file the window may change for a `launch` whose config did
/// not load, or why it may change none; see the module docs.
pub fn editable(launch: &Launch) -> Result<PathBuf, String> {
    if launch.demo {
        return Err(DEMO_LOCKED.to_owned());
    }
    let path = &launch.config;
    let studio = match std::fs::read_to_string(path) {
        Ok(text) if Show::is_show(&text, json(path)) => show::studio_of(&text, json(path), path)
            .ok()
            .flatten()
            .ok_or_else(|| SHOW_LOCKED.to_owned())?,
        // A studio file, or nothing readable: the file named is the
        // studio file.
        _ => path.clone(),
    };
    if json(&studio) {
        Err(JSON_LOCKED.to_owned())
    } else {
        Ok(studio)
    }
}

/// Whether `path` names a JSON file, by its extension, as the loader
/// decides it.
fn json(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "json")
}

/// What the window starts on.
#[derive(Debug)]
pub enum Start {
    /// A studio loaded from the launch's config (boxed: a config is
    /// large).
    Studio(Box<Opened>),
    /// No studio file yet: the source picker.
    Picker,
    /// The launch's config did not load, for this reason: the trouble
    /// card.
    Unloaded(ConfigError),
}

/// A studio loaded from the launch's config.
#[derive(Debug)]
pub struct Opened {
    /// Its config.
    pub config: StudioConfig,
    /// The config's load warnings, for the status bar.
    pub warnings: Vec<String>,
    /// Where Save show writes, or why it cannot.
    pub show: Result<ShowTarget, String>,
    /// The studio file the config was read from, which Sources and
    /// Settings write, or why the window cannot change it (see the docs of
    /// [`super`]).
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
        } else if json(&loaded.studio) {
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

    /// The studio [`load`] `found`; `demo` when it is the demo studio.
    pub fn found(found: Found, demo: bool) -> Self {
        Self::new(found.loaded, found.show, demo)
    }
}

#[cfg(test)]
mod tests;
