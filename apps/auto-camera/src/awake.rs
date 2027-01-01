//! Keeping the system awake while live: the app's part.
//!
//! On macOS a supervised `caffeinate` holds the system awake
//! ([`ac_output::keep_awake`]). The engine holds it while an output session
//! is live ([`EngineOptions::keep_awake`](ac_engine::EngineOptions)), which
//! covers the operator window; its monitors show program, so the display
//! stays awake too. A headless run holds it for the whole run instead
//! ([`hold_for_run`]): from before the engine starts, since a detector load
//! can take minutes, until the engine has shut down and the recording is
//! final ([`end_of_run`]). It leaves the display free to sleep, since
//! nothing shows program. While the run holds, the engine's own hold is
//! turned off, so one `caffeinate` runs at a time and the engine's output
//! view says the session is held by its caller. When the run holds
//! nothing, the engine keeps its own hold: its view then says why a
//! recording is not held, and a `caffeinate` that could not start is tried
//! once more when the recording starts.
//!
//! The libraries print nothing, so the notes are worded and logged here:
//! on stderr, and as warnings in the app's log ([`crate::logs`]), so that a
//! show the system was not held awake for is on record afterwards, also
//! when the window was started without a terminal. Where `caffeinate` does
//! not exist (every platform but macOS) the step is skipped with a note,
//! and a `caffeinate` that cannot start or ends early is noted too: by a
//! headless run at its start (an early end at its end), and by the window
//! from the engine's view, each time an output session turns out not to be
//! held ([`SessionNotes`]). The engine goes on trying, so the window also
//! notes a session that is held after all: without that line, the log of a
//! show that was held from its second second on would read as one that
//! was never held. It says so once that hold has lasted ([`LASTING`]), not
//! when `caffeinate` was started: one that ends at once is started anew at
//! each of the engine's attempts, and the log would say so and take it
//! back every time.

use std::fmt::Display;
use std::time::{Duration, Instant};

use ac_engine::KeepAwakeState;
use ac_output::{AwakeMode, Caffeinate, KeepAwake, NotHeld};

/// Logs `note` on stderr, as the app's other messages, and as a warning in
/// the app's log.
pub fn log(note: &str) {
    eprintln!("auto-camera: {note}");
    tracing::warn!("{note}");
}

/// The note for a session or run that is not held awake, and why.
fn note(why: impl Display) -> String {
    format!("not keeping the system awake while live: {why}")
}

/// The note for a session that was noted as not held and has been held
/// since for [`LASTING`].
const HELD_AFTER_ALL: &str = "now keeping the system awake while live";

/// How long the engine's view must show a hold, after it showed the
/// session as not held, before the window says that it is held after all:
/// as long as the engine itself takes to count a hold as taken.
const LASTING: Duration = Duration::from_secs(5);

/// Holds the system awake in `mode` for a whole headless run with
/// `sessions`, the engine's hold, which is then turned off
/// ([`Caffeinate::Off`]) so that the engine starts no second `caffeinate`;
/// a hold that is not taken stays the engine's (see the module docs) and is
/// noted to `log`, unless it was turned off on purpose. Returns the hold.
pub fn hold_for_run(
    sessions: &mut Caffeinate,
    mode: AwakeMode,
    mut log: impl FnMut(&str),
) -> Option<KeepAwake> {
    // Nothing of the run is under way yet, so this hold can wait for
    // another program's start as long as any start does, unlike a
    // session's, which the engine thread takes.
    match sessions.clone().patient().hold(mode) {
        Ok(hold) => {
            *sessions = Caffeinate::Off;
            Some(hold)
        }
        Err(NotHeld::Off) => None,
        Err(why) => {
            log(&note(&why));
            None
        }
    }
}

