//! Tests for the catch-up of subjects started on an old frame: the
//! detector's answer describes a frame that is many frames old when it
//! arrives, and the subject has to be found on the newest one.

use super::*;

/// A walker: a 64 px square that moves 6 px a frame to the right, which is
/// almost three of its own widths a second.
fn walker(seq: u64) -> Square {
    square(120.0 + 6.0 * seq as f64, 180.0, 64.0)
}

/// The walker's frame `seq`.
fn walking(seq: u64) -> VideoFrame {
    render(seq, Background::Noise, &[walker(seq)])
}

/// Gives `tracker`, which has no subjects, the walker's frames `frames`, as
/// the engine does while the detector is still working on one of them.
fn watch(tracker: &mut TemplateTracker, frames: std::ops::RangeInclusive<u64>) {
    for seq in frames {
        assert!(tracker.update(&walking(seq)).is_empty());
    }
}

/// A tracker without a memory.
fn forgetful() -> TemplateTracker {
    TemplateTracker::new(TemplateTrackerConfig {
        history_s: 0.0,
        ..TemplateTrackerConfig::default()
    })
    .unwrap()
}

#[test]
fn a_subject_started_on_an_old_frame_catches_up_with_a_walker() {
    let mut tracker = TemplateTracker::default();
    watch(&mut tracker, 0..=30);
    // The detector's answer about frame 0 arrives a second later.
    tracker
        .start(&walking(0), SubjectId(1), walker(0).rect())
        .unwrap();
    // Until the next frame the estimate is the detector's box.
    let seeded = tracker.observations()[0];
    assert!(dist(seeded.bbox.center(), walker(0).center()) < 1e-9);
    assert_eq!(tracker.catch_up_steps(), 0);
    let o = tracker.update(&walking(31))[0];
    let err = dist(o.bbox.center(), walker(31).center());
    assert!(
        err < 0.01 && o.confidence > 0.8,
        "error {err}, confidence {}",
        o.confidence
    );
    assert_eq!(tracker.catch_up_steps(), 12);
    // From there it is followed frame by frame, with no further catch-up.
    for seq in 32..50 {
        let o = tracker.update(&walking(seq))[0];
        let err = dist(o.bbox.center(), walker(seq).center());
        assert!(
            err < 0.006 && o.confidence > 0.8,
            "frame {seq}: error {err}, confidence {}",
            o.confidence
        );
    }
    assert_eq!(tracker.catch_up_steps(), 12);
}

#[test]
fn without_a_memory_the_same_walker_is_lost() {
    // The control for the test above: one step across the whole second.
    let mut tracker = forgetful();
    watch(&mut tracker, 0..=30);
    assert_eq!(tracker.frames_converted(), 0, "nothing to remember");
    tracker
        .start(&walking(0), SubjectId(1), walker(0).rect())
        .unwrap();
    let o = tracker.update(&walking(31))[0];
    assert!(o.confidence < 0.5, "confidence {}", o.confidence);
    assert!(dist(o.bbox.center(), walker(31).center()) > 0.1);
    assert_eq!(tracker.catch_up_steps(), 0);
}

#[test]
fn no_catch_up_steps_means_the_single_step() {
    let mut tracker = TemplateTracker::new(TemplateTrackerConfig {
        catch_up_steps: 0,
        ..TemplateTrackerConfig::default()
    })
    .unwrap();
    watch(&mut tracker, 0..=30);
    tracker
        .start(&walking(0), SubjectId(1), walker(0).rect())
        .unwrap();
    let o = tracker.update(&walking(31))[0];
    assert!(o.confidence < 0.5, "confidence {}", o.confidence);
    assert_eq!(tracker.catch_up_steps(), 0);
}

