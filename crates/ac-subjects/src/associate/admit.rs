//! Admission: which of the detections that continue no subject become
//! subjects, and at whose cost once the store is full.
//!
//! # The rules
//!
//! The detections left after re-identification are candidates. Each slot
//! goes to the query with the fewest subjects in play so far (ties by
//! query id), which takes its best-scoring candidate: round-robin across
//! prompts in score order, so one prompt cannot take every slot.
//!
//! At capacity a candidate needs somebody's slot:
//!
//! 1. **Eviction.** A lost subject that is not retained is retired for
//!    it: one whose slot is free, the longest lost first, or else one
//!    whose own thing the candidate may be ("A lost subject is expected
//!    back").
//! 2. **Displacement.** Without one, a candidate that is entitled to a
//!    slot *displaces* a tracking subject that is not retained (nor
//!    admitted in this batch). It is entitled when it beats a subject of
//!    its own query, by `displace_margin` over that subject's defended
//!    score, or when it is steady and another query holds two or more
//!    subjects more than its own ("Fair share"). The victim is a subject
//!    whose own thing the candidate may be, if there is one ("What may be
//!    a subject's own thing"); otherwise one it is entitled against, from
//!    the query holding the most subjects, with the lowest defended score
//!    and then the highest id.
//! 3. Otherwise the candidate is dropped, and remembered as a bystander
//!    ([`super::bystanders`]).
//!
//! # Scores are compared within one query
//!
//! A detector scores a named object several times higher than any person
//! (OWLv2: 0.6 to 0.75 against 0.15 to 0.3), so between queries the higher
//! score says nothing about which box is the better subject. When scores
//! were compared across queries, "a guitar" and "a person" sharing a full
//! store took a slot from each other on every pass: a guitar outscored a
//! person, the fair-share rule gave the slot back, and two subjects and
//! their shots were replaced once a second. Between queries only the
//! counts decide, and a fair-share displacement cannot be undone by one:
//! it leaves the victim's query holding at least as many as the
//! candidate's.
//!
//! The same holds inside one subject. A subject that answers two prompts
//! is scored by both, each on its own scale, and its newest score
//! ([`ac_core::Subject::confidence`]) is that of whichever prompt found it
//! last: on a pass where "a guitarist" misses the guitarist and "a person"
//! finds them, it is the alias's 0.2 and not the guitarist's 0.7. Held
//! against that, a subject looked weaker or stronger than it is for its
//! own query: a second guitarist scoring 0.4 took the first one's place,
//! and with the prompts the other way round a performer at 0.3 was refused
//! by a false person whose last score, 0.7, was an alias's. So a candidate
//! is compared only with scores the subject's primary query gave it
//! ([`SubjectRecord::scores`]), which a detection of an alias never
//! changes. A subject whose primary query has not scored it yet (the query
//! was an alias until the operator removed the one before it) has nothing
//! to be compared with: it is not displaced on score until that query
//! matches it, and its fair share still counts.
//!
//! # The score a subject defends
//!
//! Of those scores it is the best of the last `score_memory` that the
//! candidate must beat, not the newest ([`crate::scores`]). A detector's
//! score for a thing that does not change still dips when someone walks in
//! front of it: on a real stage a guitar on its stand scored 0.70 on most
//! passes and 0.34 on one, and on that pass the fourth guitar, a steady
//! 0.53 that had no slot, took its place, to lose it again a second later.
//!
//! # Fair share
//!
//! Slots are shared among the prompts that have things to show: a prompt
//! holding two or more subjects fewer than another may take one of that
//! prompt's slots, so that a prompt with no subject gets in when another
//! holds every slot. What it takes is the slot of a subject that is
//! there, found by every pass, so the thing it takes it for has to be
//! there too: the candidate must be *steady*, found by this look and the
//! two before it, where it stands or as it walks
//! ([`super::bystanders`], "Steady").
//!
//! One look was enough at first, and on a real stage that let things that
//! come and go cost steady ones their subjects. "A guitar" also found a
//! thin box at the edge of the picture and a small one near the floor,
//! each for a look or two at a time. "A person" held six of twelve slots
//! and "a guitar" three, so each time one of the two turned up it took
//! the slot of somebody who had not moved, held it for the few seconds a
//! subject is kept without being found, and lost it to one of the people
//! waiting: seventeen subjects made and retired in a minute, all of them
//! in two slots, on a stage where nobody moved.
//!
//! The price is paid by whoever walks onto a stage whose slots are all
//! held by other prompts' things: they get their subject with the third
//! look that finds them, two seconds after the first at one look a
//! second. A candidate of the subject's own prompt needs no such
//! patience, only the better score: someone who walks on among audience
//! heads is framed on the first look. Nor does anyone who finds room, or
//! a free slot.
//!
//! # A lost subject is expected back
//!
//! A subject is lost because nothing has seen it for a moment: someone
//! walked in front of the guitar on its stand, the detector missed the
//! microphone a few times running. For `reidentify_within` after the
//! loss the store expects its thing back, and keeps its slot for it. On a
//! stage with more of a prompt's things than slots there is always
//! something waiting, and when a lost subject's slot went to whatever was
//! waiting, being lost meant being gone: a guitar hidden for three
//! seconds by a speaker walking past lost its slot to the fourth guitar,
//! took it back by its better score when the speaker had passed, and
//! came out of it with a new number and new shots, as did the fourth
//! guitar's short-lived subject. Two subjects made and two retired for
//! one walk past a guitar.
//!
//! During that time only a candidate that may be the lost subject's own
//! thing takes the slot: its thing, come back where the gates of
//! [`super::reidentify`] do not follow it. After it, or at once when the
//! subject was never confirmed ([`crate::record`], "Confirmed"), the slot
//! is free: anyone may have it, and the prompt no longer counts it.
//!
//! # Whose slot a lost subject holds
//!
//! "In play" leaves out the lost subjects whose slots are free: such a
//! slot counted for its query sent it to the wrong prompt. Four prompts
//! shared twelve slots, three each, and "a microphone" had lost one of
//! its subjects. All four counted three, so the tie went to the first in
//! query order, "a guitar", whose fourth guitar had been waiting: it
//! evicted the lost microphone. That left guitar with four and
//! microphone with two, so in the same batch a microphone took a slot
//! back by fair share, from the weakest guitar not admitted in that
//! batch, which was a good one; and a second later that guitar's
//! detection outscored the newcomer and displaced it. One lost
//! microphone cost two subjects on guitars that never moved. With the
//! free slot left out, microphone counts two, goes first and takes its
//! own slot back, and the fourth guitar beats no one.
//!
//! # What may be a subject's own thing
//!
//! A subject whose fast tracker could not start is observed by the
//! detector alone ([`crate::store`], "Two clocks"). When a pass does not
//! find it ([`SubjectRecord::missed_at`]), nothing vouches for it until a
//! later pass does: its box may be on nothing. And a candidate of its
//! prompt and size that was not there before
//! ([`SubjectStore::may_be`]) is then most likely that subject's own
//! thing, turned up further away than it can be followed. If such a
//! candidate is entitled to a slot anyway, that subject's is the one to
//! take, before any subject the same pass has just found, whatever the
//! two scored: a microphone in a hand, the best-scoring of its prompt,
//! took the slot of the weakest stand each time it got away, or by fair
//! share that of a guitar, and left its own subject framing an empty spot
//! until that was lost.
//!
//! It is a preference among victims, never an entitlement: a candidate
//! that is entitled to nothing displaces no one, so a thing cannot take a
//! slot merely because a pass missed its holder. And it holds only for a
//! candidate that may be the subject's thing. One that stood by while the
//! subject was found where it was, or of another size, has no more to do
//! with the missed subject than with any other, and takes the slot its
//! entitlement names. A victim taken as a box on nothing leaves no
//! bystander behind: nothing says its thing is still there.
//!
//! # Slots
//!
//! Capacity and every count above are in *slots* ([`crate::store`],
//! "Capacity"): subjects the operator set aside (hidden, and neither
//! pinned nor on air) hold none, so hiding a subject frees its slot for a
//! newcomer and a prompt is not held to account for what the operator
//! hid. They still take part in the matching phases, which is what keeps
//! their entity from being admitted again.
//!
//! # Why displacement exists
//!
//! Evicting only lost subjects let a full store refuse every newcomer for
//! good: on a real stage, before anyone walks on, "a person" finds
//! audience members, photos on the projection screen and shadows, and the
//! detector keeps finding them, so they never become lost. The performer
//! who then walks on scores higher than any of them (a whole, lit body
//! against a head or a photo) and now takes the weakest one's place. The
//! margin keeps two near-equal boxes from taking turns, and the fair-share
//! rule lets a prompt with no subject in when another holds every slot.
//!
//! # Invariants
//!
//! * Admission never takes the slots in use above `max_subjects`.
//! * A retained subject (protected, pinned or hidden) is never evicted or
//!   displaced, and neither is one admitted in the same batch.
//! * A candidate is compared on score only with subjects of its own query.
//! * A confirmed subject lost for less than `reidentify_within` gives its
//!   slot only to a candidate that may be its own thing.
//! * A subject that something vouches for gives its slot only to a
//!   candidate that beats it or, steady, has a fair share against it.
//! * Deterministic: queries in sorted order, candidates best first with
//!   ties in detector order, victims by the order above.

