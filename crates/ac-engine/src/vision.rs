//! Per-source vision state: the subject store and its fast tracker.
//!
//! [`SourceVision`] is the single owner of identity on one source. It glues
//! the two vision tiers to the [`SubjectStore`] following the store's engine
//! contract:
//!
//! * **Every new frame** advances the [`TemplateTracker`], feeds its
//!   observations to [`SubjectStore::ingest_tracks`] with the frame's PTS,
//!   and runs [`SubjectStore::tick`] at that PTS.
//! * **Every accepted detection batch** goes to
//!   [`SubjectStore::ingest_detections`] with the PTS of the frame it was
//!   computed on, and the faint boxes of its pass then to
//!   [`SubjectStore::ingest_glimpses`].
//! * **Tracker events** from the store are executed at once:
//!   `NeedsTrackerStart` seeds the tracker on the frame the box was observed
//!   on (the detection frame when it is still at hand, else the newest frame)
//!   and `NeedsTrackerStop` stops it. A detector's answer is a quarter of
//!   a second to three seconds old, so the frame it describes is not the
//!   newest one: the tracker remembers the frames it was given since (it
//!   is given every frame, also while the stage is empty) and walks the
//!   new subject through them on the next frame, so someone who kept
//!   walking while the detector worked is found where they are now, not
//!   lost where they were. The tracker runs on this thread, in
//!   step with the store, so no observation from a replaced track can arrive
//!   late. A start that fails (a flat or tiny box, for example on a dark
//!   frame during a fade) is reported back with
//!   [`SubjectStore::tracker_failed`], so the store's view of which trackers
//!   run stays true and the subject's next matching detection retries the
//!   start instead of merely re-anchoring a box nothing tracks.
//!
//! * **Detections vouch for existence.** A tracker that drifted onto
//!   background or onto another subject can keep a high confidence
//!   indefinitely, and the store would keep such a "zombie" alive. So track
//!   observations of a subject are withheld once the detector has stopped
//!   seeing it ([`SourceVision::vouched`]); the store then loses it after
//!   `lost_after` as usual (and retires it later unless it is protected or
//!   pinned). Before the first batch every observation is passed on.
//!
//!   "Stopped seeing it" is measured in the detector's own time and in its
//!   own passes. The newest batch is more than `max_undetected` newer than
//!   the subject's last detection, *and* the subject was in none of the
//!   three newest batches. The second part is what keeps a studio with a
//!   slow cadence working: three cameras taking turns on one model get a
//!   pass every few seconds each, a detector misses a performer now and
//!   then, and with time alone one missed pass would lose every subject it
//!   missed, whatever the operator did, short of editing
//!   `discovery.max_undetected_s`. Two missed passes in a row are forgiven
//!   at any cadence; the third is believed. Passes do not stretch the wait
//!   for ever: after [`MAX_STRETCH`] times `max_undetected` without a
//!   detection the subject is unvouched however few passes there were (a
//!   detector that was down for a minute has not vouched for anyone).
//!
//!   A pass that does not find a subject may still have a *faint* box
//!   of one of its prompts where the subject's box is: one that fell
//!   short of its threshold ([`ac_vision::Seen`]), or that the pass found
//!   and the store's floor refused. That pass has *glimpsed*
//!   the subject, and for this rule a glimpse is the detector's word
//!   like a detection: what counts is the later of the two
//!   ([`ac_subjects::SubjectRecord::last_vouched`]). A model's score for
//!   one thing moves from pass to pass, and a thing found at its
//!   threshold is under it as often as over it, without having left the
//!   stage each time. A glimpse does nothing else: it moves no box and
//!   starts no tracker, and a faint box where no subject stands is
//!   nothing at all (`ac_subjects::associate`, "glimpses").
//!
//!   The store keeps the slot of a lost subject for nobody when its
//!   tracker held it to the end and the detector had found it lately
//!   ([`ac_subjects::SubjectRecord::followed`]). A subject lost here is
//!   not one of those, and with the default times the store sees that
//!   by itself: `max_undetected` and `lost_after` together are longer
//!   than `reidentify_within`, the time a slot is kept.
//!
//! The store and the tracker live in different crates with their own
//! observation types; the conversions happen here, and a detection's
//! extent (whole person or object) is passed on unchanged. Time is always the
//! source's media clock, never the engine's master clock.

use std::collections::HashMap;
use std::time::Duration;

use ac_core::{IgnoredAreas, QueryId, Rect, SourceId, SubjectId};
use ac_media::VideoFrame;
use ac_subjects::{RetireReason, StoreConfig, StoreError, StoreEvent, SubjectStore};
use ac_vision::{TemplateTracker, TemplateTrackerConfig, Tracker};

