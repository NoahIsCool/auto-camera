//! Whether the operator has had the end of an output in front of them.
//!
//! # Theory
//!
//! An output that ends says so on the Output card: its state, the note
//! of its finish and its files. Whether a window that goes owes those
//! words once more depends on whether anybody can have read them, and
//! the one thing the window knows of that is what its frames showed and
//! for how long. [`Witness::frame`] is told each frame's snapshot with
//! the time, and whether that frame had those words on screen: the card
//! can be scrolled out of sight, a form can lie over it, and the window
//! can be behind another (a frame counts only in the window that has
//! the keyboard, the one the operator is working in). An output
//! that is in a session has no end to read. One that is not shows an
//! end, and the witness adds up the time for which frames have shown
//! that same end: a state, a note or a file that reads differently
//! begins the count again, since it is something new to read.
//! [`Witness::has_read`] then holds for an end that the frames have
//! shown for [`READ_AFTER`] in all.
//!
//! The time is counted from one frame to the next, never to now: a
//! frame is on screen until the one after it. And it counts only where
//! the next frame came within [`GAP`]. A window that is drawn draws
//! many frames a second; one that is minimized draws none, nor does one
//! that is wholly covered where the system says so. So an end that came
//! while the window was away has been shown for no time when it comes
//! back, however long ago it came; an end that was shown for a moment
//! before the window went away has been shown for that moment; and the
//! time after the last frame, in which the window waits for its engine
//! to stop, adds nothing.
//!
//! What the window cannot know is what the operator looked at. A window
//! in front that another program's floating window lies over, or that
//! hangs half off its screen, shows its frames to nobody and counts all
//! the same; and one that is in plain sight beside the program the
//! operator types in counts for nothing. The second errs to the safe
//! side: an end is then said once more.
//!
//! # Invariants
//!
//! * Nothing is read of an output in a session, nor before a second
//!   frame.
//! * An end is read only as it stands: the same state, note and files
//!   that the frames showed.
//! * Time counts only between two frames at most [`GAP`] apart of which
//!   the first had the end's words on screen.
//! * The time is given, never read.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ac_engine::{EngineSnapshot, OutputState, OutputView, RecordingPart};

use super::in_session;

/// For how long in all the frames must have shown the end of an output
/// before the operator counts as having had it in front of them: time to
/// notice the amber on the Output card and read a line or two.
pub const READ_AFTER: Duration = Duration::from_secs(5);

/// The longest that two frames can be apart for the time between them to
/// count as time in which the window was drawn: many times what a window
/// that is drawn takes for a frame, and less than anyone is away for.
pub const GAP: Duration = Duration::from_millis(500);

/// What the Output card shows of an output that is in no session.
#[derive(Debug, Clone, PartialEq)]
struct End {
    /// The output's state, with the reason of a failure.
    state: OutputState,
    /// The note of its finish.
    note: Option<String>,
    /// The files of the show, each with how it ended.
    files: Arc<[RecordingPart]>,
}

impl End {
    /// The end that `out` shows.
    fn of(out: &OutputView) -> Self {
        Self {
            state: out.state.clone(),
            note: out.finish_note.clone(),
            files: out.recordings.clone(),
        }
    }

    /// Whether `out` shows this end.
    fn shows(&self, out: &OutputView) -> bool {
        self.state == out.state && self.note == out.finish_note && self.files == out.recordings
    }
}

/// What the window's frames showed of the output's end, and for how
/// long; see the module docs.
#[derive(Debug, Default)]
pub struct Witness {
    /// The end that the newest frame's snapshot held, with the time for
    /// which frames have shown it so far; `None` for an output in a
    /// session.
    shown: Option<(End, Duration)>,
    /// The time of the newest frame, when that frame had the end's words
    /// on screen: what the next frame counts from.
    latest: Option<Instant>,
}

impl Witness {
    /// Takes in the frame that draws `snap` at `now`; `on_screen` says
    /// whether what the Output card says of the output's end was in
    /// sight in it.
    pub fn frame(&mut self, snap: &EngineSnapshot, now: Instant, on_screen: bool) {
        // The frame before was on screen until this one.
        let lasted = self
            .latest
            .take()
            .map(|at| now.saturating_duration_since(at));
        if let (Some((_, total)), Some(lasted)) = (&mut self.shown, lasted)
            && lasted <= GAP
        {
            *total += lasted;
        }
        if in_session(snap) {
            self.shown = None;
            return;
        }
        let same = matches!(&self.shown, Some((end, _)) if end.shows(&snap.output));
        if !same {
            self.shown = Some((End::of(&snap.output), Duration::ZERO));
        }
        self.latest = on_screen.then_some(now);
    }

    /// This witness for the window's next studio, when a restart replaces
    /// the one whose frames it saw: what it has seen shown stays seen,
    /// and the time the restart takes, in which no frame of either
    /// studio was drawn, is not counted.
    pub fn carried(mut self) -> Self {
        self.latest = None;
        self
    }

    /// True when the frames have shown `out`, as it stands, as the end
    /// of the output for [`READ_AFTER`] or longer in all.
    pub fn has_read(&self, out: &OutputView) -> bool {
        matches!(&self.shown, Some((end, total)) if end.shows(out) && *total >= READ_AFTER)
    }
}

#[cfg(test)]
mod tests;
