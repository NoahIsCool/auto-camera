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
//! already ([`worth_listing`]): one file that the operator's Stop ended
//! is covered by the state and its note, and one whose recording was
//! lost in mid-show by the card's word of that. It stays after the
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

/// The lines for `parts`, the files of a show's recording, oldest first:
/// none when the list tells nothing the card does not say already.
pub fn lines(parts: &[RecordingPart]) -> Vec<Line> {
    if !worth_listing(parts) {
        return Vec::new();
    }
    let mut lines = Vec::new();
    if parts.len() > 1 {
        lines.push(heading(parts.len()));
    }
    let earlier = match parts.len() - parts.len().min(MAX_ROWS) {
        // Its own line takes no more room than a count of one.
        1 => 0,
        n => n,
    };
    let (earlier, shown) = parts.split_at(earlier);
    if !earlier.is_empty() {
        let doubtful = earlier.iter().filter(|p| p.is_doubtful()).count();
        lines.push(counted(earlier.len(), doubtful));
    }
    lines.extend(shown.iter().map(|part| Line {
        text: part.in_words(),
        doubtful: part.is_doubtful(),
        path: Some(part.path.clone()),
    }));
    lines
}

/// Draws the list for `parts` ([`lines`]); a file's line shows the file
/// with its folder on hover.
pub fn show(ui: &mut Ui, parts: &[RecordingPart]) {
    for line in lines(parts) {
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
}

#[cfg(test)]
mod tests;
