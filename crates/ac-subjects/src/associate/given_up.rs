//! Given-up places: where the store gave up a subject that never stayed
//! found, remembered so that what the detector finds there time and again
//! must stay found before it costs anybody another slot.
//!
//! # Theory
//!
//! A detector finds some things only now and then: a microphone half
//! hidden by a monitor, a guitar in the dark at the back, a photo on the
//! projection screen, by two looks in five. Each time the looks find such
//! a thing again it passes for a newcomer. Two looks make it known and
//! three of four make it steady ([`super::bystanders`]), and then it takes
//! the slot of a subject that every look finds: of one of its prompt that
//! it outscores, or of another prompt's by its share ([`super::admit`]).
//! Some looks later the detector has stopped finding it, its subject is
//! lost, the slot comes free, and whatever waited takes it. Six slots,
//! four guitars and two microphone stands that every look finds, and a
//! third microphone, the best-scoring, found by two looks in every
//! twelve: the third took the weaker stand's slot, the stand took the
//! fourth guitar's by share a look later, and the guitar had the third
//! microphone's slot back when that was free. Three subjects made and
//! three retired every twelve seconds, on a stage where nothing moved.
//!
//! Nothing in its detections tells such a thing from a performer who has
//! just walked on: both are a few looks old and score well. What tells
//! them apart is what the store has been through with it, and two things
//! of that count.
//!
//! *Its subject never stayed found.* A subject that [`PROOF_LOOKS`] looks
//! running have found at some time has shown that the detector finds its
//! thing ([`crate::record`], "Stayed found"). When it is lost after that,
//! and its slot goes to something that waited, it was hidden or it left:
//! the guitar that someone stood in front of for ten seconds, the singer
//! who went off by the wings. A thing found now and then rarely gets that
//! far: half the looks find it five times running once in thirty tries.
//!
//! *It happened twice at one place.* A subject that never stayed found
//! may still be a performer, one who walked on and was hidden three
//! seconds later. So the first time the store *gives* such a subject
//! *up* (evicts it from a slot that came free because nothing had found
//! it for longer than a slot is kept for anyone, `lost_after_untracked`
//! and then `reidentify_within`), it only remembers the place, once for
//! each prompt the subject answered. What the prompt finds there
//! afterwards is a newcomer like any other. When the subject which that
//! newcomer gets is given up at the place as well, again without having
//! stayed found, the place *owes*: this is a thing that comes and goes.
//!
//! What its prompt finds at a place that owes is neither known nor steady
//! until [`PROOF_LOOKS`] looks running have each found something standing
//! there. Until then it takes nobody's slot, and is offered room or a
//! free slot only after every candidate that owes nothing, so that a slot
//! which comes free goes to what waited, or to a newcomer, before it goes
//! back to the thing that let two subjects down. A subject it does get
//! is unconfirmed: unless a fast tracker holds it, the first look that
//! misses it loses it ([`super`], phase 8).
//!
//! Looks running, where *steady* settles for three of four, because here
//! the store has something against the place. A thing that half the looks
//! find has three of four once in three tries, and five running once in
//! thirty; one that nine looks in ten find has the five after seven looks
//! on average.
//!
//! The five looks pay for a slot, not for the place. The place is
//! forgotten when a batch finds a subject there that has stayed found:
//! the thing has then shown, as a subject, what its two before did not.
//! One that gives its five looks, takes a slot and lets that subject
//! down too owes again from the next look that finds it.
//!
//! # Why twice, and why only what never stayed found
//!
//! The first version held a place against its prompt after one eviction,
//! of any subject that two looks had found. On stages where nothing
//! moves it took three quarters of the retirements away. On stages where
//! a performer is hidden for six to nine seconds now and then, which is
//! any stage with two people on it, whoever came back had been given up
//! and was held to five looks running. They had a slot again after two
//! and a half looks on average where it had been one when every look
//! found them, and after nearly five when four looks in five did,
//! because each look that missed them started the five again: one such
//! return in three took longer than five looks, and a few never
//! happened before the next time they were hidden. Someone who came on
//! where another had left by the wings, and stopped there, waited as
//! long.
//!
//! With the two conditions the same stages show the waits of a store
//! without this memory, to a tenth of a look. The stages where nothing
//! moves keep four fifths of what the first version saved once every
//! such thing has had its two rounds, some minutes in, and nothing of it
//! in the first minute ([`super::admit`], "Limits").
//!
//! # What owes
//!
//! A detection of the place's prompt and extent, at the place as phase 5
//! reckons it (the `places` submodule: overlapping it by `match_iou`, or
//! beside it for two boxes a few pixels wide), that is found where it
//! stands: one that continues a bystander there, or that nothing is
//! known of.
//!
//! A candidate that walks owes nothing. A detection that carries on the
//! looks of something a walk away ([`super::bystanders`], "Steady") was
//! not found at this place before, and is not what was given up here.
//!
//! The looks are the place's, not the detection's. A look counts when it
//! finds something of the prompt standing at the place, a candidate or
//! a subject (the thing may have found room meanwhile), and a look that
//! finds neither starts the count again. So the five are given at the
//! place: someone who walked for four looks and then stops there has
//! given one, and what the memory of bystanders makes of a box found a
//! few pixels aside does not matter. A box at two places that owe, side
//! by side, owes until each of them has had its five.
//!
//! # The price
//!
//! A real thing that turns up at a place that owes, and stays there,
//! waits for the fifth look running that finds it, where it would have
//! had a slot of its prompt with its second or another prompt's with its
//! third. That takes a subject given up there twice within the time the
//! place is remembered, neither of which five looks running had found: a
//! performer hidden twice within their first seconds on stage each time,
//! or a guitar put down where a faint box came and went. Only in a store
//! that is full, with no slot free.
//!
//! How long the first seconds are is up to the detector. One that finds
//! a performer on four looks in five gives five running after ten looks
//! on average, both before they have stayed found and when they owe. On
//! the simulated stages with performers hidden for six to nine seconds
//! now and then, four returns in a thousand then took more than five
//! looks where two had, and the mean went from 1.20 looks to 1.23. With
//! nine looks in ten the mean stayed and the longest wait went from four
//! looks to seven; with more, nothing changed.
//!
//! And each thing found now and then has two rounds before it is held,
//! where the first version allowed one.
//!
//! # Memory
//!
//! A place is remembered by the eviction, from a slot that was free, of
//! a subject that looks at two frames had found ([`super::admit`];
//! [`crate::record`], "Confirmed") and that never stayed found, and by
//! nothing else. A subject displaced while it was found leaves its thing
//! standing by, and one evicted for its own thing, come back elsewhere,
//! has a subject there. A subject that one look admitted and the next
//! missed is lost at once, and its slot free ([`super`], phase 8), but
//! one look that missed it says little. When the place is remembered
//! already it owes from then on, and is the place where the second
//! subject was.
//!
//! Each batch that finds something standing at the place, a candidate or
//! a subject, keeps the memory alive. A place where nothing is found for
//! `retire_after`, as long as a lost subject or a standing bystander is
//! kept, is forgotten, and what turns up there later is new; so is one
//! where a subject that has stayed found is found. At most
//! [`MAX_GIVEN_UP`] places are kept, the ones with the oldest news going
//! first; a query's places are forgotten with the query.
//!
//! # Limits
//!
//! * The first two rounds are not prevented: a thing found now and then
//!   that has never had a subject is a newcomer, takes a slot once it is
//!   known, and costs the subject it displaces its number, and so it
//!   does once more.
//! * A thing that half the looks find does stay found now and then.
//!   Found at its place, that subject clears it, and given up later it
//!   leaves nothing behind: the thing has two rounds again.
//! * It still gets a subject when there is room or a slot is free and
//!   nothing else waits, for the looks that find it.
//! * The memory is of a place. A thing that the looks find at a new place
//!   each time, a microphone in a hand, owes nothing anywhere.
//! * A box that jumps about within a walk of where it was last found is
//!   taken for a walker, and owes nothing either.
//! * Whatever its prompt finds at a place that owes is held, not only
//!   the thing that was given up: the store cannot tell them apart ("The
//!   price"). That includes the thing of a lost subject whose slot is
//!   still kept for it ([`super::admit`], "A lost subject is expected
//!   back"): it has that slot once the five looks are given.
//! * A subject that has stayed found clears a place by being found there
//!   once, also on its way past.
//! * The proof is in looks, the rest of the store in seconds: with a
//!   detector that looks once in two seconds, five looks are ten.
//!
//! # Invariants
//!
//! * A place is remembered only by the eviction of a confirmed subject
//!   that never stayed found, from a slot that was free, and owes only
//!   once that has happened there again while it was remembered. The
//!   memory holds no slot and creates no subject.
//! * A candidate that owes is neither known nor steady: it takes no slot
//!   that is somebody's, and is admitted only after every candidate of
//!   the batch that owes nothing. Its subject is unconfirmed.
//! * Only a look counts toward the five: a result about an older frame
//!   neither adds one nor starts the count again, and what it finds at a
//!   place that owes, owes.
//! * A candidate that walks owes nothing, counts for no look, and does
//!   not keep a memory alive.
//! * After a batch the memory holds at most [`MAX_GIVEN_UP`] places, none
//!   that had no news for longer than `retire_after`, and no two of one
//!   query and extent at one place as given up.
//! * Deterministic: places in the order given up, the primary query's
//!   before the aliases'.