/// Ends a headless run's hold, if it took one: `caffeinate` is killed and
/// reaped. One that had already exited by itself is noted to `log`, since
/// the run was then not held awake to its end.
pub fn end_of_run(hold: Option<KeepAwake>, mut log: impl FnMut(&str)) {
    let Some(mut hold) = hold else {
        return;
    };
    if let Ok(Some(status)) = hold.try_wait() {
        log(&format!(
            "the system was not kept awake to the end of the run: caffeinate exited with {status}"
        ));
    }
    hold.stop();
}

/// The window's notes on output sessions that are not held awake, worded
/// from the engine's output view, which [`SessionNotes::note`] is fed every
/// frame: one each time the view turns to [`KeepAwakeState::NotHeld`], so
/// when a session starts unheld (no `caffeinate` on this platform, or it
/// cannot start) and when its `caffeinate` ends early, and one when a
/// hold of the engine's that followed such a note has lasted
/// ([`LASTING`]). A session shorter than a frame can go unnoted, and so
/// can a hold that is taken in a session's last seconds.
#[derive(Debug, Default)]
pub struct SessionNotes {
    /// The view's state at the previous frame.
    last: KeepAwakeState,
    /// Since when the view has shown the hold that is to be noted as held
    /// after all once it has lasted; `None` while no such note is owed.
    regained: Option<Instant>,
}

