//! A subject as the store keeps it: the shared [`Subject`] plus bookkeeping.
//!
//! [`ac_core::Subject`] is the part every other crate needs (id, query, box,
//! extent, state, pin). [`SubjectRecord`] wraps it with what only identity
//! management needs: the alias queries, operator flags, observation times and
//! a small motion model.
//!
//! The subject's [`Extent`] is that of the newest detection applied to it
//! (the one that created it, matched it, aliased onto it or recovered it).
//! Track observations and operator reacquires move the box but keep the
//! extent: they follow the same entity at the scale it was detected at. A
//! detection older than the subject's anchor only confirms it and changes
//! nothing, its extent included.
//!
//! # Two scores
//!
//! [`Subject::confidence`] is the score of the newest detection applied to
//! the subject, whichever of its queries made it: the value the rest of
//! the studio reads. A subject that answers several prompts is scored by
//! each on that prompt's own scale (a detector rates a named object several
//! times higher than any person), so this value jumps between scales from
//! one pass to the next, depending on which prompt found the subject.
//! Nothing may be decided by comparing it with another score. The record
//! therefore also keeps the scores the subject's *primary* query gave it
//! lately ([`SubjectRecord::scores`], with
//! [`SubjectRecord::primary_score`] the newest), the only values that can
//! be compared with a new detection of that query
//! ([`crate::associate`], admission; [`crate::scores`] for why it is the
//! best of them, not the newest, that a newcomer must beat).
//!
//! # Confirmed
//!
//! A subject starts as one look of the detector, and one look is a claim
//! that something is there, not yet a thing the store expects back. It is
//! *confirmed* once it was seen a second time: a later detection matched
//! or re-identified it, the look that admitted it was not the first to
//! find its thing (it had stood by: [`crate::associate::bystanders`]), or
//! the operator took it up (placed, pinned or hid it), which needs no
//! second look. Being on air is not that: the switcher protects the
//! subject it shows, and says nothing of whether its thing is there.
//! Until then it has less standing than a subject seen twice:
//!
//! * without a fast tracker, it is lost by the first pass that does not
//!   find it ([`crate::associate`], phase 8), not after
//!   `lost_after_untracked`;
//! * lost, its slot is free at once ([`crate::associate::admit`]);
//! * lost, it is retired after `reidentify_within` instead of
//!   `retire_after` ([`RetireReason::Unconfirmed`](crate::RetireReason)).
//!
//! A false box that the detector made once is so gone within seconds
//! instead of half a minute, and costs nobody a slot for longer than a
//! pass, while a real thing found now and then keeps its number: lost, it
//! is still found again by the next look at its place, unless something
//! that waited has taken its slot. Only what found room or a free slot
//! starts this way: whatever takes a slot that is somebody's had been
//! seen before, and its subject is confirmed from the start
//! ([`crate::associate::admit`], "One look takes nobody's slot").
//!
//! # Stayed found
//!
//! Confirmed says that a second look found the subject, which a box the
//! detector makes now and then also manages. The record therefore counts
//! the looks running that found the subject, up to
//! [`PROOF_LOOKS`], and keeps the count once it is there: the subject has
//! *stayed found*, and nothing takes that away again. A look is a batch
//! about a frame newer than any before ([`crate::associate::bystanders`],
//! "Steady"); one that does not find the subject starts the count again,
//! whether or not a fast tracker still holds it, because the count is
//! about the detector. It begins with the look that admitted the subject:
//! what found its thing before that was the thing's, not the subject's.
//!
//! The memory of given-up places reads it, and nothing else
//! ([`crate::associate::given_up`]). When a subject is evicted from a
//! slot that was free, its place is remembered against what turns up
//! there only if it never stayed found: a performer whom every look
//! found, and who is then hidden for ten seconds, has shown that the
//! detector finds them. And a subject that has stayed found clears a
//! remembered place where it is found.
//!
//! # Followed
//!
//! What observed a subject until it was lost says what the loss means
//! ([`crate::store`], "Two clocks"). A subject was *followed* when the
//! silence of its fast tracker lost it and the detector had found it
//! lately: no longer before that than a slot is kept,
//! `reidentify_within`. It was where its box is until a moment ago: most
//! likely somebody walked in front of it, and it is still there.
//!
//! Nothing followed any other lost subject. One that no tracker ran on
//! was lost because several looks running found nothing where its box
//! is. One whose tracker reported on while the looks found nothing there
//! had a tracker on the background, or on somebody else: such a tracker
//! stays sure of itself, so the engine stops passing its boxes on once
//! the detector has not found the subject for some seconds, and the
//! subject is lost a second later, its last detection by then older
//! than a slot is kept. A duplicate that the store or the operator took
//! out never had a thing of its own. In each case the thing is not where
//! the box is, and may be what a look finds somewhere else.
//!
//! The record keeps which it was ([`SubjectRecord::followed`]), and
//! admission reads it: the slot kept for a lost subject goes to what may
//! be its own thing only if the subject was not followed
//! ([`crate::associate::admit`], "A lost subject is expected back").
//!
//! # Motion model
//!
//! Detections arrive slowly (0.5–2 Hz) and late, so the store compares a new
//! detection with where the subject *probably is at the detection's PTS*, not
//! with its last box. Each record keeps:
//!
//! * the current box and the PTS of the observation that set it;
//! * the last **anchor**: the most recent authoritative box (a detection, the
//!   creating detection, or an operator reacquire) and its PTS;
//! * a centre velocity, smoothed with a time-aware exponential filter
//!   (`alpha = 1 - exp(-dt / tau)`), so 30 Hz tracker jitter averages out
//!   while a 2 s gap between detections still yields a usable estimate.
//!
//! A detection is compared with both references (see
//! [`crate::associate`]): its IoU with the constant-velocity prediction
//! keeps identities apart when two subjects cross, and its IoU with the
//! anchor recovers a subject whose fast tracker drifted onto someone else
//! while the person stood still. Predictions are limited to one second
//! (`MAX_PREDICTION`) either side of the box's PTS, and lost subjects do not
//! move at all.

