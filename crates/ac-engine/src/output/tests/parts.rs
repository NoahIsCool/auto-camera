//! The list of a show's recording files as the controller keeps it
//! ([`crate::output::parts`]): which files it holds after the output was
//! started again, how each is said to have ended, and that the ways a
//! show can end which finish no encoder (a Stop or a shutdown while a
//! restart waits, an ffmpeg that is not started again) still say what
//! became of the file that was being written.
//!
//! The encoder is the stand-in of [`super::fake`] and engine time is
//! driven by hand, as in the restart tests. A dead encoder is finished
//! on a helper thread, and its file is read there: a test that wants
//! that result while a restart still waits lets the helper end without
//! polling ([`await_helpers`]), since every poll is a tick of the wait.
//!
//! Orders of events that no stand-in can be made to produce on time (the
//! finish of an older session reporting while a newer one is stopping, a
//! Start while a file is still being read) are made by hand: the parts
//! are begun and the helper's result is sent as a helper sends it
//! ([`report`]).

use std::time::Instant;

use ac_output::{RecordingEnd, TimedOut};

use super::fake::{FakeFfmpeg, cut, whole};
use super::restart::{await_last_words, kill_and_notice, run_for, ticks};
use super::*;
use crate::output::parts::{EndedBy, PartEnd};
use crate::output::restart::ESTABLISHED_AFTER;

/// The tee's notice that it gave the recording up on a full disk.
const DISK_FULL: &str = "[tee @ 0x1] [error] Slave muxer #0 failed: No space left on device, \
                         continuing with 1/2 slaves.\n";

/// Where the sessions of these tests stream to, when they do.
const URL: &str = "rtmp://127.0.0.1:9/live/secret";

/// Ticks per second of the stand-in's settings.
const FPS: u64 = 30;

/// Waits, without polling, until every helper thread at work has ended:
/// no engine time passes, and the next poll takes what they reported.
fn await_helpers(c: &OutputController) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while c.helpers.iter().any(|helper| !helper.is_finished()) {
        assert!(Instant::now() < deadline, "a helper never ends");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Polls until the controller has learned that the recording of its
/// running session stopped. The stand-in says so as it starts, and the
/// encoder reads that on a thread of its own: nothing says how many
/// polls of a busy machine that takes.
fn await_loss(c: &mut OutputController) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while c.view().recording_failed.is_none() {
        assert!(Instant::now() < deadline, "the loss was never seen");
        c.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The view's list: each file's name and how it ended.
fn listed(c: &OutputController) -> Vec<(String, PartEnd)> {
    let view = c.view();
    view.recordings
        .iter()
        .map(|part| (part.name(), part.end.clone()))
        .collect()
}

/// A file by `name` that ended as `end` says.
fn part(name: &str, end: PartEnd) -> (String, PartEnd) {
    (name.to_owned(), end)
}

/// The end of a file that stops where the output stopped by itself.
fn interrupted(end: RecordingEnd) -> PartEnd {
    PartEnd::Interrupted(Some(end))
}

/// The end of a file whose session was stopped.
fn stopped(end: RecordingEnd) -> PartEnd {
    PartEnd::Stopped(Some(end))
}

#[test]
fn a_show_that_was_started_again_lists_every_file_and_how_it_ended() {
    let fake = FakeFfmpeg::new("parts");
    let mut c = OutputController::new(fake.settings());
    assert!(c.view().recordings.is_empty());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    // Nothing is listed until an encoder writes a file.
    assert!(c.view().recordings.is_empty());
    run_for(&mut c, ESTABLISHED_AFTER);
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Open)]);
    kill_and_notice(&mut c, &fake, 1);
    // The dead encoder is finished on a helper, which reads its file.
    // Until that reports, the file is neither written nor known.
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Checking)]);
    // With the next poll the list says how it ended, while the restart
    // still waits.
    await_helpers(&c);
    ticks(&mut c, 1);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    let first = part("show.mp4", interrupted(RecordingEnd::Cut));
    assert_eq!(listed(&c), std::slice::from_ref(&first));
    ticks(&mut c, FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(
        listed(&c),
        [first.clone(), part("show-2.mp4", PartEnd::Open)]
    );
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        listed(&c),
        [first, part("show-2.mp4", stopped(RecordingEnd::Complete))]
    );
    // The session's own end needs no words: its file is whole.
    assert_eq!(c.view().finish_note, None);
    let words: Vec<String> = c.view().recordings.iter().map(|p| p.in_words()).collect();
    assert_eq!(
        words,
        [
            "show.mp4: stops where the output stopped unexpectedly: its last moments may be missing",
            "show-2.mp4: complete",
        ]
    );
    // The list is kept after the show, and the operator's next Start
    // begins a new one.
    ticks(&mut c, 10 * FPS);
    assert_eq!(listed(&c).len(), 2);
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    assert!(c.view().recordings.is_empty(), "a new show");
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(listed(&c), [part("show-3.mp4", PartEnd::Open)]);
    c.shutdown();
    assert_eq!(
        listed(&c),
        [part("show-3.mp4", stopped(RecordingEnd::Complete))]
    );
}