impl SessionNotes {
    /// Takes in the view's newest `state`, read at `now`; returns the note
    /// to log when it has just turned to [`KeepAwakeState::NotHeld`], or
    /// when the hold that followed has lasted [`LASTING`].
    pub fn note(&mut self, state: &KeepAwakeState, now: Instant) -> Option<String> {
        if *state == self.last {
            let since = self.regained?;
            if now.saturating_duration_since(since) < LASTING {
                return None;
            }
            self.regained = None;
            return Some(HELD_AFTER_ALL.to_owned());
        }
        let before = std::mem::replace(&mut self.last, state.clone());
        self.regained = match (&before, state) {
            (KeepAwakeState::NotHeld(_), KeepAwakeState::Held(_)) => Some(now),
            // Another `caffeinate` in the place of one that had not lasted
            // yet: the wait begins again.
            (KeepAwakeState::Held(_), KeepAwakeState::Held(_)) => self.regained.map(|_| now),
            _ => None,
        };
        match state {
            KeepAwakeState::NotHeld(why) => Some(note(why)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs [`hold_for_run`] on `caffeinate`; returns the hold, what the
    /// engine is left to hold its sessions with and the notes logged.
    fn hold(mut caffeinate: Caffeinate) -> (Option<KeepAwake>, Caffeinate, Vec<String>) {
        let mut notes = Vec::new();
        let held = hold_for_run(&mut caffeinate, AwakeMode::System, |n| {
            notes.push(n.to_owned())
        });
        (held, caffeinate, notes)
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn elsewhere_the_step_is_skipped_with_a_logged_note() {
        let (held, sessions, notes) = hold(Caffeinate::system());
        assert!(held.is_none());
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("only on macOS"), "{notes:?}");
        // The engine's view says so too, should the run record.
        assert_eq!(sessions, Caffeinate::Unsupported);
    }

    #[test]
    fn a_caffeinate_that_cannot_start_is_noted_and_left_to_the_engine() {
        let missing = Caffeinate::program("/nonexistent/caffeinate-for-auto-camera-tests");
        let (held, sessions, notes) = hold(missing.clone());
        assert!(held.is_none());
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("cannot start"), "{notes:?}");
        assert_eq!(sessions, missing);
    }

    #[test]
    fn a_hold_turned_off_is_not_noted() {
        let (held, sessions, notes) = hold(Caffeinate::Off);
        assert!(held.is_none());
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(sessions, Caffeinate::Off);
        let mut notes = Vec::new();
        end_of_run(None, |n| notes.push(n.to_owned()));
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn the_window_notes_each_session_that_turns_out_not_held() {
        let at = Instant::now();
        let mut notes = SessionNotes::default();
        let unsupported = KeepAwakeState::NotHeld("caffeinate exists only on macOS".into());
        let ended = KeepAwakeState::NotHeld("caffeinate exited with exit status: 7".into());
        let mut seen = Vec::new();
        for state in [
            KeepAwakeState::Idle,
            unsupported.clone(),
            unsupported.clone(),
            KeepAwakeState::Idle,
            KeepAwakeState::Held(42),
            ended.clone(),
            ended,
            KeepAwakeState::HeldByCaller,
            KeepAwakeState::Idle,
            unsupported,
        ] {
            seen.extend(notes.note(&state, at));
        }
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert!(seen[0].ends_with("only on macOS"), "{seen:?}");
        assert!(seen[1].ends_with("exit status: 7"), "{seen:?}");
        assert_eq!(seen[2], seen[0]);
    }

    /// Feeds `notes` the view's `looks`, each with its time in milliseconds,
    /// and returns the notes with the time of the look that gave each.
    fn fed(notes: &mut SessionNotes, looks: &[(u64, KeepAwakeState)]) -> Vec<(u64, String)> {
        let began = Instant::now();
        looks
            .iter()
            .filter_map(|(ms, state)| {
                let note = notes.note(state, began + Duration::from_millis(*ms))?;
                Some((*ms, note))
            })
            .collect()
    }

    #[test]
    fn the_window_notes_a_session_that_is_held_after_all_once_the_hold_has_lasted() {
        let mut notes = SessionNotes::default();
        let busy = KeepAwakeState::NotHeld("cannot start \"caffeinate\": busy".into());
        let seen = fed(
            &mut notes,
            &[
                // Held from its start: nothing to say, however long it lasts.
                (0, KeepAwakeState::Held(41)),
                (9_000, KeepAwakeState::Held(41)),
                (9_100, KeepAwakeState::Idle),
                // Not held at first, then held: the first is said at once,
                // the second when the hold has lasted, and once.
                (10_000, busy.clone()),
                (10_500, busy),
                (11_000, KeepAwakeState::Held(42)),
                (15_999, KeepAwakeState::Held(42)),
                (16_000, KeepAwakeState::Held(42)),
                (30_000, KeepAwakeState::Held(42)),
                // A hold that was lost and taken again between two looks,
                // long after: nothing to say.
                (31_000, KeepAwakeState::Held(43)),
                (40_000, KeepAwakeState::Held(43)),
                (40_100, KeepAwakeState::Idle),
            ],
        );
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[0].0, 10_000, "{seen:?}");
        assert!(
            seen[0].1.starts_with("not keeping the system awake"),
            "{seen:?}"
        );
        assert_eq!(
            seen[1],
            (16_000, "now keeping the system awake while live".to_owned())
        );
    }

    #[test]
    fn a_caffeinate_that_ends_at_once_is_never_said_to_keep_the_system_awake() {
        let mut notes = SessionNotes::default();
        let ended = KeepAwakeState::NotHeld("caffeinate exited with exit status: 1".into());
        let seen = fed(
            &mut notes,
            &[
                // The engine starts it anew a second later, then two, then
                // four: the view shows a hold for a tick each time.
                (0, ended.clone()),
                (1_000, KeepAwakeState::Held(50)),
                (1_033, ended.clone()),
                (3_033, KeepAwakeState::Held(51)),
                (3_066, ended.clone()),
                (7_066, KeepAwakeState::Held(52)),
                (7_100, ended.clone()),
                // One that was replaced before it had lasted begins its
                // wait again...
                (8_000, KeepAwakeState::Held(53)),
                (12_000, KeepAwakeState::Held(54)),
                (13_500, KeepAwakeState::Held(54)),
                // ...and is said to hold once that one has lasted.
                (17_000, KeepAwakeState::Held(54)),
                // A session that ends before its hold has lasted is not
                // said to be held, nor is the next, held from its start.
                (20_000, ended),
                (21_000, KeepAwakeState::Held(55)),
                (23_000, KeepAwakeState::Idle),
                (24_000, KeepAwakeState::Held(56)),
                (40_000, KeepAwakeState::Held(56)),
            ],
        );
        let (held, not_held): (Vec<_>, Vec<_>) = seen
            .iter()
            .partition(|(_, note)| note == "now keeping the system awake while live");
        assert_eq!(held.len(), 1, "{seen:?}");
        assert_eq!(held[0].0, 17_000, "{seen:?}");
        let at: Vec<u64> = not_held.iter().map(|(ms, _)| *ms).collect();
        assert_eq!(at, [0, 1_033, 3_066, 7_100, 20_000], "{seen:?}");
        assert!(
            not_held
                .iter()
                .all(|(_, note)| note.ends_with("caffeinate exited with exit status: 1")),
            "{seen:?}"
        );
    }

    /// The tests that run a stand-in `caffeinate` (a shell).
    #[cfg(unix)]
    mod process {
        use ac_proc::Guarded;

        use super::*;
        use std::time::{Duration, Instant};

        /// A stand-in that runs `script` in `sh`.
        fn stand_in(script: &str) -> Caffeinate {
            Caffeinate::command("/bin/sh", ["-c", script, "fake-caffeinate"])
                .waiting(Duration::from_secs(20))
        }

        /// True while process `pid` exists, a zombie included.
        fn exists(pid: u32) -> bool {
            std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stderr(std::process::Stdio::null())
                .finish()
                .is_ok_and(|s| s.success())
        }

        #[test]
        fn a_run_that_holds_turns_the_engines_hold_off() {
            let (held, sessions, notes) = hold(stand_in("exec sleep 60"));
            let mut held = held.expect("held");
            assert!(notes.is_empty(), "{notes:?}");
            assert_eq!(sessions, Caffeinate::Off);
            assert!(matches!(held.try_wait(), Ok(None)), "still running");
            let pid = held.pid();
            let mut notes = Vec::new();
            end_of_run(Some(held), |n| notes.push(n.to_owned()));
            assert!(notes.is_empty(), "{notes:?}");
            assert!(!exists(pid), "{pid} is left behind");
        }

        #[test]
        fn a_runs_hold_waits_for_another_programs_start() {
            // A session's hold gives up after a twentieth of a second,
            // which is this stand-in's wait too. The run's own hold is
            // taken before anything of the run is under way, and waits as
            // any other start does: here for one that takes a third of a
            // second. Every start of this test program waits as long,
            // which is why its other stand-ins wait twenty seconds for a
            // turn (`stand_in`).
            let caffeinate =
                Caffeinate::command("/bin/sh", ["-c", "exec sleep 60", "fake-caffeinate"]);
            let (held, sessions, notes) = std::thread::scope(|scope| {
                let taken =
                    ac_proc::alone("/opt/tools/slow starter", Duration::from_secs(20), || {
                        let taken = scope.spawn(|| hold(caffeinate.clone()));
                        std::thread::sleep(Duration::from_millis(300));
                        taken
                    });
                taken.expect("the turn").join().expect("no panic")
            });
            assert!(notes.is_empty(), "{notes:?}");
            let held = held.expect("held, after the wait");
            assert_eq!(sessions, Caffeinate::Off);
            let pid = held.pid();
            end_of_run(Some(held), |_| {});
            assert!(!exists(pid), "{pid} is left behind");
        }

        #[test]
        fn a_caffeinate_that_ended_during_the_run_is_noted_at_its_end() {
            let (held, _, _) = hold(stand_in("exit 7"));
            let mut held = held.expect("started");
            let deadline = Instant::now() + Duration::from_secs(10);
            while matches!(held.try_wait(), Ok(None)) {
                assert!(Instant::now() < deadline, "the stand-in never exited");
                std::thread::sleep(Duration::from_millis(5));
            }
            let mut notes = Vec::new();
            end_of_run(Some(held), |n| notes.push(n.to_owned()));
            assert_eq!(notes.len(), 1, "{notes:?}");
            assert!(notes[0].contains("not kept awake to the end"), "{notes:?}");
            assert!(notes[0].contains('7'), "{notes:?}");
        }
    }
}
