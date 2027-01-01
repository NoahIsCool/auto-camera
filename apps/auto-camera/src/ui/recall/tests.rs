//! What is recalled of an output and what is not, what is laid over the
//! next engine's snapshots and what is left theirs, and when it ends.

use std::path::PathBuf;
use std::time::Duration;

use ac_audio::LoudnessReading;
use ac_engine::audio::AudioPacerStats;
use ac_engine::snapshot::{KeepAwakeState, OutputRestart};
use ac_engine::{PartEnd, RecordingPart};
use ac_output::RecordingEnd;

use super::*;
use crate::ui::fixtures::{encoder_stats, snapshot};

/// A session that finished as full of words as one can be: every field
/// of the view that is a session's own differs from a blank view's. It
/// holds a sound format too, which no engine leaves in the view of a
/// session that ended: what is laid over must not pass one on.
fn finished() -> OutputView {
    OutputView {
        state: OutputState::Finished,
        rtmp_url: Some("rtmp://ingest.example/app/<redacted>".into()),
        record_path: Some(PathBuf::from("/Volumes/Shows/show-2.mp4")),
        recording_failed: Some("the disk is full".into()),
        finish_note: Some("The recording had stopped.".into()),
        recordings: [
            RecordingPart {
                path: PathBuf::from("/Volumes/Shows/show.mp4"),
                end: PartEnd::Interrupted(Some(RecordingEnd::Cut)),
                lost: None,
            },
            RecordingPart {
                path: PathBuf::from("/Volumes/Shows/show-2.mp4"),
                end: PartEnd::Stopped(Some(RecordingEnd::Complete)),
                lost: Some("the disk is full".into()),
            },
        ]
        .into(),
        restart: None,
        stats: Some(encoder_stats()),
        audio: Some(AudioPacerStats {
            pushed: 48_000,
            ..AudioPacerStats::default()
        }),
        audio_format: Some(ac_output::AudioFormat {
            sample_rate: 48_000,
            channels: 2,
        }),
        loudness: Some(LoudnessReading::default()),
        frames_pushed: 300,
        muted: true,
        audio_delay_ms: 120,
        has_sound: true,
        keep_awake: KeepAwakeState::NotHeld("caffeinate ended".into()),
    }
}

/// The view of an engine just started, in a studio whose operator has
/// muted it and whose sound is put 40 ms late.
fn blank() -> OutputView {
    OutputView {
        muted: true,
        audio_delay_ms: 40,
        has_sound: true,
        keep_awake: KeepAwakeState::HeldByCaller,
        ..OutputView::default()
    }
}

/// A snapshot of a running engine at `tick` whose output is `out`.
fn at(tick: u64, out: &OutputView) -> Arc<EngineSnapshot> {
    let mut snap = snapshot();
    snap.tick = tick;
    snap.output = out.clone();
    Arc::new(snap)
}

#[test]
fn only_an_output_that_has_ended_is_recalled() {
    let with = |state: OutputState| OutputView {
        state,
        ..finished()
    };
    assert!(Recalled::of(&finished()).is_some());
    assert!(Recalled::of(&with(OutputState::Failed("ffmpeg exited".into()))).is_some());
    // Never ran, or a session that an engine given up left under way.
    for state in [
        OutputState::Idle,
        OutputState::Starting,
        OutputState::Running,
        OutputState::Stopping,
    ] {
        let out = with(state.clone());
        assert!(!Recalled::of(&out).is_some(), "{state:?}");
        assert_eq!(Recalled::of(&out), Recalled::default());
    }
    // Failed, and about to be started again: still in its session.
    let waiting = OutputView {
        restart: Some(OutputRestart {
            attempt: 1,
            error: "ffmpeg exited".into(),
            retry_in: Some(Duration::from_secs(2)),
        }),
        ..with(OutputState::Failed("ffmpeg exited".into()))
    };
    assert!(!Recalled::of(&waiting).is_some());
    // What is recalled is the view itself.
    assert_eq!(Recalled::of(&finished()), Recalled(Some(finished())));
}

