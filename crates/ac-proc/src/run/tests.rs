//! Tests of the runs with `sh` standing in for a tool: its answer, its
//! limit, what it starts, and who holds its output.
//!
//! Each program that must be gone afterwards is a `sleep` of a number of
//! seconds that no other test uses and no other run of these tests either
//! ([`nap`]), and is looked for in the system's list of processes as the
//! line that is that `sleep` and nothing else. So no test depends on a
//! process id that a program was to write down in time, none takes a
//! shell, an editor or a search that merely mentions the number for the
//! program, and two runs of the tests on one machine do not see each
//! other's.

use std::cell::Cell;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use rustix::process::{Pid, WaitId, WaitIdOptions, test_kill_process, waitid};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::*;

/// Long enough for any tool of these tests on a busy machine, and far
/// less than the programs they must not wait for (which sleep 30 s).
const AMPLE: Duration = Duration::from_secs(20);

/// `sh -c script`.
pub(crate) fn sh(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    command
}

/// The seconds of a `sleep` that only test `n` of this run of the test
/// program starts: thirty, and after the point this process's id and
/// `n`. See the module docs.
pub(crate) fn nap(n: u8) -> String {
    format!("30.{:07}{n:03}", std::process::id())
}

/// True while a `sleep` of exactly `seconds` runs; see the module docs.
/// A zombie has no command line left, so one that only waits for its
/// reaper counts as gone.
pub(crate) fn sleeps(seconds: &str) -> bool {
    let listed = run(Command::new("ps").args(["-ax", "-o", "args="]), AMPLE).expect("ps runs");
    assert!(listed.status.success(), "{}", listed.stderr_text());
    let stand_in = format!("sleep {seconds}");
    listed.stdout_text().lines().any(|l| l.trim() == stand_in)
}

/// True once no `sleep` of exactly `seconds` runs, within five seconds:
/// a kill has been sent, but a process dies when it is next scheduled.
pub(crate) fn gone_soon(seconds: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while sleeps(seconds) {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    true
}

/// Process `pid`, for the system's calls.
fn process(pid: u32) -> Pid {
    Pid::from_raw(i32::try_from(pid).expect("a process id")).expect("a process id")
}

/// True when the system no longer knows process `pid` at all: it is gone
/// and has been waited on (a zombie is still known).
fn reaped(pid: u32) -> bool {
    test_kill_process(process(pid)) == Err(rustix::io::Errno::SRCH)
}

/// True while child `pid` of this process has exited and nobody has
/// waited on it: the state in which its id is kept for it.
fn exited_unwaited(pid: u32) -> bool {
    let ask = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    matches!(waitid(WaitId::Pid(process(pid)), ask), Ok(Some(_)))
}

/// A subscriber that keeps every event of its thread as a line: level,
/// target, message, and the `tool` field.
#[derive(Default)]
struct Capture(Arc<Mutex<Vec<String>>>);

impl Subscriber for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        /// The message and the `tool` field of an event.
        #[derive(Default)]
        struct Said(String, String);
        impl Visit for Said {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                match field.name() {
                    "message" => self.0 = format!("{value:?}"),
                    "tool" => self.1 = format!("{value:?}"),
                    _ => {}
                }
            }
        }
        let mut said = Said::default();
        event.record(&mut said);
        let meta = event.metadata();
        let line = format!(
            "{} {}: {} [{}]",
            meta.level(),
            meta.target(),
            said.0,
            said.1
        );
        self.0.lock().unwrap().push(line);
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// What `f` gives, and what it logged on this thread meanwhile.
pub(crate) fn logged<T>(f: impl FnOnce() -> T) -> (T, Vec<String>) {
    let capture = Capture::default();
    let lines = capture.0.clone();
    let given = tracing::subscriber::with_default(capture, f);
    let lines = lines.lock().unwrap().clone();
    (given, lines)
}

/// A pipe of the test's own, made while no program is being started, so
/// that none inherits it.
fn a_pipe() -> (io::PipeReader, io::PipeWriter) {
    crate::alone("a test's pipe", AMPLE, io::pipe)
        .expect("the turn")
        .expect("a pipe")
}

/// The reading end of a pipe that does not end while the returned
/// writing end lives, as a program's input.
fn endless_input() -> (Stdio, io::PipeWriter) {
    let (reader, writer) = a_pipe();
    (Stdio::from(reader), writer)
}

