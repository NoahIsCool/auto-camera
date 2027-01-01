//! What a snapshot says of discovery: the prompt feedback of a pass
//! ([`MatchView`]), how a source's newest request ended ([`PassOutcome`])
//! and a source's discovery counters ([`DiscoveryStats`]).
//!
//! # Theory
//!
//! The detector works beside the engine and answers late, so what the
//! operator is shown of it is what the engine core last applied
//! ([`crate::core`], the passes), never the detector's own state. Prompt
//! feedback is counted when a pass is applied and before the subject
//! store sees its boxes, so that what the store makes of them (aliases,
//! admission, a full store) cannot change what the operator is told the
//! detector found. The areas a source ignores are the one thing taken
//! out first: a box in them is told apart ([`MatchView::ignored`]) and is
//! none of the boxes the rest of the feedback describes.
//!
//! # Invariants
//!
//! * These are plain values: nothing here changes once a snapshot is
//!   published.
//! * `kept <= count`, and `best` is `None` exactly when `count` is 0.

use std::time::Duration;

#[cfg(doc)]
use ac_core::IgnoredAreas;
use ac_core::SourceId;

/// What one source's newest applied discovery pass found for one query, so
/// a prompt the detector does not understand shows up as "no matches" (or
/// a low best score) instead of silently framing nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchView {
    /// The source the pass ran on.
    pub source: SourceId,
    /// Sequence number of the frame the pass looked at.
    pub seq: u64,
    /// PTS of that frame.
    pub pts: Duration,
    /// Detections the detector returned for the query, outside the areas
    /// that the source ignores.
    pub count: usize,
    /// Highest score among them; `None` when there were none.
    pub best: Option<f32>,
    /// Those at or above the subject store's floor ([`Self::floor`]): only
    /// these can become subjects and shots. When the detector's cut-off is
    /// below the floor, the others are reported but framed nowhere.
    pub kept: usize,
    /// The subject store's lowest usable score (`subjects.min_score`, or
    /// the detector's floor; see `DetectorSettings::score_floor`).
    pub floor: f32,
    /// Boxes the detector returned for the query inside an area that the
    /// source ignores ([`IgnoredAreas`]). They are none of `count`, `best`
    /// and `kept`, and nothing is made of them.
    pub ignored: usize,
}

/// How a source's newest discovery request ended, so the window can tell
/// a detector that works from one whose answers fail or come too late
/// (the feedback of the last applied pass stays, and would look current).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassOutcome {
    /// Its detections were applied.
    Applied,
    /// It was dropped as stale (superseded, or older than
    /// `discovery.max_result_age_s`).
    Stale,
    /// The detector returned an error.
    Failed,
    /// No answer came within `discovery.timeout_s`.
    TimedOut,
}

/// Discovery counters of one source, whether its detector is ready, how
/// long the source has gone without an applied result, and the limits its
/// passes are held to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiscoveryStats {
    /// The detector is still loading (a CoreML compile can take minutes):
    /// no requests are sent and no timeouts counted until it is ready.
    pub preparing: bool,
    /// Master-clock time of the tick on which the detector was first ready
    /// (its loader returned, or failed: then every pass errors); `None`
    /// while preparing and without a detector.
    pub ready_after: Option<Duration>,
    /// Requests sent to the worker.
    pub requests: u64,
    /// Results applied.
    pub applied: u64,
    /// Results dropped as stale.
    pub stale: u64,
    /// Detector errors.
    pub errors: u64,
    /// Requests abandoned after the timeout.
    pub timeouts: u64,
    /// Latency of the newest successful pass (applied or stale); a failed
    /// pass is not timed, since a refusal returns at once.
    pub last_latency: Option<Duration>,
    /// Newest detector error.
    pub last_error: Option<String>,
    /// How the newest request ended; `None` before the first did.
    pub last_outcome: Option<PassOutcome>,
    /// Master-clock time since which the source has wanted detection
    /// results and none was applied: the tick on which its passes became
    /// wanted (its detector ready and its first request ended, at least
    /// one prompt, the source delivering), or the later tick that applied
    /// the newest result. `None` while no passes are wanted. A start time
    /// rather than a count, so a reader that samples snapshots (the
    /// detector alarm, [`crate::alarms`]) sees how long detection has gone
    /// without a result without seeing every tick.
    pub waiting_since: Option<Duration>,
    /// The shortest time between two requests (`1 / discovery.rate_hz`),
    /// as configured; zero before the first tick and without a detector.
    pub interval: Duration,
    /// The oldest a result's frame may be for the result to be applied
    /// (`discovery.max_result_age_s`), as configured: a pass that takes
    /// longer than this has its result dropped as stale. Zero before the
    /// first tick and without a detector.
    pub max_result_age: Duration,
}
