//! Tests of the watcher's notes and of its thread, on snapshots built by a
//! real engine core.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use ac_output::{EncoderChoice, EncoderStats, Progress, StreamHealth};

use super::*;
use crate::logs::fixtures;

/// The texts of `notes` at `level`.
fn at(notes: &[Note], level: Level) -> Vec<&str> {
    notes
        .iter()
        .filter(|(l, _)| *l == level)
        .map(|(_, t)| t.as_str())
        .collect()
}

/// The texts of `notes`.
fn texts(notes: &[Note]) -> Vec<&str> {
    notes.iter().map(|(_, t)| t.as_str()).collect()
}

/// Encoder statistics with a stream in `state`.
fn streaming(state: StreamState) -> EncoderStats {
    EncoderStats {
        encoder: EncoderChoice::Libx264,
        frames_in: 90,
        frames_dropped: 0,
        frames_repeated: 0,
        frames_written: 90,
        audio_samples_in: 0,
        audio_samples_dropped: 0,
        audio_silence_samples: 0,
        audio_samples_written: 0,
        audio_connected: false,
        ffmpeg_alive: true,
        exit_code: None,
        last_error: None,
        error_burst: Vec::new(),
        recording_end: None,
        errors_final: false,
        progress: Progress::default(),
        stream: Some(StreamHealth {
            state,
            stalled: false,
            outages: 0,
            reconnects: 0,
            bitrate_kbps: None,
        }),
    }
}

#[test]
fn a_run_reads_as_one_line_per_change() {
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    assert_eq!(
        texts(&w.observe(&snap)),
        [
            "engine running: 1 sources, 1 queries, director suggest",
            "source stage (stage): 320x180 at 30 fps, starting, detector loading",
        ]
    );
    assert!(w.observe(&snap).is_empty(), "nothing changed");

    snap.sources[0].state = SourceState::Running;
    snap.sources[0].discovery.preparing = false;
    snap.sources[0].discovery.ready_after = Some(Duration::from_millis(1500));
    let wide = snap.shots[0].clone();
    snap.switcher.program = Some(wide.id.clone());
    snap.director.mode = DirectorMode::Auto;
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes),
        [
            "source stage: starting -> running",
            "source stage: detector ready at 1.5 s of media time",
            "director: auto",
            &format!("program: {} ({})", wide.name, wide.id.0),
        ]
    );
    assert!(notes.iter().all(|(l, _)| *l == Level::INFO));

    snap.output.state = OutputState::Running;
    snap.output.record_path = Some(PathBuf::from("/shows/a.mp4"));
    snap.output.rtmp_url = Some("rtmp://host/live/<redacted>".into());
    snap.output.stats = Some(streaming(StreamState::Connecting));
    assert_eq!(
        texts(&w.observe(&snap)),
        [
            "output running, recording /shows/a.mp4, streaming to rtmp://host/live/<redacted>",
            "stream connecting",
        ]
    );
    snap.output.stats = Some(streaming(StreamState::Connected));
    assert_eq!(texts(&w.observe(&snap)), ["stream connected"]);
    snap.output.stats = Some(streaming(StreamState::Reconnecting { attempt: 1 }));
    assert_eq!(
        at(&w.observe(&snap), Level::WARN),
        ["stream reconnecting (attempt 1)"]
    );
    // Further attempts of the same outage are ffmpeg's to log.
    snap.output.stats = Some(streaming(StreamState::Reconnecting { attempt: 2 }));
    assert!(w.observe(&snap).is_empty());

    snap.sources[0].state = SourceState::Stopped;
    snap.output.state = OutputState::Failed("ffmpeg exited with status 1".into());
    snap.output.stats = Some(streaming(StreamState::Down));
    let notes = w.observe(&snap);
    assert_eq!(
        at(&notes, Level::WARN),
        ["source stage: running -> stopped"]
    );
    assert_eq!(
        at(&notes, Level::ERROR),
        ["output failed: ffmpeg exited with status 1"]
    );
    assert_eq!(
        at(&notes, Level::INFO),
        ["stream down"],
        "not an outage now"
    );

    snap.running = false;
    snap.fatal = Some("the engine thread panicked: boom".into());
    snap.sidecar = Some(fixtures::sidecar());
    snap.switcher.program = None;
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes),
        [
            "program: nothing",
            "sidecar: 2 starts (1 restarts), 1 failures, 0 timeouts over the run",
            "engine stopped: the engine thread panicked: boom",
        ]
    );
    assert_eq!(notes[2].0, Level::ERROR);
    assert!(w.observe(&snap).is_empty(), "nothing after the stop");
}

