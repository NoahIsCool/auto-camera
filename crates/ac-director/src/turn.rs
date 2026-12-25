//! Whose turn it is: how the director shares the air among the shots.
//!
//! A stage offers many shots that are all good: every tracked person and
//! instrument, each framed once or twice, and a wide. Which of them is the
//! better picture is seldom the question (the score in [`crate::candidate`]
//! says when it is). The question is in what order to show them, and how
//! often each. The director answers it as a queue does: every shot waits
//! its turn, and the wait counts for more the more the shot matters.
//!
//! ```text
//! claim(c)  = weight(c) · waited(c)
//!
//!   weight(c) = q(c) · ρ^p(c)
//!   q(c) = quality clamped to 0..=1 (NaN counts as 0), as the director
//!          believes it: a drop that has not lasted does not count
//!          (crate::doubt)
//!   p(c) = ShotCandidate::priority: levels above the lowest priority on
//!          offer, 0 for a wide and for every shot when all share one
//!   ρ    = ScoreWeights::priority_ratio
//!   waited(c) = now − t_used        for a shot last on program at t_used
//!             = now − t_seen + W    for a shot never on program that the
//!                                   director first saw listed at t_seen
//!   W    = ScoreWeights::variety_window
//! ```
//!
//! Among the eligible shots of the first [`Tier`] that has any (subject
//! shots before wides, see below), the one with the largest claim is the
//! one to suggest; among equal claims, the one listed first.
//!
//! # Theory
//!
//! *Turns.* A claim is zero when a shot leaves program and grows while it
//! waits, so among shots of one weight the largest claim is the longest
//! wait: each has its turn before any has a second one, as far as the
//! other rules allow (a jump cut from program is never suggested).
//!
//! *Shares.* A shot of weight `w` reaches any given claim in `1 / w` of the
//! time a shot of weight 1 needs. In a steady rotation every shot is taken
//! at about one level of claim `A`, so a shot is off program for about
//! `A / w` between its turns: with turns of length `T` it has one turn in
//! every `A / w + T`, and `A` is the level at which the turns of all fill
//! the time, `Σ T / (A / wᵢ + T) = 1`. On a full stage `A / w` is many
//! turns long and twice the weight is nearly twice as often; a dozen shots
//! over four levels have their turns within a sixth of that arithmetic.
//!
//! *Few shots.* With few shots the shares are more even than the weights.
//! Turns are whole and the shot on program is never its own successor: two
//! shots can only alternate, the heaviest of three has every other turn at
//! most, and one shot two levels up among five has every third turn or
//! every fourth, as the timing falls, where the arithmetic says a share
//! between the two. The suggestion is also chosen
//! a turn ahead, when the shot before it goes on air, so the claim of a
//! heavier shot, which grows faster, is read that much early, and to
//! displace the suggestion later it must pass it by the director's margin.
//! Where two claims are level at the choice (a shot one level up that has
//! been off for two turns against one off for three, at `ρ` = 1.5) the
//! level can count for nothing, and a take a tick late can turn such an
//! order round.
//!
//! *Weight never costs a turn.* When a shot becomes the suggestion, no
//! eligible shot of its tier has a larger claim. One of at least its
//! weight has then waited no longer than it has: it left program later.
//! So between two turns of one shot, every shot of its tier and of at
//! least its weight that stays eligible has a turn of its own (a newcomer
//! excepted while its credit runs, see *New shots*). In a small pool a
//! higher priority may win a shot little; it never loses it anything.
//! What can lose a shot turns is its own picture: a shot is not eligible
//! while it would be a jump cut from program, so two framings of one
//! person that overlap that much never follow each other. Between them
//! they have every other turn at most, whatever their weight: beside one
//! other shot, each has half the turns of that one (see *Jump cuts*).
//!
//! *Why the weight multiplies.* The first director added a fixed bonus per
//! priority level to a score whose recency penalty ran out after `W`. A
//! bonus that is added shifts a shot's turn by a fixed time, and what that
//! does depends on how many shots there are. With few, the shift tilted the
//! rotation as meant. With enough shots of the top prompts to fill `W`
//! between them (seven or so), none of their penalties was ever still
//! running when their turns came, the bonus alone decided, and every lower
//! prompt was left out for good: a replay of a band with the prompts
//! person, guitarist, drummer and guitar never showed the drummer. A wait
//! that is multiplied has neither fault: the ratio between two shots'
//! turns is the same in every pool, and no shot can be left out.
//!
//! *No shot is left out.* A waiting shot's claim grows without bound, and
//! every other shot's claim returns to zero each time it has its turn. So
//! any shot of positive weight that stays eligible outgrows all the others
//! of its tier in the end, by any margin the director's hysteresis asks
//! for. How long that takes is bounded. Let `n` shots of the first tier
//! stay eligible, with takes at least every `D`; let `w⁺` be the largest
//! of their weights, `δ` the director's margin and `h` its hold, counted
//! in whole ticks. Then whenever `n` takes in a row pass over a shot of
//! weight `w`, that shot has waited, at the last of them,
//!
//! ```text
//! at most  (n − 2) · D · ((1 + δ) · w⁺ / w + 1) + h.
//! ```
//!
//! *Proof.* Call the shot X. A take of a shot S at `t` means that at some
//! `t′` in `[t − h, t]` X's claim was at most `1 + δ` times S's. Either S
//! became the suggestion within the last `h`, and then it had the largest
//! claim at that moment; or it has been the suggestion for longer, and
//! then X cannot have led it by the margin on every tick of the hold, or
//! the director would have replaced S instead of taking it. Now among `n`
//! takes that pass X over, two are of one shot S, since only `n − 1` other
//! shots are in the rotation. At the second of them S had waited through
//! the turns between its own two, `(n − 2) · D` at most, so its claim was
//! at most `w⁺ · (n − 2) · D`, at `t′` as well. X's wait at `t′`, times
//! `w`, is at most `1 + δ` times that, and `t′` is at most `h` before the
//! take: at that take X has waited `(n − 2) · D · (1 + δ) · w⁺ / w + h` at
//! most, and the takes that remain of the `n` add `(n − 2) · D` at most. ∎
//!
//! *Jump cuts.* Both results are about shots that stay eligible, and a
//! shot is not eligible while it would be a jump cut from program (the
//! same camera and largely the same picture). Mostly that only orders the
//! turns: the shot goes after one it is no jump cut from. But a shot that
//! is a jump cut from every other good shot is eligible only while none
//! of them is on program, and the wide, from which it could be cut to,
//! stands behind them all and is never taken while one of them can be.
//! Three people side by side on one camera with one framing each are the
//! case: the outer two alternate and the one in the middle is not shown,
//! whatever their priority. With two framings each (a medium and a close
//! overlap little) all six shots share the air evenly. The rule that is
//! missing is that a jump cut should bar a cut and not a turn: the
//! director should go to such a shot by way of another.
//!
//! *Quality.* Within a tier, a shot that shows a little less of its
//! subject has less weight by that much and waits longer in proportion.
//! Further down quality is a matter of tiers, not of weights: a subject
//! shot that is no longer as good a picture as a wide stands behind the
//! wide whatever its claim (see *The wide*), and below the director's
//! `fallback_quality` a shot is not eligible at all.
//!
//! *The wide.* A wide is the safety shot and stands outside the queue.
//! Shots have their turn in three tiers ([`Tier`]): subject shots that are
//! at least as good a picture as a wide (a [`base_score`] no less than a
//! wide's at full quality), then wides, then subject shots that show too
//! little of their subject for that. Claims order the shots of one tier,
//! and a later tier has its turn only when the earlier ones are empty. So
//! with one good subject shot to go to, the director never rotates through
//! the wide; and with none (a lone subject whose other framing would be a
//! jump cut, or subjects half out of their pictures) it goes to the wide
//! rather than to a poor shot.
//!
//! *New shots.* A shot that was never on program has no time off it to
//! count. Counting from the start of the show would put every newcomer at
//! the head of the queue whatever its weight; counting from its first
//! appearance would make a person who walks on wait a whole round before
//! they are shown. So a newcomer is credited with one window `W` when it
//! appears: it goes ahead of shots of its weight that were on program
//! within the last `W` and behind those that have waited longer. When the
//! director starts, every shot is a newcomer with the same wait, and the
//! heaviest goes first.
//!
//! A fixed credit is a compromise, and it is wrong at both ends. Where
//! the shots come round in less than `W` (five shots of eight seconds),
//! every other shot was on program within the last `W` and a newcomer
//! goes next. A subject that the tracker loses and finds again under a
//! new number is a newcomer each time, so there it has a turn for every
//! number while the shots beside it have one a round. Where a round is
//! much longer than `W` (thirty shots), a person who walks on waits
//! behind every shot that has waited longer than `W`, which is most of a
//! round: minutes. The director cannot tell the two cases apart, since a
//! person who walks on and a subject found again are both new shots; a
//! tracker that keeps its numbers cures the first, and the second wants
//! a credit that follows the queue and not the clock.
//!
//! # Invariants
//!
//! * Weights and claims are finite and never negative, whatever goes in.
//!   A shot of quality 0 has weight 0 and so claim 0.
//! * A claim never falls as the wait, the quality or the priority level
//!   grows.
//! * With `ρ` = 1, or with every shot at one level, priority changes no
//!   order of claims.
//! * A shot's tier depends on its kind and its quality alone.
//! * Settledness is in no weight and no claim.
//! * Everything is a function of its arguments: the only state is the
//!   ledger of first sightings ([`Seen`]), which the director owns.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ac_core::ShotId;