/// Batches a subject may be missing from, counting the newest, while its
/// tracker is still believed: it is vouched for when one of this many
/// newest batches found it.
const VOUCHING_BATCHES: usize = 3;

/// The longest a subject is vouched for by passes alone, as a multiple of
/// `max_undetected`.
const MAX_STRETCH: u32 = 4;

/// Subjects retired, counted by the store's reason. A subject that goes
/// takes its shots with it, so when shots come and go on a stage where
/// nothing moves, these say which rule of the store was at work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetiredBy {
    /// Lost for longer than the retirement delay.
    pub expired: u64,
    /// Lost, and the slot taken for a new subject.
    pub evicted: u64,
    /// Tracking, and displaced by a newcomer entitled to the slot.
    pub displaced: u64,
    /// Seen by the one detector pass that admitted them, and not again.
    pub unconfirmed: u64,
    /// Hidden, beyond the number the store keeps set aside.
    pub hidden_overflow: u64,
    /// Their query was removed.
    pub query_removed: u64,
    /// They stood in an area that the operator marked to ignore.
    pub ignored: u64,
}

impl RetiredBy {
    /// Counts one retirement for `reason`.
    fn count(&mut self, reason: RetireReason) {
        let counter = match reason {
            RetireReason::Expired => &mut self.expired,
            RetireReason::Evicted => &mut self.evicted,
            RetireReason::Displaced => &mut self.displaced,
            RetireReason::Unconfirmed => &mut self.unconfirmed,
            RetireReason::HiddenOverflow => &mut self.hidden_overflow,
            RetireReason::QueryRemoved => &mut self.query_removed,
            RetireReason::Ignored => &mut self.ignored,
        };
        *counter += 1;
    }
}

/// Counters for one source's vision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VisionStats {
    /// Frames the tracker advanced on.
    pub frames: u64,
    /// Detection batches applied.
    pub detection_batches: u64,
    /// Subjects admitted.
    pub created: u64,
    /// Subjects retired.
    pub retired: u64,
    /// The same, by the store's reason.
    pub retired_by: RetiredBy,
    /// Tracker starts that failed (box too small or without texture).
    pub tracker_start_failures: u64,
    /// Track observations withheld because the detector stopped seeing the
    /// subject.
    pub unvouched_observations: u64,
    /// Times a pass that did not find a subject glimpsed it: had a faint
    /// box of one of its prompts, or one found under the store's floor,
    /// where it stood.
    pub glimpses: u64,
}

/// The store's form of those `detections` that are of `live_queries`.
fn of_live(
    detections: &[ac_vision::Detection],
    live_queries: &[QueryId],
) -> Vec<ac_subjects::Detection> {
    detections
        .iter()
        .filter(|d| live_queries.contains(&d.query))
        .map(|d| ac_subjects::Detection {
            query: d.query.clone(),
            bbox: d.bbox,
            score: d.score,
            extent: d.extent,
        })
        .collect()
}

/// Identity and tracking state of one source; see the module docs.
#[derive(Debug)]
pub struct SourceVision {
    /// The identity owner.
    store: SubjectStore,
    /// The fast tier.
    tracker: TemplateTracker,
    /// Latest tracker confidence per subject.
    confidence: HashMap<SubjectId, f32>,
    /// Sequence number of the newest frame applied.
    last_seq: Option<u64>,
    /// PTS of the newest applied detection batches, newest first; at most
    /// [`VOUCHING_BATCHES`], strictly decreasing.
    batches: Vec<Duration>,
    /// Longest a subject may go undetected (relative to the newest batch)
    /// while its tracker keeps it alive, whatever the cadence.
    max_undetected: Duration,
    /// Counters.
    stats: VisionStats,
}

impl SourceVision {
    /// Vision for `source` with the given tuning.
    pub fn new(
        source: SourceId,
        store: StoreConfig,
        tracker: TemplateTrackerConfig,
        max_undetected: Duration,
    ) -> Result<Self, String> {
        Ok(Self {
            store: SubjectStore::new(source, store).map_err(|e| e.to_string())?,
            tracker: TemplateTracker::new(tracker).map_err(|e| e.to_string())?,
            confidence: HashMap::new(),
            last_seq: None,
            batches: Vec::new(),
            max_undetected,
            stats: VisionStats::default(),
        })
    }

