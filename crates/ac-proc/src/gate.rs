//! One start at a time, with a wait that ends.
//!
//! # Theory
//!
//! The crate's first rule is that no program is started while another
//! start is under way (see the crate docs). A mutex held across the start
//! would say that, and has two things against it. The standard library's
//! mutex cannot be waited for with a limit, so one start that the system
//! does not finish (a program on a drive that stopped answering, a first
//! launch that the system checks at length) would hold up every later
//! start for as long, the engine thread's among them. And the workspace
//! never holds a lock across I/O.
//!
//! So the gate keeps a note instead: which program's start is under way,
//! and since when. Its mutex is held only to read or write that note. A
//! start that finds another under way waits on a condition variable for
//! the note to be cleared, for as long as its caller allows and no
//! longer, and then fails with the other's name and age ([`Busy`]). A
//! start that cannot have its turn is an error that its caller can show;
//! one that went ahead regardless would bring back the fault that the
//! gate is for.
//!
//! The gate is not fair: of several starts that wait, any one gets the
//! turn that is given back. A turn lasts about a millisecond and the
//! app's starts are few, so a start that loses every time until its wait
//! is over does not happen in practice, and would be told as above.
//!
//! # Invariants
//!
//! * At most one [`Turn`] of a gate exists at a time.
//! * [`Gate::take`] returns within its wait, whatever the start that has
//!   the turn does.
//! * A turn ends when it is dropped, in a panic too, and every start that
//!   waits is woken.
//! * The mutex is never held across a start.

use std::ffi::{OsStr, OsString};
use std::io;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use thiserror::Error;

/// The start that has the turn.
#[derive(Debug)]
struct UnderWay {
    /// The program that is being started.
    program: OsString,
    /// When its start got the turn.
    since: Instant,
}

/// Why a start did not get its turn: another was still under way when its
/// wait was over.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "the start of another program ({program:?}) has not finished after {:.1} s, and programs \
     are started one at a time",
    under_way.as_secs_f64()
)]
pub struct Busy {
    /// The program whose start has the turn.
    pub program: OsString,
    /// How long that start has been under way.
    pub under_way: Duration,
}

impl From<Busy> for io::Error {
    /// The system's word for it: busy, which no other failure of a start
    /// is.
    fn from(busy: Busy) -> Self {
        io::Error::new(io::ErrorKind::ResourceBusy, busy)
    }
}

/// Lets one start through at a time; see the module docs.
#[derive(Debug)]
pub(crate) struct Gate {
    /// The start that has the turn, if any.
    under_way: Mutex<Option<UnderWay>>,
    /// Told whenever a turn has ended.
    ended: Condvar,
}

/// The turn to start one program. It ends when this is dropped.
#[derive(Debug)]
#[must_use = "the turn ends when this is dropped"]
pub(crate) struct Turn<'g> {
    /// The gate it is a turn of.
    gate: &'g Gate,
}

impl Gate {
    /// A gate that nobody has the turn of.
    pub(crate) const fn new() -> Self {
        Self {
            under_way: Mutex::new(None),
            ended: Condvar::new(),
        }
    }

    /// The note of who has the turn. A thread that panicked with it in
    /// hand was writing one value, so what it left is whole.
    fn note(&self) -> MutexGuard<'_, Option<UnderWay>> {
        self.under_way
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn to start `program`, after a wait of at most `wait` for a
    /// start that is under way. Fails when that start is still under way
    /// then.
    pub(crate) fn take(&self, program: &OsStr, wait: Duration) -> Result<Turn<'_>, Busy> {
        let (mut note, _) = self
            .ended
            .wait_timeout_while(self.note(), wait, |under_way| under_way.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(other) = note.as_ref() {
            return Err(Busy {
                program: other.program.clone(),
                under_way: other.since.elapsed(),
            });
        }
        *note = Some(UnderWay {
            program: program.to_owned(),
            since: Instant::now(),
        });
        Ok(Turn { gate: self })
    }

    /// Runs `start` with the turn for `program`, which ends when `start`
    /// returns or panics. Fails as [`Gate::take`] does, and `start` is
    /// not run then.
    pub(crate) fn during<T>(
        &self,
        program: &OsStr,
        wait: Duration,
        start: impl FnOnce() -> T,
    ) -> Result<T, Busy> {
        let _turn = self.take(program, wait)?;
        Ok(start())
    }
}

