//! Running a tool to its end, or to its limit.
//!
//! # Theory
//!
//! [`run`] and [`status`] wait for a tool's **exit**, by asking for it in
//! short steps until the limit ([`wait_until`]), and stop a tool that is
//! still running then ([`stop`]). Neither waits for the end of a pipe, for
//! the reason the crate docs give: a pipe ends when its last holder closes
//! it, and that need not be the tool.
//!
//! [`run`] reads both of the tool's outputs while it waits
//! ([`Reader`]). When the tool has exited, everything it wrote is in the
//! pipes or read already, and the readers get [`DRAIN`] to reach the end.
//! When they do not, someone still holds a pipe. That may be something
//! the tool itself started, so the tool's process group is killed, which
//! closes the pipes if so ([`Finished::leftover`]), and the readers get
//! [`DRAIN`] once more. A pipe that is open even then is held from
//! outside the group ([`Finished::held`]): by a process that left the
//! group, or by one that inherited the pipe, which a program started
//! around the crate's gate can. What the tool wrote has been read all the
//! same, since a reader with a second to itself empties a pipe many times
//! over. Either way the run says so in the log, as a warning, and goes
//! on: without the process that holds the pipe, or having stopped what
//! the tool left running.
//!
//! That a pipe ended after the kill is what a run sees; that the kill ended
//! it is concluded. A reader that an overloaded machine kept from running
//! for the whole of [`DRAIN`], or a holder outside the group that let go in
//! the moment after the kill, looks the same, so the warning says "most
//! likely".
//!
//! # A process id after the exit
//!
//! A process group is named by the process id of its leader, here the
//! tool. Once the tool has been waited on, the system may give that id to
//! a new process, and a kill of "the tool's group" could then meet a
//! stranger. So [`run`] asks for the exit in a way that leaves the tool
//! unwaited ([`has_exited`]): for as long as that lasts the id is the
//! tool's, and its group's. Only after the readers have ended, or the
//! group was killed for them, is the tool waited on.
//!
//! The answer to that question counts only when it tells of an end: an
//! exit, or a signal that ended the tool. A tool that a signal has
//! stopped for the time being has not exited, and is not taken for gone
//! should a system answer for it all the same, nor on any other answer
//! that tells of no end: it runs on to its limit like any tool that is
//! slow.
//!
//! # Invariants
//!
//! * A tool that could not be watched (its state cannot be read) is not
//!   signalled and is left running: it is no longer this process's child,
//!   so its id may name another program by now.
//! * [`kill_group`] signals no group but the one named: never this
//!   process's own (id 0), never every process (id 1), and no id that is
//!   none of a process.
//! * A group is killed only while its leader is unwaited: at the limit,
//!   and after the exit as the section above says.

use std::ffi::OsStr;
use std::io;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use thiserror::Error;

pub use crate::read::KEEP;
use crate::read::Reader;

/// How long the readers of a tool that has exited are given to reach the
/// end of its output, before the pipe is taken as held by someone else;
/// see the module docs.
pub const DRAIN: Duration = Duration::from_secs(1);

/// How long a killed program is waited for by its caller before a thread
/// of its own waits instead. A killed program is gone in well under a
/// millisecond; one that is not sits in a system call that cannot be
/// interrupted, such as a read from a drive that stopped answering.
pub const REAP: Duration = Duration::from_secs(1);

/// The target of the crate's log lines.
const TARGET: &str = "ac_proc";

/// The first pause between two looks at a program, doubled after each up
/// to [`LONGEST_PAUSE`]: a tool that answers in a millisecond is not kept
/// waiting, and one that takes seconds costs no processor time.
const FIRST_PAUSE: Duration = Duration::from_millis(1);

/// The longest pause between two looks at a program.
const LONGEST_PAUSE: Duration = Duration::from_millis(10);