#[test]
fn a_start_on_a_remembered_frame_converts_nothing() {
    let mut tracker = TemplateTracker::default();
    let other = Square {
        seed: 3,
        ..square(500.0, 80.0, 48.0)
    };
    let scene = |seq: u64| render(seq, Background::Noise, &[walker(seq), other]);
    for seq in 0..=10 {
        tracker.update(&scene(seq));
    }
    assert_eq!(tracker.frames_converted(), 11);
    // Two subjects of one detection batch on frame 4.
    tracker
        .start(&scene(4), SubjectId(1), walker(4).rect())
        .unwrap();
    tracker
        .start(&scene(4), SubjectId(2), other.rect())
        .unwrap();
    assert_eq!(tracker.frames_converted(), 11);
    let obs = tracker.update(&scene(11));
    assert_eq!(tracker.frames_converted(), 12);
    // Frames 5 to 10 lie between; both subjects share the six steps.
    assert_eq!(tracker.catch_up_steps(), 6);
    assert!(dist(obs[0].bbox.center(), walker(11).center()) < 0.01);
    assert!(dist(obs[1].bbox.center(), other.center()) < 0.006);
    assert!(obs.iter().all(|o| o.confidence > 0.8), "{obs:?}");
}

#[test]
fn a_template_from_the_memory_matches_one_from_the_frame() {
    // The remembered frame is rounded to bytes; the subject it seeds
    // behaves like one seeded on the frame itself.
    let mut remembered = TemplateTracker::default();
    watch(&mut remembered, 0..=0);
    let mut fresh = forgetful();
    for t in [&mut remembered, &mut fresh] {
        t.start(&walking(0), SubjectId(1), walker(0).rect())
            .unwrap();
    }
    assert_eq!(remembered.frames_converted(), 1);
    assert_eq!(fresh.frames_converted(), 1);
    for seq in 1..20 {
        let (a, b) = (
            remembered.update(&walking(seq))[0],
            fresh.update(&walking(seq))[0],
        );
        assert!(dist(a.bbox.center(), b.bbox.center()) < 0.002, "{seq}");
        assert!((a.confidence - b.confidence).abs() < 0.02, "frame {seq}");
    }
}

#[test]
fn the_memory_outlives_the_subjects() {
    let mut tracker = TemplateTracker::default();
    watch(&mut tracker, 0..=5);
    tracker
        .start(&walking(5), SubjectId(1), walker(5).rect())
        .unwrap();
    for seq in 6..=10 {
        tracker.update(&walking(seq));
    }
    // The subject goes; the stage is empty for a while.
    tracker.stop(SubjectId(1));
    assert!(tracker.source().is_none());
    watch(&mut tracker, 11..=40);
    // The next answer is about frame 20.
    tracker
        .start(&walking(20), SubjectId(2), walker(20).rect())
        .unwrap();
    let o = tracker.update(&walking(41))[0];
    assert!(dist(o.bbox.center(), walker(41).center()) < 0.01);
    assert!(o.confidence > 0.8, "confidence {}", o.confidence);
    assert_eq!(tracker.catch_up_steps(), 12);
}

#[test]
fn a_still_subject_is_where_it_was_after_a_catch_up() {
    let mut tracker = TemplateTracker::default();
    let s = square(300.0, 180.0, 64.0);
    let frame = |seq: u64| render(seq, Background::Noise, &[s]);
    for seq in 0..=20 {
        tracker.update(&frame(seq));
    }
    tracker.start(&frame(0), SubjectId(1), s.rect()).unwrap();
    let o = tracker.update(&frame(21))[0];
    assert!(dist(o.bbox.center(), s.center()) < 0.003);
    assert!(o.confidence > 0.95, "confidence {}", o.confidence);
    assert!((o.bbox.w - s.rect().w).abs() < 0.01, "size held");
}

#[test]
fn a_subject_that_left_during_the_delay_is_not_put_on_something_else() {
    let mut tracker = TemplateTracker::default();
    // On stage for ten frames, then gone; a look-alike texture stands
    // elsewhere the whole time.
    let decoy = Square {
        seed: 11,
        ..square(520.0, 90.0, 64.0)
    };
    let frame = |seq: u64| {
        let mut squares = vec![decoy];
        if seq < 10 {
            squares.push(walker(seq));
        }
        render(seq, Background::Noise, &squares)
    };
    for seq in 0..=30 {
        tracker.update(&frame(seq));
    }
    tracker
        .start(&frame(0), SubjectId(1), walker(0).rect())
        .unwrap();
    let o = tracker.update(&frame(31))[0];
    assert!(o.confidence < 0.5, "confidence {}", o.confidence);
    assert!(dist(o.bbox.center(), decoy.center()) > 0.2, "{:?}", o.bbox);
}

