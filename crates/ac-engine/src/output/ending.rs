//! How a session the operator stopped came to its end, and what they are
//! told of it.
//!
//! # Theory
//!
//! A finish is over when ffmpeg is gone. But how ffmpeg went is not what
//! the operator needs to know after their Stop: that is whether the
//! recording, the one copy of the show, is whole. The two differ, in
//! either direction.
//!
//! * ffmpeg closes the recording first and its stream after it, and it
//!   can hang on the stream: an ingest that stopped answering, or a
//!   machine too busy for ffmpeg to keep its own time limits. The encoder
//!   then kills it and reports a timeout, although the recording was
//!   finished long before. A session that read `Failed` for that raised
//!   an alarm over a file with nothing wrong, and said nothing of the
//!   file.
//! * An ffmpeg that is sent a signal of its own while it runs (somebody
//!   ends every ffmpeg on the machine, the system shuts down) finishes
//!   the recording by itself and exits with a failure's status. That
//!   session read `Failed` too, over a whole recording.
//! * The last of a recording is written during the finish: the fragment
//!   ffmpeg was at, and the index. When those writes fail (the disk
//!   filled during the last seconds), ffmpeg 6.1 and 7.1 exit well and
//!   log nothing, and beside a stream ffmpeg 9.1 says so in a line nobody
//!   read any more. The session read `Finished`, and the recording lacked
//!   its end.
//!
//! So the encoder reads the end of the recording's file once ffmpeg is
//! gone, whichever way it went, and its final statistics say how the
//! recording ended ([`EncoderStats::recording_end`],
//! [`ac_output::recording_end`]). The end of a stopped session is read
//! from that and from how ffmpeg went ([`ending`]):
//!
//! ```text
//! ffmpeg            the recording                      the session
//! exited well       whole                              Finished
//! exited well       none, and no loss told             Finished
//! exited well       given up, a loss told              Finished, with a note
//! exited well       none, a loss told                  Finished, with a note: nothing
//! exited well       given up, no loss told             Failed: could not be finished (why)
//! exited well       cut off                            Failed: was not finished
//! exited well       empty, though frames were written  Failed: nothing was recorded
//! exited well       empty, and no frame written        Finished
//! exited well       never begun, a loss told           Finished, with a note: nothing
//! exited well       never begun, no loss told          as an empty one, with the reason
//! exited well       unreadable                         Failed: could not be checked (why)
//! exited badly      whole                              Finished, with a note
//! exited badly      anything else, or none             Failed: the error, and that in words
//! had to be killed  whole                              Finished, with a note
//! had to be killed  anything else, or none             Failed: the error, and that in words
//! ```
//!
//! "A loss told" is a recording that stopped while the session ran, of
//! which the operator was told then: ffmpeg gave it up and went on with
//! the stream, or the output had to be started again without it. That
//! was an alarm then, and the alarm ended with the session. To fail the
//! session for it at the stop would raise a second alarm for the one
//! loss; to say nothing would leave "finished" standing over half a
//! show. So the session is finished, and the note repeats what the alarm
//! said. Where the session recorded nothing at all (the recording was
//! given up before its first byte, or the restart had to do without
//! it), the note says that instead: the alarm spoke of a recording that
//! stopped, which lets one expect a file with the show up to then. A
//! recording ffmpeg gave up as it finished nobody has been told of: that
//! session fails.
//!
//! A recording that cannot be read once ffmpeg is gone (its drive does
//! not answer, the file is no longer where it was) fails the session as
//! well, however ffmpeg went. The drive may have dropped out during the
//! last writes, which ffmpeg does not report, and then nothing vouches
//! for the end of the file. The words send the operator to play it.
//!
//! A stream alone whose ffmpeg exited badly or had to be killed stays a
//! failure: nothing of that session is kept, so nothing can vouch for
//! how it ended.
//!
//! The statistics kept are the final ones wherever the finish has them:
//! a clean exit, a bad one and a kill, after each of which the encoder
//! has read them to the end. A finish that failed otherwise leaves only
//! those read before it began.
//!
//! What is read here is the file the session was writing when it was
//! stopped. A show whose output stopped by itself and was started again
//! is recorded in several files, and not every stop comes here: one that
//! finds no encoder to finish (a start that then fails, a restart that
//! waits) makes the session `Finished` without a finish. What became of
//! the earlier files, and of a file whose encoder nobody stopped, is
//! told by the list of the show's files, of which every finish closes
//! one ([`super::parts`]). A note that calls the recording complete
//! therefore says "the last file of the recording" when the show has
//! other parts as well: it stands above that list, in which an earlier
//! file may be the one to look at. And a note that nothing was recorded
//! says "since the output was last started again" when that list has a
//! file from before, and only then: without one, nothing of the show
//! was recorded at all.
//!
//! The words are this module's and the encoder's own, but for what
//! ffmpeg wrote as it ended. Only that part is passed through the
//! filter for the secrets of the stream's address, once more after the
//! encoder's: the filter hides a key wherever it occurs, and a key that
//! is an everyday word ("stream") must not be struck from the sentences
//! around it.
//!
//! # Invariants
//!
//! * [`ending`] answers [`Ending::Clean`] only when the recording the
//!   encoder was writing was read as complete from its file, or the
//!   encode had none and no loss of one was told, or it was given no
//!   frame.
//! * A note that says the recording is complete is said only of one the
//!   encoder read as complete from its file, and of the last file alone
//!   when the show is in several.
//! * This module is pure: results in, words out. It reads no file and no
//!   clock.