use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId};

use super::places::same_place;
use super::{Batch, Clean};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// Looks running that must find a subject before it has stayed found
/// ([`crate::record`]), and something at a place that owes before what
/// is found there may take somebody's slot (module docs, "Theory").
pub const PROOF_LOOKS: u32 = 5;

/// The most given-up places one store remembers.
pub const MAX_GIVEN_UP: usize = 64;

/// A place where a subject that never stayed found was given up; see the
/// module docs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GivenUp {
    /// A query the subject answered.
    pub(crate) query: QueryId,
    /// Where the subject last was.
    pub(crate) bbox: Rect,
    /// What its box covered.
    pub(crate) extent: Extent,
    /// PTS of the batch that gave the subject up or, since then, of the
    /// newest that found something standing here.
    pub(crate) at: Duration,
    /// A subject was given up here before, while the place was
    /// remembered: what is found here owes.
    pub(crate) owes: bool,
    /// The number of the newest look that found something standing here
    /// ([`SubjectStore::look`]); zero while none has.
    pub(crate) look: u64,
    /// Looks running, up to that one, that found something standing here.
    pub(crate) running: u32,
}

impl GivenUp {
    /// True when a box `bbox` covering `extent`, found by `query`, is at
    /// this place for this place's query.
    pub(super) fn holds(&self, query: &QueryId, bbox: &Rect, extent: Extent, gate: f64) -> bool {
        self.query == *query
            && self.extent == extent
            && same_place(&self.bbox, bbox, gate).is_some()
    }