#[test]
fn a_stop_while_a_restart_waits_still_says_how_the_file_ended() {
    let fake = FakeFfmpeg::new("parts-stop-waiting");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    kill_and_notice(&mut c, &fake, 1);
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    assert_eq!(c.state(), &OutputState::Finished, "the operator ended it");
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Checking)]);
    // The Stop found no encoder to finish; the one that had died is
    // finished by its helper, whose result comes with the next poll.
    await_helpers(&c);
    ticks(&mut c, 1);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(c.view().finish_note, None);
    assert_eq!(
        listed(&c),
        [part("show.mp4", interrupted(RecordingEnd::Cut))]
    );
    assert_eq!(fake.runs(), 1);
}

#[test]
fn a_shutdown_while_a_restart_waits_reads_the_file_before_it_returns() {
    let fake = FakeFfmpeg::new("parts-shutdown-waiting");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    kill_and_notice(&mut c, &fake, 1);
    // No poll in between: the shutdown itself waits for the helper that
    // finishes the dead encoder and takes its result.
    c.shutdown();
    assert!(matches!(c.state(), OutputState::Failed(_)));
    assert_eq!(
        listed(&c),
        [part("show.mp4", interrupted(RecordingEnd::Cut))]
    );
}

#[test]
fn an_ffmpeg_that_ends_in_order_by_itself_leaves_a_file_that_is_whole() {
    let fake = FakeFfmpeg::new("parts-ended-whole");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    // As an ffmpeg that was sent a signal of its own: it finishes its
    // file and exits with a failure's status, without a word.
    fake.end_run(1);
    await_last_words(&c);
    ticks(&mut c, 1);
    assert_eq!(
        c.state(),
        &OutputState::Failed("ffmpeg exited with status 255 without saying why".into())
    );
    await_helpers(&c);
    ticks(&mut c, 1);
    assert_eq!(
        listed(&c),
        [part("show.mp4", interrupted(RecordingEnd::Complete))]
    );
    assert_eq!(
        c.view().recordings[0].in_words(),
        "show.mp4: complete up to where the output stopped unexpectedly"
    );
    let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
    assert_eq!(recorded, whole(1));
    c.shutdown();
}

#[test]
fn a_session_that_fails_soon_after_its_start_lists_its_file_too() {
    let fake = FakeFfmpeg::new("parts-young");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    fake.await_recording("show.mp4", 1);
    // Too young to be started again: the session has failed for good,
    // and nothing but the list says what became of its file.
    fake.kill_run(1);
    await_last_words(&c);
    ticks(&mut c, 1);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    assert_eq!(c.view().restart, None);
    await_helpers(&c);
    ticks(&mut c, 1);
    assert_eq!(
        listed(&c),
        [part("show.mp4", interrupted(RecordingEnd::Cut))]
    );
    let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
    assert_eq!(recorded, cut(1));
}

