//! Glimpses: a faint box where a subject stands says that it is still
//! there.
//!
//! # Theory
//!
//! A detector pass finds a thing when its box scores at or above a
//! threshold, and the store counts a pass that does not find a subject as
//! a miss: after a few in a row the engine stops believing the subject's
//! tracker, and a subject without a tracker is lost. But a model's score
//! for one thing moves from pass to pass. Measured on three stage
//! recordings, where a pass missed something that many passes had found at
//! one place, a box of the same prompt lay at that place in two cases of
//! three, scoring under the threshold; and the people who score at the
//! floor of the person scale had a box at their place on 93 % of the
//! passes, against 71 to 74 % at or above the threshold. Those misses are
//! not the thing leaving.
//!
//! So a pass may hand over its *faint* boxes beside its detections: boxes
//! that fell short of what their prompt asks, which are no detections and
//! go through none of the phases of [`super`]. They have one use, here. A
//! box that the pass found and that scores under the store's own floor
//! (`min_score`) is no detection to the store either (phase 1), and it
//! speaks as a faint box does: a box must not say less for scoring more.
//! A faint box
//! at the place of a subject that the pass did not find is a *glimpse* of
//! that subject: the pass's word that something is still there. The
//! record keeps when it was last glimpsed ([`SubjectRecord::last_glimpsed`]),
//! and the two rules that wait for the detector count a glimpse as its
//! word: the engine's, which stops believing a tracker that the detector
//! no longer backs ([`SubjectRecord::last_vouched`]), and the clock of a
//! subject that only the detector observes
//! ([`SubjectStore::tick`](crate::SubjectStore::tick)).
//!
//! # What a glimpse is not
//!
//! It is not a detection. The subject's box, anchor, score, looks and
//! last detection stay as they are; nothing is admitted, recovered,
//! re-identified or aliased; no tracker is started. A faint box where no
//! subject is changes nothing at all: it makes no subject and no
//! bystander, however often it comes. Whatever the detections of a pass
//! make of a subject stands, since the glimpses of a pass are taken after
//! them: a subject the pass found needs none, and one that the pass moved
//! to where it found it again is not held where it was.
//!
//! # Who may be glimpsed
//!
//! A subject that is tracking, answers the faint box's query, has its
//! extent, was not found by this pass or a later one, and is *confirmed*:
//! seen by two looks, or taken up by the operator. One look is not a
//! subject ([`super`], phase 8), and it is not made one by a faint box
//! either. A thing whose score hovers at the threshold is therefore kept
//! from its second finding on, and a box that scored once is not.
//!
//! The faint box must lie where the subject's box was on the pass's frame
//! ([`same_place`]: overlap of `match_iou`, or for two narrow boxes the
//! nearness that marks one place). Its anchor does not count, as it does
//! for a detection: a detection at the anchor brings a subject back whose
//! tracker has strayed, and a glimpse there would only keep the strayed
//! tracker believed.
//!
//! A subject that the pass *passed over* is not glimpsed: one on whose
//! own box, on the pass's frame, the pass found a box of one of its
//! prompts (overlap of `match_iou` or more) without finding the subject.
//! The detector has then spoken about that very place and its word went
//! to another. This subject is a twin whose tracker has drifted onto
//! somebody, or a leftover of the subject that was found, and the missing
//! detections are there to remove it; a faint box on it is most likely a
//! part of what was found (the model also boxes a head and shoulders as
//! "a person") or a second box on it. What was found is what the store
//! took as found: a box under its floor went to nobody and passes nobody
//! over. And overlap alone counts here, not the nearness that makes one
//! place of two narrow boxes for a detection: two microphones that stand
//! beside each other are two things, and that one of them was found says
//! nothing against the other.
//!
//! Where a found box only holds the subject's box inside it (a box around
//! the whole group with someone in it, a big thing with a smaller one of
//! its prompt in front of it), nothing was found at the subject's place,
//! and the faint box on it is its glimpse. The rule before this one read
//! the faint box instead of the subject: no glimpse from a box that lay
//! mostly inside a box its prompt had found. It could not tell these
//! cases from a twin, and on a stage recording it turned away 37 of the
//! 41 faint boxes that lay on a "guitar" subject the pass had not found:
//! a small guitar box inside a bigger one that was a subject of its own.
//!
//! One faint box is one thing, and a subject needs one glimpse. So the
//! boxes of a pass are assigned to the subjects one to one, all prompts
//! in one assignment: as many pairs as can be, and the closest among
//! those ([`crate::assignment`]). A subject that answers several prompts
//! is glimpsed once, by a box of any of them, and which one it takes
//! never costs a neighbour the only box that could speak for it. Prompt
//! by prompt that would depend on the order of the prompts, which is the
//! order of their names.
//!
//! # Limits
//!
//! * A subject whose thing has left stays believed for as long as its
//!   tracker reports it with confidence *and* faint boxes of its prompt
//!   keep turning up on its box. On the recordings a faint box lay at a
//!   place in two to three of the ten passes after its last finding;
//!   where that is the thing itself, turned away or half hidden, keeping
//!   the subject is right, and where it is not, the subject outlives its
//!   thing by some passes.
//! * A subject that is a part of something found as a whole, with a box
//!   that overlaps the whole by less than the gate (a tracker that has
//!   shrunk onto somebody's head, a box on a guitar's body), is not
//!   passed over, and faint boxes on that part keep it believed. Geometry
//!   does not tell it from a small thing in front of a bigger one. It is
//!   kept on the detector's own word: two passes found it as a thing at
//!   a place of its own.
//! * Two subjects whose boxes overlap by the gate or more pass each other
//!   over: while one of them is found and the other only seen faintly,
//!   the other is not glimpsed, as a twin would not be.
//! * A faint box says nothing about where its subject is. A subject that
//!   walks is followed by its tracker, glimpsed or not.
//! * Whether a tracker's loss of a subject counts as *followed*
//!   ([`SubjectRecord::followed`]) still goes by its last detection: a
//!   glimpse is no proof of where the subject was.
//!
//! # Invariants
//!
//! * Only [`SubjectRecord::last_glimpsed`] changes, and only forwards in
//!   time: nothing else of any record, no subject's state, no event.
//! * Without faint boxes, and without a found box under the store's
//!   floor, nothing changes, whatever else the pass found.
//! * A faint box glimpses at most one subject, and a subject is glimpsed
//!   by at most one box of a pass.
//! * No subject is glimpsed by a pass that found a box of one of its
//!   prompts on its box and did not find the subject itself.
//! * Who is glimpsed does not depend on what the prompts are called.
//! * A box speaks no less for scoring more: one that the pass found under
//!   the store's floor glimpses whom it would glimpse as a faint box.
//! * Deterministic: boxes as handed over, the faint ones first; subjects
//!   in id order; equal assignments as [`crate::assignment`] resolves
//!   them.

