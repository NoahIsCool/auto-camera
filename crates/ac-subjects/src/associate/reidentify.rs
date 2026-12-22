//! Re-identification by proximity: a lost subject found again a few steps
//! from where it was last seen.
//!
//! # Theory
//!
//! Matching (phases 2 and 3 of [`super`]) recognises a subject by overlap:
//! a detection continues the subject whose predicted box or anchor it
//! covers. That fails for the subject that needs it most, one the fast
//! tracker lost while its entity was moving. A lost subject's box is frozen
//! where it was last seen. Someone walking on from the wings is first boxed
//! partly in frame; when the tracker cannot hold on to that sliver, the
//! next detection, a second later, has moved a few box widths and grown to
//! the whole body, and no longer overlaps the frozen box. It was admitted
//! as a *new* subject, the old one stayed lost until it was retired, and
//! the next pass could do the same again: one person walking on left a
//! trail of lost subjects, each with its shots.
//!
//! So before admission, a detection that matched nothing may re-identify a
//! recently lost subject by where it is instead of by overlap. This is
//! weaker evidence than overlap, and a wrong answer hands a subject (its
//! number, its pin, a shot that may be on air) to someone else. Every gate
//! below must therefore hold, and they are chosen so that the pair is
//! plausibly one entity that kept walking:
//!
//! * **The query.** The subject answers the detection's query, as primary
//!   query or alias.
//! * **The extent.** Both boxes cover the same thing (a whole person, or an
//!   object): an instrument is not its player.
//! * **Recently lost.** At the detection's PTS the subject has been lost
//!   for at most `reidentify_within`. Someone who left a while ago is not
//!   whoever comes on next.
//! * **Not hidden.** A hidden subject is left alone. A wrong answer there
//!   would hide a performer from the operator, which costs far more than
//!   hiding a stagehand twice.
//! * **Same level** ([`LEVEL_IOU`]). The vertical extents of the two boxes
//!   overlap by at least half of their union. That keeps the pair at the
//!   same depth of the stage and, as a consequence, within a factor of two
//!   in height: a head is not a body.
//! * **Comparable width** ([`WIDTH_RATIO`]). Loose, because a walker's box
//!   swings with the stride and an entrant's first box is cut off by the
//!   frame edge or the wings; tight enough that a box around a whole group
//!   is not one of its members.
//! * **Within a walk** ([`REST`], [`WALK`], [`WALK_CREDIT`]). The centre
//!   moved sideways by no more than a person walks in the time since the
//!   subject was last seen: one box width at once, plus three for every
//!   second. No more than two seconds are credited, seven widths in all:
//!   an entity that kept walking in view for longer would have been
//!   detected on the way, so a box further off is somebody else. Without
//!   that limit a speaker who walks off on one side could hand their
//!   subject to whoever walks on from the other side a few seconds later.
//!   A subject that is on air or pinned gets the one width at once and no
//!   more: a wrong answer there moves the program shot, or the operator's
//!   pin, onto another person in front of the audience, so only a
//!   detection right beside where it was lost brings it back; anything
//!   further away is admitted as a new subject for the operator to choose.
//!
//! Detections and subjects are then paired like in matching, with the
//! gated optimal assignment of [`crate::assignment`]: as many pairs as the
//! gates allow, and among those the least total travel, so a single
//! detection goes to the nearest subject it may re-identify. A
//! re-identified subject recovers exactly as one matched by overlap does:
//! it jumps to the detection, becomes tracking and its tracker is
//! restarted there.
//!
//! # Units
//!
//! Coordinates are normalized per axis: a box's `x` and `w` are fractions
//! of the frame's width, its `y` and `h` fractions of its height. A length
//! along x divided by another along x is a pure number that means the same
//! on every frame (two box widths are two box widths at 16:9 and at 4:3),
//! and so is y against y. A length along x against one along y is not: it
//! carries the frame's aspect ratio, which the store never learns. So no
//! gate mixes the axes. In particular the walk cannot be measured in the
//! steadiest yardstick a person has, their height; it is measured in box
//! widths, of the wider of the two boxes, since the narrower one may be a
//! person cut off at the edge.
//!
//! Three widths a second is a person about half a metre wide walking at
//! 1.5 m/s. What the rule does assume is an upright camera, so that
//! walking is motion along x while the vertical extent stays put. An
//! entity that moves up or down the picture (stairs, a walk towards the
//! camera) usually still overlaps its frozen box and is matched in phase
//! 2; when it does not, it is admitted as new, as before.
//!
//! # Limits
//!
//! * The gates cannot tell one person from another. When a subject's
//!   entity is gone and someone else of the same query, level and size
//!   turns up within a walk of it inside the window, the newcomer takes
//!   the subject over. Overlap alone already did that for a newcomer at
//!   the very spot; this widens the spot to a few steps for a few seconds.
//! * Seven widths cover a walker missed for one pass of a detector running
//!   once a second. Behind a detector that needs three seconds or more
//!   between passes, a brisk walker is out of reach and still leaves a
//!   lost subject per pass.
//! * A subject without a running tracker is not lost for
//!   `lost_after_untracked`, so it cannot be re-identified during that
//!   time: an entity too small to track that walks out of its box is
//!   admitted again, as before.
//!
//! # Invariants
//!
//! * Only a lost subject is re-identified. A tracking subject has a live
//!   box; a detection that does not overlap it is someone else, and never
//!   takes it over.
//! * A detection re-identifies at most one subject and a subject is
//!   re-identified by at most one detection per batch.
//! * With `reidentify_within` zero the phase does nothing.
//! * Like every phase it is deterministic: queries in sorted order,
//!   primary queries before aliases, subjects in id order.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{QueryId, SubjectId};

