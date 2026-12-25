//! The auto-take rules: when the director's suggestion goes on air by
//! itself (steps 7 and 8 of the [director's](super) tick).
//!
//! # Theory
//!
//! *When a take is due.* With nothing on program, or in fallback, the
//! picture cannot wait and the suggestion is taken at once. Otherwise
//! nothing is taken before the minimum dwell, and after it a take is due
//! for one of two reasons, in this order: program has reached its maximum
//! dwell ([`Reason::MaxDwell`]), or the suggestion has been the better
//! picture by the margin for the hold ([`Reason::Better`]).
//!
//! *A due take does not go to a shot that is about to be replaced.* The
//! suggestion changes only when another shot has led it for `hold`
//! (hysteresis, step 5), so on the tick a take falls due the suggestion
//! can be a wide that a shot of the first tier already leads: a subject
//! shot became good, or free to cut to, a moment ago. Cutting to the wide
//! then puts it on air for its minimum dwell and leaves it for that very
//! shot: two cuts and a stretch of wide where one cut a little later
//! shows the same shot. So the take waits while its suggestion is
//! *outranked*, led by a shot of a better tier ([`crate::turn::Tier`]),
//! and the reason stays [`Reason::Holding`]. The lead either lasts, and
//! the shot is the suggestion within `hold`, or it ends, and the take
//! goes to the suggestion it had on that tick. A lead within one tier is
//! no reason to wait: the suggestion is as good a kind of picture as its
//! challenger, and only the order of two turns is in question.
//!
//! *That wait has a budget.* Shots that lead for a moment and vanish, one
//! after the other, could hold a due take back without end. A due take
//! therefore yields for at most `hold`, counted from the first tick it
//! did. `hold` is what one lead that lasts needs: a lead that began on
//! the due tick itself has made its shot the suggestion exactly when the
//! budget ends.
//!
//! *Then the staging and the settling.* A due take waits until the engine
//! has staged the suggestion on preview, so what is taken is what the
//! operator saw, and then, for at most `settle_wait`, until the suggested
//! shot's camera has settled (step 8 of the director's docs).
//!
//! *The waits belong to the due take.* Each of the two timers starts on
//! the first tick a due take waits for its reason and runs on through
//! changes of suggestion and ticks without one. Both end when the take is
//! no longer due, with a new shot on program (so a take that has gone
//! ends them) and on a clock step backwards. A take whose reason is the
//! suggestion needs a suggestion out of doubt to count as due, so a tick
//! without one leaves the timers as they are.
//!
//! # Invariants
//!
//! * Nothing is taken during a transition, while the operator's switching
//!   pauses the director, or before the minimum dwell of a shot that is
//!   on program and not lost.
//! * A take that has fallen due and stays due is late by at most `hold`
//!   (yielding) plus `settle_wait` (settling), plus the ticks on which the
//!   suggestion is in doubt, missing or not yet staged.
//! * A take never goes to a suggestion in the same tick that a shot of a
//!   better tier leads it, unless the take cannot wait or has yielded for
//!   `hold` already.
//! * Nothing here reads a clock: time enters as `now` and as the time
//!   program has been on air.

use std::time::Duration;

use ac_core::ShotId;

use super::{Director, DirectorInput, State};
use crate::candidate::{CandidateKind, ShotCandidate};
use crate::decision::{Reason, TakeRequest, TransitionHint};

#[cfg(test)]
mod proptests;
#[cfg(test)]
mod tests;

/// Facts about this tick that the take decision needs.
#[derive(Debug, Clone, Copy)]
pub(super) struct TickFacts<'a> {
    /// The program shot's candidate entry, if listed.
    pub(super) program: Option<&'a ShotCandidate>,
    /// True when the fallback timer has expired.
    pub(super) fallback: bool,
    /// True when the suggestion has beaten program for the hold time.
    pub(super) beaten: bool,
    /// How settled the suggestion is ([`ShotCandidate::settled`]).
    pub(super) settled: f32,
    /// True when a shot of a better tier leads the suggestion: the
    /// suggestion is about to change to that shot.
    pub(super) outranked: bool,
}

