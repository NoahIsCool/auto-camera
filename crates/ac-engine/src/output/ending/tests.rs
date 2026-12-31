//! Every row of the module's table, read from results made by hand, and
//! the same rows through the controller, as a finish helper reports them.
//! Four rows are also run with an ffmpeg that exists (the stand-in of the
//! controller's tests), so that the end is the one the encoder read from
//! the file that run left.

use std::time::Duration;

use ac_output::TimedOut;

use super::*;
use crate::config::OutputSettings;
use crate::output::tests::stats;
use crate::output::{Event, OutputController};
use crate::snapshot::OutputState;

/// How long the finishes of these tests waited before they killed ffmpeg.
const WAITED: Duration = Duration::from_secs(8);

/// The statistics read before a finish began: seven frames.
fn before() -> EncoderStats {
    stats(7)
}

/// The final statistics of a finish: forty-two frames, and a recording
/// that ended as `recording`, if there was one.
fn last(recording: Option<RecordingEnd>) -> EncoderStats {
    EncoderStats {
        recording_end: recording,
        ..stats(42)
    }
}

/// The final statistics of a finish whose ffmpeg gave the recording up
/// because the disk was full.
fn disk_full() -> EncoderStats {
    last(Some(RecordingEnd::GivenUp("the disk is full".into())))
}

/// The error of a finish that killed ffmpeg and found the recording to
/// end as `recording`.
fn killed(recording: Option<RecordingEnd>) -> OutputError {
    OutputError::Timeout(Box::new(TimedOut {
        after: WAITED,
        stats: last(recording),
    }))
}

/// The error of a finish whose ffmpeg exited with status 255, having
/// written `said` as it ended, and found the recording to end as
/// `recording`.
fn exited_badly(said: Option<&str>, recording: Option<RecordingEnd>) -> OutputError {
    OutputError::Failed {
        status: "exit status: 255".into(),
        last_error: said.map(str::to_owned),
        stats: Box::new(last(recording)),
    }
}

/// Why the recording stopped, as the operator of these tests was told
/// while the session ran: the words of the alarm, which need not be the
/// encoder's last.
const TOLD: &str = "the drive is no longer connected";

/// What the operator is told again at the end of a session whose
/// recording stopped as [`TOLD`] says.
const TOLD_AGAIN: &str = "The recording stopped during the show: the drive is no longer connected.";

/// What the operator is told at the end of a session that recorded
/// nothing and whose loss was told as [`TOLD`] says, of a show that has
/// no other part.
const NOTHING_TOLD: &str = "Nothing was recorded: the drive is no longer connected.";

/// [`NOTHING_TOLD`], of a show that has a file from before.
const NOTHING_SINCE: &str = "Nothing was recorded since the output was last started again: the drive is no longer connected.";

/// Where the sessions of the table's tests stream to, when they do.
const URL: &str = "rtmp://example.invalid/live/a-stream-key";

/// The frames of the statistics kept and the ending, for `result` in a
/// session that streams or not ([`URL`]) and whose operator was told or
/// not that the recording had stopped ([`TOLD`]), of a show that is in
/// this session's file alone.
fn read(result: Result<EncoderStats, OutputError>, streams: bool, told: bool) -> (u64, Ending) {
    let url = streams.then_some(URL);
    let rest = Rest::Nothing;
    let (kept, ending) = ending(result, before(), url, told.then_some(TOLD), rest);
    (kept.frames_written, ending)
}

/// The ending for `result` in a session that only records and was told
/// of no loss, of a show that is in other files as well when `others`.
fn among(result: Result<EncoderStats, OutputError>, others: bool) -> Ending {
    let rest = if others {
        Rest::Recorded
    } else {
        Rest::Nothing
    };
    ending(result, before(), None, None, rest).1
}

/// The ending for `result` in a session that streams and whose operator
/// was told that the recording had stopped ([`TOLD`]), of a show that
/// has `rest` beside it.
fn beside(result: Result<EncoderStats, OutputError>, rest: Rest) -> Ending {
    ending(result, before(), Some(URL), Some(TOLD), rest).1
}

/// What a killed ffmpeg is called when nothing else is known.
const KILLED: &str = "ffmpeg did not finish within 8 s and was killed";

/// What a note adds for a session that streamed.
const OF_THE_STREAM: &str = " The last moments of the stream may not have gone out.";

