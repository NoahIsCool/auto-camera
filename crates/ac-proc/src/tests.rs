//! Tests of the gate as every start meets it: that programs started
//! together inherit nothing of each other's, and of the three calls that
//! stand in for the standard library's. What a start does while another
//! has the turn is tested in a test program of its own (`tests/turn.rs`),
//! which keeps the turn for seconds.
//!
//! # What a program inherited
//!
//! A program can say which file descriptors it found open: `ls /dev/fd`
//! lists its own. Started with its three standard streams given (the
//! listing goes to a file, so that reading it needs no pipe), it lists
//! those three and the one it reads the list through. Anything more it
//! inherited from the process that started it. That is exact and does
//! not depend on how busy the machine is, unlike the fault's symptom, a
//! wait that lasts as long as the heir lives.
//!
//! The standard library marks a pipe close-on-exec in one step on Linux,
//! so only a system without that step (macOS) can show an heir at all.
//! There, starts that go around the gate are expected to show some
//! within seconds, and starts through it must show none. On Linux the
//! second half passes whatever the gate does: it is the Mac run of these
//! tests that tells.
//!
//! Starts around the gate are the fault itself, so they are made in a
//! process of their own ([`programs_are_started_around_the_gate`]): in
//! this one they would hand their unmarked pipes to the programs of
//! every other test.
//!
//! # A stranger
//!
//! A program that holds a tool's output without being the tool's own
//! must be in another process group than the tool, or the kill of the
//! tool's group ends it. A shell cannot put a program there (that takes
//! a system call), so the tool of those tests is this test program
//! itself, run again as a stand-in ([`stand_in`]).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::run::tests::{gone_soon, logged, nap, scratch, sh, sleeps};
use crate::{Guarded, RunError, alone, run, spawn};

/// Long enough for any tool of these tests on a busy machine.
const AMPLE: Duration = Duration::from_secs(20);

/// A way to start a program: through the gate, or around it.
type Start = fn(&mut Command) -> io::Result<Child>;

/// Starts `command` as the standard library does, around the gate: what
/// every start in the workspace was before the gate, kept here as the
/// measure of what the gate is for.
#[expect(
    clippy::disallowed_methods,
    reason = "the unguarded start that the gate is measured against"
)]
fn bare(command: &mut Command) -> io::Result<Child> {
    command.spawn()
}

/// The file descriptors that `lister`, started by `start`, finds open:
/// its output, which goes to `file`. See the module docs.
fn found_open(lister: &mut Command, start: Start, file: &Path) -> BTreeSet<u32> {
    let listing = fs::File::create(file).unwrap();
    lister
        .stdin(Stdio::null())
        .stdout(listing)
        .stderr(Stdio::null());
    let mut child = start(lister).expect("the lister starts");
    assert!(child.wait().unwrap().success(), "the lister lists");
    let open = fs::read_to_string(file).unwrap();
    let _ = fs::remove_file(file);
    open.split_whitespace()
        .filter_map(|fd| fd.parse().ok())
        .collect()
}

/// `ls /dev/fd`, told nothing about colours: a name wrapped in the codes
/// for one would be no number.
fn lister() -> Command {
    let mut ls = Command::new("ls");
    ls.arg("/dev/fd")
        .env_remove("CLICOLOR")
        .env_remove("CLICOLOR_FORCE");
    ls
}

