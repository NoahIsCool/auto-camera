//! Unit tests of [`Process::spawn`]'s `started` callback, against small
//! `sh` commands: what it logs comes before the child's own lines however
//! early the child wrote them, and it is not called for a command that
//! cannot start. Everything else about a process is tested through the
//! host, against the fake sidecar (`tests/host.rs`).
//!
//! No test here depends on timing to pass: each waits for the child (by
//! [`Process::finish`], which also joins the log drain) and then reads the
//! ring.

use std::fs;
use std::path::PathBuf;

use super::*;

/// Generous bound for a child that should exit at once.
const PROMPT: Duration = Duration::from_secs(10);

/// How long a log drain that was started too early is given to show
/// itself. It only makes that mistake easy to catch: with the drain
/// started after `started`, nothing can happen in this time.
const SETTLE: Duration = Duration::from_millis(200);

/// The command `sh -c script`, with `args` as the script's `$1`, `$2`...
fn sh(script: &str, args: &[&str]) -> Vec<String> {
    ["sh", "-c", script, "sh"]
        .iter()
        .chain(args)
        .map(|s| s.to_string())
        .collect()
}

/// A path in the temporary directory unique to this process and `name`;
/// nothing is created.
fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ac-sidecar-child-{name}-{}", std::process::id()))
}

/// Polls `f` until it is true or `limit` passes; returns its last value.
fn within(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if f() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Waits for `process` to exit by itself, which it must within
/// [`PROMPT`], and returns its exit code. Its log drain is joined by then:
/// the ring holds every line.
fn exit_code(process: &mut Process) -> Option<i32> {
    let exit = process.finish(PROMPT);
    assert_eq!((exit.killed, exit.detached), (false, 0), "{exit:?}");
    exit.status.and_then(|s| s.code())
}

#[test]
fn the_start_is_logged_before_a_line_the_child_wrote_first() {
    // The shape of a sidecar that fails at once: the child writes its line
    // and makes the file, its last act, while `started` still waits for
    // the file. So the line is in the pipe before the note is pushed, and
    // a drain that ran already would have had `SETTLE` to push it first.
    let done = temp_path("wrote-first");
    let _ = fs::remove_file(&done);
    let logs = LogRing::new(10);
    let wake = Arc::new(Wake::default());
    let mut announced = Vec::new();
    let command = sh("echo early >&2; : > \"$1\"", &[done.to_str().unwrap()]);
    let mut process = Process::spawn(&command, None, &logs, &wake, |pid| {
        assert!(within(PROMPT, || done.exists()), "the child did not run");
        assert!(
            !within(SETTLE, || !logs.lines().is_empty()),
            "stderr was read before the start was logged: {:?}",
            logs.lines()
        );
        logs.push(format!("started {pid}"));
        announced.push(pid);
    })
    .unwrap();
    assert_eq!(announced, [process.pid()], "called once, with the pid");
    assert_eq!(exit_code(&mut process), Some(0));
    assert_eq!(
        logs.lines(),
        [format!("started {}", process.pid()), "early".into()]
    );
    let _ = fs::remove_file(&done);
}

#[test]
fn a_child_that_fills_the_pipe_before_the_start_is_logged_loses_no_line() {
    /// Lines the child writes, of about 50 bytes each: more in all than a
    /// pipe holds (64 KiB on Linux).
    const LINES: usize = 3000;
    // So the child blocks in a write until the drain starts, after the
    // note. The wait in `started` only gives it time to get there; the
    // order and the count hold without it.
    let script = "i=0; while [ \"$i\" -lt \"$1\" ]; do \
                  echo \"flood line $i, padded to some fifty bytes in all\" >&2; \
                  i=$((i+1)); done";
    let logs = LogRing::new(LINES + 1);
    let wake = Arc::new(Wake::default());
    let command = sh(script, &[&LINES.to_string()]);
    let mut process = Process::spawn(&command, None, &logs, &wake, |_| {
        thread::sleep(SETTLE);
        logs.push("started".into());
    })
    .unwrap();
    assert_eq!(exit_code(&mut process), Some(0));
    let lines = logs.lines();
    assert_eq!(lines.len(), LINES + 1, "the note and every line");
    assert_eq!(lines[0], "started");
    for (i, line) in lines[1..].iter().enumerate() {
        assert_eq!(
            *line,
            format!("flood line {i}, padded to some fifty bytes in all")
        );
    }
}

#[test]
fn a_silent_child_leaves_only_the_start_in_the_ring() {
    let logs = LogRing::new(10);
    let wake = Arc::new(Wake::default());
    let mut process = Process::spawn(&sh("exit 7", &[]), None, &logs, &wake, |pid| {
        logs.push(format!("started {pid}"));
    })
    .unwrap();
    assert_eq!(exit_code(&mut process), Some(7));
    assert_eq!(logs.lines(), [format!("started {}", process.pid())]);
}

#[test]
fn a_command_that_cannot_start_is_not_announced() {
    let logs = LogRing::new(10);
    let wake = Arc::new(Wake::default());
    let cases = [
        (Vec::new(), io::ErrorKind::InvalidInput),
        (
            vec!["/nonexistent/sidecar".to_string()],
            io::ErrorKind::NotFound,
        ),
    ];
    for (command, kind) in cases {
        let mut called = false;
        let err = Process::spawn(&command, None, &logs, &wake, |_| called = true).unwrap_err();
        assert_eq!(err.kind(), kind, "{command:?}: {err}");
        assert!(!called, "{command:?}");
    }
    assert!(logs.lines().is_empty());
}
