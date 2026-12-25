//! Association tests: matching, crossing, aliasing, admission and capacity.
//! Several prompts boxing one entity in one late pass are covered in
//! [`same_pass`], subjects the operator hid in [`set_aside`], boxes
//! that coincide without being one thing in [`extents`], and which score
//! of a subject two prompts find a newcomer must beat in [`own_score`].
//! Whose slot it is at capacity is in [`slots`], [`kept`] (a lost
//! subject's) and [`steady`] (another prompt's); things too small for the
//! fast tracker in [`held`], a tracker that kept a box its thing has left
//! in [`stayed_behind`] (one that let go of it, found something and let
//! go again, in [`let_go`]), whose a box is where a lost subject lies under a
//! tracked one, or where two prompts box one thing, in [`one_thing`]
//! (where those rules end, in [`spoken_for`] and [`seen_under`]; two
//! things that one look told apart, in [`known_apart`]),
//! what stands by without a subject in
//! [`bystanders`], things the detector finds only now and then in
//! [`flicker`], a whole measured stage in [`crowded`], and the rules
//! that must hold whatever the detector says in [`random`].

use std::collections::HashSet;

use ac_core::{Extent, Rect, SubjectId, TrackState};

use crate::testkit::*;
use crate::{Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore};

mod bystanders;
mod crowded;
mod extents;
mod flicker;
mod given_up;
mod held;
mod kept;
mod known_apart;
mod let_go;
mod one_thing;
mod own_score;
mod places;
mod random;
mod renewed;
mod same_pass;
mod seen_under;
mod set_aside;
mod slots;
mod spoken_for;
mod stayed_behind;
mod steady;

/// A store with room for `max` subjects.
fn capped(max: usize) -> SubjectStore {
    store_with(StoreConfig {
        max_subjects: max,
        ..StoreConfig::default()
    })
}

/// A detection with an explicit score.
fn scored(query: &str, bbox: Rect, score: f32) -> Detection {
    Detection {
        score,
        ..det(query, bbox)
    }
}

/// A detection of a whole person with an explicit score.
fn body(query: &str, bbox: Rect, score: f32) -> Detection {
    Detection {
        extent: Extent::Person,
        ..scored(query, bbox, score)
    }
}

/// The narrowest box the fast tracker starts on: 4 px at its working
/// width of 384.
const TRACKABLE: f64 = 4.0 / 384.0;

/// One detector pass at `now` seconds and the engine's part in the second
/// after it: a tracker start on a box narrower than [`TRACKABLE`] fails,
/// and every running tracker holds its subject where it is for the nine
/// frames that follow. Returns everything the store reported.
fn second(s: &mut SubjectStore, now: f64, dets: &[Detection]) -> Vec<StoreEvent> {
    second_unseen(s, now, dets, &[])
}

/// [`second`] while the subjects in `unseen` are out of sight: their
/// trackers find nothing in the frames that follow the pass. (That the
/// pass does not show them either is up to `dets`.)
fn second_unseen(
    s: &mut SubjectStore,
    now: f64,
    dets: &[Detection],
    unseen: &[SubjectId],
) -> Vec<StoreEvent> {
    let mut events = s.ingest_detections(t(now), dets);
    for e in &events {
        if let StoreEvent::NeedsTrackerStart { id, bbox, .. } = e
            && bbox.w < TRACKABLE
        {
            s.tracker_failed(*id);
        }
    }
    for frame in 1..10 {
        let at = t(now + 0.1 * f64::from(frame));
        let tracks: Vec<_> = s
            .records()
            .filter(|r| r.tracker_running && !unseen.contains(&r.id()))
            .map(|r| track(r.id(), r.subject.bbox))
            .collect();
        s.ingest_tracks(at, &tracks);
        events.extend(s.tick(at));
    }
    events
}

#[test]
fn repeated_detections_continue_the_same_subjects() {
    let mut s = store();
    let ev = s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.2, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    assert_eq!(created(&ev), vec![SubjectId(1), SubjectId(2)]);
    assert!(ev.contains(&StoreEvent::NeedsTrackerStart {
        id: SubjectId(1),
        bbox: person(0.2, 0.5),
        pts: t(0.0)
    }));
    for i in 1..=10 {
        let dx = 0.005 * i as f64;
        let ev = s.ingest_detections(
            t(0.5 * i as f64),
            // Reverse order: association must not depend on it.
            &[
                det("person", person(0.6 - dx, 0.5)),
                det("person", person(0.2 + dx, 0.5)),
            ],
        );
        assert!(created(&ev).is_empty(), "step {i}: {ev:?}");
        s.tick(t(0.5 * i as f64));
    }
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
    assert!((cx(&s, SubjectId(1)) - 0.25).abs() < 1e-9);
    assert!((cx(&s, SubjectId(2)) - 0.55).abs() < 1e-9);
}

