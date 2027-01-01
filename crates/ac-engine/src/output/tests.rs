//! The output session's state machine on its own: what a start accepts,
//! how helper results move the session, and what the view shows.
//!
//! Most tests need no encoder: an ffmpeg that does not exist fails the
//! start on the helper thread, and results are injected on the controller's
//! own channel as a helper would send them. The ones that need a running
//! encoder use a stand-in ffmpeg, a `/bin/sh` script (see [`fake`]), so
//! they run on Unix only and need no media tooling; those of an encoder
//! that stops by itself and is started again are in [`restart`]. The
//! stand-in is open to the crate's other tests: the runtime's use it to
//! see a recording finished when the engine stops.

use std::path::Path;

use super::*;

#[cfg(unix)]
pub(crate) mod fake;
#[cfg(unix)]
mod parts;
#[cfg(unix)]
mod restart;
mod sound;

/// Settings with an ffmpeg that does not exist.
fn settings() -> OutputSettings {
    OutputSettings {
        width: 64,
        height: 36,
        ffmpeg: "/nonexistent/ffmpeg-for-ac-engine-tests".into(),
        ..OutputSettings::default()
    }
}

impl OutputController {
    /// Frames the view's encoder statistics say were written, if it has
    /// statistics.
    fn stats_frames(&self) -> Option<u64> {
        self.view().stats.map(|s| s.frames_written)
    }
}

/// Polls `c` until `done` holds for its state, for at most 20 s.
pub(crate) fn wait_for(c: &mut OutputController, done: impl Fn(&OutputState) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !done(c.state()) && std::time::Instant::now() < deadline {
        c.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn start_needs_a_destination() {
    let mut c = OutputController::new(settings());
    assert!(matches!(
        c.start(None, None, None),
        Err(CommandError::Output(_))
    ));
    assert!(matches!(
        c.start(Some("  ".into()), None, None),
        Err(CommandError::Output(_))
    ));
    assert_eq!(c.state(), &OutputState::Idle);
    assert_eq!(c.stop(), Err(CommandError::OutputIdle));
}

#[cfg(unix)]
#[test]
fn existing_recordings_are_never_overwritten_and_never_stop_a_start() {
    let fake = fake::FakeFfmpeg::new("exists");
    let wanted = fake.path("show.mp4");
    std::fs::write(&wanted, b"yesterday's service").unwrap();
    let mut c = OutputController::new(fake.settings());
    assert_eq!(
        c.start(None, Some(wanted.clone()), None),
        Ok(CommandReply::OutputStarting)
    );
    // The path asked for until the encoder has taken a name.
    assert_eq!(c.view().record_path, Some(wanted.clone()));
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    let second = fake.path("show-2.mp4");
    assert_eq!(c.view().record_path, Some(second.clone()));
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.view().record_path, Some(second.clone()), "kept after");
    assert_eq!(std::fs::read(&wanted).unwrap(), b"yesterday's service");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), fake::whole(1));
    // The next show with the same settings records beside both.
    c.start(None, Some(wanted.clone()), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.view().record_path, Some(fake.path("show-3.mp4")));
    c.shutdown();
    assert_eq!(std::fs::read(&wanted).unwrap(), b"yesterday's service");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), fake::whole(1));
}

#[cfg(unix)]
#[test]
fn a_recording_whose_folder_cannot_be_made_fails_the_start_in_plain_words() {
    let fake = fake::FakeFfmpeg::new("no-folder");
    let blocker = fake.path("blocker");
    std::fs::write(&blocker, b"a file, not a folder").unwrap();
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(blocker.join("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    let OutputState::Failed(why) = c.state() else {
        panic!("{:?}", c.state());
    };
    assert!(why.starts_with("cannot create the folder "), "{why}");
    assert_eq!(fake.runs(), 0, "ffmpeg was never run as an encoder");
    c.shutdown();
}

#[cfg(unix)]
#[test]
fn a_tilde_is_the_home_folder_and_a_missing_folder_is_made() {
    let fake = fake::FakeFfmpeg::new("home");
    // The home folder is the test's own: the real one is never touched.
    let home = fake.path("home/ann");
    let mut c = OutputController::new(fake.settings()).with_home(Some(home.clone()));
    c.start(None, Some("~/Movies/2026/show.mp4".into()), None)
        .unwrap();
    let file = home.join("Movies/2026/show.mp4");
    assert_eq!(c.view().record_path, Some(file.clone()), "shown expanded");
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    assert_eq!(c.view().record_path, Some(file.clone()));
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fake::whole(1));
    // The config's default path is expanded the same way.
    let mut settings = fake.settings();
    settings.record_path = Some("~/default.mp4".into());
    let mut c = OutputController::new(settings).with_home(Some(home.clone()));
    c.start(None, None, None).unwrap();
    assert_eq!(c.view().record_path, Some(home.join("default.mp4")));
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert!(home.join("default.mp4").is_file());
    c.shutdown();
    // Nothing named `~` was made where the test runs.
    assert!(!Path::new("~").exists());
}

