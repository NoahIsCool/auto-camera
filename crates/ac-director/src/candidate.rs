//! Shot candidates, the scoring function, turn-taking and the jump-cut rule.
//!
//! Each tick the engine describes every shot it could put on air as a
//! [`ShotCandidate`]: its source, whether it is a wide or a subject shot, its
//! crop in normalized source coordinates, a `quality` in `0.0..=1.0` (how
//! well the shot shows its subject, computed by the engine), how `settled`
//! its camera is, and a `priority`, how many levels the operator ranked the
//! prompt of the shot's subject above the lowest-ranked one among the
//! subjects on offer. The director turns that into one number per shot with
//! [`score`]:
//!
//! ```text
//! score(c) = k(c) · q(c) + u · p(c) − v · r(c)
//!
//!   q(c) = quality clamped to 0..=1 (NaN counts as 0)
//!   k(c) = ScoreWeights::wide_weight for a wide, 1 for a subject shot
//!   p(c) = ShotCandidate::priority: levels above the lowest priority on
//!          offer, 0 for a wide and for every shot when all share one
//!   r(c) = clamp(1 − (now − t_used) / W, 0, 1) when the shot was last on
//!          program at t_used, else 0                       (recency, 0..=1)
//!   u    = ScoreWeights::priority_weight
//!   v    = ScoreWeights::variety_penalty, W = ScoreWeights::variety_window
//! ```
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
//! director's take rule reads and its scores do not).
//!
//! *Why a wide weight.* A wide has no tracking to lose, so the engine reports
//! it at quality 1 and it would win every comparison. Weighting it below 1
//! keeps it as the safety shot (fallback, establishing, rhythm breaks forced by
//! maximum dwell) without letting it crowd out well-tracked singles.
//!
//! *Why a recency penalty.* Professional rules ask for shots to change often
//! but not predictably. Penalising a shot that left program recently, with a
//! penalty that decays linearly to zero over `W`, makes the director rotate
//! among otherwise equal shots instead of bouncing between the top two.
//!
//! *Why turns.* The penalty orders the shots that left program within the
//! last `W`. A stage with more good shots than fit in that time (a dozen
//! instruments, twenty seconds each) has several whose penalty has run out,
//! and since quality is 1 for each of them their scores are equal, to the
//! bit. An arbitrary rule for such ties (the first in the list, say) would
//! go round the same few shots for ever and never reach the others. So
//! equal scores take turns ([`waited_longer`]): the shot longest off program
//! goes first, and one that was never on program before any that was. With
//! the penalty that makes one order, by time off program, over all the
//! shots of one quality and priority, however many there are: each has its
//! turn before any has a second one, as far as the other rules allow (a
//! jump cut from program is never suggested).
//!
//! *Why a priority term.* Quality says whether a shot shows its subject, not
//! whether that is the right subject: a well-tracked drummer and a
//! well-tracked pastor look the same to it. The operator ranks prompts
//! ("role priority"), and each level adds a fixed `u` to the shot, so with
//! equal quality the higher-priority prompt's shot wins. The term counts
//! levels above the lowest priority in use rather than the configured
//! number, so that only differences between prompts matter: with one
//! priority everywhere, every `p` is 0 and every score is exactly what it is
//! without the term, and a wide, which shows no prompt in particular, stands
//! with the lowest. At the default `u` = 0.05, two levels equal the
//! director's default margin δ (0.1), enough to displace an equal-quality
//! incumbent, while the widest spread the engine allows (four levels, 0.2)
//! stays below the variety penalty (0.3): priority tilts the rotation
//! towards the important subjects without ending it. A shot one level up is
//! worth the same as one shown 0.05 better, and loses to one shown more
//! than 0.05 better.
//!
//! Scores therefore lie in `−v..=max(1, k) + u · p_max`. The program shot is
//! compared with [`base_score`], which leaves out the recency term: being on
//! air is not "recent use" that should count against the incumbent. It keeps
//! the priority term, so an important shot on program is as hard to replace
//! as it was to choose.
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
    /// lowest priority among the subjects on offer (`p` in the [module
    /// docs](self)): 0 for a wide, and for every shot when all share one.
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

/// Weights of the scoring function (see the [module docs](self)).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoreWeights {
    /// Multiplier `k` applied to a wide's quality; subject shots use 1.
    pub wide_weight: f32,
    /// Bonus `u` per priority level of a shot's prompt.
    pub priority_weight: f32,
    /// Penalty `v` for a shot that has just left program.
    pub variety_penalty: f32,
    /// Window `W` over which the recency penalty decays to zero. A zero
    /// window disables the penalty.
    pub variety_window: Duration,
}