#[test]
fn invalid_detections_are_ignored_and_edge_boxes_clipped() {
    let mut s = store();
    let bad = [
        scored("person", person(0.5, 0.5), 0.1),
        scored("person", person(0.5, 0.5), f32::NAN),
        scored("person", person(0.5, 0.5), 1.01),
        scored("person", person(0.5, 0.5), f32::INFINITY),
        scored("person", person(0.5, 0.5), f32::NEG_INFINITY),
        det("person", Rect::new(f64::NAN, 0.2, 0.1, 0.1)),
        det("person", Rect::new(0.2, 0.2, -0.1, 0.1)),
        det("person", Rect::new(1.2, 0.2, 0.1, 0.1)),
    ];
    assert!(s.ingest_detections(t(0.0), &bad).is_empty());
    assert!(s.ingest_detections(t(0.0), &[]).is_empty());
    let ev = s.ingest_detections(t(0.1), &[det("person", Rect::new(-0.05, 0.2, 0.1, 0.3))]);
    let bbox = s.get(created(&ev)[0]).unwrap().bbox;
    assert!(bbox.x == 0.0 && (bbox.w - 0.05).abs() < 1e-12);
}

/// A score is a probability. One above 1 is a model gone wrong: trusted,
/// it took the place of the best subject of its prompt, and nothing
/// could ever beat it for that slot again.
#[test]
fn a_score_out_of_range_is_no_detection() {
    // One slot, held by a guitar seen twice.
    let mut s = capped(1);
    let here = scored("guitar", person(0.2, 0.5), 0.9);
    for now in [0.0, 1.0] {
        s.ingest_detections(t(now), std::slice::from_ref(&here));
    }
    let there = |score: f32| scored("guitar", person(0.7, 0.5), score);
    for (now, score) in [(2.0, 1.5), (3.0, f32::INFINITY), (4.0, f32::MAX)] {
        let ev = s.ingest_detections(t(now), &[here.clone(), there(score)]);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        // Not even remembered: a later look at that place is the first.
        assert!(s.bystanders.is_empty(), "{score}");
    }
    // A score of exactly 1 is one, and beats 0.9 by the margin with the
    // second look.
    let pass = [here, there(1.0)];
    let ev = s.ingest_detections(t(5.0), &pass);
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    let ev = s.ingest_detections(t(6.0), &pass);
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(1)]
    );
    assert_eq!(created(&ev), vec![SubjectId(2)]);
}

/// Two people walk past each other at 0.1 frame widths per second and meet
/// at x = 0.5 at t = 2 s, observed only by a 5 Hz detector.
#[test]
fn crossing_subjects_keep_their_ids() {
    let mut s = store();
    let path = |start: f64, speed: f64, time: f64| person(start + speed * time, 0.5);
    for step in 0..=20 {
        let time = step as f64 * 0.2;
        let mut dets = vec![
            det("person", path(0.3, 0.1, time)),
            det("person", path(0.7, -0.1, time)),
        ];
        if step % 2 == 1 {
            dets.reverse();
        }
        let ev = s.ingest_detections(t(time), &dets);
        assert!(step == 0 || created(&ev).is_empty(), "step {step}");
        s.tick(t(time));
    }
    assert_eq!(s.len(), 2);
    assert!(
        (cx(&s, SubjectId(1)) - 0.7).abs() < 1e-9,
        "left walker ends right"
    );
    assert!(
        (cx(&s, SubjectId(2)) - 0.3).abs() < 1e-9,
        "right walker ends left"
    );
}

