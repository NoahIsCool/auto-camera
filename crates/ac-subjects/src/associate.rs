//! Detection association: which detection continues which subject.
//!
//! A detection batch is every box the slow detector produced on the frame at
//! one PTS. It is processed in fixed phases, each deterministic:
//!
//! 1. **Clean.** Boxes are [sanitized](crate::observation) and detections
//!    scoring below `min_score` are dropped.
//! 2. **Primary match.** For each query (in sorted order), detections are
//!    matched to subjects whose primary query it is with the gated Hungarian
//!    method (`crate::assignment`). Each pair has two pieces of evidence
//!    ([`crate::record`]): `p`, the IoU with the subject's predicted box, and
//!    `a`, the IoU with its anchor. A pair is allowed when `max(p, a)`
//!    reaches `match_iou`, and costs `1 - (0.75 p + 0.25 a)`: motion decides,
//!    and the anchor breaks ties, so a twin whose tracker drifted onto
//!    someone loses that person to the subject whose anchor is there too.
//!    Lost subjects pay a small penalty so that, when a detection overlaps a
//!    tracking and a lost subject about equally, the tracking one keeps it.
//! 3. **Alias match.** Detections still unmatched are matched the same way to
//!    unmatched subjects that answer the query through an alias.
//! 4. **Aliasing.** A detection still unmatched that is the same entity as a
//!    subject is that subject seen through another prompt: its query becomes
//!    an alias and, if the subject was not observed yet in this batch, the
//!    detection counts as an observation of it. A box is the same entity as
//!    a subject when it covers the same extent (a whole person, or an
//!    object) and overlaps above `alias_iou` either the subject's predicted
//!    box or the box another query's detection applied to it in this same
//!    batch. The second reference matters for late results: the tracker may
//!    hold a newer, differently sized box that the detection agrees with
//!    but does not replace, and the identical boxes one pass gives one
//!    entity for several prompts must still alias. A detection of the
//!    *same* query there is a duplicate box and is dropped.
//!
//!    The extent is part of the test because two boxes can coincide
//!    without being one thing: a drum kit and its drummer, a piano and its
//!    player. The operator asked for them separately, one as an object to
//!    fill the frame and one as a person to cut at body lines. When
//!    overlap alone decided, the kit became an alias of the drummer and
//!    never had a subject of its own; and on a pass that missed the
//!    drummer, the kit's detection was applied to the drummer's subject,
//!    which jumped to the kit and turned from a person into an object. A
//!    detection of another extent is therefore never the same entity: it
//!    goes on to admission. Since aliases only form between equal extents,
//!    every query of a subject boxes the same kind of thing.
//! 5. **Shadows.** An unprotected tracking subject left unmatched while it
//!    sits above `alias_iou` on a matched subject of the same extent is
//!    probably a duplicate (its tracker drifted onto someone else). If that
//!    lasts for `lost_after` it becomes lost, conservatively, rather than
//!    continuing as a twin. A subject of another extent there is another
//!    thing, as in phase 4: the kit is not its drummer's twin on a pass
//!    that misses the kit.
//! 6. **Re-identification.** A detection still unmatched may be a subject
//!    the fast tracker lost while its entity walked on: the frozen box no
//!    longer overlaps it. It re-identifies a recently lost subject of its
//!    query that is at the same level, of comparable size and within a
//!    walk of it, and that subject recovers as if matched. The gates and
//!    their reasons are in the `reidentify` submodule.
//! 7. **Admission.** The remaining detections may create subjects. Each slot
//!    goes to the query with the fewest subjects so far (ties by query id),
//!    which takes its best-scoring candidate: round-robin across prompts in
//!    score order, so one prompt cannot take every slot. At capacity, the
//!    longest-lost subject that is not retained is evicted to make room.
//!    Without one, the candidate *displaces* a tracking subject that is not
//!    retained (nor admitted in this batch), if there is one it beats:
//!    one of a query holding two or more subjects more than the
//!    candidate's (its fair share), or one of the candidate's own query
//!    that it outscores by `displace_margin`. Among those, the victim comes
//!    from the query holding the most subjects, then has the lowest score
//!    of its own primary query, then the highest id. Otherwise the
//!    candidate is dropped.
//!
//!    Scores are compared within one query only. A detector scores a named
//!    object several times higher than any person (OWLv2: 0.6 to 0.75
//!    against 0.15 to 0.3), so between queries the higher score says
//!    nothing about which box is the better subject. When scores were
//!    compared across queries, "a guitar" and "a person" sharing a full
//!    store took a slot from each other on every pass: a guitar outscored a
//!    person, the fair-share rule gave the slot back, and two subjects and
//!    their shots were replaced once a second. Between queries only the
//!    counts decide, and a fair-share displacement cannot be undone by
//!    one: it leaves the victim's query holding at least as many as the
//!    candidate's.
//!
//!    The same holds inside one subject. A subject that answers two
//!    prompts is scored by both, each on its own scale, and its newest
//!    score ([`ac_core::Subject::confidence`]) is that of whichever
//!    prompt found it last: on a pass where "a guitarist" misses the
//!    guitarist and "a person" finds them, it is the alias's 0.2 and not
//!    the guitarist's 0.7. Held against that, a subject looked weaker or
//!    stronger than it is for its own query: a second guitarist scoring
//!    0.4 took the first one's place, and with the prompts the other way
//!    round a performer at 0.3 was refused by a false person whose last
//!    score, 0.7, was an alias's. So a candidate is compared with the
//!    score the subject's primary query gave it last
//!    ([`SubjectRecord::primary_score`]), which a detection of an alias
//!    never changes. A subject whose primary query has not scored it yet
//!    (the query was an alias until the operator removed the one before
//!    it) has nothing to be compared with: it is not displaced on score
//!    until that query matches it, and its fair share still counts.
//!
//!    Capacity and every count above are in *slots*
//!    ([`crate::store`], "Capacity"): subjects the operator set aside
//!    (hidden, and neither pinned nor on air) hold none, so hiding a
//!    subject frees its slot for a newcomer and a prompt is not held to
//!    account for what the operator hid. They still take part in phases 2
//!    to 5, which is what keeps their entity from being admitted again.
//!    Before anything else a batch retires set-aside subjects beyond their
//!    own bound, as [`SubjectStore::tick`] does.
//!
//!    Displacement exists because evicting only lost subjects let a full
//!    store refuse every newcomer for good: on a real stage, before anyone
//!    walks on, "a person" finds audience members, photos on the
//!    projection screen and shadows, and the detector keeps finding them,
//!    so they never become lost. The performer who then walks on scores
//!    higher than any of them (a whole, lit body against a head or a
//!    photo) and now takes the weakest one's place. The margin keeps two
//!    near-equal boxes from taking turns, and the fair-share rule lets a
//!    prompt with no subject in when another holds every slot.
//!
//! A matched detection is authoritative. If it overlaps the subject's current
//! box by less than `reseed_iou`, the fast tracker drifted: the box jumps to
//! the detection and the tracker is restarted there. Otherwise the detection
//! becomes the new anchor and box, unless the tracker has already reported a
//! newer box that agrees with it, which is kept because it is more recent.
//! Either way the subject takes the detection's extent (whole person or
//! object), since that is what its box now stands for; a detection older
//! than the anchor changes nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId, TrackState};

