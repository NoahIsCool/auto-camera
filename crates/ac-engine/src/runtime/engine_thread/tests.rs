//! Tests of the last words of an engine thread that died
//! ([`publish_fatal`]).
//!
//! The snapshot the thread published last is built by a real core and its
//! output view is set by hand, as the output controller would have left it
//! in each state a panic can find it in. The last snapshot must then say
//! that the engine stopped and promise nothing: the engine thread and the
//! output controller it owned are gone, so no restart and no keep-awake
//! hold is to come, and no file of the recording is still written or
//! read. What the operator reads of it is checked through the alarm
//! model.

use std::path::PathBuf;

use ac_core::SourceId;
use ac_media::SourceInfo;
use ac_output::RecordingEnd;
use ac_sources::SourceConfig;

use super::*;
use crate::alarms::{AlarmCause, Alarms};
use crate::config::StudioConfig;
use crate::core::EngineCore;
use crate::output::parts::{PartEnd, RecordingPart};
use crate::snapshot::{OutputRestart, OutputView};

/// Why the fixture's output stopped before the engine died.
const DIED: &str = "ffmpeg exited with exit status: 1: Connection reset by peer";

/// A running one-source studio's snapshot with `output` as its output
/// view.
fn snapshot(output: OutputView) -> EngineSnapshot {
    let source = SourceConfig::Synthetic {
        width: 64,
        height: 36,
        fps: 30.0,
        subjects: 0,
    };
    let config = StudioConfig::with_source("stage", source);
    let info = SourceInfo {
        id: SourceId("stage".into()),
        width: 64,
        height: 36,
        fps: 30.0,
        audio: None,
    };
    let core = EngineCore::new(&config, vec![info], &[false]).expect("the studio is valid");
    core.snapshot(output, TimingView::default(), true)
}

/// The view of an output in `state` whose automatic restart number
/// `attempt` is under way, due in `retry_in`, with the machine held awake
/// as `keep_awake`.
fn restarting(
    state: OutputState,
    attempt: u32,
    retry_in: Option<Duration>,
    keep_awake: KeepAwakeState,
) -> OutputView {
    OutputView {
        state,
        rtmp_url: Some("rtmp://live.example.com/app/<redacted>".into()),
        record_path: Some(PathBuf::from("/shows/show.mp4")),
        restart: Some(OutputRestart {
            attempt,
            error: DIED.into(),
            retry_in,
        }),
        frames_pushed: 900,
        keep_awake,
        ..OutputView::default()
    }
}

/// The snapshot [`publish_fatal`] leaves when the engine thread dies with
/// `output` in its newest snapshot.
fn last_words(output: OutputView) -> Arc<EngineSnapshot> {
    let snapshots = Latest::new();
    snapshots.publish(Arc::new(snapshot(output)));
    publish_fatal(&snapshots, "injected failure");
    assert_eq!(snapshots.version(), 2, "one more snapshot, the last");
    snapshots.get().expect("a snapshot was published")
}

#[test]
fn a_restart_that_waited_is_not_promised_by_a_dead_engine() {
    let waiting = restarting(
        OutputState::Failed(DIED.into()),
        2,
        Some(Duration::from_secs(4)),
        KeepAwakeState::Held(4242),
    );
    let last = last_words(waiting.clone());

    assert!(!last.running);
    assert_eq!(
        last.fatal.as_deref(),
        Some("the engine thread panicked: injected failure")
    );
    // The output stays failed for the reason it stopped, for good.
    assert_eq!(last.output.state, OutputState::Failed(DIED.into()));
    assert_eq!(last.output.restart, None, "nobody will start it again");
    assert_eq!(last.output.keep_awake, KeepAwakeState::Idle);
    // The record of the session is kept.
    assert_eq!(last.output.rtmp_url, waiting.rtmp_url);
    assert_eq!(last.output.record_path, waiting.record_path);
    assert_eq!(last.output.frames_pushed, 900);

    // What the operator reads: a failure, not a restart that never comes.
    let mut alarms = Alarms::new();
    alarms.observe(&last);
    let alarm = alarms
        .get(&AlarmCause::OutputFailed)
        .expect("the failed output is an alarm");
    assert_eq!(alarm.message, format!("output failed: {DIED}"));
    assert!(!alarm.message.contains("again"), "{}", alarm.message);
}

