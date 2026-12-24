//! The per-source subject store: one owner for every identity on a source.
//!
//! # Lifecycle
//!
//! ```text
//!            detection (unmatched, capacity)          confident observation
//!   (none) ──────────────────────────────► Tracking ◄──────────────────────┐
//!                                            │  no confident observation    │
//!                                            │  for `lost_after`            │ matching detection
//!                                            ▼                              │ or reacquire
//!                                           Lost ───────────────────────────┘
//!                                            │  lost for `retire_after`, or evicted
//!                                            ▼  at capacity (only if not retained)
//!                                         Retired (id never reused)
//! ```
//!
//! A detection matches a lost subject when it overlaps the box the subject
//! was lost at, or, for `reidentify_within` after the loss, when it lies
//! within a walk of that box ([`crate::associate`], re-identification).
//!
//! At capacity, with no lost subject to evict, an unretained tracking
//! subject can also be retired directly, displaced by a newcomer that beats
//! it ([`crate::associate::admit`]). A subject the operator set aside
//! leaves by neither road; only the bound on set-aside subjects retires it
//! (below). A lost subject keeps its slot for `reidentify_within`: that
//! long the store expects its entity back, and gives the slot to nobody
//! if the subject was followed until then ([`crate::record`],
//! "Followed"), and otherwise only to what may be that entity
//! ([`crate::associate::admit`]). And a subject
//! that only the look that admitted it ever saw is not kept waiting for:
//! with no fast tracker, it is lost by the first look that does not find
//! it ([`crate::associate`], phase 8); lost, its slot is free at once, and
//! it is retired after `reidentify_within` instead of `retire_after`
//! ([`RetireReason::Unconfirmed`]). When a free slot does go to something
//! that waited, and the subject evicted for it had never stayed found
//! for five looks running, its place is remembered as given up. Where
//! that happens twice, what the prompt finds standing there takes
//! nobody's slot until five looks running have found something there
//! ([`crate::associate::given_up`]).
//!
//! Time is the source's media clock: every call takes the PTS of the frame
//! its inputs were computed on, and [`SubjectStore::tick`] applies the
//! time-based transitions. Nothing reads a wall clock, so a recorded stream of
//! calls replays to the same events.
//!
//! # Two clocks
//!
//! What observes a subject decides how long it may go unobserved. A running
//! fast tracker reports on every frame, so a second of silence
//! (`lost_after`) means it lost its target. A subject whose tracker could
//! not be started (a microphone stand, a small prop or a distant person is
//! a few pixels wide at the tracker's working size) is observed only by the
//! detector, about once a second and late by the detector's latency. Held
//! to `lost_after` it was lost for that latency on every pass and recovered
//! by the next result, so its shots dropped out once a second. Such a
//! subject is measured against `lost_after_untracked` instead, which spans
//! a few detector passes. When a pass does not find it where it was but
//! finds its kind near by, it moves there
//! ([`crate::associate`], re-identification): nothing else follows it.
//!
//! A tracker that reports is believed about where its subject is, but
//! not against the detector. It follows a patch of the picture, and
//! stays as sure of itself when the entity has left that patch. So a
//! pass that finds nothing in the tracker's box and the subject's kind
//! within a box width of it moves the subject there, and restarts the
//! tracker on it (re-identification, "A tracker that stayed behind").
//!
//! Nor is it believed against what a person can do. Someone walks three
//! box widths a second (the walk of re-identification), so a whole
//! person's box overlaps the box they had a moment before. A report
//! that is clear of the subject's box, and further from it than twice
//! that walk covers in the time between the two, is a *leap*: the
//! tracker has let go of the person and taken hold of something that
//! looks like them. On a real stage that was a guitar on a stand beside
//! the speaker, and behind every new number the speaker got in ten
//! minutes. The store does not follow a leap. The report is refused, the
//! tracker is stopped, and the subject stays where it was last believed,
//! observed by the detector alone ([`SubjectRecord::is_untracked`]): the
//! next look finds the person by overlap, or by the walk since the leap,
//! and restarts the tracker on them. Things are exempt. What a hand holds
//! moves as fast as the hand, and a small box may be clear of itself
//! from one frame to the next.
//!
//! # Capacity
//!
//! [`StoreConfig::max_subjects`] is the number of *slots*: subjects the
//! operator works with. Every subject holds one, except those *set aside*
//! ([`SubjectRecord::is_set_aside`]: hidden, and neither pinned nor on air).
//! A hidden subject is kept, and still tracked, for one reason: while the
//! store knows it, its entity is not admitted again as a new visible subject.
//! It must therefore not cost a slot. When it did, an operator who hid eight
//! audience heads and photos on the projection screen had filled the store
//! with subjects that nothing may evict, and nobody who then walked on stage
//! was ever admitted.
//!
//! That reason holds only while the entity is in the picture. A hidden
//! subject that is *lost* is a frozen box where a stagehand or a sound-check
//! musician once stood, and overlap matching would hand it whoever is next
//! detected there: a performer recovered as a hidden subject gets no shots
//! at all, and the operator sees nobody found. So a set-aside subject that
//! has been lost for `retire_after` expires like any visible one. If its
//! entity does come back later it is admitted as a new visible subject, to
//! be hidden again, which costs a click instead of a performer.
//!
//! Set-aside subjects are bounded on their own, by the same number, so that
//! memory and the fast tracker's work stay bounded however much is hidden.
//! When more than `max_subjects` are set aside, [`SubjectStore::tick`] and
//! the next detection batch retire the excess
//! ([`RetireReason::HiddenOverflow`]): lost ones first, the longest lost
//! first (their entity left, or the detector stopped finding it), then the
//! oldest. If the entity of a subject retired this way is still in the
//! picture, the detector finds it again and it comes back as a new visible
//! subject, to be hidden again; that is the price of the bound, and it is
//! paid only after the operator has hidden more than a full store.
//!
//! # Invariants
//!
//! * Ids come from a counter that only moves forward: they are unique for the
//!   life of the store and never reused, and display order (ascending id) is
//!   admission order, so a subject's number never changes.
//! * Admission never takes the number of slots in use above
//!   [`StoreConfig::max_subjects`]. Only the operator can: showing, pinning
//!   or putting on air a set-aside subject gives it a slot whatever the
//!   count. Nobody is retired for that; while the slots are full or over,
//!   nothing is admitted without an eviction or a displacement.
//! * After every [`SubjectStore::tick`] and every detection batch, at most
//!   `max_subjects` subjects are set aside.
//! * So at most twice `max_subjects` subjects are ever live (32 at the hard
//!   cap): the live count only grows by an admission, which needs a free
//!   slot and happens in a batch that trimmed the set-aside subjects first.
//! * Eviction and displacement never touch a *retained* subject: protected
//!   (on program or preview), pinned or hidden. Expiry never touches a
//!   protected or pinned one; a hidden subject that is neither expires once
//!   it has been lost for `retire_after` ("Capacity"). Protected subjects
//!   are never retired at all while protected, and never demoted as
//!   duplicates. Pinned subjects are retired only by the operator removing
//!   their query.
//! * The fast tracker of a subject runs only while the subject is tracking,
//!   and the start/stop events say so. It runs whenever the subject is
//!   tracking, except after a start the engine reported as failed
//!   ([`SubjectStore::tracker_failed`]): the subject then follows its
//!   detections alone until the next matching detection retries the start,
//!   and is lost only after `lost_after_untracked` without one.
//! * Fast-track observations never create or revive a subject; only
//!   detections and operator reacquires do.
//!
//! Association of detections lives in [`crate::associate`].

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, Subject, SubjectId, TrackState};

