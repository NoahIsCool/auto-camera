//! The recording path as the operator writes it: a leading `~` stands for
//! the home folder.
//!
//! # Theory
//!
//! A path typed into the window or written in a config never passes a
//! shell, so nothing expands `~` unless the engine does: `~/Movies/show.mp4`
//! would otherwise be a folder named `~` in the working folder.
//! [`expand_home`] is that expansion, a pure function of the path and the
//! home folder. The controller reads the home folder from the environment
//! once, when it is built ([`home_from_env`]), and a test gives one of its
//! own ([`OutputController::with_home`](super::OutputController::with_home)),
//! so no test touches the real home folder.
//!
//! Only what an operator means by it is expanded: `~` alone and `~/…`. A
//! name that merely starts with the sign (`~backup/show.mp4`, another
//! user's home in a shell) is left as it is, and so is `./~/show.mp4`,
//! which is how a folder really named `~` is written.
//!
//! # Invariants
//!
//! * A path whose first component is not `~` is returned unchanged.
//! * A `~` path is never used unexpanded: without a known home folder it
//!   is an error, in words for the operator.
//! * A home folder is used only when it is an absolute path; one that is
//!   empty or relative counts as not known.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What a `~` path is refused with when no home folder is known.
const NO_HOME: &str = "the recording path starts with ~, but this computer's home folder is not \
                       known; type the full path instead";

/// `path` with a leading `~` replaced by `home`; any other path as it is.
/// Fails, in words for the operator, when the path needs a home folder
/// and `home` is `None`.
pub fn expand_home(path: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    let Ok(rest) = path.strip_prefix("~") else {
        return Ok(path.to_path_buf());
    };
    let home = home.ok_or_else(|| NO_HOME.to_owned())?;
    Ok(if rest.as_os_str().is_empty() {
        home.to_path_buf()
    } else {
        home.join(rest)
    })
}

/// The home folder this process was started with: `HOME`, or
/// `USERPROFILE` where that is what names it (Windows).
pub fn home_from_env() -> Option<PathBuf> {
    home_from(|name| std::env::var_os(name))
}

/// The home folder among the environment variables `var` answers for: the
/// first of `HOME` and `USERPROFILE` that is an absolute path.
fn home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(var)
        .map(PathBuf::from)
        .find(|home| home.is_absolute())
}

#[cfg(test)]
mod tests;
