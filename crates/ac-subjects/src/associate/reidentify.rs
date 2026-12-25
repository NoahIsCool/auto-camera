//! Re-identification by proximity: a lost subject found again a few steps
//! from where it was last seen.
//!
//! # Theory
//!
//! Matching (phases 2 and 3 of [`super`]) recognises a subject by overlap:
//! a detection continues the subject whose box on its frame, or whose
//! anchor, it covers. That fails for the subject that needs it most, one
//! the fast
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
//!   comes on next), or this batch did not find it where it was: it has
//!   no fast tracker ("Too small to follow", below), or its tracker
//!   reports a box that the detector found nothing in ("A tracker that
//!   stayed behind").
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
//!   measured in that width instead of its own. A subject whose tracker
//!   reports was seen a moment ago, so it gets the one width and no
//!   walk, measured from where the tracker has it on the detection's
//!   frame; one whose tracker had let go of it on that frame, and has
//!   let go of it now, walks from where it was last held ("A tracker
//!   that stayed behind"). A subject that is on air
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
//! # A tracker that stayed behind
//!
//! A fast tracker follows a patch of the picture, and is as sure of
//! itself when that patch is no longer the subject's entity. On a real
//! stage a speaker turned at the end of a walk, and the tracker kept the
//! piece of stage where they had turned and went on reporting it. The
//! detector found the speaker on every look: two thirds of a box width
//! further on with the first, which overlaps the tracker's box by a
//! fifth and matches nothing, and a width further with each look after.
//! A tracker held the subject, so it was not adrift, and the speaker's
//! box was left over. With the second look it was a thing the store
//! knew, and took the slot of the weakest subject of its prompt: a
//! second subject on one speaker. The first framed an empty stage until
//! the engine stopped passing its tracker's boxes on, three seconds
//! after the detector had last found it, and was lost a second later.
//! The speaker had three to five numbers a minute, and each cost
//! somebody else a subject. The microphone in the speaker's hand was
//! four pixels wide at the tracker's working size. Its tracker slid onto
//! the hand within a second of every start and followed that, a few
//! hundredths of the frame below the microphone, and the microphone was
//! left over, look after look, with its subject right beside it.
//!
//! So a subject whose tracker runs is adrift too at a batch that did not
//! find it, when the batch is about a later frame than the last box the
//! detector (or the operator) gave it ([`SubjectRecord::unfound_at`]).
//! Between the two, the detector is the one that knows what a thing is:
//! matching already restarts a tracker on a detection that overlaps its
//! box only a little ([`super`]), and this is the same step a little
//! further out. How far is the whole question. The detector misses a
//! real thing now and then, and a look that misses a performer whom the
//! tracker holds rightly must not hand their subject to whatever else it
//! found. A tracker that reports has seen its subject a moment ago, so
//! no time has passed in which the entity could have walked: the
//! detection must lie within the one width that is given at once, of
//! where the tracker had the subject on the detection's frame
//! ([`SubjectRecord::box_at`]: the result is some frames old, and the
//! tracker may have followed something that moves), at its level and of
//! its size. That is the box of something whose tracker let go of it a
//! moment ago, or of the thing itself, boxed a little to one side. A
//! tracker that has fallen silent, though not yet for `lost_after`, saw
//! the subject that long ago, and the silence counts as time walked from
//! its last box, as it does once the subject is lost: whoever walks on
//! from the wings, and whom the tracker never gets hold of, is taken
//! along by the next look whether or not that second has passed.
//!
//! A silence can be over when the look about it arrives. On the stage
//! above, at another moment, the tracker lost the speaker and said so
//! for most of a second. Then it took a piece of the stage behind them
//! for the speaker, was sure of it for a quarter of a second, saw that
//! the picture there never changed, and fell silent again (the template
//! tracker's rule for a picture that does not change). The look that
//! arrived then was about a frame of the first silence. A tracker had
//! reported since, so the look had its one width, from a place on the
//! straight line between the two boxes, where the speaker had never
//! been: 1.13 widths, refused, and the speaker was left over. But what a
//! tracker reported between two silences it has taken back by falling
//! silent again. So when the tracker had let go of the subject on the
//! look's frame and has let go of it now
//! ([`SubjectRecord::let_go_at`]), the look is given the time since the
//! tracker last held the subject, from the box it held it in: 0.73 s
//! there, 3.2 widths, with the speaker two thirds of a width from that
//! box. A tracker that is sure when the look arrives keeps the one
//! width: it has found something, and whether that is the subject is
//! for a look to say.
//!
//! A tracker can also take boxes back in so many words. It never fell
//! silent, stood by the piece of stage the speaker had left, and a
//! quarter of a second later says since which frame it has
//! ([`crate::TrackObservation::unsure_since`]). The store forgets the
//! boxes from that frame on, except what a look has borne out, and the
//! frames count as a silence ([`crate::trail`], "Taken back"). A look
//! about one of them then reaches as far as the subject may have walked
//! since the box before them. On that stage, behind a slower detector,
//! such a look found the speaker 1.09 widths from the box that had
//! stayed behind, and was refused for the 0.09.
//!
//! What it costs is the other reading of the same look. When the
//! detector misses a subject that its tracker holds rightly, and on that
//! very look finds something of its prompt, level and size within a
//! width of it that it had not found before (what stood there before is
//! a bystander, and barred), the subject goes to that thing. If the
//! thing is gone with the next look, that look finds the subject's own
//! entity a width from the box and takes the subject back; if it stays,
//! the subject stays with it, and the entity gets a new one. Before,
//! such a box became a subject of its own where there was room, and
//! waited where there was none.
//!
//! Measured on simulated stages, a speaker who paces the stage at one
//! box width a second among thirteen things for twelve slots, with a
//! tracker that sticks once in twenty seconds on average: 3.6 subjects
//! made and retired a minute before, 0.07 now, and the speaker has 0.24
//! numbers a minute where they had 2.0 (one number in five minutes is
//! 0.2). With a microphone in their hand whose tracker slides off it
//! about every three seconds: 13.7 a minute before, none now. And the
//! cost, on a stage built to show it: four performers, each of whom one
//! look in ten misses, and every ten seconds a box of their prompt and
//! size beside one of them for a look or two. A performer came to a new
//! number 0.05 to 0.08 times a minute, where none did before; with every
//! look finding the performers, none does now either.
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
//! * A tracker that stays behind and stands by its box is caught up
//!   with only within a width. Someone who walks on briskly is more than
//!   that from the box their tracker kept by the next look, is left
//!   over, and has a second subject a look later, as before; the first
//!   frames nothing until its tracker takes the box back or the engine
//!   stops believing it. On the simulated stage above, at two widths a
//!   second and with a tracker that never takes anything back, a quarter
//!   fewer subjects are replaced than before, not all.
//! * A tracker that takes boxes back wrongly, on a subject that is where
//!   its box is, gives the next look the walk instead of the one width
//!   for as long as it stays unsure. If that look misses the subject and
//!   first finds something of its kind within the walk, the subject goes
//!   there, as it does within a width ("A tracker that stayed behind").
//!   A look that finds the subject matches it by overlap, as ever, and
//!   the take-back has cost nothing.
//! * The walk for a take-back is a tracking subject's. Once the subject
//!   is lost it is measured as any lost subject is, from its box and the
//!   time it was last seen, and both are what the tracker took back: the
//!   reach is short by the length of the stay (0.8 widths for the quarter
//!   second a stay lasts). An answer that takes longer than a stay and
//!   `lost_after` together, about 1.2 s, finds the subject lost every
//!   time, and has nothing of the take-back.
//! * What a look bore out stops a take-back only when its answer came
//!   first. A look about a frame already taken back, which finds the
//!   subject in its box, sets the anchor and leaves the trail as it is,
//!   so a later look still measures from the box held before that frame
//!   and reaches further than it should.
//! * Matching reads where a subject was on a frame inside a silence off
//!   the line between the boxes around it
//!   ([`SubjectRecord::box_at`]), as before. After a take-back that line
//!   can lie on a detection that the boxes taken back did not overlap,
//!   and a look that would have restarted the tracker only moves the
//!   anchor. On the sermon it left the box sitting badly on the speaker
//!   for one second, once in five minutes of three timings.
//! * A look that misses a subject whose tracker holds it rightly, and
//!   first finds something of its kind within a width of it, moves the
//!   subject there ("A tracker that stayed behind").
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
//! * Only a subject adrift is re-identified: never one that the same
//!   batch found, with a tracker or without, and never one whose box the
//!   detector or the operator set on the batch's frame or a later one.
//! * A subject whose tracker stands by its box is taken along only by a
//!   detection within one width of where the tracker has it on the
//!   detection's frame. More reach than that needs the tracker's own
//!   word, twice: that it did not hold the subject on that frame, and
//!   that it does not hold it now.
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
                // What another prompt's box has just re-identified is
                // that subject, seen through this prompt.
                self.same_pass(pts, clean, idxs, batch);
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
    /// `reidentify_within`, or the batch did not find it: it has no fast
    /// tracker ([`SubjectRecord::missed_at`]), or one that the detector
    /// did not bear out ([`SubjectRecord::unfound_at`]). A subject the
    /// batch found is none of these: finding it recovers it, and is its
    /// newest look.
    fn adrift(&self, rec: &SubjectRecord, pts: Duration) -> bool {
        let within = self.config.reidentify_within;
        let recently_lost = rec
            .lost_since
            .is_some_and(|since| pts.saturating_sub(since) <= within);
        let not_found = rec.missed_at(pts) || rec.unfound_at(pts);
        !rec.hidden && !rec.orphaned && (recently_lost || not_found)
    }
}

