//! An encoder that stops by itself: what the session gives as the reason,
//! when it is started again, how long the restarts wait (in engine time,
//! one tick per poll), what cancels them, where the recordings go, and
//! which failures are left alone.
//!
//! The encoder is the stand-in of [`super::fake`], which a test kills run
//! by run. Engine time is driven by hand: [`ticks`] polls without waiting,
//! so a thirty second backoff takes no real time. The stand-in's own
//! doing (starting, dying) takes real time, and is waited for with few
//! polls or none, since every poll is a tick: polled in a tight loop, a
//! young encoder would be thirty engine seconds old within milliseconds.
//!
//! Two things follow for an encoder that ends by itself at once. The poll
//! that finds it started may be the one that acts on its end, so such a
//! session need never be seen `Running`: a test waits for it to have left
//! `Starting`. And the controller's wait for an ended encoder's last words
//! is counted in polls, so a test whose reason depends on that wait polls
//! at a show's rate ([`fail_at_show_rate`]): polled in a tight loop, the
//! two seconds a show gives the log's reader would be over in a fraction
//! of a second, which a busy machine's reader can miss.

use std::time::Instant;

use super::fake::{FakeFfmpeg, Released, cut, whole};
use super::*;
use crate::output::ended::LAST_WORDS;
use crate::output::restart::{ESTABLISHED_AFTER, RECOVERED_AFTER};
use crate::snapshot::{KeepAwakeState, OutputRestart};

/// Ticks per second of the stand-in's settings.
const FPS: u64 = 30;

/// What the stand-in prints when it is killed.
const DIED: &str = "fake ffmpeg died on purpose";

/// Lets `n` ticks of engine time pass.
pub(super) fn ticks(c: &mut OutputController, n: u64) {
    for _ in 0..n {
        c.poll();
    }
}

