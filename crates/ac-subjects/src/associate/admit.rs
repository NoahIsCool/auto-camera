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
//! 1. **Eviction.** The longest-lost subject that is not retained is
//!    retired for it.
//! 2. **Displacement.** Without one, the candidate *displaces* a tracking
//!    subject that is not retained (nor admitted in this batch), if there
//!    is one it beats: one of a query holding two or more subjects more
//!    than the candidate's (its fair share), or one of the candidate's own
//!    query whose defended score it beats by `displace_margin`. Once it
//!    beats one of its own query, a subject of that query that nothing
//!    vouches for at the moment may go in its stead (below). Among all
//!    those, the victim comes from the query holding the most subjects, is
//!    one nothing vouches for if there is one, then has the lowest
//!    defended score, then the highest id.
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
//! # Whose slot a lost subject holds
//!
//! "In play" leaves out the lost subjects that eviction may take: such a
//! slot is as good as free, and counting it for its query sent it to the
//! wrong prompt. Four prompts shared twelve slots, three each, and
//! "a microphone" had lost one of its subjects. All four counted three, so
//! the tie went to the first in query order, "a guitar", whose fourth
//! guitar had been waiting: it evicted the lost microphone. That left
//! guitar with four and microphone with two, so in the same batch a
//! microphone took a slot back by fair share, from the weakest guitar not
//! admitted in that batch, which was a good one; and a second later that
//! guitar's detection outscored the newcomer and displaced it. One lost
//! microphone cost two subjects on guitars that never moved. With the
//! lost subject left out, microphone counts two, goes first and takes its
//! own slot back, and the fourth guitar beats no one.
//!
//! # A box on nothing goes first
//!
//! A subject whose fast tracker could not start is observed by the
//! detector alone ([`crate::store`], "Two clocks"). When a pass does not
//! find it ([`SubjectRecord::missed_at`]), nothing vouches for it until a
//! later pass does: its box may be on nothing. If a candidate is entitled to a slot of that subject's
//! query anyway, taking that one costs the operator least, so it goes
//! before a subject the same pass has just found, whatever the two
//! scored. That includes a subject the candidate does not outscore, as
//! long as it outscores another of the query: the candidate is then most
//! likely that subject's own thing, turned up further away than it can be
//! followed ([`super::reidentify`]), and scores what it always scored. A
//! microphone in a hand, the best-scoring of its prompt, took the slot of
//! the weakest stand that way each time it got away, and left its own
//! subject framing an empty spot until that was lost.
//!
//! It is a preference among victims, never an entitlement: a candidate
//! that beats no one displaces no one, so a thing waiting for a slot
//! cannot take one merely because a pass missed its holder. And a victim
//! chosen for it leaves no bystander behind: nothing says its thing is
//! still there.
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
//! * Deterministic: queries in sorted order, candidates best first with
//!   ties in detector order, victims by the order above.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use ac_core::QueryId;

use super::{Batch, Clean};
use crate::event::{RetireReason, StoreEvent};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// True when eviction may take `rec`: it is lost, and neither retained nor
/// an orphan.
fn evictable(rec: &SubjectRecord) -> bool {
    !rec.is_tracking() && !rec.is_retained() && !rec.orphaned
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
        // Subjects in play per query: a lost one that may be evicted holds
        // a slot that is as good as free (module docs).
        let mut counts: BTreeMap<&QueryId, usize> = queues
            .keys()
            .map(|&q| {
                let held = |r: &&SubjectRecord| {
                    !r.is_set_aside() && !evictable(r) && r.subject.query == *q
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
            if exhausted || (full && !self.evict(batch) && !self.displace(det, pts, batch)) {
                left.push(i);
                continue;
            }
            if self.create(det, pts, batch) {
                *counts.entry(query).or_default() += 1;
            }
        }
        left
    }

    /// Retires the longest-lost subject that is not retained; false when
    /// there is none.
    fn evict(&mut self, batch: &mut Batch) -> bool {
        let victim = self
            .subjects
            .values()
            .filter(|r| evictable(r))
            .min_by_key(|r| (r.lost_since, r.id()))
            .map(SubjectRecord::id);
        match victim {
            Some(id) => {
                self.retire(id, RetireReason::Evicted, &mut batch.events);
                true
            }
            None => false,
        }
    }

    /// Retires a tracking subject that `det`, seen on the frame at `pts`,
    /// beats, to make room for it; false when there is none. See the
    /// module docs.
    fn displace(&mut self, det: &Clean<'_>, pts: Duration, batch: &mut Batch) -> bool {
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
        // The candidate's claim on a slot of its own query: it beats one
        // of the subjects holding them.
        let claim = self.subjects.values().filter(open).any(outscores);
        let victim = self
            .subjects
            .values()
            .filter(open)
            .filter_map(|r| {
                let theirs = counts[&r.subject.query];
                let fair_share = theirs > mine + 1;
                // Nothing observes it but the detector, which did not find
                // it this time.
                let vouched = !r.missed_at(pts);
                // With a claim, the slot of a box on nothing is the one to
                // take, whatever that subject scored while it was seen.
                let on_nothing = claim && !vouched && r.subject.query == *det.query;
                // A subject its own query has not scored is the last to go.
                let own = r.scores.defended(pts, memory).unwrap_or(f64::INFINITY);
                (fair_share || on_nothing || outscores(r)).then_some((theirs, vouched, own, r.id()))
            })
            // Most subjects, then one nothing vouches for, then the lowest
            // score, then the newest.
            .min_by(|a, b| {
                b.0.cmp(&a.0)
                    .then(a.1.cmp(&b.1))
                    .then(a.2.total_cmp(&b.2))
                    .then(b.3.cmp(&a.3))
            })
            .map(|(_, vouched, _, id)| (id, vouched));
        let Some((id, vouched)) = victim else {
            return false;
        };
        if vouched {
            // The thing it was on is still there: known from now on as
            // something that has no subject.
            self.stand_by(id, pts);
        }
        self.retire(id, RetireReason::Displaced, &mut batch.events);
        true
    }

    /// Admits a new subject for `det`; false once ids are exhausted.
    fn create(&mut self, det: &Clean<'_>, pts: Duration, batch: &mut Batch) -> bool {
        let Ok(raw) = u32::try_from(self.next_id) else {
            return false;
        };
        self.next_id += 1;
        let id = ac_core::SubjectId(raw);
        let rec = SubjectRecord::new(
            id,
            self.source.clone(),
            det.query.clone(),
            det.bbox,
            det.extent,
            det.score,
            pts,
        );
        self.subjects.insert(id, rec);
        // It has a subject now, so it stands by no longer.
        let gate = self.config.match_iou;
        self.bystanders
            .retain(|b| b.query != *det.query || b.bbox.iou(&det.bbox) < gate);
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
