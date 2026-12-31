//! The files a show's recording is in, and how each of them ended.
//!
//! # Theory
//!
//! A show is in one recording only while its output never stops by
//! itself. Each time the encoder is started again (`restart`) the
//! recording takes a new file beside the one before (`show-2.mp4`,
//! [`ac_output::record_path`]). At the end the show is in as many files
//! as it had sessions that recorded, and every file but the last stops
//! where its encoder stopped: as a rule without the index a finished
//! recording ends with, and short of its last moments
//! ([`ac_output::recording_end`]).
//!
//! The operator has to learn both things, that there is more than one
//! file and how each ended, and the rest of the view tells neither. It
//! names the file of the newest session alone, and what it says of an
//! end (`ending`) is said of the file that the operator's Stop ended.
//! A Stop that finds no encoder, because a restart was waiting, reads
//! `Finished` at once; an ffmpeg that ended by itself and is not started
//! again leaves a session that is `Failed` with what ffmpeg wrote. Of the
//! file such an encoder left, nothing was said at all.
//!
//! So the controller keeps the list of the show's recording files
//! ([`Parts`]), and the view carries it
//! ([`OutputView::recordings`](crate::snapshot::OutputView::recordings)).
//! A part begins when a session's encoder is up with a recording. It is
//! closed when the finish of that encoder reports, with how its file
//! ends as the encoder read it once ffmpeg was gone, and with who ended
//! the session: the operator's Stop or the engine's shutdown
//! ([`PartEnd::Stopped`]), or the output itself
//! ([`PartEnd::Interrupted`]). The list is the show's: the operator's
//! Start begins a new one, a restart adds to it, and it is kept after
//! the show, as the last statistics are.
//!
//! An encoder that stopped by itself is found by the controller before
//! its finish has read the file, as a rule a tick before and by seconds
//! when the file's drive hangs. For that time the part is neither
//! written nor known ([`PartEnd::Checking`]): the output may already be
//! running again in the next file, and two files would read as being
//! written.
//!
//! A file that turned out empty is no part of the show: the encoder
//! removes it ([`ac_output::recording_end::settle_within`]), and its
//! part is taken out of the list.
//!
//! What is said of a part ([`PartEnd::in_words`]) is said of a named
//! file, in a few words that can stand beside its name in a list or in a
//! line of the log. The words of a part the operator's Stop ended repeat
//! what the session's own end says (`ending`); they are there so that a
//! list of several files is whole.
//!
//! # Invariants
//!
//! * A part is listed from the moment its session's encoder is up until
//!   the operator's next Start, unless its file turned out empty.
//! * A part is closed once, by the finish of its own session. A result
//!   for a session of an earlier show finds no part and changes nothing.
//! * A part only moves on: from open to being checked or closed, from
//!   being checked to closed.
//! * After [`Parts::give_up`], which a shutdown ends with, every part
//!   is closed.
//! * [`PartEnd::in_words`] says "complete" only of a file the encoder
//!   read as complete.
//! * Nothing here reads a file or a clock: the ends are the encoder's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ac_output::RecordingEnd;

/// What is said of a file whose end nobody could read.
const UNCHECKED: &str = "could not be checked: play its end to see whether it is all there";

/// How one file of a show's recording ended; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartEnd {
    /// The file is being written: its session runs, or is being stopped
    /// and ffmpeg is writing the file's end.
    Open,
    /// The output stopped by itself while the file was written, and the
    /// finish that reads how the file ends has not reported yet.
    Checking,
    /// The session that wrote it was stopped, by the operator or by the
    /// engine shutting down: how the file ends as the encoder read it,
    /// or `None` when the finish brought no reading.
    Stopped(Option<RecordingEnd>),
    /// The output stopped by itself while the file was written (ffmpeg
    /// ended, or was killed): the file stops there, and this is how it
    /// ends, or `None` when the finish brought no reading.
    Interrupted(Option<RecordingEnd>),
}

impl PartEnd {
    /// This end in a few words that follow the file's name; see the
    /// module docs.
    pub fn in_words(&self) -> String {
        let (end, by_itself) = match self {
            Self::Open => return "being written".to_owned(),
            Self::Checking => return "being checked".to_owned(),
            Self::Stopped(end) => (end, false),
            Self::Interrupted(end) => (end, true),
        };
        match (end, by_itself) {
            (Some(RecordingEnd::Complete), false) => "complete".to_owned(),
            (Some(RecordingEnd::Complete), true) => {
                "complete up to where the output stopped by itself".to_owned()
            }
            (Some(RecordingEnd::Cut), false) => "not finished: its end may be missing".to_owned(),
            (Some(RecordingEnd::Cut), true) => {
                "stops where the output stopped by itself: its last moments may be missing"
                    .to_owned()
            }
            (Some(RecordingEnd::GivenUp(why)), _) => format!("stopped during the show ({why})"),
            (Some(RecordingEnd::Unknown(why)), _) => {
                format!("could not be checked ({why}): play its end to see whether it is all there")
            }
            // An empty file is removed and its part taken out; one that
            // could not be removed holds nothing all the same.
            (Some(RecordingEnd::Empty), _) => "nothing was recorded".to_owned(),
            (None, _) => UNCHECKED.to_owned(),
        }
    }