/// The sideways travel from the subject adrift `rec` to `det`, found on
/// the frame at `pts`, in widths of the wider of the two boxes or of the
/// narrowest bearer, whichever is more, when the pair passes the gates of
/// the module docs on what the boxes cover and where they are (extent,
/// level, width, walk); `None` when it does not. It is measured from
/// where the subject was on that frame, if a tracker has reported it
/// since, and else from the last box it had; for a tracker that had let
/// go of the subject on that frame and has again, from the last box
/// before that frame (module docs, "A tracker that stayed behind").
fn travel(rec: &SubjectRecord, det: &Clean<'_>, pts: Duration) -> Option<f64> {
    if rec.subject.extent != det.extent {
        return None;
    }
    let (was, silence) = match rec.let_go_at(pts) {
        // What the tracker reported between its two silences it has
        // taken back: the entity walked on from where it was last held.
        Some(held) => held,
        None => {
            // A box newer than the detection's frame is a tracker's, and
            // says where the subject was on that frame. From an older one
            // the entity has walked on, which the credit covers: no guess
            // at where to.
            let was = if pts < rec.motion.box_pts {
                rec.box_at(pts)
            } else {
                rec.subject.bbox
            };
            (was, pts.saturating_sub(rec.last_seen).as_secs_f64())
        }
    };
    // No walk for a subject on air or pinned (module docs, "Within a walk").
    let credit = if rec.protected || rec.subject.pinned {
        0.0
    } else {
        silence
    };
    walked(&was, &det.bbox, credit)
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
