//! Property tests of the store's identity invariants under random input.
//!
//! Random sequences of detections (with latency), track observations, ticks
//! and operator commands are applied to a store while a model replays the
//! returned events. After every step the model checks that:
//!
//! * every created id is new and larger than all earlier ones;
//! * no protected subject is ever retired, pinned subjects are never
//!   expired, evicted or displaced, hidden subjects are never evicted or
//!   displaced, the bound on set-aside subjects retires only subjects
//!   that were set aside, and only a subject seen once, without a tracker
//!   and not retained, is retired as unconfirmed;
//! * one look takes nobody's slot: a detection batch displaces a subject,
//!   or evicts a lost one that is still expected back, only for a thing
//!   an earlier batch had seen, whose subject is confirmed from the start;
//!   and a batch evicts a subject that was tracking only when it lost it
//!   on one of the two roads a batch has for that: for want of a second
//!   look, or as a double that an earlier batch had marked;
//! * the store never exceeds its capacity: a detection batch never takes
//!   the slots in use above `max_subjects` (nor above what the operator
//!   left them at), at most `max_subjects` subjects are set aside after a
//!   batch or a tick, and never more than twice `max_subjects` are live;
//! * tracker start/stop events follow the protocol and agree with the
//!   records (a tracker runs only while its subject is tracking, and
//!   whenever it is unless its last start was reported as failed);
//! * the live set and display order match the events;
//!
//! and finally that replaying the same calls yields the same events.
//!
//! A second property pins down same-pass aliasing: when several prompts box
//! one entity identically in one batch (as people-first matching does), the
//! batch reaches exactly one subject and that subject answers every one of
//! them, whatever the tracker's box (moved and rescaled to IoU 0.3 to 1.0
//! with the detection), however late the batch, and in any query set and
//! order. When one of the prompts is already the subject's, nothing is
//! created at all.

use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use ac_core::{Extent, IgnoredAreas, Point, QueryId, Rect, SourceId, SubjectId};
use ac_subjects::{
    Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore, TrackObservation,
};
use proptest::prelude::*;

/// Queries the generator draws from.
const QUERIES: [&str; 3] = ["person", "guitar", "speaker"];

/// One call on the store.
#[derive(Debug, Clone)]
enum Op {
    /// A detector batch computed `lag_ms` before the current time.
    Detect {
        /// Clock advance before the call.
        advance_ms: u64,
        /// Detector latency: the batch's PTS is this far in the past.
        lag_ms: u64,
        /// (query index, grid cell, jitter, score) per detection.
        dets: Vec<(usize, u8, u8, f32)>,
    },
    /// A tracker batch at the current time.
    Track {
        /// Clock advance before the call.
        advance_ms: u64,
        /// (subject id, grid cell, jitter, confidence) per observation.
        obs: Vec<(u32, u8, u8, f32)>,
    },
    /// A frame tick.
    Tick {
        /// Clock advance before the call.
        advance_ms: u64,
    },
    /// The switcher's program and preview subjects.
    Protect(Vec<u32>),
    /// Pin or unpin.
    Pin(u32, bool),
    /// Hide or show.
    Hide(u32, bool),
    /// Operator correction.
    Reacquire(u32, u8, u8),
    /// Remove a query.
    RemoveQuery(usize),
    /// The engine could not start a subject's tracker.
    TrackerFailed(u32),
    /// A subject's tracker is unsure at the current time, and takes back
    /// what it reported in the last `back_ms`.
    TakeBack {
        /// Clock advance before the call.
        advance_ms: u64,
        /// The subject.
        id: u32,
        /// How far back the tracker takes its boxes.
        back_ms: u64,
    },
    /// The operator marks an area to ignore: the lower part of the picture
    /// (`true`) or its right part.
    Ignore(bool),
}

