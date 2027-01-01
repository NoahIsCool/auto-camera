//! Tests for [`SourceVision`]: detections that create subjects and start
//! trackers, following between detections, late answers about someone who
//! kept walking, the rule that detections vouch for existence (by time and
//! by passes), failed tracker starts and stale frames; in [`sure`], when a
//! subject counts as believed; in [`renewed`], a subject that changes its
//! look where it stands; in [`glimpsed`], faint boxes that speak for a
//! subject the detector did not find.

use super::*;
use ac_sources::SyntheticPattern;

mod glimpsed;
mod renewed;
mod stayed_behind;
mod sure;

/// The test source id.
fn source() -> SourceId {
    SourceId("cam".into())
}

/// Vision state with default tuning.
fn vision() -> SourceVision {
    SourceVision::new(
        source(),
        StoreConfig::default(),
        TemplateTrackerConfig::default(),
        Duration::from_secs(3),
    )
    .unwrap()
}

/// Ground-truth detections for `frame`.
fn truth(p: &SyntheticPattern, frame: &VideoFrame) -> Vec<ac_vision::Detection> {
    p.ground_truth(frame.pts)
        .into_iter()
        .map(|g| ac_vision::Detection {
            query: QueryId("person".into()),
            bbox: g.bbox,
            score: 0.9,
            extent: ac_core::Extent::Person,
        })
        .collect()
}

#[test]
fn detections_create_subjects_and_start_trackers() {
    let p = SyntheticPattern::new(320, 180, 30.0, 2).unwrap();
    let mut v = vision();
    let f0 = p.frame(&source(), 0);
    v.on_frame(&f0);
    let events = v.on_detections(&f0, Some(&f0), &truth(&p, &f0), &[QueryId("person".into())]);
    let created = events
        .iter()
        .filter(|e| matches!(e, StoreEvent::Created { .. }))
        .count();
    assert_eq!(created, 2);
    assert_eq!(v.store().len(), 2);
    assert_eq!(
        v.tracker.tracked().len() as u64 + v.stats().tracker_start_failures,
        2
    );
    assert_eq!(v.confidence(SubjectId(1)), 1.0);
    assert_eq!(v.stats().created, 2);
    let extent = v.store().get(SubjectId(1)).unwrap().extent;
    assert_eq!(extent, ac_core::Extent::Person, "the detector's extent");
}

#[test]
fn detections_of_removed_queries_are_ignored() {
    let p = SyntheticPattern::new(320, 180, 30.0, 2).unwrap();
    let mut v = vision();
    let f0 = p.frame(&source(), 0);
    let events = v.on_detections(&f0, None, &truth(&p, &f0), &[QueryId("other".into())]);
    assert!(events.is_empty());
    assert!(v.store().is_empty());
}

#[test]
fn subjects_are_followed_between_detections() {
    let p = SyntheticPattern::new(320, 180, 30.0, 1).unwrap();
    let mut v = vision();
    let q = [QueryId("person".into())];
    for seq in 0..90 {
        let f = p.frame(&source(), seq);
        v.on_frame(&f);
        if seq % 30 == 0 {
            v.on_detections(&f, Some(&f), &truth(&p, &f), &q);
        }
    }
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    let gt = p.ground_truth(p.frame_rate().pts(89))[0].bbox;
    assert!(subject.bbox.iou(&gt) > 0.3, "{:?} vs {gt:?}", subject.bbox);
    assert_eq!(v.stats().frames, 90);
}

#[test]
fn stale_and_repeated_frames_are_ignored() {
    let p = SyntheticPattern::new(64, 36, 30.0, 1).unwrap();
    let mut v = vision();
    v.on_frame(&p.frame(&source(), 5));
    assert!(v.on_frame(&p.frame(&source(), 5)).is_empty());
    assert!(v.on_frame(&p.frame(&source(), 3)).is_empty());
    assert_eq!(v.stats().frames, 1);
    assert_eq!(v.last_seq(), Some(5));
}

