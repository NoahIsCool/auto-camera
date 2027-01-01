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
//! under their prompt's threshold, which are no detections and go through
//! none of the phases of [`super`]. They have one use, here. A faint box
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
//! A faint box that lies mostly inside a box its own query found on the
//! same pass is nobody's glimpse ([`PART`]). It is a part of that thing
//! (the model also boxes a head and shoulders as "a person") or a second
//! box on it, and the thing was found. Without this rule it could keep
//! another subject believed: a twin whose tracker has drifted onto
//! somebody, which the missing detections are there to remove.
//!
//! One faint box is one thing, so the boxes of a query are assigned to
//! the subjects one to one, as many as can be and the closest pairs among
//! those ([`crate::assignment`]), and a subject that answers several
//! queries is glimpsed once.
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
//! * Without faint boxes nothing changes, whatever the detections.
//! * A faint box glimpses at most one subject, and a subject is glimpsed
//!   by at most one box of a pass.
//! * Deterministic: queries in sorted order, subjects in id order, equal
//!   assignments as [`crate::assignment`] resolves them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId};

use super::places::same_place;
use crate::assignment::match_pairs;
use crate::observation::{Detection, sanitize};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// The fraction of a faint box's area inside a box its query found on the
/// same pass from which it is a part of that thing, or a second box on it
/// (module docs).
const PART: f64 = 0.5;

/// A faint box that may be a glimpse.
#[derive(Debug, Clone, Copy)]
struct Faint {
    /// The sanitized box.
    bbox: Rect,
    /// What the box covers.
    extent: Extent,
}

/// True when `bbox` lies mostly inside `whole` ([`PART`]); false for a
/// box without an area.
fn part_of(bbox: &Rect, whole: &Rect) -> bool {
    let area = bbox.area();
    let shared = bbox.intersection(whole).map_or(0.0, |i| i.area());
    // Written so that a NaN is no part.
    area > 0.0 && shared / area >= PART
}

/// The `faint` boxes that may be glimpses, by query in sorted order: those
/// with a score and a box, less the parts of what the same query `found`.
fn open<'a>(found: &[Detection], faint: &'a [Detection]) -> BTreeMap<&'a QueryId, Vec<Faint>> {
    let mut by_query: BTreeMap<&QueryId, Vec<Faint>> = BTreeMap::new();
    for d in faint {
        // A score is a probability; written so that a NaN is dropped.
        if !(d.score >= 0.0 && d.score <= 1.0) {
            continue;
        }
        let Some(bbox) = sanitize(&d.bbox) else {
            continue;
        };
        let part = found
            .iter()
            .filter(|f| f.query == d.query)
            .filter_map(|f| sanitize(&f.bbox))
            .any(|whole| part_of(&bbox, &whole));
        if !part {
            let extent = d.extent;
            by_query
                .entry(&d.query)
                .or_default()
                .push(Faint { bbox, extent });
        }
    }
    by_query
}

impl SubjectStore {
    /// Lets the `faint` boxes of the detector pass on the frame at `pts`
    /// speak for the subjects that the pass did not find, and returns the
    /// subjects glimpsed, in id order. See the module docs.
    ///
    /// Call it after [`SubjectStore::ingest_detections`] for the same
    /// pass, with that pass's detections as `found`: a subject is only
    /// glimpsed by a pass that did not find it, and a faint box that is a
    /// part of what its query found is nobody's glimpse.
    pub fn ingest_glimpses(
        &mut self,
        pts: Duration,
        found: &[Detection],
        faint: &[Detection],
    ) -> Vec<SubjectId> {
        let gate = self.config.match_iou;
        let mut glimpsed = BTreeSet::new();
        for (query, boxes) in open(found, faint) {
            let may = |r: &&SubjectRecord| {
                r.is_tracking()
                    && !r.orphaned
                    && r.confirmed
                    && r.last_detected < pts
                    && r.answers(query)
                    && !glimpsed.contains(&r.id())
            };
            let subjects: Vec<SubjectId> = self
                .subjects
                .values()
                .filter(may)
                .map(SubjectRecord::id)
                .collect();
            let pairs = match_pairs(boxes.len(), subjects.len(), |r, c| {
                let (faint, rec) = (&boxes[r], &self.subjects[&subjects[c]]);
                let there = same_place(&rec.box_at(pts), &faint.bbox, gate)?;
                (faint.extent == rec.subject.extent).then_some(1.0 - there)
            });
            for (_, c) in pairs {
                let id = subjects[c];
                let rec = self.subjects.get_mut(&id).expect("listed ids are live");
                rec.last_glimpsed = Some(rec.last_glimpsed.map_or(pts, |g| g.max(pts)));
                glimpsed.insert(id);
            }
        }
        glimpsed.into_iter().collect()
    }
}

#[cfg(test)]
mod tests;