#[test]
fn a_source_that_goes_offline_says_why() {
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    snap.sources[0].state = SourceState::Offline;
    snap.sources[0].error = Some("cannot open /shows/missing.mp4".into());
    assert_eq!(
        texts(&w.observe(&snap))[1],
        "source stage (stage): 320x180 at 30 fps, offline (cannot open /shows/missing.mp4), \
         detector loading"
    );
    snap.sources[0].state = SourceState::Running;
    snap.sources[0].error = None;
    assert_eq!(
        texts(&w.observe(&snap)),
        ["source stage: offline -> running"]
    );
    snap.sources[0].state = SourceState::Reconnecting;
    snap.sources[0].error = Some("the video decoder exited during playback".into());
    assert_eq!(
        at(&w.observe(&snap), Level::WARN),
        ["source stage: running -> reconnecting (the video decoder exited during playback)"]
    );
}

#[test]
fn a_clean_stop_and_a_finished_output_are_info() {
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    w.observe(&snap);
    snap.output.state = OutputState::Finished;
    snap.output.stats = Some(streaming(StreamState::Down));
    snap.running = false;
    snap.tick = 300;
    snap.media_time = Duration::from_secs(10);
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes),
        [
            "output finished: 90 frames written, 0 dropped",
            "stream down",
            "engine stopped after 300 ticks, 10.0 s of media time",
        ]
    );
    assert!(notes.iter().all(|(l, _)| *l == Level::INFO));
}

#[test]
fn a_finish_that_had_to_stop_ffmpeg_warns_once_with_what_the_operator_is_told() {
    let note = "The recording is complete. ffmpeg did not finish within 8 s and was killed.";
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    w.observe(&snap);
    snap.output.state = OutputState::Finished;
    snap.output.stats = Some(streaming(StreamState::Down));
    snap.output.finish_note = Some(note.into());
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes),
        [
            "output finished: 90 frames written, 0 dropped",
            note,
            "stream down",
        ]
    );
    assert_eq!(at(&notes, Level::WARN), [note]);
    // The note stays in the snapshot until the next start, and is said
    // once.
    assert!(!texts(&w.observe(&snap)).contains(&note));
    // A note that comes without its state's change is not a state.
    let mut w = Watcher::default();
    w.observe(&snap);
    assert!(!texts(&w.observe(&snap)).contains(&note));
}

#[test]
fn each_file_of_the_recording_is_in_the_log_with_how_it_ended() {
    use ac_engine::{PartEnd, RecordingPart};
    use ac_output::RecordingEnd;
    let part = |name: &str, end| RecordingPart {
        path: PathBuf::from("/rec").join(name),
        end,
        lost: None,
    };
    let cut = "recording /rec/show.mp4: stops where the output stopped unexpectedly: its last \
               moments may be missing";
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    w.observe(&snap);
    snap.output.state = OutputState::Running;
    snap.output.record_path = Some("/rec/show.mp4".into());
    snap.output.recordings = [part("show.mp4", PartEnd::Open)].into();
    assert_eq!(
        texts(&w.observe(&snap)),
        ["output running, recording /rec/show.mp4"]
    );
    // The encoder dies: the session has failed, its file is being read.
    snap.output.state = OutputState::Failed("ffmpeg was killed or crashed".into());
    snap.output.recordings = [part("show.mp4", PartEnd::Checking)].into();
    assert_eq!(
        texts(&w.observe(&snap)),
        ["output failed: ffmpeg was killed or crashed"]
    );
    // How it ended comes without a change of the state: a warning.
    let died = part("show.mp4", PartEnd::Interrupted(Some(RecordingEnd::Cut)));
    snap.output.recordings = [died.clone()].into();
    let notes = w.observe(&snap);
    assert_eq!(texts(&notes), [cut]);
    assert_eq!(at(&notes, Level::WARN), [cut]);
    assert_eq!(texts(&w.observe(&snap)), [""; 0]);
    // Started again and stopped by the operator: the state first, then
    // the file that the Stop finished.
    snap.output.state = OutputState::Finished;
    snap.output.stats = None;
    let stopped = part("show-2.mp4", PartEnd::Stopped(Some(RecordingEnd::Complete)));
    snap.output.recordings = [died, stopped].into();
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes),
        ["output finished", "recording /rec/show-2.mp4: complete"]
    );
    assert!(notes.iter().all(|(level, _)| *level == Level::INFO));
}

