//! Tests for the still-picture rule on rendered scenes ([`super::still`]).
//!
//! The scenery is a look-alike: a square with the subject's texture, half
//! faded, which fits the subject's template at about 0.78. That is enough
//! for the place the subject was last known at, and too little for the
//! template to learn from. The subject is a square that walks onto the
//! look-alike and is gone on the next frame, as a speaker is who walks on
//! while the tracker stays behind. What tells the look-alike from the
//! square is that nothing about it changes.

use super::*;

/// Where the look-alike is, in full-resolution pixels from the left.
const PLACE: f64 = 260.0;
/// The last frame that shows the subject.
const LAST: u64 = 20;

/// The look-alike at `cx`, faded by `fade`.
fn look_alike(cx: f64, fade: f64) -> Square {
    Square {
        fade,
        ..square(cx, 180.0, 64.0)
    }
}

/// The subject walks three pixels a frame onto the look-alike, covers it
/// on frame [`LAST`], and is gone after that.
fn walks_on_and_is_gone(seq: u64) -> Vec<Square> {
    let mut scene = vec![look_alike(PLACE, 0.5)];
    if seq <= LAST {
        scene.push(square(PLACE - 3.0 * (LAST - seq) as f64, 180.0, 64.0));
    }
    scene
}

/// Tracks subject 1, started on the last square of `scene(0)`, through the
/// frames `1..frames`: the observation of each, the first at index 0.
fn follow(
    config: TemplateTrackerConfig,
    frames: u64,
    scene: impl Fn(u64) -> Vec<Square>,
) -> Vec<TrackObservation> {
    let mut tracker = TemplateTracker::new(config).unwrap();
    let first = scene(0);
    let start = first.last().unwrap().rect();
    tracker
        .start(&render(0, Background::Flat, &first), SubjectId(1), start)
        .unwrap();
    (1..frames)
        .map(|seq| tracker.update(&render(seq, Background::Flat, &scene(seq)))[0])
        .collect()
}

/// The observation of frame `seq` in what [`follow`] returned.
fn of(obs: &[TrackObservation], seq: u64) -> TrackObservation {
    obs[seq as usize - 1]
}

/// The first frame whose observation takes something back.
fn first_unsure(obs: &[TrackObservation]) -> Option<u64> {
    let at = obs.iter().position(|o| o.unsure_since.is_some())?;
    Some(at as u64 + 1)
}

#[test]
fn a_box_left_on_a_look_alike_is_taken_back_after_eight_frames_of_one_picture() {
    let config = TemplateTrackerConfig::default();
    let obs = follow(config.clone(), 90, walks_on_and_is_gone);
    // The walk is followed.
    for seq in 1..=LAST {
        let o = of(&obs, seq);
        assert!(o.confidence > 0.9, "frame {seq}: {}", o.confidence);
        assert_eq!(o.unsure_since, None, "frame {seq}");
    }
    // The look-alike is believed at first: it is where the subject was.
    let told = first_unsure(&obs).expect("the picture never changed");
    for seq in LAST + 1..told {
        let o = of(&obs, seq);
        let fair = config.accept_score..config.update_score;
        assert!(
            fair.contains(&o.confidence),
            "frame {seq}: {}",
            o.confidence
        );
    }
    // Eight steps of one picture, after one or two in which the box
    // settled on it.
    assert!(
        (LAST + 8..=LAST + 10).contains(&told),
        "told on frame {told}"
    );
    // From then on every frame is uncertain and says since when: the
    // frame after the last that showed the subject.
    let since = of(&obs, told).unsure_since.unwrap();
    assert_eq!(since, FRAME_DT * (LAST as u32 + 1));
    let stood = of(&obs, told - 1).bbox;
    for seq in told..90 {
        let o = of(&obs, seq);
        assert_eq!(o.unsure_since, Some(since), "frame {seq}");
        assert!(o.confidence <= config.ambiguous_confidence, "frame {seq}");
        assert!(dist(o.bbox.center(), stood.center()) < 1e-3, "frame {seq}");
    }
}