#[test]
fn a_tool_is_run_to_its_end_with_what_it_printed() {
    let (ran, log) = logged(|| run(&mut sh("echo out; echo err >&2; exit 3"), AMPLE));
    let ran = ran.unwrap();
    assert_eq!(log, [""; 0], "an ordinary run says nothing");
    assert_eq!(ran.status.code(), Some(3), "a failure is a result too");
    assert_eq!(ran.stdout, b"out\n");
    assert_eq!(ran.stderr_text(), "err\n");
    assert_eq!(ran.stdout_text(), "out\n");
    assert!(!ran.leftover);
    assert!(!ran.held);
    assert!(!ran.cut);
    let ran = run(&mut sh("printf 'caf\\303\\251 \\377'"), AMPLE).unwrap();
    assert_eq!(ran.stdout_text(), "café \u{fffd}", "bytes that are no text");
}

#[test]
fn a_tool_has_nothing_to_read() {
    // `cat` ends at once on an input that is closed. These commands ask
    // for one that never ends, and both calls take it from them: a tool
    // that read it would sit there until its limit.
    let (input, _writer) = endless_input();
    let mut tool = sh("cat; echo done");
    tool.stdin(input);
    let ran = run(&mut tool, AMPLE).unwrap();
    assert_eq!(ran.stdout, b"done\n");
    let (input, _writer) = endless_input();
    let mut tool = sh("cat; exit 3");
    tool.stdin(input);
    assert_eq!(status(&mut tool, AMPLE).unwrap().code(), Some(3));
}

#[test]
fn a_tool_that_cannot_be_started_says_so() {
    let missing = "/no/such/dir/tool-for-ac-proc-tests";
    let e = run(&mut Command::new(missing), AMPLE).unwrap_err();
    assert!(
        matches!(&e, RunError::Start(io) if io.kind() == ErrorKind::NotFound),
        "{e:?}"
    );
    assert!(
        e.to_string().starts_with("it could not be started: "),
        "{e}"
    );
    let e = status(&mut Command::new(missing), AMPLE).unwrap_err();
    assert!(matches!(e, RunError::Start(_)), "{e:?}");
}

#[test]
fn a_hung_tool_is_stopped_at_its_limit() {
    let limit = Duration::from_millis(300);
    let began = Instant::now();
    let e = run(&mut sh(&format!("exec sleep {}", nap(1))), limit).unwrap_err();
    assert!(
        matches!(e, RunError::Unfinished { limit: l } if l == limit),
        "{e:?}"
    );
    assert_eq!(
        e.to_string(),
        "it did not finish within 0.3 s and was stopped"
    );
    assert!(began.elapsed() >= limit, "it had its whole limit");
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
    assert!(!sleeps(&nap(1)), "killed and waited on before the return");
}

#[test]
fn a_tool_that_ignores_requests_to_end_is_killed_all_the_same() {
    // A request to end is one that a program may ignore, and what it
    // starts ignores it too; a kill is no request.
    let limit = Duration::from_millis(300);
    let script = format!("trap '' TERM INT HUP; sleep {} & wait", nap(9));
    let e = run(&mut sh(&script), limit).unwrap_err();
    assert!(matches!(e, RunError::Unfinished { .. }), "{e:?}");
    assert!(gone_soon(&nap(9)), "and so is what it started");
}

#[test]
fn what_a_wrapper_started_is_stopped_with_it() {
    // The shell waits for a `sleep` of its own, which a kill of the shell
    // alone would leave running with both pipes in its hands.
    let limit = Duration::from_millis(300);
    let began = Instant::now();
    let e = run(&mut sh(&format!("sleep {} & wait", nap(2))), limit).unwrap_err();
    assert!(matches!(e, RunError::Unfinished { .. }), "{e:?}");
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
    assert!(gone_soon(&nap(2)), "the wrapper's own child was killed");
}

