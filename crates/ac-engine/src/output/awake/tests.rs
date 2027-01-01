//! Unit tests for the session's keep-awake hold: when it is taken and
//! released, what the view says without one, and how a hold that is lost
//! in the middle of a session comes back.
//!
//! The tests of a running `caffeinate` use a stand-in, a `/bin/sh` script,
//! so they run on Unix only. Engine time is the tick each call is given,
//! so the waits between attempts are exact; only a stand-in's own exit is
//! waited for in real time, with the tick held still meanwhile.

use std::time::{Duration, Instant};

use super::*;
use crate::config::OutputSettings;

/// Ticks to the second in the tests that count them.
const FPS: u32 = 30;

/// Long enough for another test's start of a program on a busy machine.
#[cfg(unix)]
const AMPLE: Duration = Duration::from_secs(20);

/// Settings whose ffmpeg does not exist, so a session fails to start.
fn settings() -> OutputSettings {
    OutputSettings {
        width: 64,
        height: 36,
        ffmpeg: "/nonexistent/ffmpeg-for-ac-engine-tests".into(),
        ..OutputSettings::default()
    }
}

/// A unique recording path that is never written.
fn path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("ac-engine-awake-{}-{name}.mp4", std::process::id()))
}

/// Polls `c` until its session is no longer live, for at most 20 s.
fn until_over(c: &mut OutputController) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while c.live() && Instant::now() < deadline {
        c.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!c.live(), "{:?}", c.state());
}

#[test]
fn a_bare_controller_leaves_the_hold_to_its_caller() {
    let mut c = OutputController::new(settings());
    assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
    c.start(None, Some(path("bare")), None).unwrap();
    assert_eq!(c.view().keep_awake, KeepAwakeState::HeldByCaller);
    until_over(&mut c);
    assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
}

#[test]
fn without_caffeinate_a_session_runs_and_says_why() {
    let mut c = OutputController::new(settings())
        .with_keep_awake(Caffeinate::Unsupported, AwakeMode::System);
    c.start(None, Some(path("unsupported")), None).unwrap();
    assert_eq!(c.state(), &OutputState::Starting);
    assert!(
        matches!(&c.view().keep_awake, KeepAwakeState::NotHeld(why) if why.contains("macOS")),
        "{:?}",
        c.view().keep_awake
    );
    let missing = Caffeinate::program("/nonexistent/caffeinate-for-ac-engine-tests");
    let mut c = OutputController::new(settings()).with_keep_awake(missing, AwakeMode::System);
    c.start(None, Some(path("missing")), None).unwrap();
    assert!(
        matches!(&c.view().keep_awake, KeepAwakeState::NotHeld(why) if why.contains("cannot start")),
        "{:?}",
        c.view().keep_awake
    );
    until_over(&mut c);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
}

#[test]
fn nothing_is_tried_again_where_there_is_nothing_to_start() {
    // No `caffeinate` on this platform, and a hold that is the caller's:
    // however long the session lasts, the view stays as it is.
    for (caffeinate, want) in [
        (
            Caffeinate::Unsupported,
            KeepAwakeState::NotHeld("caffeinate exists only on macOS".into()),
        ),
        (Caffeinate::Off, KeepAwakeState::HeldByCaller),
    ] {
        let mut awake = SessionAwake::new(caffeinate, AwakeMode::System, FPS);
        awake.hold(0);
        assert_eq!(awake.state(), want);
        for now in [0, 1, 30, 100_000] {
            awake.check(true, now);
            assert_eq!(awake.state(), want);
        }
        assert_eq!(awake.due, None);
        awake.check(false, 100_001);
        assert_eq!(awake.state(), KeepAwakeState::Idle);
    }
}

/// The tests that run a stand-in `caffeinate`.
#[cfg(unix)]
mod process {
    use std::path::{Path, PathBuf};

    use ac_proc::Guarded;

    use super::*;
    use crate::output::tests::fake::FakeFfmpeg;

    /// A stand-in that runs `script` in `sh`.
    fn stand_in(script: &str) -> Caffeinate {
        // Other tests of this program start programs too, and a busy
        // machine takes its time over each: these holds wait for them.
        Caffeinate::command("/bin/sh", ["-c", script, "fake-caffeinate"]).waiting(AMPLE)
    }

    /// A stand-in that counts its runs in the file `runs`, exits with 7 in
    /// each of the first `deaths` and sleeps in the ones after.
    fn dies(runs: &Path, deaths: u32) -> Caffeinate {
        let runs = runs.display();
        stand_in(&format!(
            "n=$(($(cat '{runs}' 2>/dev/null || echo 0) + 1)); echo $n > '{runs}'; \
             [ $n -le {deaths} ] && exit 7; exec sleep 60"
        ))
    }

