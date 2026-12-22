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
//! # The saved show
//!
//! Save show writes what the operator built in the window (prompts, the
//! director's mode, the transition) to a show file, by default in the
//! app's data folder under a name made from the studio file's
//! ([`crate::show`]). A launch that named nothing (no `--config`, no
//! `--demo`, no `--save-show`) is the operator opening their studio, and
//! it opens with that show laid over it, as `--config` on the show file
//! would open it, so that what was saved is there the next day without a
//! long path to type ([`reopen`]); the window says so once
//! ([`SHOW_REOPENED`]) and saves back to the same file. The file at that
//! name is opened only when it is a show and names this studio file: a
//! show of another studio is left alone, silently, and Save show will say
//! so if it is asked to write there. A saved show that does not open (a
//! newer build's, or one that no longer fits the studio) never keeps the
//! studio from opening: the studio opens as its file has it, and the
//! window says that the show was left out ([`SHOW_LEFT_OUT`]).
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
//! * Nothing here writes a file, and nothing starts an engine.
//! * The notes for the window are plain sentences of this module's own;
//!   a loader's reason, which may speak of schemas and files, goes to
//!   stderr and the log.
//! * A launch that named its config (`--config`, `--demo`) or its show
//!   file (`--save-show`) opens exactly what it named.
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

/// What the status bar says once when a launch opened the operator's
/// saved show over their studio.
pub const SHOW_REOPENED: &str = "Your saved show is open: the prompts, the director and the \
                                 transition are as you saved them.";

/// What the status bar says once when the operator's saved show did not
/// open, and their studio opened without it. The loader's reason goes to
/// stderr and the log: it is written for whoever is asked for help.
pub const SHOW_LEFT_OUT: &str = "Your saved show could not be opened, so the studio is as its \
                                 own file has it.";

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
    /// What the window says once about how the studio was opened (the
    /// saved show laid over it, or why it was left out), in plain words.
    pub notes: Vec<String>,
}

/// Reads what `launch` asks for; see the module docs. Shows are saved to
/// `save_show` (`--save-show`) when given, else by default into
/// `shows_dir`, from where a plain launch also opens the show saved for
/// its studio. The error is the loader's.
pub fn load(
    launch: &Launch,
    save_show: Option<&Path>,
    shows_dir: Result<PathBuf, String>,
) -> Result<Found, ConfigError> {
    let path = launch.config.clone();
    let loaded = StudioConfig::load_with_warnings(&path)?;
    let show = ShowTarget::for_run(&loaded, &path, save_show, shows_dir);
    let found = Found {
        path,
        loaded,
        show,
        notes: Vec::new(),
    };
    // The operator's own studio, opened by a launch that named nothing.
    let own = launch.plain && save_show.is_none() && !found.loaded.show;
    Ok(if own { reopen(found) } else { found })
}

/// The studio `found` with the show saved for it laid over it, when there
/// is one; see the module docs. A saved show that does not open leaves
/// the studio as it was found, with a note saying so; the reason is
/// printed and logged here.
fn reopen(found: Found) -> Found {
    let Ok(target) = &found.show else {
        return found;
    };
    let path = target.path.display();
    match saved(target) {
        None => found,
        Some(Ok(loaded)) => {
            eprintln!("auto-camera: opened the saved show {path}");
            tracing::info!("opened the saved show {path}");
            Found {
                path: target.path.clone(),
                show: Ok(ShowTarget {
                    base: loaded.base.clone(),
                    ..target.clone()
                }),
                loaded,
                notes: vec![SHOW_REOPENED.to_owned()],
            }
        }
        Some(Err(why)) => {
            eprintln!("auto-camera: warning: the saved show {path} was left out: {why}");
            tracing::warn!("the saved show {path} was left out: {why}");
            Found {
                notes: vec![SHOW_LEFT_OUT.to_owned()],
                ..found
            }
        }
    }
}

/// The show saved at `target` opened over its studio file as `--config`
/// opens a show; `None` when no show of this studio is there (no file, a
/// file that is no show, or the show of another studio file), and the
/// reason when the show that is there does not open.
fn saved(target: &ShowTarget) -> Option<Result<LoadedConfig, String>> {
    let path = &target.path;
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(Err(format!("cannot read {}: {e}", path.display()))),
    };
    if !Show::is_show(&text, json(path)) {
        return None;
    }
    match show::studio_of(&text, json(path), path) {
        Ok(Some(studio)) if show::same_file(&studio, &target.studio) => {}
        Ok(_) => return None,
        // A show this build cannot read, under this studio's name.
        Err(why) => return Some(Err(why)),
    }
    let opened = StudioConfig::load_with_warnings(path).map_err(|e| e.to_string());
    Some(opened.and_then(|loaded| {
        // What the loader laid the show over is what the show names.
        if show::same_file(&loaded.studio, &target.studio) {
            Ok(loaded)
        } else {
            Err(format!(
                "it lies over {}, which is another studio file",
                loaded.studio.display()
            ))
        }
    }))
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
    /// What the window says once about how the studio was opened
    /// ([`Found::notes`]), before the warnings.
    pub notes: Vec<String>,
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
            notes: Vec::new(),
            show,
            file,
            base: loaded.base,
        }
    }

    /// The studio [`load`] `found`; `demo` when it is the demo studio.
    pub fn found(found: Found, demo: bool) -> Self {
        Self {
            notes: found.notes,
            ..Self::new(found.loaded, found.show, demo)
        }
    }
}

#[cfg(test)]
mod tests;
