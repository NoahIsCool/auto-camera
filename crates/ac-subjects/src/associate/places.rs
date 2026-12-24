//! Places: which of the detections that overlap no subject are things the
//! store already knows, found where they are: a subject too narrow for
//! overlap to mean anything, or a bystander.
//!
//! # Theory
//!
//! Matching (phases 2 and 3 of [`super`]) recognises a subject by overlap,
//! and the memory of bystanders ([`super::bystanders`]) recognises a thing
//! without a subject the same way: a detection continues what its box
//! overlaps by `match_iou` or more. Overlap says nothing about a box a few
//! pixels wide, though. A microphone on a stand is ten pixels wide in a
//! picture of 1280; when the detector puts its box six pixels to the side
//! on one pass, the two boxes share a fifth of their area. By overlap
//! alone the stand that had stood by for minutes was new on that pass,
//! free to be taken for the subject next to it, and a subject's own
//! microphone, found six pixels aside, was not its subject's.
//!
//! So two boxes both narrower than the narrowest bearer
//! ([`BEARER_WIDTH`]) also mark one place when their centres are within
//! half that width sideways and they are at one level ([`beside`]). A
//! wider box needs no such rule: found a few pixels aside, it still
//! overlaps itself.
//!
//! # One assignment
//!
//! A detection near two things the store knows can be either. Two
//! microphones stood nineteen pixels apart, the first with a subject, the
//! second without one. Bystanders were paired first then, the nearest
//! pair first, and a look that put both boxes six pixels to the right had
//! the first microphone's box nearer to where the second had last been
//! found than the second's own box was. It was taken for the second:
//! barred from its own subject as something that had stood by, known by
//! the second's looks, and, scoring better than a third microphone, given
//! that one's slot. Two subjects on one microphone and a steady one
//! retired, on a stage where every look found everything.
//!
//! Taken one at a time the pairs were wrong; taken together they are not.
//! The second microphone's box can only be the second microphone, which
//! leaves the first one's box to its subject. So the detections that
//! phases 2 to 4 left over are assigned per query, in one optimal
//! assignment ([`crate::assignment`]), to the subjects those phases did
//! not find and to the bystanders: as many pairs as the places allow, and
//! among those the closest. To a subject a detection is mostly near in
//! the narrow sense here, since phases 2 and 3 took the pairs that
//! overlap. The exception is a box that those phases did not offer the
//! subject it overlaps ([`super::one_thing`]) and that nobody took: it
//! is assigned here by its overlap, like any other. To a bystander a
//! detection can be near in either sense.
//!
//! A detection assigned to a subject continues it exactly as one matched
//! by overlap does. One assigned to a bystander *continues* that
//! bystander: it is that thing, found again, with its history
//! ([`super::bystanders`], "Steady"), and not the entity of a subject the
//! bystander stood by ([`SubjectStore::stood_by`]). The assignment is one
//! to one, so of two detections at a bystander's place only one is the
//! bystander. The other is something else: someone who walks up to a
//! person standing by is found beside them, their boxes overlapping by a
//! third, and is still themselves. When every detection at a bystander's
//! place counted as the bystander, a speaker found again there after two
//! looks out of sight was barred from their own subject, got a new one a
//! look later in somebody else's slot, and the old one was retired: the
//! speaker's number changed and another performer's shot went.
//!
//! # A second box on one thing
//!
//! A detector suppresses its own duplicate boxes by overlap too, and so
//! lets a second box through on a thing ten pixels wide: six pixels
//! aside, the two share less than a third of their area. Such a box
//! continued nothing, was remembered as a bystander, was known the second
//! time it appeared and, scoring nearly as well as the thing itself, took
//! another microphone's slot: again two subjects on one microphone. So a
//! detection that continues nothing and lies beside ([`beside`]) another
//! detection of its query in the same batch, one that continues something
//! or scores better, is a second box on that thing and is dropped. It is
//! neither admitted nor remembered, and re-identifies no one: a subject
//! adrift near by would otherwise hop onto the thing it is a second box
//! of.
//!
//! # Limits
//!
//! * Two narrow things of one prompt closer than half [`BEARER_WIDTH`]
//!   at one level are one place. A pair of microphones side by side on a
//!   lectern, in a shot of the whole stage, gets one subject, and its
//!   shots show both.
//! * A narrow thing carried past another that close is a second box
//!   there on that look. Its subject waits where it was and follows with
//!   the next look.
//! * A thing carried past a bystander on a look that misses the bystander
//!   is taken for it, with what follows from standing by.
//! * The assignment explains as many detections as it can by what the
//!   store knows. Something new that turns up beside a bystander, on the
//!   very look that misses a narrow subject on the bystander's other
//!   side, is taken for the bystander and the bystander's box for the
//!   subject, which moves over by less than half [`BEARER_WIDTH`].
//!
//! # Invariants
//!
//! * A detection continues at most one subject or bystander. A subject is
//!   continued by at most one detection per batch here, and a bystander
//!   by at most one, of its own query.
//! * A second box changes nothing: it makes no subject and no bystander.
//! * A detection of a wide box is never dropped as a second box. It is
//!   assigned to a subject here only where it overlaps the subject by
//!   `match_iou` and phases 2 and 3 did not offer it to that subject.
//! * Deterministic: queries in sorted order, equal assignments as
//!   [`crate::assignment`] resolves them, second boxes best score first
//!   with ties in the detector's order.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{QueryId, Rect};