    /// True when the detector still vouches for `id`: no batch was applied
    /// yet, or the subject was detected or glimpsed within `max_undetected`
    /// of the newest batch, or one of the [`VOUCHING_BATCHES`] newest
    /// batches found or glimpsed it and that was at most [`MAX_STRETCH`]
    /// times `max_undetected` before the newest (module docs, "Detections
    /// vouch for existence").
    fn vouched(&self, id: SubjectId) -> bool {
        let (Some(&newest), Some(r)) = (self.batches.first(), self.store.record(id)) else {
            return true;
        };
        let undetected = newest.saturating_sub(r.last_vouched());
        let in_a_recent_batch = self
            .batches
            .last()
            .is_some_and(|&oldest| r.last_vouched() >= oldest);
        undetected <= self.max_undetected
            || (in_a_recent_batch && undetected <= self.max_undetected * MAX_STRETCH)
    }

    /// The subject store (read-only; changes go through this type).
    pub fn store(&self) -> &SubjectStore {
        &self.store
    }

    /// Counters.
    pub fn stats(&self) -> VisionStats {
        self.stats
    }

    /// Sequence number of the newest frame applied.
    pub fn last_seq(&self) -> Option<u64> {
        self.last_seq
    }

    /// True when `id` is believed to be where its box says: it is
    /// tracking, the detector still vouches for it, and either its
    /// tracker's newest report is one the store takes (at least its
    /// `track_min_confidence`) or no tracker runs on it and the detector's
    /// looks alone place it.
    ///
    /// This is what the shot catalog asks before it calls a shot a picture
    /// of its subject ([`crate::catalog::score`]). It is the store's own
    /// yes or no, not a degree: a report below that confidence does not
    /// move the subject's box, and one the detector no longer vouches for
    /// is not passed on at all. The box of a subject that is not sure is
    /// then where the tracker last placed it with confidence or where the
    /// detector last found it, whichever is newer: as old as the
    /// detector's last look, and not where the subject is on this frame.
    /// It does not stay so for want of a picture: the next look that
    /// finds a subject whose tracker has let go of it starts the tracker
    /// again on what the subject looks like now, wherever it is found
    /// (`ac_subjects::associate`), and from the frame that answer
    /// arrives on the subject is sure again. So someone who turns round
    /// where they stand is not believed for one look's time, not for as
    /// long as they stay there.
    ///
    /// How closely the tracker's template fits above that line says how
    /// much the subject has changed since it was last seen (someone who
    /// walks and turns fits less closely than a guitar on its stand), not
    /// how well it is placed.
    pub fn is_sure(&self, id: SubjectId) -> bool {
        let floor = self.store.config().track_min_confidence;
        self.store
            .get(id)
            .is_some_and(|s| s.state == ac_core::TrackState::Tracking)
            && self.vouched(id)
            // `>=` is false for a confidence that is no number, as in the
            // store.
            && self.confidence.get(&id).is_none_or(|&c| c >= floor)
    }

    /// Latest confidence of `id`: the tracker's, or the detection score
    /// before the tracker reported.
    pub fn confidence(&self, id: SubjectId) -> f32 {
        self.confidence.get(&id).copied().unwrap_or_else(|| {
            self.store
                .get(id)
                .map_or(0.0, |s| s.confidence.clamp(0.0, 1.0) as f32)
        })
    }

    /// Applies a new frame: tracker step, track ingestion and store tick.
    /// Frames not newer than the last one are ignored.
    pub fn on_frame(&mut self, frame: &VideoFrame) -> Vec<StoreEvent> {
        if self.last_seq.is_some_and(|s| frame.seq <= s) {
            return Vec::new();
        }
        self.last_seq = Some(frame.seq);
        self.stats.frames += 1;
        let mut observations: Vec<ac_subjects::TrackObservation> = Vec::new();
        for o in self.tracker.update(frame) {
            self.confidence.insert(o.id, o.confidence);
            if self.vouched(o.id) {
                observations.push(ac_subjects::TrackObservation {
                    id: o.id,
                    bbox: o.bbox,
                    confidence: o.confidence,
                    unsure_since: o.unsure_since,
                });
            } else {
                self.stats.unvouched_observations += 1;
            }
        }
        let mut events = self.store.ingest_tracks(frame.pts, &observations);
        events.extend(self.store.tick(frame.pts));
        self.execute(&events, &[frame]);
        events
    }

