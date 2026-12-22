//! The window's watchdog on the engine: it says when the engine has
//! stopped responding.
//!
//! # Theory
//!
//! Everything the window knows about the studio is the engine's newest
//! snapshot, published once per tick. An engine that stops says so in its
//! last snapshot (`running` is false, with the reason when it died), and
//! the console shows that. An engine thread that hangs says nothing: no
//! tick ends, so no snapshot follows, and the last one, which still says
//! `running`, stays the newest for good. The monitors show their last
//! pictures as if live, the alarms see nothing new to judge, and nothing
//! tells the operator why the window went quiet.
//!
//! So the window keeps time for itself. [`Watchdog::observe`] is told the
//! newest snapshot's tick each frame, with the time now. A tick that
//! differs from the one seen before is news, and resets the wait; the same
//! tick seen for more than [`STALLED_AFTER`] while the snapshot says
//! `running` means the engine has stopped responding, and the window
//! shows [`STALLED`] in a red banner across its top ([`banner`]), in the
//! colours of the console's own banner for an engine that has stopped.
//! The banner stays for as long as that lasts and goes with the next new
//! snapshot: an engine held up for a moment (a machine too busy to run
//! it) is said to be back, once, in the log.
//!
//! A healthy engine publishes every 17 to 42 ms, so two seconds is more
//! than fifty missed ticks: long enough that no late tick raises it, short
//! enough that the operator learns it while the show can still be saved
//! by starting again.
//!
//! Time is given to [`Watchdog::observe`], never read by it: the app
//! passes its clock's reading ([`std::time::Instant`], which does not run
//! while the machine sleeps, so waking up is not a stall), and tests pass
//! readings of their own, so nothing here waits.
//!
//! # Invariants
//!
//! * A snapshot that says the engine is not running is never a stall: that
//!   engine has stopped, and the console says so.
//! * The wait is measured from the first frame that saw the tick, not from
//!   when the engine published it, so frames that are far apart (a hidden
//!   window) never make a stall of an engine that ticked in between.
//! * [`Watchdog::observe`] reports each change once: stalled, then
//!   responding again.

use std::time::{Duration, Instant};

use eframe::egui::{self, Margin, Ui};

use crate::ui::theme;

/// How long the newest snapshot may stay the same, while it says the
/// engine is running, before the engine counts as not responding.
pub const STALLED_AFTER: Duration = Duration::from_secs(2);

/// What the banner says while the engine does not respond.
pub const STALLED: &str = "The engine has stopped responding. Nothing new is going out. Quit \
                           and start again.";

/// What [`Watchdog::observe`] found out on a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The engine has published nothing new for [`STALLED_AFTER`].
    Stalled,
    /// The engine published again, this long after its last snapshot was
    /// first seen.
    Resumed(Duration),
}

impl Change {
    /// The change as a line for the log.
    pub fn note(self) -> String {
        match self {
            Self::Stalled => format!(
                "the engine has stopped responding: no new snapshot for {} s while it says it \
                 runs",
                STALLED_AFTER.as_secs()
            ),
            Self::Resumed(after) => format!(
                "the engine is responding again, after {:.1} s without a snapshot",
                after.as_secs_f64()
            ),
        }
    }
}

/// Watches the engine's snapshots for a stall; see the module docs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Watchdog {
    /// The tick of the newest snapshot, and when a frame first saw it.
    seen: Option<(u64, Instant)>,
    /// Whether the engine counts as not responding.
    stalled: bool,
}

impl Watchdog {
    /// Takes in the newest snapshot's `tick` and whether it says the
    /// engine is `running`, at the time `now`, and returns what changed,
    /// if anything did.
    pub fn observe(&mut self, tick: u64, running: bool, now: Instant) -> Option<Change> {
        if !running {
            // Stopped, not stalled: the console says so from the snapshot.
            *self = Self::default();
            return None;
        }
        match self.seen {
            Some((seen, since)) if seen == tick => {
                let waited = now.saturating_duration_since(since);
                if !self.stalled && waited > STALLED_AFTER {
                    self.stalled = true;
                    return Some(Change::Stalled);
                }
                None
            }
            seen => {
                self.seen = Some((tick, now));
                let resumed = std::mem::take(&mut self.stalled);
                let since = seen.map_or(now, |(_, since)| since);
                resumed.then(|| Change::Resumed(now.saturating_duration_since(since)))
            }
        }
    }

    /// Whether the engine counts as not responding.
    pub fn stalled(&self) -> bool {
        self.stalled
    }
}

/// Draws [`STALLED`] in a red banner across the top of `ui`, above
/// whatever is drawn into it afterwards: the look of the console's banner
/// for an engine that has stopped.
pub fn banner(ui: &mut Ui) {
    let around = egui::Frame::new()
        .fill(theme::BACKGROUND)
        .inner_margin(Margin::symmetric(16, 8));
    egui::Panel::top("engine-stalled")
        .frame(around)
        .show_separator_line(false)
        .show(ui, |ui| {
            egui::Frame::new()
                .fill(theme::PROGRAM_RED)
                .corner_radius(theme::RADIUS)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        theme::semibold(ui, STALLED, theme::BODY)
                            .color(theme::text_on(theme::PROGRAM_RED)),
                    );
                });
        });
}

#[cfg(test)]
mod tests;