#[test]
fn the_sound_delay_and_the_mute_are_in_the_log() {
    let stereo = ac_output::AudioFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    w.observe(&snap);
    // Muted before the show: a line, but nothing is silent on air yet.
    snap.output.has_sound = true;
    snap.output.muted = true;
    let notes = w.observe(&snap);
    assert_eq!(at(&notes, Level::INFO), ["program sound muted"]);
    // The session's line says what it starts with, and a session that
    // runs muted is a warning of its own: silence goes out from here.
    snap.output.state = OutputState::Running;
    snap.output.audio_format = Some(stereo);
    snap.output.audio_delay_ms = 120;
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes),
        [
            "output running, sound 120 ms later than the picture",
            "the output runs with the program sound muted"
        ]
    );
    assert_eq!(
        at(&notes, Level::WARN),
        ["the output runs with the program sound muted"]
    );
    assert!(w.observe(&snap).is_empty(), "said once");
    // An encoder that dies and is started again runs muted again.
    snap.output.state = OutputState::Failed("ffmpeg exited".into());
    w.observe(&snap);
    snap.output.state = OutputState::Starting;
    w.observe(&snap);
    snap.output.state = OutputState::Running;
    assert_eq!(
        at(&w.observe(&snap), Level::WARN),
        ["the output runs with the program sound muted"]
    );
    snap.output.muted = false;
    assert_eq!(
        at(&w.observe(&snap), Level::INFO),
        ["program sound unmuted"]
    );
    // On air, a mute is a warning: the recording is silent from here.
    snap.output.muted = true;
    assert_eq!(at(&w.observe(&snap), Level::WARN), ["program sound muted"]);
    assert!(w.observe(&snap).is_empty(), "said once");

    // The picture held back reads the other way round; no delay, and a
    // session without sound, say nothing of it.
    for (delay, format, wanted) in [
        (
            -40,
            Some(stereo),
            "output running, picture 40 ms later than the sound",
        ),
        (0, Some(stereo), "output running"),
        (120, None, "output running"),
    ] {
        let mut w = Watcher::default();
        let mut snap = fixtures::snapshot();
        w.observe(&snap);
        snap.output.state = OutputState::Running;
        snap.output.audio_format = format;
        snap.output.audio_delay_ms = delay;
        assert_eq!(texts(&w.observe(&snap)), [wanted], "{delay} {format:?}");
    }
    // A mute in a session without sound silences nothing: no warning,
    // when it is set and when such a session starts.
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    snap.output.state = OutputState::Running;
    w.observe(&snap);
    snap.output.muted = true;
    assert_eq!(at(&w.observe(&snap), Level::INFO), ["program sound muted"]);
    snap.output.state = OutputState::Finished;
    w.observe(&snap);
    snap.output.state = OutputState::Running;
    let notes = w.observe(&snap);
    assert_eq!(texts(&notes), ["output running"]);
    assert!(at(&notes, Level::WARN).is_empty());
}

#[test]
fn detector_errors_and_timeouts_are_throttled() {
    let mut w = Watcher::default();
    let mut snap = fixtures::snapshot();
    w.observe(&snap);
    let mut step = |errors: u64, error: &str, timeouts: u64, secs: u64| {
        snap.media_time = Duration::from_secs(secs);
        let d = &mut snap.sources[0].discovery;
        d.errors = errors;
        d.last_error = Some(error.into());
        d.timeouts = timeouts;
        texts(&w.observe(&snap))
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        step(1, "timed out after 1.2 s", 1, 0),
        [
            "source stage: detector error: timed out after 1.2 s",
            "source stage: a detector pass timed out"
        ]
    );
    // The same error with other numbers, soon after: no note.
    assert!(step(2, "timed out after 1.3 s", 3, 1).is_empty());
    // Another error: noted at once, with what came since.
    assert_eq!(
        step(3, "refused", 3, 2),
        ["source stage: 2 detector errors, the newest: refused"]
    );
    assert!(
        step(4, "refused", 3, 61).is_empty(),
        "59 s after the last note"
    );
    assert_eq!(
        step(5, "refused", 4, 62),
        [
            "source stage: 2 detector errors, the newest: refused",
            "source stage: 3 detector passes timed out"
        ]
    );
    assert!(step(6, "refused", 4, 63).is_empty());
    // At the stop, what was not noted yet.
    snap.running = false;
    let notes = w.observe(&snap);
    assert_eq!(
        texts(&notes)[..1],
        ["source stage: detector error: refused"]
    );
    assert_eq!(notes[0].0, Level::WARN);
}