#[test]
fn a_session_the_operator_stops_lists_its_file_as_stopped() {
    // Stopped while it runs: the file is whole.
    let fake = FakeFfmpeg::new("parts-stopped");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    c.stop().unwrap();
    // While ffmpeg finishes, the file is still being written.
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Open)]);
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(
        listed(&c),
        [part("show.mp4", stopped(RecordingEnd::Complete))]
    );
    // Stopped while it starts: the encoder that comes up is finished at
    // once, and what it left is listed the same way.
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    c.stop().unwrap();
    assert_eq!(c.state(), &OutputState::Stopping);
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(
        listed(&c),
        [part("show-2.mp4", stopped(RecordingEnd::Complete))]
    );
    // A file whose end ffmpeg did not write, and did not say so.
    fake.leave_the_end_out();
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    c.stop().unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    assert_eq!(
        c.state(),
        &OutputState::Failed("the recording was not finished: its end may be missing".into())
    );
    assert_eq!(listed(&c), [part("show-3.mp4", stopped(RecordingEnd::Cut))]);
}

#[test]
fn an_ffmpeg_that_wrote_nothing_leaves_no_file_in_the_list() {
    let fake = FakeFfmpeg::new("parts-empty");
    fake.refuse("[error] Unrecognized option 'x'\n");
    let mut c = OutputController::new(fake.settings());
    let path = fake.path("show.mp4");
    c.start(None, Some(path.clone()), None).unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    assert!(
        matches!(c.state(), OutputState::Failed(_)),
        "{:?}",
        c.state()
    );
    await_helpers(&c);
    ticks(&mut c, 1);
    // The file the encoder had reserved is still empty: it is removed,
    // and no part of the show.
    assert!(c.view().recordings.is_empty(), "{:?}", listed(&c));
    assert!(!path.exists());
}

#[test]
fn a_session_that_only_streams_lists_nothing() {
    let fake = FakeFfmpeg::new("parts-stream-only");
    let mut c = OutputController::new(fake.settings());
    let url = "rtmp://127.0.0.1:9/live/secret".to_owned();
    c.start(Some(url), None, None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert!(c.view().recordings.is_empty());
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    assert!(c.view().recordings.is_empty());
}

#[test]
fn a_restart_without_its_recording_adds_no_file() {
    let fake = FakeFfmpeg::new("parts-drive-gone");
    let mut c = OutputController::new(fake.settings());
    let url = "rtmp://127.0.0.1:9/live/secret".to_owned();
    c.start(Some(url), Some(fake.path("drive/show.mp4")), None)
        .unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    // The drive goes, and the recording with it.
    std::fs::remove_dir_all(fake.path("drive")).unwrap();
    std::fs::write(fake.path("drive"), b"not a folder").unwrap();
    kill_and_notice(&mut c, &fake, 1);
    await_helpers(&c);
    ticks(&mut c, 1);
    // Nobody can vouch for a file that is no longer there.
    let view = c.view();
    let [gone] = &view.recordings[..] else {
        panic!("{:?}", view.recordings);
    };
    assert!(
        matches!(
            gone.end,
            PartEnd::Interrupted(Some(RecordingEnd::Unknown(_)))
        ),
        "{gone:?}"
    );
    assert!(
        gone.in_words().starts_with(
            "show.mp4: stops where the output stopped unexpectedly and could not be checked ("
        ),
        "{}",
        gone.in_words()
    );
    assert!(gone.is_doubtful());
    // The restart streams on without a recording: no new file.
    ticks(&mut c, FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.view().record_path, None);
    assert_eq!(c.view().recordings.len(), 1);
    c.shutdown();
    assert_eq!(c.view().recordings.len(), 1);
}

#[test]
fn a_recording_whose_finish_is_given_up_is_listed_as_unchecked() {
    let fake = FakeFfmpeg::new("parts-given-up");
    fake.set_flush(1.5);
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Open)]);
    // The finish takes longer than this shutdown waits.
    assert_eq!(c.shutdown_within(Duration::from_millis(300)), 0);
    assert!(
        matches!(c.state(), OutputState::Failed(_)),
        "{:?}",
        c.state()
    );
    // Nobody read the file: it is neither left as if it were still being
    // written nor called complete.
    let unchecked = [part("show.mp4", PartEnd::Stopped(None))];
    assert_eq!(listed(&c), unchecked);
    assert_eq!(
        c.view().recordings[0].in_words(),
        "show.mp4: could not be checked: play its end to see whether it is all there"
    );
    // The finish reports after all, to a controller that has shut down:
    // what was said stands. The helper is no longer the controller's to
    // wait for, so the test waits for what its report brings: the final
    // statistics, with the file's end in them.
    assert!(c.last_stats.is_none(), "nothing has reported yet");
    let deadline = Instant::now() + Duration::from_secs(20);
    while c.last_stats.is_none() {
        assert!(Instant::now() < deadline, "the finish never reported");
        std::thread::sleep(Duration::from_millis(10));
        c.poll();
    }
    assert_eq!(fake.finished(), [1]);
    let read = c.last_stats.as_ref().and_then(|s| s.recording_end.clone());
    assert_eq!(read, Some(RecordingEnd::Complete), "the report was taken");
    assert_eq!(listed(&c), unchecked);
}