/// The area that [`Op::Ignore`] marks. The lower one holds the whole lower
/// row of [`cell`]'s grid and nothing of the upper; the right one cuts
/// through a column, so that a box's jitter decides whether it lies in it.
fn marked(lower: bool) -> IgnoredAreas {
    let area = if lower {
        Rect::new(0.0, 0.45, 1.0, 0.55)
    } else {
        Rect::new(0.46, 0.0, 0.54, 1.0)
    };
    IgnoredAreas::new(vec![area]).expect("valid areas")
}

/// A box on a coarse grid so that random boxes often overlap.
fn cell(cell: u8, jitter: u8) -> Rect {
    let x = 0.05 + 0.13 * f64::from(cell % 6) + 0.01 * f64::from(jitter % 5);
    let y = 0.1 + 0.4 * f64::from((cell / 6) % 2);
    Rect::new(x, y, 0.12, 0.3)
}

/// Strategy for one operation.
fn op() -> impl Strategy<Value = Op> {
    let det = (0..QUERIES.len(), 0u8..12, 0u8..5, 0.2f32..1.0);
    let ob = (1u32..12, 0u8..12, 0u8..5, 0.2f32..1.0);
    prop_oneof![
        4 => (0u64..800, 0u64..400, prop::collection::vec(det, 0..6))
            .prop_map(|(advance_ms, lag_ms, dets)| Op::Detect { advance_ms, lag_ms, dets }),
        3 => (0u64..200, prop::collection::vec(ob, 0..6))
            .prop_map(|(advance_ms, obs)| Op::Track { advance_ms, obs }),
        3 => (0u64..20_000).prop_map(|advance_ms| Op::Tick { advance_ms }),
        1 => prop::collection::vec(1u32..12, 0..3).prop_map(Op::Protect),
        1 => (1u32..12, any::<bool>()).prop_map(|(id, on)| Op::Pin(id, on)),
        1 => (1u32..12, any::<bool>()).prop_map(|(id, on)| Op::Hide(id, on)),
        1 => (1u32..12, 0u8..12, 0u8..5).prop_map(|(id, c, j)| Op::Reacquire(id, c, j)),
        1 => (0..QUERIES.len()).prop_map(Op::RemoveQuery),
        2 => (1u32..12).prop_map(Op::TrackerFailed),
    ]
}

/// The model's view of the store, rebuilt from events.
#[derive(Debug, Default)]
struct Model {
    /// Clock in milliseconds.
    now: u64,
    /// Every id ever created.
    created: BTreeSet<SubjectId>,
    /// Ids created and not retired.
    live: BTreeSet<SubjectId>,
    /// Ids whose tracker runs.
    running: BTreeSet<SubjectId>,
    /// Tracking ids whose last tracker start was reported as failed.
    failed: BTreeSet<SubjectId>,
    /// Current protected set.
    protected: HashSet<SubjectId>,
}