#[test]
fn numbers_do_not_change_an_errors_shape() {
    assert_eq!(shape("after 1.25 s, pass 7"), "after #.# s, pass #");
    assert_eq!(shape(""), "");
    assert_eq!(shape("x86"), "x#");
    let mut t = Throttle::default();
    assert_eq!(t.update(0, None, Duration::ZERO), None, "no events");
    assert_eq!(t.update(2, None, Duration::ZERO), Some(2));
    assert_eq!(t.flush(), None);
    // A count that went down starts over.
    assert_eq!(t.update(1, None, Duration::from_secs(1)), Some(1));
}

/// Waits up to ten seconds for `done`.
fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A watcher thread on a snapshot the test swaps, with what it emitted
/// and published.
struct Rig {
    /// The snapshot the thread reads.
    snap: Arc<Mutex<Arc<EngineSnapshot>>>,
    /// The notes it emitted.
    notes: Arc<Mutex<Vec<String>>>,
    /// The summaries it published.
    summaries: Arc<Mutex<Vec<String>>>,
    /// The thread.
    watch: Watch,
}

impl Rig {
    /// Starts the thread on `snap`.
    fn new(snap: EngineSnapshot) -> Self {
        let snap = Arc::new(Mutex::new(Arc::new(snap)));
        let notes = Arc::new(Mutex::new(Vec::new()));
        let summaries = Arc::new(Mutex::new(Vec::new()));
        let watch = spawn(
            {
                let snap = snap.clone();
                move || snap.lock().unwrap().clone()
            },
            {
                let notes = notes.clone();
                move |_, text: &str| notes.lock().unwrap().push(text.to_owned())
            },
            {
                let summaries = summaries.clone();
                move |text: &str| summaries.lock().unwrap().push(text.to_owned())
            },
        );
        Self {
            snap,
            notes,
            summaries,
            watch,
        }
    }

    /// True once the thread emitted a note starting with `prefix`.
    fn noted(&self, prefix: &str) -> bool {
        self.notes
            .lock()
            .unwrap()
            .iter()
            .any(|n| n.starts_with(prefix))
    }
}

#[test]
fn the_thread_logs_publishes_and_ends_with_the_engine() {
    let rig = Rig::new(fixtures::snapshot());
    eventually("the first summary", || {
        !rig.summaries.lock().unwrap().is_empty()
    });
    assert!(rig.noted("engine running"));
    assert!(rig.summaries.lock().unwrap()[0].starts_with("engine: tick 0"));
    let mut stopped = fixtures::snapshot();
    stopped.running = false;
    *rig.snap.lock().unwrap() = Arc::new(stopped);
    eventually("the thread to end", || {
        rig.watch.thread.as_ref().unwrap().is_finished()
    });
    assert!(rig.noted("engine stopped after 0 ticks"));
    let last = rig.summaries.lock().unwrap().last().unwrap().clone();
    assert!(
        last.starts_with("engine: tick 0, media 0.000 s, stopped"),
        "{last}"
    );
    let summaries = rig.summaries.lock().unwrap().len();
    assert_eq!(summaries, 2, "one per new snapshot");
}

#[test]
fn dropping_the_watch_looks_once_more_and_joins() {
    let rig = Rig::new(fixtures::snapshot());
    eventually("the first note", || rig.noted("engine running"));
    let mut next = fixtures::snapshot();
    next.switcher.program = Some(next.shots[0].id.clone());
    *rig.snap.lock().unwrap() = Arc::new(next);
    let Rig { notes, watch, .. } = rig;
    drop(watch);
    assert!(
        notes
            .lock()
            .unwrap()
            .iter()
            .any(|n| n.starts_with("program: ")),
        "{:?}",
        notes.lock().unwrap()
    );
}
