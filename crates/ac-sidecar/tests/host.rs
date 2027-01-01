//! [`SamHost`] against the fake sidecar in every mode: answers, deadlines
//! (a slow pass fails its request and is waited for, a hung one ends the
//! process at the hang limit), stale and late replies, protocol errors,
//! crashes (and the log read in order after one), restarts with backoff,
//! stop and shutdown. Every test checks that its children were reaped.

#![cfg(unix)]

mod common;

use std::thread;
use std::time::{Duration, Instant};

use ac_proc::Guarded;
use ac_sidecar::{HostConfig, HostError, HostState, SamHost};

use common::{
    PROMPT, WINDOW, backing_off, eventually, exists, fake, grandchild_pid, request, running,
};

/// A host for the fake in `mode`.
fn host(mode: &str, extra: &[&str]) -> SamHost {
    SamHost::new(fake(mode, extra)).unwrap()
}

/// The running child's pid, after waiting for its hello.
fn ready_pid(host: &mut SamHost) -> u32 {
    host.ready().unwrap();
    host.pid().unwrap()
}

/// Asserts `pid` was reaped (soon: procfs may lag a moment).
fn assert_reaped(pid: u32) {
    assert!(eventually(PROMPT, || !exists(pid)), "pid {pid} left behind");
}

#[test]
fn ok_mode_answers_each_phrase_and_exits_at_end_of_input() {
    let mut host = host("ok", &[]);
    let hello = host.ready().unwrap();
    assert_eq!((hello.model.as_str(), hello.input_side), ("fake-sam", 672));
    let pid = host.pid().unwrap();
    let reply = host
        .detect(request(3, &["a person", "a guitar", "a drum"], 0.5), PROMPT)
        .unwrap();
    let phrases: Vec<u32> = reply.detections.iter().map(|f| f.phrase).collect();
    assert_eq!(phrases, [0, 1, 2], "scores 0.9, 0.7, 0.5 all meet 0.5");
    assert_eq!(reply.detections[1].bbox, [0.25, 0.1, 0.15, 0.6]);
    assert!(reply.round_trip >= reply.latency);
    let reply = host
        .detect(request(4, &["a person", "a guitar"], 0.8), PROMPT)
        .unwrap();
    assert_eq!(reply.detections.len(), 1, "0.7 is below 0.8");
    let status = host.status();
    assert_eq!(status.state, HostState::Ready);
    assert_eq!(
        (
            status.stats.requests,
            status.stats.results,
            status.stats.spawns
        ),
        (2, 2, 1)
    );
    assert!(status.last_latency.is_some());
    // The fake logs on stderr, which a separate reader drains, so its line
    // may land just after the answer.
    assert!(
        eventually(PROMPT, || host
            .logs()
            .iter()
            .any(|l| l == "fake: detect id=1 4x2 phrases=3")),
        "{:?}",
        host.logs()
    );
    host.shutdown();
    assert_reaped(pid);
    let logs = host.logs();
    assert!(
        logs.iter().any(|l| l == "fake: input closed, exiting"),
        "{logs:?}"
    );
    assert!(
        logs.iter()
            .any(|l| l.contains("exited with exit status: 0 at shutdown")),
        "{logs:?}"
    );
    assert_eq!(host.status().state, HostState::Idle);
}

#[test]
fn large_frames_are_written_whole() {
    let mut host = host("ok", &[]);
    let pid = ready_pid(&mut host);
    let mut r = request(1, &["a person"], 0.5);
    r.image.width = 1008;
    r.image.height = 567;
    r.image.data = vec![9; 1008 * 567 * 3];
    host.detect(r, PROMPT).unwrap();
    // Logged on stderr, which may lag the answer on stdout.
    assert!(
        eventually(PROMPT, || host
            .logs()
            .iter()
            .any(|l| l.ends_with("1008x567 phrases=1"))),
        "{:?}",
        host.logs()
    );
    drop(host);
    assert_reaped(pid);
}

