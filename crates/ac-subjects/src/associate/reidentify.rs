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
//! subject that is *adrift* by where it is instead of by overlap. This is
//! weaker evidence than overlap, and a wrong answer hands a subject (its
//! number, its pin, a shot that may be on air) to someone else. Every gate
//! below must therefore hold, and they are chosen so that the pair is
//! plausibly one entity that kept moving:
//!
//! * **The query.** The subject answers the detection's query, as primary
//!   query or alias.
//! * **The extent.** Both boxes cover the same thing (a whole person, or an
//!   object): an instrument is not its player.
//! * **Adrift.** Nothing holds the subject where its entity is. Either it
//!   is lost, and at the detection's PTS has been for at most
//!   `reidentify_within` (someone who left a while ago is not whoever
//!   comes on next), or it has no fast tracker and this batch, newer than
//!   its last look, did not find it where it was ("Too small to follow",
//!   below).
//! * **Not hidden.** A hidden subject is left alone. A wrong answer there
//!   would hide a performer from the operator, which costs far more than
//!   hiding a stagehand twice.
//! * **Not a bystander.** The detection does not continue something the
//!   detector had already found there, without a subject, by the time it
//!   last found the subject where that was ([`super::bystanders`]): the
//!   microphone stand next to the one the detector just missed is not
//!   that microphone. A detection that is merely near such a thing, which
//!   another detection of the batch continues, may be the subject
//!   ([`super::places`]).
//! * **Same level** ([`LEVEL_IOU`]). The vertical extents of the two boxes
//!   overlap by at least half of their union. That keeps the pair at the
//!   same depth of the stage and, as a consequence, within a factor of two
//!   in height: a head is not a body. Two boxes that are both shorter than
//!   a hand's lift ([`LIFT`]) may instead have their centres within that
//!   lift of each other, one at most twice as high as the other ("Too
//!   small to follow").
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
//!   A box narrower than the narrowest bearer ([`BEARER_WIDTH`]) is
//!   measured in that width instead of its own. A subject that is on air
//!   or pinned gets the one width at once and no more: a wrong answer
//!   there moves the program shot, or the operator's pin, onto another
//!   person in front of the audience, so only a detection right beside
//!   where it was lost brings it back; anything further away is admitted
//!   as a new subject for the operator to choose.
//!
//! Detections and subjects are then paired like in matching, with the
//! gated optimal assignment of [`crate::assignment`]: as many pairs as the
//! gates allow, and among those the least total travel, so a single
//! detection goes to the nearest subject it may re-identify. A
//! re-identified subject recovers exactly as one matched by overlap does:
//! it jumps to the detection, becomes tracking and its tracker is
//! restarted there.
//!
//! # Too small to follow
//!
//! The fast tracker cannot start on a box a few pixels wide at its working
//! size: a hand-held microphone, a far-away person at the back of a deep
//! stage. Such a subject is observed by the detector alone, about once a
//! second ([`crate::store`], "Two clocks"). Overlap then fails as soon as
//! the entity moves at all, because a box ten pixels wide no longer
//! overlaps itself five pixels on, and the subject is not lost for several
//! passes, because a detector misses small things now and then. In
//! between it was neither matched nor re-identified. A speaker's hand-held
//! microphone, found at a new place on nearly every pass, was admitted as
//! a new subject each time, in the slot of a microphone on a stand that
//! scored a little less, and each one left a box on nothing behind: about
//! one subject a second on a real stage, every one a shot that never
//! moved.
//!
//! So a tracking subject without a tracker that the batch did not find is
//! adrift too, from the first pass that misses it, and the detection that
//! turned up near by takes it along. Nothing else could have followed it.
//!
//! Its own width is no measure of how far it goes, though. A thing that
//! small does not walk: somebody carries it, and it moves as far as its
//! bearer does. The store does not know the bearer, so it assumes the
//! smallest one worth framing, someone [`BEARER_WIDTH`] of the frame wide
//! (26 px of a 1280 px picture, a person about 90 px tall). A box narrower
//! than that is given that bearer's walk. And a hand raises and lowers
//! what it holds, which a walker's body does not do: two boxes both
//! shorter than [`LIFT`] of the frame's height pass the level gate when
//! their centres are within that lift. Both allowances are fractions of
//! the frame, which is the one yardstick left when the box itself is not
//! one; they are set for a stage seen whole, and in a closer shot they
//! are merely stricter than they need be.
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
//!   A newcomer here is also someone the store has watched walk up
//!   without a slot: the memory of bystanders knows places, not walkers,
//!   so a stagehand who crosses the stage takes over the subject of a
//!   performer who turns away for a second beside them.
//! * Seven widths cover a walker missed for one pass of a detector running
//!   once a second. Behind a detector that needs three seconds or more
//!   between passes, a brisk walker is out of reach and still leaves a
//!   lost subject per pass.
//! * A thing too small to follow that moves further between two passes
//!   than the gates allow (a hand-held microphone whose bearer strides
//!   across a close shot) is still admitted again. The old box stays
//!   until the store loses it (at once, if only one look ever saw it:
//!   [`super`], phase 8), or, in a full store, gives its slot to the
//!   thing itself ([`super::admit`], "What may be a subject's own
//!   thing").
//! * Position is all the store has. When a pass misses a microphone on a
//!   stand and finds one in a hand within reach of both subjects, the
//!   detection goes to the nearer subject; if that is the stand's, the
//!   two subjects trade things. Nothing in the boxes tells them apart.
//! * Hiding does not stick to such a thing: its hidden subject is left
//!   alone here, so the entity is admitted again where it turns up next.
//!
//! # Invariants
//!
//! * Only a subject adrift is re-identified. A tracking subject whose
//!   tracker runs has a live box; a detection that does not overlap it is
//!   someone else, and never takes it over. Nor does one take over a
//!   subject without a tracker that the same batch found where it was.
//! * A detection that continues a bystander which the detector had found
//!   by the time it last found the subject never re-identifies it.
//! * A detection re-identifies at most one subject and a subject is
//!   re-identified by at most one detection per batch.
//! * With `reidentify_within` zero the phase does nothing.
//! * Like every phase it is deterministic: queries in sorted order,
//!   primary queries before aliases, subjects in id order.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId};