#[test]
fn subjects_without_observations_are_lost_then_reacquired() {
    let p = SyntheticPattern::new(320, 180, 30.0, 1).unwrap();
    let mut v = vision();
    let f0 = p.frame(&source(), 0);
    v.on_detections(&f0, None, &truth(&p, &f0), &[QueryId("person".into())]);
    // A flat grey frame two seconds later: the tracker has nothing to
    // hold on to, and with no detection the subject goes lost.
    let blank = VideoFrame::new(
        source(),
        60,
        Duration::from_secs(2),
        320,
        180,
        vec![128u8; 320 * 180 * 4].into(),
    )
    .unwrap();
    let events = v.on_frame(&blank);
    assert!(events.contains(&StoreEvent::Lost { id: SubjectId(1) }));
    let f = p.frame(&source(), 61);
    let gt = p.ground_truth(f.pts)[0].bbox;
    let events = v.reacquire(SubjectId(1), gt, &f).unwrap();
    assert!(events.contains(&StoreEvent::Recovered { id: SubjectId(1) }));
    assert!(matches!(
        v.reacquire(SubjectId(9), gt, &f),
        Err(StoreError::UnknownSubject(_))
    ));
}

#[test]
fn marking_an_area_retires_what_is_in_it_and_stops_its_tracker() {
    let p = SyntheticPattern::new(320, 180, 30.0, 2).unwrap();
    let mut v = vision();
    let f0 = p.frame(&source(), 0);
    v.on_frame(&f0);
    v.on_detections(&f0, Some(&f0), &truth(&p, &f0), &[QueryId("person".into())]);
    let mut tracked = v.tracker.tracked();
    tracked.sort();
    assert_eq!(tracked, vec![SubjectId(1), SubjectId(2)]);
    let first = v.store().get(SubjectId(1)).unwrap().bbox;
    let marked = IgnoredAreas::new(vec![first]).unwrap();
    assert_eq!(
        v.ignore(&marked),
        vec![
            StoreEvent::NeedsTrackerStop { id: SubjectId(1) },
            StoreEvent::Retired {
                id: SubjectId(1),
                reason: RetireReason::Ignored,
            },
        ]
    );
    assert_eq!(v.tracker.tracked(), vec![SubjectId(2)]);
    assert!(v.store().get(SubjectId(1)).is_none());
    assert_eq!(v.confidence(SubjectId(1)), 0.0, "nothing is kept of it");
    let by_reason = RetiredBy {
        ignored: 1,
        ..RetiredBy::default()
    };
    assert_eq!((v.stats().retired, v.stats().retired_by), (1, by_reason));
    // Said again, and with no areas: nothing more goes or is counted.
    assert!(v.ignore(&marked).is_empty());
    assert!(v.ignore(&IgnoredAreas::default()).is_empty());
    assert_eq!((v.stats().retired, v.stats().retired_by), (1, by_reason));
    assert_eq!(v.tracker.tracked(), vec![SubjectId(2)]);
    // The other is followed as before.
    let f1 = p.frame(&source(), 1);
    v.on_frame(&f1);
    assert!(v.store().get(SubjectId(2)).unwrap().state == ac_core::TrackState::Tracking);
}

#[test]
fn removing_the_query_retires_and_stops_trackers() {
    let p = SyntheticPattern::new(320, 180, 30.0, 2).unwrap();
    let mut v = vision();
    let f0 = p.frame(&source(), 0);
    let q = QueryId("person".into());
    v.on_detections(&f0, None, &truth(&p, &f0), std::slice::from_ref(&q));
    let events = v.remove_query(&q);
    assert!(v.store().is_empty());
    assert!(v.tracker.tracked().is_empty());
    assert_eq!(v.stats().retired, 2);
    let by_reason = RetiredBy {
        query_removed: 2,
        ..RetiredBy::default()
    };
    assert_eq!(v.stats().retired_by, by_reason);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, StoreEvent::NeedsTrackerStop { .. }))
    );
}

#[test]
fn a_failed_tracker_start_is_retried_by_a_later_detection() {
    let p = SyntheticPattern::new(320, 180, 30.0, 1).unwrap();
    let mut v = vision();
    let q = [QueryId("person".into())];
    // First seen on a flat (faded to grey) frame: the box has no texture,
    // so the tracker cannot start.
    let flat = VideoFrame::new(
        source(),
        0,
        Duration::ZERO,
        320,
        180,
        vec![40u8; 320 * 180 * 4].into(),
    )
    .unwrap();
    let f0 = p.frame(&source(), 0);
    let truth0 = truth(&p, &f0);
    v.on_frame(&flat);
    v.on_detections(&flat, Some(&flat), &truth0, &q);
    let id = SubjectId(1);
    assert_eq!(v.stats().tracker_start_failures, 1);
    assert!(v.tracker.tracked().is_empty());
    assert!(!v.store().record(id).unwrap().tracker_running);
    // The picture comes back and the detector agrees with the store's
    // prediction: the tracker is started rather than the box re-anchored.
    let f1 = p.frame(&source(), 1);
    v.on_frame(&f1);
    let events = v.on_detections(&f1, Some(&f1), &truth(&p, &f1), &q);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, StoreEvent::NeedsTrackerStart { id: i, .. } if *i == id)),
        "{events:?}"
    );
    assert_eq!(v.tracker.tracked(), vec![id]);
    assert!(v.store().record(id).unwrap().tracker_running);
    assert_eq!(v.stats().tracker_start_failures, 1);
    // From then on it follows the subject between detections.
    for seq in 2..20 {
        v.on_frame(&p.frame(&source(), seq));
    }
    let gt = p.ground_truth(p.frame_rate().pts(19))[0].bbox;
    let bbox = v.store().get(id).unwrap().bbox;
    assert!(bbox.iou(&gt) > 0.5, "{bbox:?} vs {gt:?}");
}