use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId};

use super::places::same_place;
use crate::assignment::match_pairs;
use crate::observation::{Detection, sanitize};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// A faint box that may be a glimpse.
#[derive(Debug, Clone, Copy)]
struct Faint<'a> {
    /// The prompt it is a box of.
    query: &'a QueryId,
    /// The sanitized box.
    bbox: Rect,
    /// What the box covers.
    extent: Extent,
}

/// The boxes of a pass that may be glimpses, as handed over and the faint
/// ones first. They are the `faint` boxes and the boxes that the pass
/// `found` under the store's `floor`, which were no detections to the
/// store ([`super`], phase 1); of them those with a score and a box.
fn open<'a>(found: &'a [Detection], faint: &'a [Detection], floor: f32) -> Vec<Faint<'a>> {
    let under = found.iter().filter(|d| d.score < floor);
    faint
        .iter()
        .chain(under)
        // A score is a probability; written so that a NaN is dropped.
        .filter(|d| d.score >= 0.0 && d.score <= 1.0)
        .filter_map(|d| {
            Some(Faint {
                query: &d.query,
                bbox: sanitize(&d.bbox)?,
                extent: d.extent,
            })
        })
        .collect()
}

/// What the store took as found on a pass (phase 1): the boxes of `found`
/// at or above its `floor`, each with its query.
fn taken(found: &[Detection], floor: f32) -> Vec<(&QueryId, Rect)> {
    found
        .iter()
        // Written so that a NaN is not.
        .filter(|d| d.score >= floor && d.score <= 1.0)
        .filter_map(|f| Some((&f.query, sanitize(&f.bbox)?)))
        .collect()
}

impl SubjectStore {
    /// Lets the `faint` boxes of the detector pass on the frame at `pts`
    /// speak for the subjects that the pass did not find, and returns the
    /// subjects glimpsed, in id order. See the module docs.
    ///
    /// Call it after [`SubjectStore::ingest_detections`] for the same
    /// pass, with that pass's detections as `found`, all of them: a
    /// subject is only glimpsed by a pass that did not find it, one that
    /// the pass passed over is not glimpsed at all, and a box found under
    /// the store's floor speaks as a faint one.
    pub fn ingest_glimpses(
        &mut self,
        pts: Duration,
        found: &[Detection],
        faint: &[Detection],
    ) -> Vec<SubjectId> {
        let gate = self.config.match_iou;
        let boxes = open(found, faint, self.config.min_score);
        if boxes.is_empty() {
            return Vec::new();
        }
        let may = |r: &&SubjectRecord| {
            r.is_tracking() && !r.orphaned && r.confirmed && r.last_detected < pts
        };
        let wholes = taken(found, self.config.min_score);
        // Passed over: a box of one of its prompts was found on the
        // subject's own box, and the pass did not find the subject.
        let passed_over = |r: &SubjectRecord, at: &Rect| {
            wholes
                .iter()
                .any(|(query, whole)| r.answers(query) && at.iou(whole) >= gate)
        };
        let subjects: Vec<(SubjectId, Rect)> = self
            .subjects
            .values()
            .filter(may)
            .map(|r| (r, r.box_at(pts)))
            .filter(|(r, at)| !passed_over(r, at))
            .map(|(r, at)| (r.id(), at))
            .collect();
        // Every pair's cost once: the assignment asks for each many times.
        let costs: Vec<Option<f64>> = boxes
            .iter()
            .flat_map(|faint| {
                let records = &self.subjects;
                subjects.iter().map(move |(id, at)| {
                    let rec = &records[id];
                    let its = rec.answers(faint.query) && faint.extent == rec.subject.extent;
                    let there = same_place(at, &faint.bbox, gate)?;
                    its.then_some(1.0 - there)
                })
            })
            .collect();
        let pairs = match_pairs(boxes.len(), subjects.len(), |r, c| {
            costs[r * subjects.len() + c]
        });
        let mut glimpsed: Vec<SubjectId> = pairs.iter().map(|&(_, c)| subjects[c].0).collect();
        glimpsed.sort_unstable();
        for id in &glimpsed {
            let rec = self.subjects.get_mut(id).expect("listed ids are live");
            rec.last_glimpsed = Some(rec.last_glimpsed.map_or(pts, |g| g.max(pts)));
        }
        glimpsed
    }
}

#[cfg(test)]
mod tests;
