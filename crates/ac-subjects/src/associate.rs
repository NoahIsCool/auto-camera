//! Detection association: which detection continues which subject.
//!
//! A detection batch is every box the slow detector produced on the frame at
//! one PTS. It is processed in fixed phases, each deterministic:
//!
//! 1. **Clean.** Boxes are [sanitized](crate::observation) and detections
//!    scoring below `min_score` are dropped. So are those scoring above 1
//!    or not at all: a score is a probability, and a model's number that
//!    is none would otherwise take the best subject's place and could
//!    never be beaten for it.
//! 2. **Primary match.** For each query (in sorted order), detections are
//!    matched to subjects whose primary query it is with the gated Hungarian
//!    method (`crate::assignment`). Each pair has two pieces of evidence
//!    ([`crate::record`]): `p`, the IoU with the box the subject had on the
//!    batch's frame, and `a`, the IoU with its anchor. A pair is allowed
//!    when `max(p, a)` reaches `match_iou`, and costs
//!    `1 - (0.75 p + 0.25 a)`: motion decides, and the anchor breaks ties,
//!    so a twin whose tracker drifted onto
//!    someone loses that person to the subject whose anchor is there too.
//!    Lost subjects pay a small penalty so that, when a detection overlaps a
//!    tracking and a lost subject about equally, the tracking one keeps it.
//!    Three things are settled before the matching, because one prompt at
//!    a time cannot see them (the `one_thing` submodule): a box that a
//!    tracking subject is on is *spoken for*, and is offered to no subject
//!    that merely overlaps it or lies there lost; a box that is the own
//!    thing of a lost subject beside a neighbour it is *known apart* from
//!    is left for that subject; and a box that coincides with one this
//!    batch has already applied to a subject is that subject, seen under
//!    another prompt.
//! 3. **Alias match.** Detections still unmatched are matched the same way to
//!    unmatched subjects that answer the query through an alias.
//! 4. **Aliasing.** A detection still unmatched that is the same entity as a
//!    subject is that subject seen through another prompt: its query becomes
//!    an alias and, if the subject was not observed yet in this batch, the
//!    detection counts as an observation of it. A box is the same entity as
//!    a subject when it covers the same extent (a whole person, or an
//!    object) and overlaps above `alias_iou` either the box the subject had
//!    on the batch's frame or the box another query's detection applied to
//!    it in this same
//!    batch. The second reference matters for late results: the tracker may
//!    hold a newer, differently sized box that the detection agrees with
//!    but does not replace, and the identical boxes one pass gives one
//!    entity for several prompts must still alias. A detection of the
//!    *same* query there is a duplicate box and is dropped. A box that is
//!    spoken for (phase 2) is the tracking subject's that is on it: a
//!    lost subject lying at the same place is the entity it shows only
//!    where the box is open to it, as its own thing beside the speakers.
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
//!
//!    An alias holds for matching from its first box. Whether it also
//!    makes shots is counted apart ([`crate::shot_queries`]): every box
//!    of a batch that is a subject's, applied to it or dropped as a
//!    second box, tells the record which query found it in which look.
//! 5. **Places.** A detection still unmatched may be a thing the store
//!    knows, found where it is: a subject too narrow for overlap to mean
//!    anything, whose box the detector put a few pixels aside this time,
//!    or something that has stood there without a subject (phase 10).
//!    The detections are assigned to those in one step, so that a box
//!    between two neighbours goes where the batch as a whole fits best.
//!    One assigned to a subject continues it as if matched; one assigned
//!    to a bystander is that bystander, found again. A second box on a
//!    narrow thing is dropped. The `places` submodule has the rules.
//! 6. **Shadows.** An unprotected tracking subject left unmatched while
//!    its box on the batch's frame sits above `alias_iou` on a box the
//!    batch applied to a subject of the same extent is probably a
//!    duplicate (its tracker drifted onto someone else). If that
//!    lasts for `lost_after` it becomes lost, conservatively, rather than
//!    continuing as a twin. A subject of another extent there is another
//!    thing, as in phase 4: the kit is not its drummer's twin on a pass
//!    that misses the kit.
//! 7. **Re-identification.** A detection still unmatched may be a subject
//!    whose entity moved on while nothing held it: the fast tracker lost
//!    it, or this pass did not find it where it was, and it has no
//!    tracker (the entity is too small for one) or a tracker that stayed
//!    behind and reports a box with nothing in it. It re-identifies such
//!    a subject of its query that is at the same level, of comparable
//!    size and within a walk of it (within one width, when a tracker
//!    reports the subject), and that subject continues there as if
//!    matched. A detection that continues something which already stood
//!    there without a subject never does. The gates and their reasons
//!    are in the `reidentify` submodule.
//! 8. **One look is not a subject.** A subject that only its admitting
//!    look ever saw ([`crate::record`], "Confirmed"), that has no fast
//!    tracker to hold it since, and that this batch (a later one) neither
//!    matched nor re-identified, is lost at once, unless it is retained.
//!    Its only observer has just looked again and not found it: the thing
//!    moved further than the gates allow, the detector missed it, or it
//!    never was there. Its slot is free from that moment
//!    ([`admit`], "A lost subject is expected back"), so a box on nothing
//!    does not hold what the same thing needs at the place where it now
//!    is. It is not retired on the spot, as it once was: a small thing
//!    that the detector finds on every other pass was then admitted and
//!    retired with each pair of passes, a new subject every two seconds
//!    for something that never moved. Lost, it is found again by the
//!    next look at its place, under its number, and that look confirms
//!    it, unless something that waited has taken the slot meanwhile. A
//!    subject seen twice is spared all this: a real thing is missed now
//!    and then, and has `lost_after_untracked` to be found again. Only a
//!    subject that found room or a free slot is ever in this position:
//!    whatever took somebody's slot had been seen before ([`admit`], "One
//!    look takes nobody's slot").
//! 9. **Admission.** The remaining detections may create subjects, fairly
//!    across queries; at capacity one takes the slot of a lost subject, or
//!    of a tracking one that it is entitled to displace. What entitles it
//!    depends on what earlier batches made of the same thing, so each
//!    detection is first looked up in the memory of phase 10. One found
//!    where the store has twice given up a subject that never stayed
//!    found is held to more looks than any other, and comes last (the
//!    `given_up` submodule). The rules and their reasons are in the
//!    `admit` submodule.
//! 10. **Bystanders.** What is still left has no subject, and is
//!     remembered as standing where it is (the `bystanders` submodule), so
//!     that a later pass does not take it for a subject that moved there,
//!     and knows which of the latest looks found it. The memory of
//!     given-up places is brought up to date with what the batch found
//!     at them.
//!
//! Batches are also counted as *looks*. A batch about a frame newer than
//! any before is a new look; a further result about that frame is part of
//! the same look, and what only that part finds has its looks; a result
//! about an older frame, arriving late, is no look. What the phases above
//! do with a late or a further result is unchanged: it matches,
//! re-identifies and may admit. It only does not count where the rules
//! ask how often the detector has found something lately.
//!
//! Every batch is still taken for all that its pass found
//! ([`SubjectStore::ingest_detections`]): a subject without a tracker
//! that the first of two results about a frame does not show is missed
//! by it, and phase 8 may lose one that only the second would have
//! found. The engine hands over one whole answer per frame, in order.
//!
//! A pass may also have *faint* boxes, which fell short of its
//! thresholds. They are no part of a batch and go through none of these
//! phases: after the batch they may say of a subject it did not find that
//! something is still where the subject stands, and that is all they do
//! (the `glimpses` submodule, [`SubjectStore::ingest_glimpses`]). A box
//! of the batch that phase 1 drops for scoring under `min_score` says
//! the same, and no more.
//!
//! A matched detection is authoritative. If it overlaps the subject's current
//! box by less than `reseed_iou`, the fast tracker drifted: the box jumps to
//! the detection and the tracker is restarted there. Otherwise the detection
//! becomes the new anchor and box, unless the tracker has already reported a
//! newer box that agrees with it, which is kept because it is more recent.
//! Either way the subject takes the detection's extent (whole person or
//! object), since that is what its box now stands for; a detection older
//! than the anchor changes nothing.
//!
//! A tracker that has let go of its subject when the detection arrives
//! (it has been unsure of it since the last box it vouched for) is
//! restarted on the detection as well, however well the boxes agree. It
//! has said itself that its picture of the subject no longer finds it,
//! and here is the subject, on a frame the tracker remembers: started
//! there with a new picture it walks to the present through the frames
//! since, which is how a subject is followed that the detector saw a
//! second ago ([`crate::trail`]). Left alone it would stay unsure, the
//! subject would be lost a second after its last report, and the look
//! after that would start it again, on a later frame and with the
//! subject's shots frozen in between. A detection about a frame before
//! the tracker let go is as good for this as one about a later frame:
//! it says where the subject was when the tracker still had it, and the
//! new picture is followed from there past the place where the old one
//! lost it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId, TrackState};

