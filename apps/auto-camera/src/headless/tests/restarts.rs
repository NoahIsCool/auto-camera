//! An output that stops by itself in the middle of a headless run: the run
//! waits while the engine starts it again and counts the restarts, and
//! fails only on an output that failed for good or that is still down when
//! its time is up. The snapshots are made by hand, so no encoder has to
//! die for these.
//!
//! The run looks at a snapshot every 20 ms of real time and lasts as long
//! as it is told, whatever it sees. A script of several snapshots
//! therefore needs time for as many looks, and a look takes as long as
//! the machine's sleeps do: on a hosted macOS runner under load, four
//! looks took 300 ms. A test whose run must see its whole script gives it
//! [`PER_LOOK`] a snapshot and checks that it did ([`run_through`]).

use super::*;
use ac_engine::OutputRestart;

/// A running snapshot whose output is in `state`, with the restart of
/// attempt `attempt` after `error` under way (`None`: no restart).
fn output(state: OutputState, restart: Option<(u32, &str)>) -> Arc<EngineSnapshot> {
    let mut snap = (*preparing_snapshot()).clone();
    snap.output = OutputView {
        // A restart that waits says how long; one that runs does not.
        restart: restart.map(|(attempt, error)| OutputRestart {
            attempt,
            error: error.to_owned(),
            retry_in: matches!(state, OutputState::Failed(_)).then_some(Duration::from_secs(1)),
        }),
        state,
        ..OutputView::default()
    };
    Arc::new(snap)
}

/// An output that failed with `why`.
fn failed(why: &str) -> OutputState {
    OutputState::Failed(why.to_owned())
}

/// Time a run gets for each snapshot of a script it must see whole: twenty
/// times the interval between two looks, and five times the slowest look
/// seen on a hosted runner.
const PER_LOOK: Duration = Duration::from_millis(400);

/// A phase 5 of `seconds` over `script`, one snapshot a look and the last
/// one from then on; returns how it ended, what was sampled, and how
/// often it looked.
fn looks_over(
    script: &[Arc<EngineSnapshot>],
    seconds: f64,
) -> (Result<(), String>, Sampler, usize) {
    let mut sampler = Sampler::default();
    let mut looks = 0;
    let next = || {
        let snap = script[looks.min(script.len() - 1)].clone();
        looks += 1;
        snap
    };
    let ended = run_for(next, &mut sampler, seconds, &QuitSignal::new());
    (ended, sampler, looks)
}

/// A phase 5 of `seconds` over `script`, however much of it the run sees
/// in that time; returns how it ended and what was sampled.
fn run_over(script: &[Arc<EngineSnapshot>], seconds: f64) -> (Result<(), String>, Sampler) {
    let (ended, sampler, _) = looks_over(script, seconds);
    (ended, sampler)
}

/// A phase 5 over all of `script`, with [`PER_LOOK`] for each of its
/// snapshots; returns how it ended and what was sampled. A run that did
/// not get to the last snapshot in that time is the machine's doing, and
/// is told as that.
fn run_through(script: &[Arc<EngineSnapshot>]) -> (Result<(), String>, Sampler) {
    let seconds = PER_LOOK.as_secs_f64() * script.len() as f64;
    let (ended, sampler, looks) = looks_over(script, seconds);
    assert!(
        looks >= script.len(),
        "the run saw {looks} of {} snapshots in {seconds} s and ended with {ended:?}: it ended \
         early, or this machine is too slow for the test",
        script.len()
    );
    (ended, sampler)
}

#[test]
fn the_sampler_counts_every_restart_once() {
    let mut sampler = Sampler::default();
    let mut record = |state, restart| {
        sampler.record(&output(state, restart));
        (sampler.restarts, sampler.restart_error.clone())
    };
    assert_eq!(record(OutputState::Running, None), (0, None));
    // The encoder died: the engine waits, starts it again, and it runs.
    let died = Some("ffmpeg exited".to_owned());
    let first = Some((1, "ffmpeg exited"));
    assert_eq!(record(failed("ffmpeg exited"), first), (1, died.clone()));
    assert_eq!(record(failed("ffmpeg exited"), first), (1, died.clone()));
    assert_eq!(record(OutputState::Starting, first), (1, died.clone()));
    // That start failed: one more attempt, with its own reason.
    let gone = Some("the disk is gone".to_owned());
    let second = Some((2, "the disk is gone"));
    assert_eq!(
        record(failed("the disk is gone"), second),
        (2, gone.clone())
    );
    assert_eq!(record(OutputState::Running, second), (2, gone.clone()));
    // Recovered: the count stays, and the next recovery starts from one.
    assert_eq!(record(OutputState::Running, None), (2, gone.clone()));
    assert_eq!(record(failed("ffmpeg exited"), first), (3, died.clone()));
    // Two attempts between two looks are two restarts.
    let third = Some((3, "ffmpeg exited"));
    assert_eq!(record(failed("ffmpeg exited"), third), (5, died.clone()));
    // A snapshot after shutdown is not sampled.
    let mut stopped = (*output(failed("late"), Some((9, "late")))).clone();
    stopped.running = false;
    sampler.record(&Arc::new(stopped));
    assert_eq!((sampler.restarts, sampler.restart_error), (5, died));
}