#[test]
fn a_chatty_tool_is_not_blocked_and_its_first_megabyte_is_kept() {
    // Three megabytes on one stream and a word on the other: neither a
    // full pipe nor a closed one ends the tool before its last line.
    let (ran, log) = logged(|| run(&mut sh("yes y | head -c 3000000; echo end >&2"), AMPLE));
    let ran = ran.unwrap();
    assert!(ran.status.success(), "{:?}", ran.status);
    assert_eq!(ran.stdout.len(), KEEP);
    assert!(ran.stdout.starts_with(b"y\ny\n"));
    assert_eq!(ran.stderr, b"end\n");
    assert!(ran.cut, "and the result says that there was more");
    assert_eq!(
        log,
        [
            "WARN ac_proc: not all that the tool printed was kept: an output was longer than \
          1048576 bytes, or could not be read to its end [sh]"
        ],
        "and so does the log, once"
    );
    // The other stream alone, and one byte too many.
    let script = format!("yes y | head -c {} >&2", KEEP + 1);
    let ran = run(&mut sh(&script), AMPLE).unwrap();
    assert_eq!((ran.stderr.len(), ran.cut), (KEEP, true));
    let script = format!("yes y | head -c {KEEP}");
    let (ran, log) = logged(|| run(&mut sh(&script), AMPLE));
    let ran = ran.unwrap();
    assert_eq!((ran.stdout.len(), ran.cut), (KEEP, false), "all of it");
    assert_eq!(log, [""; 0]);
}

#[test]
fn a_tool_whose_own_child_holds_its_output_is_not_waited_for() {
    // What `Command::output` waits thirty seconds for: the tool has
    // answered and exited, and its child sleeps on with the pipes.
    let began = Instant::now();
    let script = format!("echo answer; sleep {} &", nap(3));
    let (ran, log) = logged(|| run(&mut sh(&script), AMPLE));
    let ran = ran.unwrap();
    assert_eq!(
        log,
        [
            "WARN ac_proc: the tool has exited and one of its outputs was still open until its \
          process group was killed: most likely something that the tool had started was left \
          running, and is stopped now [sh]"
        ],
        "said once: a tool that answered and exited leaves nothing running as a rule"
    );
    assert!(ran.status.success());
    assert_eq!(ran.stdout, b"answer\n", "the whole answer");
    assert!(ran.leftover, "and the result says so too");
    assert!(
        !ran.held,
        "the child was the tool's own: killed, and the pipes ended"
    );
    assert!(began.elapsed() >= DRAIN, "the pipes had their time to end");
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
    assert!(gone_soon(&nap(3)), "nothing of the tool is left");
}

#[test]
fn a_tool_that_has_exited_keeps_its_id_until_its_group_was_killed() {
    // The tool answers and exits at once, and its own child sleeps on
    // with the pipes, so its group is killed a second later. For that
    // second the tool must stay unwaited: a process id that was waited on
    // is the system's to give away, and the kill names the group by it.
    let mut tool = sh(&format!("echo answer; sleep {} &", nap(12)));
    tool.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = start(&mut tool).unwrap();
    let pid = child.id();
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let deadline = Instant::now() + AMPLE;
    thread::scope(|scope| {
        let ran = scope.spawn(move || watch(child, out, err, deadline, AMPLE, OsStr::new("sh")));
        // Seen exited and unwaited: when first, and when last.
        let mut seen: Option<(Instant, Instant)> = None;
        while !ran.is_finished() {
            if exited_unwaited(pid) {
                let now = Instant::now();
                seen = Some((seen.map_or(now, |(first, _)| first), now));
            }
            thread::sleep(Duration::from_millis(1));
        }
        let ran = ran.join().unwrap().unwrap();
        assert_eq!(ran.stdout, b"answer\n");
        assert!(ran.leftover && !ran.held);
        // Not for the moment between its exit and the next look at it
        // alone, which any way of asking leaves (ten milliseconds at the
        // most), but until the kill, a second later. A tenth of a second
        // tells the two apart, also where this thread gets to look only
        // now and then.
        let unwaited_for = seen.map(|(first, last)| last.duration_since(first));
        assert!(
            unwaited_for.is_some_and(|span| span >= Duration::from_millis(100)),
            "the tool was waited on before its group was killed: it was seen exited and \
             unwaited for {unwaited_for:?}"
        );
    });
    assert!(reaped(pid), "and it is waited on at the return");
    assert!(gone_soon(&nap(12)));
}