/// What a tool printed and how it exited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    /// How it exited.
    pub status: ExitStatus,
    /// The first [`KEEP`] bytes of its standard output.
    pub stdout: Vec<u8>,
    /// The first [`KEEP`] bytes of its standard error.
    pub stderr: Vec<u8>,
    /// One of its outputs was still open [`DRAIN`] after it had exited,
    /// and ended when its process group was killed for that: most likely
    /// something that the tool had started was left running, and is
    /// stopped now; see the module docs.
    pub leftover: bool,
    /// One of its outputs was still open [`DRAIN`] after it had exited,
    /// and [`DRAIN`] after its process group was killed for that: a
    /// process outside the group holds it; see the module docs.
    pub held: bool,
    /// What is here is not all that it wrote: an output was longer than
    /// [`KEEP`], and this is its beginning, or an output could not be
    /// read to its end.
    pub cut: bool,
}

impl Finished {
    /// Its standard output as text, with what is not UTF-8 replaced.
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Its standard error as text, with what is not UTF-8 replaced.
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Why a tool has no result.
#[derive(Debug, Error)]
pub enum RunError {
    /// It could not be started: the system refused, or the start of
    /// another program was under way for too long ([`crate::Busy`], an
    /// error of kind `ResourceBusy`).
    #[error("it could not be started: {0}")]
    Start(#[source] io::Error),
    /// It was still running at the limit and has been stopped.
    #[error("it did not finish within {} s and was stopped", limit.as_secs_f64())]
    Unfinished {
        /// The limit it was given.
        limit: Duration,
    },
    /// It was started, but its state could not be read (it is left
    /// running then, unsignalled: see the module docs) or no thread could
    /// be had to read its outputs (it is stopped then).
    #[error("it could not be watched: {0}")]
    Watch(#[source] io::Error),
}

/// Runs `command` with nothing to read, collecting what it prints, for at
/// most `limit`; see the crate docs. A tool that is still running then is
/// stopped, with whatever it started. The limit is the tool's own time:
/// it counts from the tool's start, not from the call, which may have
/// waited for another program's start.
///
/// The exit status is the caller's to judge: a tool that failed has
/// finished too.
pub fn run(command: &mut Command, limit: Duration) -> Result<Finished, RunError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = start(command)?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let tool = command.get_program();
    watch(child, out, err, Instant::now() + limit, limit, tool)
}

/// Runs `command` with nothing to read, and its outputs as the command
/// says, for at most `limit` and returns how it exited, as
/// `Command::status` does without the limit. A program that is still
/// running then is stopped, with whatever it started. Nothing is read: an
/// output of the command that is piped is closed as soon as the program
/// has started, so a program that writes to it is told that nobody reads,
/// instead of blocking on a full pipe until the limit.
pub fn status(command: &mut Command, limit: Duration) -> Result<ExitStatus, RunError> {
    command.stdin(Stdio::null());
    let mut child = start(command)?;
    drop((child.stdout.take(), child.stderr.take()));
    await_exit(child, limit)
}

/// Waits for `child`, which leads its own process group, for at most
/// `limit` and returns how it exited. One that is still running then is
/// stopped ([`stop`]), and so is one for which the wait fails, unless the
/// failure says that it is no child of this process's any more
/// ([`not_ours`]): that one is not signalled by its id.
pub(crate) fn await_exit(mut child: Child, limit: Duration) -> Result<ExitStatus, RunError> {
    match wait_until(|| child.try_wait(), Instant::now() + limit) {
        Ok(Some(status)) => Ok(status),
        Ok(None) => {
            stop(child, REAP);
            Err(RunError::Unfinished { limit })
        }
        Err(e) => {
            if !not_ours(&e) {
                stop(child, REAP);
            }
            Err(RunError::Watch(e))
        }
    }
}

/// Starts `command` in a process group of its own.
pub(crate) fn start(command: &mut Command) -> Result<Child, RunError> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    crate::spawn(command).map_err(RunError::Start)
}

/// Waits for `child`, which leads its own process group, until `deadline`
/// while reading `out` and `err`, its two outputs; see the module docs.
/// `limit` is what the caller was promised, for the error's words, and
/// `tool` the program's name, for the log (its arguments are never
/// logged: they may hold a secret).
pub(crate) fn watch(
    mut child: Child,
    out: Option<impl io::Read + Send + 'static>,
    err: Option<impl io::Read + Send + 'static>,
    deadline: Instant,
    limit: Duration,
    tool: &OsStr,
) -> Result<Finished, RunError> {
    let readers = Reader::start(out).and_then(|out| Ok((out, Reader::start(err)?)));
    let (mut out, mut err) = match readers {
        Ok(readers) => readers,
        Err(e) => {
            stop(child, REAP);
            return Err(RunError::Watch(e));
        }
    };
    let exited = wait_until(|| Ok(has_exited(&mut child)?.then_some(())), deadline);
    match exited {
        Ok(Some(())) => {}
        Ok(None) => {
            stop(child, REAP);
            return Err(RunError::Unfinished { limit });
        }
        Err(e) => {
            // A child that the system no longer knows as this process's
            // is not signalled by its id; after any other failure of the
            // question it is stopped like one that did not end
            // (`not_ours`).
            if !not_ours(&e) {
                stop(child, REAP);
            }
            return Err(RunError::Watch(e));
        }
    }
    let mut ended = |within: Duration| {
        let by = Instant::now() + within;
        // Both are asked, so that both have the whole wait.
        let (out, err) = (out.ended_by(by), err.ended_by(by));
        out && err
    };
    // The tool has exited and is not waited on yet: its id still names
    // its group and nothing else.
    let open = !ended(DRAIN);
    let held = open && {
        kill_group(child.id());
        !ended(DRAIN)
    };
    let leftover = open && !held;
    let status = child.wait().map_err(RunError::Watch)?;
    let ((stdout, out_cut), (stderr, err_cut)) = (out.take(), err.take());
    let cut = out_cut || err_cut;
    let tool = tool.to_string_lossy();
    if leftover {
        tracing::warn!(
            target: TARGET,
            %tool,
            "the tool has exited and one of its outputs was still open until its process \
             group was killed: most likely something that the tool had started was left \
             running, and is stopped now"
        );
    }
    if held {
        tracing::warn!(
            target: TARGET,
            %tool,
            "the tool has exited and its process group was killed, yet one of its outputs is \
             still open: a process outside that group holds it; what the tool printed was read \
             without waiting for that process"
        );
    }
    if cut {
        tracing::warn!(
            target: TARGET,
            %tool,
            "not all that the tool printed was kept: an output was longer than {KEEP} bytes, \
             or could not be read to its end"
        );
    }
    Ok(Finished {
        status,
        stdout,
        stderr,
        leftover,
        held,
        cut,
    })
}

/// True once `child` has exited, without waiting on it: the process
/// stays the caller's to wait on (`Child::wait`), and until then its
/// process id, which is also the id of a group it leads, is given to no
/// other process. So a kill of that group in between cannot meet another
/// program's; see the module docs. A child that is only stopped has not
/// exited.
///
/// An error says as a rule that the system does not know `child` as a
/// child of this process, because it has been waited on already, after
/// which its id may be another program's. Nothing should be signalled by
/// that id then; [`not_ours`] tells that error from any other.
///
/// Where the system has no such question (anything but Unix), the child
/// is waited on here.
pub fn has_exited(child: &mut Child) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        let Some(pid) = process_of(child.id()) else {
            return Err(io::Error::other("the program's id is none of a process"));
        };
        let unwaited = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        Ok(waitid(WaitId::Pid(pid), unwaited)?.is_some_and(|state| is_an_end(&state)))
    }
    #[cfg(not(unix))]
    {
        Ok(child.try_wait()?.is_some())
    }
}