/// A controller whose ffmpeg does not exist: a start fails on its helper
/// thread and runs nothing, and what a helper would report is sent by
/// the test ([`report`]).
fn by_hand() -> OutputController {
    OutputController::new(settings())
}

/// Sends `c` the finish of `session` as its helper would: `result`,
/// after statistics of seven frames.
fn report(c: &OutputController, session: u64, result: Result<EncoderStats, OutputError>) {
    let before = Box::new(stats(7));
    let finished = Event::Finished {
        session,
        result,
        before,
    };
    c.sender.send(finished).unwrap();
}

/// The final statistics of a finish that read the recording's end as
/// `end`.
fn read_as(end: RecordingEnd) -> EncoderStats {
    EncoderStats {
        recording_end: Some(end),
        ..stats(42)
    }
}

#[test]
fn a_recording_lost_in_mid_show_is_listed_as_stopped_while_the_session_goes_on() {
    let fake = FakeFfmpeg::new("parts-lost");
    fake.say(DISK_FULL);
    let mut c = OutputController::new(fake.settings());
    c.start(Some(URL.to_owned()), Some(fake.path("show.mp4")), None)
        .unwrap();
    await_loss(&mut c);
    // The stream goes on, and the file is not "being written" any more:
    // the list says what the alarm says, of the file by name.
    assert_eq!(c.state(), &OutputState::Running);
    let view = c.view();
    let [lost] = &view.recordings[..] else {
        panic!("{:?}", view.recordings);
    };
    assert_eq!(lost.end, PartEnd::Open);
    assert_eq!(lost.lost.as_deref(), Some("the disk is full"));
    let said = "show.mp4: stopped during the show (the disk is full)";
    assert_eq!(lost.in_words(), said);
    assert!(lost.is_doubtful());
    // The Stop changes nothing of that: the file holds the show up to
    // the loss, and its line still says so.
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    let view = c.view();
    let [closed] = &view.recordings[..] else {
        panic!("{:?}", view.recordings);
    };
    let gave_up = RecordingEnd::GivenUp("the disk is full".into());
    assert_eq!(closed.end, PartEnd::Stopped(Some(gave_up)));
    assert_eq!(closed.in_words(), said);
    assert!(closed.is_doubtful());
    assert_eq!(
        view.finish_note.as_deref(),
        Some("The recording stopped during the show: the disk is full.")
    );
    // What ffmpeg said stands over the file: the stand-in closed its
    // recording with an index all the same, and it is not called whole.
    assert_eq!(
        std::fs::read_to_string(fake.path("show.mp4")).unwrap(),
        whole(1)
    );
}

#[test]
fn a_recording_given_up_before_its_first_byte_is_no_file_of_the_show() {
    // A disk that is full when the show starts: the file never gets a
    // byte, ffmpeg gives it up at once and streams on.
    let fake = FakeFfmpeg::new("parts-never-begun");
    fake.say(DISK_FULL);
    fake.write_nothing(true);
    let mut c = OutputController::new(fake.settings());
    let path = fake.path("show.mp4");
    c.start(Some(URL.to_owned()), Some(path.clone()), None)
        .unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    await_loss(&mut c);
    assert_eq!(
        c.view().recording_failed.as_deref(),
        Some("the disk is full")
    );
    let said = "show.mp4: stopped during the show (the disk is full)";
    assert_eq!(c.view().recordings[0].in_words(), said);
    // The output stops by itself. Its finish finds the file empty and
    // removes it: the list must not send anybody to look for it.
    kill_and_notice(&mut c, &fake, 1);
    await_helpers(&c);
    ticks(&mut c, 1);
    assert!(c.view().recordings.is_empty(), "{:?}", listed(&c));
    assert!(!path.exists());
    // There is room again, and the restart records: under the name that
    // is free again, and as the show's one file.
    fake.say("");
    fake.write_nothing(false);
    ticks(&mut c, FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Open)]);
    assert_eq!(c.view().recordings[0].lost, None);
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(
        listed(&c),
        [part("show.mp4", stopped(RecordingEnd::Complete))]
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), whole(2));
}

