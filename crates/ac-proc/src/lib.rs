//! Starting other programs: one at a time, and never waiting on one for
//! ever.
//!
//! # Theory
//!
//! A program that this process starts inherits every file descriptor of
//! the process that is not marked close-on-exec. The standard library
//! marks all it opens. Linux lets it do so in the call that opens
//! (`pipe2`, `SOCK_CLOEXEC`); macOS has no such call for a pipe: there the
//! pipe is made by one system call and marked by two more. A program that
//! another thread starts between those calls inherits both ends of the
//! pipe, and keeps them for as long as it lives.
//!
//! The pipes in question are the ones the standard library makes when it
//! starts a program whose output is to be read. Their reader learns that
//! the program is done from the end of the pipe, and the pipe ends only
//! when every copy of its writing end is closed. So when a long-lived
//! program (the encoder, the detector sidecar, `caffeinate`) has inherited
//! the pipe of a tool that printed its answer and exited long ago, whoever
//! reads that answer to its end waits for as long as the long-lived
//! program runs: `Command::output` does, and with it an output's start,
//! which asks ffmpeg for its encoders first.
//!
//! This is most likely what a Mac showed once: a Start that stayed
//! "starting" until the session's own `caffeinate`, started in the same
//! instant as ffmpeg's first question, was ended. The gap is in the
//! standard library's sources and fits every number of that run; the run
//! itself was not made to happen again.
//!
//! Two rules take this away, each sufficient where it applies:
//!
//! 1. **One at a time.** [`spawn`] lets one program be started at a time
//!    (the `gate` module): while the standard library's own spawn runs,
//!    in which a program's pipes are both made and marked, no other start
//!    begins. Every program of the workspace is started through it, so
//!    none is started while the pipes of another are unmarked, and none
//!    inherits them. (Go's `syscall.ForkLock` is the same idea.) Clippy
//!    keeps the rule: `clippy.toml` disallows `Command::spawn`,
//!    `Command::output` and `Command::status` everywhere, the tests
//!    included. The lint is expected by [`spawn_within`], by the few
//!    places in this crate's tests that measure against the standard
//!    library, and by the app's build script, a program of one thread
//!    that asks `git` a question and starts nothing else.
//! 2. **A program's exit is its end, not the end of its pipes.** [`run()`]
//!    gives a tool a time limit and reads its output on threads of their
//!    own. Once the tool has exited, all it wrote is in its pipes, so the
//!    readers are given [`DRAIN`] to fetch it; a pipe that is still open
//!    then is held by someone else, and what was read is the answer. This
//!    covers what the first rule cannot: a program started by a library
//!    that knows nothing of it, and a tool's own child that kept its
//!    output open.
//!
//! # What a turn costs
//!
//! A start waits while another is under way: about a millisecond as a
//! rule, since a turn lasts for the standard library's spawn and nothing
//! else. The system may take far longer over a spawn (a program on a
//! drive that stopped answering, a first launch that is checked at
//! length), and safe Rust has no way to end one that it does not finish.
//! So the wait for a turn has a limit: [`TURN`] for [`spawn`], [`run()`]
//! and [`status`], and what the caller says for [`spawn_within`], which
//! is for a thread that cannot wait that long (the engine thread, when it
//! takes its keep-awake hold). A start whose wait is over fails with
//! [`Busy`], which names the start it waited for. It never goes ahead
//! regardless. [`alone`] gives the same turn to code that makes a pipe or
//! a socket by hand.
//!
//! An output's start also takes its keep-awake hold before the helper
//! exists that starts ffmpeg, so that the engine thread does not meet
//! that start at all.
//!
//! Ending a program needs no turn: a kill is a system call
//! ([`kill_group`]), so a stop never waits for a start.
//!
//! # What is not covered
//!
//! Sockets have the same gap on macOS (`socket` and `accept`, then the
//! mark). The workspace's one socket is the encoder's sound input on the
//! loopback address: its port is the system's choice and used once, and
//! its writer ends the sound by shutting the connection down, which the
//! reader sees whoever else holds the socket.
//!
//! A test that starts this workspace's own app and reads its output to
//! the end (`Child::wait_with_output`) still waits for the end of a pipe.
//! That is what such a test is for: an app that left a program behind
//! with its output in hand is a fault the test should not pass.
//!
//! # Process groups
//!
//! On Unix [`run()`] and [`status`] start their program in a process group
//! of its own. A tool may be a wrapper script whose children hold its
//! output open or outlive it, so at the limit the whole group is killed
//! ([`kill_group`]), not the tool alone.
//!
//! A group of its own also takes the tool out of the terminal's hands. An
//! interrupt typed there does not reach it: it runs to its end or its
//! limit, and to its own end when this process is gone first. And a
//! program in such a group may not read the terminal (the system stops
//! one that tries), so both calls give their program nothing to read.
//!
//! # Invariants
//!
//! * No program is started through this crate while another such start
//!   is under way: the pipes the standard library makes for a program
//!   are inherited by that program alone.
//! * A start waits for another for at most its turn's limit. Beyond that
//!   wait and the system's own spawn, [`run()`] returns within its limit,
//!   twice [`DRAIN`] and [`REAP`], and [`status`] within its limit and
//!   [`REAP`], whatever the program or anyone holding its pipes does.
//! * A program stopped at its limit has been sent a kill, its group too,
//!   and is waited on: by the caller when it dies within [`REAP`], which
//!   a killed program does, else by a thread of its own, so none is left
//!   a zombie.
//! * No lock is held while a program is started, runs, is waited for or
//!   is read.
//! * [`run()`] keeps at most [`KEEP`] bytes of each output and says when
//!   that is not all ([`Finished::cut`]): the beginning of an answer is
//!   never given for all of it.
//! * [`run()`] and [`status`] change the command they are given, and the
//!   change stays: nothing to read, a process group of its own, and for
//!   [`run()`] both outputs piped.