/// The same crossing seen by 30 Hz trackers and a 2 Hz detector whose
/// results arrive 0.2 s late.
#[test]
fn crossing_with_tracks_and_late_detections_keeps_ids() {
    let mut s = store();
    let path = |start: f64, speed: f64, time: f64| person(start + speed * time, 0.5);
    s.ingest_detections(
        t(0.0),
        &[
            det("person", path(0.3, 0.1, 0.0)),
            det("person", path(0.7, -0.1, 0.0)),
        ],
    );
    let (a, b) = (SubjectId(1), SubjectId(2));
    for frame in 1..=120 {
        let time = frame as f64 / 30.0;
        let tracks = [
            track(a, path(0.3, 0.1, time)),
            track(b, path(0.7, -0.1, time)),
        ];
        s.ingest_tracks(t(time), &tracks);
        if frame % 15 == 6 {
            let shot = (time - 0.2).max(0.0);
            let ev = s.ingest_detections(
                t(shot),
                &[
                    det("person", path(0.7, -0.1, shot)),
                    det("person", path(0.3, 0.1, shot)),
                ],
            );
            assert!(created(&ev).is_empty(), "frame {frame}: {ev:?}");
            let restarted = ev
                .iter()
                .any(|e| matches!(e, StoreEvent::NeedsTrackerStart { .. }));
            assert!(!restarted, "agreeing detections must not restart trackers");
        }
        assert!(s.tick(t(time)).is_empty());
    }
    assert!((cx(&s, a) - 0.7).abs() < 1e-9);
    assert!((cx(&s, b) - 0.3).abs() < 1e-9);
}

#[test]
fn drifted_tracker_is_restarted_from_the_detection() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.3, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    let (a, b) = (SubjectId(1), SubjectId(2));
    // B's tracker slides onto A while B stands still.
    s.ingest_tracks(
        t(0.2),
        &[track(a, person(0.3, 0.5)), track(b, person(0.31, 0.5))],
    );
    let ev = s.ingest_detections(
        t(0.5),
        &[
            det("person", person(0.3, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    assert!(created(&ev).is_empty());
    assert!(ev.contains(&StoreEvent::NeedsTrackerStart {
        id: b,
        bbox: person(0.6, 0.5),
        pts: t(0.5)
    }));
    assert!((cx(&s, b) - 0.6).abs() < 1e-9);
    assert!((cx(&s, a) - 0.3).abs() < 1e-9);
}

#[test]
fn a_twin_sitting_on_another_subject_is_lost_conservatively() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.3, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    let (a, b) = (SubjectId(1), SubjectId(2));
    // B walked out; its tracker latched onto A and stays confident.
    let mut lost_at = None;
    for frame in 1..=60 {
        let time = frame as f64 / 30.0;
        s.ingest_tracks(
            t(time),
            &[track(a, person(0.3, 0.5)), track(b, person(0.3, 0.5))],
        );
        if frame % 15 == 0 {
            let ev = s.ingest_detections(t(time), &[det("person", person(0.3, 0.5))]);
            assert!(!ev.contains(&StoreEvent::Lost { id: a }));
            if ev.contains(&StoreEvent::Lost { id: b }) {
                lost_at = Some(time);
            }
        }
    }
    assert_eq!(lost_at, Some(1.5), "lost after shadowing for lost_after");
    assert!(s.record(a).unwrap().is_tracking());
    assert!(!s.record(b).unwrap().tracker_running);
    // Its tracker ran to the end, on A's thing: nothing followed B.
    assert!(!s.record(b).unwrap().followed);
}

#[test]
fn protected_twins_are_not_demoted() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.3, 0.5)),
            det("person", person(0.6, 0.5)),
        ],
    );
    let b = SubjectId(2);
    s.set_protected(&HashSet::from([b]));
    for frame in 1..=90 {
        let time = frame as f64 / 30.0;
        s.ingest_tracks(
            t(time),
            &[
                track(SubjectId(1), person(0.3, 0.5)),
                track(b, person(0.3, 0.5)),
            ],
        );
        if frame % 15 == 0 {
            s.ingest_detections(t(time), &[det("person", person(0.3, 0.5))]);
        }
    }
    assert!(s.record(b).unwrap().is_tracking());
}

#[test]
fn lost_subject_is_recovered_under_the_same_id() {
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.4, 0.5))]);
    let id = SubjectId(1);
    s.tick(t(2.0));
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
    let ev = s.ingest_detections(t(5.0), &[det("person", person(0.42, 0.5))]);
    assert_eq!(
        ev,
        vec![
            StoreEvent::Recovered { id },
            StoreEvent::NeedsTrackerStart {
                id,
                bbox: person(0.42, 0.5),
                pts: t(5.0)
            },
        ]
    );
    let rec = s.record(id).unwrap();
    assert!(rec.is_tracking() && rec.lost_since.is_none() && rec.tracker_running);
    // Somebody far away, once the subject has been lost for a while, is
    // somebody new (`reidentify` covers a box that turns up sooner).
    s.tick(t(7.0));
    let ev = s.ingest_detections(t(12.0), &[det("person", person(0.9, 0.5))]);
    assert_eq!(created(&ev), vec![SubjectId(2)]);
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
}