#[test]
fn a_stop_that_finds_its_encoder_gone_lists_the_file_as_interrupted() {
    for (ends_in_order, end) in [(false, RecordingEnd::Cut), (true, RecordingEnd::Complete)] {
        let fake = FakeFfmpeg::new("parts-gone-at-stop");
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        wait_for(&mut c, |s| *s == OutputState::Running);
        fake.await_recording("show.mp4", 1);
        if ends_in_order {
            fake.end_run(1);
        } else {
            fake.kill_run(1);
        }
        // The Stop comes before the controller has looked again.
        await_last_words(&c);
        assert_eq!(c.state(), &OutputState::Running);
        c.stop().unwrap();
        assert_eq!(c.state(), &OutputState::Stopping);
        assert_eq!(listed(&c), [part("show.mp4", PartEnd::Checking)]);
        wait_for(&mut c, |s| *s != OutputState::Stopping);
        // Whatever the stop came to, the file was not ended by it: it
        // stops where the encoder went, before the Stop.
        assert_eq!(listed(&c), [part("show.mp4", interrupted(end))]);
        assert!(c.view().recordings[0].is_interrupted());
        c.shutdown();
    }
}

#[test]
fn a_start_that_is_refused_leaves_the_list_as_it_was() {
    let fake = FakeFfmpeg::new("parts-refused-start");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    // While the output runs.
    let again = c.start(None, Some(fake.path("show.mp4")), None);
    assert_eq!(again, Err(CommandError::OutputBusy("running")));
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Open)]);
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    let closed = [part("show.mp4", stopped(RecordingEnd::Complete))];
    assert_eq!(listed(&c), closed);
    // After the show, with nowhere to send it.
    assert!(matches!(
        c.start(None, None, None),
        Err(CommandError::Output(_))
    ));
    assert_eq!(listed(&c), closed, "nothing began");
}

#[test]
fn a_start_while_a_file_is_still_being_read_keeps_it_on_the_list() {
    let mut c = by_hand();
    // Session 1 died within its first seconds and is not started again;
    // the finish that reads its file has not reported.
    c.session = 1;
    c.parts.begin(1, Path::new("/rec/show.mp4"));
    c.parts.interrupted(1);
    c.state = OutputState::Failed("ffmpeg was killed or crashed".into());
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Checking)]);
    // The operator starts again at once.
    let next = std::env::temp_dir().join("ac-engine-parts-by-hand.mp4");
    c.start(None, Some(next.clone()), None).unwrap();
    assert_eq!(c.session, 2);
    assert_eq!(listed(&c), [part("show.mp4", PartEnd::Checking)]);
    // The finish reports to the new show: how the file ended is still
    // told, in the list and so in the log.
    report(&c, 1, Ok(read_as(RecordingEnd::Cut)));
    c.poll();
    assert_eq!(
        listed(&c),
        [part("show.mp4", interrupted(RecordingEnd::Cut))]
    );
    // Told once, it goes with the Start after that.
    wait_for(&mut c, |s| *s != OutputState::Starting);
    c.start(None, Some(next), None).unwrap();
    assert!(c.view().recordings.is_empty());
    c.shutdown();
}