use crate::associate::bystanders::Bystander;
use crate::associate::given_up::GivenUp;
use crate::config::StoreConfig;
use crate::event::{RetireReason, StoreError, StoreEvent};
use crate::observation::{TrackObservation, sanitize};
use crate::record::SubjectRecord;

/// Stable identities for the subjects of one source.
#[derive(Debug, Clone)]
pub struct SubjectStore {
    /// Source every subject belongs to.
    pub(crate) source: SourceId,
    /// Validated tuning.
    pub(crate) config: StoreConfig,
    /// Live subjects in display (id) order.
    pub(crate) subjects: BTreeMap<SubjectId, SubjectRecord>,
    /// Next id to hand out; ids above `u32::MAX` are exhausted.
    pub(crate) next_id: u64,
    /// What the detector keeps finding that has no subject
    /// ([`crate::associate::bystanders`]), in the order first left over.
    pub(crate) bystanders: Vec<Bystander>,
    /// The places where a subject was given up
    /// ([`crate::associate::given_up`]), in the order given up.
    pub(crate) given_up: Vec<GivenUp>,
    /// PTS of the newest detection batch applied so far.
    pub(crate) newest_batch: Option<Duration>,
    /// How many looks the detector has taken: batches on a frame newer
    /// than any before. The newest look has this number.
    pub(crate) look: u64,
}