#[test]
fn a_tracking_subject_wins_over_a_lost_one_in_the_same_place() {
    let mut s = store();
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.53, 0.5)),
            det("person", person(0.9, 0.5)),
        ],
    );
    let (lost, live) = (SubjectId(1), SubjectId(2));
    s.ingest_tracks(t(1.0), &[track(live, person(0.9, 0.5))]);
    s.tick(t(1.5));
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
    s.reacquire(live, person(0.535, 0.5), t(1.5)).unwrap();
    // The detection overlaps the lost subject a little more (IoU 0.82 vs
    // 0.74), but the tracking subject keeps it.
    let ev = s.ingest_detections(t(1.6), &[det("person", person(0.52, 0.5))]);
    assert_eq!(ev, vec![StoreEvent::Updated { id: live }]);
    assert_eq!(s.get(lost).unwrap().state, TrackState::Lost);
}

#[test]
fn late_detections_confirm_newer_tracks_and_stale_ones_only_confirm() {
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = SubjectId(1);
    s.ingest_tracks(t(1.0), &[track(id, person(0.32, 0.5))]);
    // Detection from t = 0.9 agrees: the newer tracked box is kept.
    let ev = s.ingest_detections(t(0.9), &[det("person", person(0.319, 0.5))]);
    assert_eq!(ev, vec![StoreEvent::Updated { id }]);
    assert!((cx(&s, id) - 0.32).abs() < 1e-9);
    // An operator fix at t = 2 outranks a detection computed at t = 1.5.
    s.reacquire(id, person(0.5, 0.5), t(2.0)).unwrap();
    let ev = s.ingest_detections(t(1.5), &[det("person", person(0.47, 0.5))]);
    assert_eq!(ev, vec![StoreEvent::Updated { id }]);
    assert!((cx(&s, id) - 0.5).abs() < 1e-9);
}

#[test]
fn a_late_detection_that_disagrees_restarts_the_tracker_at_its_own_pts() {
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.3, 0.5))]);
    let id = SubjectId(1);
    // The tracker drifts while the person stands still.
    s.ingest_tracks(t(1.0), &[track(id, person(0.37, 0.5))]);
    let ev = s.ingest_detections(t(0.9), &[det("person", person(0.3, 0.5))]);
    assert_eq!(
        ev,
        vec![
            StoreEvent::Updated { id },
            StoreEvent::NeedsTrackerStart {
                id,
                bbox: person(0.3, 0.5),
                pts: t(0.9)
            },
        ]
    );
    assert!((cx(&s, id) - 0.3).abs() < 1e-9);
    // The restarted tracker reports from the detection's frame onwards.
    assert_eq!(
        s.ingest_tracks(t(0.95), &[track(id, person(0.3, 0.5))])
            .len(),
        1
    );
}

#[test]
fn subjects_take_the_extent_of_their_newest_applied_detection() {
    let mut s = store();
    let id = SubjectId(1);
    let extent = |s: &SubjectStore| s.get(id).unwrap().extent;
    s.ingest_detections(t(0.0), &[person_det("person", person(0.4, 0.5))]);
    assert_eq!(extent(&s), Extent::Person, "created as a whole person");
    // Tracks and operator fixes move the box at the detected scale.
    s.ingest_tracks(t(0.5), &[track(id, person(0.41, 0.5))]);
    s.reacquire(id, person(0.42, 0.5), t(0.6)).unwrap();
    assert_eq!(extent(&s), Extent::Person);
    // A detection older than the anchor only confirms.
    s.ingest_detections(t(0.55), &[det("person", person(0.42, 0.5))]);
    assert_eq!(extent(&s), Extent::Person);
    // A newer one is what the box stands for now.
    s.ingest_detections(t(0.7), &[det("person", person(0.42, 0.5))]);
    assert_eq!(extent(&s), Extent::Object);
    // Recovery after loss applies its detection's extent too.
    s.tick(t(2.0));
    assert_eq!(s.get(id).unwrap().state, TrackState::Lost);
    s.ingest_detections(t(2.5), &[person_det("person", person(0.42, 0.5))]);
    assert_eq!(extent(&s), Extent::Person);
    // And so does a detection through an alias, once the subject answers
    // that query. (The alias itself only forms between equal extents; see
    // `extents`.)
    s.ingest_tracks(t(2.6), &[track(id, person(0.42, 0.5))]);
    s.ingest_detections(t(2.7), &[person_det("guitarist", person(0.42, 0.5))]);
    assert!(s.record(id).unwrap().answers(&q("guitarist")));
    assert_eq!(extent(&s), Extent::Person);
    s.ingest_tracks(t(2.8), &[track(id, person(0.42, 0.5))]);
    s.ingest_detections(t(2.9), &[det("guitarist", person(0.42, 0.5))]);
    assert_eq!(extent(&s), Extent::Object);
    assert_eq!(s.len(), 1);
}