    /// Applies detections computed on `seen` (the newest frame is `newest`),
    /// keeping only those of `live_queries`.
    pub fn on_detections(
        &mut self,
        seen: &VideoFrame,
        newest: Option<&VideoFrame>,
        detections: &[ac_vision::Detection],
        live_queries: &[QueryId],
    ) -> Vec<StoreEvent> {
        let dets = of_live(detections, live_queries);
        self.stats.detection_batches += 1;
        if self.batches.first().is_none_or(|&newest| seen.pts > newest) {
            self.batches.insert(0, seen.pts);
            self.batches.truncate(VOUCHING_BATCHES);
        }
        let events = self.store.ingest_detections(seen.pts, &dets);
        let frames: Vec<&VideoFrame> = std::iter::once(seen).chain(newest).collect();
        self.execute(&events, &frames);
        events
    }

    /// Applies what a detector pass saw on `seen` (the newest frame is
    /// `newest`): its detections as [`Self::on_detections`] does, and then
    /// its `faint` boxes, each of which may speak for one subject that
    /// the pass did not find and that stands where the box is
    /// ([`SubjectStore::ingest_glimpses`]; module docs, "Detections vouch
    /// for existence"). A box that the pass found under the store's floor
    /// is no detection to the store and speaks as a faint one, so the
    /// store is asked on every pass, with or without faint boxes. Only
    /// boxes of `live_queries` count, in both lists. Returns the events
    /// of the detections: a glimpse is none.
    pub fn on_seen(
        &mut self,
        seen: &VideoFrame,
        newest: Option<&VideoFrame>,
        found: &[ac_vision::Detection],
        faint: &[ac_vision::Detection],
        live_queries: &[QueryId],
    ) -> Vec<StoreEvent> {
        let events = self.on_detections(seen, newest, found, live_queries);
        let (found, faint) = (of_live(found, live_queries), of_live(faint, live_queries));
        let glimpsed = self.store.ingest_glimpses(seen.pts, &found, &faint);
        self.stats.glimpses += glimpsed.len() as u64;
        events
    }

    /// Operator correction on the newest frame `frame`.
    pub fn reacquire(
        &mut self,
        id: SubjectId,
        bbox: Rect,
        frame: &VideoFrame,
    ) -> Result<Vec<StoreEvent>, StoreError> {
        let events = self.store.reacquire(id, bbox, frame.pts)?;
        self.execute(&events, &[frame]);
        Ok(events)
    }

    /// Removes `query` from every subject.
    pub fn remove_query(&mut self, query: &QueryId) -> Vec<StoreEvent> {
        let events = self.store.remove_query(query);
        self.execute(&events, &[]);
        events
    }

    /// Gives up the subjects that lie in `areas`, which the operator has
    /// just marked to ignore, but for those on air and those pinned
    /// ([`SubjectStore::ignore`]), and stops their trackers. Keeping the
    /// detector's boxes in those areas from this vision afterwards is its
    /// owner's part: it takes what it is handed.
    pub fn ignore(&mut self, areas: &IgnoredAreas) -> Vec<StoreEvent> {
        let events = self.store.ignore(areas);
        self.execute(&events, &[]);
        events
    }

    /// Pins or unpins a subject.
    pub fn set_pinned(&mut self, id: SubjectId, pinned: bool) -> Result<(), StoreError> {
        self.store.set_pinned(id, pinned)
    }

    /// Hides or shows a subject.
    pub fn set_hidden(&mut self, id: SubjectId, hidden: bool) -> Result<(), StoreError> {
        self.store.set_hidden(id, hidden)
    }

    /// Replaces the set of on-air subjects.
    pub fn set_protected(&mut self, ids: &std::collections::HashSet<SubjectId>) {
        self.store.set_protected(ids);
    }

    /// Executes the tracker events among `events`. `frames` are the frames
    /// at hand to seed a tracker on, preferred in order of PTS match.
    fn execute(&mut self, events: &[StoreEvent], frames: &[&VideoFrame]) {
        for event in events {
            match event {
                StoreEvent::NeedsTrackerStart { id, bbox, pts } => {
                    let frame = frames
                        .iter()
                        .find(|f| f.pts == *pts)
                        .or_else(|| frames.last());
                    let started = frame.is_some_and(|f| self.tracker.start(f, *id, *bbox).is_ok());
                    if started {
                        self.confidence.insert(*id, 1.0);
                    } else {
                        self.tracker.stop(*id);
                        self.confidence.remove(id);
                        self.store.tracker_failed(*id);
                        self.stats.tracker_start_failures += 1;
                    }
                }
                StoreEvent::NeedsTrackerStop { id } => {
                    self.tracker.stop(*id);
                    self.confidence.remove(id);
                }
                StoreEvent::Created { .. } => self.stats.created += 1,
                StoreEvent::Retired { id, reason } => {
                    self.stats.retired += 1;
                    self.stats.retired_by.count(*reason);
                    self.confidence.remove(id);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
