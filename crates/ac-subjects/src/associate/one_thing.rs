//! One thing, one subject: whose a box is, before it is matched.
//!
//! # Theory
//!
//! Matching ([`super`], phases 2 and 3) works one prompt at a time, and
//! weighs each box against each subject by where the subject was on the
//! look's frame and by its anchor, where the detector last found it. A
//! *lost* subject does not move, so its box is its anchor: a box on top
//! of it agrees with it twice over, and costs it the lost subject's
//! penalty of 0.1 and no more. A subject that walked there agrees with
//! the box by its tracked place alone, because its anchor is a walk
//! behind, and that costs 0.25. So where a tracked performer arrives at a
//! place at which a subject was lost (their own of a minute ago, most
//! often: a speaker has their standing places), the lost subject is the
//! cheaper match. With one prompt the performer's number flips to the
//! old one and their tracker is given up. With two prompts on one
//! performer ("a person" and "speaker" on the sermon clip) the lost
//! subject takes the box of one prompt and the tracked subject keeps the
//! other, and from then on two subjects hold one performer, each with a
//! prompt of its own, which nothing merges: the walk-on test on the Mac
//! (2026-12-24) showed two or three subjects on the speaker that way.
//!
//! The assignment is not at fault; it was asked the wrong question. Two
//! things are known before any box is matched, and this module says them.
//!
//! # Spoken for
//!
//! A tracking subject is *on* a box when the box overlaps, by at least
//! `reseed_iou` (the overlap below which a match would restart the
//! tracker, [`SubjectStore::agree_iou`]), the box the subject had on the
//! look's own frame, which the store remembers and does not guess
//! ([`crate::trail`]). Such a box is the subject, seen again; it is
//! *spoken for*, and a lost subject is not offered it. A box of a prompt
//! the subject does not answer is held to the stricter test of phase 4
//! (same extent, overlap above `alias_iou`): below that it may be another
//! thing in front of the subject.
//!
//! Three limits keep the rule from taking what is not the subject's:
//!
//! * **One box.** A subject speaks for the box it is most on, and no
//!   other: a neighbour who came back half behind a tracked performer
//!   has a box that agrees with both, and their own lost subject needs it.
//! * **Not when its thing stayed behind.** If a box of the subject's own
//!   prompts is where the detector last found it (overlap with the anchor
//!   of `reseed_iou` or more), the thing may never have moved and the
//!   tracker may have slid onto a neighbour: then the subject speaks only
//!   for a box at its anchor. The neighbour's box stays open to the
//!   neighbour's lost subject.
//! * **Under every prompt.** A box that coincides (phase 4's test) with a
//!   spoken-for box is the same thing under another prompt and is spoken
//!   for too, or the lost subject would take the performer by their
//!   other prompt.
//!
//! The rule takes nothing from tracking subjects: among them the
//! assignment decides as before, anchors included, so a twin whose
//! tracker drifted onto someone still loses that person to the subject
//! whose anchor is there. And a spoken-for box that no tracking subject
//! of its prompt takes is not thrown away: it goes on through the later
//! phases. Aliasing (phase 4) gives it to a tracking subject that is on
//! it, and to no lost one, which would wake there as a twin, or swallow
//! the box as a second one of its own prompt. Past that, it is a box
//! like any other.
//!
//! The operator's hand changes none of this for a subject that is lost.
//! A pinned subject that was lost where a tracked performer now stands
//! stays lost: the store cannot know that it is the same person, and a
//! pin that moves onto someone else is worse than a pin that shows as
//! lost ([`super::reidentify`] gives such a subject one width and no
//! walk for the same reason).
//!
//! What it costs: before, a lost subject lying where a performer stood
//! again was a ready number for them whenever their tracker failed on
//! the way. Simulated with a pacing speaker whose tracker fails often,
//! their number changes a third to a half less often, and in the worst
//! rows up to four fifths more new subjects are made. The stages without
//! failing trackers are unchanged.
//!
//! # Seen under another prompt
//!
//! One look boxes one thing once per prompt that fits it, with boxes that
//! coincide. Taken one prompt at a time, the second box is a fresh
//! question, and its answer can be another subject: a lost one whose
//! anchor is there, a twin, or, in re-identification, a second lost
//! subject of the other prompt. So before a prompt's turn in phases 2, 3
//! and 7, each of its boxes that coincides with a box this batch has
//! already applied to a subject is aliased onto that subject
//! ([`SubjectStore::same_pass`]) and is not matched at all. Two tracking
//! subjects that each hold a prompt of one performer end that way too:
//! the first box goes to one of them, the second follows it, and the
//! other, unobserved on a box that was applied to its twin, is a shadow
//! (phase 6) and is lost after `lost_after`.
//!
//! The one exception is a *retained* subject (pinned, hidden or on air)
//! of the box's prompt that is tracking and is on the box: the operator
//! chose that subject, so its own prompt's box stays with it, and the
//! pair lives on for as long as it is retained.
//!
//! # Invariants
//!
//! * A lost subject is never matched in phases 2 and 3 to a spoken-for
//!   box, nor aliased onto one in phase 4. Tracking subjects are offered
//!   exactly what they were before.
//! * A tracking subject speaks directly for at most one box of a batch.
//! * Both rules read the batch and the store as it stood on the look's
//!   frame, and nothing else.

