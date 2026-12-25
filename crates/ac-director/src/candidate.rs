//! Shot candidates, the score that says when one shot is better than
//! another, and the jump-cut rule.
//!
//! Each tick the engine describes every shot it could put on air as a
//! [`ShotCandidate`]: its source, whether it is a wide or a subject shot, its
//! crop in normalized source coordinates, a `quality` in `0.0..=1.0` (how
//! well the shot shows its subject, computed by the engine), how `settled`
//! its camera is, and a `priority`, how many levels the operator ranked the
//! prompt of the shot's subject above the lowest-ranked one among the
//! subjects on offer.
//!
//! The director asks two separate questions about these shots. *Whose turn
//! is it?* is answered by [`crate::turn`], from how long each shot has
//! waited and how much its prompt's priority makes that waiting count.
//! *Is the shot that is waiting better than the one on air?* is answered
//! here, with one number per shot:
//!
//! ```text
//! score(c) = k(c) · q(c) − v · r(c)
//!
//!   q(c) = quality clamped to 0..=1 (NaN counts as 0)
//!   k(c) = ScoreWeights::wide_weight for a wide, 1 for a subject shot
//!   r(c) = clamp(1 − (now − t_used) / W, 0, 1) when the shot was last on
//!          program at t_used, else 0                       (recency, 0..=1)
//!   v    = ScoreWeights::variety_penalty, W = ScoreWeights::variety_window
//! ```
//!
//! The shot on program is given [`base_score`], the same without the
//! recency term: being on air is not "recent use" that should count against
//! it. When the suggested shot's score leads program's base score by the
//! director's margin for its hold time, the director cuts before the shot
//! on air has had its full time ([`crate::director`], step 7). That is the
//! score's whole use.
//!
//! *What quality is, and is not.* Quality answers one question: does the
//! picture show the subject? The engine gives 1 to every shot that does,
//! whoever is in it, and less only where the tracker doubts the subject or
//! part of it is outside the crop. It does not grade how good the tracker's
//! fit is beyond "believed", and it does not count whether the camera is
//! at rest. Both used to be in it (quality was tracking confidence times
//! framing settledness), and both are properties of a subject that moves: a
//! person who walks fits their template less closely than a guitar on its
//! stand, and their camera, which follows them, is seldom at rest. Graded
//! that way, every shot of a still thing outranked every shot of a person
//! in motion, all the time, and on a stage full of instruments the speaker
//! who paced was never chosen. What to show is a question about the
//! subject; whether the camera is at rest is a question about the moment of
//! the cut, and is asked there ([`ShotCandidate::settled`], which the
//! director's take rule reads and neither its scores nor its turns do).
//!
//! *Why a wide weight.* A wide has no tracking to lose, so the engine reports
//! it at quality 1. Weighting it below 1 puts a subject shot that shows its
//! subject ahead of the wide by more than the margin: a wide on program
//! gives way to such a shot as soon as the minimum dwell allows (unless
//! that shot has only just been on air), and a subject shot on program
//! never gives way to the wide for being worse. The wide stays the safety
//! shot (establishing, fallback, and the shot to go to when no subject
//! shot is a good picture) without crowding out the singles: it is not
//! one of the shots that take turns ([`crate::turn`], *The wide*).
//!
//! *Why a recency penalty.* A shot that has only just left program should
//! not cut its successor short: without the penalty two shots of unequal
//! quality would alternate at the minimum dwell. The penalty decays
//! linearly to zero over `W`.
//!
//! *Why no priority term.* The operator's ranking of prompts says how often
//! a shot should come round, not that it is a better picture: a well-shown
//! drummer is no worse to look at than a well-shown pastor. Priority
//! therefore weighs the turns ([`crate::turn`]) and is absent here, so a
//! shot of a lower prompt, once its turn has come, has its full time on air
//! like any other.
//!
//! Scores therefore lie in `−v..=max(1, k)`.
//!
//! The jump-cut rule ([`is_jump_cut`]) forbids cutting between two shots of
//! the same source whose crops overlap with IoU above a threshold (0.4 by
//! default): the viewer would see the picture lurch rather than a new shot.

use std::time::Duration;