/// Runs a tool that prints a line on each of its outputs, one of which
/// (`stdout` or the other) goes into a pipe of the test's making whose
/// writing end the test keeps until the run has returned: a holder that
/// is none of the tool's and that no kill of its group reaches, as a
/// program is that inherited the pipe when it was started in the same
/// instant. Checks what holds of either stream.
fn held_by_a_stranger(stdout: bool) {
    let (reader, writer) = a_pipe();
    let mut tool = sh("echo answer; echo aside >&2");
    tool.stdin(Stdio::null());
    if stdout {
        tool.stdout(writer.try_clone().unwrap())
            .stderr(Stdio::piped());
    } else {
        tool.stdout(Stdio::piped())
            .stderr(writer.try_clone().unwrap());
    }
    let mut child = start(&mut tool).unwrap();
    drop(tool);
    let pid = child.id();
    let began = Instant::now();
    let tool = OsStr::new("/opt/tools/lister");
    let (ran, log) = logged(|| {
        if stdout {
            let err = child.stderr.take();
            watch(child, Some(reader), err, began + AMPLE, AMPLE, tool)
        } else {
            let out = child.stdout.take();
            watch(child, out, Some(reader), began + AMPLE, AMPLE, tool)
        }
    });
    let ran = ran.unwrap();
    assert!(ran.held, "the pipe never ended");
    assert!(!ran.leftover, "and the kill of the group did not end it");
    assert_eq!(
        log,
        [
            "WARN ac_proc: the tool has exited and its process group was killed, yet one of its \
          outputs is still open: a process outside that group holds it; what the tool printed \
          was read without waiting for that process [/opt/tools/lister]"
        ],
        "said once, with the tool's name and nothing of its arguments"
    );
    assert!(ran.status.success());
    assert_eq!(ran.stdout, b"answer\n", "the answer is whole");
    assert_eq!(ran.stderr, b"aside\n", "on either stream");
    assert!(!ran.cut);
    assert!(began.elapsed() >= DRAIN * 2, "it was given both waits");
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
    assert!(reaped(pid), "the tool is waited on all the same");
    drop(writer);
}

#[test]
fn a_stranger_holding_the_output_does_not_keep_the_answer() {
    held_by_a_stranger(true);
}

#[test]
fn a_stranger_holding_the_other_output_does_not_keep_the_answer() {
    held_by_a_stranger(false);
}

#[test]
fn status_gives_the_exit_and_keeps_the_limit() {
    assert_eq!(status(&mut sh("exit 7"), AMPLE).unwrap().code(), Some(7));
    assert!(status(&mut sh(":"), AMPLE).unwrap().success());
    let limit = Duration::from_millis(300);
    let began = Instant::now();
    let e = status(&mut sh(&format!("sleep {} & wait", nap(4))), limit).unwrap_err();
    assert!(
        matches!(e, RunError::Unfinished { limit: l } if l == limit),
        "{e:?}"
    );
    assert!(began.elapsed() >= limit, "it had its whole limit");
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
    assert!(gone_soon(&nap(4)), "with what it started");
}

#[test]
fn status_closes_an_output_that_was_piped() {
    // Nobody reads it: the tool is not left to block on a full pipe
    // until its limit, it is told that the pipe is gone. Three megabytes
    // are far more than a pipe holds.
    let mut tool = sh("sleep 0.3; yes y | head -c 3000000; exit 5");
    tool.stdout(Stdio::piped());
    let began = Instant::now();
    let exit = status(&mut tool, AMPLE).unwrap();
    assert_eq!(exit.code(), Some(5), "it ran to its own end");
    assert!(began.elapsed() < AMPLE, "after {:?}", began.elapsed());
}

/// The times at which a poll that never answers was asked until
/// `deadline`.
fn asked_until(deadline: Instant) -> Vec<Instant> {
    let mut asked = Vec::new();
    let answer = wait_until(
        || {
            asked.push(Instant::now());
            assert!(asked.len() < 100_000, "the wait does not give up");
            Ok(None::<()>)
        },
        deadline,
    );
    assert!(matches!(answer, Ok(None)));
    asked
}

#[test]
fn a_wait_asks_until_it_has_an_answer() {
    let mut asked = 0;
    let answer = wait_until(
        || {
            asked += 1;
            Ok((asked == 3).then_some("done"))
        },
        Instant::now() + AMPLE,
    );
    assert_eq!(answer.unwrap(), Some("done"));
    assert_eq!(asked, 3);
}

