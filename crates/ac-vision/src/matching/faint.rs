//! Faint boxes: what a pass saw under its thresholds.
//!
//! # Theory
//!
//! A threshold answers one question: is this box a thing to make a subject
//! of? A second question has a lower bar: is the thing an earlier pass
//! found still where it was? The model's score for one and the same guitar
//! moves from pass to pass as its player turns, and a person at the back
//! of a stage scores at the very floor of the person scale, found on one
//! pass and not on the next. To the subject store each such miss reads
//! like the thing having gone; after a few in a row its subject's shots
//! are taken off the list, and come back with the next pass that finds it.
//!
//! Lowering the threshold is no cure. Measured on three stage recordings
//! of five minutes (291 passes each), a pass of a stage with four guitars
//! holds four boxes of "a guitar" at 0.3 and above, and thirty more
//! between 0.1 and 0.3, nearly all of them on nothing. But where a pass
//! did not find a guitar that ten passes or more had found at one place,
//! one of those fainter boxes lay at that very place in two cases of
//! three; and the people who score at the floor had a "person" box at
//! their place in 71 to 74 % of the passes at 0.15 and above, and in 93 to
//! 94 % at 0.08 and above. A fainter box says little by itself and a good
//! deal at a place where the thing is known to stand.
//!
//! So a pass gives two lists ([`Seen`]). What it *found* is what it always
//! was. Its *faint* boxes are what the same rules find with every
//! threshold lowered to its *keep floor*, the threshold times
//! [`MatchParams::keep`](super::MatchParams::keep), less what was found.
//! Nothing is made, moved or framed from a faint box; the subject store
//! lets one speak for a subject that exists and that the pass did not
//! find, and for nothing else.
//!
//! # The same rules, and never the other way round
//!
//! "The same rules" matters for people-first prompts. A faint "person
//! playing guitar" is a person at or above the person keep floor who
//! holds a "guitar" box at or above the object keep floor: either of the
//! two may be the one that fell short. So the faint pass is
//! [`MatchPlan::assign`] over again with lower thresholds, and not a cut
//! through one list of scores.
//!
//! The found list is made first and by itself, from the boxes at or above
//! the thresholds, and the faint pass can take nothing from it. That is
//! not a formality: fainter people change the answer for the people who
//! were found. A "person" box is a group when it holds two people side by
//! side, and an object goes to whoever holds most of it, so with more
//! people in the list other boxes are groups and other people hold the
//! objects. On the same recordings, lowering the person threshold from
//! 0.15 to 0.08 took the people found at 0.15 and above from 7.8 a pass
//! to 7.3 and the speakers from 5.8 to 9.9. Here the people found are
//! those of the thresholds, whatever the faint pass makes of them.
//!
//! A detector that returns each query's own boxes has no such rules:
//! there a box is found at or above its query's threshold and faint below
//! it ([`split`]).
//!
//! # Invariants
//!
//! * [`MatchPlan::see`] finds what [`MatchPlan::assign`] returns for the
//!   same detections: the same values, in the same order, whatever the
//!   keep fraction and whatever boxes under the thresholds are passed in.
//! * No faint box is a found box of its query: one query never has one
//!   box in both lists.
//! * A query has at most `max_per_query` faint boxes. A query for things
//!   has no more than that found and faint together; a query for people
//!   can have that many of each, since at the lower floors another box
//!   can be the person that a found one was.
//! * With a keep fraction of 1 there are no faint boxes and the decode
//!   floors are the thresholds: the matcher as it was before faint boxes.
//! * Pure and deterministic.

use ac_core::QueryId;

use super::MatchPlan;
use crate::api::{Detection, Seen};

/// The default keep fraction: a box is faint down to half its threshold
/// (0.15 for an object at the default 0.3).
pub(super) const KEEP: f32 = 0.5;

/// The smallest keep fraction a detector's settings may ask for. Faint
/// boxes were measured down to a third of the object threshold and to
/// half the person threshold; under a quarter of a threshold the model's
/// boxes are on nothing, a pass holds as many of them as it is allowed,
/// and a subject would be kept by whichever of them came to lie on it.
pub const MIN_KEEP: f32 = 0.25;

/// `keep` as the fraction of a threshold that it stands for: itself when
/// it lies between 0 and 1, and otherwise 1, which gives no faint boxes.
/// A fraction of 0 would call every patch of the model's output a box,
/// and a number that is none has no meaning at all.
fn fraction(keep: f32) -> f32 {
    // Written so that a NaN is no fraction.
    if keep > 0.0 && keep < 1.0 { keep } else { 1.0 }
}

impl MatchPlan {
    /// The score down to which each model query is decoded, in the order
    /// of [`MatchPlan::queries`]: its keep floor, which is its threshold
    /// ([`MatchPlan::thresholds`]) when there are no faint boxes to give.
    pub fn floors(&self) -> Vec<f32> {
        let keep = fraction(self.params.keep);
        self.thresholds.iter().map(|t| t * keep).collect()
    }

    /// Maps model detections decoded at [`MatchPlan::floors`] (already
    /// per-query NMS'd) to what the pass saw: what it found, exactly as
    /// [`MatchPlan::assign`] returns it, and its faint boxes. See the
    /// module docs.
    pub fn see(&self, detections: &[Detection]) -> Seen {
        let found = self.assign(detections);
        let keep = fraction(self.params.keep);
        if keep >= 1.0 {
            return Seen::only(found);
        }
        let mut faint = self.assign_at(detections, keep);
        let is_found = |d: &Detection| found.iter().any(|f| f.query == d.query && f.bbox == d.bbox);
        faint.retain(|d| !is_found(d));
        Seen { found, faint }
    }
}

/// What a pass saw when each query's boxes are its own, from the boxes
/// `decoded` at the keep floors: a box is found at or above the
/// `threshold` of its query and faint below it. Both lists keep the order
/// of `decoded`.
pub fn split(decoded: Vec<Detection>, threshold: impl Fn(&QueryId) -> f32) -> Seen {
    let (found, faint) = decoded
        .into_iter()
        .partition(|d| d.score >= threshold(&d.query));
    Seen { found, faint }
}

/// The keep floors of `thresholds`: each times the fraction that `keep`
/// stands for, so the thresholds themselves when there are no faint boxes
/// to give. For a detector that returns each query's own boxes
/// ([`split`]).
pub fn floors(thresholds: &[f32], keep: f32) -> Vec<f32> {
    let keep = fraction(keep);
    thresholds.iter().map(|t| t * keep).collect()
}

#[cfg(test)]
mod tests;