/// Subject 1 on [`walks_on_and_is_gone`], started on the frame `first`
/// (after the frames before it were only remembered) and, with
/// `again`, started again on that frame where the tracker has it: the
/// observations of the frames from `again` or `first` on up to 60, the
/// first at index 0.
fn started(first: u64, again: Option<u64>) -> Vec<TrackObservation> {
    let frame = |seq: u64| render(seq, Background::Flat, &walks_on_and_is_gone(seq));
    let on = |seq: u64| walks_on_and_is_gone(seq).last().unwrap().rect();
    let mut tracker = TemplateTracker::new(TemplateTrackerConfig::default()).unwrap();
    for seq in 0..first {
        tracker.update(&frame(seq));
    }
    tracker
        .start(&frame(first), SubjectId(1), on(first))
        .unwrap();
    let from = again.unwrap_or(first);
    for seq in first + 1..=from {
        tracker.update(&frame(seq));
    }
    if again.is_some() {
        tracker.start(&frame(from), SubjectId(1), on(from)).unwrap();
    }
    (from + 1..60)
        .map(|seq| tracker.update(&frame(seq))[0])
        .collect()
}

#[test]
fn a_subject_started_again_keeps_what_its_box_did_before() {
    // Followed from frame 0 and started again on frame 18, two frames
    // before it covers the look-alike: it has walked a tenth of its
    // width since, and the walk before that still counts. The look-alike
    // is taken back as it is without the restart.
    let obs = started(0, Some(18));
    let told = first_unsure(&obs).expect("the picture never changed") + 18;
    assert!(
        (LAST + 8..=LAST + 10).contains(&told),
        "told on frame {told}"
    );
    let since = obs[(told - 19) as usize].unsure_since.unwrap();
    assert_eq!(since, FRAME_DT * (LAST as u32 + 1));
    // First started on frame 18, the subject has no walk to show, and
    // the look-alike is believed.
    let obs = started(18, None);
    assert_eq!(first_unsure(&obs), None);
    let fair = 0.5..0.8;
    assert!(obs[20..].iter().all(|o| fair.contains(&o.confidence)));
}

#[test]
fn with_the_rule_off_the_look_alike_is_the_subject_for_good() {
    let off = TemplateTrackerConfig {
        still_steps: 0,
        ..TemplateTrackerConfig::default()
    };
    let obs = follow(off.clone(), 150, walks_on_and_is_gone);
    for seq in LAST + 1..150 {
        let o = of(&obs, seq);
        assert!(o.confidence >= off.accept_score, "frame {seq}");
        assert_eq!(o.unsure_since, None, "frame {seq}");
    }
}

#[test]
fn a_subject_that_stops_and_stays_is_never_scenery() {
    // The same walk, and the subject stays on the look-alike in full
    // view: one picture, and a fit the template learns from.
    let stays = |seq: u64| {
        let x = PLACE - 3.0 * LAST.saturating_sub(seq) as f64;
        vec![look_alike(PLACE, 0.5), square(x, 180.0, 64.0)]
    };
    let obs = follow(TemplateTrackerConfig::default(), 150, stays);
    for (i, o) in obs.iter().enumerate() {
        assert!(o.confidence > 0.9, "frame {}: {}", i + 1, o.confidence);
        assert_eq!(o.unsure_since, None, "frame {}", i + 1);
    }
}

#[test]
fn a_thing_that_fits_fairly_and_never_moved_is_left_alone() {
    // Started on a square whose look then changes for good: half faded
    // from frame 1 on, and still where it was.
    let fades = |seq: u64| vec![look_alike(PLACE, if seq == 0 { 0.0 } else { 0.5 })];
    let config = TemplateTrackerConfig::default();
    let obs = follow(config.clone(), 150, fades);
    for (i, o) in obs.iter().enumerate() {
        let fair = config.accept_score..config.update_score;
        assert!(
            fair.contains(&o.confidence),
            "frame {}: {}",
            i + 1,
            o.confidence
        );
        assert_eq!(o.unsure_since, None, "frame {}", i + 1);
    }
    // Without the test for movement it is scenery like the other.
    let plain = TemplateTrackerConfig {
        still_travel: 0.0,
        ..config
    };
    let obs = follow(plain, 30, fades);
    let told = first_unsure(&obs).expect("one fair picture");
    assert!((8..=10).contains(&told), "told on frame {told}");
}