use std::collections::BTreeSet;
use std::time::Duration;

use ac_core::{Extent, Point, QueryId, Rect, SourceId, Subject, SubjectId, TrackState};

use crate::associate::given_up::PROOF_LOOKS;
use crate::scores::OwnScores;

/// Time constant of the velocity filter, in seconds.
const VELOCITY_TIME_CONSTANT: f64 = 0.3;
/// Largest time span a box is extrapolated over, in seconds.
pub(crate) const MAX_PREDICTION: f64 = 1.0;
/// Observations further apart than this, in seconds, reset the velocity.
const MAX_VELOCITY_GAP: f64 = 2.0;
/// Speed limit per axis, in source widths (or heights) per second.
const MAX_SPEED: f64 = 2.0;

/// Motion state of one subject.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Motion {
    /// PTS of the observation that set the current box.
    pub(crate) box_pts: Duration,
    /// Last authoritative box.
    pub(crate) anchor: Rect,
    /// PTS of `anchor`.
    pub(crate) anchor_pts: Duration,
    /// Smoothed centre velocity in normalized units per second.
    pub(crate) velocity: Point,
}

/// A subject plus the store's bookkeeping about it.
#[derive(Debug, Clone, PartialEq)]
pub struct SubjectRecord {
    /// The shared view: id, source, primary query, box, confidence, state and
    /// pin.
    pub subject: Subject,
    /// Other queries this subject answers, sorted; never contains the primary
    /// query. Detections of these queries continue the subject instead of
    /// creating a new one.
    pub aliases: BTreeSet<QueryId>,
    /// Operator hid the subject from the shot list. It is still tracked, so
    /// the same entity is not re-admitted as a new visible subject. It is
    /// never evicted or displaced; unless it is also pinned or on air it is
    /// retired by the bound on set-aside subjects ([`Self::is_set_aside`])
    /// or, once lost, by expiry like a visible subject.
    pub hidden: bool,
    /// On program or preview (from the switcher): never retired or evicted.
    /// Lost, it is found again only by overlap or within a box width of
    /// where it was ([`crate::associate`], re-identification), never by the
    /// wider reach a walker gets, so the shot on air does not jump to
    /// someone else.
    pub protected: bool,
    /// The primary query was removed while the subject was protected. It
    /// keeps tracking for the on-air shot and is retired as soon as it is no
    /// longer protected. Orphans never match detections.
    pub orphaned: bool,
    /// The subject's fast tracker is running (per the tracker events and
    /// [`SubjectStore::tracker_failed`](crate::SubjectStore::tracker_failed)).
    pub tracker_running: bool,
    /// PTS at which the subject was admitted.
    pub created_at: Duration,
    /// PTS of the latest confident observation of any kind.
    pub last_seen: Duration,
    /// PTS of the latest detection that matched the subject.
    pub last_detected: Duration,
    /// PTS at which the subject became lost, while it is lost.
    pub lost_since: Option<Duration>,
    /// The silence of a fast tracker lost the subject, and the detector
    /// had found it lately (module docs, "Followed"). Set whenever the
    /// subject is lost, and read only while it is.
    pub followed: bool,
    /// The scores the subject's primary query gave it lately. Detections
    /// of its alias queries never change them (module docs, "Two scores").
    /// Empty while the primary query has not scored the subject: that
    /// query was an alias until the one before it was removed
    /// ([`SubjectStore::remove_query`](crate::SubjectStore::remove_query)),
    /// and has not matched the subject since.
    pub scores: OwnScores,
    /// The subject was seen a second time: by a look after the one that
    /// admitted it, or as a bystander before it was admitted; or the
    /// operator took it up (module docs, "Confirmed").
    pub confirmed: bool,
    /// The number of the newest look that found the subject
    /// ([`SubjectStore::look`](crate::SubjectStore)); zero while none
    /// has (only a result about an older frame did).
    pub(crate) found_look: u64,
    /// Looks running, up to that one, that found the subject: counted up
    /// to [`PROOF_LOOKS`] and kept once there (module docs, "Stayed
    /// found").
    pub(crate) found_running: u32,
    /// Motion model.
    pub(crate) motion: Motion,
    /// First detection batch at which the subject was unmatched while sitting
    /// on top of a matched subject (a likely duplicate), until that ends.
    pub(crate) shadowed_since: Option<Duration>,
}