/// A 320 x 180 frame of smooth noise with a textured block whose left
/// edge is at `x` pixels: a walker the template tracker can tell from
/// the background.
fn walker_frame(seq: u64, x: usize) -> VideoFrame {
    let (w, h) = (320usize, 180usize);
    let noise = |x: usize, y: usize, seed: usize| {
        let v = (x / 7 * 31 + y / 7 * 17 + seed * 101) % 97;
        (v * 255 / 96) as u8
    };
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for px in 0..w {
            let inside = (x..x + 30).contains(&px) && (60..120).contains(&y);
            let v = if inside {
                noise((px - x) * 3, (y - 60) * 3, 5)
            } else {
                60 + noise(px, y, 1) / 4
            };
            data[(y * w + px) * 4..(y * w + px) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let pts = Duration::from_micros(33_333 * seq);
    VideoFrame::new(source(), seq, pts, w as u32, h as u32, data.into()).unwrap()
}

/// The walker's box when its left edge is at `x` pixels.
fn walker_box(x: usize) -> Rect {
    Rect::new(x as f64 / 320.0, 60.0 / 180.0, 30.0 / 320.0, 60.0 / 180.0)
}

#[test]
fn a_late_answer_about_someone_walking_is_followed_to_where_they_are() {
    // Three pixels a frame: three of the walker's widths a second.
    let x = |seq: u64| 20 + 3 * seq as usize;
    let q = [QueryId("person".into())];
    let late = |tracker: TemplateTrackerConfig| {
        let mut v = SourceVision::new(
            source(),
            StoreConfig::default(),
            tracker,
            Duration::from_secs(3),
        )
        .unwrap();
        // The stage is empty of subjects while the detector works on
        // frame 0; its answer arrives after frame 24.
        for seq in 0..=24 {
            v.on_frame(&walker_frame(seq, x(seq)));
        }
        let seen = walker_frame(0, x(0));
        let det = ac_vision::Detection {
            query: q[0].clone(),
            bbox: walker_box(x(0)),
            score: 0.9,
            extent: ac_core::Extent::Person,
        };
        v.on_detections(&seen, Some(&walker_frame(24, x(24))), &[det], &q);
        for seq in 25..=40 {
            v.on_frame(&walker_frame(seq, x(seq)));
        }
        v
    };
    let v = late(TemplateTrackerConfig::default());
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    let iou = subject.bbox.iou(&walker_box(x(40)));
    assert!(iou > 0.6, "{:?}, IoU {iou}", subject.bbox);
    assert!(v.confidence(SubjectId(1)) > 0.8);

    // Without the tracker's memory the same answer leaves the box
    // where the walker was, and the subject is lost.
    let forgetful = TemplateTrackerConfig {
        history_s: 0.0,
        ..TemplateTrackerConfig::default()
    };
    let v = late(forgetful);
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert!(subject.bbox.iou(&walker_box(x(40))) < 0.1, "{subject:?}");
    assert_eq!(subject.state, ac_core::TrackState::Lost);
}

#[test]
fn invalid_config_is_rejected() {
    let bad = StoreConfig {
        max_subjects: 0,
        ..StoreConfig::default()
    };
    let t = TemplateTrackerConfig::default();
    assert!(SourceVision::new(source(), bad, t, Duration::from_secs(3)).is_err());
}

/// A detection of the walker with its left edge at `x`.
fn walker_seen(x: usize) -> ac_vision::Detection {
    ac_vision::Detection {
        query: QueryId("person".into()),
        bbox: walker_box(x),
        score: 0.9,
        extent: ac_core::Extent::Person,
    }
}

/// Runs a performer who stands still at `x = 100` and is found by the
/// first pass only: a pass every `every` frames, `passes` of them in all,
/// then `tail` more frames. Returns the vision after it.
fn found_once(every: u64, passes: u64, tail: u64) -> SourceVision {
    let q = [QueryId("person".into())];
    let mut v = vision();
    let last = every * (passes - 1) + tail;
    for seq in 0..=last {
        let frame = walker_frame(seq, 100);
        v.on_frame(&frame);
        if seq % every == 0 && seq / every < passes {
            let found = if seq == 0 {
                vec![walker_seen(100)]
            } else {
                Vec::new()
            };
            v.on_detections(&frame, Some(&frame), &found, &q);
        }
    }
    v
}

#[test]
fn two_missed_passes_are_forgiven_at_a_slow_cadence() {
    // Three cameras on one model: this one gets a pass every 4.5 s, more
    // than the 3 s a subject may go undetected. Missed by the second and
    // the third pass, the performer is still followed.
    let v = found_once(135, 3, 130);
    assert_eq!(v.stats().unvouched_observations, 0);
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    assert!(subject.bbox.iou(&walker_box(100)) > 0.8);
}

#[test]
fn the_third_missed_pass_in_a_row_is_believed() {
    let v = found_once(135, 4, 60);
    assert!(v.stats().unvouched_observations > 0);
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Lost);
}

#[test]
fn at_a_fast_cadence_the_time_decides() {
    // A pass a second: three misses are within the 3 s, the fourth is not.
    let v = found_once(30, 4, 25);
    assert_eq!(v.stats().unvouched_observations, 0);
    let v = found_once(30, 5, 25);
    assert!(v.stats().unvouched_observations > 0);
}

/// A flat grey frame number `seq`: nothing for a tracker to hold on to.
fn blank(seq: u64) -> VideoFrame {
    let pts = Duration::from_micros(33_333 * seq);
    VideoFrame::new(
        source(),
        seq,
        pts,
        320,
        180,
        vec![128u8; 320 * 180 * 4].into(),
    )
    .unwrap()
}

/// The store keeps the slot of a lost subject for nobody when it was
/// followed: its tracker held it to the end, and the detector had found
/// it lately. A subject whose tracker this type stopped believing must
/// not count, and the default times of the two crates see to that.
#[test]
fn a_subject_the_detector_stopped_vouching_for_was_not_followed() {
    // Found by the first pass only, a pass a second. The fifth pass is
    // the first more than 3 s later: the tracker's boxes are withheld
    // from then on, and the subject is lost a second after the last.
    let v = found_once(30, 5, 45);
    assert!(v.stats().unvouched_observations > 0);
    let rec = v.store().record(SubjectId(1)).unwrap();
    assert_eq!(
        rec.lost_since,
        Some(Duration::from_micros(33_333 * 120 + 1_000_000))
    );
    assert!(!rec.followed);
    // So does a faster detector, whose first pass after the 3 s comes
    // sooner: every tenth of a second, and lost at 4.1 s.
    let v = found_once(3, 32, 45);
    let rec = v.store().record(SubjectId(1)).unwrap();
    assert_eq!(
        rec.lost_since,
        Some(Duration::from_micros(33_333 * 93 + 1_000_000))
    );
    assert!(!rec.followed);
    // Found by every pass, and then gone from the picture: the tracker
    // has nothing to hold, and its silence loses the subject.
    let q = [QueryId("person".into())];
    let mut v = vision();
    for seq in 0..=120 {
        let gone = seq >= 70;
        let frame = if gone {
            blank(seq)
        } else {
            walker_frame(seq, 100)
        };
        v.on_frame(&frame);
        if seq % 30 == 0 && !gone {
            v.on_detections(&frame, Some(&frame), &[walker_seen(100)], &q);
        }
    }
    assert_eq!(v.stats().unvouched_observations, 0);
    let rec = v.store().record(SubjectId(1)).unwrap();
    assert!(
        rec.lost_since.is_some() && rec.followed,
        "{:?}",
        rec.lost_since
    );
}

#[test]
fn a_long_silence_vouches_for_no_one() {
    // The detector was away for 20 s. Its first pass back does not find
    // the performer: few passes missed them, but far too much time.
    let v = found_once(600, 2, 45);
    assert!(v.stats().unvouched_observations > 0);
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Lost);
}