use crate::candidate::{CandidateKind, ScoreWeights, ShotCandidate, base_score};

#[cfg(test)]
mod tests;

/// Priority levels beyond this count as this many. The engine has five
/// priorities, so four levels; the cap keeps every weight finite for any
/// `u8` a caller passes.
pub const LEVEL_CAP: u8 = 8;

/// Which shots have their turn before which, whatever their claims (*The
/// wide* in the [module docs](self)). The order of the variants is the
/// order of the turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// A subject shot that is at least as good a picture as a wide.
    Subject,
    /// A wide: the safety shot.
    Wide,
    /// A subject shot that shows too little of its subject to be as good a
    /// picture as a wide.
    Poor,
}

/// The tier of `candidate`: a wide is [`Tier::Wide`], and a subject shot is
/// [`Tier::Subject`] when its [`base_score`] is at least that of a wide at
/// full quality (`ScoreWeights::wide_weight`), else [`Tier::Poor`].
pub fn tier(candidate: &ShotCandidate, weights: &ScoreWeights) -> Tier {
    match candidate.kind {
        CandidateKind::Wide => Tier::Wide,
        CandidateKind::Subject if base_score(candidate, weights) >= weights.wide_weight => {
            Tier::Subject
        }
        CandidateKind::Subject => Tier::Poor,
    }
}

