//! The files of a show's recording, on the Output card.
//!
//! # Theory
//!
//! The card's state and counts are the newest session's. A show whose
//! output stopped by itself is in more than that tells: in a file that
//! stops short, and once the output was started again in several files
//! side by side, of which every one but the last ends where its encoder
//! went. The engine keeps the list of those files with how each ended
//! ([`RecordingPart`]); this module puts it into lines for the card, a
//! file a line, the oldest first.
//!
//! The list is shown only when it tells something the card does not say
//! already ([`worth_listing`]): one part that the operator's Stop ended
//! is covered by the state and its note, which also say when nothing
//! was recorded, and one whose recording was lost in mid-show by the
//! header's word of that while its session runs. Once the output has
//! stopped by itself nothing else on the card speaks of the part, lost
//! recording or not, file or none. It stays after the
//! show, since that is when the files are collected, until the engine
//! begins a new list at the next Start ([`ac_engine::output::parts`]),
//! or until the engine itself is started anew: an Apply in Sources or
//! Settings begins with an output that has had no show. The log keeps
//! its line for each file either way.
//!
//! Several files never join: between two of them lies the time the
//! output was down, of which nothing is recorded. The heading says so,
//! since "its last moments may be missing" speaks of the first file's
//! end alone.
//!
//! A session whose recording was given up before its first byte, or
//! that had to go on without the recording, ran and left no file
//! ([`RecordingPart::has_file`]). The engine keeps its part, and the
//! card says of all such parts together, in one line above the files,
//! that a part of the show was not recorded, with the newest reason
//! that is known. Neighbours are one stretch of the show (nothing was
//! recorded between them either, and an output that cannot write adds
//! one at every restart), so the line counts stretches and not
//! sessions. When no part has a file it says that nothing of the show
//! was recorded. Such parts are not listed as files and not counted
//! among them: the name one had is free, and a later file may bear it.
//!
//! An output that keeps failing can leave dozens of files, and the card
//! is small. Past [`MAX_ROWS`] the oldest are counted in one line, which
//! also says how many of them need a look, and sends the operator to
//! the log for their names. One file more than fits is shown rather
//! than counted: its line takes the room the count would.
//!
//! # Invariants
//!
//! * [`lines`] is pure: the same list gives the same lines.
//! * Every file of a list that is shown has a line of its own or is
//!   counted, and a count that holds a doubtful file is itself doubtful.
//! * A list that is shown and holds a part without a file says, in a
//!   line that is always amber, that a part of the show was not
//!   recorded, and that nothing was when no part has a file; no file's
//!   line and no count stands for such a part.
//! * A line is amber when a file it tells of needs a look
//!   ([`RecordingPart::is_doubtful`]), and only then.

use std::path::PathBuf;

use ac_engine::RecordingPart;
use ac_engine::output::parts::worth_listing;
use eframe::egui::{RichText, Ui};

use super::theme;

/// The most files that get a line each when older ones are counted; see
/// the module docs.
pub const MAX_ROWS: usize = 8;

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// What it says.
    pub text: String,
    /// It tells of a file that needs a look, or counts one.
    pub doubtful: bool,
    /// The file it names, with its folder, for the line's hover; `None`
    /// for a line about several files.
    pub path: Option<PathBuf>,
}

impl Line {
    /// The line of the one file of `part`: its name and how it ended,
    /// doubtful when the file needs a look, with the file itself for
    /// the hover.
    pub fn file(part: &RecordingPart) -> Self {
        Self {
            text: part.in_words(),
            doubtful: part.is_doubtful(),
            path: Some(part.path.clone()),
        }
    }
}

/// The line above the files of a show that is in `files` of them: how
/// many there are, and that they do not join.
fn heading(files: usize) -> Line {
    let gaps = if files == 2 { "a gap" } else { "gaps" };
    Line {
        text: format!("Recorded in {files} files, with {gaps} between them:"),
        doubtful: false,
        path: None,
    }
}

/// The line that counts `files` earlier files, `doubtful` of which need
/// a look. Their names are in the log, whether they need one or not:
/// they are files to collect all the same.
fn counted(files: usize, doubtful: usize) -> Line {
    let look = match doubtful {
        0 => String::new(),
        n if n == files => ", all of them to look at".to_owned(),
        n => format!(", {n} of them to look at"),
    };
    Line {
        text: format!("{files} earlier files{look}: the log names each"),
        doubtful: doubtful > 0,
        path: None,
    }
}

/// The line for the parts of `parts` that left no file: that a part of
/// the show was not recorded, or how many stretches of it, or that
/// nothing was when no part has a file, with the newest reason that is
/// known. `None` when every part has its file.
fn unrecorded(parts: &[RecordingPart]) -> Option<Line> {
    let without = || parts.iter().filter(|part| !part.has_file());
    // Neighbours are one stretch: nothing was recorded between them.
    let stretches = parts
        .chunk_by(|a, b| a.has_file() == b.has_file())
        .filter(|run| run.first().is_some_and(|part| !part.has_file()))
        .count();
    let why = without()
        .rev()
        .find_map(RecordingPart::why_nothing)
        .map_or_else(String::new, |why| format!(" ({why})"));
    let text = match stretches {
        0 => return None,
        _ if without().count() == parts.len() => format!("Nothing of the show was recorded{why}"),
        1 => format!("A part of the show was not recorded{why}"),
        n => format!("{n} parts of the show were not recorded{why}"),
    };
    Some(Line {
        text,
        doubtful: true,
        path: None,
    })
}

/// The lines for `parts`, the parts of a show's recording, oldest
/// first: none when the list tells nothing the card does not say
/// already. Parts that left no file come first, in one line
/// ([`unrecorded`]), and the files follow.
pub fn lines(parts: &[RecordingPart]) -> Vec<Line> {
    if !worth_listing(parts) {
        return Vec::new();
    }
    let mut lines: Vec<Line> = unrecorded(parts).into_iter().collect();
    let files: Vec<&RecordingPart> = parts.iter().filter(|part| part.has_file()).collect();
    if files.len() > 1 {
        lines.push(heading(files.len()));
    }
    let earlier = match files.len() - files.len().min(MAX_ROWS) {
        // Its own line takes no more room than a count of one.
        1 => 0,
        n => n,
    };
    let (earlier, shown) = files.split_at(earlier);
    if !earlier.is_empty() {
        let doubtful = earlier.iter().filter(|p| p.is_doubtful()).count();
        lines.push(counted(earlier.len(), doubtful));
    }
    lines.extend(shown.iter().map(|part| Line::file(part)));
    lines
}

/// Draws `line`: amber when it tells of a file that needs a look; a
/// file's line shows the file with its folder on hover.
pub fn label(ui: &mut Ui, line: &Line) {
    let text = RichText::new(&line.text);
    let label = ui.label(if line.doubtful {
        text.color(theme::AMBER)
    } else {
        text
    });
    if let Some(path) = &line.path {
        label.on_hover_text(path.display().to_string());
    }
}

/// Draws the list for `parts` ([`lines`]), a line each ([`label`]).
pub fn show(ui: &mut Ui, parts: &[RecordingPart]) {
    for line in lines(parts) {
        label(ui, &line);
    }
}

#[cfg(test)]
mod tests;