#[test]
fn a_jump_onto_a_look_alike_is_taken_back_from_the_jump_on() {
    // The subject stands for a second; then it is gone, and a look-alike
    // has come into view a width and a quarter beside it. A fit that the
    // frame before did not have is a move, and nothing else fits: the
    // box goes there.
    let wide = TemplateTrackerConfig {
        search_fraction: 1.5,
        max_search_radius: 48,
        ..TemplateTrackerConfig::default()
    };
    const JUMP: u64 = 31;
    let scene = |seq: u64| {
        if seq < JUMP {
            vec![square(200.0, 180.0, 64.0)]
        } else {
            vec![look_alike(280.0, 0.5)]
        }
    };
    let obs = follow(wide.clone(), 80, scene);
    let landed = of(&obs, JUMP);
    assert!(
        landed.confidence >= wide.accept_score,
        "{}",
        landed.confidence
    );
    assert!((landed.bbox.center().x - 280.0 / W as f64).abs() < 0.01);
    assert_eq!(landed.unsure_since, None, "a jump is believed at first");
    // Eight frames of one picture later the tracker takes it back, from
    // the jump on (or from the frame after, if the box settled then).
    let told = first_unsure(&obs).expect("the picture never changed");
    assert!(
        (JUMP + 8..=JUMP + 10).contains(&told),
        "told on frame {told}"
    );
    let since = of(&obs, told).unsure_since.unwrap();
    let jump = FRAME_DT * JUMP as u32;
    assert!((jump..=jump + FRAME_DT).contains(&since), "{since:?}");
    // With the rule off it stays the subject.
    let off = TemplateTrackerConfig {
        still_steps: 0,
        ..wide
    };
    assert_eq!(first_unsure(&follow(off, 80, scene)), None);
}

#[test]
fn a_picture_that_changes_is_trusted_again() {
    // Two seconds after the walk the look-alike changes a little, for
    // good. The frame that shows it is trusted, and so are the ones
    // after it: the box has not moved in the second before this run.
    const CHANGE: u64 = 80;
    let scene = |seq: u64| {
        if seq < CHANGE {
            walks_on_and_is_gone(seq)
        } else {
            vec![look_alike(PLACE, 0.55)]
        }
    };
    let config = TemplateTrackerConfig::default();
    let obs = follow(config.clone(), 160, scene);
    assert!(of(&obs, CHANGE - 1).unsure_since.is_some());
    for seq in CHANGE..160 {
        let o = of(&obs, seq);
        assert_eq!(o.unsure_since, None, "frame {seq}");
        assert!(o.confidence >= config.accept_score, "frame {seq}");
    }
}

#[test]
fn a_box_that_loses_the_look_alike_too_takes_nothing_back_for_that() {
    // A second after the walk the look-alike is gone as well. Nothing
    // fits any more: the steps are uncertain as they always were when
    // nothing fits, and say nothing about the frames before.
    const GONE: u64 = 50;
    let scene = |seq: u64| {
        if seq < GONE {
            walks_on_and_is_gone(seq)
        } else {
            Vec::new()
        }
    };
    let config = TemplateTrackerConfig::default();
    let obs = follow(config.clone(), 70, scene);
    assert!(of(&obs, GONE - 1).unsure_since.is_some());
    for seq in GONE..70 {
        let o = of(&obs, seq);
        assert_eq!(o.unsure_since, None, "frame {seq}");
        assert!(o.confidence < config.accept_score, "frame {seq}");
    }
}

#[test]
fn a_fit_too_weak_to_trust_is_not_called_scenery() {
    // Five frames after the walk the look-alike fades further and fits
    // at about 0.45 from then on, one picture in one place. A fit under
    // `accept_score` is uncertain as it is; it is no evidence of
    // scenery, and nothing is taken back for it.
    const FADES: u64 = LAST + 6;
    let scene = |seq: u64| {
        if seq < FADES {
            walks_on_and_is_gone(seq)
        } else {
            vec![look_alike(PLACE, 0.9)]
        }
    };
    let config = TemplateTrackerConfig::default();
    let obs = follow(config.clone(), 70, scene);
    assert_eq!(first_unsure(&obs), None);
    let weak = config.ambiguous_confidence + 0.1..config.accept_score;
    for seq in FADES..70 {
        let o = of(&obs, seq);
        assert!(
            weak.contains(&o.confidence),
            "frame {seq}: {}",
            o.confidence
        );
    }
}