use super::{Batch, Clean};
use crate::assignment::match_pairs;
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// Smallest 1-D IoU of the two boxes' vertical extents.
pub(super) const LEVEL_IOU: f64 = 0.5;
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
/// The width of the narrowest bearer, as a fraction of the frame's width:
/// a box narrower than this is carried, and its travel is measured in
/// this width instead of its own (module docs, "Too small to follow").
pub(super) const BEARER_WIDTH: f64 = 0.02;
/// How far a hand raises or lowers what it holds between two looks, as a
/// fraction of the frame's height; also the height below which a box
/// counts as something held (module docs, "Too small to follow").
const LIFT: f64 = 0.08;
/// Largest ratio of the heights of two boxes that pass the level gate by
/// their centres: the factor the overlap rule implies.
const HELD_HEIGHT_RATIO: f64 = 2.0;

impl SubjectStore {
    /// Phase 7: lets the `fresh` detections re-identify subjects adrift,
    /// and returns those left over for admission. See the module docs.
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
                    .filter(|r| self.adrift(r, pts))
                    .map(SubjectRecord::id)
                    .collect();
                let pairs = match_pairs(rows.len(), subjects.len(), |r, c| {
                    let rec = &self.subjects[&subjects[c]];
                    if self.stood_by(clean, rows[r], rec, batch) {
                        return None;
                    }
                    travel(rec, &clean[rows[r]], pts)
                });
                for (r, c) in pairs {
                    let (i, id) = (rows[r], subjects[c]);
                    batch.used[i] = true;
                    // The thing there has a subject now, and the subject
                    // was not where the store had it: what was first left
                    // over since its look before may be its own trail.
                    batch.settled.push(i);
                    batch.back.push((id, self.subjects[&id].last_detected));
                    self.observe(id, &clean[i], pts, batch);
                }
            }
        }
        fresh.into_iter().filter(|&i| !batch.used[i]).collect()
    }

    /// True when detection `i` of the batch may be `rec`'s own entity,
    /// turned up further away than the walk and level gates follow it: it
    /// is of a query `rec` answers, covers the same kind of thing at a
    /// comparable size ([`comparable`]), and is not something that stood
    /// by while the detector still found `rec` where it was
    /// ([`SubjectStore::stood_by`]). That is not enough to hand `rec` on
    /// to it, but enough to let it have `rec`'s slot before anyone
    /// else's ([`super::admit`]).
    pub(super) fn may_be(
        &self,
        clean: &[Clean<'_>],
        i: usize,
        rec: &SubjectRecord,
        batch: &Batch,
    ) -> bool {
        let det = &clean[i];
        rec.answers(det.query)
            && comparable(rec, &det.bbox, det.extent)
            && !self.stood_by(clean, i, rec, batch)
    }

    /// True when `rec` may be re-identified by a detection made at `pts`:
    /// it is neither hidden nor an orphan, and nothing holds it where its
    /// entity is. Either it is lost, and has been for at most
    /// `reidentify_within`, or the batch missed it and it has no fast
    /// tracker ([`SubjectRecord::missed_at`]). A subject the batch found
    /// is neither: finding it recovers it, and is its newest look.
    fn adrift(&self, rec: &SubjectRecord, pts: Duration) -> bool {
        let within = self.config.reidentify_within;
        let recently_lost = rec
            .lost_since
            .is_some_and(|since| pts.saturating_sub(since) <= within);
        !rec.hidden && !rec.orphaned && (recently_lost || rec.missed_at(pts))
    }
}

