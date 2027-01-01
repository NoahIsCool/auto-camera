//! Helpers shared by the app's tests: whether a tool such as ffmpeg is
//! installed (CI requires it, so its tests run rather than skip there),
//! fresh temporary paths, and a clock that makes an engine hang, or its
//! sources ([`Holdable`]).
//!
//! A temporary path is told from every other by a count of the calls,
//! not by the time ([`temp_path`]). A Mac's wall clock moves in steps
//! of a microsecond (it is read through `gettimeofday`), and two tests
//! that start together read the same step now and then: once in a
//! hundred runs on Linux with a clock cut to such steps. With the time
//! alone in the name they then wrote, and removed, each other's files.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ac_proc::Guarded;

/// True when `tool -version` succeeds. When it does not and
/// `AC_REQUIRE_FFMPEG` is set (CI), panics instead of letting the caller
/// skip.
pub fn have(tool: &str) -> bool {
    let found = std::process::Command::new(tool)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .finish()
        .is_ok_and(|s| s.success());
    let required = std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
    assert!(
        found || !required,
        "{tool} is not installed, and AC_REQUIRE_FFMPEG says it must be"
    );
    found
}

/// A fresh, unique path in the temp directory (not created), ending in
/// `name`. No two calls in a process give the same path, whenever they
/// are made: the name holds the number of the call (see the module
/// docs). The process's id and the time keep it apart from what an
/// earlier run left behind.
pub fn temp_path(name: &str) -> PathBuf {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "auto-camera-{}-{nanos}-{call}-{name}",
        std::process::id()
    ))
}

/// A real-time clock whose sleeps can be held. An engine on it hangs, as
/// one stuck in a call that does not return, from when it next waits for
/// its tick until the clock is let go; its last snapshot stays as it was
/// ([`Holdable::hold`]). Held for every thread but the engine's
/// ([`Holdable::hold_others`]), it is the sources that hang, which pace
/// their frames by it: the engine goes on, and hangs only where it waits
/// for a source to end, which is in its shutdown, behind the output.
#[derive(Debug, Default)]
pub struct Holdable {
    /// The real time behind it.
    real: ac_sources::WallClock,
    /// What is held, and who is.
    held: std::sync::Mutex<Held>,
    /// Told when any of that changes.
    changed: std::sync::Condvar,
}

/// What a [`Holdable`] holds, and which threads are in a held sleep.
#[derive(Debug, Default)]
struct Held {
    /// Every sleep is held.
    all: bool,
    /// The sleeps of every thread but the engine's are held.
    others: bool,
    /// The engine thread is in a held sleep.
    engine: bool,
    /// Another thread is in a held sleep.
    other: bool,
}

impl Holdable {
    /// Holds every sleep from now on, and returns once the engine thread
    /// is held in one; or lets them all go.
    pub fn hold(&self, hold: bool) {
        let mut state = self.held.lock().unwrap();
        state.all = hold;
        self.changed.notify_all();
        let deadline = Instant::now() + Duration::from_secs(10);
        while hold && !state.engine {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the engine thread never waited");
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }

    /// Holds the sleeps of every thread but the engine's from now on,
    /// and returns once one of them is held in one; or lets them go.
    pub fn hold_others(&self, hold: bool) {
        let mut state = self.held.lock().unwrap();
        state.others = hold;
        self.changed.notify_all();
        let deadline = Instant::now() + Duration::from_secs(10);
        while hold && !state.other {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "no source ever waited");
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }
}

impl ac_sources::Clock for Holdable {
    fn now(&self) -> Duration {
        self.real.now()
    }

    fn sleep(&self, duration: Duration) {
        let engine = std::thread::current().name() == Some("ac-engine");
        let mut state = self.held.lock().unwrap();
        while state.all || (state.others && !engine) {
            let held = match engine {
                true => &mut state.engine,
                false => &mut state.other,
            };
            if !*held {
                *held = true;
                self.changed.notify_all();
            }
            state = self.changed.wait(state).unwrap();
        }
        match engine {
            true => state.engine = false,
            false => state.other = false,
        }
        drop(state);
        self.real.sleep(duration);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::{Arc, Barrier};

    use super::temp_path;

    #[test]
    fn temporary_paths_of_one_name_differ_whatever_the_clock_reads() {
        // Four threads ask for the same name from the same instant on.
        // With the clock's reading struck out of each name, the field
        // after the process's id, the names must still differ: that
        // holds on a clock of any step, where a look at whole names
        // would pass on a fine clock by luck.
        let (threads, calls) = (4, 2_000);
        let gate = Arc::new(Barrier::new(threads));
        let asking: Vec<_> = (0..threads)
            .map(|_| {
                let gate = gate.clone();
                std::thread::spawn(move || {
                    gate.wait();
                    (0..calls).map(|_| temp_path("same")).collect::<Vec<_>>()
                })
            })
            .collect();
        let pid = format!("-{}-", std::process::id());
        let mut seen = HashSet::new();
        for thread in asking {
            for path in thread.join().unwrap() {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let (before, after) = name.split_once(&pid).expect("the process's id");
                let (_time, rest) = after.split_once('-').expect("the time");
                assert!(rest.ends_with("-same"), "{name} has nothing but the time");
                let timeless = format!("{before}{pid}{rest}");
                assert!(seen.insert(timeless), "only the time tells {name} apart");
            }
        }
        assert_eq!(seen.len(), threads * calls);
    }
}