/// Seconds of `pts` as a float, for signed time arithmetic.
fn secs(pts: Duration) -> f64 {
    pts.as_secs_f64()
}

impl SubjectRecord {
    /// A tracking subject admitted from a detection at `pts`, whose box
    /// covers `extent`.
    pub(crate) fn new(
        id: SubjectId,
        source: SourceId,
        query: QueryId,
        bbox: Rect,
        extent: Extent,
        score: f32,
        pts: Duration,
    ) -> Self {
        Self {
            subject: Subject {
                id,
                source,
                query,
                bbox,
                extent,
                confidence: f64::from(score),
                state: TrackState::Tracking,
                pinned: false,
            },
            aliases: BTreeSet::new(),
            hidden: false,
            protected: false,
            orphaned: false,
            tracker_running: true,
            created_at: pts,
            last_seen: pts,
            last_detected: pts,
            lost_since: None,
            followed: false,
            scores: OwnScores::of(pts, f64::from(score)),
            confirmed: false,
            found_look: 0,
            found_running: 0,
            motion: Motion {
                box_pts: pts,
                anchor: bbox,
                anchor_pts: pts,
                velocity: Point::default(),
            },
            shadowed_since: None,
        }
    }

    /// The subject's id.
    pub fn id(&self) -> SubjectId {
        self.subject.id
    }

    /// True while the subject is tracking (not lost).
    pub fn is_tracking(&self) -> bool {
        self.subject.state == TrackState::Tracking
    }

    /// The newest score the subject's primary query gave it, if that query
    /// has scored it (module docs, "Two scores").
    pub fn primary_score(&self) -> Option<f64> {
        self.scores.newest()
    }