#[test]
fn a_weak_frame_in_between_is_no_evidence_either_way() {
    // The stay on the look-alike, and on its fifth frame the look-alike
    // shows for once too faintly to be trusted. That frame is uncertain
    // by itself. It neither counts as one of the eight nor starts the
    // count again, and what is taken back begins where it would have.
    const FAINT: u64 = LAST + 5;
    let scene = |seq: u64| {
        if seq == FAINT {
            vec![look_alike(PLACE, 0.9)]
        } else {
            walks_on_and_is_gone(seq)
        }
    };
    let config = TemplateTrackerConfig::default();
    let plain = follow(config.clone(), 60, walks_on_and_is_gone);
    let obs = follow(config.clone(), 60, scene);
    let faint = of(&obs, FAINT);
    assert!(faint.confidence < config.accept_score);
    assert!(faint.confidence > config.ambiguous_confidence);
    assert_eq!(faint.unsure_since, None);
    let told = first_unsure(&obs).expect("the picture never changed");
    assert_eq!(Some(told), first_unsure(&plain).map(|at| at + 1));
    assert_eq!(of(&obs, told).unsure_since, of(&plain, told).unsure_since);
}

#[test]
fn how_far_a_tall_box_walked_is_measured_in_its_widths() {
    // The box is the left half of the subject: twice as tall as wide. In
    // its last second on screen the subject walks 24 pixels onto a
    // look-alike, three quarters of the box's width and three eighths of
    // its height, and is gone.
    const END: u64 = 30;
    let scene = |seq: u64| {
        let mut scene = vec![look_alike(PLACE, 0.8)];
        if seq <= END {
            scene.push(square(PLACE - 0.8 * (END - seq) as f64, 180.0, 64.0));
        }
        scene
    };
    let told = |config: TemplateTrackerConfig| {
        let mut tracker = TemplateTracker::new(config).unwrap();
        let first = scene(0);
        let whole = first.last().unwrap().rect();
        let half = Rect::new(whole.x, whole.y, whole.w / 2.0, whole.h);
        tracker
            .start(&render(0, Background::Flat, &first), SubjectId(1), half)
            .unwrap();
        let obs: Vec<_> = (1..70)
            .map(|seq| tracker.update(&render(seq, Background::Flat, &scene(seq)))[0])
            .collect();
        // What it stays on fits fairly, as scenery does.
        let fair = tracker.config().accept_score..tracker.config().update_score;
        let settled = of(&obs, END + 6).confidence;
        assert!(fair.contains(&settled), "{settled}");
        first_unsure(&obs)
    };
    // That is movement enough by half a width ...
    let config = TemplateTrackerConfig::default();
    let at = told(config.clone()).expect("three quarters of a width");
    assert!((END + 8..=END + 14).contains(&at), "told on frame {at}");
    // ... and too little by a whole one: the measure is the width.
    let more = TemplateTrackerConfig {
        still_travel: 1.0,
        ..config
    };
    assert_eq!(told(more), None);
}

#[test]
fn a_subject_started_again_starts_over() {
    let mut tracker = TemplateTracker::default();
    let scene = walks_on_and_is_gone;
    let first = scene(0);
    let start = first.last().unwrap().rect();
    tracker
        .start(&render(0, Background::Flat, &first), SubjectId(1), start)
        .unwrap();
    let mut last = None;
    for seq in 1..40 {
        last = Some(tracker.update(&render(seq, Background::Flat, &scene(seq)))[0]);
    }
    let last = last.unwrap();
    assert!(last.unsure_since.is_some());
    // Whoever started the subject puts it on the look-alike again: the
    // estimate is the given box, and nothing is taken back.
    let frame = render(40, Background::Flat, &scene(40));
    tracker.start(&frame, SubjectId(1), last.bbox).unwrap();
    assert_eq!(tracker.observations()[0].unsure_since, None);
    // It is a thing that never moved now, and fits its own picture well.
    for seq in 41..120 {
        let o = tracker.update(&render(seq, Background::Flat, &scene(seq)))[0];
        assert_eq!(o.unsure_since, None, "frame {seq}");
        assert!(o.confidence > 0.9, "frame {seq}: {}", o.confidence);
    }
}

