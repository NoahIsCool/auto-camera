//! [`SystemInspector`]: the readiness check's questions answered from the
//! file system and by running the ffmpeg tools.
//!
//! # Theory
//!
//! Each answer is the cheapest look that tells the truth:
//!
//! * **Readable** means it opens: a file is opened for reading and closed
//!   unread, a folder is listed. Permission bits alone would miss ACLs,
//!   sandboxes and read-only mounts. A pipe or socket is never opened,
//!   since opening one can block.
//! * **Executable** is the permission bits (any of user, group, other):
//!   finding out more would mean running the program, which the check
//!   never does for anything but the ffmpeg tools.
//! * **Takes new files** means an empty probe file could be created in the
//!   folder (and was removed at once), for the same reason; it is the one
//!   write the check makes.
//! * **Runs** means `tool -version` exited successfully and printed a
//!   line within the deadline ([`SystemInspector::timeout`]). Its output
//!   is read on helper threads while the tool runs (the first mebibyte
//!   kept, the rest drained), so a chatty tool can neither block on a
//!   full pipe nor die on a closed one.
//!
//! # Stopping a tool
//!
//! The tool is run by [`ac_proc::run`], as every tool of the app is. A tool
//! may be a wrapper script whose own children hold its output open after it
//! has been killed, so killing the tool alone would leave them running and
//! the read waiting on them. On Unix the tool therefore runs in a process
//! group of its own, and at the deadline the whole group is killed: the
//! check waits for a tool no longer than the deadline and, for a killed
//! tool to be gone, a second more ([`ac_proc::REAP`]). What is not gone by
//! then sits in a system call that cannot be interrupted; it has its kill,
//! and a thread of its own waits for it. A tool that has printed its
//! version and exited has run, whoever still holds its output: what it
//! started is killed then too, and a holder that is none of its own is not
//! waited for. Its own group also keeps the tool out of the terminal's, so
//! an interrupt at the terminal stops the check but not a tool still
//! running then, which `ffmpeg -version`, done in milliseconds, never is.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use ac_proc::RunError;
use ac_sources::FfmpegTools;

use super::{Entry, Inspect, NoVersion};

/// Probe files created so far, for unique names.
static PROBES: AtomicU64 = AtomicU64::new(0);

/// Answers the check's questions from this machine; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemInspector {
    /// Longest a tool's `-version` may take before it is killed.
    pub timeout: Duration,
}

impl Default for SystemInspector {
    /// Ten seconds per tool: `ffmpeg -version` takes milliseconds, but a
    /// cold disk or a virus scanner can make a first start slow.
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
        }
    }
}

impl Inspect for SystemInspector {
    fn entry(&self, path: &Path) -> Entry {
        match fs::metadata(path) {
            Ok(m) if m.is_file() => Entry::File {
                readable: File::open(path).is_ok(),
                executable: executable(&m),
            },
            Ok(m) if m.is_dir() => Entry::Dir {
                readable: fs::read_dir(path).is_ok(),
            },
            Ok(_) => Entry::Other,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => match fs::read_link(path) {
                Ok(target) => Entry::BrokenLink(target),
                Err(_) => Entry::Missing,
            },
            Err(e) => Entry::Unknown(e.to_string()),
        }
    }

    fn can_create_in(&self, dir: &Path) -> Result<(), String> {
        let n = PROBES.fetch_add(1, Ordering::Relaxed);
        let probe = dir.join(format!(".auto-camera-check-{}-{n}", std::process::id()));
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
            .map_err(|e| e.to_string())?;
        fs::remove_file(&probe)
            .map_err(|e| format!("made {} but cannot remove it: {e}", probe.display()))
    }

    fn version(&self, tool: &Path) -> Result<String, NoVersion> {
        let mut command = Command::new(tool);
        command.arg("-version");
        run_version(command, self.timeout)
    }

    fn find_program(&self, name: &str) -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && executable(&m)))
    }

    fn read_text(&self, path: &Path) -> Result<String, String> {
        fs::read_to_string(path).map_err(|e| e.to_string())
    }

    fn decoder_tools(&self) -> FfmpegTools {
        FfmpegTools::from_env()
    }

    fn home(&self) -> Option<PathBuf> {
        crate::output::paths::home_from_env()
    }
}

/// True when any execute bit is set.
#[cfg(unix)]
fn executable(m: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    m.permissions().mode() & 0o111 != 0
}

/// True: without permission bits, any file may be run.
#[cfg(not(unix))]
fn executable(_: &fs::Metadata) -> bool {
    true
}

/// Runs `command` (a tool with `-version`) for at most `timeout` and
/// returns the first line it printed, without the copyright notice ffmpeg
/// appends; see the module docs.
fn run_version(mut command: Command, timeout: Duration) -> Result<String, NoVersion> {
    let ran = ac_proc::run(&mut command, timeout).map_err(|e| no_version(e, timeout))?;
    if !ran.status.success() {
        return Err(NoVersion::Tool(format!(
            "`-version` failed ({})",
            ran.status
        )));
    }
    let text = ran.stdout_text();
    let line = text.lines().next().unwrap_or("").trim();
    let line = line.split(" Copyright").next().unwrap_or(line).trim();
    if line.is_empty() {
        return Err(NoVersion::Tool(
            "`-version` printed nothing; is it ffmpeg?".into(),
        ));
    }
    Ok(line.to_owned())
}

/// Why a tool that [`ac_proc::run`] did not run to its end, within the
/// `timeout` it was given, has no version. A start that had to give way
/// to another program's for too long says nothing of the tool, and is
/// told apart from every way in which a tool does not run.
fn no_version(e: RunError, timeout: Duration) -> NoVersion {
    match e {
        RunError::Start(e) if e.kind() == std::io::ErrorKind::ResourceBusy => {
            NoVersion::NotStarted(e.to_string())
        }
        RunError::Start(e) if e.kind() == std::io::ErrorKind::NotFound => {
            NoVersion::Tool("not found".to_owned())
        }
        RunError::Start(e) | RunError::Watch(e) => NoVersion::Tool(e.to_string()),
        RunError::Unfinished { .. } => NoVersion::Tool(format!(
            "`-version` did not finish within {} s and was stopped",
            timeout.as_secs_f64()
        )),
    }
}

#[cfg(test)]
mod tests;