/// Waits until the session runs, then lets it run for `time` of engine
/// time.
pub(super) fn run_for(c: &mut OutputController, time: Duration) {
    wait_for(c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    ticks(c, time.as_secs() * FPS);
}

/// Waits, without polling, until the running encoder's ffmpeg has exited
/// and its log was read to its end: no engine time passes meanwhile, and
/// the next poll acts on the exit.
pub(super) fn await_last_words(c: &OutputController) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while c.encoder.as_ref().is_some_and(|e| {
        let stats = e.stats();
        stats.ffmpeg_alive || !stats.errors_final
    }) {
        assert!(Instant::now() < deadline, "the encoder does not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Kills run `n`, the running encoder, and has the controller act on it
/// in exactly one tick, with the stand-in's last words as the reason.
pub(super) fn kill_and_notice(c: &mut OutputController, fake: &FakeFfmpeg, n: u32) {
    assert_eq!(c.state(), &OutputState::Running);
    fake.kill_run(n);
    await_last_words(c);
    ticks(c, 1);
    assert!(
        matches!(c.state(), OutputState::Failed(_)),
        "{:?}",
        c.state()
    );
}

/// Polls at a show's rate, a tick every thirtieth of a second, until the
/// session has failed. Returns the most polls that had found the encoder
/// dead before the controller acted on it.
fn fail_at_show_rate(c: &mut OutputController) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut seen_dead = 0;
    while !matches!(c.state(), OutputState::Failed(_)) {
        assert!(Instant::now() < deadline, "{:?}", c.state());
        c.poll();
        seen_dead = seen_dead.max(c.dead_polls);
        std::thread::sleep(Duration::from_millis(1000 / FPS));
    }
    seen_dead
}

/// Lets a recovery go on until its restart number `attempt` waits: the
/// engine time of each wait passes at once, and what the stand-in does
/// in between is waited for.
fn until_attempt(c: &mut OutputController, attempt: u32) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match c.view().restart {
            Some(r) if r.attempt >= attempt && r.retry_in.is_some() => return,
            Some(r) if r.retry_in.is_some() => c.poll(),
            _ => {
                c.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(Instant::now() < deadline, "attempt {attempt} never waits");
    }
}

/// The restart the view shows.
fn restart(c: &OutputController) -> OutputRestart {
    c.view().restart.expect("a restart is under way")
}

#[test]
fn an_encoder_that_dies_mid_show_is_started_again_in_the_next_free_file() {
    let fake = FakeFfmpeg::new("restart");
    std::fs::write(fake.path("show-2.mp4"), b"an older take").unwrap();
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    assert_eq!(c.view().restart, None);
    kill_and_notice(&mut c, &fake, 1);
    // Failed, with the reason, and a restart due in one second.
    assert_eq!(c.state(), &OutputState::Failed(DIED.into()));
    let waiting = OutputRestart {
        attempt: 1,
        error: DIED.into(),
        retry_in: Some(Duration::from_secs(1)),
    };
    assert_eq!(restart(&c), waiting);
    assert_eq!(c.view().keep_awake, KeepAwakeState::HeldByCaller, "live");
    assert_eq!(c.stats_frames(), Some(0), "the dead encoder's stats");
    // Engine time, not real time: 29 ticks later it still waits.
    ticks(&mut c, FPS - 1);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    assert_eq!(restart(&c).retry_in, Some(Duration::from_secs(1) / 30));
    assert_eq!(fake.runs(), 1);
    ticks(&mut c, 1);
    assert_eq!(c.state(), &OutputState::Starting);
    assert_eq!(
        restart(&c),
        OutputRestart {
            retry_in: None,
            ..waiting.clone()
        }
    );
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    // Never over a file that exists: show-2 was taken, so show-3.
    assert_eq!(c.view().record_path, Some(fake.path("show-3.mp4")));
    // The restart stays in the view while the new encoder is young.
    let young = RECOVERED_AFTER.as_secs() * FPS;
    ticks(&mut c, young - 1);
    assert_eq!(restart(&c).attempt, 1);
    assert_eq!(restart(&c).retry_in, None);
    ticks(&mut c, 1);
    assert_eq!(c.view().restart, None, "recovered");
    // A later stop counts from one again.
    kill_and_notice(&mut c, &fake, 2);
    assert_eq!(restart(&c), waiting);
    ticks(&mut c, FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.view().record_path, Some(fake.path("show-4.mp4")));
    c.stop().unwrap();
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(c.view().restart, None);
    // The runs that died left their files cut; the one stopped finished.
    let text = |name: &str| std::fs::read_to_string(fake.path(name)).unwrap();
    assert_eq!(text("show.mp4"), cut(1));
    assert_eq!(text("show-2.mp4"), "an older take");
    assert_eq!(text("show-3.mp4"), cut(2));
    assert_eq!(text("show-4.mp4"), whole(3));
}

#[test]
fn restarts_that_fail_wait_twice_as_long_each_up_to_thirty_seconds() {
    let fake = FakeFfmpeg::new("backoff");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    // Every restarted encoder dies as soon as it is up.
    for n in 2..=8 {
        fake.kill_run(n);
    }
    fake.kill_run(1);
    let mut waits = Vec::new();
    for attempt in 1..=7 {
        let deadline = Instant::now() + Duration::from_secs(20);
        while c.view().restart.is_none_or(|r| r.retry_in.is_none()) {
            assert!(Instant::now() < deadline, "attempt {attempt} never fails");
            c.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        let waiting = restart(&c);
        assert_eq!(waiting.attempt, attempt);
        assert!(matches!(c.state(), OutputState::Failed(_)));
        let wait = waiting.retry_in.unwrap();
        waits.push(wait.as_secs());
        // Not a tick early, and exactly on time.
        ticks(&mut c, wait.as_secs() * FPS - 1);
        assert!(
            matches!(c.state(), OutputState::Failed(_)),
            "attempt {attempt}"
        );
        assert_eq!(fake.runs(), attempt, "attempt {attempt} started early");
        ticks(&mut c, 1);
        assert_eq!(c.state(), &OutputState::Starting, "attempt {attempt}");
        fake.await_run(attempt + 1);
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
    c.shutdown();
}

#[test]
fn ticks_the_engine_skipped_count_towards_the_wait() {
    let fake = FakeFfmpeg::new("skipped");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    kill_and_notice(&mut c, &fake, 1);
    // A tick that comes after 28 skipped ones: 29 of the 30 have passed.
    let frame = ac_media::VideoFrame::new(
        ac_core::SourceId("program".into()),
        0,
        Duration::ZERO,
        64,
        36,
        vec![0u8; 64 * 36 * 4].into(),
    )
    .unwrap();
    c.push(&frame, Vec::new(), Duration::ZERO, 28);
    c.poll();
    assert!(matches!(c.state(), OutputState::Failed(_)));
    assert_eq!(restart(&c).retry_in, Some(Duration::from_secs(1) / 30));
    assert_eq!(c.view().frames_pushed, 0, "nothing to push to");
    c.poll();
    assert_eq!(c.state(), &OutputState::Starting);
    c.shutdown();
}

#[test]
fn the_operators_stop_cancels_a_restart_that_waits() {
    let fake = FakeFfmpeg::new("stop");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    kill_and_notice(&mut c, &fake, 1);
    assert_eq!(restart(&c).attempt, 1);
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    assert_eq!(c.state(), &OutputState::Finished, "the operator ended it");
    assert_eq!(c.view().restart, None);
    assert_eq!(c.stop(), Err(CommandError::OutputIdle));
    // The dead encoder's finish, which reports its failure, arrives
    // after the stop and changes nothing.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !c.helpers.is_empty() && Instant::now() < deadline {
        c.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    // Minutes of engine time later nothing has been started.
    ticks(&mut c, 120 * FPS);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
    assert_eq!(fake.runs(), 1);
    // The output starts again when the operator says so.
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.view().record_path, Some(fake.path("show-2.mp4")));
    c.shutdown();
}

#[test]
fn a_stop_while_a_restart_starts_ends_the_session() {
    let fake = FakeFfmpeg::new("stop-starting");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    kill_and_notice(&mut c, &fake, 1);
    ticks(&mut c, FPS);
    assert_eq!(c.state(), &OutputState::Starting);
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    assert_eq!(c.view().restart, None);
    wait_for(&mut c, |s| *s == OutputState::Finished);
    assert_eq!(c.state(), &OutputState::Finished);
    ticks(&mut c, 120 * FPS);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(fake.runs(), 2, "the restart that was starting, and no more");
}

#[test]
fn a_stop_while_a_restart_starts_wins_when_that_start_fails() {
    let fake = FakeFfmpeg::new("stop-starting-fails");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    // No ffmpeg any more: the restart fails in its start.
    fake.set_gone(true);
    kill_and_notice(&mut c, &fake, 1);
    ticks(&mut c, FPS);
    assert_eq!(c.state(), &OutputState::Starting);
    assert_eq!(restart(&c).retry_in, None, "the restart is being started");
    // The Stop comes before the start has reported: a helper's result is
    // only read by a poll.
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    assert_eq!(c.state(), &OutputState::Stopping);
    assert_eq!(c.view().restart, None);
    wait_for(&mut c, |s| *s != OutputState::Stopping);
    // The start failed, and the operator's Stop stands all the same: the
    // output is stopped, not failed, and nothing is to come.
    assert_eq!(c.state(), &OutputState::Finished, "the operator ended it");
    let view = c.view();
    assert_eq!(view.restart, None);
    assert_eq!(view.keep_awake, KeepAwakeState::Idle);
    assert_eq!(c.stop(), Err(CommandError::OutputIdle));
    // Minutes of engine time later, with ffmpeg back, nothing has been
    // started again.
    fake.set_gone(false);
    ticks(&mut c, 120 * FPS);
    assert_eq!(c.state(), &OutputState::Finished);
    assert_eq!(c.view().restart, None);
    assert_eq!(fake.runs(), 1, "no restart behind the operator's back");
    // The next start is the operator's own, and a restart of it that
    // fails in its start is tried again as before.
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    assert_eq!(c.view().restart, None);
    fake.set_gone(true);
    kill_and_notice(&mut c, &fake, 2);
    ticks(&mut c, FPS);
    assert_eq!(c.state(), &OutputState::Starting);
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    assert_eq!(restart(&c).attempt, 2, "a failed start nobody stopped");
    c.shutdown();
}

#[test]
fn a_start_during_the_wait_starts_at_once_and_afresh() {
    let fake = FakeFfmpeg::new("start-over");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    for n in 2..=3 {
        fake.kill_run(n);
    }
    kill_and_notice(&mut c, &fake, 1);
    // Let the recovery reach its third attempt, then take over.
    until_attempt(&mut c, 3);
    assert_eq!(restart(&c).retry_in, Some(Duration::from_secs(4)));
    assert_eq!(
        c.start(None, Some(fake.path("other.mp4")), None),
        Ok(CommandReply::OutputStarting)
    );
    assert_eq!(c.state(), &OutputState::Starting);
    assert_eq!(c.view().restart, None, "a start of the operator's own");
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.view().record_path, Some(fake.path("other.mp4")));
    fake.await_run(4);
    // It is the operator's start again: dying at once is its failure,
    // not something to retry.
    kill_and_notice(&mut c, &fake, 4);
    assert_eq!(c.view().restart, None);
    ticks(&mut c, 120 * FPS);
    assert_eq!(fake.runs(), 4);
}

#[test]
fn a_start_of_the_operators_own_that_fails_at_once_is_not_retried() {
    let fake = FakeFfmpeg::new("own-start");
    let mut c = OutputController::new(fake.settings());
    // ffmpeg exits as soon as it is up: the tick that finds the encoder
    // started may find it ended as well, with all it had to say.
    fake.kill_run(1);
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s != OutputState::Starting);
    if c.state() == &OutputState::Running {
        kill_and_notice(&mut c, &fake, 1);
    }
    assert_eq!(c.state(), &OutputState::Failed(DIED.into()));
    assert_eq!(c.view().restart, None);
    ticks(&mut c, 120 * FPS);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    assert_eq!(c.view().keep_awake, KeepAwakeState::Idle);
    assert_eq!(fake.runs(), 1, "no loop behind the operator's back");
    assert_eq!(c.stop(), Err(CommandError::OutputIdle));
    // It ran, but not for long enough to count as a show under way: one
    // tick short of it when its end is acted on.
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    ticks(&mut c, ESTABLISHED_AFTER.as_secs() * FPS - 2);
    kill_and_notice(&mut c, &fake, 2);
    assert_eq!(c.view().restart, None);
    ticks(&mut c, 120 * FPS);
    assert_eq!(fake.runs(), 2);
    // One tick more, and it is a show to keep going.
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    ticks(&mut c, ESTABLISHED_AFTER.as_secs() * FPS - 1);
    kill_and_notice(&mut c, &fake, 3);
    assert_eq!(restart(&c).attempt, 1);
    assert_eq!(c.stop(), Ok(CommandReply::OutputStopping));
    // No ffmpeg at all: the start itself fails, once.
    fake.set_gone(true);
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    let OutputState::Failed(why) = c.state().clone() else {
        panic!("{:?}", c.state());
    };
    assert!(why.starts_with("ffmpeg not found at "), "{why}");
    assert_eq!(c.view().restart, None);
    ticks(&mut c, 120 * FPS);
    assert_eq!(c.state(), &OutputState::Failed(why));
}

/// What ffmpeg 9.1 ends on when a queue length stands before an input,
/// as the encoder's log settings tag it: the cause, and what came of it.
const REFUSAL: &str = "[error] Option thread_queue_size (set the maximum number of queued \
    packets per stream on the muxer) cannot be applied to input url pipe:0 -- you are trying \
    to apply an input option to an output file or vice versa. Move this option before the \
    file it belongs to.\n\
    [error] Error parsing options for input file pipe:0.\n\
    [fatal] Error opening input files: Invalid argument\n";

/// [`REFUSAL`] as the reason of a failed session: the cause first.
const REFUSED: &str = "Option thread_queue_size (set the maximum number of queued packets \
    per stream on the muxer) cannot be applied to input url pipe:0 -- you are trying to \
    apply an input option to an output file or vice versa. Move this option before the \
    file it belongs to. / Error parsing options for input file pipe:0. / Error opening \
    input files: Invalid argument";

#[test]
fn an_encoder_that_ends_is_reported_with_all_it_wrote_the_cause_first() {
    let fake = FakeFfmpeg::new("refused");
    fake.refuse(REFUSAL);
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    // Polled all the while: the controller itself waits for the lines.
    fail_at_show_rate(&mut c);
    // The last line alone ("Error opening input files: Invalid argument")
    // would not say what was wrong.
    assert_eq!(c.state(), &OutputState::Failed(REFUSED.into()));
    // It never ran, so it is not started again: it would end the same way.
    assert_eq!(c.view().restart, None);
    ticks(&mut c, 120 * FPS);
    assert_eq!(fake.runs(), 1);
    // Nothing was recorded, and the name the encoder took is free again.
    wait_for(&mut c, |_| !fake.path("show.mp4").exists());
    assert!(!fake.path("show.mp4").exists());
    c.shutdown();
}

#[test]
fn an_encoder_that_ends_without_a_word_is_reported_by_how_it_ended() {
    let fake = FakeFfmpeg::new("silent");
    let mut c = OutputController::new(fake.settings());
    // By itself, with a status.
    fake.refuse("");
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    let status = "ffmpeg exited with status 234 without saying why";
    assert_eq!(c.state(), &OutputState::Failed(status.into()));
    // Killed, as when the system takes back its memory: no status.
    fake.crash();
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    assert_eq!(c.state(), &OutputState::Starting);
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    let killed = "ffmpeg was killed or crashed";
    assert_eq!(c.state(), &OutputState::Failed(killed.into()));
    // Killed in the middle of something it complained of: that it was
    // killed comes first, since the complaint need not be why.
    fake.crash_saying("[rtmp @ 0x1] [error] the ingest hung up\n[error] and more\n");
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    assert_eq!(c.state(), &OutputState::Starting);
    fail_at_show_rate(&mut c);
    let busy = "ffmpeg was killed or crashed; its last errors: and more";
    assert_eq!(c.state(), &OutputState::Failed(busy.into()));
    assert_eq!(fake.runs(), 3);
    c.shutdown();
}

#[test]
fn a_key_that_is_an_everyday_word_leaves_the_engines_own_words_whole() {
    // The reason of a failed session, and of its restart, is the
    // engine's own words around what ffmpeg wrote. The key's filter
    // hides a key wherever it occurs: it is for ffmpeg's words alone.
    for key in ["ffmpeg", "status", "killed"] {
        let fake = FakeFfmpeg::new(&format!("word-{key}"));
        let mut c = OutputController::new(fake.settings());
        let url = format!("rtmp://127.0.0.1:9/live/{key}");
        let start = |c: &mut OutputController| {
            let record = Some(fake.path("show.mp4"));
            c.start(Some(url.clone()), record, None).unwrap();
        };
        // An encoder that ends by itself in mid-show, without a word.
        start(&mut c);
        run_for(&mut c, ESTABLISHED_AFTER);
        fake.end_run(1);
        await_last_words(&c);
        ticks(&mut c, 1);
        let status = "ffmpeg exited with status 255 without saying why";
        assert_eq!(c.state(), &OutputState::Failed(status.into()), "{key}");
        assert_eq!(restart(&c).error, status, "{key}");
        c.stop().unwrap();
        // One that is killed as soon as it is up.
        fake.crash();
        start(&mut c);
        wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
        let killed = "ffmpeg was killed or crashed";
        assert_eq!(c.state(), &OutputState::Failed(killed.into()), "{key}");
        // And one killed in the middle of a complaint that holds the
        // key: there it is struck, and nowhere else.
        fake.crash_saying(&format!("[error] the ingest refused {key}\n"));
        start(&mut c);
        fail_at_show_rate(&mut c);
        let busy = "ffmpeg was killed or crashed; its last errors: the ingest refused <redacted>";
        assert_eq!(c.state(), &OutputState::Failed(busy.into()), "{key}");
        c.shutdown();
    }
}

#[test]
fn last_words_that_come_after_the_exit_are_waited_for() {
    let fake = FakeFfmpeg::new("late");
    fake.say_late(REFUSAL);
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    // Polled at a show's rate, since the wait is counted in polls: the
    // run is long gone when its lines come, 0.3 s later.
    let seen_dead = fail_at_show_rate(&mut c);
    assert_eq!(c.state(), &OutputState::Failed(REFUSED.into()));
    // The end of its log ended the wait, not the limit.
    assert!(seen_dead < c.ticks_in(LAST_WORDS), "{seen_dead}");
    assert_eq!(c.view().restart, None);
    c.shutdown();
}

#[test]
fn a_log_that_never_ends_is_waited_for_no_longer_than_the_limit() {
    let fake = FakeFfmpeg::new("held");
    fake.hold_stderr();
    let mut c = OutputController::new(fake.settings());
    // Goes before the controller, whatever the test comes to.
    let _released = Released(&fake);
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    // The exit is waited for without polling, so that the polls which
    // find the run dead can be counted.
    let deadline = Instant::now() + Duration::from_secs(20);
    while c.encoder.as_ref().is_some_and(|e| e.stats().ffmpeg_alive) {
        assert!(Instant::now() < deadline, "the stand-in does not end");
        std::thread::sleep(Duration::from_millis(5));
    }
    let limit = c.ticks_in(LAST_WORDS);
    assert_eq!(limit, 2 * FPS);
    // For as many polls as the limit it stays as it is: its log has not
    // ended, and what it wrote as it ended may be on its way.
    let seen = c.dead_polls;
    ticks(&mut c, limit - seen);
    assert_eq!(c.dead_polls, limit);
    assert_eq!(c.state(), &OutputState::Running);
    // The next poll takes what was read, which is nothing.
    ticks(&mut c, 1);
    let status = "ffmpeg exited with status 234 without saying why";
    assert_eq!(c.state(), &OutputState::Failed(status.into()));
    // The log ends, and the encoder's finish with it.
    fake.release();
    // The next encoder's polls are counted anew: it gets the whole wait.
    assert_eq!(c.dead_polls, limit + 1);
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    assert_eq!(c.dead_polls, 0);
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    assert_eq!(c.state(), &OutputState::Failed(status.into()));
    assert_eq!(c.dead_polls, limit + 1);
    assert_eq!(fake.runs(), 2);
    fake.release();
    c.shutdown();
}

#[test]
fn a_restart_that_cannot_start_is_tried_again_until_it_can() {
    let fake = FakeFfmpeg::new("cannot-start");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    fake.set_gone(true);
    kill_and_notice(&mut c, &fake, 1);
    for attempt in 2..=4 {
        // The wait passes, the start fails, and the next wait begins.
        let wait = restart(&c).retry_in.unwrap();
        ticks(&mut c, wait.as_secs() * FPS);
        assert_eq!(c.state(), &OutputState::Starting);
        wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
        let failed = restart(&c);
        assert_eq!(failed.attempt, attempt);
        assert!(
            failed.error.starts_with("ffmpeg not found at "),
            "{failed:?}"
        );
        assert_eq!(c.state(), &OutputState::Failed(failed.error.clone()));
        assert_eq!(
            failed.retry_in,
            Some(Duration::from_secs(1 << (attempt - 1)))
        );
    }
    assert_eq!(fake.runs(), 1);
    fake.set_gone(false);
    ticks(&mut c, 8 * FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    assert_eq!(restart(&c).attempt, 4);
    assert_eq!(c.view().record_path, Some(fake.path("show-2.mp4")));
    c.shutdown();
}

#[test]
fn a_restart_streams_on_when_the_recording_can_no_longer_be_made() {
    let fake = FakeFfmpeg::new("drive-gone");
    let mut c = OutputController::new(fake.settings());
    let url = "rtmp://127.0.0.1:9/live/secret".to_owned();
    c.start(Some(url), Some(fake.path("drive/show.mp4")), None)
        .unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    assert_eq!(c.view().record_path, Some(fake.path("drive/show.mp4")));
    // The drive goes: where its folder was, nothing can be made.
    std::fs::remove_dir_all(fake.path("drive")).unwrap();
    std::fs::write(fake.path("drive"), b"not a folder").unwrap();
    kill_and_notice(&mut c, &fake, 1);
    ticks(&mut c, FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    let view = c.view();
    assert_eq!(view.state, OutputState::Running, "the stream is back");
    assert_eq!(view.record_path, None);
    let why = view.recording_failed.expect("the view says why");
    assert!(why.starts_with("cannot create the folder "), "{why}");
    assert!(view.rtmp_url.is_some_and(|u| !u.contains("secret")));
    // The drive is back: the next restart records again.
    std::fs::remove_file(fake.path("drive")).unwrap();
    kill_and_notice(&mut c, &fake, 2);
    assert_eq!(restart(&c).attempt, 2);
    ticks(&mut c, 2 * FPS);
    wait_for(&mut c, |s| *s == OutputState::Running);
    let view = c.view();
    assert_eq!(view.record_path, Some(fake.path("drive/show.mp4")));
    assert_eq!(view.recording_failed, None);
    c.shutdown();
}

#[test]
fn shutting_down_during_a_wait_starts_nothing() {
    let fake = FakeFfmpeg::new("shutdown");
    let mut c = OutputController::new(fake.settings());
    c.start(None, Some(fake.path("show.mp4")), None).unwrap();
    run_for(&mut c, ESTABLISHED_AFTER);
    kill_and_notice(&mut c, &fake, 1);
    c.shutdown();
    assert_eq!(c.view().restart, None);
    assert!(matches!(c.state(), OutputState::Failed(_)));
    ticks(&mut c, 120 * FPS);
    assert_eq!(fake.runs(), 1);
}