/// Subject 1 walks onto the look-alike and its box is taken back there.
/// On frame `again` it is started again where the box is, and from the
/// next frame on the square itself stands there, which fits the new
/// picture (taken of its half-faded look-alike) only fairly: the
/// observations of the 90 frames after `again`, the first at index 0.
fn started_again_on_the_look_alike(again: u64) -> Vec<TrackObservation> {
    let mut tracker = TemplateTracker::default();
    let scene = |seq: u64| {
        if seq <= again {
            walks_on_and_is_gone(seq)
        } else {
            vec![square(PLACE, 180.0, 64.0)]
        }
    };
    let first = scene(0);
    let start = first.last().unwrap().rect();
    tracker
        .start(&render(0, Background::Flat, &first), SubjectId(1), start)
        .unwrap();
    let mut last = None;
    for seq in 1..again {
        last = Some(tracker.update(&render(seq, Background::Flat, &scene(seq)))[0]);
    }
    let last = last.unwrap();
    assert!(last.unsure_since.is_some());
    let frame = render(again, Background::Flat, &scene(again));
    tracker.start(&frame, SubjectId(1), last.bbox).unwrap();
    (again + 1..=again + 90)
        .map(|seq| tracker.update(&render(seq, Background::Flat, &scene(seq)))[0])
        .collect()
}

#[test]
fn a_subject_started_again_has_moved_as_its_box_did_before() {
    let config = TemplateTrackerConfig::default();
    let fair = config.accept_score..config.update_score;
    // Started again half a second after its walk, the subject is one
    // whose box has moved lately, restart or not. The square shows on
    // the frame after the restart, which moves the box by a fraction of
    // a pixel; from then on there is one fair picture in one place. It
    // is believed for eight frames and is scenery from the eighth frame
    // of the one picture on, since the frame that brought the box there.
    const SOON: u64 = LAST + 11;
    let obs = started_again_on_the_look_alike(SOON);
    for (i, o) in obs.iter().enumerate() {
        let seq = SOON + 1 + i as u64;
        if i < 8 {
            assert_eq!(o.unsure_since, None, "frame {seq}");
            assert!(
                fair.contains(&o.confidence),
                "frame {seq}: {}",
                o.confidence
            );
        } else {
            let since = FRAME_DT * (SOON as u32 + 1);
            assert_eq!(o.unsure_since, Some(since), "frame {seq}");
            assert!(o.confidence <= config.ambiguous_confidence, "frame {seq}");
        }
    }
    // Started again more than a second after the walk, its box has not
    // moved for as long as the rule looks back. It is a thing that was
    // still all along and fits fairly: it is left alone.
    const LATE: u64 = LAST + 32;
    let obs = started_again_on_the_look_alike(LATE);
    for (i, o) in obs.iter().enumerate() {
        let seq = LATE + 1 + i as u64;
        assert_eq!(o.unsure_since, None, "frame {seq}");
        assert!(
            fair.contains(&o.confidence),
            "frame {seq}: {}",
            o.confidence
        );
    }
}

#[test]
fn a_stale_frame_leaves_the_estimate_as_it_is_with_what_it_takes_back() {
    // A frame the subject is already on leaves the estimate as it is,
    // what it takes back included.
    let mut tracker = TemplateTracker::default();
    let scene = walks_on_and_is_gone;
    let first = scene(0);
    let start = first.last().unwrap().rect();
    tracker
        .start(&render(0, Background::Flat, &first), SubjectId(1), start)
        .unwrap();
    let mut last = None;
    for seq in 1..40 {
        last = Some(tracker.update(&render(seq, Background::Flat, &scene(seq)))[0]);
    }
    let again = tracker.update(&render(39, Background::Flat, &scene(39)))[0];
    assert_eq!(Some(again), last);
}