use crate::assignment::match_pairs;
use crate::event::StoreEvent;
use crate::observation::{Detection, sanitize};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

pub mod admit;
pub mod bystanders;
pub mod given_up;
mod glimpses;
mod one_thing;
mod places;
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
    /// subject's box on the batch's frame, because a late result leaves
    /// the tracker's newer box in place; the `one_thing` submodule and the
    /// shadow rule read it as what the batch saw of each subject.
    applied: BTreeMap<SubjectId, Rect>,
    /// For each detection, by index into the clean list, the tracking
    /// subjects that speak for it, each with how much it is on the box
    /// (the `one_thing` submodule, "Spoken for"). Empty for a box nobody
    /// speaks for. Filled in before phase 2.
    spoken: Vec<Vec<(SubjectId, f64)>>,
    /// The subjects that stood, on the batch's frame, where the detector
    /// had last found them, before the batch moved any anchor (the
    /// `one_thing` submodule, "Known apart").
    stood: BTreeSet<SubjectId>,
    /// The query of the detection in `applied`, for each subject there.
    under: BTreeMap<SubjectId, QueryId>,
    /// Subjects admitted in this batch: never displaced by a later
    /// candidate of the same batch.
    created: BTreeSet<SubjectId>,
    /// Detections, by index into the clean list, that gave a thing a
    /// subject at a new place: one was admitted for it, or a subject
    /// adrift was re-identified by it. The thing stands by no longer
    /// (the `bystanders` submodule).
    settled: Vec<usize>,
    /// What the memory of bystanders says of each detection, by index
    /// into the clean list; filled in before admission.
    past: Vec<bystanders::Past>,
    /// The bystander that each detection continues at its place, by index
    /// into the clean list and into the memory as it was before
    /// admission; filled in by phase 5 (the `places` submodule).
    place: Vec<Option<usize>>,
    /// The detection that continues each bystander: `place` the other way
    /// round, by index into the memory as it was before admission.
    holder: Vec<Option<usize>>,
    /// The subjects this batch re-identified, each with the PTS of its
    /// look before: it was not where the store had it, and what was first
    /// left over since then may be its own trail (the `bystanders`
    /// submodule, "Memory").
    back: Vec<(SubjectId, Duration)>,
    /// The batch's number as a look of the detector
    /// ([`SubjectStore::look`]); `None` for a result about an older frame
    /// than the newest, which is no look.
    look: Option<u64>,
    /// Events in the order they happened.
    events: Vec<StoreEvent>,
}