use std::cmp::Reverse;
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use ac_core::QueryId;

use super::{Batch, Clean};
use crate::event::{RetireReason, StoreEvent};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// True when eviction may ever take `rec`: it is lost, and neither
/// retained nor an orphan.
fn evictable(rec: &SubjectRecord) -> bool {
    !rec.is_tracking() && !rec.is_retained() && !rec.orphaned
}

/// True when `rec`'s slot is free at a batch on the frame at `pts`:
/// eviction may take it for anyone. It is lost, and was never confirmed
/// or has been lost for `grace`, the time the store expects a subject
/// back (module docs).
fn free(rec: &SubjectRecord, pts: Duration, grace: Duration) -> bool {
    let overdue = rec
        .lost_since
        .is_some_and(|since| pts.saturating_sub(since) >= grace);
    evictable(rec) && (!rec.confirmed || overdue)
}

impl SubjectStore {
    /// Phase 8: admits the `fresh` detections fairly across queries, and
    /// returns those that got no subject. See the module docs.
    pub(super) fn admit(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        fresh: Vec<usize>,
        batch: &mut Batch,
    ) -> Vec<usize> {
        let mut queues: BTreeMap<&QueryId, VecDeque<usize>> = BTreeMap::new();
        for i in fresh {
            queues.entry(clean[i].query).or_default().push_back(i);
        }
        for queue in queues.values_mut() {
            // Best score first; ties keep detector order (stable sort).
            queue
                .make_contiguous()
                .sort_by(|&a, &b| clean[b].score.total_cmp(&clean[a].score));
        }
        // Subjects in play per query: a free slot is nobody's (module
        // docs, "Whose slot a lost subject holds").
        let grace = self.config.reidentify_within;
        let mut counts: BTreeMap<&QueryId, usize> = queues
            .keys()
            .map(|&q| {
                let held = |r: &&SubjectRecord| {
                    !r.is_set_aside() && !free(r, pts, grace) && r.subject.query == *q
                };
                (q, self.subjects.values().filter(held).count())
            })
            .collect();
        let mut left = Vec::new();
        loop {
            let next = queues
                .iter()
                .filter(|(_, queue)| !queue.is_empty())
                .map(|(&q, _)| q)
                .min_by_key(|&q| (counts[q], q));
            let Some(query) = next else {
                break;
            };
            let i = queues
                .get_mut(query)
                .and_then(VecDeque::pop_front)
                .expect("queue is non-empty");
            let det = &clean[i];
            if let Some(id) = self.overlapping(det, pts, batch) {
                self.alias(id, det, pts, batch);
                continue;
            }
            let exhausted = self.next_id > u64::from(u32::MAX);
            let full = self.slots_used() >= self.config.max_subjects;
            // With no id left to give, nobody is retired for nothing.
            let refused = exhausted
                || (full && !self.evict(det, pts, batch) && !self.displace(i, det, pts, batch));
            if refused {
                left.push(i);
                continue;
            }
            if self.create(i, det, pts, batch) {
                *counts.entry(query).or_default() += 1;
            }
        }
        left
    }