#[test]
fn a_slow_answer_within_its_deadline_is_kept_and_one_beyond_fails_only_its_request() {
    // Passes of 800 ms, so the checks made while one is overdue have
    // 700 ms to run in on a loaded machine.
    let mut host = host("slow", &["--delay-ms", "800"]);
    let pid = ready_pid(&mut host);
    let reply = host.detect(request(1, &["a person"], 0.5), PROMPT).unwrap();
    assert!(reply.round_trip >= Duration::from_millis(800));
    let err = host
        .detect(request(2, &["a person"], 0.5), Duration::from_millis(100))
        .unwrap_err();
    assert!(
        matches!(&err, HostError::Timeout { what, after }
            if what == "the sidecar's result" && *after == Duration::from_millis(100)),
        "{err}"
    );
    // The process was not killed for it: it is up, and still on that pass.
    let status = host.status();
    assert_eq!((status.stats.timeouts, status.stats.failures), (1, 0));
    assert_eq!((&status.state, status.pid), (&HostState::Ready, Some(pid)));
    let waited = status.last_round_trip.unwrap();
    assert!(
        waited >= Duration::from_millis(100) && waited < Duration::from_millis(800),
        "how long the host waited, not the pass: {waited:?}"
    );
    assert!(status.last_latency.unwrap() >= Duration::from_millis(800));
    assert!(
        host.logs()
            .iter()
            .any(|l| l.starts_with("[host] slow: request 2 got no answer within 100ms")),
        "{:?}",
        host.logs()
    );
    // It takes one request at a time, so the next is skipped, not queued.
    let started = Instant::now();
    let err = host
        .detect(request(3, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    assert!(
        matches!(&err, HostError::Busy { running } if *running >= Duration::from_millis(100)),
        "{err}"
    );
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "refused at once, not after the pass"
    );
    assert_eq!(host.status().stats.busy, 1);
    assert_eq!(host.ready().unwrap().model, "fake-sam", "the process is up");
    // Once the late answer is in, it is dropped and the same process
    // answers the next request with that request's own result.
    thread::sleep(Duration::from_millis(900));
    let reply = host
        .detect(request(4, &["a person", "a guitar"], 0.5), PROMPT)
        .unwrap();
    assert_eq!(reply.detections.len(), 2, "request 4's two phrases");
    let status = host.status();
    assert_eq!(status.pid, Some(pid));
    let stats = status.stats;
    assert_eq!((stats.spawns, stats.failures, stats.requests), (1, 0, 3));
    assert_eq!((stats.results, stats.stale, stats.late), (2, 1, 1));
    assert_eq!(status.consecutive_failures, 0);
    assert!(
        host.logs()
            .iter()
            .any(|l| l.starts_with("[host] late: request 2 was answered late")),
        "{:?}",
        host.logs()
    );
    drop(host);
    assert_reaped(pid);
}

#[test]
fn every_slow_pass_is_waited_for_and_none_restarts_the_sidecar() {
    // Each pass takes 800 ms against a 100 ms deadline, again and again:
    // no answer is ever in time, and the process is never killed for it.
    // The request after a missed deadline is made at once and has the
    // pass's other 700 ms to find the sidecar busy in, on a loaded machine
    // too; and three passes are waited for, however long they take. (A
    // loop that ran for a second and a half over passes of 250 ms saw
    // four deadlines missed and the sidecar busy twice on a hosted macOS
    // runner: its sleeps ended after the passes.)
    let mut host = host("slow", &["--delay-ms", "800"]);
    let pid = ready_pid(&mut host);
    let (mut timeouts, mut busy) = (0, 0);
    let deadline = Instant::now() + 6 * PROMPT;
    let mut seq = 0;
    while timeouts < 3 || busy < 3 {
        assert!(
            Instant::now() < deadline,
            "{timeouts} timeouts, {busy} busy"
        );
        seq += 1;
        match host.detect(request(seq, &["a person"], 0.5), Duration::from_millis(100)) {
            Err(HostError::Timeout { .. }) => timeouts += 1,
            Err(HostError::Busy { .. }) => {
                busy += 1;
                thread::sleep(Duration::from_millis(40));
            }
            other => panic!("{other:?}"),
        }
    }
    let status = host.status();
    assert_eq!((status.pid, &status.state), (Some(pid), &HostState::Ready));
    let stats = status.stats;
    assert_eq!((stats.spawns, stats.failures, stats.results), (1, 0, 0));
    assert_eq!((stats.timeouts, stats.busy), (timeouts, busy));
    assert_eq!(
        stats.requests, timeouts,
        "only the passes that ran were sent"
    );
    assert!(stats.late >= timeouts - 1, "{stats:?}");
    // The sidecar's own count of its passes is known from the late answers.
    assert!(status.last_latency.unwrap() >= Duration::from_millis(800));
    drop(host);
    assert_reaped(pid);
}

#[test]
fn a_hung_sidecar_is_killed_at_the_hang_limit() {
    let config = HostConfig {
        hang_timeout: Duration::from_secs(1),
        ..backing_off("hang", &[])
    };
    let mut host = SamHost::new(config).unwrap();
    let pid = ready_pid(&mut host);
    let err = host
        .detect(request(1, &["a person"], 0.5), Duration::from_millis(100))
        .unwrap_err();
    assert!(matches!(err, HostError::Timeout { .. }), "{err}");
    assert!(exists(pid), "a missed deadline alone kills nothing");
    // Until the limit the process may only be slow: requests are skipped.
    let err = host
        .detect(request(2, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    assert!(matches!(err, HostError::Busy { .. }), "{err}");
    assert!(exists(pid));
    // Past it the process is hung: the next request ends it.
    thread::sleep(Duration::from_secs(1));
    let err = host
        .detect(request(3, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    assert!(
        matches!(&err, HostError::Timeout { what, after }
            if what.contains("result") && *after == Duration::from_secs(1)),
        "{err}"
    );
    assert!(err.to_string().contains("killed by the host"), "{err}");
    assert_reaped(pid);
    let status = host.status();
    assert_eq!((status.stats.failures, status.stats.busy), (1, 1));
    let HostState::Unavailable { reason, .. } = &status.state else {
        panic!("{status:?}");
    };
    assert!(
        reason.starts_with("the sidecar's result timed out after 1s (pid "),
        "{reason}"
    );
    // Then it is like any lost process: refused while backing off.
    let err = host
        .detect(request(4, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    assert!(
        matches!(&err, HostError::Unavailable { reason, retry_in: Some(_) }
            if reason.contains("timed out after 1s")),
        "{err}"
    );
}

#[test]
fn a_request_whose_deadline_is_the_hang_limit_is_killed_at_its_deadline() {
    let config = HostConfig {
        hang_timeout: Duration::from_millis(200),
        ..fake("hang", &[])
    };
    let mut host = SamHost::new(config).unwrap();
    let pid = ready_pid(&mut host);
    let started = Instant::now();
    let err = host
        .detect(request(1, &["a person"], 0.5), Duration::from_millis(200))
        .unwrap_err();
    assert!(matches!(err, HostError::Timeout { .. }), "{err}");
    assert!(started.elapsed() < PROMPT);
    assert!(err.to_string().contains("killed by the host"), "{err}");
    assert_reaped(pid);
    assert_eq!(host.status().stats.failures, 1);
}

#[test]
fn a_sidecar_that_hangs_once_is_restarted_and_recovers() {
    let marker = common::temp_path("hang-once");
    let _ = std::fs::remove_file(&marker);
    let config = HostConfig {
        hang_timeout: Duration::from_millis(300),
        ..fake("hang-once", &["--marker", marker.to_str().unwrap()])
    };
    let mut host = SamHost::new(config).unwrap();
    let first = ready_pid(&mut host);
    let err = host.detect(request(1, &["a person"], 0.5), Duration::from_millis(100));
    assert!(matches!(err, Err(HostError::Timeout { .. })), "{err:?}");
    thread::sleep(Duration::from_millis(300));
    let err = host.detect(request(2, &["a person"], 0.5), PROMPT);
    assert!(matches!(err, Err(HostError::Timeout { .. })), "{err:?}");
    assert_reaped(first);
    // After the backoff a new process answers.
    thread::sleep(Duration::from_millis(80));
    let reply = host.detect(request(3, &["a person"], 0.5), PROMPT).unwrap();
    assert_eq!(reply.detections.len(), 1);
    let status = host.status();
    assert_eq!(status.state, HostState::Ready);
    assert_eq!((status.stats.spawns, status.stats.failures), (2, 1));
    let second = status.pid.unwrap();
    assert_ne!(first, second);
    drop(host);
    assert_reaped(second);
    let _ = std::fs::remove_file(&marker);
}

#[test]
fn a_sidecar_that_dies_on_an_overdue_request_is_noticed_and_restarted() {
    let mut host = SamHost::new(backing_off("hang", &[])).unwrap();
    let pid = ready_pid(&mut host);
    let err = host.detect(request(1, &["a person"], 0.5), Duration::from_millis(100));
    assert!(matches!(err, Err(HostError::Timeout { .. })), "{err:?}");
    // The process is really gone now, as after a crash or an OOM kill.
    let killed = std::process::Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .finish()
        .unwrap();
    assert!(killed.success());
    let mut err = None;
    assert!(
        eventually(PROMPT, || {
            err = host.detect(request(2, &["a person"], 0.5), PROMPT).err();
            !matches!(err, Some(HostError::Busy { .. }))
        }),
        "{err:?}"
    );
    let err = err.unwrap();
    assert!(
        matches!(&err, HostError::Unavailable { reason, .. } if reason.contains("exited while idle")),
        "{err}"
    );
    assert_reaped(pid);
    assert_eq!(host.status().stats.failures, 1);
    // A new process after the backoff, with no request held against it.
    thread::sleep(WINDOW);
    let err = host.detect(request(3, &["a person"], 0.5), Duration::from_millis(100));
    assert!(matches!(err, Err(HostError::Timeout { .. })), "{err:?}");
    let second = host.pid().unwrap();
    assert_ne!(pid, second);
    drop(host);
    assert_reaped(second);
}

#[test]
fn shutting_down_with_an_overdue_request_ends_the_process() {
    let mut host = host("slow", &["--delay-ms", "5000"]);
    let pid = ready_pid(&mut host);
    let err = host.detect(request(1, &["a person"], 0.5), Duration::from_millis(100));
    assert!(matches!(err, Err(HostError::Timeout { .. })), "{err:?}");
    let started = Instant::now();
    host.shutdown();
    // The fake is in its pass and does not see its input end: killed after
    // the grace, long before the pass would end.
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_reaped(pid);
    assert_eq!(host.status().state, HostState::Idle);
    // A later request starts a new process, with nothing held against it.
    let err = host.detect(request(2, &["a person"], 0.5), Duration::from_millis(100));
    assert!(matches!(err, Err(HostError::Timeout { .. })), "{err:?}");
    let second = host.pid().unwrap();
    assert_ne!(pid, second);
    drop(host);
    assert_reaped(second);
}

#[test]
fn stop_interrupts_a_request_and_drop_kills_a_child_that_ignores_its_input() {
    let mut host = host("hang", &[]);
    let pid = ready_pid(&mut host);
    let stop = host.stop_handle();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        stop.stop();
    });
    let started = Instant::now();
    let err = host.detect(request(1, &["a person"], 0.5), Duration::from_secs(60));
    assert_eq!(err, Err(HostError::Stopped));
    assert!(started.elapsed() < PROMPT);
    stopper.join().unwrap();
    assert_eq!(host.status().state, HostState::Stopped);
    assert!(exists(pid), "stop leaves the process to its owner");
    let started = Instant::now();
    drop(host);
    // The hung fake never reads its end of input: killed after the grace.
    assert!(started.elapsed() >= Duration::from_millis(300));
    assert!(started.elapsed() < PROMPT);
    assert_reaped(pid);
}

#[test]
fn stop_interrupts_a_startup() {
    let config = HostConfig {
        startup_timeout: Duration::from_secs(60),
        ..fake("never-ready", &[])
    };
    let mut host = SamHost::new(config).unwrap();
    host.start().unwrap();
    let pid = host.pid().unwrap();
    let stop = host.stop_handle();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        stop.stop();
    });
    let started = Instant::now();
    assert_eq!(host.ready(), Err(HostError::Stopped));
    assert!(started.elapsed() < PROMPT);
    stopper.join().unwrap();
    drop(host);
    assert_reaped(pid);
}

#[test]
fn a_crash_after_hello_is_reported_then_restarted_with_backoff() {
    let mut host = SamHost::new(backing_off("crash-after-hello", &[])).unwrap();
    let first = ready_pid(&mut host);
    let err = host
        .detect(request(1, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    let text = err.to_string();
    assert!(matches!(err, HostError::Unavailable { .. }), "{text}");
    assert!(text.contains("exited during a request"), "{text}");
    assert!(text.contains("exit status: 3"), "{text}");
    assert!(text.contains("fake: crashing after hello"), "{text}");
    // Refused at once while backing off.
    let err = host
        .detect(request(2, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    assert!(
        matches!(err, HostError::Unavailable { retry_in: Some(d), .. } if d <= WINDOW),
        "{err}"
    );
    assert_eq!(host.status().stats.refused, 1);
    assert_eq!(host.status().stats.spawns, 1);
    assert_reaped(first);
    // After the backoff, a new process, which crashes again; the wait doubles.
    thread::sleep(WINDOW);
    assert!(host.detect(request(3, &["a person"], 0.5), PROMPT).is_err());
    let status = host.status();
    assert_eq!((status.stats.spawns, status.stats.failures), (2, 2));
    assert_eq!(status.consecutive_failures, 2);
    let err = host
        .detect(request(4, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    assert!(
        matches!(err, HostError::Unavailable { retry_in: Some(d), .. } if d > WINDOW),
        "{err}"
    );
    assert_eq!(host.pid(), None);
}

#[test]
fn a_sidecar_that_crashes_once_recovers() {
    let dir = std::env::temp_dir().join(format!("ac-sidecar-once-{}", std::process::id()));
    let _ = std::fs::remove_file(&dir);
    let marker = dir.to_string_lossy().into_owned();
    let mut host = host("crash-once", &["--marker", &marker]);
    let first = ready_pid(&mut host);
    assert!(host.detect(request(1, &["a person"], 0.5), PROMPT).is_err());
    assert_reaped(first);
    thread::sleep(Duration::from_millis(80));
    let reply = host.detect(request(2, &["a person"], 0.5), PROMPT).unwrap();
    assert_eq!(reply.detections.len(), 1);
    let status = host.status();
    assert_eq!(status.state, HostState::Ready);
    assert_eq!((status.stats.spawns, status.stats.failures), (2, 1));
    assert_eq!(
        status.consecutive_failures, 0,
        "a result resets the backoff"
    );
    let second = host.pid().unwrap();
    drop(host);
    assert_reaped(second);
    let _ = std::fs::remove_file(&dir);
}

#[test]
fn a_crash_before_hello_fails_the_startup() {
    let mut host = host("crash-before-hello", &[]);
    host.start().unwrap();
    let pid = host.pid().unwrap();
    let err = host.ready().unwrap_err();
    let text = err.to_string();
    assert!(text.contains("exited before hello"), "{text}");
    assert!(text.contains("exit status: 2"), "{text}");
    assert!(text.contains("fake: crashing before hello"), "{text}");
    assert_reaped(pid);
    assert!(matches!(host.status().state, HostState::Unavailable { .. }));
}

#[test]
fn the_log_reads_in_order_across_a_failed_start_and_its_restart() {
    // A load that fails at once, then one that works. The fake writes its
    // first lines as soon as it runs, which can be before the host's
    // thread runs again after the spawn: they still follow that process's
    // start note, so the reason quotes the failed process's last line and
    // no line reads as another process's.
    let marker = common::temp_path("log-order");
    let _ = std::fs::remove_file(&marker);
    let mut host = host("fail-load-once", &["--marker", marker.to_str().unwrap()]);
    host.start().unwrap();
    let first = host.pid().unwrap();
    let err = host.ready().unwrap_err();
    assert!(
        err.to_string()
            .contains("last log line: \"fake: crashing before hello\""),
        "{err}"
    );
    assert_reaped(first);
    // Past the 50 ms backoff, a new process, which loads.
    thread::sleep(Duration::from_millis(80));
    let second = ready_pid(&mut host);
    // The second process's lines are drained by another thread: they may
    // land after its hello, whose note is left out of the comparison.
    assert!(
        eventually(PROMPT, || host.logs().iter().any(|l| l == "fake: ready")),
        "{:?}",
        host.logs()
    );
    let logs = host.logs();
    let lines: Vec<&str> = logs
        .iter()
        .map(String::as_str)
        .filter(|l| !l.starts_with("[host] hello"))
        .collect();
    let started = |pid: u32| format!("[host] started pid {pid}: ");
    assert_eq!(lines.len(), 7, "{logs:?}");
    assert!(lines[0].starts_with(&started(first)), "{logs:?}");
    assert_eq!(
        lines[1..3],
        ["fake: mode FailLoadOnce", "fake: crashing before hello"],
        "{logs:?}"
    );
    assert!(
        lines[3].starts_with("[host] lost: the sidecar exited before hello"),
        "{logs:?}"
    );
    assert!(lines[4].starts_with(&started(second)), "{logs:?}");
    assert_eq!(
        lines[5..],
        ["fake: mode FailLoadOnce", "fake: ready"],
        "{logs:?}"
    );
    drop(host);
    assert_reaped(second);
    let _ = std::fs::remove_file(&marker);
}

#[test]
fn bad_arguments_fail_like_a_crash_before_hello() {
    let mut host = host("no-such-mode", &[]);
    let err = host.ready().unwrap_err();
    assert!(err.to_string().contains("exit status: 64"), "{err}");
}

#[test]
fn a_sidecar_that_never_says_hello_misses_the_startup_deadline() {
    let config = HostConfig {
        startup_timeout: Duration::from_millis(300),
        ..fake("never-ready", &[])
    };
    let mut host = SamHost::new(config).unwrap();
    host.start().unwrap();
    let pid = host.pid().unwrap();
    let started = Instant::now();
    let err = host.ready().unwrap_err();
    assert!(
        matches!(&err, HostError::Timeout { what, after } if what.contains("hello") && *after == Duration::from_millis(300)),
        "{err}"
    );
    assert!(started.elapsed() < PROMPT);
    assert!(err.to_string().contains("fake: loading forever"), "{err}");
    assert_reaped(pid);
    assert_eq!(host.status().stats.timeouts, 1);
}

#[test]
fn garbage_on_stdout_is_a_protocol_error() {
    let mut host = host("garbage", &[]);
    let pid = ready_pid(&mut host);
    let err = host
        .detect(request(1, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    let text = err.to_string();
    assert!(text.contains("protocol error"), "{text}");
    assert!(text.contains("exceeds"), "{text}");
    assert_reaped(pid);
    let stats = host.status().stats;
    assert_eq!((stats.protocol_errors, stats.failures), (1, 1));
}

#[test]
fn replies_that_do_not_match_the_request_are_dropped_and_counted() {
    let mut host = host("wrong-seq", &[]);
    let pid = ready_pid(&mut host);
    let reply = host.detect(request(9, &["a person"], 0.5), PROMPT).unwrap();
    assert_eq!(reply.detections.len(), 1);
    let stats = host.status().stats;
    assert_eq!((stats.stale, stats.results, stats.failures), (4, 1, 0));
    drop(host);
    assert_reaped(pid);
}

#[test]
fn an_error_reply_fails_only_its_request() {
    let mut host = host("error-reply", &[]);
    let pid = ready_pid(&mut host);
    for seq in 0..2 {
        let err = host.detect(request(seq, &["a person"], 0.5), PROMPT);
        assert_eq!(err, Err(HostError::Rejected("fake failure".into())));
    }
    let status = host.status();
    assert_eq!(status.pid, Some(pid));
    assert_eq!(status.state, HostState::Ready);
    assert_eq!((status.stats.rejected, status.stats.failures), (2, 0));
    drop(host);
    assert_reaped(pid);
}

#[test]
fn a_fatal_error_ends_the_process() {
    let mut host = host("fatal-error", &[]);
    let pid = ready_pid(&mut host);
    let err = host
        .detect(request(1, &["a person"], 0.5), PROMPT)
        .unwrap_err();
    let text = err.to_string();
    assert!(text.contains("fake fatal failure"), "{text}");
    assert!(text.contains("exit status: 4"), "{text}");
    assert_reaped(pid);
}

#[test]
fn an_early_hello_is_picked_up_after_start() {
    let mut host = host("ok", &[]);
    host.start().unwrap();
    assert_eq!(host.status().state, HostState::Starting);
    let pid = host.pid().unwrap();
    thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    assert_eq!(host.ready().unwrap().model, "fake-sam");
    assert!(started.elapsed() < Duration::from_millis(100));
    drop(host);
    assert_reaped(pid);
}

/// The pid of the helper the fake logged, waiting for the line.
fn helper_of(host: &SamHost) -> u32 {
    let mut helper = None;
    assert!(eventually(PROMPT, || {
        helper = grandchild_pid(&host.logs());
        helper.is_some()
    }));
    helper.unwrap()
}

#[test]
fn a_clean_exit_takes_the_sidecars_helpers_along() {
    let mut host = host("hang", &["--grandchild"]);
    let pid = ready_pid(&mut host);
    let helper = helper_of(&host);
    assert!(running(helper));
    // No request was sent, so the fake exits by itself at end of input.
    let started = Instant::now();
    host.shutdown();
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "no grace wait"
    );
    assert!(
        host.logs()
            .iter()
            .any(|l| l.contains("exit status: 0 at shutdown")),
        "{:?}",
        host.logs()
    );
    assert_reaped(pid);
    assert!(
        eventually(PROMPT, || !running(helper)),
        "helper {helper} survived"
    );
    assert_eq!(host.status().stats.detached_threads, 0, "pipes closed");
}

#[test]
fn killing_the_sidecar_kills_its_helpers_too() {
    let config = HostConfig {
        hang_timeout: Duration::from_millis(200),
        ..fake("hang", &["--grandchild"])
    };
    let mut host = SamHost::new(config).unwrap();
    let pid = ready_pid(&mut host);
    let helper = helper_of(&host);
    assert!(running(helper));
    let err = host.detect(request(1, &["a person"], 0.5), Duration::from_millis(200));
    assert!(matches!(err, Err(HostError::Timeout { .. })));
    assert_reaped(pid);
    assert!(
        eventually(PROMPT, || !running(helper)),
        "helper {helper} survived"
    );
    assert_eq!(host.status().stats.detached_threads, 0, "pipes closed");
}