    /// A fresh path for a stand-in's count of runs.
    fn runs_file(name: &str) -> PathBuf {
        let file = std::env::temp_dir().join(format!(
            "ac-engine-awake-{}-{name}.runs",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&file);
        file
    }

    /// The runs counted in `file` so far.
    fn runs(file: &Path) -> u32 {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0)
    }

    /// Waits until `file` counts `n` runs, for at most 10 s: a stand-in
    /// writes its count a moment after it was started.
    fn await_runs(file: &Path, n: u32) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while runs(file) < n {
            assert!(Instant::now() < deadline, "run {n} never started");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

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

    /// True while process `pid` exists, a zombie included.
    fn exists(pid: u32) -> bool {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .finish()
            .is_ok_and(|s| s.success())
    }

    /// Kills process `pid`, as something outside the app would.
    fn kill(pid: u32) {
        let killed = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .finish()
            .unwrap();
        assert!(killed.success(), "cannot kill {pid}");
    }

    /// The process id the view says is held.
    fn held(c: &OutputController) -> u32 {
        match c.view().keep_awake {
            KeepAwakeState::Held(pid) => pid,
            other => panic!("not held: {other:?}"),
        }
    }

    /// The process id `awake` says is held.
    fn holding(awake: &SessionAwake) -> u32 {
        match awake.state() {
            KeepAwakeState::Held(pid) => pid,
            other => panic!("not held: {other:?}"),
        }
    }

    /// Checks `awake` at tick `now`, again and again while real time
    /// passes, until `done` holds for its state; at most 10 s.
    fn check_until(awake: &mut SessionAwake, now: u64, done: impl Fn(&KeepAwakeState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            awake.check(true, now);
            if done(&awake.state()) {
                return;
            }
            assert!(Instant::now() < deadline, "never: {:?}", awake.state());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_hold_starts_with_the_session_and_ends_with_it() {
        let mut c = OutputController::new(settings())
            .with_keep_awake(stand_in("exec sleep 60"), AwakeMode::System);
        c.start(None, Some(path("session")), None).unwrap();
        let pid = held(&c);
        assert!(exists(pid));
        // ffmpeg is missing: the session fails, and the hold goes with it.
        until_over(&mut c);
        assert!(matches!(c.state(), OutputState::Failed(_)));
        assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
        assert!(!exists(pid), "{pid} is left behind");
        // The next session takes a new hold.
        c.start(None, Some(path("again")), None).unwrap();
        let again = held(&c);
        assert!(exists(again));
        c.shutdown();
        assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
        assert!(!exists(again), "{again} is left behind");
    }

    #[test]
    fn the_hold_lasts_until_the_recording_is_final() {
        use crate::output::{Event, tests::stats};
        // A session whose encoder is finishing: ffmpeg flushes the
        // recording until the helper reports the finish.
        let mut c = OutputController::new(settings())
            .with_keep_awake(stand_in("exec sleep 60"), AwakeMode::System);
        c.awake.hold(c.ticks);
        c.state = OutputState::Stopping;
        let pid = held(&c);
        for _ in 0..3 {
            c.poll();
            assert_eq!(c.view().keep_awake, KeepAwakeState::Held(pid));
        }
        assert!(exists(pid), "{pid} ended before the recording was final");
        let finished = Event::Finished {
            session: c.session,
            result: Ok(stats(9)),
            before: Box::new(stats(9)),
        };
        c.sender.send(finished).unwrap();
        c.poll();
        assert_eq!(c.state(), &OutputState::Finished);
        assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
        assert!(!exists(pid), "{pid} is left behind");
    }

    #[test]
    fn a_caffeinate_that_ends_is_reaped_and_started_again_at_once() {
        let file = runs_file("ends-once");
        let mut awake = SessionAwake::new(dies(&file, 1), AwakeMode::System, FPS);
        awake.hold(100);
        let first = holding(&awake);
        // The check that finds the first one gone starts the next: the view
        // goes from one to the other without a tick of engine time.
        check_until(&mut awake, 100, |s| *s != KeepAwakeState::Held(first));
        let second = holding(&awake);
        assert!(!exists(first), "{first} is not reaped");
        assert!(exists(second));
        await_runs(&file, 2);
        // The new one lasts; nothing more is started while it does.
        for now in [101, 130, 100 + 60 * u64::from(FPS)] {
            awake.check(true, now);
            assert_eq!(awake.state(), KeepAwakeState::Held(second));
        }
        assert_eq!(runs(&file), 2);
        // The session's end releases it, and nothing is taken after that.
        awake.check(false, 10_000);
        assert_eq!(awake.state(), KeepAwakeState::Idle);
        assert!(!exists(second), "{second} is left behind");
        awake.check(false, 20_000);
        assert_eq!(runs(&file), 2);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_caffeinate_that_keeps_ending_is_tried_after_longer_and_longer_waits() {
        let file = runs_file("keeps-ending");
        let mut awake = SessionAwake::new(dies(&file, u32::MAX), AwakeMode::System, FPS);
        let not_held = |s: &KeepAwakeState| matches!(s, KeepAwakeState::NotHeld(_));
        let second = u64::from(FPS);
        awake.hold(0);
        // The first loss is made good at once; the new one ends too, and
        // from then on each attempt waits: 1 s, 2 s, 4 s of engine time.
        check_until(&mut awake, 0, not_held);
        assert_eq!(
            awake.state(),
            KeepAwakeState::NotHeld("caffeinate exited with exit status: 7".into())
        );
        assert_eq!(runs(&file), 2);
        let mut now = 0;
        for (attempt, wait) in [(3, second), (4, 2 * second), (5, 4 * second)] {
            // Not a tick before its time, however often it is checked.
            for _ in 0..3 {
                awake.check(true, now + wait - 1);
                assert!(not_held(&awake.state()), "{:?}", awake.state());
            }
            assert_eq!(runs(&file), attempt - 1);
            now += wait;
            awake.check(true, now);
            let pid = holding(&awake);
            check_until(&mut awake, now, not_held);
            assert!(!exists(pid), "{pid} is not reaped");
            assert_eq!(runs(&file), attempt, "one start for each attempt");
        }
        // The waits stop at thirty seconds, and they end with the session.
        awake.failures = 40;
        awake.lost("caffeinate exited again".into(), now, false);
        assert_eq!(awake.due, Some(now + 30 * second));
        awake.check(false, now + 1);
        assert_eq!(awake.state(), KeepAwakeState::Idle);
        awake.check(true, now + 31 * second);
        assert_eq!(awake.state(), KeepAwakeState::Idle);
        assert_eq!(runs(&file), 5);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_hold_that_lasted_five_seconds_is_made_good_at_once_again() {
        let file = runs_file("lasted");
        let mut awake = SessionAwake::new(dies(&file, 2), AwakeMode::System, FPS);
        let second = u64::from(FPS);
        awake.hold(0);
        // Two that end at once: the third start waits a second, and lasts.
        check_until(&mut awake, 0, |s| matches!(s, KeepAwakeState::NotHeld(_)));
        awake.check(true, second);
        let third = holding(&awake);
        await_runs(&file, 3);
        // Killed a tick short of five seconds old, it counts as one more
        // that did not last: the next start waits two seconds.
        let young = second + 5 * second - 1;
        awake.check(true, young);
        assert_eq!(awake.failures, 2);
        kill(third);
        check_until(&mut awake, young, |s| {
            matches!(s, KeepAwakeState::NotHeld(_))
        });
        assert!(
            matches!(&awake.state(), KeepAwakeState::NotHeld(why) if why.contains("signal")),
            "{:?}",
            awake.state()
        );
        awake.check(true, young + 2 * second - 1);
        assert!(matches!(awake.state(), KeepAwakeState::NotHeld(_)));
        awake.check(true, young + 2 * second);
        let fourth = holding(&awake);
        await_runs(&file, 4);
        // Five seconds old, the count is over: killed now, it is replaced
        // by the check that finds it gone.
        let old = young + 2 * second + 5 * second;
        awake.check(true, old);
        assert_eq!(awake.failures, 0);
        kill(fourth);
        check_until(&mut awake, old, |s| *s != KeepAwakeState::Held(fourth));
        let fifth = holding(&awake);
        assert!(!exists(fourth), "{fourth} is not reaped");
        assert!(exists(fifth));
        await_runs(&file, 5);
        awake.release();
        assert!(!exists(fifth), "{fifth} is left behind");
        assert_eq!(runs(&file), 5);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_hold_that_waited_for_another_start_is_not_tried_again_at_the_next_poll() {
        // This stand-in waits a tenth of a second for its turn, as the
        // system's `caffeinate` waits its twentieth.
        let wait = Duration::from_millis(100);
        let caffeinate = stand_in("exec sleep 60").waiting(wait);
        let mut awake = SessionAwake::new(caffeinate, AwakeMode::System, FPS);
        let second = u64::from(FPS);
        // Another program's start is under way for as long as the closure
        // runs: the hold waits its tenth of a second and is not taken.
        // Every start of this test program waits as long. That is why
        // each of its stand-ins waits twenty seconds for a turn
        // (`stand_in`, `later`): one with the hold's own twentieth of a
        // second would fail beside this test now and then.
        let (busy, took) = ac_proc::alone("/opt/tools/slow starter", AMPLE, || {
            let asked = Instant::now();
            awake.hold(0);
            (awake.state(), asked.elapsed())
        })
        .expect("the turn");
        assert!(took >= wait, "it waited for its turn: {took:?}");
        assert!(took < AMPLE / 2, "and no longer than it may: {took:?}");
        let KeepAwakeState::NotHeld(why) = &busy else {
            panic!("{busy:?}");
        };
        assert!(
            why.contains(
                "the start of another program (\"/opt/tools/slow starter\") has not finished"
            ),
            "{why}"
        );
        // No attempt at the next poll, which would only wait again: the
        // next is due a second later. (The other start is over by now, so
        // an attempt would take the hold and change the view.)
        assert_eq!(awake.due, Some(second));
        for now in [0, 1, second - 1] {
            awake.check(true, now);
            assert_eq!(awake.state(), busy, "at tick {now}");
        }
        // Then it is tried again, and taken once no start of another
        // test's is in its way for a tenth of a second.
        let mut now = second;
        let deadline = Instant::now() + AMPLE;
        loop {
            awake.check(true, now);
            assert_ne!(awake.state(), busy, "an attempt was made at tick {now}");
            if matches!(awake.state(), KeepAwakeState::Held(_)) {
                break;
            }
            assert!(Instant::now() < deadline, "{:?}", awake.state());
            // Past any wait between two attempts.
            now += 60 * second;
        }
        let pid = holding(&awake);
        awake.release();
        assert!(!exists(pid), "{pid} is left behind");
    }

    #[test]
    fn a_caffeinate_that_cannot_start_is_tried_again_until_it_can() {
        // The program is a link that does not exist yet.
        let link =
            std::env::temp_dir().join(format!("ac-engine-awake-{}-later", std::process::id()));
        let _ = std::fs::remove_file(&link);
        let later =
            Caffeinate::command(&link, ["-c", "exec sleep 60", "fake-caffeinate"]).waiting(AMPLE);
        let mut awake = SessionAwake::new(later, AwakeMode::System, FPS);
        let cannot = |awake: &SessionAwake| matches!(awake.state(), KeepAwakeState::NotHeld(why) if why.contains("cannot start"));
        awake.hold(0);
        assert!(cannot(&awake), "{:?}", awake.state());
        // Tried once more at the next check, then after a second.
        assert_eq!(awake.due, Some(0));
        awake.check(true, 0);
        assert!(cannot(&awake), "{:?}", awake.state());
        assert_eq!(awake.due, Some(u64::from(FPS)));
        // The program appears, but its time has not come.
        std::os::unix::fs::symlink("/bin/sh", &link).unwrap();
        awake.check(true, u64::from(FPS) - 1);
        assert!(cannot(&awake), "{:?}", awake.state());
        awake.check(true, u64::from(FPS));
        let pid = holding(&awake);
        assert!(exists(pid));
        awake.release();
        assert!(!exists(pid), "{pid} is left behind");
        std::fs::remove_file(&link).unwrap();
    }

    #[test]
    fn a_running_session_gets_its_hold_back_and_gives_it_up_at_its_end() {
        let fake = FakeFfmpeg::new("awake");
        let mut c = OutputController::new(fake.settings())
            .with_keep_awake(stand_in("exec sleep 60"), AwakeMode::System);
        c.start(None, Some(fake.path("show.mp4")), None).unwrap();
        let first = held(&c);
        poll_until(&mut c, |c| *c.state() == OutputState::Running);
        assert_eq!(held(&c), first);
        // Something kills caffeinate in the middle of the show.
        kill(first);
        poll_until(&mut c, |c| {
            c.view().keep_awake != KeepAwakeState::Held(first)
        });
        let second = held(&c);
        assert!(!exists(first), "{first} is not reaped");
        assert!(exists(second));
        assert_eq!(c.state(), &OutputState::Running, "the output is untouched");
        c.stop().unwrap();
        poll_until(&mut c, |c| *c.state() == OutputState::Finished);
        assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
        assert!(!exists(second), "{second} is left behind");
    }

    #[test]
    fn dropping_the_controller_ends_the_hold() {
        let mut c = OutputController::new(settings())
            .with_keep_awake(stand_in("exec sleep 60"), AwakeMode::System);
        c.start(None, Some(path("drop")), None).unwrap();
        let pid = held(&c);
        drop(c);
        assert!(!exists(pid), "{pid} is left behind");
    }
}