impl SubjectStore {
    /// Associates the detections made on the frame at `pts` with subjects,
    /// re-identifying subjects whose entity moved on and admitting new
    /// ones for detections still unmatched while there is room, after
    /// retiring set-aside subjects beyond their bound.
    ///
    /// `dets` is everything one detector pass found, and the pass must
    /// have looked for every query that has a subject: a subject without
    /// a fast tracker that no detection of the batch continues counts as
    /// missed by it ([`SubjectRecord::missed_at`]). The store is not told
    /// which queries a pass looked for; the engine keeps the contract by
    /// asking for every live prompt on every pass.
    ///
    /// See the [module documentation](crate::associate) for the phases.
    pub fn ingest_detections(&mut self, pts: Duration, dets: &[Detection]) -> Vec<StoreEvent> {
        let min_score = self.config.min_score;
        let clean: Vec<Clean<'_>> = dets
            .iter()
            // Written so that a NaN is dropped.
            .filter(|d| d.score >= min_score && d.score <= 1.0)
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
        // A frame newer than any before is a new look; the newest frame
        // again is the same look.
        let look = match self.newest_batch {
            Some(newest) if pts < newest => None,
            Some(newest) if pts == newest => Some(self.look),
            _ => Some(self.look + 1),
        };
        let mut batch = Batch {
            used: vec![false; clean.len()],
            look,
            ..Batch::default()
        };
        self.trim_set_aside(&mut batch.events);
        // Phases 2 and 3: by primary query, then by alias.
        batch.spoken = self.spoken_for(pts, &clean);
        batch.stood = self.standing(pts);
        for by_alias in [false, true] {
            for (query, idxs) in &by_query {
                self.same_pass(pts, &clean, idxs, &mut batch);
                let subjects = self.candidates(&batch, |r| {
                    if by_alias {
                        r.aliases.contains(*query)
                    } else {
                        r.subject.query == **query
                    }
                });
                self.match_group(pts, &clean, idxs, &subjects, &mut batch);
            }
        }
        let mut fresh = Vec::new();
        for (i, det) in clean.iter().enumerate() {
            if batch.used[i] {
                continue;
            }
            if let Some(id) = self.overlapping(det, i, pts, &batch) {
                self.alias(id, det, pts, &mut batch);
            } else {
                fresh.push(i);
            }
        }
        let fresh = self.places(pts, &clean, &by_query, fresh, &mut batch);
        self.update_shadows(pts, &mut batch);
        let fresh = self.reidentify(pts, &clean, fresh, &mut batch);
        self.lose_unconfirmed(pts, &mut batch);
        batch.past = self.recall(pts, &clean, &fresh, &batch);
        self.hold_to_proof(&clean, &fresh, &mut batch);
        let left = self.admit(pts, &clean, fresh.clone(), &mut batch);
        self.remember(pts, &clean, &left, &batch);
        self.settle_given_up(pts, &clean, &fresh, &batch);
        self.note_apart(&batch);
        if let Some(look) = look {
            (self.newest_batch, self.look) = (Some(pts), look);
        }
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

    /// Optimal gated matching of the unused detections `idxs` to
    /// `subjects`. A box is offered to a subject only where it is open to
    /// it and not left for another (the `one_thing` submodule).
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
            let (rec, i) = (&self.subjects[&subjects[c]], rows[r]);
            let (predicted, anchor) = rec.evidence(&clean[i].bbox, pts);
            let score = PREDICTION_WEIGHT * predicted + (1.0 - PREDICTION_WEIGHT) * anchor;
            let penalty = if rec.is_tracking() { 0.0 } else { LOST_PENALTY };
            let here = Self::claim(rec, (predicted, anchor));
            let offered = self.open_to(rec, (predicted, anchor), i, batch)
                && !self.left_for_another(rec, here, (&clean[i].bbox, pts), batch);
            (offered && predicted.max(anchor) >= gate).then_some(1.0 - score + penalty)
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
    /// and overlaps above `alias_iou` either the box the subject had on the
    /// frame at `pts` or the box another query's detection applied to it in
    /// this same pass (`batch.applied`): the tracker may hold a newer,
    /// differently sized box. See the module docs, phase 4. A box that is
    /// spoken for is a tracking subject's, and a lost subject is that
    /// entity only where the box, `det` at index `i` of the batch, is
    /// open to it, though it lies there (the `one_thing` submodule).
    fn overlapping(
        &self,
        det: &Clean<'_>,
        i: usize,
        pts: Duration,
        batch: &Batch,
    ) -> Option<SubjectId> {
        let bbox = &det.bbox;
        let mut best: Option<(f64, SubjectId)> = None;
        let same_kind = |r: &&SubjectRecord| {
            !r.orphaned
                && r.subject.extent == det.extent
                && (r.is_tracking() || self.open_to(r, r.evidence(bbox, pts), i, batch))
        };
        for rec in self.subjects.values().filter(same_kind) {
            let same_pass = batch.applied.get(&rec.id()).map_or(0.0, |b| bbox.iou(b));
            let iou = bbox.iou(&rec.box_at(pts)).max(same_pass);
            if iou > self.config.alias_iou && best.is_none_or(|(b, _)| iou > b) {
                best = Some((iou, rec.id()));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Phase 4: `det` is the same entity as subject `id` (see
    /// [`Self::overlapping`]). Its query found the subject in this look,
    /// which the record is told also where nothing else is made of the
    /// box ([`crate::shot_queries`]).
    fn alias(&mut self, id: SubjectId, det: &Clean<'_>, pts: Duration, batch: &mut Batch) {
        let rec = self
            .subjects
            .get_mut(&id)
            .expect("overlapping returns live ids");
        // A query it answers already: a second box of the same query on
        // the same entity.
        let known = rec.answers(det.query);
        if !known {
            rec.aliases.insert(det.query.clone());
            batch.events.push(StoreEvent::QueriesChanged { id });
        }
        rec.found_under(det.query, batch.look);
        if !known && !batch.observed.contains(&id) {
            self.observe(id, det, pts, batch);
        }
    }

    /// Applies a detection that matched subject `id`.
    fn observe(&mut self, id: SubjectId, det: &Clean<'_>, pts: Duration, batch: &mut Batch) {
        batch.observed.insert(id);
        batch.applied.insert(id, det.bbox);
        batch.under.insert(id, det.query.clone());
        let reseed_iou = self.config.reseed_iou;
        let memory = self.config.score_memory;
        let rec = self.subjects.get_mut(&id).expect("matched ids are live");
        rec.subject.confidence = f64::from(det.score);
        if rec.subject.query == *det.query {
            // An alias's score is on another scale: admission compares
            // these.
            rec.scores.record(pts, f64::from(det.score), memory);
        }
        // Seen again, by a look other than the one that admitted it.
        rec.confirmed |= pts > rec.created_at;
        rec.last_seen = rec.last_seen.max(pts);
        rec.last_detected = rec.last_detected.max(pts);
        if let Some(look) = batch.look {
            rec.found_by(look);
        }
        rec.found_under(det.query, batch.look);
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
            // before an operator fix): it says the subject was there,
            // nothing more.
            return;
        }
        rec.subject.extent = det.extent;
        let agrees = rec.box_at(pts).iou(&det.bbox) >= reseed_iou;
        // A tracker that has let go is given the subject anew, wherever
        // the detection found it (module docs).
        if !agrees || !rec.tracker_running || rec.has_let_go() {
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

    /// Phase 6: starts, continues or clears each subject's shadow timer, and
    /// demotes subjects that shadowed a matched one of their own extent for
    /// `lost_after`. Both boxes are those of the frame at `pts`: the box the
    /// unmatched subject had on it, and the box the batch applied to the
    /// other.
    fn update_shadows(&mut self, pts: Duration, batch: &mut Batch) {
        let alias_iou = self.config.alias_iou;
        let lost_after = self.config.lost_after;
        // Where the batch found each subject, on the batch's own frame:
        // a tracker's newer box is somewhere else when its subject walks.
        let observed: Vec<(Rect, Extent)> = batch
            .applied
            .iter()
            .filter_map(|(id, found)| Some((*found, self.subjects.get(id)?.subject.extent)))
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
            let here = rec.box_at(pts);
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
            // Its tracker is on somebody else's thing: nothing followed it.
            self.lose(id, pts, false, &mut batch.events);
        }
    }

    /// Phase 8: the subjects that only their admitting look ever saw,
    /// that have no fast tracker, and that the batch at `pts`, a later
    /// one, did not find again are lost as of that batch. See the module
    /// docs.
    fn lose_unconfirmed(&mut self, pts: Duration, batch: &mut Batch) {
        let gone: Vec<SubjectId> = self
            .subjects
            .values()
            .filter(|r| !r.confirmed && r.missed_at(pts) && !r.is_retained() && !r.orphaned)
            .map(SubjectRecord::id)
            .collect();
        for id in gone {
            self.lose(id, pts, false, &mut batch.events);
        }
    }
}

#[cfg(test)]
mod tests;
