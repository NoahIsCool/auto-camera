//! What the window says of an output as it goes.
//!
//! # Theory
//!
//! Closing the window in mid-show shuts the engine down, which ends the
//! stream and finishes the recording. How that came out is known only
//! once the engine has stopped, and by then the console that would have
//! said it is gone with its engine. A recording that lost its end, an
//! ffmpeg that had to be killed, a show in three files of which one
//! needs a look: all of it went to the log alone, behind a window that
//! had just vanished.
//!
//! So the shutdown gives back what the engine's last snapshot says of
//! the output ([`of`]) whenever the operator has not had that end in
//! front of them. That is so when the shutdown itself ended a session:
//! one that was starting, running, waiting to be started again or being
//! finished when the engine was told to stop. It is as much so when the
//! session ended by itself a moment before: a Stop that is followed by a
//! quick close finishes on one side of the shutdown or the other, by
//! chance, and whoever closed the window has read neither. The window
//! therefore keeps count of what its frames showed ([`Witness`]): an end
//! is read once frames have shown it, unchanged and with the Output
//! card's words of it in sight, for [`READ_AFTER`] (five seconds) in
//! all. Only time in which the window was drawn counts, frame after
//! frame, and only while it was the window in front, so that a window
//! nobody looked at (minimized, or behind the program the operator was
//! working in, or waiting for its engine to stop) has shown nothing,
//! and neither has a card that was scrolled away or lay under a form.
//! An end that was read has had its words on the Output card, and a
//! farewell would only repeat them. (What lies over a window that is in
//! front, the window cannot know: [`witness`] says what that leaves.)
//!
//! The words are the Output card's own: the state as its status line
//! gives it, the note of the finish, and the files as it lists them
//! ([`recordings::lines`]). A farewell is that card read one last time,
//! not a second opinion. Two things are its own. The card does not list
//! the one file of a show that a Stop ended, since its state and note
//! say everything of it; a farewell names that file all the same. And it
//! says where the files lie, since the Output form that held the
//! recording's path is gone with the console.
//!
//! An engine that did not stop in order ([`ac_engine::EngineError`])
//! still published what it knew, and it ends its output before anything
//! that can hang ([`ac_engine::runtime`]). So the newest snapshot there
//! is decides. Where it shows the output ended, that is how it ended,
//! and the farewell says it as ever: a thread that died said its last
//! words, and one that hangs behind its output had finished the output
//! first. Where it shows the session still under way, the engine never
//! came to say how the output ended: it hangs in front of its output,
//! which then has not ended at all, or a Stop was finishing ffmpeg
//! beside it. An ffmpeg that has not ended ends by itself once the app
//! has quit and its inputs close. Nothing is known then of how that
//! comes out, and the farewell says so, with the files as they were
//! last seen ([`Farewell::open`]).
//!
//! Every farewell goes to stderr, for a window that was started from a
//! terminal ([`Farewell::lines`]). The log has its own lines from its
//! watcher, which reads the same snapshots; the one farewell it cannot
//! have, of an output that had not ended, the app writes there too. A
//! window that the operator closed themselves also stays up with it, on
//! a card with one button, when the output ended in anything but a
//! clean end ([`Farewell::keeps_the_window`]). A clean end lets the
//! window go at once, which is what closing asked for. So does an output
//! that has not ended: only quitting ends it, and an operator who closed
//! the window and left must not leave a stream connected behind a card.
//! What the card waits for, and what takes it away, is the shell's to
//! say ([`super::shell`]).
//!
//! # Invariants
//!
//! * [`of`] is pure, and [`Witness`] is told the time, never reads it.
//! * There is a farewell only of an output that had a session, and only
//!   when that session was under way as the engine was told to stop, is
//!   under way still, or ended as the frames did not show, in sight,
//!   for [`READ_AFTER`].
//!
//! [`READ_AFTER`]: witness::READ_AFTER
//! * A farewell keeps the window only for an output that has ended, and
//!   then unless it reads "finished" with no note, in at most one part,
//!   whose file is complete and was not cut off by the output itself.

