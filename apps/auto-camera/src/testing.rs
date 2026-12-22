//! Helpers shared by the app's tests: whether a tool such as ffmpeg is
//! installed (CI requires it, so its tests run rather than skip there),
//! fresh temporary paths, and a clock that makes an engine hang
//! ([`Holdable`]).

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// True when `tool -version` succeeds. When it does not and
/// `AC_REQUIRE_FFMPEG` is set (CI), panics instead of letting the caller
/// skip.
pub fn have(tool: &str) -> bool {
    let found = std::process::Command::new(tool)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let required = std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
    assert!(
        found || !required,
        "{tool} is not installed, and AC_REQUIRE_FFMPEG says it must be"
    );
    found
}

/// A fresh, unique path in the temp directory (not created).
pub fn temp_path(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("auto-camera-{}-{nanos}-{name}", std::process::id()))
}

/// A real-time clock whose sleeps can be held. An engine on it hangs, as
/// one stuck in a call that does not return, from when it next waits for
/// its tick until the clock is let go; its last snapshot stays as it was.
#[derive(Debug, Default)]
pub struct Holdable {
    /// The real time behind it.
    real: ac_sources::WallClock,
    /// Whether sleeps are held, and whether the engine thread is in one.
    held: std::sync::Mutex<(bool, bool)>,
    /// Told when either changes.
    changed: std::sync::Condvar,
}

impl Holdable {
    /// Holds every sleep from now on, and returns once the engine thread
    /// is held in one; or lets them all go.
    pub fn hold(&self, hold: bool) {
        let mut state = self.held.lock().unwrap();
        state.0 = hold;
        self.changed.notify_all();
        let deadline = Instant::now() + Duration::from_secs(10);
        while hold && !state.1 {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the engine thread never waited");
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
        while state.0 {
            if engine && !state.1 {
                state.1 = true;
                self.changed.notify_all();
            }
            state = self.changed.wait(state).unwrap();
        }
        if engine {
            state.1 = false;
        }
        drop(state);
        self.real.sleep(duration);
    }
}