use ac_output::config::redact;
use ac_output::{EncoderStats, OutputError, RecordingEnd, TimedOut};

use super::parts::Rest;

/// How the finish of a session that was told to stop came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ending {
    /// ffmpeg ended by itself, and nothing became of the recording that
    /// the operator has not been told.
    Clean,
    /// The session is finished, and this is what the operator is told
    /// with it: ffmpeg exited badly or had to be killed, yet the
    /// recording is whole; or the recording had stopped while the
    /// session ran.
    Noted(String),
    /// The session did not end well: why.
    Failed(String),
}

/// Why a session failed whose ffmpeg exited well from a recording that
/// does not end as a finished one.
const NOT_FINISHED: &str = "the recording was not finished: its end may be missing";

/// Why a session failed whose ffmpeg exited well from frames it was
/// given and a recording that holds nothing.
const NOTHING_RECORDED: &str = "nothing was recorded";

/// What a note adds for a session that also streamed (`streams`) and
/// whose ffmpeg did not end as it should have.
fn of_the_stream(streams: bool) -> &'static str {
    if streams {
        " The last moments of the stream may not have gone out."
    } else {
        ""
    }
}

/// What a note says first of a recording that is whole: the one file of
/// the show, or, when the show has `others`, parts beside it, the last
/// of its files, which is the only one the note can speak for.
fn whole(others: bool) -> &'static str {
    if others {
        "The last file of the recording is complete."
    } else {
        "The recording is complete."
    }
}

/// What the operator is told when ffmpeg had to be killed at the finish
/// of a session whose recording is whole all the same: the recording
/// first, since that is what they fear for ([`whole`]), then what became
/// of ffmpeg in the words of the failure it would otherwise have been.
/// `streams`: the session had a stream as well, whose close is then
/// what ffmpeg hung on.
fn killed_note(killed: &TimedOut, streams: bool, others: bool) -> String {
    format!(
        "{} {}.{}",
        whole(others),
        killed.in_words(),
        of_the_stream(streams)
    )
}

/// What the operator is told when ffmpeg exited badly (`status`, and
/// what it ended on, `said`) from a session whose recording is whole all
/// the same ([`whole`]); `streams`: the session had a stream as well.
fn bad_exit_note(status: &str, said: Option<&str>, streams: bool, others: bool) -> String {
    let said = said.map_or_else(String::new, |said| {
        format!(": {}", said.trim_end_matches('.'))
    });
    format!(
        "{} As it finished, ffmpeg exited with {status}{said}.{}",
        whole(others),
        of_the_stream(streams)
    )
}

/// What the operator is told again at the end of a session whose
/// recording stopped while it ran, for the reason they were told then,
/// `told`: its file holds the show up to then.
fn stopped_early_note(told: &str) -> String {
    format!(
        "The recording stopped during the show: {}.",
        told.trim_end_matches('.')
    )
}

/// What the operator is told at the end of a session that recorded
/// nothing, of which they were told while it ran that the recording had
/// stopped, for the reason `told`: no file is left of it, which the
/// alarm did not say. `file_before`: the show has a file from before,
/// so this is said of the time since the output was last started
/// again; without one it is said of the whole show.
fn nothing_recorded_note(told: &str, file_before: bool) -> String {
    let since = if file_before {
        " since the output was last started again"
    } else {
        ""
    };
    format!(
        "Nothing was recorded{since}: {}.",
        told.trim_end_matches('.')
    )
}