impl SubjectStore {
    /// An empty store for `source`, after validating `config`.
    pub fn new(source: SourceId, config: StoreConfig) -> Result<Self, StoreError> {
        config.validate()?;
        Ok(Self {
            source,
            config,
            subjects: BTreeMap::new(),
            next_id: 1,
            bystanders: Vec::new(),
            given_up: Vec::new(),
            newest_batch: None,
            look: 0,
        })
    }

    /// The source this store tracks.
    pub fn source(&self) -> &SourceId {
        &self.source
    }

    /// The store's tuning.
    pub fn config(&self) -> &StoreConfig {
        &self.config
    }

    /// Number of live subjects, those set aside included.
    pub fn len(&self) -> usize {
        self.subjects.len()
    }

    /// Number of slots in use: live subjects that are not set aside. See
    /// the module docs, "Capacity".
    pub fn slots_used(&self) -> usize {
        self.subjects.values().filter(|r| !r.is_set_aside()).count()
    }

    /// True when no subject is live.
    pub fn is_empty(&self) -> bool {
        self.subjects.is_empty()
    }

    /// Every live subject in display order (ascending id), hidden ones
    /// included.
    pub fn subjects(&self) -> impl Iterator<Item = &Subject> {
        self.subjects.values().map(|r| &r.subject)
    }

    /// Every live subject's full record in display order.
    pub fn records(&self) -> impl Iterator<Item = &SubjectRecord> {
        self.subjects.values()
    }

    /// The records the operator has not hidden, in display order.
    pub fn visible(&self) -> impl Iterator<Item = &SubjectRecord> {
        self.subjects.values().filter(|r| !r.hidden)
    }

    /// The subject with `id`, if live.
    pub fn get(&self, id: SubjectId) -> Option<&Subject> {
        self.subjects.get(&id).map(|r| &r.subject)
    }

    /// The full record of the subject with `id`, if live.
    pub fn record(&self, id: SubjectId) -> Option<&SubjectRecord> {
        self.subjects.get(&id)
    }

    /// Applies fast-tracker observations made on the frame at `pts`.
    ///
    /// An observation moves its subject's box when the subject is tracking,
    /// its tracker is running, the box is valid, the confidence reaches
    /// `track_min_confidence` and `pts` is not older than the subject's
    /// current box. Anything else is ignored: tracks never create or revive a
    /// subject. Emits one [`StoreEvent::Updated`] per moved subject. A
    /// report that is a leap ([`SubjectRecord::leaps_to`]) moves nothing:
    /// the subject's tracker counts as not running from then on, and one
    /// [`StoreEvent::NeedsTrackerStop`] asks the engine to stop it.
    pub fn ingest_tracks(&mut self, pts: Duration, obs: &[TrackObservation]) -> Vec<StoreEvent> {
        let mut events = Vec::new();
        let min = self.config.track_min_confidence;
        for ob in obs {
            // `>=` is false for NaN, so a NaN confidence is rejected too.
            let confident = ob.confidence >= min;
            let (Some(bbox), true) = (sanitize(&ob.bbox), confident) else {
                continue;
            };
            let Some(rec) = self.subjects.get_mut(&ob.id) else {
                continue;
            };
            if !rec.is_tracking() || !rec.tracker_running || pts < rec.motion.box_pts {
                continue;
            }
            if rec.leaps_to(&bbox, pts) {
                // The tracker has let go of the person and holds something
                // else: it is believed no longer (module docs, "Two clocks").
                rec.tracker_running = false;
                events.push(StoreEvent::NeedsTrackerStop { id: ob.id });
                continue;
            }
            rec.move_to(bbox, pts);
            rec.last_seen = rec.last_seen.max(pts);
            let updated = StoreEvent::Updated { id: ob.id };
            if !events.contains(&updated) {
                events.push(updated);
            }
        }
        events
    }

