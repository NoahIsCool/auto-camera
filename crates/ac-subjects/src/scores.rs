//! What a subject's own prompt scored it lately, and the score a newcomer
//! has to beat to take its slot.
//!
//! # Theory
//!
//! At capacity a candidate takes the slot of a subject of its own prompt
//! that it outscores ([`crate::associate`], admission). Both scores are
//! single looks of a detector, and a detector does not score one thing the
//! same from look to look: the frame is another one, a tiled pass saw the
//! thing at another size, someone walked in front of it. The score of a
//! guitar that never left its stand moves by several hundredths between
//! passes a second apart, as much as the margin a candidate must win by.
//!
//! Held against each other, two such looks replace subjects for no reason
//! whenever a prompt finds more things than it has slots for. On every
//! pass the luckiest look among the things left out meets the unluckiest
//! among those let in, and wins by any margin smaller than the noise. The
//! winner got in on a look better than its usual; its next ones are usual
//! again, which makes it the weakest subject of its prompt and the next to
//! go. A stage with nine microphone stands and five slots for them
//! replaced a subject, and its shots, about once a second, each living a
//! few seconds.
//!
//! So a subject defends the *best* score its prompt gave it within the
//! store's `score_memory`, not the newest ([`OwnScores::defended`]). A dip
//! costs it nothing, and a candidate gets in only on a look that beats,
//! by the margin, every look the subject had in that time: it has to be a
//! better match, not a luckier one. Each replacement also raises what the
//! next candidate must beat, since the winner defends the look that got it
//! in. Things of equal standing therefore stop taking turns after a few
//! passes, while something clearly better (a performer among audience
//! heads) still gets in on its first look.
//!
//! The memory is bounded in time, because what a subject once scored says
//! less and less about it: a guitarist who faced the camera a minute ago
//! and has had their back to it since is held to what they score now. The
//! newest score is never forgotten, however old: a subject that its prompt
//! has not found for a while (its alias did, or only the fast tracker
//! holds it) still defends what that prompt gave it last.
//!
//! # Invariants
//!
//! * Only scores of the subject's *primary* query are kept; an alias's are
//!   on another scale ([`crate::record`], "Two scores").
//! * [`OwnScores::defended`] is never below [`OwnScores::newest`], and
//!   both are `None` exactly when the primary query has not scored the
//!   subject.
//! * With a `score_memory` of zero only the newest score counts.
//! * At most [`MAX_LOOKS`] looks are kept, so the memory is bounded
//!   whatever the detector's rate; beyond that the oldest are forgotten
//!   early.

use std::collections::VecDeque;
use std::time::Duration;

/// The most looks one subject keeps: at the fastest discovery rate a
/// studio may ask for, well over the default `score_memory`. Only looks
/// that were each lower than the one before take a place each, so a real
/// subject keeps a handful.
pub const MAX_LOOKS: usize = 64;

/// The scores a subject's primary query gave it within the store's score
/// memory; see the module docs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OwnScores {
    /// `(pts, score)` of every look that no later look reached: times
    /// ascending, scores strictly descending. The last is the newest look,
    /// and the first within the memory is the best one in it.
    looks: VecDeque<(Duration, f64)>,
}

impl OwnScores {
    /// The scores of a subject admitted at `pts` with `score`.
    pub(crate) fn of(pts: Duration, score: f64) -> Self {
        Self {
            looks: VecDeque::from([(pts, score)]),
        }
    }

    /// Records that the primary query scored the subject `score` on the
    /// frame at `pts`, and forgets looks more than `memory` older.
    ///
    /// Results can arrive out of order. One older than the newest look is
    /// still the newest thing known about the subject, so it is recorded
    /// at that look's time rather than its own.
    pub(crate) fn record(&mut self, pts: Duration, score: f64, memory: Duration) {
        let pts = self
            .looks
            .back()
            .map_or(pts, |&(newest, _)| newest.max(pts));
        while self.looks.back().is_some_and(|&(_, s)| s <= score) {
            self.looks.pop_back();
        }
        if memory.is_zero() {
            // Nothing is remembered: a late result, recorded at the
            // newest look's time, must not leave that look defended.
            self.looks.clear();
        }
        self.looks.push_back((pts, score));
        let expired = |at: Duration| at.saturating_add(memory) < pts;
        while self.looks.len() > 1 && self.looks.front().is_some_and(|&(at, _)| expired(at)) {
            self.looks.pop_front();
        }
        while self.looks.len() > MAX_LOOKS {
            self.looks.pop_front();
        }
    }

    /// Forgets every score: the primary query changed, and the scores
    /// kept were the old one's.
    pub(crate) fn clear(&mut self) {
        self.looks.clear();
    }

    /// The newest score the primary query gave the subject, if it has
    /// scored it.
    pub fn newest(&self) -> Option<f64> {
        self.looks.back().map(|&(_, score)| score)
    }