    /// True once the finish of the file's session has reported, or will
    /// not any more: what the end says is final.
    pub fn is_closed(&self) -> bool {
        matches!(self, Self::Stopped(_) | Self::Interrupted(_))
    }

    /// True when the operator should look at the file: it is closed and
    /// was not read as complete.
    pub fn is_doubtful(&self) -> bool {
        self.is_closed()
            && !matches!(
                self,
                Self::Stopped(Some(RecordingEnd::Complete))
                    | Self::Interrupted(Some(RecordingEnd::Complete))
            )
    }

    /// True for a file that stops where the output stopped by itself,
    /// also while its end is still being read.
    pub fn is_interrupted(&self) -> bool {
        matches!(self, Self::Checking | Self::Interrupted(_))
    }
}

/// One file of a show's recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingPart {
    /// The file.
    pub path: PathBuf,
    /// How it ended, once it has.
    pub end: PartEnd,
}

impl RecordingPart {
    /// The file's name without its folder, as a list shows it: the
    /// files of one show lie side by side.
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// The part in one line: the file's name and how it ended.
    pub fn in_words(&self) -> String {
        format!("{}: {}", self.name(), self.end.in_words())
    }
}

/// True when a list of `parts` has something to tell that the view of
/// the newest session does not: the show is in more than one file, or a
/// file stops where the output stopped by itself.
pub fn worth_listing(parts: &[RecordingPart]) -> bool {
    parts.len() > 1 || parts.iter().any(|part| part.end.is_interrupted())
}

/// Who ended the session whose finish closes a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EndedBy {
    /// The operator's Stop, or the engine's shutdown.
    Stop,
    /// The output itself: its ffmpeg ended, or its session was failed.
    Itself,
}

/// The files of the show's recording, oldest first; see the module docs.
#[derive(Debug, Default)]
pub(super) struct Parts {
    /// Each part with the number of the session that wrote it.
    entries: Vec<(u64, RecordingPart)>,
    /// The parts as the view carries them, made anew at every change so
    /// that a snapshot takes them without copying.
    listed: Arc<[RecordingPart]>,
}

impl Parts {
    /// Begins the list of a new show.
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.relist();
    }

    /// The encoder of `session` is up and records to `path`.
    pub(super) fn begin(&mut self, session: u64, path: &Path) {
        let part = RecordingPart {
            path: path.to_path_buf(),
            end: PartEnd::Open,
        };
        self.entries.push((session, part));
        self.relist();
    }

    /// The encoder of `session` was found to have stopped by itself:
    /// its part is written no more, and its end is awaited from the
    /// finish. Changes nothing for a session without an open part.
    pub(super) fn interrupted(&mut self, session: u64) {
        let open = self
            .entries
            .iter_mut()
            .find(|(of, part)| *of == session && part.end == PartEnd::Open);
        if let Some((_, part)) = open {
            part.end = PartEnd::Checking;
            self.relist();
        }
    }

    /// The finish of the encoder of `session` reported: its file ends as
    /// `end` says (`None`: the finish read nothing), and `by` ended the
    /// session. A file that is empty is no part of the show. Changes
    /// nothing for a session without a part that is not closed yet.
    pub(super) fn close(&mut self, session: u64, end: Option<RecordingEnd>, by: EndedBy) {
        let Some(at) = self
            .entries
            .iter()
            .position(|(of, part)| *of == session && !part.end.is_closed())
        else {
            return;
        };
        if end == Some(RecordingEnd::Empty) {
            self.entries.remove(at);
        } else if let Some((_, part)) = self.entries.get_mut(at) {
            part.end = match by {
                EndedBy::Stop => PartEnd::Stopped(end),
                EndedBy::Itself => PartEnd::Interrupted(end),
            };
        }
        self.relist();
    }

    /// Nothing more will report: every part not closed yet is closed
    /// without a reading. The open one of `stopping` (the session a stop
    /// was ending, if any) was stopped, and any other was interrupted.
    pub(super) fn give_up(&mut self, stopping: Option<u64>) {
        let mut changed = false;
        for (session, part) in &mut self.entries {
            if part.end.is_closed() {
                continue;
            }
            let stopped = part.end == PartEnd::Open && Some(*session) == stopping;
            part.end = if stopped {
                PartEnd::Stopped(None)
            } else {
                PartEnd::Interrupted(None)
            };
            changed = true;
        }
        if changed {
            self.relist();
        }
    }

    /// The parts, for the view.
    pub(super) fn listed(&self) -> Arc<[RecordingPart]> {
        self.listed.clone()
    }

    /// Makes the view's list anew from the entries.
    fn relist(&mut self) {
        self.listed = self.entries.iter().map(|(_, part)| part.clone()).collect();
    }
}

#[cfg(test)]
mod tests;