    /// Applies the time-based transitions due at `pts`; call once per frame.
    ///
    /// * A tracking subject with no confident observation for `lost_after`
    ///   becomes lost (as of `last_seen + lost_after`) and its tracker stops.
    ///   One whose tracker is not running has `lost_after_untracked` instead
    ///   (module docs, "Two clocks"). The first was *followed* if the
    ///   detector had found it within `reidentify_within` before
    ///   ([`SubjectRecord::followed`]).
    /// * A lost subject that is not retained is retired once it has been lost
    ///   for `retire_after`; one that was never confirmed, already after
    ///   `reidentify_within`, if that is shorter
    ///   ([`RetireReason::Unconfirmed`]).
    /// * An orphan (its query was removed while it was on air) is retired as
    ///   soon as it is no longer protected.
    /// * Set-aside subjects beyond `max_subjects` are retired (module docs,
    ///   "Capacity").
    pub fn tick(&mut self, pts: Duration) -> Vec<StoreEvent> {
        let mut events = Vec::new();
        let ids: Vec<SubjectId> = self.subjects.keys().copied().collect();
        for id in ids {
            let rec = &self.subjects[&id];
            if rec.orphaned && !rec.protected {
                self.retire(id, RetireReason::QueryRemoved, &mut events);
                continue;
            }
            let window = if rec.tracker_running {
                self.config.lost_after
            } else {
                self.config.lost_after_untracked
            };
            let lost_at = rec.last_seen.saturating_add(window);
            if rec.is_tracking() && pts >= lost_at {
                // A tracker's silence says where the subject was only
                // while the detector backed the tracker.
                let backed =
                    lost_at.saturating_sub(rec.last_detected) <= self.config.reidentify_within;
                let followed = rec.tracker_running && backed;
                self.lose(id, lost_at, followed, &mut events);
            }
            let rec = &self.subjects[&id];
            // A hidden subject is spared eviction, not expiry: lost for this
            // long, its entity has left (module docs, "Capacity").
            let kept = rec.protected || rec.subject.pinned;
            // One look, and nothing since: there is less to wait for.
            let (wait, reason) = if rec.confirmed {
                (self.config.retire_after, RetireReason::Expired)
            } else {
                let wait = self.config.reidentify_within.min(self.config.retire_after);
                (wait, RetireReason::Unconfirmed)
            };
            if let Some(since) = rec.lost_since
                && !kept
                && pts >= since.saturating_add(wait)
            {
                self.retire(id, reason, &mut events);
            }
        }
        self.trim_set_aside(&mut events);
        events
    }

    /// Pins or unpins a subject. A pinned subject is never retired
    /// automatically, and pinning confirms it: the operator has taken it
    /// up, so it needs no second look ([`crate::record`], "Confirmed").
    pub fn set_pinned(&mut self, id: SubjectId, pinned: bool) -> Result<(), StoreError> {
        let rec = self.record_mut(id)?;
        rec.subject.pinned = pinned;
        rec.confirmed |= pinned;
        Ok(())
    }