use super::reidentify::{BEARER_WIDTH, LEVEL_IOU, span_iou};
use super::{Batch, Clean, LOST_PENALTY};
use crate::assignment::match_pairs;
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// How well two boxes both narrower than [`BEARER_WIDTH`] mark one place
/// (module docs, "Theory"): 1 when their centres are in line, falling to
/// 0 at half that width apart sideways, as long as they are at one level
/// ([`LEVEL_IOU`]). `None` when they are further apart, at different
/// levels, or one of them is wider; `None` for a NaN.
pub(super) fn beside(a: &Rect, b: &Rect) -> Option<f64> {
    let reach = BEARER_WIDTH / 2.0;
    let aside = (a.center().x - b.center().x).abs();
    let level = span_iou((a.y, a.bottom()), (b.y, b.bottom()));
    // Written so that a NaN marks no place.
    let near = a.w.max(b.w) < BEARER_WIDTH && aside <= reach && level >= LEVEL_IOU;
    near.then(|| 1.0 - aside / reach)
}

/// How well the boxes `a` and `b` mark one place: their IoU when that
/// reaches `gate`; for two narrow boxes beside each other ([`beside`]),
/// whose overlap means little, a lower value that falls with the distance
/// of their centres; `None` when they mark different places.
pub(super) fn same_place(a: &Rect, b: &Rect, gate: f64) -> Option<f64> {
    let iou = a.iou(b);
    if iou >= gate {
        return Some(iou);
    }
    beside(a, b).map(|close| gate * close)
}

/// How well `bbox`, found on the frame at `pts`, marks the place of the
/// subject `rec`: by the box it had on that frame or by its anchor,
/// whichever is closer, the two references of the matching phases
/// ([`SubjectRecord::evidence`]).
fn claim(rec: &SubjectRecord, bbox: &Rect, pts: Duration, gate: f64) -> Option<f64> {
    let predicted = same_place(&rec.box_at(pts), bbox, gate);
    let anchor = same_place(&rec.motion.anchor, bbox, gate);
    [predicted, anchor].into_iter().flatten().reduce(f64::max)
}

impl SubjectStore {
    /// Phase 5: assigns the `fresh` detections of the batch on the frame
    /// at `pts` to the subjects not yet observed in it and to the
    /// bystanders, by place, and drops second boxes; returns the
    /// detections still fresh. `by_query` lists every detection of the
    /// batch per query. See the module docs.
    ///
    /// A detection assigned to a subject is applied to it. For one
    /// assigned to a bystander, `batch.place` names the bystander and
    /// `batch.holder` the detection; the detection stays fresh.
    pub(super) fn places(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        by_query: &BTreeMap<&QueryId, Vec<usize>>,
        fresh: Vec<usize>,
        batch: &mut Batch,
    ) -> Vec<usize> {
        let gate = self.config.match_iou;
        batch.place = vec![None; clean.len()];
        batch.holder = vec![None; self.bystanders.len()];
        // The detections that continue nothing so far.
        let mut open = vec![false; clean.len()];
        for &i in &fresh {
            open[i] = true;
        }
        for (query, idxs) in by_query {
            let rows: Vec<usize> = idxs.iter().copied().filter(|&i| open[i]).collect();
            let subjects = self.candidates(batch, |r| r.answers(query));
            let standers: Vec<usize> = (0..self.bystanders.len())
                .filter(|&at| self.bystanders[at].query == **query)
                .collect();
            // Every pair is looked at many times: reckon each once.
            let cols = subjects.len() + standers.len();
            let mut costs = Vec::with_capacity(rows.len() * cols);
            for &i in &rows {
                let bbox = &clean[i].bbox;
                costs.extend(subjects.iter().map(|id| {
                    let rec = &self.subjects[id];
                    let penalty = if rec.is_tracking() { 0.0 } else { LOST_PENALTY };
                    claim(rec, bbox, pts, gate).map(|close| 1.0 - close + penalty)
                }));
                costs.extend(standers.iter().map(|&at| {
                    same_place(&self.bystanders[at].bbox, bbox, gate).map(|close| 1.0 - close)
                }));
            }
            for (r, c) in match_pairs(rows.len(), cols, |r, c| costs[r * cols + c]) {
                let i = rows[r];
                open[i] = false;
                if let Some(&id) = subjects.get(c) {
                    batch.used[i] = true;
                    self.observe(id, &clean[i], pts, batch);
                } else {
                    let at = standers[c - subjects.len()];
                    (batch.place[i], batch.holder[at]) = (Some(at), Some(i));
                }
            }
            // Second boxes: best score first; ties keep detector order
            // (stable sort).
            let mut rest: Vec<usize> = rows.into_iter().filter(|&i| open[i]).collect();
            rest.sort_by(|&a, &b| clean[b].score.total_cmp(&clean[a].score));
            for i in rest {
                let second = idxs
                    .iter()
                    .any(|&j| !open[j] && beside(&clean[j].bbox, &clean[i].bbox).is_some());
                // One that is no second box counts as a thing from here
                // on; a second box is used up, and stays open so that
                // nothing is a second box of it.
                (batch.used[i], open[i]) = (second, second);
            }
        }
        fresh.into_iter().filter(|&i| !batch.used[i]).collect()
    }
}