#[test]
fn another_query_on_the_same_box_becomes_an_alias() {
    let mut s = store();
    s.ingest_detections(t(0.0), &[det("person", person(0.4, 0.5))]);
    let id = SubjectId(1);
    let ev = s.ingest_detections(t(0.5), &[det("speaker", person(0.41, 0.5))]);
    assert_eq!(
        ev,
        vec![
            StoreEvent::QueriesChanged { id },
            StoreEvent::Updated { id }
        ]
    );
    assert_eq!(s.len(), 1);
    let rec = s.record(id).unwrap();
    assert_eq!(rec.subject.query, q("person"));
    assert!(rec.aliases.contains(&q("speaker")));
    // From now on the alias query alone keeps the subject alive.
    for i in 2..=8 {
        let time = 0.5 * i as f64;
        let ev = s.ingest_detections(t(time), &[det("speaker", person(0.41, 0.5))]);
        assert_eq!(ev, vec![StoreEvent::Updated { id }]);
        assert!(s.tick(t(time)).is_empty());
    }
}

#[test]
fn prompts_finding_a_new_entity_together_admit_one_subject() {
    let mut s = store();
    let ev = s.ingest_detections(
        t(0.0),
        &[
            det("speaker", person(0.4, 0.5)),
            det("person", person(0.4, 0.5)),
        ],
    );
    assert_eq!(created(&ev), vec![SubjectId(1)]);
    let rec = s.record(SubjectId(1)).unwrap();
    assert_eq!(rec.subject.query, q("person"));
    assert!(rec.answers(&q("speaker")));
}

#[test]
fn nested_objects_stay_separate_and_duplicate_boxes_collapse() {
    let mut s = store();
    let player = Rect::new(0.3, 0.2, 0.2, 0.6);
    let guitar = Rect::new(0.35, 0.5, 0.1, 0.1);
    let twin = Rect::new(0.301, 0.2, 0.2, 0.6);
    let ev = s.ingest_detections(
        t(0.0),
        &[
            det("person", player),
            det("guitar", guitar),
            det("person", twin),
        ],
    );
    assert_eq!(created(&ev).len(), 2);
    assert!(s.records().all(|r| r.aliases.is_empty()));
}

#[test]
fn capacity_admits_the_best_scores_and_drops_the_rest() {
    let mut s = capped(2);
    let ev = s.ingest_detections(
        t(0.0),
        &[
            scored("person", person(0.1, 0.5), 0.5),
            scored("person", person(0.4, 0.5), 0.95),
            scored("person", person(0.7, 0.5), 0.7),
        ],
    );
    assert_eq!(created(&ev).len(), 2);
    let xs: Vec<f64> = s.subjects().map(|s| s.bbox.center().x).collect();
    assert_eq!(xs.len(), 2);
    assert!((xs[0] - 0.4).abs() < 1e-9 && (xs[1] - 0.7).abs() < 1e-9);
}

#[test]
fn admission_is_round_robin_across_queries() {
    let mut s = capped(3);
    let ev = s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.1, 0.5)),
            det("person", person(0.3, 0.5)),
            det("person", person(0.5, 0.5)),
            det("guitar", person(0.7, 0.2)),
            det("guitar", person(0.9, 0.2)),
        ],
    );
    let queries: Vec<String> = created(&ev)
        .into_iter()
        .map(|id| s.get(id).unwrap().query.0.clone())
        .collect();
    assert_eq!(queries, ["guitar", "person", "guitar"]);
}

#[test]
fn admission_favours_queries_with_fewer_subjects() {
    let mut s = capped(4);
    s.ingest_detections(
        t(0.0),
        &[
            det("person", person(0.1, 0.5)),
            det("person", person(0.3, 0.5)),
        ],
    );
    let ev = s.ingest_detections(
        t(0.5),
        &[
            det("person", person(0.1, 0.5)),
            det("person", person(0.3, 0.5)),
            det("person", person(0.5, 0.5)),
            det("drum", person(0.7, 0.2)),
            det("drum", person(0.9, 0.2)),
        ],
    );
    assert_eq!(created(&ev).len(), 2);
    assert!(
        created(&ev)
            .iter()
            .all(|&id| s.get(id).unwrap().query == q("drum"))
    );
}