#[test]
fn a_wait_asks_once_more_at_its_deadline_and_then_gives_up() {
    let deadline = Instant::now() + Duration::from_millis(60);
    let asked = asked_until(deadline);
    assert!(asked.len() >= 2, "{} askings", asked.len());
    assert!(
        *asked.last().unwrap() >= deadline,
        "the last asking is not before the deadline"
    );
    // It pauses between two askings: some ten of them in that time,
    // where a wait that did not pause would ask many thousand times.
    assert!(asked.len() < 50, "{} askings", asked.len());
}

/// The pauses of a wait that gets no answer in the `time` it has, by a
/// clock that only those pauses move, and how often it asked.
fn pauses_within(time: Duration) -> (Vec<Duration>, usize) {
    let began = Instant::now();
    let clock = Cell::new(began);
    let mut pauses = Vec::new();
    let mut asked = 0;
    let answer = wait_until_by(
        || {
            asked += 1;
            assert!(asked < 1000, "the wait does not give up");
            Ok(None::<()>)
        },
        began + time,
        || clock.get(),
        |pause| {
            pauses.push(pause);
            clock.set(clock.get() + pause);
        },
    );
    assert!(matches!(answer, Ok(None)));
    (pauses, asked)
}

#[test]
fn a_wait_pauses_longer_each_time_and_never_past_its_deadline() {
    let ms = Duration::from_millis;
    // Twice as long each time from one millisecond up to ten, and ten
    // from there on. It asks after each pause, so once at the deadline.
    assert_eq!(
        pauses_within(ms(45)),
        ([1, 2, 4, 8, 10, 10, 10].map(ms).to_vec(), 8)
    );
    // The last pause is as long as the time that is left, and no longer.
    assert_eq!(pauses_within(ms(20)), ([1, 2, 4, 8, 5].map(ms).to_vec(), 6));
    assert_eq!(
        pauses_within(Duration::from_micros(2500)),
        (vec![ms(1), Duration::from_micros(1500)], 3)
    );
    // With no time there is no pause: it asks once.
    assert_eq!(pauses_within(Duration::ZERO), (vec![], 1));
}

#[test]
fn an_answer_that_came_during_the_last_pause_still_counts() {
    let began = Instant::now();
    let deadline = began + Duration::from_millis(20);
    let clock = Cell::new(began);
    let answer = wait_until_by(
        || Ok((clock.get() >= deadline).then_some("late")),
        deadline,
        || clock.get(),
        |pause| clock.set(clock.get() + pause),
    );
    assert_eq!(answer.unwrap(), Some("late"));
}

#[test]
fn a_wait_whose_deadline_has_passed_asks_exactly_once() {
    assert_eq!(asked_until(Instant::now()).len(), 1);
    let mut asked = 0;
    let answer = wait_until(
        || {
            asked += 1;
            Ok(Some(asked))
        },
        Instant::now(),
    );
    assert_eq!(answer.unwrap(), Some(1), "and takes the answer it gets");
}

#[test]
fn a_wait_passes_on_an_error_at_once() {
    let mut asked = 0;
    let answer: io::Result<Option<()>> = wait_until(
        || {
            asked += 1;
            Err(io::Error::other("not this process's child"))
        },
        Instant::now() + AMPLE,
    );
    assert_eq!(answer.unwrap_err().to_string(), "not this process's child");
    assert_eq!(asked, 1);
}

#[test]
fn a_program_is_asked_for_its_exit_without_being_waited_on() {
    let mut child = start(&mut sh("exit 9")).unwrap();
    let pid = child.id();
    let exited = wait_until(
        || Ok(has_exited(&mut child)?.then_some(())),
        Instant::now() + AMPLE,
    );
    assert_eq!(exited.unwrap(), Some(()));
    assert!(has_exited(&mut child).unwrap(), "asked again, the same");
    assert!(!reaped(pid), "it is still there to be waited on");
    assert_eq!(child.wait().unwrap().code(), Some(9), "with its exit");
    assert!(reaped(pid));
    // Waited on, it is no child of this process's any more, and the
    // answer says so in a way that tells it from every other failure.
    let gone = has_exited(&mut child).unwrap_err();
    assert!(not_ours(&gone), "{gone:?}");
    let no_such_process = rustix::io::Errno::SRCH.raw_os_error();
    for other in [
        io::Error::other("the program's id is none of a process"),
        io::ErrorKind::PermissionDenied.into(),
        io::Error::from_raw_os_error(no_such_process),
    ] {
        assert!(!not_ours(&other), "{other:?}");
    }
    // One that runs has not exited, and is none the worse for the asking.
    let mut child = start(&mut sh("sleep 0.3; exit 4")).unwrap();
    assert!(!has_exited(&mut child).unwrap());
    assert_eq!(child.wait().unwrap().code(), Some(4));
}

