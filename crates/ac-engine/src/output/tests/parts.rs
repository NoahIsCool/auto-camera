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

use std::time::Instant;

use ac_output::RecordingEnd;

use super::fake::{FakeFfmpeg, cut, whole};
use super::restart::{await_last_words, kill_and_notice, run_for, ticks};
use super::*;
use crate::output::parts::PartEnd;
use crate::output::restart::ESTABLISHED_AFTER;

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
            "show.mp4: stops where the output stopped by itself: its last moments may be missing",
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
        "show.mp4: complete up to where the output stopped by itself"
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
        gone.in_words()
            .starts_with("show.mp4: could not be checked ("),
        "{}",
        gone.in_words()
    );
    assert!(gone.end.is_doubtful());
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
    // what was said stands.
    let deadline = Instant::now() + Duration::from_secs(20);
    while fake.finished() != [1] || c.helpers.iter().any(|h| !h.is_finished()) {
        assert!(Instant::now() < deadline, "the stand-in never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
    c.poll();
    assert_eq!(listed(&c), unchecked);
}