    /// [`Self::holds`] for the detection `det`.
    fn finds(&self, det: &Clean<'_>, gate: f64) -> bool {
        self.holds(det.query, &det.bbox, det.extent, gate)
    }

    /// True when the subject `rec`, found at `bbox`, is at this place for
    /// this place's query: [`Self::holds`] for a query it answers.
    fn finds_subject(&self, rec: &SubjectRecord, bbox: &Rect, gate: f64) -> bool {
        rec.answers(&self.query) && self.holds(&self.query, bbox, rec.subject.extent, gate)
    }

    /// The looks running that will have found something standing here
    /// once the look numbered `look` has: one more than before when the
    /// look before it did, the same for a further result of one look.
    pub(super) fn running_with(&self, look: u64) -> u32 {
        if look == self.look {
            self.running
        } else if look == self.look + 1 {
            self.running.saturating_add(1)
        } else {
            1
        }
    }
}

impl SubjectStore {
    /// The subject `id` is about to be evicted by the batch at `pts` from
    /// a slot that was free: if more than one look had found it and it
    /// never stayed found, its place is remembered, for every query it
    /// answers. A place remembered already owes from now on, and is
    /// where this subject was.
    pub(super) fn give_up(&mut self, id: SubjectId, pts: Duration) {
        // One look that missed a subject seen once says little, and a
        // subject that stayed found has shown that its thing is found.
        let faint = |r: &&SubjectRecord| r.confirmed && !r.stayed_found();
        let Some(rec) = self.subjects.get(&id).filter(faint) else {
            return;
        };
        let gate = self.config.match_iou;
        let (bbox, extent) = (rec.subject.bbox, rec.subject.extent);
        for query in rec.queries() {
            let before = self.given_up.len();
            self.given_up
                .retain(|g| !g.holds(query, &bbox, extent, gate));
            self.given_up.push(GivenUp {
                query: query.clone(),
                bbox,
                extent,
                at: pts,
                owes: self.given_up.len() < before,
                look: 0,
                running: 0,
            });
        }
    }