    /// Records that the look numbered `look` found the subject (module
    /// docs, "Stayed found"). A further result of the same look changes
    /// nothing.
    pub(crate) fn found_by(&mut self, look: u64) {
        if look == self.found_look {
            return;
        }
        if !self.stayed_found() {
            let next = look == self.found_look + 1;
            self.found_running = if next { self.found_running + 1 } else { 1 };
        }
        self.found_look = look;
    }

    /// True when [`PROOF_LOOKS`] looks running have found the subject at
    /// some time since it was admitted (module docs, "Stayed found").
    pub fn stayed_found(&self) -> bool {
        self.found_running >= PROOF_LOOKS
    }

    /// True when nothing but the detector observes the subject: it is
    /// tracking and its fast tracker is not running (its start failed,
    /// usually because the box is too small to follow).
    pub fn is_untracked(&self) -> bool {
        self.is_tracking() && !self.tracker_running
    }

    /// True when a detection batch computed on the frame at `pts` missed
    /// the subject and nothing else observes it: its fast tracker is not
    /// running, and the frame is later than its last look. Its box may be
    /// on nothing by now.
    ///
    /// Meaningful once the batch's matching has run, which makes `pts` the
    /// last look of every subject the batch found. A batch about an older
    /// frame, or the same one, says nothing about where the subject is
    /// now, so it misses no one.
    pub fn missed_at(&self, pts: Duration) -> bool {
        self.is_untracked() && pts > self.last_seen
    }

    /// True when a detection batch computed on the frame at `pts` did not
    /// find the subject where its fast tracker has it: the tracker runs,
    /// and the frame is later than the last box the detector or the
    /// operator gave the subject (its anchor). The tracker may be on the
    /// subject, or have stayed behind on the backdrop
    /// ([`crate::associate`], re-identification).
    ///
    /// Meaningful once the batch's matching has run, like
    /// [`Self::missed_at`]: a detection applied to the subject is its
    /// anchor from then on.
    pub fn unfound_at(&self, pts: Duration) -> bool {
        self.is_tracking() && self.tracker_running && pts > self.motion.anchor_pts
    }

    /// True when eviction and displacement must skip the subject: it is
    /// protected, pinned or hidden. (Expiry spares only the protected and
    /// the pinned: see [`crate::store`], "Capacity".)
    pub fn is_retained(&self) -> bool {
        self.protected || self.subject.pinned || self.hidden
    }

    /// True when the operator set the subject aside: it is hidden, and
    /// neither pinned nor on air. Such a subject is kept only so that its
    /// entity is not admitted again, so it holds none of the store's
    /// `max_subjects` slots; it counts toward the bound on set-aside
    /// subjects instead (see [`crate::store`], "Capacity"). A hidden subject
    /// that is pinned or on air is still in the operator's hands and holds a
    /// slot like any visible one.
    pub fn is_set_aside(&self) -> bool {
        self.hidden && !self.subject.pinned && !self.protected
    }

    /// True when the subject answers `query`, as primary query or alias.
    pub fn answers(&self, query: &QueryId) -> bool {
        self.subject.query == *query || self.aliases.contains(query)
    }

    /// Every query the subject answers: the primary first, then the aliases
    /// in sorted order.
    pub fn queries(&self) -> impl Iterator<Item = &QueryId> {
        std::iter::once(&self.subject.query).chain(&self.aliases)
    }

    /// Smoothed centre velocity, in normalized units per second.
    pub fn velocity(&self) -> Point {
        self.motion.velocity
    }

    /// Where the box probably is at `pts`, by constant-velocity extrapolation.
    pub(crate) fn predicted(&self, pts: Duration) -> Rect {
        if !self.is_tracking() {
            return self.subject.bbox;
        }
        let dt = (secs(pts) - secs(self.motion.box_pts)).clamp(-MAX_PREDICTION, MAX_PREDICTION);
        let v = self.motion.velocity;
        Rect {
            x: self.subject.bbox.x + v.x * dt,
            y: self.subject.bbox.y + v.y * dt,
            ..self.subject.bbox
        }
    }

    /// Association evidence for a box observed at `pts`: its IoU with the
    /// predicted box and its IoU with the anchor.
    pub(crate) fn evidence(&self, bbox: &Rect, pts: Duration) -> (f64, f64) {
        (
            bbox.iou(&self.predicted(pts)),
            bbox.iou(&self.motion.anchor),
        )
    }