/// A shell that has left a `sleep` of `seconds` in its process group,
/// with none of its pipes, and has exited and been waited on behind the
/// back of whoever is to watch it: by the system's own call, so that the
/// standard library still takes it for a child to wait on.
fn waited_on_behind_the_back(seconds: &str) -> Child {
    let mut tool = sh(&format!("sleep {seconds} </dev/null >/dev/null 2>&1 &"));
    tool.stdin(Stdio::null());
    let child = start(&mut tool).unwrap();
    let gone = waitid(WaitId::Pid(process(child.id())), WaitIdOptions::EXITED).unwrap();
    assert!(gone.is_some_and(|state| state.exited()), "the shell exits");
    let deadline = Instant::now() + AMPLE;
    while !sleeps(seconds) {
        assert!(Instant::now() < deadline, "the helper never ran");
        thread::sleep(Duration::from_millis(20));
    }
    child
}

#[test]
fn a_child_that_something_else_waited_on_is_not_signalled_by_its_id() {
    // Once a child has been waited on, its id is the system's to give to
    // another program, and a kill of "its group" could meet that one. A
    // helper left in the group stands for that program here: it must
    // come untouched through a run and through a wait that find their
    // child gone.
    for (n, run) in [(5, true), (15, false)] {
        let helper = nap(n);
        let child = waited_on_behind_the_back(&helper);
        let e = if run {
            let (out, err) = (None::<io::Empty>, None::<io::Empty>);
            let deadline = Instant::now() + AMPLE;
            watch(child, out, err, deadline, AMPLE, OsStr::new("sh")).unwrap_err()
        } else {
            await_exit(child, AMPLE).unwrap_err()
        };
        assert!(matches!(&e, RunError::Watch(e) if not_ours(e)), "{e:?}");
        // A kill takes effect when its target next runs: time for one
        // that was sent to show.
        thread::sleep(Duration::from_millis(200));
        assert!(
            sleeps(&helper),
            "a group was signalled by an id that was no longer the child's"
        );
        crate::tests::end_sleep(&helper);
    }
}

/// A child that is killed, its group too, and waited on when this is
/// dropped, so that a failed assertion leaves no stopped program behind.
struct Kept(Option<Child>);

impl Drop for Kept {
    fn drop(&mut self) {
        if let Some(child) = self.0.take() {
            stop(child, REAP);
        }
    }
}

/// Sets its flag when dropped: at the end of a test's body, and when
/// the body fails.
struct Over<'a>(&'a AtomicBool);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[test]
fn a_program_that_is_only_stopped_has_not_exited() {
    let child = start(&mut sh(&format!("exec sleep {}", nap(13)))).unwrap();
    let pid = child.id();
    let mut kept = Kept(Some(child));
    let child = kept.0.as_mut().expect("just put there");
    // A question that waited for the stopped child's exit would wait for
    // ever, and this test with it. So the child is killed should the
    // body not be over in time: the question then has its answer, and
    // the body fails on it. The child stays unwaited all the while (the
    // body only asks), so its id is its own when the kill names it.
    let over = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let until = Instant::now() + AMPLE;
            while !over.load(Ordering::SeqCst) {
                if Instant::now() >= until {
                    kill_group(pid);
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
        });
        let _over = Over(&over);
        stopped_is_not_exited(child, pid);
    });
    drop(kept);
    assert!(reaped(pid), "waited on at the end");
}