pub mod witness;

use std::path::{Path, PathBuf};

use ac_engine::output::parts::worth_listing;
use ac_engine::{EngineSnapshot, OutputState, RecordingPart};
use eframe::egui::{self, RichText, Ui};

pub use witness::Witness;

use super::recordings::{self, Line};
use super::{text, theme};

/// The card's heading.
pub const HEADING: &str = "How the output ended";

/// The card's one button, which lets the window go.
pub const QUIT: &str = "Quit Auto Camera";

/// What the status says, before the reason, of an output that had not
/// ended when the engine was given up.
pub const UNKNOWN: &str = "How the output ended is not known";

/// What becomes of an output that was not seen to end.
pub const OPEN: &str = "The output ends once Auto Camera has quit, if it has not ended already.";

/// What to do about the files of an output that had not ended.
pub const PLAY: &str = "Play the end of each recording then to see whether it is all there.";

/// Width of the card's text, in points.
const WIDTH: f32 = 440.0;

/// What the card takes of the window's height beside its words (its
/// headings, its button, its margins and some window around it), in
/// points: the words get the rest, and scroll where that is too little.
const AROUND: f32 = 200.0;

/// The least height the card's words get, in points, however small the
/// window.
const LEAST: f32 = 120.0;

/// How an output ended, for an operator who has not seen it; see the
/// module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Farewell {
    /// The output's last state in the Output card's words ("Output
    /// finished"), or that it is not known, and why.
    pub status: String,
    /// The state itself needs a look: the output did not finish, or how
    /// it ended is not known.
    pub failed: bool,
    /// What the engine says of a finished session that needs a word, as
    /// the Output card gives it; of an output that had not ended, what
    /// becomes of it and what to do about its files.
    pub note: Option<String>,
    /// The Output card would have listed the files: the show is in more
    /// than one part, or its output had stopped by itself.
    pub listed: bool,
    /// The files, a line each as the Output card lists them, and the one
    /// file of a show that the card would not list.
    pub files: Vec<Line>,
    /// The output had not ended when the engine was given up: the engine
    /// hangs in front of it, and it ends when the app has quit.
    pub open: bool,
}

/// True for the output of an engine in which a shutdown ends a session:
/// the output is starting, running or waiting to be started again
/// ([`ac_engine::OutputView::live`]), or is being finished.
fn in_session(snap: &EngineSnapshot) -> bool {
    snap.running && (snap.output.live() || snap.output.state == OutputState::Stopping)
}

/// The files of `parts` for a farewell: the Output card's lines, or the
/// line of the one file that the card would not list.
fn files(parts: &[RecordingPart]) -> Vec<Line> {
    let listed = recordings::lines(parts);
    if !listed.is_empty() {
        return listed;
    }
    let with_file = parts.iter().filter(|part| part.has_file());
    with_file.map(Line::file).collect()
}

/// What there is to say of the output of an engine that was shut down,
/// to an operator whose frames `witness` saw. `before` is the last
/// snapshot read before the engine was told to stop. `last` is the
/// newest there is once the shutdown has returned: the engine's final
/// one when it stopped in order, and otherwise whatever it published
/// last, with `unstopped` saying why it did not stop. `None` when the
/// operator has had the output's end in front of them, and when there
/// was no output to end (see the module docs).
pub fn of(
    before: &EngineSnapshot,
    last: &EngineSnapshot,
    unstopped: Option<&str>,
    witness: &Witness,
) -> Option<Farewell> {
    let out = &last.output;
    let open = in_session(last);
    let unseen = out.state != OutputState::Idle && !witness.has_read(out);
    if !(open || in_session(before) || unseen) {
        return None;
    }
    let files = files(&out.recordings);
    let listed = worth_listing(&out.recordings);
    Some(match unstopped {
        Some(why) if open => {
            let play = (!files.is_empty()).then_some(PLAY);
            let note: Vec<&str> = [OPEN].into_iter().chain(play).collect();
            Farewell {
                status: format!("{UNKNOWN}: {why}."),
                failed: true,
                note: Some(note.join(" ")),
                listed,
                files,
                open,
            }
        }
        _ => Farewell {
            status: format!("Output {}", text::output_state(&out.state)),
            failed: out.state != OutputState::Finished,
            note: out.finish_note.clone(),
            listed,
            files,
            open: false,
        },
    })
}