/// True when `e`, an error of [`has_exited`] or of a wait, says that the
/// system knows no such child of this process: it has been waited on
/// already, and its id may be another program's by now, so nothing should
/// be signalled by that id. Any other error says nothing of the kind: the
/// child is as likely still running and still this process's, and is
/// stopped like one that does not end.
pub fn not_ours(e: &io::Error) -> bool {
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(rustix::io::Errno::CHILD.raw_os_error())
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

/// True when `state`, the system's answer about a child that was asked
/// for its exit, tells of an end: the child exited, or a signal ended it
/// (with a core file or without). Nothing else is one. A child that is
/// only stopped has not exited: Linux does not answer that question for
/// one; macOS was once reported to, and a child taken for gone on such an
/// answer would have its group killed for the pipes it still holds, and
/// would then be waited for without a limit. Taken for running, it costs
/// its limit at most.
#[cfg(unix)]
fn is_an_end(state: &rustix::process::WaitIdStatus) -> bool {
    state.exited() || state.killed() || state.dumped()
}

/// Asks `poll` until it has an answer or `deadline` has passed, with a
/// growing pause between two askings, and once more at the deadline, so
/// that an answer which came during the last pause still counts.
pub(crate) fn wait_until<T>(
    poll: impl FnMut() -> io::Result<Option<T>>,
    deadline: Instant,
) -> io::Result<Option<T>> {
    wait_until_by(poll, deadline, Instant::now, thread::sleep)
}

/// [`wait_until`] by a clock and a pause that the caller gives: `now`
/// tells the time, and `pause` lets that much of it pass. No pause goes
/// past the deadline, so the pauses of a wait that gives up add up to the
/// time it had, however they grew.
fn wait_until_by<T>(
    mut poll: impl FnMut() -> io::Result<Option<T>>,
    deadline: Instant,
    now: impl Fn() -> Instant,
    mut pause: impl FnMut(Duration),
) -> io::Result<Option<T>> {
    let mut next = FIRST_PAUSE;
    loop {
        if let Some(answer) = poll()? {
            return Ok(Some(answer));
        }
        let left = deadline.saturating_duration_since(now());
        if left.is_zero() {
            return Ok(None);
        }
        pause(next.min(left));
        next = (next * 2).min(LONGEST_PAUSE);
    }
}

/// Stops `child`, which leads its own process group and has not been
/// waited on: kills the group and the child, and waits for the child
/// ([`reap_within`]).
pub(crate) fn stop(mut child: Child, reap: Duration) {
    kill_group(child.id());
    // The child by itself too, for where there are no process groups.
    let _ = child.kill();
    reap_within(child, reap);
}

/// Waits for `child` for at most `reap`. One that is not gone by then is
/// left to a thread of its own, which waits for as long as it takes.
pub(crate) fn reap_within(mut child: Child, reap: Duration) {
    if let Ok(None) = wait_until(|| child.try_wait(), Instant::now() + reap) {
        leave_to_a_reaper(child);
    }
}

/// Waits for `child` on a thread of its own, so that it is no zombie
/// once it dies. Without the thread it stays one until this process ends,
/// which the log then says.
fn leave_to_a_reaper(mut child: Child) {
    let reaper = thread::Builder::new()
        .name("ac-proc-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
    if let Err(e) = reaper {
        tracing::warn!(
            target: TARGET,
            "no thread could be had to wait for a program that was killed and is not gone \
             yet: {e}"
        );
    }
}

/// The process that `id` names, for the system's calls; none for 0 and
/// for what is no process id at all (above the largest one).
#[cfg(unix)]
fn process_of(id: u32) -> Option<rustix::process::Pid> {
    let raw = i32::try_from(id).ok()?;
    rustix::process::Pid::from_raw(raw)
}

/// The process group that `leader` leads, for a kill. None for the ids
/// that name no group of a child's: 0 is the caller's own group, 1 every
/// process the caller may signal, and a number above the largest process
/// id is none.
#[cfg(unix)]
fn group_of(leader: u32) -> Option<rustix::process::Pid> {
    process_of(leader).filter(|group| !group.is_init())
}

/// Kills every process of the group that `leader` leads, by the system's
/// own call; nothing where there are no process groups. A group that is
/// gone already, or that this process may not signal, is left as it is.
///
/// Call it only for a group this process made, and only while its leader
/// has not been waited on: see the module docs on process ids.
pub fn kill_group(leader: u32) {
    #[cfg(unix)]
    if let Some(group) = group_of(leader) {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    #[cfg(not(unix))]
    let _ = leader;
}

#[cfg(all(test, unix))]
pub(crate) mod tests;
