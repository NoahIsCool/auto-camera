//! What a start does while another has the turn: it waits, fails when it
//! waited too long, and keeps its own time limit whatever it waited.
//!
//! Each test takes the turn by hand ([`ac_proc::alone`]) and keeps it for
//! a while, one of them for more than two seconds. The turn is the whole
//! process's, so these tests are a test program of their own: beside
//! them, every other start of a test program would stand still as long,
//! and a test that gives a tool a second would find it gone. Among
//! themselves they only ever wait with limits that are longer than all
//! of their turns together.
#![cfg(unix)]

use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use ac_proc::{Busy, RunError, TURN, alone, run, spawn, spawn_within, status};

/// Long enough for any tool of these tests on a busy machine, and for
/// the turns that the other tests here take.
const AMPLE: Duration = Duration::from_secs(20);

/// `sh -c script`.
fn sh(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    command
}

/// A path for a temporary file of one test. Every call gives another, by
/// a counter: two tests that start in the same instant would otherwise
/// share a name.
fn scratch(name: &str) -> PathBuf {
    /// Calls so far.
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let n = CALLS.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("ac-proc-turn-{}-{n}-{name}", std::process::id()))
}

#[test]
fn a_start_waits_for_the_one_under_way() {
    let finished = AtomicUsize::new(0);
    thread::scope(|scope| {
        alone("a start under way", AMPLE, || {
            scope.spawn(|| {
                let mut child = spawn(&mut sh(":")).unwrap();
                child.wait().unwrap();
                finished.fetch_add(1, Ordering::SeqCst);
            });
            scope.spawn(|| {
                run(&mut sh(":"), AMPLE).unwrap();
                finished.fetch_add(1, Ordering::SeqCst);
            });
            scope.spawn(|| {
                status(&mut sh(":"), AMPLE).unwrap();
                finished.fetch_add(1, Ordering::SeqCst);
            });
            // Three hundred times what a start takes.
            thread::sleep(Duration::from_millis(300));
            assert_eq!(
                finished.load(Ordering::SeqCst),
                0,
                "each of the three ways waits while another start has the turn"
            );
        })
        .expect("the turn");
    });
    assert_eq!(finished.load(Ordering::SeqCst), 3, "and goes on after");
}

#[test]
fn a_start_that_waited_too_long_fails_and_starts_nothing() {
    // The tool would write a file; `$0` is the file's path.
    let file = scratch("no-turn");
    let mut tool = sh("echo started > \"$0\"");
    tool.arg(&file);
    let wait = Duration::from_millis(100);
    let (e, waited) = alone("/opt/tools/slow starter", AMPLE, || {
        let asked = Instant::now();
        let e = spawn_within(&mut tool, wait).unwrap_err();
        (e, asked.elapsed())
    })
    .expect("the turn");
    assert!(waited >= wait, "it had its whole wait");
    assert!(
        waited < TURN / 2,
        "and its own wait, not the ten seconds of other starts: {waited:?}"
    );
    assert_eq!(e.kind(), io::ErrorKind::ResourceBusy, "{e}");
    assert!(
        e.to_string().starts_with(
            "the start of another program (\"/opt/tools/slow starter\") has not finished after "
        ),
        "{e}"
    );
    let busy = e.get_ref().and_then(|inner| inner.downcast_ref::<Busy>());
    assert_eq!(
        busy.map(|busy| busy.program.as_os_str()),
        Some(std::ffi::OsStr::new("/opt/tools/slow starter")),
        "the error can be asked who had the turn"
    );
    // The run and the status fail the same way, as a start that failed.
    // (Their wait is the crate's ten seconds, so it is not waited out
    // here: the error is what `spawn_within` gave.)
    let as_a_run = RunError::Start(e);
    assert!(
        as_a_run
            .to_string()
            .starts_with("it could not be started: the start of another program ("),
        "{as_a_run}"
    );
    thread::sleep(Duration::from_millis(300));
    assert!(!file.exists(), "nothing was started behind the error");
    // With that start over, the same command starts. (By `spawn`, whose
    // wait is long enough for the other tests that take the turn.)
    let mut child = spawn(&mut tool).unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(fs::read_to_string(&file).unwrap(), "started\n");
    fs::remove_file(&file).unwrap();
}

#[test]
fn what_is_done_alone_has_the_turn_of_a_start() {
    // It gives what was done, and meanwhile neither a start nor another
    // of its kind begins: each is refused with the first one's name.
    let refused = alone("the first", AMPLE, || {
        let by_hand = alone("the second", Duration::from_millis(50), || ());
        let start = spawn_within(&mut sh(":"), Duration::from_millis(50));
        (by_hand.unwrap_err().program, start.unwrap_err().kind())
    })
    .expect("the turn");
    assert_eq!(
        refused,
        ("the first".into(), io::ErrorKind::ResourceBusy),
        "both waited for the first and gave up"
    );
    assert_eq!(alone("the third", AMPLE, || 7), Ok(7));
}

#[test]
fn a_tool_that_waited_for_its_turn_still_has_its_whole_limit() {
    // The limit is the tool's own time: two seconds for a tool that
    // needs a fifth of one, though the start itself waits longer than
    // the limit. A limit that counted from the call would be over before
    // the tool began.
    let limit = Duration::from_secs(2);
    thread::scope(|scope| {
        let (ran, gave) = alone("a start under way", AMPLE, || {
            let ran = scope.spawn(|| run(&mut sh("sleep 0.2; echo late"), limit));
            let gave = scope.spawn(|| status(&mut sh("sleep 0.2"), limit));
            thread::sleep(limit + Duration::from_millis(100));
            (ran, gave)
        })
        .expect("the turn");
        assert_eq!(ran.join().unwrap().unwrap().stdout, b"late\n");
        assert!(gave.join().unwrap().unwrap().success());
    });
}
