//! The master clock's tick schedule and small timing statistics.
//!
//! The engine thread renders one program frame per tick at the output frame
//! rate. Tick `n` is *due* at `origin + n · period` on the engine's
//! [`Clock`](ac_sources::Clock); its media time is exactly `n · period`, so
//! every stage downstream (framing springs, transitions, the director's
//! dwell timers, the encoder's frame count) sees a perfectly regular clock
//! even when the thread itself wakes up late.
//!
//! [`TickSchedule`] decides, from a clock reading, whether to wait or to run
//! the next tick:
//!
//! * a tick that starts more than half a period after it was due is *late*;
//! * when the thread falls more than `max_lag` behind (a debugger pause, a
//!   suspended laptop, a virtual clock pushed forward by other threads), the
//!   schedule skips the missed ticks and re-anchors instead of replaying a
//!   burst. Skipped ticks are counted; the media time still advances by the
//!   skipped amount, so the program clock stays aligned with the sources.
//!
//! [`PhaseLock`] keeps the ticks away from the frame boundary of a source
//! that runs at the tick rate. The engine reads each source's newest frame
//! when a tick starts. If a 30 fps source publishes its frames at the same
//! instants as a 30 Hz tick schedule (both run on one clock, so this is the
//! common case, not bad luck), scheduler jitter decides on every tick whether
//! the frame arrived first: the engine alternately repeats a frame and skips
//! one, and the tracker sees a source that stutters. A skipped frame between
//! consecutive, timely reads of a same-rate source signals that collision.
//! A late read or missed engine tick breaks the comparison. On a collision the lock
//! delays the schedule by half a period, which puts every tick midway between
//! two frames. Media time is unaffected (tick `n` still has media time
//! `n · period`); only the clock readings at which ticks are due move. A
//! cooldown stops jitter from shifting it back and forth, and a source at a
//! slightly different rate (29.97 against 30) drifts back into collision only
//! every few tens of seconds.
//!
//! A delay makes one tick last a period and a half on the clock while media
//! time advances by one period, so every delay leaves the program half a
//! period behind the clock. Left alone that adds up: a 29.97 fps camera
//! under a 30 fps program shifts about every 17 s, which is seven seconds
//! over a two-hour show, while the sources' audio keeps arriving in real
//! time and the output's pacer has to cut it to fit. So the schedule keeps
//! count of the time it was delayed by, and as soon as that reaches a whole
//! period it *repays* it: the next tick index is skipped (reported like any
//! skipped tick, so the encoder repeats one frame) and the origin moves
//! back by a period, which leaves every due time where the delay put it.
//! Media time therefore never trails the clock by more than one period
//! because of the phase lock, however many shifts a long show makes. The ticks
//! can sit midway between one source's frames only: every other source is
//! aligned by its presentation buffer instead ([`crate::presentation`]),
//! which picks frames by PTS for the clock reading at which the tick was due
//! ([`TickSchedule::due`]).
//!
//! [`RateMeter`] measures event rates (source frame rates) over a sliding
//! window of media time, and [`TickTimer`] keeps tick-duration statistics.

use std::collections::VecDeque;
use std::time::Duration;

/// What the engine thread should do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickDecision {
    /// Sleep this long before asking again.
    Wait(Duration),
    /// Run a tick now.
    Tick {
        /// Index of the tick (0 for the first).
        index: u64,
        /// Media time of the tick: `index · period`.
        media_time: Duration,
        /// The tick started more than half a period after it was due.
        late: bool,
        /// Ticks skipped just before this one because the thread fell behind.
        skipped: u64,
    },
}

/// Fixed-rate tick schedule on an arbitrary clock; see the module docs.
#[derive(Debug, Clone)]
pub struct TickSchedule {
    /// Tick interval.
    period: Duration,
    /// Clock reading at which tick 0 is due.
    origin: Duration,
    /// Index of the next tick.
    next: u64,
    /// Falling further behind than this skips ticks.
    max_lag: Duration,
    /// Time the schedule was delayed by and has not repaid yet: always less
    /// than one period.
    owed: Duration,
    /// Tick indexes skipped to repay delays, not yet reported by a tick.
    repaid: u64,
}

impl TickSchedule {
    /// A schedule with tick 0 due at `origin`. `period` must be positive.
    pub fn new(origin: Duration, period: Duration, max_lag: Duration) -> Self {
        Self {
            period: period.max(Duration::from_nanos(1)),
            origin,
            next: 0,
            max_lag: max_lag.max(period),
            owed: Duration::ZERO,
            repaid: 0,
        }
    }

    /// The tick interval.
    pub fn period(&self) -> Duration {
        self.period
    }

    /// Clock reading at which tick `index` is due: the origin, moved by
    /// every [`TickSchedule::delay`] so far, plus `index · period`. Asked
    /// right after [`TickSchedule::poll`] returned tick `index`, before any
    /// delay, it is when that tick was due.
    pub fn due(&self, index: u64) -> Duration {
        self.origin
            + self
                .period
                .saturating_mul(u32::try_from(index).unwrap_or(u32::MAX))
    }

    /// Decides what to do at clock reading `now`.
    pub fn poll(&mut self, now: Duration) -> TickDecision {
        let due = self.due(self.next);
        if now < due {
            return TickDecision::Wait(due - now);
        }
        // Indexes skipped to repay delays are due no earlier than the
        // tick that follows them, so they are reported with it.
        let mut skipped = std::mem::take(&mut self.repaid);
        if now - due > self.max_lag {
            let behind = (now - due).as_nanos() / self.period.as_nanos().max(1);
            let behind = u64::try_from(behind).unwrap_or(u64::MAX);
            skipped = skipped.saturating_add(behind);
            self.next = self.next.saturating_add(behind);
        }
        let index = self.next;
        let due = self.due(index);
        self.next = self.next.saturating_add(1);
        TickDecision::Tick {
            index,
            media_time: due - self.origin,
            late: now.saturating_sub(due) > self.period / 2,
            skipped,
        }
    }