use crate::assignment::match_pairs;
use crate::event::{RetireReason, StoreEvent};
use crate::observation::{Detection, sanitize};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

mod reidentify;

/// Extra matching cost for a lost subject, in IoU units.
const LOST_PENALTY: f64 = 0.1;
/// Weight of the prediction (against the anchor) in the matching cost.
const PREDICTION_WEIGHT: f64 = 0.75;

/// A detection that passed cleaning.
#[derive(Debug, Clone)]
struct Clean<'a> {
    /// The detection's query.
    query: &'a QueryId,
    /// The sanitized box.
    bbox: Rect,
    /// What the box covers.
    extent: Extent,
    /// Detector confidence.
    score: f32,
}

/// Per-batch matching state shared by the phases.
#[derive(Debug, Default)]
struct Batch {
    /// Detections already consumed, by index into the clean list.
    used: Vec<bool>,
    /// Subjects observed in this batch.
    observed: BTreeSet<SubjectId>,
    /// The box of this batch's detection that each subject was matched,
    /// aliased, recovered or admitted with (the first one, when several
    /// detections reached it). Aliasing compares with it besides the
    /// predicted box, because a late result leaves the tracker's newer box
    /// in place.
    applied: BTreeMap<SubjectId, Rect>,
    /// Subjects admitted in this batch: never displaced by a later
    /// candidate of the same batch.
    created: BTreeSet<SubjectId>,
    /// Events in the order they happened.
    events: Vec<StoreEvent>,
}