    /// Hides or shows a subject. A hidden subject stays tracked (so the same
    /// entity is not re-admitted as a new subject), is never evicted or
    /// displaced and, unless it is pinned or on air, gives up its slot and
    /// expires once its entity has been gone for `retire_after` (module
    /// docs, "Capacity").
    /// Hiding one more than the store keeps aside retires another hidden
    /// subject at the next [`Self::tick`] or detection batch, which report
    /// it; showing a subject never retires anyone. Hiding confirms the
    /// subject ([`crate::record`], "Confirmed"): what the operator hid
    /// is to stay hidden for as long as any subject is kept.
    pub fn set_hidden(&mut self, id: SubjectId, hidden: bool) -> Result<(), StoreError> {
        let rec = self.record_mut(id)?;
        rec.hidden = hidden;
        rec.confirmed |= hidden;
        Ok(())
    }

    /// Replaces the protected set with the subjects the switcher has on
    /// program or preview. Ids that are not live are ignored.
    pub fn set_protected(&mut self, ids: &HashSet<SubjectId>) {
        for (id, rec) in &mut self.subjects {
            rec.protected = ids.contains(id);
        }
    }

    /// Operator correction: the subject `id` is at `bbox` on the frame at
    /// `pts`.
    ///
    /// The subject keeps its id and becomes tracking at `bbox` (a fresh anchor
    /// with no velocity), and its tracker is restarted there. Any other
    /// unprotected tracking subject of the same extent sitting on `bbox`
    /// above `alias_iou` was a duplicate of this entity and becomes lost. A
    /// subject of another extent there is another thing (the drum kit
    /// behind its drummer) and is left alone.
    pub fn reacquire(
        &mut self,
        id: SubjectId,
        bbox: Rect,
        pts: Duration,
    ) -> Result<Vec<StoreEvent>, StoreError> {
        let clean = sanitize(&bbox).ok_or(StoreError::InvalidBox(bbox))?;
        let rec = self.record_mut(id)?;
        let mut events = Vec::new();
        let was_lost = !rec.is_tracking();
        rec.reseed(clean, pts);
        rec.subject.state = TrackState::Tracking;
        rec.lost_since = None;
        rec.shadowed_since = None;
        rec.last_seen = rec.last_seen.max(pts);
        rec.tracker_running = true;
        // The operator says it is there: no later pass need confirm it.
        rec.confirmed = true;
        events.push(if was_lost {
            StoreEvent::Recovered { id }
        } else {
            StoreEvent::Updated { id }
        });
        events.push(StoreEvent::NeedsTrackerStart {
            id,
            bbox: clean,
            pts,
        });
        let extent = rec.subject.extent;
        let alias_iou = self.config.alias_iou;
        let duplicates: Vec<SubjectId> = self
            .subjects
            .values()
            .filter(|r| r.id() != id && r.is_tracking() && !r.protected)
            .filter(|r| r.subject.extent == extent)
            .filter(|r| r.box_at(pts).iou(&clean) > alias_iou)
            .map(SubjectRecord::id)
            .collect();
        for dup in duplicates {
            // Lost by the operator's word, not by a tracker's silence.
            self.lose(dup, pts, false, &mut events);
        }
        Ok(events)
    }

    /// The operator removed `query`.
    ///
    /// The query is dropped from every alias list. A subject whose primary
    /// query it was is promoted to its first alias when it has one, kept as an
    /// orphan while it is protected, and retired otherwise (pinned and hidden
    /// subjects included: this is an operator action, not automatic). A
    /// promoted subject has no score of its new primary query until that
    /// query matches it ([`SubjectRecord::primary_score`]): the scores it
    /// held were the removed query's. What the query found without giving
    /// it a subject is forgotten with it, and so are the places where a
    /// subject of it was given up.
    pub fn remove_query(&mut self, query: &QueryId) -> Vec<StoreEvent> {
        self.bystanders.retain(|b| b.query != *query);
        self.given_up.retain(|g| g.query != *query);
        let mut events = Vec::new();
        let ids: Vec<SubjectId> = self.subjects.keys().copied().collect();
        for id in ids {
            let Some(rec) = self.subjects.get_mut(&id) else {
                continue;
            };
            let mut changed = rec.aliases.remove(query);
            if rec.subject.query == *query && !rec.orphaned {
                if let Some(first) = rec.aliases.pop_first() {
                    rec.subject.query = first;
                    rec.scores.clear();
                    changed = true;
                } else if rec.protected {
                    rec.orphaned = true;
                } else {
                    self.retire(id, RetireReason::QueryRemoved, &mut events);
                    continue;
                }
            }
            if changed {
                events.push(StoreEvent::QueriesChanged { id });
            }
        }
        events
    }