/// The body of [`a_program_that_is_only_stopped_has_not_exited`], for
/// `child`, a `sleep` that runs as process `pid` and leads its group;
/// it is left killed and unwaited.
fn stopped_is_not_exited(child: &mut Child, pid: u32) {
    use rustix::process::{Signal, kill_process};
    kill_process(process(pid), Signal::STOP).unwrap();
    // The stop has happened once the system tells of it to one who asks
    // for stops.
    let stops = WaitIdOptions::STOPPED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    let state = wait_until(
        || Ok(waitid(WaitId::Pid(process(pid)), stops)?),
        Instant::now() + AMPLE,
    )
    .unwrap()
    .expect("the system tells of the stop");
    assert!(state.stopped());
    assert!(!is_an_end(&state), "a stop is no end");
    // Asked for its exit it has none, however often: a system that
    // answers that question for a stopped child is not believed.
    for _ in 0..20 {
        assert!(!has_exited(child).unwrap(), "stopped, not gone");
        thread::sleep(Duration::from_millis(10));
    }
    kill_process(process(pid), Signal::CONT).unwrap();
    assert!(!has_exited(child).unwrap(), "going on, not gone");
    // What an end looks like: here, by a signal.
    kill_group(pid);
    let exits = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    let state = wait_until(
        || Ok(waitid(WaitId::Pid(process(pid)), exits)?),
        Instant::now() + AMPLE,
    )
    .unwrap()
    .expect("a killed program ends");
    assert!(state.killed() && is_an_end(&state), "killed is an end");
    assert!(has_exited(child).unwrap());
}

#[test]
fn a_stop_kills_the_child_and_waits_for_it() {
    let child = start(&mut sh(&format!("exec sleep {}", nap(6)))).unwrap();
    let pid = child.id();
    stop(child, AMPLE);
    assert!(reaped(pid), "gone and waited on at the return");
}

#[test]
fn a_child_is_waited_for_until_it_is_gone() {
    // No kill here: the child ends by itself after a while, and the wait
    // lasts that while.
    let began = Instant::now();
    let child = start(&mut sh("sleep 0.4")).unwrap();
    let pid = child.id();
    reap_within(child, AMPLE);
    assert!(
        began.elapsed() >= Duration::from_millis(400),
        "it returned after {:?}",
        began.elapsed()
    );
    assert!(reaped(pid));
}

#[test]
fn a_child_that_is_not_gone_in_time_is_left_to_a_thread_that_waits() {
    // With no time to wait, the child is handed on while it still runs;
    // once it has ended by itself it must not stay a zombie.
    let child = start(&mut sh("sleep 0.4")).unwrap();
    let pid = child.id();
    reap_within(child, Duration::ZERO);
    let deadline = Instant::now() + AMPLE;
    while !reaped(pid) {
        assert!(
            Instant::now() < deadline,
            "process {pid} was never waited on"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn only_the_group_that_is_named_is_killed() {
    // Judged by the group that a kill would name and never by trying: a
    // fault here would end this test run, and with id 1 everything else
    // of the user's.
    assert!(group_of(0).is_none(), "0 names the caller's own group");
    assert!(group_of(1).is_none(), "1 names every process");
    let largest = i32::MAX.unsigned_abs();
    assert!(
        group_of(largest + 1).is_none() && group_of(u32::MAX).is_none(),
        "no process has such an id, and the system would read another in it"
    );
    let named = |leader| group_of(leader).map(|group| group.as_raw_nonzero().get());
    assert_eq!(named(2), Some(2));
    assert_eq!(named(largest), Some(i32::MAX));
    let (mut one, mut other) = (
        start(&mut sh(&format!("sleep {} & wait", nap(7)))).unwrap(),
        start(&mut sh(&format!("sleep {} & wait", nap(8)))).unwrap(),
    );
    // Each shell must have started its `sleep` for the kill to mean
    // anything.
    let deadline = Instant::now() + AMPLE;
    while !(sleeps(&nap(7)) && sleeps(&nap(8))) {
        assert!(Instant::now() < deadline, "the stand-ins never started");
        thread::sleep(Duration::from_millis(20));
    }
    kill_group(one.id());
    assert!(gone_soon(&nap(7)), "the whole group");
    assert!(sleeps(&nap(8)), "and no other");
    let _ = one.wait();
    kill_group(other.id());
    assert!(gone_soon(&nap(8)));
    let _ = other.wait();
}

/// A path for a temporary file or folder of one test. Every call gives
/// another, by a counter: two tests that start in the same instant would
/// otherwise share a name.
pub(crate) fn scratch(name: &str) -> std::path::PathBuf {
    /// Calls so far.
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let n = CALLS.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("ac-proc-{}-{n}-{name}", std::process::id()))
}