#[test]
fn subjects_started_on_different_frames_each_catch_up() {
    let mut tracker = TemplateTracker::default();
    let other = |seq: u64| Square {
        seed: 5,
        ..square(560.0 - 5.0 * seq as f64, 280.0, 56.0)
    };
    let scene = |seq: u64| render(seq, Background::Noise, &[walker(seq), other(seq)]);
    for seq in 0..=30 {
        tracker.update(&scene(seq));
    }
    tracker
        .start(&scene(10), SubjectId(1), walker(10).rect())
        .unwrap();
    tracker
        .start(&scene(20), SubjectId(2), other(20).rect())
        .unwrap();
    let obs = tracker.update(&scene(31));
    assert!(dist(obs[0].bbox.center(), walker(31).center()) < 0.01);
    assert!(dist(obs[1].bbox.center(), other(31).center()) < 0.01);
    assert!(obs.iter().all(|o| o.confidence > 0.8), "{obs:?}");
    // Twenty frames between 10 and 31 give twelve steps, ten between 20
    // and 31 give ten.
    assert_eq!(tracker.catch_up_steps(), 22);
}

#[test]
fn an_up_to_date_subject_takes_no_catch_up_steps() {
    let mut tracker = TemplateTracker::default();
    watch(&mut tracker, 0..=3);
    tracker
        .start(&walking(3), SubjectId(1), walker(3).rect())
        .unwrap();
    // Frames skipped by a latest-frame mailbox were never given to the
    // tracker, so there is nothing to walk through.
    for seq in (6..40).step_by(3) {
        let o = tracker.update(&walking(seq))[0];
        assert!(dist(o.bbox.center(), walker(seq).center()) < 0.006);
    }
    assert_eq!(tracker.catch_up_steps(), 0);
}

#[test]
fn frames_of_another_source_are_no_ones_past() {
    let mut tracker = TemplateTracker::default();
    watch(&mut tracker, 0..=10);
    // With nothing tracked, the memory follows whichever source is shown.
    let elsewhere = SourceId("other".into());
    for seq in 11..=15 {
        let f = render_from(elsewhere.clone(), seq, Background::Noise, &[walker(seq)]);
        assert!(tracker.update(&f).is_empty());
    }
    // A subject of the first source: frame 5 is no longer remembered and
    // the other source's frames are not walked through.
    let before = tracker.frames_converted();
    tracker
        .start(&walking(5), SubjectId(1), walker(5).rect())
        .unwrap();
    assert_eq!(tracker.frames_converted(), before + 1);
    tracker.update(&walking(7));
    assert_eq!(tracker.catch_up_steps(), 0);
    // While it is bound, the other source's frames are ignored outright.
    let f = render_from(elsewhere, 16, Background::Noise, &[walker(16)]);
    assert!(tracker.update(&f).is_empty());
    let o = tracker.update(&walking(8))[0];
    assert!(dist(o.bbox.center(), walker(8).center()) < 0.006);
}

#[test]
fn the_memory_settings_are_validated_and_sized() {
    let d = TemplateTrackerConfig::default();
    for bad in [
        TemplateTrackerConfig {
            history_s: -1.0,
            ..d.clone()
        },
        TemplateTrackerConfig {
            history_s: f64::NAN,
            ..d.clone()
        },
        TemplateTrackerConfig {
            history_s: 10.5,
            ..d.clone()
        },
        TemplateTrackerConfig {
            catch_up_steps: 65,
            ..d.clone()
        },
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
    let secs = Duration::from_secs_f64;
    // The default already covers the engine's two seconds.
    assert_eq!(d.clone().covering(secs(2.0)).history_s, 2.5);
    assert_eq!(d.clone().covering(secs(4.0)).history_s, 4.5);
    assert_eq!(d.clone().covering(secs(60.0)).history_s, 10.0);
    let off = TemplateTrackerConfig {
        history_s: 0.0,
        ..d
    };
    assert_eq!(off.clone().covering(secs(4.0)).history_s, 0.0);
    assert!(off.validate().is_ok());
}
