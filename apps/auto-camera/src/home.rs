//! The app's home: the folder a launch without `--config` works in,
//! whichever folder it was started from.
//!
//! # Theory
//!
//! The operator's studio is `config/show.toml`, the demo is
//! `config/demo.toml`, and a new studio is made from
//! `config/file-source.example.toml`, whose detector tables name
//! `../models` and `../sidecars`: all of it relative to one folder, the
//! checkout the installer filled. Started in that folder (a terminal there,
//! the installer's launcher) the working folder is that folder, and the
//! relative paths name what they should. Started anywhere else (the Finder,
//! the Dock, a shortcut, a terminal in the home folder) they named nothing:
//! the window looked like a first run, the source picker wrote a second
//! `config/show.toml` wherever the launch happened to be, with the detector
//! off because no model was beside it, and the operator's own studio seemed
//! lost.
//!
//! So a launch that names no config first finds its home ([`find`]):
//!
//! 1. the working folder, when it has the studio asked for or the example
//!    configs: what a launch from the checkout always was, and what the
//!    tests use;
//! 2. else the nearest folder above the running executable that has the
//!    example configs (`target/release/auto-camera` sits three levels under
//!    its checkout);
//! 3. else none.
//!
//! For 2 the launch moves there: [`settle`] makes that folder the working
//! folder, and from then on the launch is the launch from the checkout
//! that the rest of the app and its tests know. That covers the studio,
//! the examples the picker and Settings read, `models` and `sidecars`, and
//! also what a studio file leaves relative to the working folder on
//! purpose: its recording path and its `ffmpeg`. Resolving the studio's
//! path alone would have left those two behind, with recordings scattered
//! over whichever folders the app was started from. Paths given on the
//! command line were meant against the folder the launch came from, so
//! they are made absolute before the move ([`Cli::anchor`]).
//!
//! For 3 nothing changes: the launch stays where it is, as before, and the
//! window's first-run picker says what is missing ([`Settled::lost`]).
//!
//! An explicit `--config` is left alone: the file named is the studio,
//! wherever it is, and nothing moves.
//!
//! # Invariants
//!
//! * The working folder changes at most once, in `main` before any thread
//!   is started or any path is read.
//! * A launch from a folder that has the studio or the examples never
//!   moves.
//! * [`find`] and [`settle_in`] read only the folders they are given, so
//!   tests pass temporary ones and never depend on the real working folder
//!   or executable.

use std::io;
use std::path::{Path, PathBuf};

use crate::cli::Cli;

/// The file that marks a folder as the app's home: the example every new
/// studio is made from, which the installer's checkout has in `config`.
pub const MARKER: &str = "config/file-source.example.toml";

/// Where a launch without `--config` works; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    /// The working folder: it has the studio or the example configs.
    Here,
    /// This folder, found above the executable: the launch moves there.
    Install(PathBuf),
    /// Nowhere: neither the working folder nor any folder above the
    /// executable has the studio or the examples.
    Unknown,
}

/// The home of a launch started in `cwd` (`None` when the working folder
/// cannot be read) by the executable at `exe` (`None` when its path is not
/// known) that will open `studio`, a path relative to the home; see the
/// module docs for the order.
pub fn find(cwd: Option<&Path>, exe: Option<&Path>, studio: &Path) -> Home {
    let here = |dir: &Path| dir.join(studio).exists() || dir.join(MARKER).is_file();
    if cwd.is_some_and(here) {
        return Home::Here;
    }
    let above = exe.and_then(|exe| {
        exe.ancestors()
            .skip(1)
            .find(|dir| dir.join(MARKER).is_file())
    });
    match above {
        Some(dir) => Home::Install(dir.to_path_buf()),
        None => Home::Unknown,
    }
}

/// What [`settle`] did, for the launch to tell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settled {
    /// A line for stderr and the log: where the launch moved to, or why it
    /// could not.
    pub note: Option<String>,
    /// What the window says where it offers to make a studio, when no home
    /// was found: what is missing and where a new studio would be kept.
    pub lost: Option<String>,
}

/// Finds the home of the launch `cli` asks for and moves there if it is
/// not the working folder, after making the command line's relative paths
/// absolute; see the module docs. Call it once, first thing in `main`.
pub fn settle(cli: &mut Cli) -> Settled {
    let cwd = std::env::current_dir().ok();
    // A link to the executable stands for the executable: its home is
    // found above the file itself.
    let exe = std::env::current_exe()
        .ok()
        .map(|exe| std::fs::canonicalize(&exe).unwrap_or(exe));
    settle_in(cli, cwd.as_deref(), exe.as_deref(), &|dir| {
        std::env::set_current_dir(dir)
    })
}

/// [`settle`] for a launch started in `cwd` by the executable at `exe`,
/// moving with `go` (which makes a folder the working folder).
pub fn settle_in(
    cli: &mut Cli,
    cwd: Option<&Path>,
    exe: Option<&Path>,
    go: &dyn Fn(&Path) -> io::Result<()>,
) -> Settled {
    if cli.config.is_some() || cli.list_audio_devices {
        return Settled::default();
    }
    match find(cwd, exe, &cli.config_path()) {
        Home::Here => Settled::default(),
        Home::Install(dir) => match go(&dir) {
            Ok(()) => {
                if let Some(cwd) = cwd {
                    cli.anchor(cwd);
                }
                Settled {
                    note: Some(format!(
                        "working in {}, the folder Auto Camera is installed in",
                        dir.display()
                    )),
                    lost: None,
                }
            }
            Err(e) => {
                let what = format!(
                    "Auto Camera cannot open its own folder, {}: {e}.",
                    dir.display()
                );
                Settled {
                    note: Some(format!(
                        "cannot work in {}, the folder Auto Camera is installed in: {e}",
                        dir.display()
                    )),
                    lost: Some(lost(&what, cwd)),
                }
            }
        },
        Home::Unknown => Settled {
            note: None,
            lost: Some(lost(NOT_FOUND, cwd)),
        },
    }
}

/// What is wrong when no folder has the example configs.
const NOT_FOUND: &str = "Auto Camera cannot find its own folder, the one its installer filled \
                         (with config, models and sidecars).";

/// What the window says when the launch started in `cwd` has no home,
/// after `what` is wrong: in plain words, where a studio made now would be
/// kept, what it would lack, and the way back to the one the operator had.
fn lost(what: &str, cwd: Option<&Path>) -> String {
    let kept = match cwd {
        Some(cwd) => format!("in {}", cwd.join("config").display()),
        None => "in the folder Auto Camera was started from".to_owned(),
    };
    format!(
        "{what} A studio you set up now is kept {kept}, and its detector stays off, because \
         the model files are in that other folder. If you already have a studio, close this \
         window and start Auto Camera with the Auto Camera launcher in its folder."
    )
}

#[cfg(test)]
mod tests;