    /// The score a candidate seen on the frame at `pts` must beat: the
    /// best the primary query gave the subject in the `memory` before
    /// `pts`, or the newest one when that is older still. `None` when the
    /// primary query has not scored the subject.
    pub fn defended(&self, pts: Duration, memory: Duration) -> Option<f64> {
        self.looks
            .iter()
            .find(|&&(at, _)| at.saturating_add(memory) >= pts)
            .or(self.looks.back())
            .map(|&(_, score)| score)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `s` seconds of media time.
    fn at(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    /// A memory of ten seconds.
    const MEMORY: Duration = Duration::from_secs(10);

    #[test]
    fn nothing_is_defended_before_the_first_score() {
        let scores = OwnScores::default();
        assert_eq!(scores.newest(), None);
        assert_eq!(scores.defended(at(5.0), MEMORY), None);
        let mut scores = OwnScores::of(at(1.0), 0.4);
        assert_eq!(scores.newest(), Some(0.4));
        scores.clear();
        assert_eq!(
            (scores.newest(), scores.defended(at(1.0), MEMORY)),
            (None, None)
        );
    }

    #[test]
    fn the_best_score_within_the_memory_is_defended_through_dips() {
        let mut scores = OwnScores::of(at(0.0), 0.50);
        for (i, score) in [0.42, 0.47, 0.40, 0.45].into_iter().enumerate() {
            let now = at(1.0 + i as f64);
            scores.record(now, score, MEMORY);
            assert_eq!(scores.newest(), Some(score));
            assert_eq!(scores.defended(now, MEMORY), Some(0.50), "after {score}");
        }
        // A better look replaces everything before it.
        scores.record(at(5.0), 0.55, MEMORY);
        assert_eq!(scores.defended(at(5.0), MEMORY), Some(0.55));
        assert_eq!(scores.looks.len(), 1);
    }

    #[test]
    fn a_best_score_is_forgotten_after_the_memory_and_the_next_best_takes_over() {
        let mut scores = OwnScores::of(at(0.0), 0.80);
        scores.record(at(4.0), 0.60, MEMORY);
        scores.record(at(8.0), 0.50, MEMORY);
        // Exactly the memory later the best look still counts; after that
        // the best of the rest does.
        assert_eq!(scores.defended(at(10.0), MEMORY), Some(0.80));
        assert_eq!(scores.defended(at(10.5), MEMORY), Some(0.60));
        assert_eq!(scores.defended(at(14.5), MEMORY), Some(0.50));
        // Reading forgets nothing; recording does.
        assert_eq!(scores.looks.len(), 3);
        scores.record(at(12.0), 0.45, MEMORY);
        assert_eq!(scores.looks.front(), Some(&(at(4.0), 0.60)));
        assert_eq!(scores.defended(at(12.0), MEMORY), Some(0.60));
    }

    #[test]
    fn the_newest_score_is_defended_however_old_it_is() {
        let mut scores = OwnScores::of(at(0.0), 0.70);
        scores.record(at(1.0), 0.30, MEMORY);
        // Its prompt has not found the subject for a minute.
        assert_eq!(scores.defended(at(61.0), MEMORY), Some(0.30));
        // The next look arrives long after: the old ones are gone, and it
        // is the only one left even though it is the lowest.
        scores.record(at(62.0), 0.20, MEMORY);
        assert_eq!(scores.looks.len(), 1);
        assert_eq!(scores.defended(at(62.0), MEMORY), Some(0.20));
    }

    #[test]
    fn without_a_memory_only_the_newest_score_counts() {
        let mut scores = OwnScores::of(at(0.0), 0.70);
        scores.record(at(1.0), 0.30, Duration::ZERO);
        assert_eq!(scores.defended(at(1.0), Duration::ZERO), Some(0.30));
        scores.record(at(2.0), 0.50, Duration::ZERO);
        scores.record(at(3.0), 0.40, Duration::ZERO);
        assert_eq!(scores.defended(at(3.0), Duration::ZERO), Some(0.40));
        assert_eq!(scores.looks.len(), 1);
    }

    #[test]
    fn a_result_out_of_order_counts_as_the_newest() {
        let mut scores = OwnScores::of(at(5.0), 0.40);
        // Computed on an older frame, applied later.
        scores.record(at(3.0), 0.60, MEMORY);
        assert_eq!(scores.newest(), Some(0.60));
        assert_eq!(scores.looks.back(), Some(&(at(5.0), 0.60)));
        assert_eq!(scores.defended(at(15.0), MEMORY), Some(0.60));
        // A lower one is the newest too, and with a memory the better
        // look before it is still defended.
        let mut scores = OwnScores::of(at(5.0), 0.70);
        scores.record(at(4.5), 0.30, MEMORY);
        assert_eq!(scores.newest(), Some(0.30));
        assert_eq!(scores.defended(at(5.0), MEMORY), Some(0.70));
        // Without one, the newest is all there is, although it is
        // recorded at the time of the look it came after.
        let mut scores = OwnScores::of(at(5.0), 0.70);
        scores.record(at(4.5), 0.30, Duration::ZERO);
        assert_eq!(scores.newest(), Some(0.30));
        for now in [4.5, 5.0, 5.1] {
            assert_eq!(scores.defended(at(now), Duration::ZERO), Some(0.30));
        }
    }

    #[test]
    fn the_number_of_looks_kept_is_bounded() {
        let mut scores = OwnScores::of(at(0.0), 1.0);
        // Ever lower scores, faster than any detector: each takes a place.
        let memory = Duration::from_secs(3600);
        for i in 1..=200 {
            let score = 1.0 - 0.001 * f64::from(i);
            scores.record(at(0.01 * f64::from(i)), score, memory);
        }
        assert_eq!(scores.looks.len(), MAX_LOOKS);
        assert_eq!(scores.newest(), Some(0.8));
        // The oldest were forgotten early: the best kept is the 137th.
        let best = scores.defended(at(2.0), memory).unwrap();
        assert!((best - 0.863).abs() < 1e-9, "{best}");
    }
}