    /// Moves the box to an observation at `pts` that continues the current
    /// motion, updating the velocity estimate.
    pub(crate) fn move_to(&mut self, bbox: Rect, pts: Duration) {
        let dt = secs(pts) - secs(self.motion.box_pts);
        if dt > MAX_VELOCITY_GAP {
            self.motion.velocity = Point::default();
        } else if dt > 0.0 {
            let (old, new) = (self.subject.bbox.center(), bbox.center());
            let alpha = 1.0 - (-dt / VELOCITY_TIME_CONSTANT).exp();
            let v = &mut self.motion.velocity;
            let vx = ((new.x - old.x) / dt).clamp(-MAX_SPEED, MAX_SPEED);
            let vy = ((new.y - old.y) / dt).clamp(-MAX_SPEED, MAX_SPEED);
            v.x += alpha * (vx - v.x);
            v.y += alpha * (vy - v.y);
        }
        self.subject.bbox = bbox;
        self.motion.box_pts = self.motion.box_pts.max(pts);
    }

    /// Makes `bbox` at `pts` the new anchor and current box, continuing the
    /// motion estimate.
    pub(crate) fn reanchor(&mut self, bbox: Rect, pts: Duration) {
        self.move_to(bbox, pts);
        self.motion.anchor = bbox;
        self.motion.anchor_pts = pts;
    }

    /// Jumps to `bbox` at `pts`: a fresh start for the box, the anchor and
    /// the motion estimate (tracker restart, recovery or operator fix).
    pub(crate) fn reseed(&mut self, bbox: Rect, pts: Duration) {
        self.subject.bbox = bbox;
        self.motion = Motion {
            box_pts: pts,
            anchor: bbox,
            anchor_pts: pts,
            velocity: Point::default(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(bbox: Rect) -> SubjectRecord {
        SubjectRecord::new(
            SubjectId(1),
            SourceId("cam".into()),
            QueryId("person".into()),
            bbox,
            Extent::Object,
            0.9,
            Duration::ZERO,
        )
    }

    fn at(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn a_batch_misses_only_a_subject_nothing_else_observes() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        // Its tracker runs: no batch misses it. One about a frame later
        // than its anchor has not found it, though; one about that frame
        // or an older one says nothing.
        assert!(!r.is_untracked() && !r.missed_at(at(1.0)));
        assert!(r.unfound_at(at(1.0)) && !r.unfound_at(Duration::ZERO));
        r.motion.anchor_pts = at(2.0);
        assert!(!r.unfound_at(at(1.0)) && !r.unfound_at(at(2.0)) && r.unfound_at(at(2.5)));
        r.motion.anchor_pts = Duration::ZERO;
        r.tracker_running = false;
        assert!(r.is_untracked() && !r.unfound_at(at(1.0)));
        // Without one, a batch later than its last look does; one about
        // that frame or an older one does not.
        assert!(r.missed_at(at(1.0)) && !r.missed_at(Duration::ZERO));
        r.last_seen = at(2.0);
        assert!(!r.missed_at(at(1.0)) && !r.missed_at(at(2.0)));
        assert!(r.missed_at(at(2.5)));
        // A lost subject is not observed by anything any more: there is
        // nothing to miss.
        r.subject.state = TrackState::Lost;
        assert!(!r.is_untracked() && !r.missed_at(at(9.0)));
        r.tracker_running = true;
        assert!(!r.unfound_at(at(9.0)));
    }

    #[test]
    fn a_subject_has_stayed_found_after_the_proof_and_keeps_it() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        // No look has found it yet: a late result admitted it.
        assert_eq!((r.found_look, r.found_running), (0, 0));
        // Looks 7 to 10 find it, the first of them twice: four running.
        for look in [7, 7, 8, 9, 10] {
            r.found_by(look);
        }
        assert_eq!((r.found_look, r.found_running), (10, 4));
        assert!(!r.stayed_found());
        // Look 11 missed it: the count starts again with look 12.
        r.found_by(12);
        assert_eq!((r.found_look, r.found_running), (12, 1));
        for look in 13..12 + u64::from(PROOF_LOOKS) {
            assert!(!r.stayed_found(), "{look}");
            r.found_by(look);
        }
        assert!(r.stayed_found());
        // Once it has stayed found, a miss takes nothing away.
        let found = r.found_look;
        r.found_by(found + 3);
        assert!(r.stayed_found());
        assert_eq!((r.found_look, r.found_running), (found + 3, PROOF_LOOKS));
    }

    #[test]
    fn velocity_converges_to_constant_motion() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        for i in 1..=30 {
            let t = i as f64 / 30.0;
            r.move_to(Rect::new(0.1 + 0.2 * t, 0.4, 0.1, 0.2), at(t));
        }
        assert!((r.velocity().x - 0.2).abs() < 0.01, "{:?}", r.velocity());
        assert!(r.velocity().y.abs() < 1e-9);
        let p = r.predicted(at(1.5));
        assert!((p.x - (0.3 + 0.2 * 0.5)).abs() < 0.01);
    }

    #[test]
    fn prediction_is_capped_and_symmetric() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        r.motion.velocity = Point { x: 0.1, y: 0.0 };
        let far = r.predicted(at(10.0));
        assert!((far.x - (0.1 + 0.1 * MAX_PREDICTION)).abs() < 1e-12);
        r.motion.box_pts = at(2.0);
        let back = r.predicted(at(1.5));
        assert!((back.x - 0.05).abs() < 1e-12);
    }

