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
//! The assignment is not at fault; it was asked the wrong question. Three
//! things are known before any box is matched, and this module says them:
//! which subject a box shows because that subject's tracker is on it,
//! which two subjects are two things because one look boxed them both,
//! and which box is one that the batch has already given away under
//! another prompt.
//!
//! # Spoken for
//!
//! A tracking subject is *on* a box when the box overlaps, by at least
//! `reseed_iou` (the overlap below which a match would restart the
//! tracker, [`SubjectStore::agree_iou`]), the box the subject had on the
//! look's own frame, which the store remembers and does not guess
//! ([`crate::trail`]). Such a box is the subject, seen again: the subject
//! *speaks for* it. A box of a prompt the subject does not answer is held
//! to the stricter test of phase 4 (same extent, overlap above
//! `alias_iou`): below that it may be another thing in front of the
//! subject.
//!
//! Four limits keep a subject from speaking for what is not its own:
//!
//! * **One box.** A subject speaks for the box it is most on, and no
//!   other: a neighbour who came back half behind a tracked performer
//!   has a box that agrees with both, and their own lost subject needs it.
//! * **Not when its thing stayed behind.** If a box of the subject's own
//!   prompts is where the detector last found it (overlap with the anchor
//!   of `reseed_iou` or more), the thing may never have moved and the
//!   tracker may have slid onto a neighbour: then the subject speaks only
//!   for a box at its anchor.
//! * **Under every prompt.** A box that coincides (phase 4's test) with a
//!   box that is spoken for is the same thing under another prompt and
//!   has the same speakers, or a lost subject would take the performer by
//!   their other prompt.
//! * **Theirs who are most on it.** Where several subjects speak for one
//!   box, those that are on it less than the one most on it by more than
//!   [`SubjectStore::clearly`] (`1 - alias_iou`, what two boxes of one
//!   thing may differ by) stand beside it and do not speak for it. Two
//!   that are about equally on it both speak, and the assignment decides
//!   between them.
//!
//! A box that is spoken for is offered, in phases 2 and 3, to
//!
//! * its speakers;
//! * a tracking subject that the detector last found right there (its
//!   anchor coincides with the box, overlap above `alias_iou`): its
//!   tracker slipped off a thing that stayed, and the assignment can
//!   still give it the thing over an intruder whose tracker is now more
//!   on the box;
//! * a lost subject only where the box is that subject's own thing beside
//!   every speaker ("Known apart" below).
//!
//! To no other subject. A tracked neighbour who merely overlaps a
//! performer's box is not offered it, whatever the order of their
//! prompts: before, with two prompts and a look that missed the
//! neighbour, the neighbour's subject took the performer's box in its
//! prompt's turn, the performer's other box followed it there ("Seen
//! under another prompt"), and the performer's own subject was left a
//! shadow. A lost subject that merely lies there is not offered it
//! either, which is what the rule was made for.
//!
//! A box that is spoken for and that none of these takes is not thrown
//! away: it goes on through the later phases. Aliasing (phase 4) gives it
//! to a tracking subject that is on it, and to a lost one only where it
//! is open to that one, which would otherwise wake there as a twin, or
//! swallow the box as a second one of its own prompt. Past that it is a
//! box like any other, and phase 5 assigns it by its place.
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
//! # Known apart
//!
//! "Spoken for" alone goes wrong for two things that stand overlapped: a
//! duet at one microphone, a guitarist half behind another. When a look
//! or two miss one of the pair, its subject is lost; when the detector
//! finds it again, its box overlaps the neighbour's tracked box by half
//! or more, the neighbour speaks for it, and the lost subject is never
//! offered its own thing again. The pair is one subject from then on (a
//! review of 2026-12-24 found it in simulated duets).
//!
//! What tells the two cases apart is something the store has seen. Two
//! subjects that one look gave a box each are two things, *known apart*
//! from then on ([`SubjectStore::note_apart`]): under one prompt always
//! (the detector does not box one thing twice for a prompt, short of
//! boxes that coincide), under two prompts when the boxes overlap by less
//! than a match asks for (two prompts do box one thing twice, with boxes
//! cut differently). A performer who walks onto the place of their own
//! lost subject of a minute ago was never boxed in one look with it.
//!
//! A box is a lost subject's *own thing beside* another subject
//! ([`SubjectStore::its_own_beside`]) when
//!
//! * the two are known apart,
//! * the box is where the lost subject lies clearly more than where the
//!   other is: its [claim](SubjectStore::claim) on the box (for a lost
//!   subject the larger of the overlaps with where it was lost and with
//!   its anchor; for a tracking one the overlap with its box on the
//!   look's frame) is greater by more than [`SubjectStore::clearly`], and
//! * the other *stood* on the look's frame ([`SubjectStore::standing`]):
//!   its box there coincides with its anchor, so it has not walked since
//!   the detector last found it, and has not walked onto the lost one's
//!   place. A lost subject always stands.
//!
//! Such a box is open to the lost subject though it is spoken for, when
//! it is its own beside every speaker. And it is *left for* it
//! ([`SubjectStore::left_for_another`]): no subject beside which it is a
//! lost subject's own is offered it in phases 2 and 3, or the order of
//! the turns would decide, and the neighbour would take the box in its
//! prompt's turn before the lost one's came. Between two lost subjects
//! that are known apart, the box is the one's that lies clearly more on
//! it. Where the lost subject then has no way to the box (it is behind a
//! gate, or of another extent), the box is not thrown away: phase 5
//! assigns it by its place, to the neighbour where it is theirs.
//!
//! What it does not cover, and what it costs:
//!
//! * Two things that no look ever boxed together are not known apart,
//!   and stay one subject as before.
//! * "Stood" is the tracker's word. A performer who walks onto the place
//!   of a lost neighbour while their own tracker stays where the detector
//!   last found them is taken to have stood, and their box at the
//!   neighbour's place wakes the neighbour's subject.
//! * Among tracking subjects nothing changes but the offer above: motion
//!   decides, and the anchor breaks ties.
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
//! * In phases 2 and 3 a box that is spoken for goes to one of its
//!   speakers, to a tracking subject whose anchor coincides with it, or
//!   to a lost subject whose own thing it is beside every speaker. A box
//!   nobody speaks for is offered as before, except to a subject beside
//!   which it is a lost subject's own.
//! * A lost subject is aliased onto a box in phase 4 only where the box
//!   is open to it.
//! * A tracking subject speaks directly for at most one box of a batch.
//! * "Known apart" is mutual, never names the subject itself, and names
//!   live subjects only: retiring a subject takes it out of every
//!   record.
//! * All of it reads the batch and the store as it stood on the look's
//!   frame, before the batch moved a box or an anchor, and nothing else.

