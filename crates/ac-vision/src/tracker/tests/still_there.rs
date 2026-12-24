//! Tests for "still there" ([`place`](super::super::place)): a subject
//! that shows, where a frame it remembers had it, the picture it showed
//! then has not moved, whatever else fits. The scenes are those of
//! [`super::old_news`], with a double that moves: a second square with
//! the subject's texture.

use super::old_news::{holds, look_alike, scene, started_on, subject, wide};
use super::*;

#[test]
fn a_start_is_all_the_subject_remembers() {
    let s = subject(320.0);
    let frame = scene(3, &[s]);
    let mut tracker = TemplateTracker::default();
    tracker.start(&frame, SubjectId(1), s.rect()).unwrap();
    let track = &tracker.tracks[&SubjectId(1)];
    for remembered in [&track.anchor, &track.remembered, &track.waiting] {
        assert!(dist(remembered.center, s.center()) < 1e-9);
        assert_eq!(remembered.pts, frame.pts);
        assert!(Arc::ptr_eq(&remembered.pyramid, &track.anchor.pyramid));
    }
    assert!(dist(track.known, s.center()) < 1e-9);
}

#[test]
fn a_standing_subject_keeps_its_box_while_its_double_passes_behind() {
    // The double walks through the whole window behind the subject. To
    // the template it is a second subject: as good a fit, at places that
    // did not fit before.
    let s = subject(320.0);
    let double = |seq: u64| subject(200.0 + 3.0 * seq as f64);
    let mut tracker = started_on(&[double(0), s], s);
    for seq in 1..=80 {
        let o = tracker.update(&scene(seq, &[double(seq), s]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
}

#[test]
fn a_standing_subject_is_certain_whatever_comes_to_fit_beside_it() {
    // The square to the right turns into the subject's look-alike over
    // forty frames: nothing the subject remembers has seen it fit.
    let s = subject(320.0);
    let turning = |seq: u64| Square {
        fade: (1.0 - 0.025 * seq as f64).max(0.0),
        ..look_alike()
    };
    let mut tracker = started_on(&[turning(0), s], s);
    for seq in 1..=45 {
        let o = tracker.update(&scene(seq, &[turning(seq), s]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
}

#[test]
fn a_standing_subject_gets_its_box_back_at_rest_when_its_double_has_passed_in_front() {
    // In front, the double covers the subject and carries the box along:
    // nothing tells the tracker that what moved off was not the subject.
    // On the first frame on which the subject's place shows again what it
    // showed when the subject was started, the box is back on it, without
    // the speed of the ride.
    let s = subject(320.0);
    let double = |seq: u64| subject(220.0 + 2.0 * seq as f64);
    let mut tracker = started_on(&[s, double(0)], s);
    let mut carried = 0;
    for seq in 1..=90 {
        let o = tracker.update(&scene(seq, &[s, double(seq)]))[0];
        // The double touches the subject on frames 27 to 73.
        if (double(seq).cx - s.cx).abs() >= s.side {
            assert!(holds(&o, s), "frame {seq}: {o:?}");
        } else if o.confidence >= 0.5 && dist(o.bbox.center(), s.center()) > 0.02 {
            carried += 1;
        }
        if seq == 74 {
            let velocity = tracker.tracks[&SubjectId(1)].velocity;
            assert_eq!(velocity, (0.0, 0.0));
        }
    }
    assert!(carried >= 10, "the box was carried off: {carried} frames");
}

#[test]
fn a_place_outside_the_window_is_not_asked() {
    // The subject walks off, to the right or downwards, and is followed.
    // Then its double appears exactly where the subject stood on the
    // frame it was started on: that place shows what it showed then. It
    // is outside the window, by less than the window's width, and the
    // subject that was followed keeps its box.
    for (dx, dy) in [(4.0, 0.0), (0.0, 4.0)] {
        let walker = |seq: u64| {
            let steps = seq.min(25) as f64;
            square(200.0 + dx * steps, 100.0 + dy * steps, 48.0)
        };
        let mut tracker = started_on(&[walker(0)], walker(0));
        for seq in 1..=40 {
            let o = if seq > 30 {
                tracker.update(&scene(seq, &[walker(0), walker(seq)]))[0]
            } else {
                tracker.update(&scene(seq, &[walker(seq)]))[0]
            };
            assert!(holds(&o, walker(seq)), "({dx}, {dy}) frame {seq}: {o:?}");
        }
    }
}

#[test]
fn a_subject_that_walked_and_stands_is_still_there_by_the_frame_it_remembers() {
    // The subject walks from where it was started and stands. The start
    // frame knows nothing of its new place; the remembered frame, some
    // frames old, does from frame 28 on. Then the double passes behind.
    let s = |seq: u64| subject(250.0 + 4.0 * seq.min(20) as f64);
    let double = |seq: u64| subject(100.0 + 4.0 * seq.saturating_sub(30) as f64);
    let config = TemplateTrackerConfig {
        settle_s: 0.2,
        ..wide()
    };
    let mut tracker = TemplateTracker::new(config).unwrap();
    tracker
        .start(&scene(0, &[double(0), s(0)]), SubjectId(1), s(0).rect())
        .unwrap();
    for seq in 1..=110 {
        let o = tracker.update(&scene(seq, &[double(seq), s(seq)]))[0];
        assert!(holds(&o, s(seq)), "frame {seq}: {o:?}");
    }
}

/// A tracker with the [`wide`] window whose subjects remember a frame
/// after `settle_s` seconds, subject 1 started on `s` alone at frame 0.
fn settling(settle_s: f64, s: Square) -> TemplateTracker {
    let config = TemplateTrackerConfig { settle_s, ..wide() };
    let mut tracker = TemplateTracker::new(config).unwrap();
    tracker
        .start(&scene(0, &[s]), SubjectId(1), s.rect())
        .unwrap();
    tracker
}

/// The report of a subject that stood beside the square `beside` from
/// frame 1 on, and on frame `step` has stepped aside, to `moved`, with the
/// square now looking as `then` does. The start frame saw neither square.
fn stepping_aside(
    settle_s: f64,
    step: u64,
    (beside, then): (Square, Square),
    moved: Square,
) -> TrackObservation {
    let s = subject(320.0);
    let mut tracker = settling(settle_s, s);
    for seq in 1..step {
        let o = tracker.update(&scene(seq, &[beside, s]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
    tracker.update(&scene(step, &[then, moved]))[0]
}

#[test]
fn a_look_alike_is_old_news_once_a_remembered_frame_has_seen_it() {
    // The look-alike comes into view on frame 1, beside a subject that
    // stands. The remembered frame is a frame of 0.2 to 0.4 s ago, of 6 to
    // 12 frames: frame 7 is the first to wait, and is remembered from the
    // match on frame 14 on. Up to there the subject remembers nothing
    // that shows the look-alike, and a step aside has a rival.
    let (twin, moved) = (look_alike(), subject(330.0));
    for (step, rival) in [(14, true), (15, false)] {
        let o = stepping_aside(0.2, step, (twin, twin), moved);
        assert_eq!(o.confidence <= 0.3, rival, "{step}: {o:?}");
        assert_eq!(holds(&o, moved), !rival, "{step}: {o:?}");
    }
    // Without a wait the frame of the trusted match before the last is
    // remembered: frame 1 from the match on frame 2 on.
    for (step, rival) in [(2, true), (3, false)] {
        let o = stepping_aside(0.0, step, (twin, twin), moved);
        assert_eq!(o.confidence <= 0.3, rival, "{step}: {o:?}");
        assert_eq!(holds(&o, moved), !rival, "{step}: {o:?}");
    }
}

#[test]
fn one_frame_that_knows_a_place_is_enough() {
    // The start frame saw nothing where the square is, the remembered
    // frame did. The square shows the same picture as then, though the
    // template fits it better than it did by more than the margin:
    let (twin, moved) = (look_alike(), subject(330.0));
    let off = Square { fade: 0.29, ..twin };
    let o = stepping_aside(0.2, 15, (off, twin), moved);
    assert!(holds(&o, moved), "{o:?}");
    // or the template fitted it then as well as now, though it no longer
    // shows the same picture.
    let changed = |q: Square| Square { fade: 0.4, ..q };
    let o = stepping_aside(0.2, 15, (twin, changed(twin)), changed(moved));
    assert!(o.confidence >= 0.5, "{o:?}");
    assert!(dist(o.bbox.center(), moved.center()) < 0.006, "{o:?}");
}

#[test]
fn a_clock_that_starts_over_does_not_stop_the_remembering() {
    // The source's clock jumps back on frame 16 (a clip that plays again)
    // while the subject stands. The look-alike has been in view since
    // frame 12: frame 7, the remembered one, has not seen it, and frame
    // 14, in waiting, has. A frame in waiting from the old clock has not
    // stood its time and is dropped; frames of the new clock wait and are
    // remembered as before, frame 16 from the match on frame 23 on.
    let (s, moved) = (subject(320.0), subject(330.0));
    let frame = |seq: u64, squares: &[Square]| {
        let mut frame = scene(seq, squares);
        if seq >= 16 {
            frame.pts = FRAME_DT * (seq - 16) as u32;
        }
        frame
    };
    for (step, rival) in [(23, true), (24, false)] {
        let mut tracker = settling(0.2, s);
        for seq in 1..step {
            let o = if seq < 12 {
                tracker.update(&frame(seq, &[s]))[0]
            } else {
                tracker.update(&frame(seq, &[look_alike(), s]))[0]
            };
            assert!(holds(&o, s), "frame {seq}: {o:?}");
        }
        let o = tracker.update(&frame(step, &[look_alike(), moved]))[0];
        assert_eq!(o.confidence <= 0.3, rival, "{step}: {o:?}");
        assert_eq!(holds(&o, moved), !rival, "{step}: {o:?}");
    }
}

#[test]
fn a_subject_that_is_still_there_is_reported_with_the_fit_of_its_template() {
    // The subject's look turns slowly into another, and the template
    // learns it. Then its place shows again what it showed on the frame
    // the subject was started on. By that frame the subject is there; but
    // the report is how well the template fits, and a fit below
    // `accept_score` moves nothing.
    let s = subject(320.0);
    let turned = |seq: u64| Square {
        fade: (seq as f64 / 50.0).min(1.0),
        ..s
    };
    let mut tracker = started_on(&[s], s);
    for seq in 1..=55 {
        let o = tracker.update(&scene(seq, &[turned(seq)]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
    let o = tracker.update(&scene(56, &[s]))[0];
    assert!(o.confidence < 0.5, "{o:?}");
    // At the left edge of the frame the box cannot be enlarged, and the
    // fit of the first stage is the one reported: for a subject whose
    // look has changed a little, a good fit and not a perfect one.
    let edge = subject(24.0);
    let changed = Square { fade: 0.25, ..edge };
    let mut tracker = started_on(&[edge], edge);
    let o = tracker.update(&scene(1, &[changed]))[0];
    assert!(o.confidence > 0.8 && o.confidence < 0.99, "{o:?}");
}

#[test]
fn a_subject_that_is_still_there_is_put_where_its_template_fits_best() {
    // To the correlation a picture stays the same over a small move. The
    // threshold is low here, so that a subject three working pixels from
    // where it was started still shows "the same picture" at that place.
    // It is still there, and its box is put on the template's best fit
    // near the place, not on the placement the start frame had.
    let config = TemplateTrackerConfig {
        same_picture: 0.3,
        ..wide()
    };
    let px = W as f64 / config.work_width as f64;
    let s = subject(320.0);
    for (dx, dy) in [(3.0, 0.0), (0.0, 3.0), (-3.0, 0.0), (0.0, -3.0)] {
        let moved = square(s.cx + dx * px, s.cy + dy * px, s.side);
        let mut tracker = TemplateTracker::new(config.clone()).unwrap();
        tracker
            .start(&scene(0, &[s]), SubjectId(1), s.rect())
            .unwrap();
        let o = tracker.update(&scene(1, &[moved]))[0];
        // Found by standing still: the subject has no speed after it.
        let velocity = tracker.tracks[&SubjectId(1)].velocity;
        assert_eq!(velocity, (0.0, 0.0), "({dx}, {dy})");
        assert!(o.confidence > 0.99, "({dx}, {dy}): {o:?}");
        let (at, truth) = (o.bbox.center(), moved.center());
        let off = (
            (at.x - truth.x) * W as f64 / px,
            (at.y - truth.y) * H as f64 / px,
        );
        assert!(
            off.0.abs().max(off.1.abs()) < 0.25,
            "({dx}, {dy}): {off:?} working pixels off"
        );
    }
}

#[test]
fn the_remembered_frame_is_not_believed_about_scenery() {
    // The box is on the look-alike, and so are the frames the subject
    // remembers of its own steps: put there by hand, because no step
    // leads there. The frame the subject was started on knows the place
    // for scenery. With the subject out of the picture nothing is
    // believed, although the place shows what it showed a moment ago.
    let s = subject(320.0);
    let both = [look_alike(), s];
    let mut tracker = started_on(&both, s);
    tracker.update(&scene(1, &both));
    let track = tracker.tracks.get_mut(&SubjectId(1)).unwrap();
    let there = Reference {
        center: look_alike().center(),
        ..track.waiting.clone()
    };
    (track.center, track.known) = (there.center, there.center);
    (track.remembered, track.waiting) = (there.clone(), there);
    for seq in 2..6 {
        let o = tracker.update(&scene(seq, &[look_alike()]))[0];
        assert!(o.confidence <= 0.3, "frame {seq}: {o:?}");
    }
    // When the subject shows where it was started, the box is back on it.
    let o = tracker.update(&scene(6, &both))[0];
    assert!(holds(&o, s), "{o:?}");
}
