//! Where a recording goes: a file of its own, never an existing one.
//!
//! # Never overwrite, never refuse
//!
//! A recording is the one copy of a show, so nothing here ever writes over
//! a file that exists. But refusing to start because yesterday's recording
//! is still there would also keep the stream off the air, on every show
//! after the first one with the same settings, and whenever an encoder is
//! started again in the middle of a show. So a taken name is not an error:
//! the recording goes to the first free name of the series
//!
//! ```text
//! show.mp4, show-2.mp4, show-3.mp4, …
//! ```
//!
//! ([`numbered`]) in the same folder, and the encoder's config names the
//! file that was really used.
//!
//! # Reserving
//!
//! ffmpeg's tee truncates whatever file it is given (the `-n` guard of the
//! command line does not reach a tee slave), so checking that a name is
//! free and then starting ffmpeg would leave a gap in which another writer
//! could take it. [`reserve`] instead *creates* the file, with
//! `create_new`, which the operating system refuses for anything that
//! exists (a file, a folder, a link to nowhere): the name is this
//! encoder's from then on, and ffmpeg truncates only that empty file. The
//! recording's folder is created first if it is missing.
//!
//! An encoder that ends without having written anything (ffmpeg could not
//! start, or failed before its first write) takes its empty file away
//! again ([`discard_if_empty`]), so a failed start leaves nothing behind
//! and does not use up a name.
//!
//! This is the crate's one place that changes the recording's file system;
//! it runs on the thread that starts the encoder, never on the engine's.
//! (Two others read from it: the recording's size while it is written,
//! in the private `transport` module, and its end once ffmpeg is gone,
//! in [`crate::recording_end`].)

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

use crate::OutputError;
use crate::recording::plain_reason;

/// Names tried for one recording before giving up: the wanted one and its
/// numbered siblings up to this number.
pub const MAX_NUMBERED: u32 = 9999;

/// The `n`th name of `path`'s series: `path` itself for 1, and for 2 and
/// up the number before the extension (`show-2.mp4`, `notes-3`,
/// `a.b-4.mp4`). A path without a file name has no series and is returned
/// as it is.
pub fn numbered(path: &Path, n: u32) -> PathBuf {
    let Some(stem) = path.file_stem().filter(|_| n > 1) else {
        return path.to_path_buf();
    };
    let mut name = OsString::from(stem);
    name.push(format!("-{n}"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    path.with_file_name(name)
}

/// The folder a recording at `path` is in, when the path names one (a
/// bare file name is in the working folder, which exists).
fn folder_of(path: &Path) -> Option<&Path> {
    path.parent().filter(|dir| !dir.as_os_str().is_empty())
}

/// The operating system's text for an I/O error, without its error
/// number.
pub(crate) fn os_text(error: &io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(at) => text[..at].to_owned(),
        None => text,
    }
}

/// An I/O error in the operator's words: the operating system's text
/// without its error number, put plainly where [`plain_reason`] knows it.
fn io_reason(error: &io::Error) -> String {
    plain_reason(&os_text(error))
}

/// True when `path` is written as a folder: it ends with a separator.
fn names_a_folder(path: &Path) -> bool {
    path.as_os_str()
        .to_string_lossy()
        .ends_with(std::path::is_separator)
}

/// Takes the first free name of `wanted`'s series for a new recording and
/// returns it: its folder is created if missing, and the file is created
/// empty, so no other recording can take the name (see the module docs).
///
/// Fails with [`OutputError::Recording`], in words for the operator, when
/// the path is a folder, the folder cannot be created, the file cannot be
/// created, or every name of the series is taken.
pub fn reserve(wanted: &Path) -> Result<PathBuf, OutputError> {
    reserve_within(wanted, MAX_NUMBERED)
}

/// [`reserve`] over the first `last` names of the series.
fn reserve_within(wanted: &Path, last: u32) -> Result<PathBuf, OutputError> {
    if names_a_folder(wanted) || wanted.is_dir() {
        return Err(OutputError::Recording(format!(
            "the recording path {} is a folder; it needs a file name too, such as show.mp4",
            wanted.display()
        )));
    }
    if let Some(dir) = folder_of(wanted) {
        std::fs::create_dir_all(dir).map_err(|e| {
            OutputError::Recording(format!(
                "cannot create the folder {} for the recording: {}",
                dir.display(),
                io_reason(&e)
            ))
        })?;
    }
    for n in 1..=last {
        let candidate = numbered(wanted, n);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(OutputError::Recording(format!(
                    "cannot create the recording {}: {}",
                    candidate.display(),
                    io_reason(&e)
                )));
            }
        }
    }
    Err(OutputError::Recording(format!(
        "{} and its numbered names up to {last} all exist already",
        wanted.display()
    )))
}

/// Removes the recording at `path` if it is still the empty file
/// [`reserve`] made: nothing was recorded, so the name is given back. A
/// file with anything in it, and anything that is not a file, stays.
/// True when the file was found empty, whether or not it could then be
/// removed: it holds nothing of a show either way.
pub fn discard_if_empty(path: &Path) -> bool {
    let empty = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0);
    if empty {
        let _ = std::fs::remove_file(path);
    }
    empty
}

#[cfg(test)]
mod tests;