#[test]
fn the_finish_of_an_older_session_is_never_the_stop_of_a_newer_one() {
    let mut c = by_hand();
    // Session 1 ended by itself, and its file is still being read;
    // session 2 runs in the next file and the operator stops it.
    c.session = 2;
    c.parts.begin(1, Path::new("/rec/show.mp4"));
    c.parts.interrupted(1);
    c.parts.begin(2, Path::new("/rec/show-2.mp4"));
    c.state = OutputState::Stopping;
    report(&c, 1, Ok(read_as(RecordingEnd::Complete)));
    c.poll();
    // The first file ended in order, but not at the operator's Stop:
    // the show went on after it.
    assert_eq!(c.state(), &OutputState::Stopping);
    assert_eq!(
        listed(&c),
        [
            part("show.mp4", interrupted(RecordingEnd::Complete)),
            part("show-2.mp4", PartEnd::Open),
        ]
    );
    report(&c, 2, Ok(read_as(RecordingEnd::Complete)));
    c.poll();
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        listed(&c)[1],
        part("show-2.mp4", stopped(RecordingEnd::Complete))
    );
    // The same of a file that was not known to have stopped: only the
    // session that is being stopped is ended by the Stop.
    let mut c = by_hand();
    c.session = 2;
    c.parts.begin(1, Path::new("/rec/show.mp4"));
    c.parts.begin(2, Path::new("/rec/show-2.mp4"));
    c.state = OutputState::Stopping;
    report(&c, 1, Ok(read_as(RecordingEnd::Complete)));
    c.poll();
    assert_eq!(
        listed(&c)[0],
        part("show.mp4", interrupted(RecordingEnd::Complete))
    );
}

#[test]
fn a_recording_given_up_as_ffmpeg_finished_is_kept_as_one_that_was_lost() {
    let full = || "the disk is full".to_owned();
    // Nobody was told while the session ran: the session fails, and the
    // view keeps the reason where it keeps that of a recording lost in
    // mid-show, whether or not a file is left.
    let gave_up = RecordingEnd::GivenUp(full());
    let never = RecordingEnd::NeverBegun(full());
    for (end, failed, left) in [
        (
            gave_up.clone(),
            "the recording could not be finished (the disk is full); its end may be missing",
            vec![part("show.mp4", stopped(gave_up.clone()))],
        ),
        (never, "nothing was recorded (the disk is full)", Vec::new()),
    ] {
        let mut c = by_hand();
        c.session = 1;
        c.parts.begin(1, Path::new("/rec/show.mp4"));
        c.state = OutputState::Stopping;
        report(&c, 1, Ok(read_as(end)));
        c.poll();
        assert_eq!(c.state(), &OutputState::Failed(failed.to_owned()));
        assert_eq!(c.view().recording_failed, Some(full()));
        assert_eq!(listed(&c), left);
    }
    // A loss the operator was told of keeps the reason they were told,
    // and the session that went on without its recording is finished.
    let mut c = by_hand();
    c.session = 1;
    c.parts.begin(1, Path::new("/rec/show.mp4"));
    c.recording_failed = Some("the drive was unplugged".into());
    c.state = OutputState::Stopping;
    report(&c, 1, Ok(read_as(gave_up)));
    c.poll();
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        c.view().recording_failed.as_deref(),
        Some("the drive was unplugged")
    );
    assert_eq!(
        c.view().finish_note.as_deref(),
        Some("The recording stopped during the show: the drive was unplugged.")
    );
}

#[test]
fn a_note_calls_the_last_file_complete_when_the_show_is_in_several() {
    let killed = || {
        Err(OutputError::Timeout(Box::new(TimedOut {
            after: Duration::from_secs(8),
            stats: read_as(RecordingEnd::Complete),
        })))
    };
    // One file: the recording is that file.
    let mut c = by_hand();
    c.session = 1;
    c.parts.begin(1, Path::new("/rec/show.mp4"));
    c.state = OutputState::Stopping;
    report(&c, 1, killed());
    c.poll();
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        c.view().finish_note.as_deref(),
        Some("The recording is complete. ffmpeg did not finish within 8 s and was killed.")
    );
    // Two: the note stands above a list whose first file is cut short,
    // and speaks for the last one alone.
    let mut c = by_hand();
    c.session = 2;
    c.parts.begin(1, Path::new("/rec/show.mp4"));
    c.parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    c.parts.begin(2, Path::new("/rec/show-2.mp4"));
    c.state = OutputState::Stopping;
    report(&c, 2, killed());
    c.poll();
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        c.view().finish_note.as_deref(),
        Some(
            "The last file of the recording is complete. ffmpeg did not finish within 8 s and \
             was killed."
        )
    );
    let words: Vec<String> = c.view().recordings.iter().map(|p| p.in_words()).collect();
    assert_eq!(
        words,
        [
            "show.mp4: stops where the output stopped unexpectedly: its last moments may be missing",
            "show-2.mp4: complete",
        ]
    );
}
