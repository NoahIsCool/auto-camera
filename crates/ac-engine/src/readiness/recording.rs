//! The readiness check's look at the recording path: what starting the
//! output would do with it, found out without doing it.
//!
//! # Theory
//!
//! Starting the output never overwrites a recording and never refuses to
//! start because one exists: it makes the recording's folder when that is
//! missing and takes the next free name beside a file that is already
//! there ([`ac_output::record_path`]). So only three things stop a
//! recording, and they are the problems reported here: a path that names
//! a folder, a folder that takes no new files, and a missing folder that
//! cannot be made (the nearest folder above it that exists is asked,
//! since that is where the making would fail).
//!
//! # Invariants
//!
//! * The path is looked at as the output would use it: a leading `~`
//!   expanded to the home folder ([`crate::output::paths`]), a relative
//!   one from the working folder. A `~` on a machine whose home folder is
//!   not known is a problem, as it is at the start.
//! * A recording that exists is an `ok` finding, never a problem: it is
//!   kept, and the next show records beside it.
//! * Nothing is made: a missing folder is only asked about, through the
//!   folder above it (one empty probe file, removed at once).

use std::path::Path;

use super::{Checker, Entry};

/// The key the findings are about.
const WHAT: &str = "output.record_path";

impl Checker<'_> {
    /// Looks at the recording path `written` (not empty).
    pub(super) fn recording(&mut self, written: &Path) {
        let home = self.inspector.home();
        let path = match crate::output::paths::expand_home(written, home.as_deref()) {
            Ok(path) => path,
            Err(why) => return self.problem(format!("{WHAT}: {why}")),
        };
        let path = path.as_path();
        match self.inspector.entry(path) {
            Entry::Missing => {}
            Entry::Unknown(why) => {
                self.problem(format!("{WHAT}: cannot look at {}: {why}", path.display()));
            }
            Entry::Dir { .. } => {
                return self.problem(format!(
                    "{WHAT}: {} is a folder; it needs a file name too, such as show.mp4",
                    path.display()
                ));
            }
            _ => self.ok(format!(
                "{WHAT}: {} exists and is kept; the recording takes the next free name \
                 beside it",
                path.display()
            )),
        }
        let dir = folder(path.parent().unwrap_or(Path::new("")));
        let shown = shown(dir);
        match self.inspector.entry(dir) {
            Entry::Dir { .. } => match self.inspector.can_create_in(dir) {
                Ok(()) => self.ok(format!("{WHAT}: folder {shown} takes new files")),
                Err(why) => self.problem(format!("{WHAT}: cannot create a file in {shown}: {why}")),
            },
            Entry::Missing => self.missing_folder(dir, &shown),
            Entry::Unknown(why) => self.problem(format!("{WHAT}: cannot look at {shown}: {why}")),
            _ => self.problem(format!("{WHAT}: {shown} is not a folder")),
        }
    }

    /// The finding for a recording folder `dir` (shown as `shown`) that
    /// does not exist: starting the output makes it, which works when the
    /// nearest folder above it that exists takes new entries.
    fn missing_folder(&mut self, dir: &Path, shown: &str) {
        let cannot = format!("{WHAT}: folder {shown} does not exist and cannot be made");
        for above in dir.ancestors().skip(1).map(folder) {
            let at = self::shown(above);
            match self.inspector.entry(above) {
                Entry::Missing => continue,
                Entry::Dir { .. } => match self.inspector.can_create_in(above) {
                    Ok(()) => self.ok(format!(
                        "{WHAT}: folder {shown} does not exist yet; starting the output makes it"
                    )),
                    Err(why) => {
                        self.problem(format!("{cannot}: nothing can be made in {at}: {why}"))
                    }
                },
                Entry::Unknown(why) => {
                    self.problem(format!("{cannot}: cannot look at {at}: {why}"))
                }
                _ => self.problem(format!("{cannot}: {at} is not a folder")),
            }
            return;
        }
        self.problem(format!("{cannot}: no folder above it exists"));
    }
}

/// `dir` as a folder to ask about: the working folder for the empty path
/// a bare file name has for a parent.
fn folder(dir: &Path) -> &Path {
    if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    }
}

/// How a folder is shown: a relative one marked as taken from the working
/// folder.
fn shown(dir: &Path) -> String {
    if dir.is_relative() {
        format!("{} (from the working folder)", dir.display())
    } else {
        dir.display().to_string()
    }
}