/// Applies `op` to `store`, returning its events.
fn apply(store: &mut SubjectStore, model: &mut Model, op: &Op) -> Vec<StoreEvent> {
    let ms = Duration::from_millis;
    match op {
        Op::Detect {
            advance_ms,
            lag_ms,
            dets,
        } => {
            model.now += advance_ms;
            let dets: Vec<Detection> = dets
                .iter()
                .map(|&(q, c, j, score)| Detection {
                    query: QueryId(QUERIES[q].into()),
                    bbox: cell(c, j),
                    score,
                    extent: Extent::Object,
                })
                .collect();
            store.ingest_detections(ms(model.now.saturating_sub(*lag_ms)), &dets)
        }
        Op::Track { advance_ms, obs } => {
            model.now += advance_ms;
            let obs: Vec<TrackObservation> = obs
                .iter()
                .map(|&(id, c, j, confidence)| TrackObservation {
                    id: SubjectId(id),
                    bbox: cell(c, j),
                    confidence,
                    unsure_since: None,
                })
                .collect();
            store.ingest_tracks(ms(model.now), &obs)
        }
        Op::Tick { advance_ms } => {
            model.now += advance_ms;
            store.tick(ms(model.now))
        }
        Op::Protect(ids) => {
            let ids: HashSet<SubjectId> = ids.iter().map(|&i| SubjectId(i)).collect();
            store.set_protected(&ids);
            // Ids that are not live are ignored by the store.
            model.protected = ids
                .into_iter()
                .filter(|id| model.live.contains(id))
                .collect();
            Vec::new()
        }
        Op::Pin(id, on) => {
            let _ = store.set_pinned(SubjectId(*id), *on);
            Vec::new()
        }
        Op::Hide(id, on) => {
            let _ = store.set_hidden(SubjectId(*id), *on);
            Vec::new()
        }
        Op::Reacquire(id, c, j) => store
            .reacquire(SubjectId(*id), cell(*c, *j), ms(model.now))
            .unwrap_or_default(),
        Op::RemoveQuery(q) => store.remove_query(&QueryId(QUERIES[*q].into())),
        Op::TrackerFailed(id) => {
            let id = SubjectId(*id);
            store.tracker_failed(id);
            // The store emits nothing: no tracker runs that could be
            // stopped. An id that is not live is ignored.
            if model.running.remove(&id) {
                model.failed.insert(id);
            }
            Vec::new()
        }
        Op::TakeBack {
            advance_ms,
            id,
            back_ms,
        } => {
            model.now += advance_ms;
            let ob = TrackObservation {
                id: SubjectId(*id),
                bbox: cell(0, 0),
                confidence: 0.2,
                unsure_since: Some(ms(model.now.saturating_sub(*back_ms))),
            };
            store.ingest_tracks(ms(model.now), &[ob])
        }
        Op::Ignore(lower) => store.ignore(&marked(*lower)),
    }
}

/// Strategy for one operation of a stage whose trackers also take boxes
/// back: [`op`], and now and then a tracker that says since when it has
/// been unsure. (A strategy of its own, so that the cases recorded for
/// [`op`] in the regressions file stay the cases they were.)
fn op_or_take_back() -> impl Strategy<Value = Op> {
    let take_back =
        (0u64..200, 1u32..12, 0u64..3_000).prop_map(|(advance_ms, id, back_ms)| Op::TakeBack {
            advance_ms,
            id,
            back_ms,
        });
    prop_oneof![6 => op(), 1 => take_back]
}

/// Strategy for one operation of a stage whose operator also marks areas
/// to ignore: [`op`], and now and then such a marking. (A strategy of its
/// own, for the reason [`op_or_take_back`] is one.)
fn op_or_ignore() -> impl Strategy<Value = Op> {
    prop_oneof![8 => op(), 1 => any::<bool>().prop_map(Op::Ignore)]
}

/// The PTS of the frame a detection batch `op` is about, at the model's
/// time; the model's time for any other call.
fn batch_pts(model: &Model, op: &Op) -> Duration {
    let lag_ms = match op {
        Op::Detect { lag_ms, .. } => *lag_ms,
        _ => 0,
    };
    Duration::from_millis(model.now.saturating_sub(lag_ms))
}

