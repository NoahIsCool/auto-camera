//! The files a show's recording is in, and how each of them ended.
//!
//! # Theory
//!
//! A show is in one recording only while its output never stops
//! unexpectedly. Each time the encoder is started again (`restart`) the
//! recording takes a new file beside the one before (`show-2.mp4`,
//! [`ac_output::record_path`]). At the end the show is in as many files
//! as it had sessions that recorded, and every file but the last stops
//! where its encoder stopped: as a rule without the index a finished
//! recording ends with, and short of its last moments
//! ([`ac_output::recording_end`]). Between two files lies the time the
//! output was down, of which there is no recording at all.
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
//! ([`PartEnd::Interrupted`]). The list is the show's: a restart adds to
//! it, it is kept after the show, as the last statistics are, and the
//! operator's Start begins a new one.
//!
//! An encoder that stopped by itself is found by the controller before
//! its finish has read the file, as a rule a tick before and by seconds
//! when the file's drive hangs. For that time the part is neither
//! written nor known ([`PartEnd::Checking`]): the output may already be
//! running again in the next file, and two files would read as being
//! written. A Start that comes in that time keeps such a part on the
//! new show's list: what became of the file is still owed to the
//! operator, and the list is the one place that tells it.
//!
//! Beside a stream a recording can stop while its session goes on:
//! ffmpeg gives the file up when it cannot write it, and streams on.
//! The part of such a file stays as it is, written by a session that
//! runs, and carries the reason ([`RecordingPart::lost`]): from then on
//! it reads as stopped in mid-show, whatever becomes of the session
//! later.
//!
//! A file that holds nothing is no part of the show: the encoder
//! removes it ([`ac_output::recording_end::settle_within`]), and its
//! part is taken out of the list. That is a session that was given no
//! frame, and a recording that was given up before its first byte.
//!
//! What is said of a part ([`RecordingPart::how`]) is said of a named
//! file, in a few words that can stand beside its name in a list or in a
//! line of the log. The words of a part the operator's Stop ended repeat
//! what the session's own end says (`ending`); they are there so that a
//! list of several files is whole.
//!
//! # Invariants
//!
//! * A part is listed from the moment its session's encoder is up until
//!   the operator's next Start, unless its file holds nothing; one whose
//!   end is still awaited at that Start is listed until the Start after.
//! * A part is closed once: by the finish of its own session, or, when
//!   that finish cannot be started or has not reported by the end of a
//!   shutdown, without a reading. A result for a session of an earlier
//!   show whose part is gone changes nothing.
//! * A part only moves on: from open to being checked or closed, from
//!   being checked to closed. One that was being checked closes as
//!   interrupted, whoever asked for its finish.
//! * After [`Parts::give_up`], which a shutdown ends with, every part
//!   is closed.
//! * [`RecordingPart::how`] says "complete" only of a file the encoder
//!   read as complete, and never of one whose recording stopped in
//!   mid-show.
//! * Nothing here reads a file or a clock: the ends are the encoder's.
//!
//! # Limits
//!
//! The list names a file the encoder could not vouch for as it names any
//! other, and three such files may be gone by the time the operator
//! looks: one whose check the drive did not answer in time and which
//! then proved empty, and an empty one whose finish failed or could not
//! be started (the encoder removes an empty file whenever it lets go of
//! it). Their lines say that the file could not be checked.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ac_output::RecordingEnd;

/// Where an interrupted file stops.
const THERE: &str = "where the output stopped unexpectedly";

/// What may be missing from a file that stops there.
const LAST_MOMENTS: &str = "its last moments may be missing";

/// What to do about a file the operator's Stop ended and nobody read.
const PLAY: &str = "play its end to see whether it is all there";

/// How one file of a show's recording ended; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartEnd {
    /// The file's session runs, or is being stopped and ffmpeg is
    /// writing the file's end.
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
    /// True once the finish of the file's session has reported, or will
    /// not any more: what the end says is final.
    pub fn is_closed(&self) -> bool {
        matches!(self, Self::Stopped(_) | Self::Interrupted(_))
    }
}