/// What every recording that is not whole is called at the end of an
/// error: the encoder's own words for it.
fn not_whole() -> [(RecordingEnd, &'static str); 5] {
    [
        (RecordingEnd::Cut, "the end of the recording may be missing"),
        (RecordingEnd::Empty, "nothing was recorded"),
        (
            RecordingEnd::NeverBegun("the disk is full".into()),
            "nothing was recorded (the disk is full)",
        ),
        (
            RecordingEnd::GivenUp("the disk is full".into()),
            "the recording had already stopped (the disk is full)",
        ),
        (
            RecordingEnd::Unknown("the file or its drive is no longer there".into()),
            "the recording could not be checked (the file or its drive is no longer there): \
             play its end to see whether it is all there",
        ),
    ]
}

#[test]
fn an_ffmpeg_that_exits_well_from_a_whole_recording_finishes_the_session() {
    for streams in [false, true] {
        for told in [false, true] {
            let done = Ok(last(Some(RecordingEnd::Complete)));
            assert_eq!(read(done, streams, told), (42, Ending::Clean));
        }
    }
}

#[test]
fn a_session_without_a_recording_finishes_unless_it_lost_one() {
    // A stream alone: there never was a recording.
    assert_eq!(read(Ok(last(None)), true, false), (42, Ending::Clean));
    // An output that was started again without the recording it could
    // no longer make: the operator was told then that the recording had
    // stopped, and is told now that this session recorded nothing.
    assert_eq!(
        read(Ok(last(None)), true, true),
        (42, Ending::Noted(NOTHING_TOLD.into()))
    );
    // Beside a file from before the restart it is said of the time
    // since; beside parts that left no file either, of the whole show.
    let since = beside(Ok(last(None)), Rest::Recorded);
    assert_eq!(since, Ending::Noted(NOTHING_SINCE.into()));
    let at_all = beside(Ok(last(None)), Rest::Unrecorded);
    assert_eq!(at_all, Ending::Noted(NOTHING_TOLD.into()));
}

#[test]
fn a_recording_lost_while_the_session_ran_is_said_again_and_fails_nothing() {
    // The alarm said so when it happened, and ended with the session:
    // the note repeats it, in the words the operator was told, and says
    // nothing of a file, which may not exist.
    assert_eq!(
        read(Ok(disk_full()), true, true),
        (42, Ending::Noted(TOLD_AGAIN.into()))
    );
    // A reason that is a sentence already does not get a second stop.
    let told = Some("The disk is full.");
    let (_, said) = ending(Ok(disk_full()), before(), Some(URL), told, Rest::Nothing);
    let note = "The recording stopped during the show: The disk is full.";
    assert_eq!(said, Ending::Noted(note.into()));
}

#[test]
fn a_recording_given_up_as_ffmpeg_finished_fails_the_session() {
    let (frames, ending) = read(Ok(disk_full()), true, false);
    assert_eq!(frames, 42);
    assert_eq!(
        ending,
        Ending::Failed(
            "the recording could not be finished (the disk is full); its end may be missing".into()
        )
    );
}

#[test]
fn an_ffmpeg_that_exits_well_from_a_cut_recording_fails_the_session() {
    // ffmpeg said nothing: only the file says so, alone or beside a
    // stream. Nobody can have been told before.
    for streams in [false, true] {
        let (frames, ending) = read(Ok(last(Some(RecordingEnd::Cut))), streams, false);
        assert_eq!(frames, 42);
        assert_eq!(
            ending,
            Ending::Failed("the recording was not finished: its end may be missing".into())
        );
    }
}

#[test]
fn an_empty_recording_fails_the_session_only_if_frames_were_written() {
    let empty = || last(Some(RecordingEnd::Empty));
    assert_eq!(
        read(Ok(empty()), false, false),
        (42, Ending::Failed("nothing was recorded".into()))
    );
    // A session stopped before its first frame had nothing to record.
    let none_written = EncoderStats {
        frames_written: 0,
        ..empty()
    };
    assert_eq!(read(Ok(none_written), false, false), (0, Ending::Clean));
}

#[test]
fn a_recording_given_up_before_its_first_byte_left_no_file_to_speak_of() {
    let never = || last(Some(RecordingEnd::NeverBegun("the disk is full".into())));
    // The operator was told when it happened that the recording had
    // stopped. That lets them expect a file with the show up to then,
    // and there is none: the note says what the finish found.
    assert_eq!(
        read(Ok(never()), true, true),
        (42, Ending::Noted(NOTHING_TOLD.into()))
    );
    // Beside a file from before it is said of this session's time, and
    // beside parts without a file of the whole show: there is no
    // recording from before to set it against.
    let since = beside(Ok(never()), Rest::Recorded);
    assert_eq!(since, Ending::Noted(NOTHING_SINCE.into()));
    let at_all = beside(Ok(never()), Rest::Unrecorded);
    assert_eq!(at_all, Ending::Noted(NOTHING_TOLD.into()));
    // A reason that is a sentence already does not get a second stop.
    let told = Some("The disk is full.");
    let (_, said) = ending(Ok(never()), before(), Some(URL), told, Rest::Nothing);
    let note = "Nothing was recorded: The disk is full.";
    assert_eq!(said, Ending::Noted(note.into()));
    // A recording that was given up later left the show up to then:
    // of that one the alarm's words stand, whatever else is listed.
    for rest in [Rest::Recorded, Rest::Unrecorded] {
        let said = beside(Ok(disk_full()), rest);
        assert_eq!(said, Ending::Noted(TOLD_AGAIN.into()));
    }
    // Nobody was told: the show was given to ffmpeg and none of it is
    // on the drive, and the reason is the only thing left to give.
    assert_eq!(
        read(Ok(never()), true, false),
        (
            42,
            Ending::Failed("nothing was recorded (the disk is full)".into())
        )
    );
    // A session stopped before its first frame had nothing to record.
    let none_written = EncoderStats {
        frames_written: 0,
        ..never()
    };
    assert_eq!(read(Ok(none_written), true, false), (0, Ending::Clean));
}

#[test]
fn a_note_speaks_of_the_last_file_when_the_show_is_in_several() {
    // The note stands above the list of the show's files, in which an
    // earlier one may be cut short: "the recording is complete" would
    // be read of them all.
    let killed_whole = || Err(killed(Some(RecordingEnd::Complete)));
    assert_eq!(
        among(killed_whole(), true),
        Ending::Noted(format!(
            "The last file of the recording is complete. {KILLED}."
        ))
    );
    assert_eq!(
        among(killed_whole(), false),
        Ending::Noted(format!("The recording is complete. {KILLED}."))
    );
    // Beside parts that left no file it is the last file too: "the
    // recording is complete" would be read of the whole show.
    assert_eq!(
        ending(killed_whole(), before(), None, None, Rest::Unrecorded).1,
        Ending::Noted(format!(
            "The last file of the recording is complete. {KILLED}."
        ))
    );
    let exited_whole = || Err(exited_badly(None, Some(RecordingEnd::Complete)));
    assert_eq!(
        among(exited_whole(), true),
        Ending::Noted(
            "The last file of the recording is complete. As it finished, ffmpeg exited with \
             exit status: 255."
                .into()
        )
    );
    // Whatever says nothing of a whole recording reads the same in a
    // show of one file and of several.
    assert_eq!(
        among(Ok(last(Some(RecordingEnd::Complete))), true),
        Ending::Clean
    );
    for (end, _) in not_whole() {
        let one = among(Ok(last(Some(end.clone()))), false);
        assert_eq!(among(Ok(last(Some(end.clone()))), true), one, "{end:?}");
        let one = among(Err(killed(Some(end.clone()))), false);
        assert_eq!(among(Err(killed(Some(end.clone()))), true), one, "{end:?}");
        let one = among(Err(exited_badly(None, Some(end.clone()))), false);
        let several = among(Err(exited_badly(None, Some(end.clone()))), true);
        assert_eq!(several, one, "{end:?}");
    }
}

#[test]
fn a_recording_that_cannot_be_checked_after_a_clean_exit_fails_the_session() {
    // The drive may have dropped out during the last writes, of which
    // ffmpeg says nothing: the words send the operator to the file.
    let unread = RecordingEnd::Unknown("its drive did not answer within 1 s".into());
    for streams in [false, true] {
        assert_eq!(
            read(Ok(last(Some(unread.clone()))), streams, false),
            (
                42,
                Ending::Failed(
                    "the recording could not be checked (its drive did not answer within 1 s): \
                     play its end to see whether it is all there"
                        .into()
                )
            )
        );
    }
}

#[test]
fn a_killed_ffmpeg_that_left_a_whole_recording_finishes_the_session_with_a_note() {
    let whole = || Err(killed(Some(RecordingEnd::Complete)));
    let note = "The recording is complete. ffmpeg did not finish within 8 s and was killed.";
    // The statistics are those the encoder read after the kill.
    assert_eq!(
        read(whole(), false, false),
        (42, Ending::Noted(note.into()))
    );
    // Beside a stream, the stream is what ffmpeg hung on.
    let with_stream = format!("{note}{OF_THE_STREAM}");
    assert_eq!(read(whole(), true, false), (42, Ending::Noted(with_stream)));
    // The kill is called what the failure calls it.
    assert_eq!(killed(None).to_string(), KILLED);
    assert_eq!(note, format!("The recording is complete. {KILLED}."));
}

#[test]
fn a_killed_ffmpeg_fails_the_session_when_the_recording_is_not_whole() {
    for (end, words) in not_whole() {
        for (streams, told) in [(false, false), (true, false), (true, true)] {
            let (frames, ending) = read(Err(killed(Some(end.clone()))), streams, told);
            assert_eq!(frames, 42, "{end:?}");
            assert_eq!(
                ending,
                Ending::Failed(format!("{KILLED}; {words}")),
                "{end:?}"
            );
        }
    }
}

#[test]
fn a_killed_ffmpeg_that_only_streamed_fails_the_session() {
    for told in [false, true] {
        assert_eq!(
            read(Err(killed(None)), true, told),
            (42, Ending::Failed(KILLED.into()))
        );
    }
}

#[test]
fn an_ffmpeg_that_exits_badly_over_a_whole_recording_finishes_the_session_with_a_note() {
    // An ffmpeg that was sent a signal of its own: it finishes the file
    // and calls that a failure, without a word.
    let whole = |said| Err(exited_badly(said, Some(RecordingEnd::Complete)));
    let note = "The recording is complete. As it finished, ffmpeg exited with exit status: 255.";
    // The statistics are the final ones, which came with the error.
    assert_eq!(
        read(whole(None), false, false),
        (42, Ending::Noted(note.into()))
    );
    let with_stream = format!("{note}{OF_THE_STREAM}");
    assert_eq!(
        read(whole(None), true, false),
        (42, Ending::Noted(with_stream))
    );
    // What it ended on is said with it, as one sentence.
    for said in [
        "rtmp: Cannot open connection",
        "rtmp: Cannot open connection.",
    ] {
        assert_eq!(
            read(whole(Some(said)), false, false),
            (
                42,
                Ending::Noted(
                    "The recording is complete. As it finished, ffmpeg exited with exit status: \
                     255: rtmp: Cannot open connection."
                        .into()
                )
            )
        );
    }
}

#[test]
fn an_ffmpeg_that_exits_badly_fails_the_session_when_the_recording_is_not_whole() {
    for (end, words) in not_whole() {
        for (streams, told) in [(false, false), (true, false), (true, true)] {
            let exited = exited_badly(Some("the disk reported an error"), Some(end.clone()));
            let (frames, ending) = read(Err(exited), streams, told);
            // The final statistics, not those read before the finish.
            assert_eq!(frames, 42, "{end:?}");
            let why =
                format!("ffmpeg exited with exit status: 255: the disk reported an error; {words}");
            assert_eq!(ending, Ending::Failed(why), "{end:?}");
        }
    }
}

#[test]
fn an_ffmpeg_that_exits_badly_from_a_stream_alone_fails_the_session() {
    assert_eq!(
        read(Err(exited_badly(None, None)), true, false),
        (
            42,
            Ending::Failed("ffmpeg exited with exit status: 255: no error output".into())
        )
    );
}

#[test]
fn any_other_failed_finish_fails_the_session_with_the_stats_read_before() {
    assert_eq!(
        read(Err(OutputError::Stopped), true, true),
        (7, Ending::Failed("the encoder has stopped".into()))
    );
    let lost = std::io::Error::other("the child was lost");
    assert_eq!(
        read(Err(OutputError::Io(lost)), false, false),
        (7, Ending::Failed("output I/O: the child was lost".into()))
    );
}

/// A controller whose session 1 records to `show.mp4`, streams when
/// `streams`, and is stopping. Its ffmpeg does not exist, so a start
/// fails on its helper thread and runs nothing.
fn stopping(streams: bool) -> OutputController {
    let settings = OutputSettings {
        width: 64,
        height: 36,
        ffmpeg: "/nonexistent/ffmpeg-for-ac-engine-tests".into(),
        ..OutputSettings::default()
    };
    let mut c = OutputController::new(settings);
    c.session = 1;
    c.state = OutputState::Stopping;
    c.record_path = Some("show.mp4".into());
    c.rtmp_url = streams.then(|| URL.to_owned());
    c
}

/// Hands `c` the finish of `session` as its helper would, and polls.
fn finish(c: &mut OutputController, session: u64, result: Result<EncoderStats, OutputError>) {
    let before = Box::new(before());
    c.sender
        .send(Event::Finished {
            session,
            result,
            before,
        })
        .unwrap();
    c.poll();
}

#[test]
fn the_controller_finishes_a_session_whose_killed_ffmpeg_left_a_whole_recording() {
    let mut c = stopping(true);
    finish(&mut c, 1, Err(killed(Some(RecordingEnd::Complete))));
    let view = c.view();
    assert_eq!(view.state, OutputState::Finished);
    let note = view.finish_note.expect("a note for the operator");
    assert!(note.starts_with("The recording is complete."), "{note}");
    assert!(note.ends_with(OF_THE_STREAM), "{note}");
    assert_eq!(view.recording_failed, None);
    assert_eq!(view.stats.map(|s| s.frames_written), Some(42));
    // A session that only recorded is told nothing of a stream.
    let mut alone = stopping(false);
    finish(&mut alone, 1, Err(killed(Some(RecordingEnd::Complete))));
    assert_eq!(
        alone.view().finish_note.as_deref(),
        Some("The recording is complete. ffmpeg did not finish within 8 s and was killed.")
    );
    // The note is the session's: the next start has none.
    let next = std::env::temp_dir().join(format!("ac-engine-ending-{}.mp4", std::process::id()));
    c.start(None, Some(next.clone()), None).unwrap();
    assert_eq!(c.view().finish_note, None);
    c.shutdown();
    assert!(!next.exists(), "a start that failed left a file");
}

#[test]
fn the_controller_finishes_a_session_whose_ffmpeg_exited_badly_over_a_whole_recording() {
    let mut c = stopping(false);
    let exited = exited_badly(None, Some(RecordingEnd::Complete));
    finish(&mut c, 1, Err(exited));
    let view = c.view();
    assert_eq!(view.state, OutputState::Finished);
    assert_eq!(
        view.finish_note.as_deref(),
        Some("The recording is complete. As it finished, ffmpeg exited with exit status: 255.")
    );
    assert_eq!(view.recording_failed, None);
    assert_eq!(view.restart, None);
    // The final statistics, which came with the error.
    let stats = view.stats.expect("the final statistics");
    assert_eq!(stats.frames_written, 42);
    assert_eq!(stats.recording_end, Some(RecordingEnd::Complete));
}

#[test]
fn the_controller_shows_no_secret_of_the_stream_in_what_ffmpeg_ended_on() {
    // The encoder hides them in ffmpeg's lines already; whatever reaches
    // the controller in an error is hidden once more.
    let said = "rtmp: Cannot open rtmp://example.invalid/live/a-stream-key";
    let mut c = stopping(true);
    let exited = exited_badly(Some(said), Some(RecordingEnd::Complete));
    finish(&mut c, 1, Err(exited));
    let note = c.view().finish_note.expect("a note for the operator");
    assert!(note.contains("rtmp: Cannot open rtmp://"), "{note}");
    assert!(!note.contains("a-stream-key"), "{note}");
    let mut c = stopping(true);
    finish(
        &mut c,
        1,
        Err(exited_badly(Some(said), Some(RecordingEnd::Cut))),
    );
    let OutputState::Failed(why) = c.view().state else {
        panic!("{:?}", c.view().state);
    };
    assert!(why.contains("rtmp: Cannot open rtmp://"), "{why}");
    assert!(!why.contains("a-stream-key"), "{why}");
}

#[test]
fn a_key_that_is_an_everyday_word_is_struck_from_ffmpegs_lines_only() {
    // The filter hides a key wherever it occurs. The sentences around
    // ffmpeg's lines are the engine's and the encoder's own and hold no
    // secret: a key such as "stream" or "recording" must leave them
    // whole, and is still struck from what ffmpeg wrote.
    for key in ["stream", "recording", "show", "ffmpeg", "complete", "end"] {
        let session = || {
            let mut c = stopping(true);
            c.rtmp_url = Some(format!("rtmp://example.invalid/live/{key}"));
            c
        };
        let said = format!("rtmp: Server refused {key} at rtmp://example.invalid/live/{key}");
        let shown = "rtmp: Server refused <redacted> at rtmp://example.invalid/live/<redacted>";

        let mut c = session();
        finish(&mut c, 1, Err(killed(Some(RecordingEnd::Complete))));
        assert_eq!(
            c.view().finish_note.as_deref(),
            Some(
                "The recording is complete. ffmpeg did not finish within 8 s and was killed. \
                 The last moments of the stream may not have gone out."
            ),
            "{key}"
        );

        let mut c = session();
        c.recording_failed = Some("the disk is full".into());
        finish(&mut c, 1, Ok(disk_full()));
        assert_eq!(
            c.view().finish_note.as_deref(),
            Some("The recording stopped during the show: the disk is full."),
            "{key}"
        );

        let mut c = session();
        finish(&mut c, 1, Ok(last(Some(RecordingEnd::Cut))));
        let why = "the recording was not finished: its end may be missing";
        assert_eq!(c.view().state, OutputState::Failed(why.into()), "{key}");

        let mut c = session();
        let exited = exited_badly(Some(&said), Some(RecordingEnd::Complete));
        finish(&mut c, 1, Err(exited));
        let note = format!(
            "The recording is complete. As it finished, ffmpeg exited with exit status: 255: \
             {shown}. The last moments of the stream may not have gone out."
        );
        assert_eq!(c.view().finish_note, Some(note), "{key}");

        let mut c = session();
        let exited = exited_badly(Some(&said), Some(RecordingEnd::Cut));
        finish(&mut c, 1, Err(exited));
        let why = format!(
            "ffmpeg exited with exit status: 255: {shown}; the end of the recording may be \
             missing"
        );
        assert_eq!(c.view().state, OutputState::Failed(why), "{key}");
    }
}

#[test]
fn the_controller_fails_a_session_whose_killed_ffmpeg_cut_the_recording() {
    let mut c = stopping(false);
    finish(&mut c, 1, Err(killed(Some(RecordingEnd::Cut))));
    let view = c.view();
    let wanted = format!("{KILLED}; the end of the recording may be missing");
    assert_eq!(view.state, OutputState::Failed(wanted));
    assert_eq!(view.finish_note, None);
    assert_eq!(view.restart, None, "a stopped session is not restarted");
    assert_eq!(view.stats.map(|s| s.frames_written), Some(42));
}

#[test]
fn the_controller_fails_a_session_whose_ffmpeg_exited_badly_from_a_cut_recording() {
    let mut c = stopping(false);
    let exited = exited_badly(Some("the disk reported an error"), Some(RecordingEnd::Cut));
    finish(&mut c, 1, Err(exited));
    let view = c.view();
    assert_eq!(
        view.state,
        OutputState::Failed(
            "ffmpeg exited with exit status: 255: the disk reported an error; the end of the \
             recording may be missing"
                .into()
        )
    );
    assert_eq!(view.finish_note, None);
    assert_eq!(view.restart, None, "a stopped session is not restarted");
    // The final statistics here too.
    assert_eq!(view.stats.map(|s| s.frames_written), Some(42));
}

#[test]
fn the_controller_fails_a_session_whose_recording_lost_its_end_in_the_finish() {
    let mut c = stopping(true);
    finish(&mut c, 1, Ok(disk_full()));
    let view = c.view();
    assert_eq!(
        view.state,
        OutputState::Failed(
            "the recording could not be finished (the disk is full); its end may be missing".into()
        )
    );
    // Kept for the view like a recording lost earlier.
    assert_eq!(view.recording_failed.as_deref(), Some("the disk is full"));
    assert_eq!(view.finish_note, None);
    assert_eq!(view.restart, None);
}

#[test]
fn the_controller_fails_a_session_whose_ffmpeg_exited_well_from_a_cut_recording() {
    let mut c = stopping(false);
    finish(&mut c, 1, Ok(last(Some(RecordingEnd::Cut))));
    let view = c.view();
    assert_eq!(
        view.state,
        OutputState::Failed("the recording was not finished: its end may be missing".into())
    );
    // ffmpeg gave no reason, so there is none to keep.
    assert_eq!(view.recording_failed, None);
    assert_eq!(view.finish_note, None);
    assert_eq!(view.restart, None, "a stopped session is not restarted");
    assert_eq!(view.stats.map(|s| s.frames_written), Some(42));
}

#[test]
fn the_controller_fails_a_session_whose_recording_it_could_not_check() {
    let mut c = stopping(false);
    let unread = RecordingEnd::Unknown("the file or its drive is no longer there".into());
    finish(&mut c, 1, Ok(last(Some(unread))));
    let view = c.view();
    assert_eq!(
        view.state,
        OutputState::Failed(
            "the recording could not be checked (the file or its drive is no longer there): \
             play its end to see whether it is all there"
                .into()
        )
    );
    assert_eq!(view.finish_note, None);
    assert_eq!(view.recording_failed, None);
    assert_eq!(view.restart, None, "a stopped session is not restarted");
}

#[test]
fn the_controller_finishes_a_session_whose_recording_was_lost_and_told_before() {
    let mut c = stopping(true);
    c.recording_failed = Some(TOLD.into());
    // The encoder's own words for it may differ; the first reason stays.
    finish(&mut c, 1, Ok(disk_full()));
    let view = c.view();
    assert_eq!(view.state, OutputState::Finished);
    assert_eq!(view.recording_failed.as_deref(), Some(TOLD));
    // Said again, in the words of the alarm that ended with the session.
    assert_eq!(view.finish_note.as_deref(), Some(TOLD_AGAIN));
}

#[test]
fn the_controller_says_again_that_a_restart_went_on_without_the_recording() {
    // The output stopped by itself and was started again, and the
    // recording could not be made any more: this encoder only streamed.
    let mut c = stopping(true);
    c.record_path = None;
    c.recording_failed = Some(TOLD.into());
    finish(&mut c, 1, Ok(last(None)));
    let view = c.view();
    assert_eq!(view.state, OutputState::Finished);
    assert_eq!(view.finish_note.as_deref(), Some(NOTHING_TOLD));
    assert_eq!(view.recording_failed.as_deref(), Some(TOLD));
    // A stream alone that lost nothing is told nothing.
    let mut c = stopping(true);
    c.record_path = None;
    finish(&mut c, 1, Ok(last(None)));
    assert_eq!(c.view().state, OutputState::Finished);
    assert_eq!(c.view().finish_note, None);
}

#[test]
fn the_finish_of_another_session_changes_neither_state_nor_note() {
    // An older session's finish arrives while session 2 is stopping.
    let mut c = stopping(true);
    c.session = 2;
    finish(&mut c, 1, Err(killed(Some(RecordingEnd::Complete))));
    assert_eq!(c.state(), &OutputState::Stopping);
    assert_eq!(c.view().finish_note, None);
    finish(&mut c, 1, Ok(disk_full()));
    assert_eq!(c.state(), &OutputState::Stopping);
    assert_eq!(c.view().recording_failed, None);
    // A session that failed keeps its reason, whatever its finish says.
    let mut c = stopping(false);
    c.state = OutputState::Failed("ffmpeg was killed or crashed".into());
    finish(&mut c, 1, Err(killed(Some(RecordingEnd::Complete))));
    assert_eq!(
        c.state(),
        &OutputState::Failed("ffmpeg was killed or crashed".into())
    );
    assert_eq!(c.view().finish_note, None);
}

/// The rows that turn on what the encoder reads from the recording's
/// file, with the stand-in ffmpeg writing that file.
#[cfg(unix)]
mod process {
    use super::*;
    use crate::output::tests::fake::{FakeFfmpeg, cut, whole};
    use crate::output::tests::wait_for;

    /// Records to `show.mp4` with `fake`, stops once the encoder runs,
    /// and returns the controller when the session has ended.
    fn recorded_and_stopped(fake: &FakeFfmpeg) -> OutputController {
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        wait_for(&mut c, |s| *s == OutputState::Running);
        c.stop().unwrap();
        wait_for(&mut c, |s| *s != OutputState::Stopping);
        c
    }

    #[test]
    fn an_ffmpeg_that_ended_its_recording_finishes_the_session() {
        let fake = FakeFfmpeg::new("ending-whole");
        let c = recorded_and_stopped(&fake);
        assert_eq!(c.state(), &OutputState::Finished);
        let view = c.view();
        assert_eq!(view.finish_note, None);
        let stats = view.stats.expect("the final statistics");
        assert_eq!(stats.recording_end, Some(RecordingEnd::Complete));
        let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
        assert_eq!(recorded, whole(1));
    }

    #[test]
    fn an_ffmpeg_that_exits_well_without_ending_its_recording_fails_the_session() {
        let fake = FakeFfmpeg::new("ending-cut");
        fake.leave_the_end_out();
        let c = recorded_and_stopped(&fake);
        assert_eq!(
            c.state(),
            &OutputState::Failed("the recording was not finished: its end may be missing".into())
        );
        // ffmpeg ended by itself, with status 0 and without a word.
        assert_eq!(fake.finished(), [1]);
        let view = c.view();
        let stats = view.stats.expect("the final statistics");
        assert_eq!(stats.exit_code, Some(0));
        assert_eq!(stats.last_error, None);
        assert_eq!(stats.recording_end, Some(RecordingEnd::Cut));
        assert_eq!(view.restart, None, "a stopped session is not restarted");
        let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
        assert_eq!(recorded, cut(1));
    }

    #[test]
    fn an_ffmpeg_that_ended_its_recording_and_exits_badly_finishes_the_session_with_a_note() {
        // What an ffmpeg does that was sent a signal of its own.
        let fake = FakeFfmpeg::new("ending-whole-badly");
        fake.exit_with(255);
        let c = recorded_and_stopped(&fake);
        assert_eq!(c.state(), &OutputState::Finished);
        assert_eq!(fake.finished(), [1]);
        let view = c.view();
        assert_eq!(
            view.finish_note.as_deref(),
            Some("The recording is complete. As it finished, ffmpeg exited with exit status: 255.")
        );
        assert_eq!(view.restart, None, "a stopped session is not restarted");
        let stats = view.stats.expect("the final statistics");
        assert_eq!(stats.exit_code, Some(255));
        assert_eq!(stats.recording_end, Some(RecordingEnd::Complete));
        let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
        assert_eq!(recorded, whole(1));
    }

    #[test]
    fn an_ffmpeg_that_exits_badly_without_ending_its_recording_fails_the_session() {
        let fake = FakeFfmpeg::new("ending-cut-badly");
        fake.leave_the_end_out();
        fake.exit_with(255);
        let c = recorded_and_stopped(&fake);
        assert_eq!(
            c.state(),
            &OutputState::Failed(
                "ffmpeg exited with exit status: 255: no error output; the end of the recording \
                 may be missing"
                    .into()
            )
        );
        let view = c.view();
        assert_eq!(view.finish_note, None);
        assert_eq!(view.restart, None, "a stopped session is not restarted");
        let stats = view.stats.expect("the final statistics");
        assert_eq!(stats.recording_end, Some(RecordingEnd::Cut));
    }

    #[test]
    fn a_recording_moved_away_during_the_show_fails_the_session_and_says_what_to_do() {
        let fake = FakeFfmpeg::new("ending-moved");
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        wait_for(&mut c, |s| *s == OutputState::Running);
        // ffmpeg keeps writing to the file wherever it went; the stand-in
        // would make a new one, so it is told to leave the end out, and
        // the file is moved only once the stand-in has begun it.
        fake.await_recording("show.mp4", 1);
        fake.leave_the_end_out();
        std::fs::rename(fake.path("show.mp4"), fake.path("elsewhere.mp4")).unwrap();
        c.stop().unwrap();
        wait_for(&mut c, |s| *s != OutputState::Stopping);
        assert_eq!(
            c.state(),
            &OutputState::Failed(
                "the recording could not be checked (the file or its drive is no longer \
                 there): play its end to see whether it is all there"
                    .into()
            )
        );
        assert_eq!(c.view().finish_note, None);
        assert_eq!(c.view().recording_failed, None);
        assert_eq!(c.view().restart, None, "a stopped session is not restarted");
    }
}