#[test]
fn a_restart_under_way_ends_with_the_engine() {
    // The restart was being started, or the restarted output was still
    // young, when the thread died: the encoder ended with it.
    for state in [
        OutputState::Starting,
        OutputState::Running,
        OutputState::Stopping,
    ] {
        let live = restarting(state.clone(), 1, None, KeepAwakeState::Held(7));
        let last = last_words(live);
        assert_eq!(
            last.output.state,
            OutputState::Failed("the engine stopped".into()),
            "from {state:?}"
        );
        assert_eq!(last.output.restart, None, "from {state:?}");
        assert_eq!(
            last.output.keep_awake,
            KeepAwakeState::Idle,
            "from {state:?}"
        );
        let mut alarms = Alarms::new();
        alarms.observe(&last);
        let alarm = alarms.get(&AlarmCause::OutputFailed).expect("an alarm");
        assert_eq!(alarm.message, "output failed: the engine stopped");
    }
}

#[test]
fn a_lost_hold_is_not_taken_again_by_a_dead_engine() {
    // `NotHeld` means the hold is about to be taken again, and the
    // caller's hold is only spoken of while a session is live.
    for held in [
        KeepAwakeState::NotHeld("caffeinate exited with exit status: 7".into()),
        KeepAwakeState::HeldByCaller,
        KeepAwakeState::Held(99),
        KeepAwakeState::Idle,
    ] {
        let live = OutputView {
            state: OutputState::Running,
            keep_awake: held.clone(),
            ..OutputView::default()
        };
        let last = last_words(live);
        assert_eq!(
            last.output.keep_awake,
            KeepAwakeState::Idle,
            "from {held:?}"
        );
    }
}

#[test]
fn no_file_is_left_being_written_or_checked_by_a_dead_engine() {
    let part = |name: &str, end| RecordingPart {
        path: PathBuf::from("/shows").join(name),
        end,
        lost: None,
    };
    let whole = part("show.mp4", PartEnd::Stopped(Some(RecordingEnd::Complete)));
    let cut = part("show-2.mp4", PartEnd::Interrupted(Some(RecordingEnd::Cut)));
    // The engine died in the show's fourth file, while the third was
    // still being read.
    let live = OutputView {
        state: OutputState::Running,
        recordings: [
            whole.clone(),
            cut.clone(),
            part("show-3.mp4", PartEnd::Checking),
            part("show-4.mp4", PartEnd::Open),
        ]
        .into(),
        ..OutputView::default()
    };
    let last = last_words(live);
    // What was read stays as it was read. Of the other two nothing more
    // will be learned: the window says so for as long as it stays open,
    // and the log gets its line for each, a closed file's.
    assert_eq!(
        *last.output.recordings,
        [
            whole,
            cut,
            part("show-3.mp4", PartEnd::Interrupted(None)),
            part("show-4.mp4", PartEnd::Interrupted(None)),
        ]
    );
    assert!(last.output.recordings.iter().all(|p| p.end.is_closed()));
    assert_eq!(
        last.output.recordings[3].in_words(),
        "show-4.mp4: stops where the output stopped unexpectedly and could not be checked: \
         its last moments may be missing"
    );
    // An output that was not live has its list patched the same way: a
    // file may still have been read when the thread died.
    let after = OutputView {
        state: OutputState::Finished,
        recordings: [part("show.mp4", PartEnd::Checking)].into(),
        ..OutputView::default()
    };
    assert_eq!(
        *last_words(after).output.recordings,
        [part("show.mp4", PartEnd::Interrupted(None))]
    );
    assert!(
        last_words(OutputView::default())
            .output
            .recordings
            .is_empty()
    );
}

#[test]
fn an_output_that_was_not_live_keeps_its_state() {
    for state in [
        OutputState::Idle,
        OutputState::Finished,
        OutputState::Failed("cannot start ffmpeg".into()),
    ] {
        let view = OutputView {
            state: state.clone(),
            ..OutputView::default()
        };
        let last = last_words(view);
        assert!(!last.running);
        assert!(last.fatal.is_some());
        assert_eq!(last.output.state, state);
        assert_eq!(last.output.restart, None);
    }
}

#[test]
fn a_thread_that_published_nothing_has_no_last_words() {
    let snapshots: Latest<Arc<EngineSnapshot>> = Latest::new();
    publish_fatal(&snapshots, "injected failure");
    assert_eq!(snapshots.version(), 0);
    assert!(snapshots.get().is_none());
}
