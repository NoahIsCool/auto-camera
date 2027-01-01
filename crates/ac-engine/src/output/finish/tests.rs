//! Unit tests for the shutdown: an encoder that runs or is just starting
//! is finished and its helpers are joined, how its recording ended is in
//! the final state as after a stop, a start that fails under the shutdown
//! is reported, and a helper that is stuck is left behind at the limit
//! instead of holding the shutdown.
//!
//! The encoder is the stand-in ffmpeg of the controller's tests
//! ([`FakeFfmpeg`]), whose probe can be held back to make a start hang, so
//! these run on Unix only. The limit is given to
//! [`OutputController::shutdown_within`], so that being stuck costs a test
//! a fraction of a second, not [`SHUTDOWN_LIMIT`].

use std::sync::mpsc::channel;

use super::*;

#[test]
fn the_limit_covers_the_encoders_own_finish_with_room_to_spare() {
    assert_eq!(SHUTDOWN_LIMIT, DEFAULT_FINISH_TIMEOUT + SHUTDOWN_MARGIN);
    assert!(SHUTDOWN_MARGIN >= Duration::from_secs(2));
    // Short enough to sit through at a window that is closing.
    assert!(SHUTDOWN_LIMIT <= Duration::from_secs(15));
}

#[test]
fn helpers_are_joined_until_the_deadline_and_left_behind_after_it() {
    assert_eq!(join_until(Vec::new(), Instant::now()), (0, 0));
    let (release, gate) = channel::<()>();
    let quick = std::thread::spawn(|| {});
    let stuck = std::thread::spawn(move || {
        let _ = gate.recv_timeout(Duration::from_secs(30));
    });
    let started = Instant::now();
    let limit = Duration::from_millis(200);
    assert_eq!(join_until(vec![quick, stuck], started + limit), (1, 1));
    let took = started.elapsed();
    assert!(took >= limit && took < Duration::from_secs(5), "{took:?}");
    release.send(()).unwrap();
    // One that has ended is joined even when the deadline has passed.
    let done = std::thread::spawn(|| {});
    while !done.is_finished() {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(join_until(vec![done], started), (1, 0));
}

/// The tests that run the stand-in ffmpeg.
#[cfg(unix)]
mod process {
    use ac_output::{AwakeMode, Caffeinate};

    use super::*;
    use crate::output::tests::fake::{FakeFfmpeg, whole};
    use crate::snapshot::KeepAwakeState;

    /// Polls `c`, one tick every 5 ms, until `done` holds for it; at most
    /// 20 s.
    fn poll_until(c: &mut OutputController, done: impl Fn(&OutputController) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(c) {
            assert!(Instant::now() < deadline, "never: {:?}", c.view());
            c.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until no process of `fake` runs, for at most 20 s.
    fn until_gone(fake: &FakeFfmpeg) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while fake.is_running() {
            assert!(Instant::now() < deadline, "the stand-in is left behind");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_running_encoder_is_left_to_finish_and_its_helper_is_joined() {
        let fake = FakeFfmpeg::new("shutdown-running");
        // A recording that takes a while to flush is not cut short.
        fake.set_flush(0.4);
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        // Running, and the start's helper has ended and was let go.
        poll_until(&mut c, |c| {
            *c.state() == OutputState::Running && c.helpers.is_empty()
        });
        let started = Instant::now();
        assert_eq!(c.shutdown(), 1, "the helper that finished the encoder");
        assert!(started.elapsed() >= Duration::from_millis(400));
        assert_eq!(c.state(), &OutputState::Finished);
        assert_eq!(fake.finished(), [1], "ffmpeg ended by itself");
        assert_eq!(c.view().stats.and_then(|s| s.exit_code), Some(0));
        assert!(!fake.is_running());
        // Again, and on drop: there is nothing left to wait for.
        let started = Instant::now();
        assert_eq!(c.shutdown(), 0);
        assert!(started.elapsed() < Duration::from_millis(300));
    }

    #[test]
    fn a_shutdown_says_how_the_recording_ended_as_a_stop_does() {
        // An ffmpeg that could not write the last of its recording exits
        // well without a word: the final state must not read finished.
        let fake = FakeFfmpeg::new("shutdown-cut");
        fake.leave_the_end_out();
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        poll_until(&mut c, |c| {
            *c.state() == OutputState::Running && c.helpers.is_empty()
        });
        assert_eq!(c.shutdown(), 1, "the helper that finished the encoder");
        assert_eq!(
            c.state(),
            &OutputState::Failed("the recording was not finished: its end may be missing".into())
        );
        assert_eq!(fake.finished(), [1], "ffmpeg ended by itself");
        assert_eq!(c.view().stats.and_then(|s| s.exit_code), Some(0));
        assert_eq!(c.view().finish_note, None);

        // An ffmpeg that was sent a signal of its own while the app quit
        // finishes its file and calls its exit a failure.
        let fake = FakeFfmpeg::new("shutdown-whole-badly");
        fake.exit_with(255);
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        poll_until(&mut c, |c| {
            *c.state() == OutputState::Running && c.helpers.is_empty()
        });
        assert_eq!(c.shutdown(), 1, "the helper that finished the encoder");
        assert_eq!(c.state(), &OutputState::Finished);
        assert_eq!(
            c.view().finish_note.as_deref(),
            Some("The recording is complete. As it finished, ffmpeg exited with exit status: 255.")
        );
        let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
        assert_eq!(recorded, whole(1));
    }

    #[test]
    fn a_start_under_way_is_waited_for_and_its_encoder_finished() {
        let fake = FakeFfmpeg::new("shutdown-starting");
        fake.hold_probe(true);
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        assert_eq!(c.state(), &OutputState::Starting);
        // The probe answers while the shutdown already waits.
        let (released, release) = (fake.path("hold-probe"), Duration::from_millis(200));
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(release);
            std::fs::remove_file(released).unwrap();
        });
        assert_eq!(c.shutdown(), 2, "the start's helper, then the finish's");
        releaser.join().unwrap();
        assert_eq!(c.state(), &OutputState::Finished);
        assert_eq!(fake.runs(), 1);
        assert_eq!(fake.finished(), [1], "the encoder was finished, not killed");
        assert!(!fake.is_running());
        let recorded = std::fs::read_to_string(fake.path("show.mp4")).unwrap();
        assert_eq!(recorded, whole(1));
    }

    #[test]
    fn a_start_that_fails_under_the_shutdown_is_reported_unless_the_operator_stopped_it() {
        let fake = FakeFfmpeg::new("shutdown-start-fails");
        fake.set_gone(true);
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        assert_eq!(c.state(), &OutputState::Starting);
        assert_eq!(c.shutdown(), 1, "the start's helper");
        let OutputState::Failed(why) = c.state().clone() else {
            panic!("{:?}", c.state());
        };
        assert!(why.starts_with("ffmpeg not found at "), "{why}");
        // The operator's Stop, given before the shutdown, still stands.
        let mut c = OutputController::new(fake.settings());
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        c.stop().unwrap();
        assert_eq!(c.state(), &OutputState::Stopping);
        assert_eq!(c.shutdown(), 1, "the start's helper");
        assert_eq!(c.state(), &OutputState::Finished);
        assert_eq!(fake.runs(), 0, "no encoder ever ran");
    }

    #[test]
    fn a_helper_that_is_stuck_is_left_behind_at_the_limit() {
        let fake = FakeFfmpeg::new("shutdown-stuck");
        fake.hold_probe(true);
        let caffeinate = Caffeinate::command("/bin/sh", ["-c", "exec sleep 60", "fake-caffeinate"])
            .waiting(std::time::Duration::from_secs(20));
        let mut c =
            OutputController::new(fake.settings()).with_keep_awake(caffeinate, AwakeMode::System);
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        assert!(matches!(c.view().keep_awake, KeepAwakeState::Held(_)));
        // The probe hangs: the shutdown gives its helper up at the limit.
        let limit = Duration::from_millis(300);
        let started = Instant::now();
        assert_eq!(c.shutdown_within(limit), 0, "nothing ended to be joined");
        let took = started.elapsed();
        assert!(took >= limit && took < Duration::from_secs(5), "{took:?}");
        let OutputState::Failed(why) = c.state().clone() else {
            panic!("{:?}", c.state());
        };
        assert_eq!(
            why,
            "the output had not finished 0.3 s after it was told to; \
             the end of the recording may be missing"
        );
        // The machine is let go all the same.
        assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
        // What was given up is not waited for again.
        let started = Instant::now();
        assert_eq!(c.shutdown_within(limit), 0);
        assert!(started.elapsed() < Duration::from_millis(200));
        // The hung probe answers at last and the helper starts its encoder
        // for a controller that has shut down: whether the controller
        // still takes it (and finishes it on drop) or is gone already (and
        // the helper drops it), no ffmpeg is left behind.
        fake.hold_probe(false);
        fake.await_run(1);
        drop(c);
        until_gone(&fake);
    }
}