/// What the take rules make of a tick before any waiting.
#[derive(Debug, Clone, PartialEq)]
enum Due {
    /// No take: for the reason given, or for the director's own (`None`).
    No(Option<Reason>),
    /// A take that cannot wait, and its transition.
    AtOnce(Reason, TransitionHint),
    /// A take that is due and goes when its shot is ready.
    WhenReady(Reason),
}

impl State {
    /// Ends the waits of a due take: no take is due any more, or the one
    /// that was has gone.
    pub(super) fn end_waits(&mut self) {
        self.settling_since = None;
        self.yielding_since = None;
    }
}

impl Director {
    /// The Auto-mode take rules of the module docs: the take, if any,
    /// and the reason to report (`base_reason` when no rule here has more
    /// to say). Called on every Auto tick that has a suggestion out of
    /// doubt; a tick without one leaves the waits as they are.
    pub(super) fn take_decision(
        &mut self,
        input: &DirectorInput<'_>,
        suggestion: &ShotId,
        facts: TickFacts<'_>,
        base_reason: Reason,
    ) -> (Option<TakeRequest>, Reason) {
        let take = |transition| {
            Some(TakeRequest {
                shot: suggestion.clone(),
                transition,
            })
        };
        let due = match self.due(input, &facts) {
            Due::No(reason) => {
                self.state.end_waits();
                return (None, reason.unwrap_or(base_reason));
            }
            Due::AtOnce(reason, transition) => return (take(transition), reason),
            Due::WhenReady(reason) => reason,
        };
        if facts.outranked && self.yields(input.now) {
            return (None, base_reason);
        }
        if input.preview != Some(suggestion) {
            return (None, Reason::AwaitingPreview);
        }
        match self.settling(facts.settled, input.now) {
            Some(remaining) => (None, Reason::Settling { remaining }),
            None => (take(self.config.transition), due),
        }
    }

    /// Whether a take is due on this tick, and whether it can wait (*When
    /// a take is due* in the module docs).
    fn due(&self, input: &DirectorInput<'_>, facts: &TickFacts<'_>) -> Due {
        if let Some(remaining) = self.paused(input.now) {
            return Due::No(Some(Reason::Paused { remaining }));
        }
        if input.in_transition {
            return Due::No(Some(Reason::TransitionInProgress));
        }
        if input.program.is_none() {
            return Due::AtOnce(Reason::NothingOnAir, self.config.transition);
        }
        if facts.fallback {
            return Due::AtOnce(Reason::Fallback, TransitionHint::Cut);
        }
        let dwell = &self.config.dwell;
        let on_air = input.program_on_air;
        if on_air < dwell.min {
            let remaining = dwell.min - on_air;
            return Due::No(Some(Reason::MinDwell { remaining }));
        }
        let max = match facts.program.map(|p| p.kind) {
            Some(CandidateKind::Wide) => dwell.max_wide,
            _ => dwell.max_shot,
        };
        if on_air >= max {
            Due::WhenReady(Reason::MaxDwell)
        } else if facts.beaten {
            Due::WhenReady(Reason::Better)
        } else {
            Due::No(None)
        }
    }

    /// For a due take whose suggestion is outranked: true while it still
    /// waits for the shot that leads, which is for `hold` from the first
    /// tick this take did (the budget of the module docs).
    fn yields(&mut self, now: Duration) -> bool {
        let since = *self.state.yielding_since.get_or_insert(now);
        now.saturating_sub(since) < self.config.hold
    }

    /// For a take that is due and staged: how much longer it waits for a
    /// suggestion that is `settled` this much, or `None` when it goes now
    /// (the shot has settled, or the wait is over or switched off).
    fn settling(&mut self, settled: f32, now: Duration) -> Option<Duration> {
        if settled >= self.config.settled_at {
            return None;
        }
        let since = *self.state.settling_since.get_or_insert(now);
        let waited = now.saturating_sub(since);
        (waited < self.config.settle_wait).then(|| self.config.settle_wait - waited)
    }
}