    /// Before admission: holds each of the `fresh` detections that is
    /// found where it stands, at a place that owes, to the looks still
    /// owed there (module docs, "What owes"). `batch.past` is what the
    /// memory of bystanders says of them.
    pub(super) fn hold_to_proof(&self, clean: &[Clean<'_>], fresh: &[usize], batch: &mut Batch) {
        let gate = self.config.match_iou;
        // A result about an older frame is no look, and pays nothing.
        let paid = |g: &GivenUp| {
            batch
                .look
                .is_some_and(|look| g.running_with(look) >= PROOF_LOOKS)
        };
        let owed = |i: usize| {
            let here = |g: &&GivenUp| g.owes && g.finds(&clean[i], gate);
            self.given_up.iter().filter(here).any(|g| !paid(g))
        };
        let owing: Vec<usize> = fresh
            .iter()
            .copied()
            .filter(|&i| !batch.past[i].walked() && owed(i))
            .collect();
        for i in owing {
            batch.past[i].owes = true;
        }
    }

    /// After admission: brings the given-up places up to date with the
    /// batch at `pts`, whose detections left for admission were `fresh`.
    ///
    /// A place where the batch found a subject that has stayed found is
    /// forgotten. One where it found something standing, a candidate or
    /// a subject, has news as of `pts`, and one look more running if the
    /// batch is a look; one without news for `retire_after` is forgotten.
    /// Then, beyond [`MAX_GIVEN_UP`], the places with the oldest news go,
    /// and of those the ones given up first.
    pub(super) fn settle_given_up(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        fresh: &[usize],
        batch: &Batch,
    ) {
        let gate = self.config.match_iou;
        let memory = self.config.retire_after;
        // The subjects the batch found, each where its detection was.
        let found: Vec<(&SubjectRecord, &Rect)> = batch
            .applied
            .iter()
            .filter_map(|(id, bbox)| Some((self.subjects.get(id)?, bbox)))
            .collect();
        self.given_up.retain_mut(|g| {
            let subjects = || {
                found
                    .iter()
                    .filter(|(rec, bbox)| g.finds_subject(rec, bbox, gate))
            };
            if subjects().any(|(rec, _)| rec.stayed_found()) {
                return false;
            }
            let candidate = |&i: &usize| !batch.past[i].walked() && g.finds(&clean[i], gate);
            if subjects().next().is_none() && !fresh.iter().any(candidate) {
                return g.at.saturating_add(memory) >= pts;
            }
            g.at = g.at.max(pts);
            if let Some(look) = batch.look {
                (g.running, g.look) = (g.running_with(look), look);
            }
            true
        });
        while self.given_up.len() > MAX_GIVEN_UP {
            let oldest = self
                .given_up
                .iter()
                .enumerate()
                .min_by_key(|&(at, g)| (g.at, at))
                .map(|(at, _)| at)
                .expect("the memory is not empty");
            self.given_up.remove(oldest);
        }
    }
}