#[test]
fn a_run_waits_while_the_engine_starts_the_output_again() {
    let again = Some((1, "ffmpeg exited"));
    let script = [
        output(OutputState::Running, None),
        output(failed("ffmpeg exited"), again),
        output(failed("ffmpeg exited"), again),
        output(OutputState::Starting, again),
        output(OutputState::Running, again),
    ];
    let (ended, sampler) = run_through(&script);
    assert_eq!(ended, Ok(()));
    assert_eq!(sampler.restarts, 1);
    assert_eq!(sampler.restart_error.as_deref(), Some("ffmpeg exited"));
    // A run without an output, or with one that just runs, is as before.
    for state in [OutputState::Idle, OutputState::Running] {
        let (ended, sampler) = run_over(&[output(state, None)], 0.1);
        assert_eq!((ended, sampler.restarts), (Ok(()), 0));
    }
    // No time at all is no look at all.
    let (ended, sampler) = run_over(&[output(failed("boom"), None)], 0.0);
    assert!(ended.is_ok() && sampler.last.is_none());
}

#[test]
fn an_output_that_failed_for_good_ends_the_run_at_once() {
    // A start that failed at once is not retried: no restart is under way.
    let script = [
        output(OutputState::Running, None),
        output(failed("no encoder works"), None),
    ];
    let started = Instant::now();
    let (ended, sampler) = run_over(&script, 60.0);
    assert_eq!(
        ended.unwrap_err(),
        "the output failed: Failed(\"no encoder works\")"
    );
    assert!(started.elapsed() < Duration::from_secs(20), "at once");
    assert_eq!(sampler.restarts, 0);
    // So is a restart the engine gave up: the failure it leaves is final.
    let script = [
        output(failed("ffmpeg exited"), Some((1, "ffmpeg exited"))),
        output(failed("ffmpeg exited"), None),
    ];
    let (ended, sampler) = run_over(&script, 60.0);
    assert_eq!(
        ended.unwrap_err(),
        "the output failed: Failed(\"ffmpeg exited\")"
    );
    assert_eq!(sampler.restarts, 1);
}

#[test]
fn a_run_that_ends_with_the_output_still_down_fails() {
    // Waiting for its second restart when the time is up.
    let waiting = output(failed("the disk is gone"), Some((2, "the disk is gone")));
    let (ended, sampler) = run_through(&[output(OutputState::Running, None), waiting]);
    assert_eq!(
        ended.unwrap_err(),
        "the output was down when the run ended: it stopped by itself (the disk is gone), and \
         restart 2 had not brought it back"
    );
    assert_eq!(sampler.restarts, 2);
    // Being started again is not running yet either.
    let starting = output(OutputState::Starting, Some((1, "ffmpeg exited")));
    let (ended, _) = run_over(&[starting], 0.1);
    let error = ended.unwrap_err();
    assert!(
        error.starts_with("the output was down when the run ended") && error.contains("restart 1"),
        "{error}"
    );
    // An output that came back in time is not down, however late.
    let back = output(OutputState::Running, Some((1, "ffmpeg exited")));
    assert_eq!(still_down(&back.output), None);
    assert_eq!(still_down(&OutputView::default()), None);
}

#[test]
fn a_dead_engine_and_a_signal_still_end_the_run_during_a_restart() {
    let waiting = output(failed("ffmpeg exited"), Some((1, "ffmpeg exited")));
    let mut dead = (*waiting).clone();
    dead.running = false;
    dead.fatal = Some("the engine thread panicked: boom".into());
    let started = Instant::now();
    let (ended, _) = run_over(&[waiting.clone(), Arc::new(dead)], 60.0);
    let error = ended.unwrap_err();
    assert!(
        error.contains("stopped early") && error.contains("boom"),
        "{error}"
    );
    let signalled = QuitSignal::new();
    signalled.signal();
    let ended = run_for(
        || waiting.clone(),
        &mut Sampler::default(),
        60.0,
        &signalled,
    );
    assert_eq!(ended.unwrap_err(), INTERRUPTED);
    assert!(started.elapsed() < Duration::from_secs(20), "at once");
}

#[test]
fn the_summary_says_how_often_the_output_was_started_again_and_why() {
    let summary = |sampler: &Sampler| {
        let fin = output(OutputState::Finished, None);
        let s = summarize(
            Path::new("x.toml"),
            &options(1.0, Some("/rec/program.mp4".into())),
            Instant::now(),
            None,
            Totals {
                ticks: 0,
                threads_joined: 0,
                trace: None,
                detections: None,
            },
            sampler.last.as_deref(),
            Some(&fin),
            sampler,
        );
        serde_json::to_value(&s).unwrap()
    };
    let mut sampler = Sampler::default();
    sampler.record(&output(OutputState::Running, None));
    let v = summary(&sampler);
    assert_eq!(v["output"]["restarts"], 0);
    assert!(v["output"]["restart_error"].is_null());
    let again = Some((1, "ffmpeg exited"));
    sampler.record(&output(failed("ffmpeg exited"), again));
    sampler.record(&output(OutputState::Running, again));
    let v = summary(&sampler);
    // The run got through it, and says that it had to.
    assert_eq!(v["ok"], true);
    assert_eq!(v["output"]["state"], "finished");
    assert_eq!(v["output"]["restarts"], 1);
    assert_eq!(v["output"]["restart_error"], "ffmpeg exited");
}