use std::time::Duration;

use ac_core::SubjectId;

use super::{Batch, Clean};
use crate::store::SubjectStore;

impl SubjectStore {
    /// The overlap from which a box agrees with where a subject is: the
    /// one below which a matched box restarts the tracker, and never less
    /// than a match asks for.
    pub(super) fn agree_iou(&self) -> f64 {
        self.config.reseed_iou.max(self.config.match_iou)
    }

    /// Which of the batch's boxes, found on the frame at `pts`, are
    /// spoken for, by index into `clean` (module docs, "Spoken for").
    pub(super) fn spoken_for(&self, pts: Duration, clean: &[Clean<'_>]) -> Vec<bool> {
        let (agree, alias_iou) = (self.agree_iou(), self.config.alias_iou);
        let mut spoken = vec![false; clean.len()];
        let tracking = self
            .subjects
            .values()
            .filter(|r| r.is_tracking() && !r.orphaned);
        for rec in tracking {
            // Each box's overlap with where the subject was on the frame,
            // and with where the detector last found it.
            let evidence: Vec<(f64, f64)> =
                clean.iter().map(|d| rec.evidence(&d.bbox, pts)).collect();
            let own = |i: usize| rec.answers(clean[i].query);
            // Something of its prompts is where it was last found: the
            // subject's thing may have stayed there, whatever the
            // tracker follows now.
            let stayed = (0..clean.len()).any(|i| own(i) && evidence[i].1 >= agree);
            let mut best: Option<(f64, usize)> = None;
            for (i, &(here, anchor)) in evidence.iter().enumerate() {
                let on = if own(i) {
                    here >= agree
                } else {
                    clean[i].extent == rec.subject.extent && here > alias_iou
                };
                if on && (anchor >= agree || !stayed) && best.is_none_or(|(b, _)| here > b) {
                    best = Some((here, i));
                }
            }
            if let Some((_, i)) = best {
                spoken[i] = true;
            }
        }
        // The same thing under another prompt.
        let direct: Vec<usize> = (0..clean.len()).filter(|&i| spoken[i]).collect();
        for (i, det) in clean.iter().enumerate() {
            let same = |&j: &usize| {
                clean[j].extent == det.extent && clean[j].bbox.iou(&det.bbox) > alias_iou
            };
            spoken[i] = spoken[i] || direct.iter().any(same);
        }
        spoken
    }

    /// Before a query's turn: each of its unused boxes `idxs` that
    /// coincides with a box this batch has already given a subject is
    /// that subject seen through this query, and goes no further (module
    /// docs, "Seen under another prompt"). A box that a retained subject
    /// of its query is on is left for that subject.
    pub(super) fn same_pass(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        idxs: &[usize],
        batch: &mut Batch,
    ) {
        for &i in idxs {
            let det = &clean[i];
            if batch.used[i] || self.kept_for_its_own(det, pts, batch) {
                continue;
            }
            if let Some(id) = self.seen_as(det, batch) {
                batch.used[i] = true;
                self.alias(id, det, pts, batch);
            }
        }
    }

    /// The subject of `det`'s extent that this batch has given a box
    /// which `det` coincides with (above `alias_iou`): the one it overlaps
    /// most, ties to the lower id.
    fn seen_as(&self, det: &Clean<'_>, batch: &Batch) -> Option<SubjectId> {
        let mut best: Option<(f64, SubjectId)> = None;
        for (id, applied) in &batch.applied {
            // Only subjects that take part in matching are given boxes:
            // none of them is an orphan.
            let same_kind = self
                .subjects
                .get(id)
                .is_some_and(|r| r.subject.extent == det.extent);
            let iou = det.bbox.iou(applied);
            if same_kind && iou > self.config.alias_iou && best.is_none_or(|(b, _)| iou > b) {
                best = Some((iou, *id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// True when a retained subject that this batch has not observed is
    /// on `det`: it is tracking, answers `det`'s query, and `det` agrees
    /// with where it was on the frame at `pts`. The operator pinned, hid
    /// or put on air that subject and no other, so its box is not handed
    /// to a twin.
    fn kept_for_its_own(&self, det: &Clean<'_>, pts: Duration, batch: &Batch) -> bool {
        let agree = self.agree_iou();
        self.subjects.values().any(|r| {
            r.is_retained()
                && r.is_tracking()
                && !batch.observed.contains(&r.id())
                && r.answers(det.query)
                && r.box_at(pts).iou(&det.bbox) >= agree
        })
    }
}
