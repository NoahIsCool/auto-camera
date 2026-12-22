//! The `[subjects]` table: subject store tuning.
//!
//! Only the parameters an operator tunes are keys; the rest of the store
//! keeps its [`StoreConfig`] defaults. Durations are range-checked when
//! [`SubjectSettings::to_store_config`] builds the store config. An unset
//! `min_score` leaves the floor to the studio:
//! [`StudioConfig::store_config`](super::StudioConfig::store_config) lowers
//! the store default to the detector's
//! [`score_floor`](super::DetectorSettings::score_floor).
//!
//! # The window of a subject without a tracker
//!
//! A subject too small for the fast tracker is observed by the detector
//! alone, and the store loses it after
//! [`StoreConfig::lost_after_untracked`] without a result. That window has
//! no key of its own. [`untracked_window`] starts from the store's default
//! and raises it where the studio's settings need more:
//!
//! * to `lost_after_s`, which it may never undercut;
//! * to `discovery.max_undetected_s`, the operator's own measure of how
//!   long the detector may miss a subject before it counts as gone (three
//!   passes by default);
//! * to the [`detection_gap`], the longest such a subject waits for its
//!   next result when the detector finds it on every pass. Without it a
//!   slow detector (a low `discovery.rate_hz`, or a large
//!   `discovery.max_result_age_s`) would lose and recover the subject on
//!   every pass, whatever `max_undetected_s` says.
//!
//! The gap is a bound for one source asking at its own rate. Sources that
//! take turns on one slow detector wait longer; `max_undetected_s` is the
//! key that covers them. (A subject *with* a tracker needs no such tuning:
//! the engine also counts the passes that missed it, see
//! [`crate::vision`].)

use std::time::Duration;

use ac_subjects::StoreConfig;
use serde::{Deserialize, Serialize};

use super::{ConfigError, DiscoverySettings};

/// Subject store tuning (the remaining store parameters keep their defaults).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SubjectSettings {
    /// Subjects in play per source, in `1..=16`. Subjects the operator hid
    /// do not count (unless pinned or on air); at most as many again are
    /// kept hidden.
    pub max_subjects: usize,
    /// Detections below this score are ignored. Unset, the store default
    /// applies, lowered to the detector's person threshold when OWL matches
    /// people first (see
    /// [`DetectorSettings::score_floor`](super::DetectorSettings::score_floor)).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_score: Option<f32>,
    /// Seconds without a confident observation before a subject is lost.
    pub lost_after_s: f64,
    /// Seconds lost before an unprotected subject is retired.
    pub retire_after_s: f64,
    /// Seconds for which a lost subject is expected back. That long, a
    /// detection that no longer overlaps it, but lies within a walk of
    /// where it was last seen, is taken for the same subject (someone
    /// walking on while the tracker loses them), and its slot is kept
    /// for it; a lost subject that only one look of the detector ever
    /// saw is retired after it. `0` turns all of that off: such a
    /// detection becomes a new subject, a lost subject's slot is free at
    /// once, and a small thing that the detector finds now and then is a
    /// new subject each time. See [`StoreConfig::reidentify_within`].
    pub reidentify_s: f64,
    /// Track observations below this confidence are ignored.
    pub track_min_confidence: f32,
}

impl Default for SubjectSettings {
    fn default() -> Self {
        let d = StoreConfig::default();
        Self {
            max_subjects: d.max_subjects,
            min_score: None,
            lost_after_s: d.lost_after.as_secs_f64(),
            retire_after_s: d.retire_after.as_secs_f64(),
            reidentify_s: d.reidentify_within.as_secs_f64(),
            track_min_confidence: d.track_min_confidence,
        }
    }
}

impl SubjectSettings {
    /// The store config, with durations range-checked; an unset `min_score`
    /// becomes the store default.
    pub fn to_store_config(&self) -> Result<StoreConfig, ConfigError> {
        let secs = |name: &str, v: f64| {
            if v.is_finite() && v > 0.0 && v <= 86_400.0 {
                Ok(Duration::from_secs_f64(v))
            } else {
                Err(ConfigError::Invalid(format!(
                    "subjects.{name} {v} must be in (0, 86400]"
                )))
            }
        };
        // The one duration that may be zero: that is its off switch.
        let reidentify_within = match self.reidentify_s {
            v if (0.0..=86_400.0).contains(&v) => Duration::from_secs_f64(v),
            v => {
                return Err(ConfigError::Invalid(format!(
                    "subjects.reidentify_s {v} must be in [0, 86400]"
                )));
            }
        };
        let d = StoreConfig::default();
        let lost_after = secs("lost_after_s", self.lost_after_s)?;
        Ok(StoreConfig {
            max_subjects: self.max_subjects,
            min_score: self.min_score.unwrap_or(d.min_score),
            lost_after,
            lost_after_untracked: d.lost_after_untracked.max(lost_after),
            retire_after: secs("retire_after_s", self.retire_after_s)?,
            reidentify_within,
            track_min_confidence: self.track_min_confidence,
            ..d
        })
    }
}

/// The longest a subject found on every detector pass goes without a
/// result, from the frame its last result was computed on: the time to the
/// next request plus the age of that request's result when it is applied.
///
/// A source is asked every `interval_s` at most, and never while its
/// request is in flight, so the next request follows the last by the
/// interval or by the last result's latency, whichever is longer. A result
/// is applied only up to `max_result_age_s` old, which bounds both
/// latencies: the gap is at most
/// `max(interval_s, max_result_age_s) + max_result_age_s`.
///
/// `None` when the sum makes no duration (not finite, negative or out of
/// range): such a discovery table is reported by its own check.
pub(super) fn detection_gap(interval_s: f64, max_result_age_s: f64) -> Option<Duration> {
    let gap = interval_s.max(max_result_age_s) + max_result_age_s;
    Duration::try_from_secs_f64(gap).ok()
}

/// The window before a subject without a tracker is lost: `base` (the
/// store config's, already at least `lost_after`) raised to
/// `discovery.max_undetected_s` and to the [`detection_gap`]; see the
/// module docs. A discovery value that makes no duration raises nothing.
pub(super) fn untracked_window(base: Duration, discovery: &DiscoverySettings) -> Duration {
    let undetected = Duration::try_from_secs_f64(discovery.max_undetected_s).ok();
    let gap = detection_gap(1.0 / discovery.rate_hz, discovery.max_result_age_s);
    [undetected, gap]
        .into_iter()
        .flatten()
        .fold(base, Duration::max)
}

#[cfg(test)]
mod tests;
