//! The watcher's notes about the files of a show's recording.
//!
//! # Theory
//!
//! A show's recording is in one file, or in several when its output
//! stopped by itself and was started again, and the engine keeps the
//! list with how each file ended ([`RecordingPart`]). The log is where
//! that is looked up after the show, and where the window's list sends
//! the operator for the files it only counts. So every file has a line
//! here, with its folder, once how it ended is known:
//! `recording /Volumes/Shows/show.mp4: complete`. A file that needs a
//! look is a warning. A file of which nothing more will be learned is
//! closed all the same, by the engine as it shuts down and in the last
//! snapshot of an engine that died, and has its line as one that could
//! not be checked.
//!
//! How a file ended is known when the finish of its session reports,
//! which is not when the output's state changes: the file of an encoder
//! that died is read a moment after its session failed, and by then a
//! restart may be waiting or running. So these notes hang on the list,
//! not on the state.
//!
//! That a file was begun is in the line of the output that runs
//! (`output running, recording ...`) and is not said again here.
//!
//! # Invariants
//!
//! * Pure, like the rest of the watcher: the notes depend on the lists
//!   seen so far only.
//! * A file's end is noted once, when its part is first seen closed. A
//!   part that was seen open again in between (the next show took the
//!   name of a file that had been moved away) is noted again.
//! * As everywhere in the watcher, what comes and goes within a poll is
//!   missed: a show shorter than that which ends as the one before did,
//!   in a file of the same name, is not noted a second time.
//! * A file that held nothing has no line: the encoder removed it, and
//!   it is no part of the list. Nor has any file a line of how it ended
//!   when the app gave up waiting for an engine that would not stop:
//!   that engine published no last list.

use ac_engine::RecordingPart;
use tracing::Level;

use super::Note;

/// What the watcher remembers of the list: the closed parts of the list
/// it saw last, all of which it has noted.
#[derive(Debug, Default)]
pub(super) struct Noted(Vec<RecordingPart>);

/// The line for `part`, whose end is known: a warning when the file
/// needs a look.
fn note(part: &RecordingPart) -> Note {
    let level = if part.is_doubtful() {
        Level::WARN
    } else {
        Level::INFO
    };
    let text = format!("recording {}: {}", part.path.display(), part.how());
    (level, text)
}

impl Noted {
    /// Adds to `notes` a line for each closed part of `parts` that was
    /// not among the closed parts of the list seen before.
    pub(super) fn observe(&mut self, parts: &[RecordingPart], notes: &mut Vec<Note>) {
        let mut before = std::mem::take(&mut self.0);
        for part in parts.iter().filter(|part| part.end.is_closed()) {
            // Each part seen before accounts for one of this list: two
            // files of one name are two parts.
            match before.iter().position(|seen| seen == part) {
                Some(at) => drop(before.swap_remove(at)),
                None => notes.push(note(part)),
            }
            self.0.push(part.clone());
        }
    }
}

#[cfg(test)]
mod tests;