#[test]
fn at_capacity_the_longest_lost_unretained_subject_is_evicted() {
    let mut s = capped(3);
    // Three people found by three looks 0.3 s apart, each three widths
    // from the one before: further than anyone walks in that time, so
    // each is new. No tracker ever reports.
    s.ingest_detections(t(0.0), &[det("person", person(0.1, 0.5))]);
    s.ingest_detections(t(0.3), &[det("person", person(0.4, 0.5))]);
    s.ingest_detections(t(0.6), &[det("person", person(0.7, 0.5))]);
    let (a, b, c) = (SubjectId(1), SubjectId(2), SubjectId(3));
    assert_eq!(ids(&s), vec![a, b, c]);
    // a was lost at 1 s and b at 1.3 s; c is still tracking.
    s.tick(t(1.5));
    assert_eq!(s.record(a).unwrap().lost_since, Some(t(1.0)));
    assert_eq!(s.record(b).unwrap().lost_since, Some(t(1.3)));
    assert_eq!(s.records().filter(|r| !r.is_tracking()).count(), 2);
    // The longest-lost subject is protected, so the next one goes.
    s.set_protected(&HashSet::from([a]));
    let ev = s.ingest_detections(t(1.55), &[det("person", person(0.9, 0.2))]);
    assert_eq!(
        ev[0],
        StoreEvent::Retired {
            id: b,
            reason: RetireReason::Evicted
        }
    );
    let d = SubjectId(4);
    assert_eq!(created(&ev), vec![d]);
    assert_eq!(ids(&s), vec![a, c, d]);
    // Later c (pinned) and d (not retained) are lost too: d is evicted.
    s.set_pinned(c, true).unwrap();
    s.tick(t(4.5));
    let ev = s.ingest_detections(t(4.5), &[det("person", person(0.5, 0.9))]);
    assert_eq!(retired(&ev), vec![d]);
    let e = SubjectId(5);
    assert_eq!(created(&ev), vec![e]);
    // Now only protected, pinned and tracking subjects remain: the
    // newcomer is dropped and nothing is retired.
    let ev = s.ingest_detections(t(4.6), &[det("person", person(0.3, 0.15))]);
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![a, c, e]);
}

#[test]
fn identical_inputs_replay_identically() {
    let run = || {
        let mut s = capped(3);
        let mut log = Vec::new();
        for i in 0..40 {
            let time = i as f64 * 0.25;
            let x = (i as f64 * 0.37).sin() * 0.3 + 0.5;
            log.extend(s.ingest_detections(
                t(time),
                &[
                    det("person", person(x, 0.5)),
                    det("guitar", person(1.0 - x, 0.4)),
                ],
            ));
            log.extend(s.tick(t(time)));
        }
        log
    };
    assert_eq!(run(), run());
}

/// A store with room for `max` subjects and the floor the studio uses with
/// people-first OWLv2 (0.15), whose person scores run about 0.15 to 0.3.
fn low_floor(max: usize) -> SubjectStore {
    store_with(StoreConfig {
        max_subjects: max,
        min_score: 0.15,
        ..StoreConfig::default()
    })
}

/// Ids retired with `reason` in `events`.
fn retired_for(events: &[StoreEvent], why: RetireReason) -> Vec<SubjectId> {
    events
        .iter()
        .filter_map(|e| match e {
            StoreEvent::Retired { id, reason } if *reason == why => Some(*id),
            _ => None,
        })
        .collect()
}

/// The empty stage: weak false people (audience heads, photos on the
/// screen) the detector keeps finding, so none is ever lost.
fn empty_stage() -> Vec<Detection> {
    vec![
        scored("person", person(0.1, 0.9), 0.22),
        scored("person", person(0.3, 0.9), 0.18),
        scored("person", person(0.5, 0.2), 0.20),
    ]
}