/// One file of a show's recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingPart {
    /// The file.
    pub path: PathBuf,
    /// How it ended, once it has.
    pub end: PartEnd,
    /// Why the recording stopped while its session went on with the
    /// stream, if it did: the file holds the show up to then.
    pub lost: Option<String>,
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

    /// How the file ended, or what is known of it so far, in a few words
    /// that follow its name; see the module docs.
    pub fn how(&self) -> String {
        if let Some(why) = &self.lost {
            return format!("stopped during the show ({why})");
        }
        let (end, interrupted) = match &self.end {
            PartEnd::Open => return "being written".to_owned(),
            PartEnd::Checking => return "being checked".to_owned(),
            PartEnd::Stopped(end) => (end, false),
            PartEnd::Interrupted(end) => (end, true),
        };
        match (end, interrupted) {
            (Some(RecordingEnd::Complete), false) => "complete".to_owned(),
            (Some(RecordingEnd::Complete), true) => format!("complete up to {THERE}"),
            (Some(RecordingEnd::Cut), false) => "not finished: its end may be missing".to_owned(),
            (Some(RecordingEnd::Cut), true) => format!("stops {THERE}: {LAST_MOMENTS}"),
            // Given up as ffmpeg finished it, of which nobody was told
            // while the session ran.
            (Some(RecordingEnd::GivenUp(why)), false) => {
                format!("could not be finished ({why}): its end may be missing")
            }
            // Given up and then gone, within one look of the engine.
            (Some(RecordingEnd::GivenUp(why)), true) => {
                format!("stopped during the show ({why})")
            }
            (Some(RecordingEnd::Unknown(why)), false) => {
                format!("could not be checked ({why}): {PLAY}")
            }
            (Some(RecordingEnd::Unknown(why)), true) => {
                format!("stops {THERE} and could not be checked ({why}): {LAST_MOMENTS}")
            }
            (None, false) => format!("could not be checked: {PLAY}"),
            (None, true) => format!("stops {THERE} and could not be checked: {LAST_MOMENTS}"),
            // Neither is ever listed ([`Parts::close`]); the words are
            // here so that every end has some.
            (Some(RecordingEnd::Empty), _) => "nothing was recorded".to_owned(),
            (Some(RecordingEnd::NeverBegun(why)), _) => format!("nothing was recorded ({why})"),
        }
    }

    /// The part in one line: the file's name and how it ended.
    pub fn in_words(&self) -> String {
        format!("{}: {}", self.name(), self.how())
    }

    /// True when the operator should look at the file: its recording
    /// stopped in mid-show, or it is closed and was not read as
    /// complete.
    pub fn is_doubtful(&self) -> bool {
        let whole = Some(RecordingEnd::Complete);
        self.lost.is_some()
            || matches!(&self.end, PartEnd::Stopped(end) | PartEnd::Interrupted(end) if *end != whole)
    }

    /// True for a file that stops where the output stopped by itself,
    /// also while its end is still being read. A file whose recording
    /// had stopped before that stops there instead.
    pub fn is_interrupted(&self) -> bool {
        self.lost.is_none() && matches!(self.end, PartEnd::Checking | PartEnd::Interrupted(_))
    }
}

/// True when a list of `parts` has something to tell that the view of
/// the newest session does not: the show is in more than one file, or a
/// file stops where the output stopped by itself.
pub fn worth_listing(parts: &[RecordingPart]) -> bool {
    parts.len() > 1 || parts.iter().any(RecordingPart::is_interrupted)
}

/// `parts` as they read once nothing will report any more and nobody
/// stopped the output: every part that is not closed is closed as
/// interrupted, without a reading. It is what the last snapshot of an
/// engine carries whose thread died with the list in it.
pub fn abandoned(parts: &[RecordingPart]) -> Arc<[RecordingPart]> {
    let close = |part: &RecordingPart| {
        let mut part = part.clone();
        if !part.end.is_closed() {
            part.end = PartEnd::Interrupted(None);
        }
        part
    };
    parts.iter().map(close).collect()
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
    /// The operator's Start begins a show, and its list. A part whose
    /// end is still awaited stays on it (see the module docs).
    pub(super) fn begin_show(&mut self) {
        self.entries.retain(|(_, part)| !part.end.is_closed());
        self.relist();
    }

    /// The encoder of `session` is up and records to `path`.
    pub(super) fn begin(&mut self, session: u64, path: &Path) {
        let part = RecordingPart {
            path: path.to_path_buf(),
            end: PartEnd::Open,
            lost: None,
        };
        self.entries.push((session, part));
        self.relist();
    }

    /// The recording of `session` stopped, for the reason `why`, while
    /// its encoder goes on with the stream. Changes nothing for a
    /// session without an open part, and nothing a second time.
    pub(super) fn lost(&mut self, session: u64, why: &str) {
        let open = self
            .entries
            .iter_mut()
            .find(|(of, part)| *of == session && part.end == PartEnd::Open && part.lost.is_none());
        if let Some((_, part)) = open {
            part.lost = Some(why.to_owned());
            self.relist();
        }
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
    /// session. A part that was being checked had stopped by itself,
    /// whatever `by` says. A file that holds nothing is no part of the
    /// show. Changes nothing for a session without a part that is not
    /// closed yet.
    pub(super) fn close(&mut self, session: u64, end: Option<RecordingEnd>, by: EndedBy) {
        let Some(at) = self
            .entries
            .iter()
            .position(|(of, part)| *of == session && !part.end.is_closed())
        else {
            return;
        };
        let nothing = matches!(end, Some(RecordingEnd::Empty | RecordingEnd::NeverBegun(_)));
        if nothing {
            self.entries.remove(at);
        } else if let Some((_, part)) = self.entries.get_mut(at) {
            part.end = match (by, &part.end) {
                (EndedBy::Stop, PartEnd::Open) => PartEnd::Stopped(end),
                _ => PartEnd::Interrupted(end),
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

    /// True when the list holds a file beside that of `session`: the
    /// show is in more than the one file `session` wrote.
    pub(super) fn has_others(&self, session: u64) -> bool {
        self.entries.iter().any(|(of, _)| *of != session)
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