impl SubjectStore {
    /// Associates the detections made on the frame at `pts` with subjects,
    /// re-identifying recently lost subjects and admitting new ones for
    /// detections still unmatched while there is room, after retiring
    /// set-aside subjects beyond their bound.
    ///
    /// See the [module documentation](crate::associate) for the phases.
    pub fn ingest_detections(&mut self, pts: Duration, dets: &[Detection]) -> Vec<StoreEvent> {
        let min_score = self.config.min_score;
        let clean: Vec<Clean<'_>> = dets
            .iter()
            .filter(|d| d.score >= min_score)
            .filter_map(|d| {
                Some(Clean {
                    query: &d.query,
                    bbox: sanitize(&d.bbox)?,
                    extent: d.extent,
                    score: d.score,
                })
            })
            .collect();
        let mut by_query: BTreeMap<&QueryId, Vec<usize>> = BTreeMap::new();
        for (i, d) in clean.iter().enumerate() {
            by_query.entry(d.query).or_default().push(i);
        }
        let mut batch = Batch {
            used: vec![false; clean.len()],
            ..Batch::default()
        };
        self.trim_set_aside(&mut batch.events);
        for (query, idxs) in &by_query {
            let subjects = self.candidates(&batch, |r| r.subject.query == **query);
            self.match_group(pts, &clean, idxs, &subjects, &mut batch);
        }
        for (query, idxs) in &by_query {
            let subjects = self.candidates(&batch, |r| r.aliases.contains(*query));
            self.match_group(pts, &clean, idxs, &subjects, &mut batch);
        }
        let mut fresh = Vec::new();
        for (i, det) in clean.iter().enumerate() {
            if batch.used[i] {
                continue;
            }
            if let Some(id) = self.overlapping(det, pts, &batch) {
                self.alias(id, det, pts, &mut batch);
            } else {
                fresh.push(i);
            }
        }
        self.update_shadows(pts, &mut batch);
        let fresh = self.reidentify(pts, &clean, fresh, &mut batch);
        self.admit(pts, &clean, fresh, &mut batch);
        batch.events
    }

    /// Ids of subjects not yet observed in `batch`, not orphaned, for which
    /// `wanted` holds, in id order.
    fn candidates(&self, batch: &Batch, wanted: impl Fn(&SubjectRecord) -> bool) -> Vec<SubjectId> {
        self.subjects
            .values()
            .filter(|r| !r.orphaned && !batch.observed.contains(&r.id()) && wanted(r))
            .map(SubjectRecord::id)
            .collect()
    }

    /// Optimal gated matching of the unused detections `idxs` to `subjects`.
    fn match_group(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        idxs: &[usize],
        subjects: &[SubjectId],
        batch: &mut Batch,
    ) {
        let rows: Vec<usize> = idxs.iter().copied().filter(|&i| !batch.used[i]).collect();
        let gate = self.config.match_iou;
        let pairs = match_pairs(rows.len(), subjects.len(), |r, c| {
            let rec = &self.subjects[&subjects[c]];
            let (predicted, anchor) = rec.evidence(&clean[rows[r]].bbox, pts);
            let score = PREDICTION_WEIGHT * predicted + (1.0 - PREDICTION_WEIGHT) * anchor;
            let penalty = if rec.is_tracking() { 0.0 } else { LOST_PENALTY };
            (predicted.max(anchor) >= gate).then_some(1.0 - score + penalty)
        });
        for (r, c) in pairs {
            batch.used[rows[r]] = true;
            self.observe(subjects[c], &clean[rows[r]], pts, batch);
        }
    }

