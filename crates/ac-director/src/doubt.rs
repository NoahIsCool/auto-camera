//! Doubt: what the director goes by when a shot's quality drops for a
//! moment.
//!
//! The engine reports every shot's quality afresh on each tick, and a
//! quality under the director's `fallback_quality` (the *floor*) says the
//! picture has lost its subject. On most such ticks it has not. Trackers
//! blink: a subject is doubted on one frame (a hand across a face, a
//! flash, a fit a hair under the line) and believed again on the next. So
//! a drop under the floor is believed only once it has lasted:
//!
//! ```text
//! believed(c, now) = q(c, now)   while q(c, now) ≥ floor
//!                  = q(c, t⁻)    while q(c) < floor since t₀ and
//!                                now − t₀ < grace, where t⁻ is the last
//!                                tick before t₀ (so q(c, t⁻) ≥ floor)
//!                  = q(c, now)   once the drop has lasted `grace`
//!
//!   floor = DirectorConfig::fallback_quality
//!   grace = DirectorConfig::fallback_after
//! ```
//!
//! # Theory
//!
//! *One rule for every shot.* The shot on program has always had this
//! grace: the director falls back from it only when its quality has been
//! under the floor for `fallback_after`. A shot that waits needs the same,
//! with the same time, or the two disagree about one picture: a subject
//! whose tracker blinks would be fit to stay on air and unfit to go on it.
//!
//! *Why every waiting shot, not only the suggested one.* The first cure
//! held the suggestion's place through a blink and left the other shots to
//! be dropped from the pool on each tick of doubt. A shot in doubt on the
//! tick a suggestion was chosen was then passed over, and to displace the
//! shot chosen instead it had to lead for a whole `hold` without one tick
//! of doubt. A tracker that blinked on every other frame (a drawn stage
//! showed one doing so for seconds after it had found its subject again)
//! never managed that: its shots had no turn at all, though the same shots
//! would have stayed on air untroubled.
//!
//! *Why the quality before the doubt.* A blink should change nothing. With
//! the quality it had on the tick before, the shot has the same tier, the
//! same weight and the same score as if the blink had not happened, so
//! every comparison and every timer of the director runs on undisturbed.
//!
//! *What a doubt does change.* Nothing is taken while the suggested shot
//! is in doubt ([`Reason::Doubted`](crate::Reason::Doubted)): this once the
//! subject may really be gone. The take goes a moment later, when the shot
//! is believed again, or to another shot when the doubt has lasted.
//!
//! *No grace when the picture cannot wait.* In fallback, and with nothing
//! on program, the director takes at once, and a shot it cannot vouch for
//! on that very tick is no shot to cut to. The director asks for no grace
//! then ([`crate::director`], step 6).
//!
//! # Invariants
//!
//! * [`Doubts::held`] answers only for a shot that is under the floor now,
//!   was at or above it earlier in its present run of listings, and has
//!   been under it for less than the grace. What it returns differs from
//!   its argument in `quality` alone, which is at or above the floor.
//! * A drop is timed from the tick [`Doubts::observe`] first saw it, and a
//!   single tick at or above the floor ends it: the next drop is timed
//!   afresh.
//! * A shot that was never at or above the floor has no grace: there is
//!   nothing to believe of it.
//! * After [`Doubts::observe`] the ledger holds only listed shots. A shot
//!   that is dropped from the list and listed again starts afresh.
//! * Everything is a function of the arguments and the ledger; time enters
//!   as `now`.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ac_core::ShotId;

use crate::candidate::ShotCandidate;

#[cfg(test)]
mod tests;

/// What the director last believed of one shot.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Belief {
    /// The shot's quality on the latest tick it was at or above the floor.
    quality: f32,
    /// Since when its quality has been under the floor; `None` while it is
    /// not.
    since: Option<Duration>,
}

/// The ledger of doubts: for every listed shot that has been at or above
/// the floor, the quality it last had there and since when it has been
/// under it (see the [module docs](self)).
#[derive(Debug, Clone, Default)]
pub(crate) struct Doubts {
    /// The belief about each listed shot that was ever at or above the
    /// floor.
    of: HashMap<ShotId, Belief>,
}

impl Doubts {
    /// Notes the qualities of the shots `listed` at `now` against `floor`:
    /// a shot at or above the floor is believed as it is, one under it has
    /// its drop timed from the first tick that saw it, and one no longer
    /// listed is forgotten. Of two entries with one id the later counts.
    pub(crate) fn observe<'a>(
        &mut self,
        listed: impl Iterator<Item = &'a ShotCandidate>,
        floor: f32,
        now: Duration,
    ) {
        let mut ids: HashSet<&ShotId> = HashSet::new();
        for candidate in listed {
            ids.insert(&candidate.id);
            let quality = candidate.quality();
            let good = quality >= floor;
            match self.of.get_mut(&candidate.id) {
                Some(belief) if good => {
                    *belief = Belief {
                        quality,
                        since: None,
                    };
                }
                Some(belief) => {
                    belief.since.get_or_insert(now);
                }
                None if good => {
                    let belief = Belief {
                        quality,
                        since: None,
                    };
                    self.of.insert(candidate.id.clone(), belief);
                }
                None => {}
            }
        }
        self.of.retain(|id, _| ids.contains(id));
    }

    /// `candidate` as the director goes by it while its doubt is young:
    /// with the quality it had before its quality fell under `floor`, and
    /// how much longer the doubt may last before it is believed.
    ///
    /// `None` when there is nothing to hold: the candidate is at or above
    /// the floor, was never there, or has been under it for `grace`.
    pub(crate) fn held(
        &self,
        candidate: &ShotCandidate,
        floor: f32,
        now: Duration,
        grace: Duration,
    ) -> Option<(ShotCandidate, Duration)> {
        if candidate.quality() >= floor {
            return None;
        }
        let belief = self.of.get(&candidate.id)?;
        let lasted = now.saturating_sub(belief.since?);
        (lasted < grace).then(|| {
            let as_it_was = ShotCandidate {
                quality: belief.quality,
                ..candidate.clone()
            };
            (as_it_was, grace - lasted)
        })
    }

    /// Times every running drop afresh from the next [`Doubts::observe`],
    /// for a clock that stepped back.
    pub(crate) fn restart(&mut self) {
        for belief in self.of.values_mut() {
            belief.since = None;
        }
    }
}