mod gate;
mod read;
mod run;

use std::ffi::OsStr;
use std::io;
use std::process::{Child, Command, ExitStatus};
use std::time::Duration;

pub use gate::Busy;
use gate::Gate;
pub use run::{
    DRAIN, Finished, KEEP, REAP, RunError, has_exited, kill_group, not_ours, run, status,
};

/// The limit for a program that is trusted to end by itself: ten minutes,
/// far beyond what any tool of the workspace's tests takes, so that it
/// only ever ends a run that hangs.
pub const PATIENCE: Duration = Duration::from_secs(600);

/// How long a start waits for another that is under way before it fails
/// with [`Busy`]. A start takes about a millisecond, and tens of them on
/// a machine with every processor busy, so ten seconds are only ever over
/// when the system does not finish a spawn.
pub const TURN: Duration = Duration::from_secs(10);

/// The gate that every start goes through; see the crate docs.
static GATE: Gate = Gate::new();

/// Starts `command` as it is configured, as `Command::spawn` does, while
/// no other program of this process is being started; see the crate docs.
/// Waits at most [`TURN`] for a start that is under way, and fails with
/// [`Busy`] (as an error of kind `ResourceBusy`) when it is under way
/// even then.
///
/// The child is the caller's: to wait for, to read and to end.
pub fn spawn(command: &mut Command) -> io::Result<Child> {
    spawn_within(command, TURN)
}

/// [`spawn`] with a wait of at most `turn` for a start that is under way:
/// for a thread that must not stand still for [`TURN`].
#[expect(
    clippy::disallowed_methods,
    reason = "the one start that every other goes through"
)]
pub fn spawn_within(command: &mut Command, turn: Duration) -> io::Result<Child> {
    let program = command.get_program().to_owned();
    GATE.during(&program, turn, || command.spawn())?
}

/// Runs `f` while no program is being started through this crate, as a
/// start itself runs, after a wait of at most `wait` for a start that is
/// under way. `what` is what a start that waits too long for `f` names
/// as the one it waited for.
///
/// For code that makes a pipe or a socket by hand and wants no program
/// to inherit it unmarked, and for tests of what a start does while
/// another is under way: a start through this crate inside `f` waits for
/// the end of `f`, and so fails with [`Busy`] when its wait is over.
pub fn alone<T>(what: &str, wait: Duration, f: impl FnOnce() -> T) -> Result<T, Busy> {
    GATE.during(OsStr::new(what), wait, f)
}

/// `Command`'s own three ways to start a program, through this crate: for
/// the workspace's tests, and for callers with no limit of their own to
/// give. Each takes the place of the standard library's call that
/// `clippy.toml` disallows, and gives the same result where the program
/// ends by itself and reads nothing.
pub trait Guarded {
    /// [`spawn`], for `Command::spawn`.
    fn start(&mut self) -> io::Result<Child>;
    /// [`status`] within [`PATIENCE`], for `Command::status`. Unlike that
    /// call it gives the program nothing to read, whatever the command
    /// was told.
    fn finish(&mut self) -> io::Result<ExitStatus>;
    /// [`run()`] within [`PATIENCE`], for `Command::output`. Unlike that
    /// call it reads both outputs whatever the command was told to do
    /// with them, and gives the program nothing to read. It fails where
    /// [`run()`] only says so: when what was kept of an output is not all
    /// of it ([`Finished::cut`]), rather than give a beginning for the
    /// whole, and when an output was still open after the program had
    /// exited, whether the kill of its process group ended it
    /// ([`Finished::leftover`]) or not even that ([`Finished::held`]).
    /// `Command::output` waits for whoever holds such an output, so a
    /// test that used it failed to end while a program was left behind;
    /// a test that went on with the answer would no longer notice.
    fn answer(&mut self) -> io::Result<Finished>;
}

impl Guarded for Command {
    fn start(&mut self) -> io::Result<Child> {
        spawn(self)
    }

    fn finish(&mut self) -> io::Result<ExitStatus> {
        Ok(status(self, PATIENCE)?)
    }

    fn answer(&mut self) -> io::Result<Finished> {
        let finished = run(self, PATIENCE)?;
        if finished.cut {
            return Err(io::Error::other(format!(
                "not all that it printed was kept: an output was longer than {KEEP} bytes, or \
                 could not be read to its end"
            )));
        }
        if finished.leftover {
            return Err(io::Error::other(
                "one of its outputs was still open after it had exited, until its process \
                 group was killed: most likely it left a program of its own running, which \
                 is stopped now",
            ));
        }
        if finished.held {
            return Err(io::Error::other(
                "one of its outputs was still open after it had exited and its process group \
                 was killed: a process outside that group holds it",
            ));
        }
        Ok(finished)
    }
}

impl From<RunError> for io::Error {
    /// The system's own error where there is one, and a timeout for a
    /// program that was stopped at its limit.
    fn from(e: RunError) -> Self {
        match e {
            RunError::Start(e) | RunError::Watch(e) => e,
            RunError::Unfinished { .. } => io::Error::new(io::ErrorKind::TimedOut, e.to_string()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