    #[test]
    fn lost_subjects_do_not_move() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        r.motion.velocity = Point { x: 0.5, y: 0.5 };
        r.subject.state = TrackState::Lost;
        assert_eq!(r.predicted(at(0.5)), r.subject.bbox);
    }

    #[test]
    fn long_gaps_and_outliers_do_not_produce_wild_velocities() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        r.move_to(Rect::new(0.8, 0.4, 0.1, 0.2), at(1.0 / 30.0));
        assert!(r.velocity().x <= MAX_SPEED);
        r.move_to(Rect::new(0.2, 0.4, 0.1, 0.2), at(10.0));
        assert_eq!(r.velocity(), Point::default());
        // Same-PTS updates leave the estimate alone.
        r.move_to(Rect::new(0.3, 0.4, 0.1, 0.2), at(10.0));
        assert_eq!(r.velocity(), Point::default());
    }

    #[test]
    fn evidence_compares_with_prediction_and_anchor() {
        let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
        // The tracker drifted far away; the anchor still sits at the start.
        r.move_to(Rect::new(0.6, 0.4, 0.1, 0.2), at(0.5));
        r.motion.velocity = Point::default();
        let (p, a) = r.evidence(&Rect::new(0.1, 0.4, 0.1, 0.2), at(0.6));
        assert!(p == 0.0 && a > 0.99);
        let (p, a) = r.evidence(&Rect::new(0.6, 0.4, 0.1, 0.2), at(0.6));
        assert!(p > 0.99 && a == 0.0);
        let (p, a) = r.evidence(&Rect::new(0.35, 0.4, 0.1, 0.2), at(0.6));
        assert!(p == 0.0 && a == 0.0);
        // Re-anchoring moves both references.
        r.reanchor(Rect::new(0.35, 0.4, 0.1, 0.2), at(0.7));
        let (p, a) = r.evidence(&Rect::new(0.35, 0.4, 0.1, 0.2), at(0.7));
        assert!(p > 0.99 && a > 0.99);
    }

    #[test]
    fn queries_list_primary_then_sorted_aliases() {
        let mut r = record(Rect::FULL);
        r.aliases.insert(QueryId("speaker".into()));
        r.aliases.insert(QueryId("guitarist".into()));
        let q: Vec<&str> = r.queries().map(|q| q.0.as_str()).collect();
        assert_eq!(q, ["person", "guitarist", "speaker"]);
        assert!(r.answers(&QueryId("speaker".into())));
        assert!(!r.answers(&QueryId("drum".into())));
    }
}