/// Why a session failed whose ffmpeg gave the recording up as it
/// finished, for the reason `why`, and exited well.
fn lost_at_the_end(why: &str) -> String {
    format!("the recording could not be finished ({why}); its end may be missing")
}

/// How a session ended whose ffmpeg exited well, from its final
/// statistics (see the module's table); `told`: why its recording had
/// stopped, if the operator was told so while the session ran; `rest`:
/// what the show has beside this session's part.
fn after_a_clean_exit(stats: &EncoderStats, told: Option<&str>, rest: Rest) -> Ending {
    match (&stats.recording_end, told) {
        (Some(RecordingEnd::Complete), _) | (None, None) => Ending::Clean,
        (Some(RecordingEnd::GivenUp(_)), Some(told)) => Ending::Noted(stopped_early_note(told)),
        (None | Some(RecordingEnd::NeverBegun(_)), Some(told)) => {
            Ending::Noted(nothing_recorded_note(told, rest == Rest::Recorded))
        }
        (Some(RecordingEnd::GivenUp(why)), None) => Ending::Failed(lost_at_the_end(why)),
        (Some(RecordingEnd::Cut), _) => Ending::Failed(NOT_FINISHED.to_owned()),
        // A session stopped before its first frame has nothing to record.
        (Some(RecordingEnd::Empty | RecordingEnd::NeverBegun(_)), _)
            if stats.frames_written == 0 =>
        {
            Ending::Clean
        }
        (Some(RecordingEnd::Empty), _) => Ending::Failed(NOTHING_RECORDED.to_owned()),
        // The recording was given up before its first byte, and nobody
        // has been told: nothing was recorded, and why.
        (Some(never @ RecordingEnd::NeverBegun(_)), None) => Ending::Failed(never.in_words()),
        (Some(unread @ RecordingEnd::Unknown(_)), _) => Ending::Failed(unread.in_words()),
    }
}

/// True when the recording of these final statistics was read as
/// complete from its file.
fn is_whole(stats: &EncoderStats) -> bool {
    stats.recording_end == Some(RecordingEnd::Complete)
}

/// `error` with the secrets of the stream's address (`url`) hidden once
/// more in what ffmpeg wrote as it ended, the one part of an ending's
/// words that neither this module nor the encoder wrote.
fn without_secrets(error: OutputError, url: Option<&str>) -> OutputError {
    match error {
        OutputError::Failed {
            status,
            last_error,
            stats,
        } => OutputError::Failed {
            status,
            last_error: last_error.map(|said| redact(&said, url)),
            stats,
        },
        other => other,
    }
}

/// Reads the result of the finish of a session that was told to stop:
/// the statistics to keep, and how the session ended (see the module
/// docs). `before` are the statistics read before the finish began,
/// kept when the finish brings none; `url`: where the session streams
/// to, if it has a stream; `told`: why its recording had stopped, if the
/// operator was told so while the session ran; `rest`: what the show's
/// list holds beside the part of this session.
pub(super) fn ending(
    result: Result<EncoderStats, OutputError>,
    before: EncoderStats,
    url: Option<&str>,
    told: Option<&str>,
    rest: Rest,
) -> (EncoderStats, Ending) {
    let streams = url.is_some();
    let error = match result {
        Ok(stats) => {
            let ending = after_a_clean_exit(&stats, told, rest);
            return (stats, ending);
        }
        Err(error) => without_secrets(error, url),
    };
    // A whole recording is "the last file" beside any other part,
    // with or without a file.
    let others = rest != Rest::Nothing;
    // Its words end with what became of the recording.
    let why = error.to_string();
    match error {
        OutputError::Failed {
            status,
            last_error,
            stats,
        } => {
            let ending = if is_whole(&stats) {
                Ending::Noted(bad_exit_note(
                    &status,
                    last_error.as_deref(),
                    streams,
                    others,
                ))
            } else {
                Ending::Failed(why)
            };
            (*stats, ending)
        }
        OutputError::Timeout(killed) => {
            let ending = if is_whole(&killed.stats) {
                Ending::Noted(killed_note(&killed, streams, others))
            } else {
                Ending::Failed(why)
            };
            (killed.stats, ending)
        }
        _ => (before, Ending::Failed(why)),
    }
}

#[cfg(test)]
mod tests;