impl Farewell {
    /// True when the window that the operator closed stays up to say
    /// this: the output has ended, and it did not finish, or the finish
    /// left a note, or the show is in more than one part or its output
    /// had stopped by itself, or a file needs a look. False for a clean
    /// end, which says nothing new, and for an output that has not
    /// ended, which only quitting ends.
    pub fn keeps_the_window(&self) -> bool {
        let look = self.failed
            || self.note.is_some()
            || self.listed
            || self.files.iter().any(|line| line.doubtful);
        look && !self.open
    }

    /// The farewell as lines for stderr and the log: the state, the
    /// note, and the files, each file with its folder.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![self.status.clone()];
        lines.extend(self.note.clone());
        lines.extend(self.files.iter().map(with_folder));
        lines
    }

    /// The one folder that every file named here lies in, if there are
    /// files and it is one.
    fn folder(&self) -> Option<PathBuf> {
        let mut folders = self.files.iter().filter_map(|line| line.path.as_deref());
        let first = folder_of(folders.next()?)?;
        folders
            .all(|path| folder_of(path) == Some(first))
            .then(|| first.to_owned())
    }

    /// Draws the card into `ui`, with its button live when `ready`; true
    /// once the operator pressed it, which lets the window go. What it
    /// says ([`Self::words`]) scrolls where the window is too low for
    /// it, so that the button is in reach whatever ffmpeg wrote.
    pub fn show(&self, ui: &mut Ui, ready: bool) -> bool {
        ui.set_width(WIDTH);
        ui.label(theme::caps(ui, "Output"));
        ui.add_space(2.0);
        ui.label(theme::semibold(ui, HEADING, theme::LARGE).color(theme::TEXT_STRONG));
        ui.add_space(6.0);
        let room = (ui.ctx().content_rect().height() - AROUND).max(LEAST);
        egui::ScrollArea::vertical()
            .max_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| self.words(ui));
        ui.add_space(12.0);
        let mut quit = false;
        let footer = egui::vec2(ui.available_width(), 28.0);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(footer, right, |ui| {
            quit = ui.add_enabled(ready, theme::primary(ui, QUIT)).clicked();
        });
        quit
    }

    /// Draws what the card says into `ui`: the state, the note, and the
    /// files, followed by where they lie: once, when it is one folder,
    /// and otherwise on each file's line.
    fn words(&self, ui: &mut Ui) {
        let status = RichText::new(&self.status).strong();
        ui.label(if self.failed {
            status.color(theme::AMBER)
        } else {
            status
        });
        if let Some(note) = &self.note {
            ui.label(note);
        }
        if !self.files.is_empty() {
            ui.add_space(4.0);
        }
        let folder = self.folder();
        for line in &self.files {
            match &folder {
                Some(_) => recordings::label(ui, line),
                None => {
                    let text = with_folder(line);
                    recordings::label(
                        ui,
                        &Line {
                            text,
                            ..line.clone()
                        },
                    );
                }
            }
        }
        if let Some(folder) = &folder {
            let place = format!("In {}", folder.display());
            ui.label(RichText::new(place).color(theme::TEXT_WEAK));
        }
    }
}

/// The folder that the file at `path` lies in, if it names one.
fn folder_of(path: &Path) -> Option<&Path> {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
}

/// The text of `line`, followed for a file by where it lies: "(in
/// /Volumes/Shows)", or the whole path where that names no folder.
fn with_folder(line: &Line) -> String {
    let Some(path) = &line.path else {
        return line.text.clone();
    };
    match folder_of(path) {
        Some(folder) => format!("{} (in {})", line.text, folder.display()),
        None => format!("{} ({})", line.text, path.display()),
    }
}

#[cfg(test)]
mod tests;