use super::{Batch, Clean};
use crate::assignment::match_pairs;
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// Smallest 1-D IoU of the two boxes' vertical extents.
const LEVEL_IOU: f64 = 0.5;
/// Largest ratio of the wider box's width to the narrower one's.
const WIDTH_RATIO: f64 = 3.0;
/// Sideways travel allowed with no time elapsed, in widths of the wider
/// box: detector jitter, and wherever the tracker let go.
const REST: f64 = 1.0;
/// Walking speed, in widths of the wider box per second.
const WALK: f64 = 3.0;
/// Most seconds since the subject was last seen that count as walking:
/// two passes of a detector running once a second.
const WALK_CREDIT: f64 = 2.0;

impl SubjectStore {
    /// Phase 6: lets the `fresh` detections re-identify recently lost
    /// subjects, and returns those left over for admission. See the module
    /// docs.
    pub(super) fn reidentify(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        fresh: Vec<usize>,
        batch: &mut Batch,
    ) -> Vec<usize> {
        if self.config.reidentify_within.is_zero() {
            return fresh;
        }
        let mut by_query: BTreeMap<&QueryId, Vec<usize>> = BTreeMap::new();
        for &i in &fresh {
            by_query.entry(clean[i].query).or_default().push(i);
        }
        for primary in [true, false] {
            for (query, idxs) in &by_query {
                let rows: Vec<usize> = idxs.iter().copied().filter(|&i| !batch.used[i]).collect();
                let subjects: Vec<SubjectId> = self
                    .subjects
                    .values()
                    .filter(|r| {
                        if primary {
                            r.subject.query == **query
                        } else {
                            r.aliases.contains(*query)
                        }
                    })
                    .filter(|r| self.recently_lost(r, pts, batch))
                    .map(SubjectRecord::id)
                    .collect();
                let pairs = match_pairs(rows.len(), subjects.len(), |r, c| {
                    travel(&self.subjects[&subjects[c]], &clean[rows[r]], pts)
                });
                for (r, c) in pairs {
                    batch.used[rows[r]] = true;
                    self.observe(subjects[c], &clean[rows[r]], pts, batch);
                }
            }
        }
        fresh.into_iter().filter(|&i| !batch.used[i]).collect()
    }

    /// True when `rec` may be re-identified by a detection made at `pts`:
    /// it is lost, and has been for at most `reidentify_within`, it was not
    /// observed in this batch, and it is neither hidden nor an orphan.
    fn recently_lost(&self, rec: &SubjectRecord, pts: Duration, batch: &Batch) -> bool {
        let within = self.config.reidentify_within;
        !rec.hidden
            && !rec.orphaned
            && !batch.observed.contains(&rec.id())
            && rec
                .lost_since
                .is_some_and(|since| pts.saturating_sub(since) <= within)
    }
}

/// The sideways travel from the lost subject `rec` to `det`, in widths of
/// the wider of the two boxes, when the pair passes the geometric gates of
/// the module docs (extent, level, width, walk); `None` when it does not.
fn travel(rec: &SubjectRecord, det: &Clean<'_>, pts: Duration) -> Option<f64> {
    let (was, now) = (&rec.subject.bbox, &det.bbox);
    if rec.subject.extent != det.extent {
        return None;
    }
    let level = span_iou((was.y, was.bottom()), (now.y, now.bottom()));
    let (narrow, wide) = (was.w.min(now.w), was.w.max(now.w));
    // Written so that a NaN fails every test.
    if !(level >= LEVEL_IOU && wide <= WIDTH_RATIO * narrow) {
        return None;
    }
    let elapsed = pts.saturating_sub(rec.last_seen).as_secs_f64();
    // No walk for a subject on air or pinned (module docs, "Within a walk").
    let walk = if rec.protected || rec.subject.pinned {
        0.0
    } else {
        WALK * elapsed.min(WALK_CREDIT)
    };
    let reach = REST + walk;
    let widths = (now.center().x - was.center().x).abs() / wide;
    (widths <= reach).then_some(widths)
}

/// Intersection over union of two spans `(start, end)` on one axis; 0 when
/// they do not overlap or have no length.
fn span_iou(a: (f64, f64), b: (f64, f64)) -> f64 {
    let shared = (a.1.min(b.1) - a.0.max(b.0)).max(0.0);
    let union = (a.1 - a.0) + (b.1 - b.0) - shared;
    if union > 0.0 { shared / union } else { 0.0 }
}

#[cfg(test)]
mod tests;
