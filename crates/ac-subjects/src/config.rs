//! Store tuning and its validation.
//!
//! Every threshold that decides identity lives in [`StoreConfig`]. The
//! defaults follow the rebuild specification and the proof of concept's
//! measured settings: a soft cap on the subjects per camera (hard cap 16),
//! detector confidence 0.35, association at IoU 0.3, cross-query aliasing
//! above IoU 0.8, "lost" after one second without a confident observation
//! and retirement after 30 seconds lost. A subject that only its detections
//! observe, about once a second, has three seconds before it is lost (see
//! [`crate::store`], "Two clocks"). For four seconds after it was lost, a
//! subject can be re-identified by a detection within a walk of it. At
//! capacity a newcomer displaces a subject of its own query when it beats
//! the best score that query gave the subject in the last ten seconds by
//! 0.05 (see [`crate::associate`], re-identification and admission, and
//! [`crate::scores`]).
//!
//! The soft cap is 12, not the 8 the store started with. A real stage
//! holds more than its performers: audience heads, photos on a projection
//! screen and instruments on stands each take a slot until the operator
//! hides them, so 8 slots can be gone before the band walks on. Twelve
//! stays inside what the rest of the pipeline was measured for. The
//! template tracker is benchmarked at 16 subjects, well inside a frame
//! interval, and its cost grows by under a millisecond of one core per
//! subject (see `ac-vision`'s tracker cost model), which also covers the
//! 24 a store holds at worst with 12 more set aside. The operator window
//! lays out any number of shots, scrolling when tiles get small.
//!
//! A config is checked once, when a [`SubjectStore`](crate::SubjectStore) is
//! built, so the hot paths never see NaN thresholds or a zero capacity.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::event::StoreError;

/// Largest [`StoreConfig::max_subjects`] a config may ask for. A store keeps
/// at most as many subjects again set aside, so it never holds more than
/// twice this.
pub const HARD_CAP: usize = 16;

/// Tuning for a [`SubjectStore`](crate::SubjectStore).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StoreConfig {
    /// Number of slots, in `1..=`[`HARD_CAP`]: admission never takes the
    /// subjects in play (tracking, lost and pinned alike) above it. Subjects
    /// the operator set aside (hidden, and neither pinned nor on air) hold
    /// no slot; at most this many of them are kept as well. See
    /// [`crate::store`], "Capacity".
    pub max_subjects: usize,
    /// Detections scoring below this are ignored, in `0.0..=1.0`.
    pub min_score: f32,
    /// Smallest IoU at which a detection can continue an existing subject of
    /// the same query, in `(0.0, 1.0]`.
    pub match_iou: f64,
    /// A detection overlapping a subject of another query *above* this IoU,
    /// and covering the same extent (a whole person, or an object), is the
    /// same entity (an alias), never a new subject, in `match_iou..1.0`.
    /// The same threshold marks two subjects of one extent as duplicates of
    /// each other. Requiring `alias_iou >= match_iou` guarantees that an
    /// alias is never weaker evidence than an ordinary match.
    pub alias_iou: f64,
    /// When a matched detection overlaps the subject's current box by less
    /// than this IoU, the fast tracker has drifted and is restarted from the
    /// detection, in `0.0..=1.0`.
    pub reseed_iou: f64,
    /// A tracking subject becomes lost after this long without a confident
    /// observation. Must be positive.
    pub lost_after: Duration,
    /// A tracking subject whose fast tracker is not running (its start
    /// failed: the box is too small or has no texture) is observed by its
    /// detections alone, and becomes lost after this long without one. At
    /// least `lost_after`. It has to span the detector's interval plus its
    /// latency, or such a subject is lost and recovered on every pass.
    pub lost_after_untracked: Duration,
    /// A lost subject that nothing protects is retired after this long lost.
    pub retire_after: Duration,
    /// How long the store expects a lost subject back. For this long
    /// after it was lost, a subject can be re-identified by a detection
    /// that no longer overlaps it but lies within a walk of where it was
    /// last seen ([`crate::associate`], re-identification), and its slot
    /// goes to nothing but what may be its own entity
    /// ([`crate::associate::admit`]); a lost subject that was never
    /// confirmed is retired after it. Zero turns all of that off: overlap
    /// is the only way back, and a lost subject's slot is free at once.
    /// It also retires a subject that one look admitted as soon as a pass
    /// misses it, so a small thing that the detector finds now and then
    /// is a new subject each time.
    pub reidentify_within: Duration,
    /// Track observations below this confidence are ignored, in `0.0..=1.0`.
    pub track_min_confidence: f32,
    /// At capacity, with no lost subject to evict, a newcomer displaces an
    /// unretained tracking subject of its own query when it beats the
    /// score that subject defends by at least this much, in `0.0..=1.0`.
    /// The margin keeps two near-equal boxes from taking turns. Scores of
    /// different queries are never compared, a subject's alias queries
    /// included: they are on different scales.
    pub displace_margin: f32,
    /// A subject defends the best score its primary query gave it within
    /// this long, so that one poor look (someone walked in front of it)
    /// does not cost it its slot ([`crate::scores`]). Zero leaves only the
    /// newest score.
    pub score_memory: Duration,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            max_subjects: 12,
            min_score: 0.35,
            match_iou: 0.3,
            alias_iou: 0.8,
            reseed_iou: 0.5,
            lost_after: Duration::from_secs(1),
            lost_after_untracked: Duration::from_secs(3),
            retire_after: Duration::from_secs(30),
            reidentify_within: Duration::from_secs(4),
            track_min_confidence: 0.5,
            displace_margin: 0.05,
            score_memory: Duration::from_secs(10),
        }
    }
}