#[test]
fn the_end_is_laid_over_an_output_that_has_had_no_session() {
    let ended = finished();
    let mut recalled = Recalled::of(&ended);
    let fresh = at(7, &blank());
    let shown = recalled.over(fresh.clone());
    let out = &shown.output;
    // The session's own, all of it.
    assert_eq!(out.state, OutputState::Finished);
    assert_eq!(out.rtmp_url, ended.rtmp_url);
    assert_eq!(out.record_path, ended.record_path);
    assert_eq!(out.recording_failed, ended.recording_failed);
    assert_eq!(out.finish_note, ended.finish_note);
    assert_eq!(out.recordings, ended.recordings);
    assert_eq!(out.stats, ended.stats);
    assert_eq!(out.audio, ended.audio);
    assert_eq!(out.loudness, ended.loudness);
    assert_eq!(out.frames_pushed, 300);
    // The operator's and the studio's as they are now.
    assert!(out.muted);
    assert_eq!(out.audio_delay_ms, 40);
    assert!(out.has_sound);
    assert_eq!(out.keep_awake, KeepAwakeState::HeldByCaller);
    // Nothing of a live session.
    assert_eq!(out.restart, None);
    assert_eq!(out.audio_format, None);
    // And nothing else of the snapshot is another's.
    assert_eq!(shown.tick, 7);
    assert_eq!(shown.running, fresh.running);
    assert_eq!(shown.shots.len(), fresh.shots.len());
    assert_eq!(shown.sources.len(), fresh.sources.len());
    // What the operator changes now shows at once.
    let unmuted = OutputView {
        muted: false,
        has_sound: false,
        audio_delay_ms: 0,
        ..blank()
    };
    let shown = recalled.over(at(8, &unmuted));
    assert!(!shown.output.muted && !shown.output.has_sound);
    assert_eq!(shown.output.audio_delay_ms, 0);
    assert_eq!(shown.output.state, OutputState::Finished);
    assert!(recalled.is_some());
}

#[test]
fn a_failure_is_recalled_with_its_reason() {
    let failed = OutputView {
        state: OutputState::Failed("ffmpeg was killed or crashed".into()),
        finish_note: None,
        ..finished()
    };
    let mut recalled = Recalled::of(&failed);
    let shown = recalled.over(at(1, &OutputView::default()));
    assert_eq!(shown.output.state, failed.state);
    assert_eq!(shown.output.finish_note, None);
    assert_eq!(shown.output.recordings, failed.recordings);
}

#[test]
fn a_start_ends_it_for_good() {
    let mut recalled = Recalled::of(&finished());
    assert_eq!(
        recalled.over(at(1, &blank())).output.state,
        OutputState::Finished
    );
    // The new engine's own session, from its first snapshot on.
    let starting = OutputView {
        state: OutputState::Starting,
        ..blank()
    };
    let own = at(2, &starting);
    let shown = recalled.over(own.clone());
    assert!(Arc::ptr_eq(&shown, &own), "passed on as it is");
    assert!(!recalled.is_some(), "and forgotten");
    // Whatever comes after is the engine's, also a view as blank as the
    // first (which no engine shows after a session; were one to, the
    // old end must not come back over it).
    for (tick, out) in [(3, blank()), (4, finished())] {
        let own = at(tick, &out);
        assert!(Arc::ptr_eq(&recalled.over(own.clone()), &own));
    }
    // A start that fails at once is a session too.
    let mut recalled = Recalled::of(&finished());
    let failed = OutputView {
        state: OutputState::Failed("ffmpeg is not installed".into()),
        ..blank()
    };
    let own = at(5, &failed);
    assert!(Arc::ptr_eq(&recalled.over(own.clone()), &own));
    assert!(!recalled.is_some());
}

#[test]
fn with_nothing_recalled_every_snapshot_is_passed_on_as_it_is() {
    let mut nothing = Recalled::default();
    for out in [blank(), finished()] {
        let snap = at(1, &out);
        assert!(Arc::ptr_eq(&nothing.over(snap.clone()), &snap));
    }
    // Nor does an output that never ran leave anything to lay over.
    let mut idle = Recalled::of(&blank());
    let snap = at(2, &OutputView::default());
    assert!(Arc::ptr_eq(&idle.over(snap.clone()), &snap));
}

#[test]
fn what_is_shown_is_what_the_next_restart_recalls() {
    // A second Apply before any Start: the engine stopped then has had
    // no session, and the window still says how the show ended.
    let mut first = Recalled::of(&finished());
    let shown = first.over(at(1, &blank()));
    let mut second = Recalled::of(&shown.output);
    assert!(second.is_some());
    let again = second.over(at(1, &OutputView::default()));
    assert_eq!(again.output.state, OutputState::Finished);
    assert_eq!(again.output.recordings, finished().recordings);
    assert_eq!(again.output.finish_note, finished().finish_note);
    assert_eq!(again.output.stats, finished().stats);
    // The mute there is the third engine's, not a memory of the first's.
    assert!(!again.output.muted);
}
