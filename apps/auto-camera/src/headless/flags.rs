//! The flags of a headless run: what `--seconds`, `--record`, `--trace` and
//! `--record-detections` ask for, once [`crate::cli`] has parsed them.
//!
//! The run length is counted from when the run is ready, not from when the
//! process started: a first shot, loaded detectors and, with `--record`, a
//! running recording come first (phases 2 to 4 in [`super`]), each wait
//! with its own limit, so a detector that takes minutes to load does not
//! eat into the run.

use std::path::PathBuf;

/// What a headless run does.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadlessOptions {
    /// Length of the run, counted from when recording started (or, without
    /// a recording, from when the first shot was available and every
    /// detector had loaded); the wait for a loading detector is not part
    /// of it.
    pub seconds: f64,
    /// Program recording path; a file already there is kept, and the
    /// recording takes the next free name beside it.
    pub record: Option<PathBuf>,
    /// Per-tick trace path (JSON Lines, [`crate::trace`]); must not exist.
    /// The trace covers the whole run, from the engine's first tick.
    pub trace: Option<PathBuf>,
    /// Detection log path (JSON Lines, [`crate::detections`]); must not
    /// exist. Like the trace, it covers the whole run.
    pub record_detections: Option<PathBuf>,
}