/// True when `v` is a finite number in `0.0..=1.0`.
fn unit(v: f64) -> bool {
    (0.0..=1.0).contains(&v)
}

impl StoreConfig {
    /// Checks every field, returning the first problem found.
    pub fn validate(&self) -> Result<(), StoreError> {
        let fail = |what: &'static str| Err(StoreError::InvalidConfig(what));
        if !(1..=HARD_CAP).contains(&self.max_subjects) {
            return fail("max_subjects must be in 1..=16");
        }
        if !unit(f64::from(self.min_score)) {
            return fail("min_score must be in 0..=1");
        }
        if !(unit(self.match_iou) && self.match_iou > 0.0) {
            return fail("match_iou must be in (0, 1]");
        }
        if !(self.alias_iou >= self.match_iou && self.alias_iou < 1.0) {
            return fail("alias_iou must be in [match_iou, 1)");
        }
        if !unit(self.reseed_iou) {
            return fail("reseed_iou must be in 0..=1");
        }
        if self.lost_after.is_zero() {
            return fail("lost_after must be positive");
        }
        if self.lost_after_untracked < self.lost_after {
            return fail("lost_after_untracked must be at least lost_after");
        }
        if !unit(f64::from(self.track_min_confidence)) {
            return fail("track_min_confidence must be in 0..=1");
        }
        if !unit(f64::from(self.displace_margin)) {
            return fail("displace_margin must be in 0..=1");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid_and_matches_the_spec() {
        let c = StoreConfig::default();
        assert_eq!(c.validate(), Ok(()));
        // Raised from the first 8; see the module docs.
        assert_eq!(c.max_subjects, 12);
        assert!(c.max_subjects < HARD_CAP);
        assert_eq!(c.match_iou, 0.3);
        assert_eq!(c.alias_iou, 0.8);
        assert_eq!(c.lost_after, Duration::from_secs(1));
        assert_eq!(c.lost_after_untracked, Duration::from_secs(3));
        assert_eq!(c.retire_after, Duration::from_secs(30));
    }

    #[test]
    fn the_untracked_window_is_at_least_the_tracked_one() {
        let d = StoreConfig::default();
        let shorter = StoreConfig {
            lost_after_untracked: d.lost_after - Duration::from_millis(1),
            ..d
        };
        assert_eq!(
            shorter.validate(),
            Err(StoreError::InvalidConfig(
                "lost_after_untracked must be at least lost_after"
            ))
        );
        // Raising `lost_after` alone runs into the same check.
        let raised = StoreConfig {
            lost_after: Duration::from_secs(5),
            ..d
        };
        assert!(raised.validate().is_err());
        let equal = StoreConfig {
            lost_after_untracked: d.lost_after,
            ..d
        };
        assert_eq!(equal.validate(), Ok(()));
        let long = StoreConfig {
            lost_after_untracked: Duration::MAX,
            ..d
        };
        assert_eq!(long.validate(), Ok(()));
    }

    #[test]
    fn capacity_must_be_within_the_hard_cap() {
        for max_subjects in [0, HARD_CAP + 1] {
            let c = StoreConfig {
                max_subjects,
                ..StoreConfig::default()
            };
            assert!(matches!(c.validate(), Err(StoreError::InvalidConfig(_))));
        }
        let c = StoreConfig {
            max_subjects: HARD_CAP,
            ..StoreConfig::default()
        };
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn nan_and_out_of_range_thresholds_are_rejected() {
        let d = StoreConfig::default();
        let bad = [
            StoreConfig {
                min_score: f32::NAN,
                ..d
            },
            StoreConfig {
                match_iou: 0.0,
                ..d
            },
            StoreConfig {
                match_iou: f64::NAN,
                ..d
            },
            StoreConfig {
                alias_iou: 1.0,
                ..d
            },
            StoreConfig {
                alias_iou: 0.2,
                ..d
            },
            StoreConfig {
                reseed_iou: -0.1,
                ..d
            },
            StoreConfig {
                lost_after: Duration::ZERO,
                ..d
            },
            StoreConfig {
                track_min_confidence: 1.5,
                ..d
            },
            StoreConfig {
                displace_margin: f32::NAN,
                ..d
            },
            StoreConfig {
                displace_margin: -0.1,
                ..d
            },
        ];
        for c in bad {
            assert!(c.validate().is_err(), "{c:?} should be rejected");
        }
    }

    #[test]
    fn any_reidentification_window_is_allowed() {
        let d = StoreConfig::default();
        assert_eq!(d.reidentify_within, Duration::from_secs(4));
        for reidentify_within in [Duration::ZERO, Duration::from_millis(1), Duration::MAX] {
            let c = StoreConfig {
                reidentify_within,
                ..d
            };
            assert_eq!(c.validate(), Ok(()));
        }
    }

    #[test]
    fn zero_retire_delay_is_allowed() {
        let c = StoreConfig {
            retire_after: Duration::ZERO,
            ..StoreConfig::default()
        };
        assert_eq!(c.validate(), Ok(()));
    }
}
