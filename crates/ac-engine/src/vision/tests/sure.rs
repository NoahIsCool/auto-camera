//! [`SourceVision::is_sure`]: a subject is believed to be where its box
//! says while it is tracking, the detector vouches for it, and its tracker
//! (if one runs on it) reports with at least the confidence the store
//! takes. It is a yes or a no, the same for a fit of 0.5 and of 1.

use super::*;

/// The subject every test here is about.
const ID: SubjectId = SubjectId(1);

/// The query of every detection here.
fn person() -> [QueryId; 1] {
    [QueryId("person".into())]
}

#[test]
fn a_subject_its_tracker_follows_is_sure() {
    let p = SyntheticPattern::new(320, 180, 30.0, 1).unwrap();
    let mut v = vision();
    assert!(!v.is_sure(ID), "nobody yet");
    let f0 = p.frame(&source(), 0);
    v.on_frame(&f0);
    v.on_detections(&f0, Some(&f0), &truth(&p, &f0), &person());
    assert_eq!(v.tracker.tracked(), vec![ID]);
    assert!(v.is_sure(ID), "from the look that started its tracker");
    for seq in 1..40 {
        v.on_frame(&p.frame(&source(), seq));
        assert!(v.is_sure(ID), "frame {seq}");
    }
    assert!(!v.is_sure(SubjectId(2)), "nobody has that number");
}

#[test]
fn how_closely_the_tracker_fits_above_the_stores_line_makes_no_difference() {
    let p = SyntheticPattern::new(320, 180, 30.0, 1).unwrap();
    let mut v = vision();
    let f0 = p.frame(&source(), 0);
    v.on_frame(&f0);
    v.on_detections(&f0, Some(&f0), &truth(&p, &f0), &person());
    let floor = v.store().config().track_min_confidence;
    // The tracker's newest report, as the next frame would leave it.
    for (confidence, sure) in [
        (1.0, true),
        (0.8, true),
        (floor, true),
        (floor - 1e-6, false),
        (0.3, false),
        (0.0, false),
        (f32::NAN, false),
    ] {
        v.confidence.insert(ID, confidence);
        assert_eq!(v.is_sure(ID), sure, "{confidence}");
    }
}

#[test]
fn a_subject_no_tracker_runs_on_is_sure_by_the_detectors_looks_alone() {
    // A flat picture: the tracker cannot start on the box, and the subject
    // follows its detections alone (a microphone a few pixels wide does).
    let mut v = vision();
    let seen = [walker_seen(100)];
    for seq in 0..=230 {
        let frame = blank(seq);
        v.on_frame(&frame);
        // Found by a pass a second for four seconds, then no more.
        if seq % 30 == 0 && seq <= 120 {
            v.on_detections(&frame, Some(&frame), &seen, &person());
            assert!(v.tracker.tracked().is_empty(), "frame {seq}");
            assert!(v.stats().tracker_start_failures > 0);
        }
        let state = v.store().get(ID).unwrap().state;
        if seq <= 120 {
            assert_eq!(state, ac_core::TrackState::Tracking, "frame {seq}");
            assert!(v.is_sure(ID), "frame {seq}");
        } else {
            // Sure exactly as long as it is tracking: three seconds
            // without a look lose it (frame 210 is a hair under three
            // seconds after the last, at these frames' times).
            assert_eq!(
                v.is_sure(ID),
                state == ac_core::TrackState::Tracking,
                "frame {seq}"
            );
            assert_eq!(v.is_sure(ID), seq <= 210, "frame {seq}");
        }
    }
    assert_eq!(v.store().get(ID).unwrap().state, ac_core::TrackState::Lost);
    assert!(!v.is_sure(ID));
}

#[test]
fn a_subject_the_detector_no_longer_vouches_for_is_not_sure() {
    // Found by the first pass only, a pass a second. Three misses are
    // within the 3 s a subject may go undetected.
    let v = found_once(30, 4, 25);
    assert_eq!(v.stats().unvouched_observations, 0);
    assert!(v.is_sure(ID));
    // The fifth pass is the first more than 3 s later. The tracker fits
    // as well as ever and the store still has the subject as tracking,
    // for the second it gives a subject without reports; but nobody is
    // passing its reports on, and its box is where it was, not where the
    // subject is.
    let v = found_once(30, 5, 10);
    assert!(v.stats().unvouched_observations > 0);
    let subject = v.store().get(ID).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    assert!(v.confidence(ID) > 0.8, "{}", v.confidence(ID));
    assert!(!v.is_sure(ID));
    // And lost, it is not sure whatever else holds.
    let v = found_once(30, 5, 45);
    assert_eq!(v.store().get(ID).unwrap().state, ac_core::TrackState::Lost);
    assert!(!v.is_sure(ID));
}