/// The sideways travel from the subject adrift `rec` to `det`, in widths
/// of the wider of the two boxes or of the narrowest bearer, whichever is
/// more, when the pair passes the gates of the module docs on what the
/// boxes cover and where they are (extent, level, width, walk); `None`
/// when it does not.
fn travel(rec: &SubjectRecord, det: &Clean<'_>, pts: Duration) -> Option<f64> {
    if rec.subject.extent != det.extent {
        return None;
    }
    // No walk for a subject on air or pinned (module docs, "Within a walk").
    let credit = if rec.protected || rec.subject.pinned {
        0.0
    } else {
        pts.saturating_sub(rec.last_seen).as_secs_f64()
    };
    walked(&rec.subject.bbox, &det.bbox, credit)
}

/// The sideways travel from the box `was` to the box `now` of a thing of
/// the same extent, found `elapsed` seconds later: in widths of the wider
/// of the two boxes or of the narrowest bearer, whichever is more, when
/// the pair passes the level, width and walk gates of the module docs;
/// `None` when it does not, or for a NaN.
pub(super) fn walked(was: &Rect, now: &Rect, elapsed: f64) -> Option<f64> {
    // Written so that a NaN fails every test.
    if !(similar_width(was, now) && same_level(was, now)) {
        return None;
    }
    let wide = was.w.max(now.w);
    let reach = REST + WALK * elapsed.min(WALK_CREDIT);
    let widths = (now.center().x - was.center().x).abs() / wide.max(BEARER_WIDTH);
    (widths <= reach).then_some(widths)
}

/// The width gate: the wider of the two boxes is at most [`WIDTH_RATIO`]
/// times as wide as the narrower. False for a NaN.
fn similar_width(was: &Rect, now: &Rect) -> bool {
    was.w.max(now.w) <= WIDTH_RATIO * was.w.min(now.w)
}

/// True when a box `now` covering `extent` could be `rec`'s entity by
/// what it covers and its size, wherever it is: the extent and width
/// gates hold, and one box is at most [`HELD_HEIGHT_RATIO`] times as high
/// as the other, the factor the level gate implies. False for a NaN.
pub(super) fn comparable(rec: &SubjectRecord, now: &Rect, extent: Extent) -> bool {
    let was = &rec.subject.bbox;
    let (short, tall) = (was.h.min(now.h), was.h.max(now.h));
    rec.subject.extent == extent && similar_width(was, now) && tall <= HELD_HEIGHT_RATIO * short
}

/// The level gate: the vertical extents of `was` and `now` overlap by at
/// least [`LEVEL_IOU`] of their union, or both boxes are short enough to
/// be something held and their centres are within a hand's [`LIFT`], one
/// at most [`HELD_HEIGHT_RATIO`] times as high as the other. False for a
/// NaN.
fn same_level(was: &Rect, now: &Rect) -> bool {
    if span_iou((was.y, was.bottom()), (now.y, now.bottom())) >= LEVEL_IOU {
        return true;
    }
    let (short, tall) = (was.h.min(now.h), was.h.max(now.h));
    let lift = (now.center().y - was.center().y).abs();
    tall <= LIFT && lift <= LIFT && tall <= HELD_HEIGHT_RATIO * short
}

/// Intersection over union of two spans `(start, end)` on one axis; 0 when
/// they do not overlap or have no length.
pub(super) fn span_iou(a: (f64, f64), b: (f64, f64)) -> f64 {
    let shared = (a.1.min(b.1) - a.0.max(b.0)).max(0.0);
    let union = (a.1 - a.0) + (b.1 - b.0) - shared;
    if union > 0.0 { shared / union } else { 0.0 }
}

#[cfg(test)]
mod tests;