impl Drop for Turn<'_> {
    /// Ends the turn and wakes every start that waits for one: each looks
    /// at the note again, and one of them finds it clear.
    fn drop(&mut self) {
        *self.gate.note() = None;
        self.gate.ended.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;

    use super::*;

    /// Long enough for a thread to get its turn on a busy machine.
    const AMPLE: Duration = Duration::from_secs(20);

    /// A program's name.
    fn name(s: &str) -> &OsStr {
        OsStr::new(s)
    }

    #[test]
    fn a_free_gate_gives_the_turn_at_once_and_again_once_it_is_back() {
        let gate = Gate::new();
        let first = gate.take(name("one"), Duration::ZERO).unwrap();
        drop(first);
        let second = gate.take(name("two"), Duration::ZERO).unwrap();
        // While it is out, nobody else has it, however they ask.
        assert!(gate.take(name("three"), Duration::ZERO).is_err());
        drop(second);
        assert!(gate.take(name("three"), Duration::ZERO).is_ok());
    }

    #[test]
    fn a_start_waits_for_the_turn_and_has_it_when_it_is_given_back() {
        let gate = Gate::new();
        let turn = gate.take(name("the first"), AMPLE).unwrap();
        thread::scope(|scope| {
            let waiter = scope.spawn(|| {
                let turn = gate.take(name("the second"), AMPLE);
                (turn.is_ok(), Instant::now())
            });
            thread::sleep(Duration::from_millis(150));
            let given_back = Instant::now();
            drop(turn);
            let (had_it, at) = waiter.join().unwrap();
            assert!(had_it, "it waited less than it was allowed");
            assert!(at >= given_back, "and not before the turn was back");
            assert!(
                at.duration_since(given_back) < AMPLE / 2,
                "it was woken when the turn came back, not by its own wait running out"
            );
        });
        assert!(gate.take(name("a third"), Duration::ZERO).is_ok());
    }

    #[test]
    fn the_turn_is_out_for_as_long_as_a_start_runs() {
        let gate = Gate::new();
        let refused_meanwhile = gate.during(name("the start"), Duration::ZERO, || {
            gate.take(name("another"), Duration::ZERO)
                .map(drop)
                .map_err(|busy| busy.program)
        });
        assert_eq!(
            refused_meanwhile,
            Ok(Err("the start".into())),
            "while it runs, no other start begins"
        );
        assert!(gate.take(name("another"), Duration::ZERO).is_ok());
        // A start that does not get the turn is not run at all.
        let turn = gate.take(name("the first"), AMPLE).unwrap();
        let mut ran = false;
        let busy = gate.during(name("the second"), Duration::ZERO, || ran = true);
        assert_eq!(busy.unwrap_err().program, name("the first"));
        assert!(!ran);
        drop(turn);
        assert_eq!(gate.during(name("the second"), Duration::ZERO, || 7), Ok(7));
    }

    #[test]
    fn a_start_gives_up_after_its_wait_and_names_the_one_under_way() {
        let gate = Gate::new();
        let _turn = gate.take(name("/opt/tools/slow starter"), AMPLE).unwrap();
        thread::sleep(Duration::from_millis(30));
        let wait = Duration::from_millis(120);
        let asked = Instant::now();
        let busy = gate.take(name("the next"), wait).unwrap_err();
        assert!(asked.elapsed() >= wait, "it had its whole wait");
        assert!(asked.elapsed() < AMPLE, "after {:?}", asked.elapsed());
        assert_eq!(busy.program, name("/opt/tools/slow starter"));
        assert!(
            busy.under_way >= wait + Duration::from_millis(30),
            "the age of the start under way, not of the wait: {:?}",
            busy.under_way
        );
        let said = Busy {
            program: "/opt/tools/slow starter".into(),
            under_way: Duration::from_millis(12_340),
        }
        .to_string();
        assert_eq!(
            said,
            "the start of another program (\"/opt/tools/slow starter\") has not finished after \
             12.3 s, and programs are started one at a time"
        );
    }

    #[test]
    fn a_start_that_cannot_wait_is_refused_at_once() {
        let gate = Gate::new();
        let _turn = gate.take(name("the first"), AMPLE).unwrap();
        let asked = Instant::now();
        assert!(gate.take(name("the second"), Duration::ZERO).is_err());
        assert!(asked.elapsed() < AMPLE, "after {:?}", asked.elapsed());
    }

    #[test]
    fn a_start_that_gave_up_takes_nothing_from_the_next() {
        let gate = Gate::new();
        let turn = gate.take(name("the first"), AMPLE).unwrap();
        assert!(gate.take(name("gives up"), Duration::ZERO).is_err());
        // The note still names the first, not the one that gave up.
        let busy = gate.take(name("gives up too"), Duration::ZERO).unwrap_err();
        assert_eq!(busy.program, name("the first"));
        drop(turn);
        assert!(gate.take(name("the next"), Duration::ZERO).is_ok());
    }

    #[test]
    fn a_turn_lost_in_a_panic_is_given_back() {
        let gate = Gate::new();
        thread::scope(|scope| {
            let panicked = scope
                .spawn(|| {
                    let _turn = gate.take(name("panics"), AMPLE).unwrap();
                    panic!("on purpose, with the turn in hand");
                })
                .join();
            assert!(panicked.is_err());
        });
        assert!(gate.take(name("the next"), Duration::ZERO).is_ok());
    }

    #[test]
    fn only_one_start_has_the_turn_at_a_time_and_each_gets_it() {
        let gate = Gate::new();
        let (inside, turns) = (AtomicBool::new(false), AtomicUsize::new(0));
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        let turn = gate.take(name("one of many"), AMPLE).expect("a turn");
                        assert!(!inside.swap(true, Ordering::SeqCst), "two at once");
                        thread::yield_now();
                        inside.store(false, Ordering::SeqCst);
                        turns.fetch_add(1, Ordering::SeqCst);
                        drop(turn);
                    }
                });
            }
        });
        assert_eq!(turns.into_inner(), 1600);
    }

    #[test]
    fn a_start_that_had_no_turn_is_the_systems_busy() {
        let e = io::Error::from(Busy {
            program: "ffmpeg".into(),
            under_way: Duration::from_secs(10),
        });
        assert_eq!(e.kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(
            e.to_string(),
            "the start of another program (\"ffmpeg\") has not finished after 10.0 s, and \
             programs are started one at a time"
        );
    }
}