#[test]
fn a_performer_walking_onto_a_full_empty_stage_is_admitted() {
    let mut s = low_floor(3);
    let mut now = 0.0;
    for _ in 0..10 {
        s.ingest_detections(t(now), &empty_stage());
        s.tick(t(now));
        now += 1.0;
    }
    assert_eq!(s.len(), 3);
    assert!(s.records().all(|r| r.is_tracking()), "nothing is ever lost");
    // Someone walks on: a whole lit body outscores every false person.
    // One look takes nobody's slot, for it may be a fluke.
    let walk_on = |x: f64| {
        let mut pass = empty_stage();
        pass.push(scored("person", person(x, 0.5), 0.31));
        pass
    };
    let ev = s.ingest_detections(t(now), &walk_on(0.9));
    assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    s.tick(t(now));
    // The next look finds them a step further on, and they are framed.
    now += 1.0;
    let pass = walk_on(0.8);
    let ev = s.ingest_detections(t(now), &pass);
    // Admitted best first: 0.22 is 1, 0.20 is 2, 0.18 is 3.
    let weakest = SubjectId(3);
    assert_eq!(retired_for(&ev, RetireReason::Displaced), vec![weakest]);
    assert!(ev.contains(&StoreEvent::NeedsTrackerStop { id: weakest }));
    let newcomer = created(&ev);
    assert_eq!(newcomer, vec![SubjectId(4)]);
    assert!((cx(&s, SubjectId(4)) - 0.8).abs() < 1e-9);
    assert!(s.record(SubjectId(4)).unwrap().confirmed, "seen twice");
    // The displaced box keeps coming back, but beats no one: no churn.
    for _ in 0..10 {
        now += 1.0;
        let ev = s.ingest_detections(t(now), &pass);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
        s.tick(t(now));
    }
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2), SubjectId(4)]);
}

#[test]
fn a_newcomer_must_beat_a_subject_by_the_margin() {
    let mut s = low_floor(2);
    let held = [
        scored("person", person(0.1, 0.5), 0.30),
        scored("person", person(0.4, 0.5), 0.30),
    ];
    s.ingest_detections(t(0.0), &held);
    // Every look finds the two again, and someone else beside them.
    let with = |score: f32| {
        let mut pass = held.to_vec();
        pass.push(scored("person", person(0.8, 0.5), score));
        pass
    };
    let found = [1, 2].map(|id| StoreEvent::Updated { id: SubjectId(id) });
    for now in [0.5, 1.0] {
        let ev = s.ingest_detections(t(now), &with(0.34));
        assert_eq!(ev, found, "within the margin: {ev:?}");
    }
    let ev = s.ingest_detections(t(1.5), &with(0.36));
    assert_eq!(retired_for(&ev, RetireReason::Displaced).len(), 1);
    assert_eq!(created(&ev).len(), 1);
    // With a margin of 1 nothing is ever displaced on score.
    let mut s = store_with(StoreConfig {
        max_subjects: 1,
        min_score: 0.0,
        displace_margin: 1.0,
        ..StoreConfig::default()
    });
    s.ingest_detections(t(0.0), &[scored("person", person(0.1, 0.5), 0.0)]);
    let ev = s.ingest_detections(t(0.5), &[scored("person", person(0.8, 0.5), 0.99)]);
    assert!(ev.is_empty(), "{ev:?}");
}

#[test]
fn retained_subjects_are_never_displaced() {
    let mut s = low_floor(3);
    s.ingest_detections(t(0.0), &empty_stage());
    let (a, b, c) = (SubjectId(1), SubjectId(2), SubjectId(3));
    s.set_protected(&HashSet::from([a]));
    s.set_pinned(b, true).unwrap();
    // Hidden as well as pinned: still in the operator's hands, so it keeps
    // its slot (a subject that is only hidden gives its slot up; see
    // `set_aside`).
    s.set_pinned(c, true).unwrap();
    s.set_hidden(c, true).unwrap();
    let ev = s.ingest_detections(t(0.5), &[scored("person", person(0.8, 0.5), 0.9)]);
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![a, b, c]);
}

#[test]
fn a_prompt_with_no_subject_takes_its_fair_share_from_one_holding_every_slot() {
    let mut s = low_floor(3);
    s.ingest_detections(
        t(0.0),
        &[
            scored("person", person(0.1, 0.5), 0.6),
            scored("person", person(0.4, 0.5), 0.5),
            scored("person", person(0.7, 0.5), 0.7),
        ],
    );
    // A lectern on the empty stage scores lower than every person, but
    // "person" holds every slot. Its share is a slot somebody holds, so
    // one look does not get it, nor do two.
    let lectern = scored("lectern", person(0.9, 0.2), 0.4);
    for now in [0.5, 1.0] {
        let ev = s.ingest_detections(t(now), std::slice::from_ref(&lectern));
        assert!(ev.is_empty(), "{now}: {ev:?}");
    }
    let ev = s.ingest_detections(t(1.5), std::slice::from_ref(&lectern));
    assert_eq!(
        retired_for(&ev, RetireReason::Displaced),
        vec![SubjectId(3)],
        "the weakest (0.5) of the query holding the most"
    );
    let made = created(&ev);
    assert_eq!(made.len(), 1);
    assert_eq!(s.get(made[0]).unwrap().query, q("lectern"));
    // Seen three times before it had a subject: that subject needs no
    // further look.
    assert!(s.record(made[0]).unwrap().confirmed);
    // Two persons against one lectern is fair: a second, weaker lectern
    // displaces nothing, however long it stands there.
    let both = [lectern, scored("lectern", person(0.9, 0.6), 0.4)];
    for now in [2.0, 2.5, 3.0, 3.5] {
        let ev = s.ingest_detections(t(now), &both);
        assert!(created(&ev).is_empty() && retired(&ev).is_empty(), "{ev:?}");
    }
}