    /// Moves every future tick `by` later on the clock; see [`PhaseLock`].
    ///
    /// The media time of the ticks is unchanged while the delays add up to
    /// less than one period. Once they reach a period, the schedule repays
    /// it: the next tick index is skipped and the origin moves back by a
    /// period, so the due times stay where the delay put them and media
    /// time catches up with the clock (see the module docs). The tick that
    /// follows reports the skipped index.
    pub fn delay(&mut self, by: Duration) {
        self.origin = self.origin.saturating_add(by);
        self.owed = self.owed.saturating_add(by);
        while self.owed >= self.period {
            self.owed -= self.period;
            // At least a period of delays went into the origin above.
            self.origin = self.origin.saturating_sub(self.period);
            self.next = self.next.saturating_add(1);
            self.repaid = self.repaid.saturating_add(1);
        }
    }
}

/// After a shift, the [`PhaseLock`] waits this long before shifting again.
pub const PHASE_LOCK_COOLDOWN: Duration = Duration::from_secs(1);

/// Detects ticks that collide with a same-rate source's frames; see the
/// module docs.
#[derive(Debug, Clone)]
pub struct PhaseLock {
    /// Tick period.
    period: Duration,
    /// Sequence number and PTS of the newest frame seen at a tick.
    last: Option<(u64, Duration)>,
    /// Ticks left before another shift is allowed.
    cooldown: u64,
    /// Shifts made so far.
    shifts: u64,
}

impl PhaseLock {
    /// A lock for ticks of `period`.
    pub fn new(period: Duration) -> Self {
        Self {
            period: period.max(Duration::from_nanos(1)),
            last: None,
            cooldown: 0,
            shifts: 0,
        }
    }

    /// Shifts made so far.
    pub fn shifts(&self) -> u64 {
        self.shifts
    }

    /// Observes the reference source's newest frame (`seq`, `pts`) at one
    /// timely tick. `None` breaks the comparison. Returns how far to
    /// [`TickSchedule::delay`] the schedule, if at all.
    pub fn observe(&mut self, frame: Option<(u64, Duration)>) -> Option<Duration> {
        self.cooldown = self.cooldown.saturating_sub(1);
        let previous = std::mem::replace(&mut self.last, frame);
        let ((seq, pts), (last_seq, last_pts)) = frame.zip(previous)?;
        // A restarted source (lower sequence) or a looped file (lower PTS)
        // says nothing about the phase.
        let advanced = seq.checked_sub(last_seq)?;
        let elapsed = pts.checked_sub(last_pts)?;
        if advanced < 2 || self.cooldown > 0 {
            return None;
        }
        let frame_period = elapsed / u32::try_from(advanced).ok()?;
        if frame_period.abs_diff(self.period) > self.period / 16 {
            return None;
        }
        let cooldown = PHASE_LOCK_COOLDOWN.as_nanos() / self.period.as_nanos();
        self.cooldown = u64::try_from(cooldown).unwrap_or(u64::MAX);
        self.shifts += 1;
        Some(self.period / 2)
    }

    /// Observes one rendered tick. A skipped tick or a reference read over
    /// half a period late breaks the pair of samples used to detect a collision.
    pub(crate) fn observe_tick(
        &mut self,
        frame: Option<(u64, Duration)>,
        skipped: u64,
        late_by: Duration,
    ) -> Option<Duration> {
        self.observe(frame.filter(|_| skipped == 0 && late_by <= self.period / 2))
    }
}

/// Counts events over a sliding window of media time.
#[derive(Debug, Clone)]
pub struct RateMeter {
    /// Window length.
    window: Duration,
    /// Times of the events inside the window, oldest first.
    events: VecDeque<Duration>,
}

impl RateMeter {
    /// A meter averaging over `window`.
    pub fn new(window: Duration) -> Self {
        Self {
            window: window.max(Duration::from_millis(1)),
            events: VecDeque::new(),
        }
    }

    /// Records an event at `at`.
    pub fn record(&mut self, at: Duration) {
        self.events.push_back(at);
        self.expire(at);
    }

    /// Drops events older than the window ending at `now`.
    fn expire(&mut self, now: Duration) {
        while self
            .events
            .front()
            .is_some_and(|&t| now.saturating_sub(t) > self.window)
        {
            self.events.pop_front();
        }
    }

    /// Events per second over the window ending at `now`.
    pub fn rate(&self, now: Duration) -> f64 {
        let n = self
            .events
            .iter()
            .filter(|&&t| t <= now && now - t <= self.window)
            .count();
        n as f64 / self.window.as_secs_f64()
    }
}

/// Tick-duration statistics, in milliseconds of processing time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TickTimer {
    /// Ticks measured.
    pub count: u64,
    /// Duration of the most recent tick.
    pub last_ms: f64,
    /// Exponential moving average (time constant about 30 ticks).
    pub avg_ms: f64,
    /// Longest tick so far.
    pub max_ms: f64,
}

impl TickTimer {
    /// Records one tick that took `elapsed`.
    pub fn record(&mut self, elapsed: Duration) {
        let ms = elapsed.as_secs_f64() * 1e3;
        self.avg_ms = if self.count == 0 {
            ms
        } else {
            self.avg_ms + (ms - self.avg_ms) / 30.0
        };
        self.count += 1;
        self.last_ms = ms;
        self.max_ms = self.max_ms.max(ms);
    }
}

#[cfg(test)]
mod tests;