/// Checks the `events` that `op` returned against the model and the store
/// (`before` is the store as it was before `op`), updating the model.
fn check(
    store: &SubjectStore,
    model: &mut Model,
    before: &SubjectStore,
    op: &Op,
    events: &[StoreEvent],
) -> Result<(), TestCaseError> {
    for event in events {
        let id = event.subject();
        match *event {
            StoreEvent::Created { .. } => {
                let newest = model.created.last().copied();
                prop_assert!(newest.is_none_or(|n| id > n), "id {id:?} not increasing");
                prop_assert!(model.created.insert(id), "id {id:?} reused");
                model.live.insert(id);
            }
            StoreEvent::Retired { reason, .. } => {
                prop_assert!(!model.protected.contains(&id), "protected {id:?} retired");
                let rec = before.record(id).expect("retired subject was live");
                match reason {
                    // A hidden subject that stayed lost expires like any other.
                    RetireReason::Expired => {
                        prop_assert!(!rec.subject.pinned, "pinned {id:?} expired");
                        prop_assert!(rec.confirmed, "{id:?}, seen once, was waited for");
                    }
                    RetireReason::Evicted => {
                        prop_assert!(
                            !rec.subject.pinned && !rec.hidden,
                            "retained {id:?} retired"
                        );
                        // Lost before the batch, or by it: for want of a
                        // second look, or as the double of a subject that
                        // looks a second apart have both found in its
                        // place.
                        let unconfirmed = rec.is_untracked() && !rec.confirmed;
                        let double = rec.shadowed_since().is_some_and(|since| {
                            batch_pts(model, op) >= since + store.config().lost_after
                        });
                        prop_assert!(
                            !rec.is_tracking() || unconfirmed || double,
                            "{id:?} was not lost"
                        );
                    }
                    RetireReason::Displaced => {
                        prop_assert!(
                            !rec.subject.pinned && !rec.hidden,
                            "retained {id:?} retired"
                        );
                    }
                    RetireReason::HiddenOverflow => {
                        prop_assert!(rec.is_set_aside(), "{id:?} was not set aside");
                    }
                    RetireReason::Unconfirmed => {
                        prop_assert!(
                            !rec.subject.pinned && !rec.hidden,
                            "retained {id:?} retired"
                        );
                        prop_assert!(!rec.confirmed, "{id:?} was seen twice");
                        prop_assert!(
                            matches!(op, Op::Tick { .. }),
                            "{id:?} was not given its time"
                        );
                    }
                    RetireReason::QueryRemoved => {}
                    RetireReason::Ignored => {
                        let Op::Ignore(lower) = op else {
                            return Err(TestCaseError::fail(format!("{id:?} ignored by {op:?}")));
                        };
                        prop_assert!(!rec.subject.pinned, "pinned {id:?} ignored");
                        let area = marked(*lower);
                        prop_assert!(
                            area.ignores(&rec.subject.bbox) || area.ignores(&rec.anchor()),
                            "{id:?} was not in the area"
                        );
                    }
                }
                prop_assert!(!model.running.contains(&id), "tracker left running");
                prop_assert!(model.live.remove(&id));
                model.failed.remove(&id);
            }
            StoreEvent::Lost { .. } => {
                prop_assert!(model.live.contains(&id), "event for dead {id:?}");
                model.failed.remove(&id);
            }
            StoreEvent::NeedsTrackerStart { .. } => {
                model.running.insert(id);
                model.failed.remove(&id);
            }
            StoreEvent::NeedsTrackerStop { .. } => {
                prop_assert!(model.running.remove(&id), "stop without start");
            }
            _ => prop_assert!(model.live.contains(&id), "event for dead {id:?}"),
        }
    }
    let cap = store.config().max_subjects;
    prop_assert!(store.len() <= 2 * cap, "{} live", store.len());
    if matches!(op, Op::Detect { .. } | Op::Tick { .. }) {
        let aside = store.records().filter(|r| r.is_set_aside()).count();
        prop_assert!(aside <= cap, "{aside} set aside");
    }
    if let Op::Detect { .. } = op {
        // Admission fills free slots and replaces; it never adds beyond.
        let allowed = cap.max(before.slots_used());
        prop_assert!(
            store.slots_used() <= allowed,
            "{} slots",
            store.slots_used()
        );
        // One look takes nobody's slot: for every subject the batch
        // displaced, and every lost one it evicted while that was still
        // expected back, it admitted one for a thing seen before.
        let pts = batch_pts(model, op);
        let grace = store.config().reidentify_within;
        let kept = |id: SubjectId| {
            let rec = before.record(id).expect("retired subject was live");
            let expected = |since: Duration| pts.saturating_sub(since) < grace;
            // One the batch itself lost has been lost for no time at all.
            rec.confirmed && (rec.is_tracking() || rec.lost_since.is_some_and(expected))
        };
        let taken = events.iter().filter(|e| match **e {
            StoreEvent::Retired { id, reason } => match reason {
                RetireReason::Displaced => true,
                RetireReason::Evicted => kept(id),
                _ => false,
            },
            _ => false,
        });
        let seen_before = events.iter().filter(|e| {
            let confirmed = |id| store.record(id).is_some_and(|r| r.confirmed);
            matches!(**e, StoreEvent::Created { id, .. } if confirmed(id))
        });
        prop_assert!(
            taken.count() <= seen_before.count(),
            "a slot was taken by one look: {events:?}"
        );
    }
    let ids: Vec<SubjectId> = store.subjects().map(|s| s.id).collect();
    prop_assert!(ids.windows(2).all(|w| w[0] < w[1]), "display order");
    prop_assert_eq!(
        ids.iter().copied().collect::<BTreeSet<_>>(),
        model.live.clone()
    );
    for rec in store.records() {
        let failed = model.failed.contains(&rec.id());
        prop_assert_eq!(rec.tracker_running, model.running.contains(&rec.id()));
        prop_assert_eq!(rec.is_tracking(), rec.tracker_running || failed);
    }
    Ok(())
}