#[test]
fn a_program_says_what_it_inherited() {
    let dir = scratch("says");
    fs::create_dir_all(&dir).unwrap();
    let usual = found_open(&mut lister(), spawn, &dir.join("usual"));
    assert!(
        [0, 1, 2].iter().all(|fd| usual.contains(fd)),
        "its three streams at least: {usual:?}"
    );
    // A shell that opens one descriptor more before it lists: what an
    // inherited pipe would be. A shell can name the first ten, and the
    // one taken is one that the lister does not find open as it is.
    let spare = (3..10)
        .find(|fd| !usual.contains(fd))
        .expect("a descriptor below ten that is not in use");
    let more = found_open(
        &mut sh(&format!("exec {spare}</dev/null; ls /dev/fd")),
        spawn,
        &dir.join("more"),
    );
    assert!(more.contains(&spare), "{more:?}");
    assert_ne!(more, usual);
    assert_eq!(
        found_open(&mut lister(), spawn, &dir.join("again")),
        usual,
        "the same program finds the same open, start after start"
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// For at most `span`, three threads ask a tool for its output with
/// `ask` (each asking makes two pipes) while two others start listers
/// with `start`; with `to_the_first` they stop as soon as one lister has
/// found more open than `usual`. Returns how many listers were started,
/// and how many of them found more.
fn started_together(
    start: Start,
    ask: fn(),
    usual: &BTreeSet<u32>,
    dir: &Path,
    span: Duration,
    to_the_first: bool,
) -> (usize, usize) {
    let until = Instant::now() + span;
    let (started, heirs) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let enough = AtomicBool::new(false);
    let go_on = || Instant::now() < until && !enough.load(Ordering::SeqCst);
    thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                while go_on() {
                    ask();
                }
            });
        }
        for lane in 0..2 {
            let (started, heirs, enough, go_on) = (&started, &heirs, &enough, &go_on);
            scope.spawn(move || {
                while go_on() {
                    let n = started.fetch_add(1, Ordering::SeqCst);
                    let file = dir.join(format!("{lane}-{n}"));
                    if found_open(&mut lister(), start, &file) != *usual {
                        heirs.fetch_add(1, Ordering::SeqCst);
                        enough.store(to_the_first, Ordering::SeqCst);
                    }
                }
            });
        }
    });
    (started.into_inner(), heirs.into_inner())
}

/// The name of [`programs_are_started_around_the_gate`], as this test
/// program is asked for it.
const AROUND: &str = "tests::programs_are_started_around_the_gate";

/// Set for a run of this test program that starts programs around the
/// gate and does nothing else.
const AROUND_ENV: &str = "AC_PROC_TEST_AROUND_THE_GATE";

/// How the run around the gate begins its count. The test harness puts
/// the test's name before it on the same line when it runs one test at a
/// time, so the count is looked for anywhere in a line.
const AROUND_SAYS: &str = "around the gate:";