    /// The non-orphan subject that `det` is the same entity as: the one of
    /// `det`'s extent overlapping its box the most above `alias_iou` (ties
    /// to the lower id).
    ///
    /// A box is the same entity as a subject when it covers the same extent
    /// and overlaps above `alias_iou` either the subject's predicted box at
    /// `pts` or the box another query's detection applied to it in this
    /// same pass (`batch.applied`): the tracker may hold a newer,
    /// differently sized box. See the module docs, phase 4.
    fn overlapping(&self, det: &Clean<'_>, pts: Duration, batch: &Batch) -> Option<SubjectId> {
        let bbox = &det.bbox;
        let mut best: Option<(f64, SubjectId)> = None;
        let same_kind = |r: &&SubjectRecord| !r.orphaned && r.subject.extent == det.extent;
        for rec in self.subjects.values().filter(same_kind) {
            let same_pass = batch.applied.get(&rec.id()).map_or(0.0, |b| bbox.iou(b));
            let iou = bbox.iou(&rec.predicted(pts)).max(same_pass);
            if iou > self.config.alias_iou && best.is_none_or(|(b, _)| iou > b) {
                best = Some((iou, rec.id()));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Phase 4: `det` is the same entity as subject `id` (see
    /// [`Self::overlapping`]).
    fn alias(&mut self, id: SubjectId, det: &Clean<'_>, pts: Duration, batch: &mut Batch) {
        let rec = self
            .subjects
            .get_mut(&id)
            .expect("overlapping returns live ids");
        if rec.answers(det.query) {
            // A second box of the same query on the same entity.
            return;
        }
        rec.aliases.insert(det.query.clone());
        batch.events.push(StoreEvent::QueriesChanged { id });
        if !batch.observed.contains(&id) {
            self.observe(id, det, pts, batch);
        }
    }

    /// Applies a detection that matched subject `id`.
    fn observe(&mut self, id: SubjectId, det: &Clean<'_>, pts: Duration, batch: &mut Batch) {
        batch.observed.insert(id);
        batch.applied.insert(id, det.bbox);
        let reseed_iou = self.config.reseed_iou;
        let rec = self.subjects.get_mut(&id).expect("matched ids are live");
        rec.subject.confidence = f64::from(det.score);
        if rec.subject.query == *det.query {
            // An alias's score is on another scale: phase 7 compares this.
            rec.primary_score = Some(f64::from(det.score));
        }
        rec.last_seen = rec.last_seen.max(pts);
        rec.last_detected = rec.last_detected.max(pts);
        rec.shadowed_since = None;
        let events = &mut batch.events;
        if !rec.is_tracking() {
            rec.reseed(det.bbox, pts);
            rec.subject.extent = det.extent;
            rec.subject.state = TrackState::Tracking;
            rec.lost_since = None;
            rec.tracker_running = true;
            events.push(StoreEvent::Recovered { id });
            events.push(StoreEvent::NeedsTrackerStart {
                id,
                bbox: det.bbox,
                pts,
            });
            return;
        }
        events.push(StoreEvent::Updated { id });
        if pts < rec.motion.anchor_pts {
            // Older than the anchor we hold (out-of-order result, or from
            // before an operator fix): it confirms the subject, nothing more.
            return;
        }
        rec.subject.extent = det.extent;
        let agrees = rec.predicted(pts).iou(&det.bbox) >= reseed_iou;
        if !agrees || !rec.tracker_running {
            rec.reseed(det.bbox, pts);
            rec.tracker_running = true;
            events.push(StoreEvent::NeedsTrackerStart {
                id,
                bbox: det.bbox,
                pts,
            });
        } else if pts >= rec.motion.box_pts {
            rec.reanchor(det.bbox, pts);
        } else {
            rec.motion.anchor = det.bbox;
            rec.motion.anchor_pts = pts;
        }
    }

    /// Phase 5: starts, continues or clears each subject's shadow timer, and
    /// demotes subjects that shadowed a matched one of their own extent for
    /// `lost_after`.
    fn update_shadows(&mut self, pts: Duration, batch: &mut Batch) {
        let alias_iou = self.config.alias_iou;
        let lost_after = self.config.lost_after;
        let observed: Vec<(Rect, Extent)> = batch
            .observed
            .iter()
            .map(|id| &self.subjects[id].subject)
            .map(|s| (s.bbox, s.extent))
            .collect();
        let mut demote = Vec::new();
        for rec in self.subjects.values_mut() {
            if batch.observed.contains(&rec.id())
                || !rec.is_tracking()
                || rec.protected
                || rec.orphaned
            {
                continue;
            }
            let here = rec.predicted(pts);
            let twin = |(b, extent): &(Rect, Extent)| {
                *extent == rec.subject.extent && b.iou(&here) > alias_iou
            };
            if observed.iter().any(twin) {
                let since = *rec.shadowed_since.get_or_insert(pts);
                if pts >= since.saturating_add(lost_after) {
                    demote.push(rec.id());
                }
            } else {
                rec.shadowed_since = None;
            }
        }
        for id in demote {
            self.lose(id, pts, &mut batch.events);
        }
    }

    /// Phase 7: admits the `fresh` detections fairly across queries.
    fn admit(&mut self, pts: Duration, clean: &[Clean<'_>], fresh: Vec<usize>, batch: &mut Batch) {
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
        let mut counts: BTreeMap<&QueryId, usize> = queues
            .keys()
            .map(|&q| {
                let held = |r: &&SubjectRecord| !r.is_set_aside() && r.subject.query == *q;
                (q, self.subjects.values().filter(held).count())
            })
            .collect();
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
            if exhausted || (full && !self.evict(batch) && !self.displace(det, batch)) {
                continue;
            }
            if self.create(det, pts, batch) {
                *counts.entry(query).or_default() += 1;
            }
        }
    }

    /// Retires the longest-lost subject that is not retained; false when
    /// there is none.
    fn evict(&mut self, batch: &mut Batch) -> bool {
        let victim = self
            .subjects
            .values()
            .filter(|r| !r.is_tracking() && !r.is_retained() && !r.orphaned)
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

    /// Retires a tracking subject that `det` beats, to make room for it;
    /// false when there is none. See the module docs, phase 7.
    fn displace(&mut self, det: &Clean<'_>, batch: &mut Batch) -> bool {
        let mut counts: BTreeMap<&QueryId, usize> = BTreeMap::new();
        for r in self.subjects.values().filter(|r| !r.is_set_aside()) {
            *counts.entry(&r.subject.query).or_default() += 1;
        }
        let mine = counts.get(det.query).copied().unwrap_or(0);
        let margin = f64::from(self.config.displace_margin);
        let score = f64::from(det.score);
        let victim = self
            .subjects
            .values()
            .filter(|r| {
                r.is_tracking()
                    && !r.is_retained()
                    && !r.orphaned
                    && !batch.created.contains(&r.id())
            })
            .filter_map(|r| {
                let theirs = counts[&r.subject.query];
                let fair_share = theirs > mine + 1;
                // Scores of different queries are on different scales, so
                // the candidate is held against what its own query gave
                // the subject, not against the subject's newest score,
                // which may be an alias's.
                let same_query = r.subject.query == *det.query;
                let outscored =
                    same_query && r.primary_score.is_some_and(|own| score >= own + margin);
                // A subject its own query has not scored is the last to go.
                let own = r.primary_score.unwrap_or(f64::INFINITY);
                (fair_share || outscored).then_some((theirs, own, r.id()))
            })
            // Most subjects, then the lowest score, then the newest.
            .min_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)).then(b.2.cmp(&a.2)))
            .map(|(_, _, id)| id);
        match victim {
            Some(id) => {
                self.retire(id, RetireReason::Displaced, &mut batch.events);
                true
            }
            None => false,
        }
    }

    /// Admits a new subject for `det`; false once ids are exhausted.
    fn create(&mut self, det: &Clean<'_>, pts: Duration, batch: &mut Batch) -> bool {
        let Ok(raw) = u32::try_from(self.next_id) else {
            return false;
        };
        self.next_id += 1;
        let id = SubjectId(raw);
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

#[cfg(test)]
mod tests;