/// A small store, so capacity and eviction are exercised constantly.
fn fresh() -> SubjectStore {
    let config = StoreConfig {
        max_subjects: 4,
        ..StoreConfig::default()
    };
    SubjectStore::new(SourceId("cam".into()), config).expect("valid config")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn identity_invariants_hold(ops in prop::collection::vec(op(), 1..80)) {
        let mut store = fresh();
        let mut model = Model::default();
        let mut log = Vec::new();
        for op in &ops {
            let before = store.clone();
            let events = apply(&mut store, &mut model, op);
            check(&store, &mut model, &before, op, &events)?;
            log.push(events);
        }
        let mut replay = fresh();
        let mut replay_model = Model::default();
        for (op, events) in ops.iter().zip(&log) {
            prop_assert_eq!(&apply(&mut replay, &mut replay_model, op), events);
        }
    }

    /// The same invariants on a stage whose trackers take boxes back: a
    /// tracker's second thoughts move nothing, emit nothing, and never
    /// make, lose or revive a subject by themselves.
    #[test]
    fn identity_invariants_hold_when_trackers_take_boxes_back(
        ops in prop::collection::vec(op_or_take_back(), 1..80),
    ) {
        let mut store = fresh();
        let mut model = Model::default();
        for op in &ops {
            let before = store.clone();
            let events = apply(&mut store, &mut model, op);
            if let Op::TakeBack { .. } = op {
                prop_assert!(events.is_empty(), "{:?}", events);
                let boxes = |s: &SubjectStore| -> Vec<_> {
                    s.records().map(|r| (r.subject.clone(), r.last_seen)).collect()
                };
                prop_assert_eq!(boxes(&store), boxes(&before));
            }
            check(&store, &mut model, &before, op, &events)?;
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// The same invariants on a stage whose operator marks areas to
    /// ignore. A marking retires for that reason alone, takes nothing
    /// that is on air or pinned, and leaves nothing else in the area:
    /// neither a subject whose own box lies in it nor one whose anchor
    /// does (the box the detector last gave it).
    #[test]
    fn identity_invariants_hold_when_areas_are_marked(
        ops in prop::collection::vec(op_or_ignore(), 1..80),
    ) {
        let mut store = fresh();
        let mut model = Model::default();
        for op in &ops {
            let before = store.clone();
            let protected = model.protected.clone();
            let events = apply(&mut store, &mut model, op);
            if let Op::Ignore(lower) = op {
                let area = marked(*lower);
                for event in &events {
                    let told = matches!(
                        event,
                        StoreEvent::NeedsTrackerStop { .. }
                            | StoreEvent::Retired { reason: RetireReason::Ignored, .. }
                    );
                    prop_assert!(told, "{event:?}");
                }
                for rec in before.records() {
                    let stays = protected.contains(&rec.id()) || rec.subject.pinned;
                    let there = area.ignores(&rec.subject.bbox) || area.ignores(&rec.anchor());
                    let goes = there && !stays;
                    prop_assert_eq!(store.record(rec.id()).is_none(), goes, "{:?}", rec.id());
                }
            }
            check(&store, &mut model, &before, op, &events)?;
        }
    }
}

/// The entity every prompt boxes in the same-pass property.
fn entity() -> Rect {
    Rect::new(0.4, 0.3, 0.1, 0.3)
}

/// `bbox` moved by `(dx, dy)` and scaled by `(sx, sy)` about its centre.
fn warp(bbox: Rect, (dx, dy): (f64, f64), (sx, sy): (f64, f64)) -> Rect {
    let c = bbox.center();
    let centre = Point {
        x: c.x + dx,
        y: c.y + dy,
    };
    Rect::from_center(centre, bbox.w * sx, bbox.h * sy)
}

/// One detection of the entity per query in `queries`, in that order: whole
/// person boxes, as people-first matching returns them.
fn boxes_of_the_entity(queries: &[&str]) -> Vec<Detection> {
    queries
        .iter()
        .map(|&q| Detection {
            query: QueryId(q.into()),
            bbox: entity(),
            score: 0.9,
            extent: Extent::Person,
        })
        .collect()
}

/// A non-empty set of distinct queries in random order.
fn query_set() -> impl Strategy<Value = Vec<&'static str>> {
    prop::sample::subsequence(QUERIES.to_vec(), 1..=QUERIES.len()).prop_shuffle()
}

/// Number of `Created` events in `events`.
fn created_count(events: &[StoreEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, StoreEvent::Created { .. }))
        .count()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// A pass in which the `pass` prompts box one entity identically reaches
    /// one subject that answers them all; see the module docs.
    #[test]
    fn identical_boxes_of_one_pass_are_one_subject(
        seeded in query_set(),
        pass in query_set(),
        offset in (-0.04f64..0.04, -0.1f64..0.1),
        scale in (0.75f64..1.33, 0.75f64..1.33),
        lag_frames in 0u32..12,
    ) {
        let tracked = warp(entity(), offset, scale);
        prop_assume!((0.3..=1.0).contains(&tracked.iou(&entity())));
        let mut store = SubjectStore::new(SourceId("cam".into()), StoreConfig::default())
            .expect("valid config");
        let ev = store.ingest_detections(Duration::ZERO, &boxes_of_the_entity(&seeded));
        prop_assert_eq!(created_count(&ev), 1, "{:?}", ev);
        let id = SubjectId(1);
        // The tracker moves to `tracked` and holds it until `lag_frames`
        // after the PTS of the next pass, which sees the entity unchanged.
        for frame in 1..=30 + lag_frames {
            let pts = Duration::from_secs_f64(f64::from(frame) / 30.0);
            let ob: TrackObservation = (id, tracked, 0.9).into();
            store.ingest_tracks(pts, &[ob]);
        }
        let ev = store.ingest_detections(Duration::from_secs(1), &boxes_of_the_entity(&pass));
        prop_assert!(created_count(&ev) <= 1, "{:?}", ev);
        let touched: BTreeSet<SubjectId> = ev.iter().map(StoreEvent::subject).collect();
        prop_assert_eq!(touched.len(), 1, "{:?}", ev);
        let subject = *touched.first().expect("one subject");
        let rec = store.record(subject).expect("the touched subject is live");
        for q in &pass {
            prop_assert!(rec.answers(&QueryId((*q).into())), "{} unanswered: {:?}", q, ev);
        }
        if pass.iter().any(|q| seeded.contains(q)) {
            prop_assert_eq!(subject, id);
            prop_assert_eq!(created_count(&ev), 0, "{:?}", ev);
        }
    }
}
