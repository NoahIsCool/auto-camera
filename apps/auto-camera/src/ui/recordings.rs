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
//! is covered by the state and its note. It stays after the show, until
//! the next Start, since that is when the files are collected.
//!
//! An output that keeps failing can leave dozens of files, and the card
//! is small. Past [`MAX_ROWS`] the oldest are counted in one line, which
//! also says how many of them need a look; the log has a line for every
//! file. One file more than fits is shown rather than counted: its line
//! takes the room the count would.
//!
//! # Invariants
//!
//! * [`lines`] is pure: the same list gives the same lines.
//! * Every file of a list that is shown has a line of its own or is
//!   counted, and a count that holds a doubtful file is itself doubtful.
//! * A line is amber when a file it tells of needs a look
//!   ([`ac_engine::PartEnd::is_doubtful`]), and only then.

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

/// The line that counts `files` earlier files, `doubtful` of which need
/// a look.
fn counted(files: usize, doubtful: usize) -> Line {
    let text = match doubtful {
        0 => format!("{files} earlier files"),
        n if n == files => {
            format!("{files} earlier files, all of them to look at: the log names each")
        }
        n => format!("{files} earlier files, {n} of them to look at: the log names each"),
    };
    Line {
        text,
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
        lines.push(Line {
            text: format!("Recorded in {} files:", parts.len()),
            doubtful: false,
            path: None,
        });
    }
    let earlier = match parts.len() - parts.len().min(MAX_ROWS) {
        // Its own line takes no more room than a count of one.
        1 => 0,
        n => n,
    };
    let (earlier, shown) = parts.split_at(earlier);
    if !earlier.is_empty() {
        let doubtful = earlier.iter().filter(|p| p.end.is_doubtful()).count();
        lines.push(counted(earlier.len(), doubtful));
    }
    lines.extend(shown.iter().map(|part| Line {
        text: part.in_words(),
        doubtful: part.end.is_doubtful(),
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
