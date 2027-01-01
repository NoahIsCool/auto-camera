//! Keeping macOS from napping the app.
//!
//! # Theory
//!
//! macOS naps an app that shows nothing. Once its windows are minimized,
//! hidden, covered by other windows, on another desktop or behind the lock
//! screen, and it plays no sound, the system may put it into App Nap: its
//! timers fire late (the system collects them to save wake-ups), its
//! threads run behind everything else, and its disk and network traffic is
//! throttled. To an editor that is a saving. To this app it is a show that
//! stops keeping time: the engine paces the program by sleeping until each
//! tick is due (spec C.3: 99.9% of program frames on time, two hours
//! without a restart), and an operator who puts a browser over the window,
//! or locks the screen of an unattended show, has not asked for that to
//! end.
//!
//! The system's own answer is an *activity* (`NSProcessInfo`'s
//! `beginActivityWithOptions:reason:`): a process says that it is doing
//! what its user asked for, and what that takes, and is left out of App Nap
//! for as long as the activity lasts. The app begins one ([`hold`]) before
//! its engine starts and keeps it until the process ends:
//!
//! * *user initiated*: no App Nap, and no sudden or automatic termination;
//! * *latency critical*: timers and I/O as precise as the system has them,
//!   which is what programs that record or play video and sound are told
//!   to ask for;
//! * *idle system sleep allowed*: the activity does not keep the Mac
//!   awake. Holding it awake is tied to program going out and has its own
//!   rules ([`crate::awake`]); a window left open overnight with nothing on
//!   air lets the Mac sleep as before.
//!
//! The call is one that the `objc2` crates offer as a safe function (two
//! objects go in, one comes back, and nothing of it can be held wrong), so
//! it fits a workspace that forbids `unsafe` code. `caffeinate`, which
//! holds the system awake as a child process, cannot do this for the app:
//! an activity is the process's own. It lasts for as long as the object
//! the system gave for it, which the [`Hold`] keeps; the app keeps its
//! hold for the whole run and never ends the activity before that.
//!
//! Elsewhere there is no App Nap and nothing to hold: [`hold`] gives a
//! hold that is nothing.
//!
//! # Invariants
//!
//! * The hold is taken once, on the main thread, before the engine starts,
//!   and lasts until the process ends. On the ways out that never return
//!   to `main` (the Dock's Quit among them) the process takes it along.
//! * Taking it cannot fail a launch: the call has no error to give, and on
//!   other systems it does nothing.

/// What the system is told the app is doing, for its tools that list
/// activities and power assertions.
pub const REASON: &str = "Auto Camera: cameras, program and recording run on a clock";

/// What keeps the app out of App Nap while it lives; see the module docs.
#[must_use = "the activity lasts only as long as the hold is kept"]
pub struct Hold {
    /// The system's object for the activity, kept only to be kept: the
    /// activity lasts as long as it does.
    #[cfg(target_os = "macos")]
    _activity: Box<dyn std::any::Any>,
}

/// Begins the activity that keeps the app out of App Nap; see the module
/// docs. Elsewhere than on macOS the hold is nothing.
pub fn hold() -> Hold {
    begin(false, REASON)
}

/// What an activity asks of the system (module docs): what a user's own
/// request is given, with timers and I/O as precise as the system has
/// them, and, only when `awake` is set, that the system stays awake.
#[cfg(target_os = "macos")]
fn options(awake: bool) -> objc2_foundation::NSActivityOptions {
    use objc2_foundation::NSActivityOptions;

    let kind = match awake {
        true => NSActivityOptions::UserInitiated,
        false => NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
    };
    kind | NSActivityOptions::LatencyCritical
}

/// Begins an activity under `reason`, which also keeps the system from
/// idle sleep when `awake` is set. The app never sets it ([`hold`]); a
/// test does, to find the activity where the system lists what keeps it
/// awake.
#[cfg(target_os = "macos")]
fn begin(awake: bool, reason: &str) -> Hold {
    use objc2_foundation::{NSProcessInfo, NSString};

    let activity = NSProcessInfo::processInfo()
        .beginActivityWithOptions_reason(options(awake), &NSString::from_str(reason));
    Hold {
        _activity: Box::new(activity),
    }
}

/// There is no App Nap here: a hold that is nothing.
#[cfg(not(target_os = "macos"))]
fn begin(_awake: bool, _reason: &str) -> Hold {
    Hold {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_can_be_taken_more_than_once_and_dropped() {
        let first = hold();
        let second = hold();
        drop(first);
        drop(second);
        drop(hold());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_apps_hold_asks_for_a_users_own_work_with_timers_that_matter() {
        use objc2_foundation::NSActivityOptions;

        let asked = options(false);
        // No App Nap, no sudden and no automatic termination.
        assert!(asked.contains(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep));
        assert!(asked.contains(NSActivityOptions::SuddenTerminationDisabled));
        assert!(asked.contains(NSActivityOptions::AutomaticTerminationDisabled));
        assert!(asked.contains(NSActivityOptions::LatencyCritical));
        // And nothing that keeps the Mac or its display awake.
        assert!(!asked.intersects(NSActivityOptions::IdleSystemSleepDisabled));
        assert!(!asked.intersects(NSActivityOptions::IdleDisplaySleepDisabled));
        // The kind that a test lists differs in that alone.
        assert_eq!(
            options(true),
            asked | NSActivityOptions::IdleSystemSleepDisabled
        );
    }

    /// The lines of `pmset -g assertions` that name this process and
    /// `reason`. Each test asks under a reason of its own, so that tests
    /// running side by side in this process do not see each other's.
    #[cfg(target_os = "macos")]
    fn listed(reason: &str) -> Vec<String> {
        let mut pmset = std::process::Command::new("/usr/bin/pmset");
        pmset.args(["-g", "assertions"]);
        let out = ac_proc::run(&mut pmset, std::time::Duration::from_secs(30))
            .expect("pmset runs on every Mac");
        let own = format!("pid {}(", std::process::id());
        out.stdout_text()
            .lines()
            .filter(|line| line.contains(&own) && line.contains(reason))
            .map(str::to_owned)
            .collect()
    }

    /// The system itself lists the activity as this process's, under the
    /// reason given: the call reaches the system. Seen on the variant that
    /// also keeps the system awake, since an activity that allows idle
    /// sleep is on no list a program can read.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_lists_an_activity_that_keeps_it_awake() {
        let reason = "auto-camera test: an activity that keeps the system awake";
        let before = listed(reason);
        assert!(before.is_empty(), "nothing is held yet: {before:?}");
        let _held = begin(true, reason);
        assert!(
            !listed(reason).is_empty(),
            "the activity is not among this process's assertions"
        );
    }

    /// The kind of hold the app takes keeps nothing awake: the system
    /// lists no assertion of this process under its reason.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_apps_kind_of_hold_leaves_the_system_free_to_sleep() {
        let reason = "auto-camera test: an activity that allows idle sleep";
        let _held = begin(false, reason);
        let during = listed(reason);
        assert!(
            during.is_empty(),
            "the hold keeps the system awake: {during:?}"
        );
    }

    /// And the app's own hold is of that kind: nothing of this process is
    /// listed under the app's reason, whichever other test holds one at
    /// this moment.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_apps_own_hold_leaves_the_system_free_to_sleep() {
        let _held = hold();
        let during = listed(REASON);
        assert!(
            during.is_empty(),
            "the app's hold keeps the system awake: {during:?}"
        );
    }
}
