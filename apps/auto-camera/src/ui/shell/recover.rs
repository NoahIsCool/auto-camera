//! From the trouble card to a running studio: what the shell does for each
//! way out the card offers ([`super::trouble`]), and what an Apply means in
//! a window that has no studio running.
//!
//! # Theory
//!
//! The card only says what the operator chose ([`Way`]); the state behind
//! each choice is the shell's, and changes here:
//!
//! * **Sources…** and **Settings…** open the form the console's header
//!   opens, on the studio file as it reads now. Their Apply is the usual
//!   one ([`super::restart`]), which in a window without a studio opens
//!   what the launch asked for over the file just written, so a show the
//!   launch named is still laid over the repaired studio.
//! * **Start a fresh studio** opens the picker empty and marks it
//!   ([`super::Shell::fresh`]). Nothing is touched until its Apply: then
//!   the old file is moved aside ([`trouble::set_aside`]), the new one is
//!   written and started, and if that fails the old file is moved back
//!   ([`trouble::put_back`]), so a fresh studio that does not start costs
//!   nothing. The restarted studio says once where the old file is kept.
//! * **Try again** reads what the launch asked for once more
//!   ([`super::open::load`]) and starts it; when it comes to the same, the
//!   card says so.
//!
//! A change applied over a running studio can also end without one: the
//! new studio does not start, and the old one, started again, does not
//! either (a detector program that has gone). The window is then on the
//! trouble card too ([`apply`]), behind the form that is still open, so
//! its Cancel leads to the same ways out as a launch that did not start.
//!
//! # Invariants
//!
//! * Whatever starts a studio here takes the card away, and whatever
//!   fails leaves the card, or a form with a Cancel back to it.
//! * The studio file of a launch is moved aside only by an Apply of the
//!   fresh picker, and is back in its place whenever that Apply fails,
//!   or the error says where it is.

use std::path::Path;

use ac_engine::ConfigError;

use super::open::{self, Opened};
use super::trouble::{self, Trouble, Way};
use super::{Shell, restart};
use crate::setup::Change;

/// Puts `shell` on the trouble card of a launch whose config did not load
/// for the reason `error`.
pub(super) fn unloaded(shell: &mut Shell, error: &ConfigError) {
    shell.file = open::editable(&shell.setup.launch);
    shell.trouble = Some(Trouble::load(error, &shell.file));
}

/// Takes the `way` out the operator chose on the card, at egui time `now`.
pub(super) fn take(shell: &mut Shell, way: Way, now: f64) {
    match way {
        Way::Sources => shell.picker = shell.new_picker(false),
        Way::Settings => match shell.new_settings() {
            Ok(panel) => shell.settings = Some(panel),
            Err(e) => {
                if let Some(trouble) = &mut shell.trouble {
                    trouble.say(format!("Settings cannot open: {e}"));
                }
            }
        },
        Way::Fresh => {
            shell.picker = shell.new_picker(true);
            shell.fresh = shell.picker.is_some();
        }
        Way::Retry => retry(shell, now),
    }
}

/// Reads what the launch asked for once more and starts it, at egui time
/// `now`; the card stays, with what is wrong now, when that does not work.
fn retry(shell: &mut Shell, now: f64) {
    let before = shell.trouble.take();
    let launch = shell.setup.launch.clone();
    let save_show = shell.setup.save_show.clone();
    match open::load(&launch, save_show.as_deref(), shell.setup.shows.clone()) {
        Ok(found) => {
            for warning in &found.loaded.warnings {
                eprintln!("auto-camera: warning: {warning}");
                tracing::warn!("{warning}");
            }
            tracing::info!("studio read again from {}", found.path.display());
            shell.start(Opened::found(found, launch.demo), now);
        }
        Err(e) => {
            eprintln!("auto-camera: {e}");
            tracing::error!("{e}");
            unloaded(shell, &e);
        }
    }
    if let (Some(trouble), Some(before)) = (&mut shell.trouble, &before) {
        trouble.again(before);
    }
}

/// Applies `change` to the studio file at `path` and starts the studio of
/// `shell` on it, at egui time `now`: [`restart::apply`], around which a
/// fresh studio's old file is moved aside and, on a failure, back. The
/// error says why the studio did not change; see the module docs for what
/// the window is on then.
pub(super) fn apply(
    shell: &mut Shell,
    path: &Path,
    change: &Change,
    now: f64,
) -> Result<(), String> {
    let ran = shell.studio.is_some();
    let kept = if shell.fresh {
        trouble::set_aside(path)?
    } else {
        None
    };
    let said = kept
        .iter()
        .map(|kept| {
            format!(
                "The studio file that was here is kept as {}.",
                kept.display()
            )
        })
        .collect();
    let mut result = restart::apply(shell, path, change, said, now);
    if let (Err(why), Some(kept)) = (&mut result, &kept)
        && let Err(e) = trouble::put_back(kept, path)
    {
        why.push_str(&format!("; and {e}"));
    }
    match &result {
        Ok(()) => {
            shell.trouble = None;
            shell.fresh = false;
        }
        // The studio that ran is gone and did not come back.
        Err(why) if ran && shell.studio.is_none() => {
            shell.trouble = Some(Trouble::start(why, &shell.file));
        }
        Err(_) => {}
    }
    result
}