#[test]
fn a_tilde_without_a_home_folder_is_refused_and_the_bare_home_is_a_folder() {
    let mut c = OutputController::new(settings()).with_home(None);
    let refused = c.start(None, Some("~/show.mp4".into()), None);
    assert!(
        matches!(&refused, Err(CommandError::Output(why)) if why.contains("home folder is not known")),
        "{refused:?}"
    );
    assert_eq!(c.state(), &OutputState::Idle);
    // A path that needs no home folder starts without one.
    let plain = std::env::temp_dir().join(format!("ac-engine-nohome-{}.mp4", std::process::id()));
    assert_eq!(
        c.start(None, Some(plain), None),
        Ok(CommandReply::OutputStarting)
    );
    c.shutdown();
}

#[cfg(unix)]
#[test]
fn the_home_folder_itself_is_not_a_recording() {
    let fake = fake::FakeFfmpeg::new("bare-home");
    let home = fake.path("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut c = OutputController::new(fake.settings()).with_home(Some(home.clone()));
    c.start(None, Some("~".into()), None).unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    let OutputState::Failed(why) = c.state() else {
        panic!("{:?}", c.state());
    };
    assert!(
        why.contains("is a folder; it needs a file name too"),
        "{why}"
    );
    c.shutdown();
}

#[test]
fn invalid_settings_are_reported() {
    let mut s = settings();
    s.width = 63;
    let mut c = OutputController::new(s);
    let path = std::env::temp_dir().join("ac-engine-never-written.mp4");
    assert!(matches!(
        c.start(None, Some(path), None),
        Err(CommandError::Output(_))
    ));
}

#[test]
fn a_missing_ffmpeg_fails_the_session_without_blocking() {
    let mut c = OutputController::new(settings());
    let path = std::env::temp_dir().join(format!("ac-engine-out-{}.mp4", std::process::id()));
    assert_eq!(
        c.start(None, Some(path.clone()), None),
        Ok(CommandReply::OutputStarting)
    );
    assert_eq!(
        c.start(None, Some(path.clone()), None),
        Err(CommandError::OutputBusy("starting"))
    );
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    assert!(matches!(c.state(), OutputState::Failed(_)));
    let view = c.view();
    assert_eq!(view.record_path.as_deref(), Some(path.as_path()));
    assert!(!path.exists());
    assert!(c.shutdown() <= 1);
}

/// Final stats of a session that wrote `frames` frames.
pub(super) fn stats(frames: u64) -> EncoderStats {
    EncoderStats {
        encoder: ac_output::EncoderChoice::Libx264,
        frames_in: frames,
        frames_dropped: 0,
        frames_repeated: 0,
        frames_written: frames,
        audio_samples_in: 0,
        audio_samples_dropped: 0,
        audio_silence_samples: 0,
        audio_samples_written: 0,
        audio_connected: false,
        ffmpeg_alive: false,
        exit_code: Some(0),
        last_error: None,
        error_burst: Vec::new(),
        recording_end: None,
        errors_final: false,
        progress: Default::default(),
        stream: None,
    }
}

#[test]
fn a_late_finish_of_an_old_session_leaves_the_new_one_alone() {
    let mut c = OutputController::new(settings());
    // Session 1 died and its finish is still pending while the operator
    // already started session 2.
    c.session = 2;
    c.state = OutputState::Starting;
    let send = |c: &OutputController, session, result| {
        c.sender
            .send(Event::Finished {
                session,
                result,
                before: Box::new(stats(7)),
            })
            .unwrap();
    };
    send(&c, 1, Ok(stats(42)));
    c.poll();
    assert_eq!(c.state(), &OutputState::Starting);
    assert_eq!(c.view().stats.map(|s| s.frames_written), Some(42));
    // The new session can still be cancelled.
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    send(&c, 1, Err(OutputError::Stopped));
    c.poll();
    assert_eq!(c.state(), &OutputState::Stopping);
    // Its own finish does count.
    send(&c, 2, Ok(stats(9)));
    c.poll();
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(c.view().stats.map(|s| s.frames_written), Some(9));
}

#[test]
fn stopping_while_starting_is_accepted() {
    let mut c = OutputController::new(settings());
    let path = std::env::temp_dir().join(format!("ac-engine-out2-{}.mp4", std::process::id()));
    c.start(
        Some("rtmp://example.invalid/live/secret".into()),
        Some(path),
        None,
    )
    .unwrap();
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    assert_eq!(c.stop(), Err(CommandError::OutputBusy("stopping")));
    let view = c.view();
    assert!(!view.rtmp_url.unwrap().contains("secret"));
    // The start then fails (there is no such ffmpeg), but the operator
    // had ended the session already: their Stop stands, and a start they
    // cancelled is not a failure to show them.
    wait_for(&mut c, |s| *s != OutputState::Stopping);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(c.view().restart, None);
    assert_eq!(c.stop(), Err(CommandError::OutputIdle));
    assert!(c.shutdown() <= 1, "at most the start's helper");
    assert_eq!(c.state(), &OutputState::Finished);
}

#[test]
fn a_start_that_fails_is_a_failure_unless_the_operator_stopped_it() {
    // The same start, left alone: it fails, and says why.
    let mut c = OutputController::new(settings());
    let path = std::env::temp_dir().join(format!("ac-engine-out3-{}.mp4", std::process::id()));
    c.start(None, Some(path.clone()), None).unwrap();
    wait_for(&mut c, |s| *s != OutputState::Starting);
    let OutputState::Failed(why) = c.state().clone() else {
        panic!("{:?}", c.state());
    };
    assert!(why.starts_with("ffmpeg not found at "), "{why}");
    // A stop that comes after the failure finds nothing to stop, and
    // leaves the reason where it is.
    assert_eq!(c.stop(), Err(CommandError::OutputIdle));
    assert_eq!(c.state(), &OutputState::Failed(why));
    // A stopped start does not make the next one's failure quiet.
    c.start(None, Some(path.clone()), None).unwrap();
    c.stop().unwrap();
    wait_for(&mut c, |s| *s != OutputState::Stopping);
    assert_eq!(c.state(), &OutputState::Finished);
    c.start(None, Some(path), None).unwrap();
    wait_for(&mut c, |s| *s != OutputState::Starting);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    c.shutdown();
}

#[cfg(unix)]
#[test]
fn a_recording_given_up_mid_session_shows_in_the_view_and_the_session_goes_on() {
    let fake = fake::FakeFfmpeg::new("recording-lost");
    fake.say(
        "[tee @ 0x1] [error] Slave muxer #0 failed: No space left on device, \
         continuing with 1/2 slaves.\n",
    );
    let mut c = OutputController::new(fake.settings());
    let url = Some("rtmp://127.0.0.1:9/live/secret".to_owned());
    c.start(url, Some(fake.path("show.mp4")), None).unwrap();
    assert_eq!(c.view().recording_failed, None);
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while c.view().recording_failed.is_none() && std::time::Instant::now() < deadline {
        c.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    let view = c.view();
    assert_eq!(view.recording_failed.as_deref(), Some("the disk is full"));
    assert_eq!(view.state, OutputState::Running, "the stream goes on");
    assert_eq!(view.record_path, Some(fake.path("show.mp4")));
    // The reason outlives the session, until the next start.
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        c.view().recording_failed.as_deref(),
        Some("the disk is full")
    );
    fake.say("");
    c.start(None, Some(fake.path("next.mp4")), None).unwrap();
    assert_eq!(c.view().recording_failed, None);
    c.shutdown();
}

#[cfg(unix)]
#[test]
fn a_start_does_not_wait_for_whoever_holds_the_pipe_of_ffmpegs_first_answer() {
    use ac_proc::Guarded;

    // What a Mac most likely showed: ffmpeg had listed its encoders and
    // exited, but a program started in the same instant (the session's
    // own `caffeinate`) had inherited the pipe of that answer, and the
    // output stayed "starting" for as long as that program lived. Here it
    // lives for a minute, three times what this test waits for the start.
    let fake = fake::FakeFfmpeg::new("linger");
    fake.linger();
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s != OutputState::Starting);
    assert_eq!(c.state(), &OutputState::Running, "{:?}", c.view());
    // The stand-in had left its process behind: the answer's pipe was
    // open all the while the start went on. Being the stand-in's own,
    // that process was ended with the question.
    let lingerer = fake.lingerer().expect("the answer left a process behind");
    let alive = || {
        // `ps` exits unsuccessfully for a process that is gone, which is
        // an answer; a `ps` that could not be run is none, and neither
        // is one that complains (of an option it does not know, say).
        let ps = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &lingerer.to_string()])
            .answer()
            .expect("ps runs");
        let complaint = ps.stderr_text();
        assert!(complaint.trim().is_empty(), "ps: {complaint}");
        let stat = ps.stdout_text();
        // Gone, or killed and waiting for a reaper that a container may
        // not have.
        !(stat.trim().is_empty() || stat.trim_start().starts_with('Z'))
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while alive() {
        assert!(
            std::time::Instant::now() < deadline,
            "process {lingerer} still holds the pipe"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // Its id is the system's to give away now: nothing signals it later.
    fake.lingerer_is_gone();
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(
        std::fs::read_to_string(fake.path("show.mp4")).unwrap(),
        fake::whole(1)
    );
}