use ac_core::{Rect, ShotId, ShotTarget, SourceId};
use serde::{Deserialize, Serialize};

/// Whether a candidate shows a whole source or frames a subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateKind {
    /// The whole picture of a source: the safety and establishing shot.
    Wide,
    /// A tracked subject framed by a preset.
    Subject,
}

impl From<&ShotTarget> for CandidateKind {
    fn from(target: &ShotTarget) -> Self {
        match target {
            ShotTarget::Wide { .. } => CandidateKind::Wide,
            ShotTarget::Subject { .. } => CandidateKind::Subject,
        }
    }
}

/// One shot the director may suggest, as seen on one tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShotCandidate {
    /// Shot identity, shared with the switcher.
    pub id: ShotId,
    /// Source the shot crops from.
    pub source: SourceId,
    /// Wide or subject shot.
    pub kind: CandidateKind,
    /// Current crop in normalized source coordinates.
    pub crop: Rect,
    /// How well the shot shows its subject, in `0.0..=1.0`, from the
    /// engine: 1 for a wide and for a subject its tracker is sure of that
    /// lies inside the crop (see the [module docs](self)). Out-of-range
    /// values are clamped and NaN counts as `0.0`.
    pub quality: f32,
    /// How close the shot's camera is to rest on its framing, in
    /// `0.0..=1.0`, from the engine: 1 for a wide and for a crop that has
    /// arrived, less while it travels. It times the director's takes and
    /// never enters a score. Out-of-range values are clamped and NaN counts
    /// as `0.0`.
    pub settled: f32,
    /// False when the shot cannot be shown (source down, subject retired).
    pub available: bool,
    /// When the shot was last on program (media clock), if ever.
    pub recently_used_at: Option<Duration>,
    /// Priority levels the prompt of the shot's subject stands above the
    /// lowest priority among the subjects on offer (`p` of
    /// [`crate::turn`]): 0 for a wide, and for every shot when all share
    /// one.
    pub priority: u8,
}

impl ShotCandidate {
    /// Quality clamped to `0.0..=1.0`, with NaN mapped to `0.0`.
    pub fn quality(&self) -> f32 {
        unit(self.quality)
    }

    /// Settledness clamped to `0.0..=1.0`, with NaN mapped to `0.0`.
    pub fn settled(&self) -> f32 {
        unit(self.settled)
    }

    /// True when the crop is finite and has a positive size.
    ///
    /// A candidate with an invalid crop cannot be rendered, so the director
    /// never suggests it and never uses it for the jump-cut test.
    pub fn has_valid_crop(&self) -> bool {
        let r = &self.crop;
        [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
    }
}

/// `value` clamped to `0.0..=1.0`, with NaN mapped to `0.0`.
fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Weights of the score (see the [module docs](self)) and of the turns
/// ([`crate::turn`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoreWeights {
    /// Multiplier `k` applied to a wide's quality in its score; subject
    /// shots use 1. It is also the line between the tiers of the turns: a
    /// subject shot whose score before the penalty is at least this has
    /// its turn before the wide ([`crate::turn::tier`]). It is in no turn
    /// weight.
    pub wide_weight: f32,
    /// Ratio `ρ` by which each priority level of a shot's prompt multiplies
    /// its turn weight: how many times as often a shot one level up comes
    /// round. At 1 priorities change nothing.
    pub priority_ratio: f32,
    /// Penalty `v` for a shot that has just left program.
    pub variety_penalty: f32,
    /// Window `W` over which the recency penalty decays to zero, and the
    /// wait a shot new to the director is credited with. A zero window
    /// disables both.
    pub variety_window: Duration,
}

impl Default for ScoreWeights {
    fn default() -> Self {
        Self {
            wide_weight: 0.75,
            priority_ratio: 1.5,
            variety_penalty: 0.3,
            variety_window: Duration::from_secs(60),
        }
    }
}

/// Recency `r` in `0.0..=1.0`: 1 for a shot that has just left program,
/// decaying linearly to 0 after `window`. A shot never used scores 0.
///
/// A `used_at` later than `now` (a clock glitch) counts as just used.
pub fn recency(used_at: Option<Duration>, now: Duration, window: Duration) -> f32 {
    let Some(used_at) = used_at else {
        return 0.0;
    };
    if window.is_zero() {
        return 0.0;
    }
    let age = now.saturating_sub(used_at);
    (1.0 - age.as_secs_f32() / window.as_secs_f32()).clamp(0.0, 1.0)
}