impl Default for ScoreWeights {
    fn default() -> Self {
        Self {
            wide_weight: 0.75,
            priority_weight: 0.05,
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

/// `k(c) · q(c) + u · p(c)`: the score without the recency term, used for
/// program.
///
/// With `p(c)` = 0 the priority term adds exactly zero, so the result is
/// `k(c) · q(c)` to the bit.
pub fn base_score(candidate: &ShotCandidate, weights: &ScoreWeights) -> f32 {
    let k = match candidate.kind {
        CandidateKind::Wide => weights.wide_weight,
        CandidateKind::Subject => 1.0,
    };
    k * candidate.quality() + weights.priority_weight * f32::from(candidate.priority)
}

/// `k(c) · q(c) + u · p(c) − v · r(c)`: how much the director wants
/// `candidate` next.
pub fn score(candidate: &ShotCandidate, now: Duration, weights: &ScoreWeights) -> f32 {
    base_score(candidate, weights)
        - weights.variety_penalty * recency(candidate.recently_used_at, now, weights.variety_window)
}

/// True when `a` has been off program longer than `b`: `a` was never on
/// program and `b` was, or `a` left it earlier. It is the director's rule
/// for equal scores ("Why turns" in the [module docs](self)); two shots that
/// were never on program, or left at the same instant, have waited equally.
pub fn waited_longer(a: &ShotCandidate, b: &ShotCandidate) -> bool {
    match (a.recently_used_at, b.recently_used_at) {
        (None, Some(_)) => true,
        (Some(a), Some(b)) => a < b,
        (_, None) => false,
    }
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
    fn each_priority_level_adds_the_priority_weight() {
        let w = ScoreWeights::default();
        let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, 0.8);
        c.priority = 2;
        assert!((score(&c, secs(100.0), &w) - (0.8 + 2.0 * 0.05)).abs() < 1e-6);
        // The program comparison keeps the priority, only recency goes.
        c.recently_used_at = Some(secs(85.0));
        assert!((base_score(&c, &w) - 0.9).abs() < 1e-6);
        assert!((score(&c, secs(100.0), &w) - (0.9 - 0.3 * 0.75)).abs() < 1e-6);
        // A level is worth the same on a wide, after its weight.
        let mut wide = cand(CandidateKind::Wide, "cam", Rect::FULL, 1.0);
        wide.priority = 1;
        assert!((score(&wide, secs(0.0), &w) - 0.8).abs() < 1e-6);
        // The largest level stays finite, and a zero weight ignores levels.
        c.priority = u8::MAX;
        assert!(score(&c, secs(100.0), &w).is_finite());
        let off = ScoreWeights {
            priority_weight: 0.0,
            ..w
        };
        assert!((base_score(&c, &off) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn one_level_is_worth_0_05_of_quality() {
        let w = ScoreWeights::default();
        for quality in [0.5, 0.6, 0.7, 0.8, 0.85] {
            let mut up = cand(CandidateKind::Subject, "cam", Rect::FULL, quality);
            up.priority = 1;
            let better = |by: f32| cand(CandidateKind::Subject, "cam", Rect::FULL, quality + by);
            let now = secs(0.0);
            // Tracked 0.05 better: the same score, up to f32 rounding.
            assert!((score(&up, now, &w) - score(&better(0.05), now, &w)).abs() < 1e-6);
            // Tracked more than 0.05 better: the level loses.
            assert!(score(&up, now, &w) < score(&better(0.06), now, &w));
        }
    }

    #[test]
    fn zero_priority_scores_exactly_as_without_the_term() {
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
                    // The formula before priorities: k · q − v · r.
                    let base = k * c.quality();
                    let old = base - w.variety_penalty * recency(used, now, w.variety_window);
                    assert_eq!(base_score(&c, &w).to_bits(), base.to_bits());
                    assert_eq!(score(&c, now, &w).to_bits(), old.to_bits());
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
    fn the_shot_longest_off_program_has_waited_longer() {
        let at = |used: Option<f64>| {
            let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, 1.0);
            c.recently_used_at = used.map(secs);
            c
        };
        let (never, early, late) = (at(None), at(Some(10.0)), at(Some(70.0)));
        // Never on program: before any shot that was.
        assert!(waited_longer(&never, &early) && waited_longer(&never, &late));
        assert!(!waited_longer(&early, &never) && !waited_longer(&late, &never));
        // Of two that were: the one that left earlier.
        assert!(waited_longer(&early, &late) && !waited_longer(&late, &early));
        // Equal waits: neither has waited longer, so the listing decides.
        assert!(!waited_longer(&never, &at(None)));
        assert!(!waited_longer(&early, &at(Some(10.0))));
    }

    #[test]
    fn shots_whose_penalty_has_run_out_score_alike_to_the_bit() {
        // The rule for equal scores is what orders these, so they must be
        // equal exactly, not nearly: a shot never on program, one that left
        // exactly a window ago and one that left long before.
        let w = ScoreWeights::default();
        let now = secs(1000.0);
        let at = |used: Option<f64>, priority: u8| {
            let mut c = cand(CandidateKind::Subject, "cam", Rect::FULL, 1.0);
            c.recently_used_at = used.map(secs);
            c.priority = priority;
            score(&c, now, &w).to_bits()
        };
        for priority in [0, 1, 4] {
            let never = at(None, priority);
            assert_eq!(at(Some(940.0), priority), never);
            assert_eq!(at(Some(3.5), priority), never);
            // Inside the window the score is lower, by the time off program.
            assert!(f32::from_bits(at(Some(950.0), priority)) < f32::from_bits(never));
            assert!(at(Some(950.0), priority) < at(Some(945.0), priority));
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