/// OWLv2 scores a named object 0.6 to 0.75 and a person 0.15 to 0.3. Two
/// guitars and two people hold the four slots, and every pass also finds a
/// third guitar and a third person.
#[test]
fn prompts_on_different_score_scales_do_not_take_turns_at_capacity() {
    let mut s = low_floor(4);
    let held = [
        scored("guitar", person(0.1, 0.3), 0.70),
        scored("guitar", person(0.3, 0.3), 0.65),
        scored("person", person(0.1, 0.8), 0.25),
        scored("person", person(0.3, 0.8), 0.20),
    ];
    let ev = s.ingest_detections(t(0.0), &held);
    // Round-robin, best first: guitar 0.70, person 0.25, guitar 0.65,
    // person 0.20.
    assert_eq!(created(&ev).len(), 4);
    let weak_guitar = SubjectId(3);
    assert_eq!(s.get(weak_guitar).unwrap().query, q("guitar"));
    let mut pass = held.to_vec();
    pass.push(scored("guitar", person(0.6, 0.3), 0.68));
    pass.push(scored("person", person(0.6, 0.8), 0.24));
    let mut now = 0.0;
    for i in 0..10 {
        now += 1.0;
        let ev = s.ingest_detections(t(now), &pass);
        assert!(
            created(&ev).is_empty() && retired(&ev).is_empty(),
            "pass {i}: {ev:?}"
        );
        s.tick(t(now));
    }
    assert_eq!(ids(&s), (1..=4).map(SubjectId).collect::<Vec<_>>());
    // A clearly better guitar takes the weakest guitar's place, not a
    // person's, and only once: the guitar it replaced beats no one.
    pass[4] = scored("guitar", person(0.6, 0.3), 0.75);
    now += 1.0;
    let ev = s.ingest_detections(t(now), &pass);
    assert_eq!(retired_for(&ev, RetireReason::Displaced), vec![weak_guitar]);
    assert_eq!(created(&ev), vec![SubjectId(5)]);
    for i in 0..10 {
        now += 1.0;
        let ev = s.ingest_detections(t(now), &pass);
        assert!(
            created(&ev).is_empty() && retired(&ev).is_empty(),
            "pass {i} after the swap: {ev:?}"
        );
        s.tick(t(now));
    }
    let people = s.subjects().filter(|x| x.query == q("person")).count();
    assert_eq!((s.len(), people), (4, 2));
}

#[test]
fn a_higher_score_on_another_prompt_displaces_no_one() {
    // One slot each: a second guitar outscores the person many times over,
    // but that says nothing across prompts, and one against one is fair.
    let mut s = low_floor(2);
    s.ingest_detections(
        t(0.0),
        &[
            scored("guitar", person(0.1, 0.3), 0.70),
            scored("person", person(0.1, 0.8), 0.20),
        ],
    );
    let ev = s.ingest_detections(t(1.0), &[scored("guitar", person(0.6, 0.3), 0.74)]);
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(ids(&s), vec![SubjectId(1), SubjectId(2)]);
}

#[test]
fn a_subject_admitted_in_this_batch_is_not_displaced_by_the_next_candidate() {
    let mut s = low_floor(1);
    // Round-robin admits "guitar" first (query order); the stronger
    // "person" candidate must not then throw it out within the same batch.
    let ev = s.ingest_detections(
        t(0.0),
        &[
            scored("guitar", person(0.2, 0.5), 0.4),
            scored("person", person(0.7, 0.5), 0.9),
        ],
    );
    assert_eq!(created(&ev).len(), 1);
    assert!(retired(&ev).is_empty());
    assert_eq!(s.get(created(&ev)[0]).unwrap().query, q("guitar"));
}
