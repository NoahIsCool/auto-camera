//! What the helper threads report, applied on the engine thread.
//!
//! # Theory
//!
//! Starting an encoder and finishing one take seconds and run on helper
//! threads ([the controller's docs](super)); each hands its result back
//! over a channel, with the number of the session it worked for. The
//! poll takes what has arrived ([`OutputController::take_events`]):
//!
//! * An encoder that started is adopted by the session that asked for
//!   it, and its recording becomes a part of the show's list of files
//!   ([`super::parts`]). A restart that had to go on without the
//!   recording that was asked for becomes a part too, one without a
//!   file from its beginning, unless the operator's Stop came while it
//!   started: that session is ended at once and is no part. A start
//!   that failed fails the session, unless the operator had stopped it
//!   meanwhile.
//! * A finish closes the part of its own session, with how the file
//!   ends as the encoder read it and with who ended the session. Only
//!   the finish of the session that is being stopped also ends that
//!   session (`ending`): one that failed keeps its reason, and one the
//!   operator ended while its restart waited stays finished.
//! * A finish that found the file holding nothing reports a file the
//!   encoder has removed. The part of a session that was given no frame
//!   is forgotten with it; that of a session that had frames stays, as
//!   a part of the show without a recording. Either way the view names
//!   that file no longer.
//!
//! # Invariants
//!
//! * A result changes the state of the session it belongs to and of no
//!   other: an encoder for an older session is dropped, and an older
//!   session's finish leaves the current one as it is.
//! * A part is closed as stopped only by the finish of a session that
//!   is being stopped when it reports.
//! * Nothing here blocks: results are taken as they are, never awaited.

use ac_output::{EncoderStats, RecordingEnd};

use super::ending::{self, Ending};
use super::parts::EndedBy;
use super::{Event, OutputController};
use crate::snapshot::OutputState;

impl OutputController {
    /// Applies the results the helpers have sent so far: an encoder that
    /// started (or why it did not), and the end of one that was finished.
    pub(super) fn take_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Started {
                    session, result, ..
                } if session != self.session => {
                    // Cannot happen (a start is refused until the previous
                    // one resolved), but an encoder nobody owns is never
                    // adopted: dropping it kills and reaps its ffmpeg.
                    drop(result);
                }
                Event::Started {
                    result: Ok(encoder),
                    recording_lost,
                    ..
                } => {
                    // The file really recorded to: the name asked for, or
                    // a numbered sibling when that one existed.
                    self.record_path = encoder.config().record_path.clone();
                    let asked = self.wanted.as_ref().and_then(|w| w.record_path.as_deref());
                    match (&self.record_path, asked, &recording_lost) {
                        (Some(path), ..) => self.parts.begin(self.session, path),
                        // A restart that goes on without the recording:
                        // this part of the show is in no file.
                        (None, Some(asked), Some(why)) => {
                            self.parts.begin_without(self.session, asked, why);
                        }
                        _ => {}
                    }
                    self.recording_failed = recording_lost;
                    self.encoder = Some(encoder);
                    // The next audio pushed is the session's first, and
                    // the tick before took its own this late.
                    if let Some(pacer) = &mut self.pacer {
                        pacer.starts_short_by(self.taken_late);
                    }
                    self.running_since = self.ticks;
                    if self.stop_after_start {
                        self.state = OutputState::Stopping;
                        self.finish_in_background();
                    } else {
                        self.state = OutputState::Running;
                    }
                }
                // The operator stopped the session while it was starting:
                // there is no encoder to finish, and a start nobody wants
                // any more has failed nobody. Their Stop stands.
                Event::Started { result: Err(_), .. } if self.start_cancelled => {
                    self.state = OutputState::Finished;
                }
                Event::Started { result: Err(e), .. } => self.session_failed(&e.to_string()),
                Event::Finished {
                    session,
                    result,
                    before,
                } => {
                    let url = self.rtmp_url.as_deref();
                    let told = self.recording_failed.as_deref();
                    // What is said of the file that was finished is said
                    // of the last of several when the show has others.
                    let rest = self.parts.rest_of(session);
                    let (stats, ending) = ending::ending(result, *before, url, told, rest);
                    // Only a session that is stopping waits for its
                    // finish: one that failed keeps its reason, and one
                    // the operator ended while its restart waited stays
                    // finished.
                    let stopping = session == self.session && self.state == OutputState::Stopping;
                    let by = if stopping {
                        EndedBy::Stop
                    } else {
                        EndedBy::Itself
                    };
                    let nothing = matches!(
                        stats.recording_end,
                        Some(RecordingEnd::Empty | RecordingEnd::NeverBegun(_))
                    );
                    if nothing && stats.frames_written == 0 {
                        self.parts.forget(session);
                    } else {
                        self.parts.close(session, stats.recording_end.clone(), by);
                    }
                    if nothing && session == self.session {
                        // The encoder removed the file.
                        self.record_path = None;
                    }
                    if stopping {
                        self.stopped(&stats, ending);
                    }
                    self.last_stats = Some(stats);
                }
            }
        }
    }

    /// Ends the session that was stopping, as its finish came out
    /// (`ending`); `stats` are the finish's own. A recording ffmpeg gave
    /// up as it finished is kept for the view like one lost earlier.
    fn stopped(&mut self, stats: &EncoderStats, ending: Ending) {
        if self.recording_failed.is_none()
            && let Some(RecordingEnd::GivenUp(why) | RecordingEnd::NeverBegun(why)) =
                &stats.recording_end
        {
            self.recording_failed = Some(why.clone());
        }
        match ending {
            Ending::Clean => self.state = OutputState::Finished,
            Ending::Noted(note) => {
                self.finish_note = Some(note);
                self.state = OutputState::Finished;
            }
            Ending::Failed(why) => self.state = OutputState::Failed(why),
        }
    }
}