use std::collections::BTreeSet;
use std::time::Duration;

use ac_core::{Rect, SubjectId};

use super::{Batch, Clean};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

impl SubjectStore {
    /// The overlap from which a box agrees with where a subject is: the
    /// one below which a matched box restarts the tracker, and never less
    /// than a match asks for.
    pub(super) fn agree_iou(&self) -> f64 {
        self.config.reseed_iou.max(self.config.match_iou)
    }

    /// How much nearer one claimant must be on a box than another for
    /// the box to be the nearer one's alone: what two boxes of one thing
    /// may differ by and still coincide.
    fn clearly(&self) -> f64 {
        1.0 - self.config.alias_iou
    }

    /// For each of the batch's boxes, found on the frame at `pts`, the
    /// tracking subjects that speak for it and their overlap with it, by
    /// index into `clean` (module docs, "Spoken for").
    pub(super) fn spoken_for(
        &self,
        pts: Duration,
        clean: &[Clean<'_>],
    ) -> Vec<Vec<(SubjectId, f64)>> {
        let (agree, alias_iou) = (self.agree_iou(), self.config.alias_iou);
        let mut direct: Vec<Vec<SubjectId>> = vec![Vec::new(); clean.len()];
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
                direct[i].push(rec.id());
            }
        }
        let mut spoken = Vec::with_capacity(clean.len());
        for (i, det) in clean.iter().enumerate() {
            // The same thing under another prompt.
            let same = |j: usize| {
                j == i || clean[j].extent == det.extent && clean[j].bbox.iou(&det.bbox) > alias_iou
            };
            let mut speakers: Vec<(SubjectId, f64)> = Vec::new();
            for id in (0..clean.len())
                .filter(|&j| same(j))
                .flat_map(|j| &direct[j])
            {
                if !speakers.iter().any(|(s, _)| s == id) {
                    speakers.push((*id, self.subjects[id].evidence(&det.bbox, pts).0));
                }
            }
            // A box is theirs who are most on it: who is clearly less on
            // it stands beside it.
            let most = speakers.iter().map(|&(_, here)| here).fold(0.0, f64::max);
            speakers.retain(|&(_, here)| here >= most - self.clearly());
            spoken.push(speakers);
        }
        spoken
    }

    /// The subjects that stand, on the frame at `pts`, where the detector
    /// last found them: the tracking ones whose box on that frame
    /// coincides with their anchor, and the lost ones, which do not move.
    /// Such a subject has not walked since, and so has not walked onto
    /// another's place (module docs, "Known apart").
    pub(super) fn standing(&self, pts: Duration) -> BTreeSet<SubjectId> {
        let alias_iou = self.config.alias_iou;
        self.subjects
            .values()
            .filter(|r| !r.is_tracking() || r.box_at(pts).iou(&r.motion.anchor) > alias_iou)
            .map(SubjectRecord::id)
            .collect()
    }

    /// How much a box is where `rec` is, given its overlap with where
    /// `rec` was on the batch's frame and with its anchor: a tracking
    /// subject is where its tracker had it; a lost one lies where it was
    /// lost and where the detector last found it.
    pub(super) fn claim(rec: &SubjectRecord, (was, anchor): (f64, f64)) -> f64 {
        if rec.is_tracking() {
            was
        } else {
            was.max(anchor)
        }
    }

    /// Whether box `i` of `batch` may go to `rec`, given the box's
    /// overlap with where `rec` was on the batch's frame and with its
    /// anchor (module docs, "Spoken for"). A box nobody speaks for is
    /// open to all. A spoken-for box is open to its speakers and to a
    /// tracking subject that the detector last found right there; to a
    /// lost subject only when the box is its own beside every speaker
    /// ("Known apart").
    pub(super) fn open_to(
        &self,
        rec: &SubjectRecord,
        (was, anchor): (f64, f64),
        i: usize,
        batch: &Batch,
    ) -> bool {
        let speakers = &batch.spoken[i];
        if speakers.is_empty() {
            true
        } else if rec.is_tracking() {
            speakers.iter().any(|&(s, _)| s == rec.id()) || anchor > self.config.alias_iou
        } else {
            let lies = Self::claim(rec, (was, anchor));
            speakers
                .iter()
                .all(|&beside| self.its_own_beside(rec, lies, beside, batch))
        }
    }

    /// True when a box of `batch` on which the claim of `rec` is `mine`
    /// is that subject's own thing beside the subject `other`, whose
    /// claim on it is `here` (module docs, "Known apart"): the two are
    /// known apart, the box is clearly more where `rec` is than where
    /// `other` is, and `other` stood where the detector had last found
    /// it, so it has not walked onto the place.
    fn its_own_beside(
        &self,
        rec: &SubjectRecord,
        mine: f64,
        (other, here): (SubjectId, f64),
        batch: &Batch,
    ) -> bool {
        rec.apart.contains(&other) && mine > here + self.clearly() && batch.stood.contains(&other)
    }

    /// True when the box `bbox` of the batch about the frame at `pts` is
    /// left for another: it is the own thing of some lost subject beside
    /// `rec`, whose claim on the box is `here` (module docs, "Known
    /// apart"). A tracking subject speaks for its box; nobody speaks for
    /// a lost one, and without this the order of the turns would decide:
    /// `rec` would take the box in its prompt's turn, before the lost
    /// one's came. Where the lost subject has no way to the box after
    /// all, phase 5 hands it to `rec` by its place.
    pub(super) fn left_for_another(
        &self,
        rec: &SubjectRecord,
        here: f64,
        (bbox, pts): (&Rect, Duration),
        batch: &Batch,
    ) -> bool {
        self.subjects.values().any(|lost| {
            let lies = Self::claim(lost, lost.evidence(bbox, pts));
            !lost.is_tracking() && self.its_own_beside(lost, lies, (rec.id(), here), batch)
        })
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

    /// Notes which subjects `batch` found apart (module docs, "Known
    /// apart"): two that it gave a box each, of one prompt (the detector
    /// keeps one thing's boxes of a prompt from coinciding) or of two
    /// prompts that overlap by less than a match asks for.
    pub(super) fn note_apart(&mut self, batch: &Batch) {
        let (alias_iou, match_iou) = (self.config.alias_iou, self.config.match_iou);
        // A later phase may have retired a subject the batch found.
        let found: Vec<(SubjectId, Rect)> = batch
            .applied
            .iter()
            .filter(|(id, _)| self.subjects.contains_key(id))
            .map(|(id, found)| (*id, *found))
            .collect();
        for (n, &(a, box_a)) in found.iter().enumerate() {
            for &(b, box_b) in &found[n + 1..] {
                let iou = box_a.iou(&box_b);
                let two = if batch.under.get(&a) == batch.under.get(&b) {
                    iou <= alias_iou
                } else {
                    iou < match_iou
                };
                if !two {
                    continue;
                }
                for (one, other) in [(a, b), (b, a)] {
                    if let Some(rec) = self.subjects.get_mut(&one) {
                        rec.apart.insert(other);
                    }
                }
            }
        }
    }
}