/// No test of its own. Run with [`AROUND_ENV`] set, this test program
/// starts programs around the gate, as every start of the workspace once
/// was, and prints how many of them inherited a pipe of another's; see
/// the module docs. Without the variable it does nothing.
#[test]
fn programs_are_started_around_the_gate() {
    if std::env::var_os(AROUND_ENV).is_none() {
        return;
    }
    let dir = scratch("around");
    fs::create_dir_all(&dir).unwrap();
    let usual = found_open(&mut lister(), spawn, &dir.join("usual"));
    let unguarded = || {
        let mut tool = Command::new("true");
        tool.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its exit is waited for and not the end of its pipes, which a
        // lister may have inherited.
        let mut child = bare(&mut tool).expect("true starts");
        let _ = child.wait();
    };
    // A system that marks its pipes in one step has no heir to show and
    // is given half a second; any other has five, or as long as its
    // first heir takes.
    let span = if cfg!(target_os = "linux") { 500 } else { 5000 };
    let span = Duration::from_millis(span);
    let (started, heirs) = started_together(bare, unguarded, &usual, &dir, span, true);
    println!("{AROUND_SAYS} {heirs} of {started} programs inherited a pipe of another's");
    assert!(started > 0);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn programs_started_together_inherit_nothing_of_each_others() {
    // Around the gate, as it was: counted and told, not judged, since a
    // system that marks its pipes in one step has no heirs to show and
    // the others show them by chance.
    let mut around = Command::new(std::env::current_exe().expect("this program's path"));
    // One test at a time, which is how the harness says most before
    // the count (see `AROUND_SAYS`), whatever this run was told.
    around
        .args(["--exact", AROUND, "--nocapture", "--test-threads=1"])
        .env(AROUND_ENV, "1");
    let said = around.answer().expect("the run around the gate");
    let (out, err) = (said.stdout_text(), said.stderr_text());
    assert!(said.status.success(), "{out}\n{err}");
    let count = out
        .lines()
        .find_map(|line| line.find(AROUND_SAYS).map(|at| &line[at..]))
        .unwrap_or_else(|| panic!("no count in {out:?}"));
    assert!(
        count.ends_with("programs inherited a pipe of another's"),
        "{count:?}"
    );
    eprintln!("{count}");
    // Through the gate: none, ever.
    let dir = scratch("together");
    fs::create_dir_all(&dir).unwrap();
    let usual = found_open(&mut lister(), spawn, &dir.join("usual"));
    let guarded = || {
        run(&mut Command::new("true"), AMPLE).expect("true runs");
    };
    let span = Duration::from_millis(1500);
    let (started, heirs) = started_together(spawn, guarded, &usual, &dir, span, false);
    assert!(started > 0);
    assert_eq!(
        heirs, 0,
        "of {started} programs started through the gate, {heirs} inherited a pipe of another's"
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// The name of [`a_stand_in_leaves_a_stranger_behind`], as this test
/// program is asked for it.
const STAND_IN: &str = "tests::a_stand_in_leaves_a_stranger_behind";

/// Set for a run of this test program that is the stand-in: the seconds
/// its stranger sleeps.
const STAND_IN_ENV: &str = "AC_PROC_TEST_STRANGER";

/// No test of its own. Run with [`STAND_IN_ENV`] set, this test program is
/// a tool that answers, leaves a `sleep` behind which holds both of its
/// outputs from a process group of its own, and exits; see the module
/// docs. Without the variable it does nothing.
#[test]
fn a_stand_in_leaves_a_stranger_behind() {
    let Ok(seconds) = std::env::var(STAND_IN_ENV) else {
        return;
    };
    let mut stranger = Command::new("sleep");
    stranger.arg(&seconds).stdin(Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut stranger, 0);
    #[expect(
        clippy::zombie_processes,
        reason = "the stand-in exits at once, and its stranger is the test's to end"
    )]
    spawn(&mut stranger).expect("sleep starts");
    println!("the answer");
}

/// This test program as the tool whose stranger sleeps `seconds`.
fn stand_in(seconds: &str) -> Command {
    let mut tool = Command::new(std::env::current_exe().expect("this program's path"));
    tool.args(["--exact", STAND_IN, "--nocapture"])
        .env(STAND_IN_ENV, seconds);
    tool
}

/// Ends the `sleep` of exactly `seconds` that a stand-in left behind.
pub(crate) fn end_sleep(seconds: &str) {
    let listed = run(
        Command::new("ps").args(["-ax", "-o", "pid=", "-o", "args="]),
        AMPLE,
    )
    .expect("ps runs");
    let listed = listed.stdout_text();
    let line = format!("sleep {seconds}");
    // The list itself stays out of a failure's words: it holds the
    // command line of every program on the machine.
    let pid = listed
        .lines()
        .filter_map(|l| l.trim().split_once(char::is_whitespace))
        .find_map(|(pid, args)| (args.trim() == line).then_some(pid))
        .unwrap_or_else(|| panic!("no `{line}` among {} processes", listed.lines().count()));
    let killed = Command::new("kill").args(["-s", "KILL", pid]).finish();
    assert!(killed.unwrap().success());
    assert!(gone_soon(seconds));
}

#[test]
fn a_holder_outside_the_tools_group_is_warned_of_and_fails_a_tests_answer() {
    // By `run`: the whole answer, the flag, one warning, and the holder
    // itself untouched, since no kill of the tool's group reaches it.
    let began = Instant::now();
    let (ran, log) = logged(|| run(&mut stand_in(&nap(10)), AMPLE));
    let ran = ran.unwrap();
    assert!(ran.status.success(), "{}", ran.stderr_text());
    assert!(ran.held);
    let said = ran.stdout_text();
    assert!(said.contains("the answer"), "{said:?}");
    assert!(
        said.contains("test result: ok. 1 passed"),
        "to its end: {said:?}"
    );
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(
        log[0].starts_with("WARN ac_proc: the tool has exited and its process group was killed,"),
        "{log:?}"
    );
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
    assert!(
        sleeps(&nap(10)),
        "the holder is none of the tool's group to end"
    );
    end_sleep(&nap(10));
    // By `answer`: an error, as a test that went on would not notice
    // what `Command::output` used to wait for.
    let e = stand_in(&nap(11)).answer().unwrap_err();
    assert_eq!(
        e.to_string(),
        "one of its outputs was still open after it had exited and its process group was \
         killed: a process outside that group holds it"
    );
    end_sleep(&nap(11));
}

#[test]
fn a_program_left_running_by_a_tool_fails_a_tests_answer() {
    // `run` stops it and says so (the run's own tests). `answer` fails:
    // `Command::output` waited for such a program, and a test that went
    // on with the answer would not notice that what it ran left
    // something behind.
    let e = sh(&format!("echo answer; sleep {} &", nap(14)))
        .answer()
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "one of its outputs was still open after it had exited, until its process group was \
         killed: most likely it left a program of its own running, which is stopped now"
    );
    assert!(gone_soon(&nap(14)), "stopped all the same");
}