    /// Retires a lost subject to make room for `det`, seen on the frame
    /// at `pts`: one whose slot is free, the longest lost first, or else
    /// the longest lost of those whose own thing `det` may be; false when
    /// there is none. See the module docs, "A lost subject is expected
    /// back".
    fn evict(&mut self, det: &Clean<'_>, pts: Duration, batch: &mut Batch) -> bool {
        let grace = self.config.reidentify_within;
        let victim = self
            .subjects
            .values()
            .filter(|r| evictable(r))
            .filter_map(|r| {
                // A slot still kept for its subject goes last, and only
                // to what may be that subject's thing.
                let kept = !free(r, pts, grace);
                (!kept || self.may_be(det, r)).then_some((kept, r.lost_since, r.id()))
            })
            .min()
            .map(|(_, _, id)| id);
        match victim {
            Some(id) => {
                self.retire(id, RetireReason::Evicted, &mut batch.events);
                true
            }
            None => false,
        }
    }

    /// Retires a tracking subject to make room for `det`, number `i` of
    /// the batch seen on the frame at `pts`, when `det` is entitled to a
    /// slot; false when it is not. See the module docs.
    fn displace(&mut self, i: usize, det: &Clean<'_>, pts: Duration, batch: &mut Batch) -> bool {
        let mut counts: BTreeMap<&QueryId, usize> = BTreeMap::new();
        for r in self.subjects.values().filter(|r| !r.is_set_aside()) {
            *counts.entry(&r.subject.query).or_default() += 1;
        }
        let mine = counts.get(det.query).copied().unwrap_or(0);
        let margin = f64::from(self.config.displace_margin);
        let memory = self.config.score_memory;
        let score = f64::from(det.score);
        let open = |r: &&SubjectRecord| {
            r.is_tracking() && !r.is_retained() && !r.orphaned && !batch.created.contains(&r.id())
        };
        // Scores of different queries are on different scales, so the
        // candidate is held against what its own query gave a subject,
        // never against an alias's score.
        let outscores = |r: &SubjectRecord| {
            let defended = r.scores.defended(pts, memory);
            r.subject.query == *det.query && defended.is_some_and(|own| score >= own + margin)
        };
        // Another prompt's slot is only for a thing that has been there.
        let steady = batch.past[i].steady();
        let shares = |r: &SubjectRecord| steady && counts[&r.subject.query] > mine + 1;
        let entitled = |r: &SubjectRecord| outscores(r) || shares(r);
        if !self.subjects.values().filter(open).any(entitled) {
            return false;
        }
        let victim = self
            .subjects
            .values()
            .filter(open)
            .filter_map(|r| {
                // Nothing observes it but the detector, which did not
                // find it this time, and the candidate may be its thing.
                let its_own = r.missed_at(pts) && self.may_be(det, r);
                // A subject its own query has not scored is the last to
                // go.
                let own = r.scores.defended(pts, memory).unwrap_or(f64::INFINITY);
                let theirs = counts[&r.subject.query];
                (its_own || entitled(r)).then_some((!its_own, Reverse(theirs), own, r.id()))
            })
            // What may be its own subject first; then the query with the
            // most subjects, the lowest score, the newest.
            .min_by(|a, b| {
                (a.0, a.1)
                    .cmp(&(b.0, b.1))
                    .then(a.2.total_cmp(&b.2))
                    .then(b.3.cmp(&a.3))
            })
            .map(|(_, _, _, id)| id);
        let Some(id) = victim else {
            return false;
        };
        if !self.subjects[&id].missed_at(pts) {
            // The thing it was on is still there: known from now on as
            // something that has no subject.
            self.stand_by(id, pts);
        }
        self.retire(id, RetireReason::Displaced, &mut batch.events);
        true
    }

    /// Admits a new subject for the detection `det`, number `i` of the
    /// batch; false once ids are exhausted. A thing an earlier batch had
    /// left over has been seen twice by now, so its subject is confirmed
    /// from the start.
    fn create(&mut self, i: usize, det: &Clean<'_>, pts: Duration, batch: &mut Batch) -> bool {
        let Ok(raw) = u32::try_from(self.next_id) else {
            return false;
        };
        self.next_id += 1;
        let id = ac_core::SubjectId(raw);
        let mut rec = SubjectRecord::new(
            id,
            self.source.clone(),
            det.query.clone(),
            det.bbox,
            det.extent,
            det.score,
            pts,
        );
        rec.confirmed = batch.past[i].known;
        self.subjects.insert(id, rec);
        // It has a subject now, so it stands by no longer.
        batch.settled.push(i);
        batch.created.insert(id);
        batch.observed.insert(id);
        batch.applied.insert(id, det.bbox);
        batch
            .events
            .push(StoreEvent::Created { id, bbox: det.bbox });
        batch.events.push(StoreEvent::NeedsTrackerStart {
            id,
            bbox: det.bbox,
            pts,
        });
        true
    }
}