/// `q(c) · ρ^p(c)`: how much each second of waiting counts for `candidate`
/// (see the [module docs](self)).
pub fn weight(candidate: &ShotCandidate, weights: &ScoreWeights) -> f64 {
    let ratio = f64::from(weights.priority_ratio);
    let levels = i32::from(candidate.priority.min(LEVEL_CAP));
    let weight = f64::from(candidate.quality()) * ratio.powi(levels);
    if weight.is_finite() {
        weight.max(0.0)
    } else {
        0.0
    }
}

/// How long `candidate` has waited for its turn at `now`: the time since it
/// was last on program, or, for a shot never on program, the time since
/// the director first saw it (`first_seen`) plus the `window` a newcomer is
/// credited with.
///
/// A use later than `now` is a stamp from a clock that has since stepped
/// back. It says nothing about the new clock, so it counts as none and the
/// shot waits as a newcomer does. (Counted as `now` it would leave the shot
/// without a claim for as long as the stamp lay ahead: after a step back
/// of ten minutes, ten minutes in which the shots stamped earliest pass
/// the air between them.) A first sighting later than `now` counts as
/// `now`.
pub fn waited(
    candidate: &ShotCandidate,
    first_seen: Duration,
    now: Duration,
    window: Duration,
) -> Duration {
    match candidate.recently_used_at.filter(|used| *used <= now) {
        Some(used) => now - used,
        None => now.saturating_sub(first_seen).saturating_add(window),
    }
}

/// `weight · waited`: the claim of a shot of `weight` that has `waited`
/// this long, in weighted seconds.
pub fn claim(weight: f64, waited: Duration) -> f64 {
    let claim = weight * waited.as_secs_f64();
    if claim.is_finite() {
        claim.max(0.0)
    } else {
        0.0
    }
}

/// True when a `challenger` claim leads an `incumbent` claim by `margin`:
/// it is more than `1 + margin` times as large. Claims are compared by
/// their ratio because they grow with time: a lead of ten seconds is much
/// after a minute's wait and nothing after an hour's.
pub fn leads(challenger: f64, incumbent: f64, margin: f32) -> bool {
    challenger > incumbent * (1.0 + f64::from(margin.max(0.0)))
}

/// When the director first saw each shot that is on offer: the start of
/// the wait of a shot that was never on program.
///
/// Invariant: after [`Seen::observe`] the ledger holds exactly the listed
/// shots, each with the time of the first tick of its present run of
/// listings. A shot that is dropped from the list and listed again later
/// starts afresh.
#[derive(Debug, Clone, Default)]
pub(crate) struct Seen {
    /// First sighting of each listed shot.
    at: HashMap<ShotId, Duration>,
}

impl Seen {
    /// Notes the shots `listed` at `now`: a shot not seen before is first
    /// seen now, and one no longer listed is forgotten.
    pub(crate) fn observe<'a>(&mut self, listed: impl Iterator<Item = &'a ShotId>, now: Duration) {
        let listed: HashSet<&ShotId> = listed.collect();
        self.at.retain(|id, _| listed.contains(id));
        for id in listed {
            if !self.at.contains_key(id) {
                self.at.insert(id.clone(), now);
            }
        }
    }

    /// When `id` was first seen; `now` for a shot not in the ledger.
    pub(crate) fn first(&self, id: &ShotId, now: Duration) -> Duration {
        self.at.get(id).copied().unwrap_or(now)
    }

    /// Starts every wait afresh at `now`, for a clock that stepped back.
    pub(crate) fn restart(&mut self, now: Duration) {
        for at in self.at.values_mut() {
            *at = now;
        }
    }
}