/// `k(c) · q(c)`: the score without the recency term, used for program.
pub fn base_score(candidate: &ShotCandidate, weights: &ScoreWeights) -> f32 {
    let k = match candidate.kind {
        CandidateKind::Wide => weights.wide_weight,
        CandidateKind::Subject => 1.0,
    };
    k * candidate.quality()
}

/// `k(c) · q(c) − v · r(c)`: how good a picture `candidate` would be on air
/// now, for comparing it with the shot on program.
pub fn score(candidate: &ShotCandidate, now: Duration, weights: &ScoreWeights) -> f32 {
    base_score(candidate, weights)
        - weights.variety_penalty * recency(candidate.recently_used_at, now, weights.variety_window)
}

/// True when cutting from `from` to `to` would be a jump cut: both shots crop
/// the same source and their crops overlap with IoU above `max_iou`.
///
/// Shots with an invalid crop are never judged jump cuts; they are filtered
/// out elsewhere.
pub fn is_jump_cut(from: &ShotCandidate, to: &ShotCandidate, max_iou: f64) -> bool {
    from.source == to.source
        && from.has_valid_crop()
        && to.has_valid_crop()
        && from.crop.iou(&to.crop) > max_iou
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac_core::SubjectId;

    fn cand(kind: CandidateKind, source: &str, crop: Rect, quality: f32) -> ShotCandidate {
        ShotCandidate {
            id: ShotId("s".into()),
            source: SourceId(source.into()),
            kind,
            crop,
            quality,
            settled: 1.0,
            available: true,
            recently_used_at: None,
            priority: 0,
        }
    }

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn score_follows_documented_formula() {
        let w = ScoreWeights::default();
        let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, 0.8);
        assert!((score(&c, secs(100.0), &w) - 0.8).abs() < 1e-6);
        // Left program 15 s ago with a 60 s window: r = 0.75, penalty 0.225.
        c.recently_used_at = Some(secs(85.0));
        assert!((score(&c, secs(100.0), &w) - (0.8 - 0.3 * 0.75)).abs() < 1e-6);
        let wide = cand(CandidateKind::Wide, "cam", Rect::FULL, 1.0);
        assert!((score(&wide, secs(0.0), &w) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn base_score_ignores_recency() {
        let w = ScoreWeights::default();
        let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, 0.6);
        c.recently_used_at = Some(secs(10.0));
        assert!((base_score(&c, &w) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn priority_is_in_no_score() {
        let w = ScoreWeights::default();
        for kind in [CandidateKind::Wide, CandidateKind::Subject] {
            let mut c = cand(kind, "cam", Rect::FULL, 0.8);
            c.recently_used_at = Some(secs(85.0));
            let (waiting, on_air) = (score(&c, secs(100.0), &w), base_score(&c, &w));
            for priority in [1, 2, 4, u8::MAX] {
                c.priority = priority;
                assert_eq!(score(&c, secs(100.0), &w).to_bits(), waiting.to_bits());
                assert_eq!(base_score(&c, &w).to_bits(), on_air.to_bits());
            }
        }
    }

    #[test]
    fn the_score_is_weighted_quality_less_recency_to_the_bit() {
        let w = ScoreWeights::default();
        for kind in [CandidateKind::Wide, CandidateKind::Subject] {
            let k = if kind == CandidateKind::Wide {
                w.wide_weight
            } else {
                1.0
            };
            for quality in [0.0, 0.3, 0.55, 0.8, 0.95, 1.0, 1.4, -0.1, f32::NAN] {
                for used in [None, Some(secs(0.0)), Some(secs(42.5)), Some(secs(99.0))] {
                    let mut c = cand(kind, "cam", Rect::FULL, quality);
                    c.recently_used_at = used;
                    let now = secs(100.0);
                    let base = k * c.quality();
                    let whole = base - w.variety_penalty * recency(used, now, w.variety_window);
                    assert_eq!(base_score(&c, &w).to_bits(), base.to_bits());
                    assert_eq!(score(&c, now, &w).to_bits(), whole.to_bits());
                    assert!(score(&c, now, &w).is_finite());
                }
            }
        }
    }

    #[test]
    fn recency_decays_linearly_and_handles_edges() {
        let window = secs(60.0);
        assert_eq!(recency(None, secs(5.0), window), 0.0);
        assert!((recency(Some(secs(0.0)), secs(0.0), window) - 1.0).abs() < 1e-6);
        assert!((recency(Some(secs(0.0)), secs(30.0), window) - 0.5).abs() < 1e-6);
        assert_eq!(recency(Some(secs(0.0)), secs(120.0), window), 0.0);
        // A timestamp from the future counts as just used.
        assert!((recency(Some(secs(10.0)), secs(5.0), window) - 1.0).abs() < 1e-6);
        // A zero window disables the penalty.
        assert_eq!(recency(Some(secs(1.0)), secs(1.0), Duration::ZERO), 0.0);
    }

    #[test]
    fn quality_and_settledness_are_sanitised() {
        let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, f32::NAN);
        c.settled = f32::NAN;
        assert_eq!((c.quality(), c.settled()), (0.0, 0.0));
        (c.quality, c.settled) = (1.7, f32::INFINITY);
        assert_eq!((c.quality(), c.settled()), (1.0, 1.0));
        (c.quality, c.settled) = (-0.2, f32::NEG_INFINITY);
        assert_eq!((c.quality(), c.settled()), (0.0, 0.0));
        (c.quality, c.settled) = (0.25, 0.75);
        assert_eq!((c.quality(), c.settled()), (0.25, 0.75));
    }

    #[test]
    fn settledness_never_enters_a_score() {
        let w = ScoreWeights::default();
        let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, 0.8);
        c.priority = 1;
        c.recently_used_at = Some(secs(85.0));
        let (at_rest, on_air) = (score(&c, secs(100.0), &w), base_score(&c, &w));
        for settled in [0.0, 0.3, 0.99, f32::NAN] {
            c.settled = settled;
            assert_eq!(score(&c, secs(100.0), &w).to_bits(), at_rest.to_bits());
            assert_eq!(base_score(&c, &w).to_bits(), on_air.to_bits());
        }
    }

    #[test]
    fn crop_validity() {
        let mut c = cand(
            CandidateKind::Subject,
            "cam",
            Rect::new(0.1, 0.1, 0.2, 0.2),
            1.0,
        );
        assert!(c.has_valid_crop());
        c.crop.w = 0.0;
        assert!(!c.has_valid_crop());
        c.crop = Rect::new(f64::NAN, 0.0, 0.2, 0.2);
        assert!(!c.has_valid_crop());
    }

    #[test]
    fn jump_cut_needs_same_source_and_high_overlap() {
        let medium = cand(
            CandidateKind::Subject,
            "cam",
            Rect::new(0.3, 0.2, 0.4, 0.4),
            1.0,
        );
        // Tighter crop inside the medium: IoU = 0.09 / 0.16 ≈ 0.56.
        let close = cand(
            CandidateKind::Subject,
            "cam",
            Rect::new(0.35, 0.25, 0.3, 0.3),
            1.0,
        );
        assert!(is_jump_cut(&medium, &close, 0.4));
        assert!(!is_jump_cut(&medium, &close, 0.6));
        let other_source = ShotCandidate {
            source: SourceId("cam2".into()),
            ..close.clone()
        };
        assert!(!is_jump_cut(&medium, &other_source, 0.4));
        // The wide against a medium crop overlaps by 0.16 only.
        let wide = cand(CandidateKind::Wide, "cam", Rect::FULL, 1.0);
        assert!(!is_jump_cut(&medium, &wide, 0.4));
    }

    #[test]
    fn kind_follows_shot_target() {
        let wide = ShotTarget::Wide {
            source: SourceId("cam".into()),
        };
        let subject = ShotTarget::Subject {
            source: SourceId("cam".into()),
            subject: SubjectId(1),
            preset: "medium".into(),
        };
        assert_eq!(CandidateKind::from(&wide), CandidateKind::Wide);
        assert_eq!(CandidateKind::from(&subject), CandidateKind::Subject);
    }
}