    /// The engine could not start the tracker that a
    /// [`StoreEvent::NeedsTrackerStart`] for `id` asked for: the box was too
    /// small or had no texture, or no frame was at hand.
    ///
    /// The subject stays as it is (tracking, on its detections), but its
    /// tracker counts as not running, so its track observations are ignored
    /// and the next detection that matches it asks for a start again
    /// ([`crate::associate`] restarts a subject whose tracker is not
    /// running). Without this, an agreeing detection would only re-anchor
    /// the box and the tracker would never be retried. Until then
    /// [`Self::tick`] gives the subject `lost_after_untracked` rather than
    /// `lost_after` to be detected again. Unknown ids are ignored; no event
    /// is emitted, since nothing runs that could be stopped.
    pub fn tracker_failed(&mut self, id: SubjectId) {
        if let Some(rec) = self.subjects.get_mut(&id) {
            rec.tracker_running = false;
        }
    }

    /// The live record `id`, mutably, or [`StoreError::UnknownSubject`].
    fn record_mut(&mut self, id: SubjectId) -> Result<&mut SubjectRecord, StoreError> {
        self.subjects
            .get_mut(&id)
            .ok_or(StoreError::UnknownSubject(id))
    }

    /// Retires set-aside subjects until at most `max_subjects` are left:
    /// lost ones first, the longest lost first, then the oldest (lowest id).
    /// See the module docs, "Capacity".
    pub(crate) fn trim_set_aside(&mut self, events: &mut Vec<StoreEvent>) {
        loop {
            let aside = self.subjects.values().filter(|r| r.is_set_aside());
            if aside.clone().count() <= self.config.max_subjects {
                return;
            }
            let victim = aside
                .min_by_key(|r| (r.is_tracking(), r.lost_since, r.id()))
                .map(SubjectRecord::id);
            let Some(id) = victim else {
                return;
            };
            self.retire(id, RetireReason::HiddenOverflow, events);
        }
    }

    /// Marks a tracking subject lost as of `at` and stops its tracker.
    /// `followed` says whether the silence of a tracker that the detector
    /// still backed is what lost it ([`SubjectRecord::followed`]); on
    /// every other road it is false.
    pub(crate) fn lose(
        &mut self,
        id: SubjectId,
        at: Duration,
        followed: bool,
        events: &mut Vec<StoreEvent>,
    ) {
        let Some(rec) = self.subjects.get_mut(&id) else {
            return;
        };
        if !rec.is_tracking() {
            return;
        }
        rec.subject.state = TrackState::Lost;
        rec.lost_since = Some(at);
        rec.followed = followed;
        rec.shadowed_since = None;
        rec.motion.velocity = Default::default();
        events.push(StoreEvent::Lost { id });
        if rec.tracker_running {
            rec.tracker_running = false;
            events.push(StoreEvent::NeedsTrackerStop { id });
        }
    }

    /// Removes a subject, stopping its tracker first if it runs.
    pub(crate) fn retire(
        &mut self,
        id: SubjectId,
        reason: RetireReason,
        events: &mut Vec<StoreEvent>,
    ) {
        let Some(rec) = self.subjects.remove(&id) else {
            return;
        };
        if rec.tracker_running {
            events.push(StoreEvent::NeedsTrackerStop { id });
        }
        events.push(StoreEvent::Retired { id, reason });
    }
}

#[cfg(test)]
mod tests;