#[test]
fn a_program_that_ends_by_itself_gives_what_the_standard_library_gives() {
    // The standard library's own calls are the ones the gate is not in,
    // so its turn is taken here by hand for the whole of each. Each
    // expects the lint as well: with `spawn_within` and `bare` these make
    // the lint run fail when `clippy.toml` stops naming any of the three
    // calls.
    let (exit, said) = alone("the standard library's own calls", AMPLE, || {
        #[expect(clippy::disallowed_methods, reason = "what `finish` is compared with")]
        let exit = sh("exit 5").stdin(Stdio::null()).status().unwrap();
        #[expect(clippy::disallowed_methods, reason = "what `answer` is compared with")]
        let said = sh("echo out; echo err >&2; exit 6")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (exit, said)
    })
    .expect("the turn");
    assert_eq!(sh("exit 5").finish().unwrap(), exit);
    let answer = sh("echo out; echo err >&2; exit 6").answer().unwrap();
    assert_eq!(
        (answer.status, answer.stdout, answer.stderr),
        (said.status, said.stdout, said.stderr)
    );
}

#[test]
fn the_three_calls_of_a_command_go_through_the_crate() {
    let mut child = sh("exit 4").start().unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(4));
    assert_eq!(sh("exit 5").finish().unwrap().code(), Some(5));
    let said = sh("echo out; echo err >&2; exit 6").answer().unwrap();
    assert_eq!(said.status.code(), Some(6));
    assert_eq!(
        (said.stdout, said.stderr),
        (b"out\n".to_vec(), b"err\n".to_vec())
    );
    // `finish` leaves the program's outputs where the command put them.
    let file = scratch("finish");
    let mut tool = sh("echo to the file");
    tool.stdout(fs::File::create(&file).unwrap());
    assert!(tool.finish().unwrap().success());
    assert_eq!(fs::read_to_string(&file).unwrap(), "to the file\n");
    fs::remove_file(&file).unwrap();
    // The beginning of an answer is not given for all of it.
    let long = sh("yes y | head -c 1100000").answer().unwrap_err();
    assert_eq!(
        long.to_string(),
        "not all that it printed was kept: an output was longer than 1048576 bytes, or could \
         not be read to its end"
    );
    // The errors are the system's own, as the standard library's are.
    let missing = "/no/such/dir/tool-for-ac-proc-tests";
    for e in [
        Command::new(missing).start().unwrap_err(),
        Command::new(missing).finish().unwrap_err(),
        Command::new(missing).answer().unwrap_err(),
    ] {
        assert_eq!(e.kind(), io::ErrorKind::NotFound, "{e}");
    }
    let stopped = io::Error::from(RunError::Unfinished {
        limit: Duration::from_secs(600),
    });
    assert_eq!(stopped.kind(), io::ErrorKind::TimedOut);
    assert_eq!(
        stopped.to_string(),
        "it did not finish within 600 s and was stopped"
    );
    let unwatched = io::Error::from(RunError::Watch(io::Error::other("gone")));
    assert_eq!(unwatched.to_string(), "gone");
}
