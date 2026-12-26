//! The whole of a stay, played through the tracker, the engine and the
//! store on rendered frames: a walker's box is left behind on a piece of
//! stage that looks like them, the tracker takes it back, and the next
//! look takes the subject along to where the walker is.
//!
//! The stage is the one the footage showed (`ac_vision`'s tracker docs,
//! "Trust", and `ac_subjects::trail`, "Taken back"), reduced to what
//! makes the fault: a backdrop, a place on it that fits the walker's
//! picture fairly, and a walker who is on that place one frame and a
//! width and a half further on the next, faster than any tracker
//! follows.

use super::*;

/// Left edge of the place that looks like the walker, in pixels.
const GHOST: usize = 80;

/// Left edge of the walker after frame [`ARRIVED`], in pixels: a width
/// and a half beyond the look-alike.
const BEYOND: usize = 125;

/// The last frame on which the walker is on the look-alike.
const ARRIVED: u64 = 20;

/// The backdrop's share in the look-alike: the rest is the walker's own
/// pattern, so that it fits the walker's picture fairly and not well.
const FADE: f64 = 0.78;

/// Left edge of the walker on frame `seq`, in pixels: three pixels a
/// frame up to the look-alike, then at once beyond it.
fn walker_x(seq: u64) -> usize {
    if seq <= ARRIVED {
        GHOST - 3 * (ARRIVED - seq) as usize
    } else {
        BEYOND
    }
}

/// Frame `seq` of the stage: [`walker_frame`]'s backdrop and walker, and
/// under the walker the look-alike.
fn stage(seq: u64) -> VideoFrame {
    let (w, h) = (320usize, 180usize);
    let noise = |x: usize, y: usize, seed: usize| {
        let v = (x / 7 * 31 + y / 7 * 17 + seed * 101) % 97;
        (v * 255 / 96) as f64
    };
    let x = walker_x(seq);
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for px in 0..w {
            let rows = (60..120).contains(&y);
            let backdrop = 60.0 + noise(px, y, 1) / 4.0;
            let pattern = |left: usize| noise((px - left) * 3, (y - 60) * 3, 5);
            let v = if rows && (x..x + 30).contains(&px) {
                pattern(x)
            } else if rows && (GHOST..GHOST + 30).contains(&px) {
                pattern(GHOST) * (1.0 - FADE) + backdrop * FADE
            } else {
                backdrop
            };
            let v = v.round() as u8;
            data[(y * w + px) * 4..(y * w + px) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let pts = Duration::from_micros(33_333 * seq);
    VideoFrame::new(source(), seq, pts, w as u32, h as u32, data.into()).unwrap()
}

/// The frame the second look is about: the walker has been beyond the
/// look-alike for seven frames, and the tracker still vouches for its
/// box on it.
const LOOKED: u64 = 27;

/// The frame after which that look's answer arrives: the tracker has
/// taken its box back by then (on frame 28, the eighth on which the
/// picture in the box did not change).
const APPLIED: u64 = 34;

/// The prompt of the stage.
fn person() -> QueryId {
    QueryId("person".into())
}

/// A look that finds the walker with their left edge at `x` pixels.
fn seen_at(x: usize) -> ac_vision::Detection {
    ac_vision::Detection {
        query: person(),
        bbox: walker_box(x),
        score: 0.9,
        extent: ac_core::Extent::Person,
    }
}

/// Plays the stage up to frame `last` with the tracker tuned by
/// `tracker`. The detector finds the walker on frame 0, at once, and
/// again on frame [`LOOKED`], with the answer arriving after frame
/// [`APPLIED`].
fn play(tracker: TemplateTrackerConfig, last: u64) -> SourceVision {
    play_looks(tracker, last, &[(LOOKED, APPLIED)])
}

/// Plays the stage up to frame `last` with the tracker tuned by
/// `tracker`. The detector finds the walker on frame 0, at once, and on
/// the first frame of each pair of `looks`, with the answer arriving
/// after the second.
fn play_looks(tracker: TemplateTrackerConfig, last: u64, looks: &[(u64, u64)]) -> SourceVision {
    let mut v = SourceVision::new(
        source(),
        StoreConfig::default(),
        tracker,
        Duration::from_secs(3),
    )
    .unwrap();
    let q = [person()];
    for seq in 0..=last {
        let frame = stage(seq);
        v.on_frame(&frame);
        if seq == 0 {
            v.on_detections(&frame, Some(&frame), &[seen_at(walker_x(0))], &q);
        }
        for &(looked, _) in looks.iter().filter(|&&(_, applied)| applied == seq) {
            let found = seen_at(walker_x(looked));
            v.on_detections(&stage(looked), Some(&frame), &[found], &q);
        }
    }
    v
}

/// The tracker with the still-picture rule switched off.
fn trusting() -> TemplateTrackerConfig {
    TemplateTrackerConfig {
        still_steps: 0,
        ..TemplateTrackerConfig::default()
    }
}

#[test]
fn the_box_stays_on_the_look_alike_and_the_tracker_takes_it_back() {
    // Seven frames after the walker left, the tracker still vouches for
    // the place they left: it fits their picture fairly.
    let v = play(TemplateTrackerConfig::default(), LOOKED);
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert!(subject.bbox.iou(&walker_box(GHOST)) > 0.8, "{subject:?}");
    let sure = v.confidence(SubjectId(1));
    assert!((0.5..0.8).contains(&sure), "{sure}");
    assert!(v.is_sure(SubjectId(1)), "a fair fit is believed");

    // A frame later the picture there has not changed for eight steps,
    // and the tracker does not vouch for it any more. The store keeps
    // the box and the subject: nothing has said where the walker is. A
    // shot of that box is no longer a picture of the walker for certain.
    let v = play(TemplateTrackerConfig::default(), APPLIED - 1);
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert!(v.confidence(SubjectId(1)) < 0.5);
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    assert!(subject.bbox.iou(&walker_box(GHOST)) > 0.8, "{subject:?}");
    assert!(!v.is_sure(SubjectId(1)));

    // With the rule off it vouches for the look-alike for good.
    let v = play(trusting(), APPLIED - 1);
    let sure = v.confidence(SubjectId(1));
    assert!((0.5..0.8).contains(&sure), "{sure}");
}

#[test]
fn the_next_look_takes_the_subject_along_to_the_walker() {
    // The look is about a frame on which the tracker still vouched for
    // its box, a width and a half from where the look finds the walker.
    // The tracker has since taken that box back, to the frame the walker
    // left: the look reaches as far as someone walks in the time since.
    let v = play(TemplateTrackerConfig::default(), APPLIED + 12);
    assert_eq!(v.store().len(), 1, "{:?}", v.store());
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    let iou = subject.bbox.iou(&walker_box(BEYOND));
    assert!(iou > 0.6, "{:?}, IoU {iou}", subject.bbox);
    assert!(v.confidence(SubjectId(1)) > 0.8);
    assert!(v.is_sure(SubjectId(1)), "found again, believed again");
}

#[test]
fn without_the_rule_the_walker_gets_a_second_number() {
    // What the footage showed before the rule: the tracker vouches for
    // the look-alike, the look finds the walker more than a width from
    // it, and the walker is a new subject while the old one frames a
    // piece of stage.
    let v = play(trusting(), APPLIED + 12);
    assert_eq!(v.store().len(), 2, "{:?}", v.store());
    let left = v.store().get(SubjectId(1)).unwrap();
    assert!(left.bbox.iou(&walker_box(GHOST)) > 0.8, "{left:?}");
    let new = v.store().get(SubjectId(2)).unwrap();
    assert!(new.bbox.iou(&walker_box(BEYOND)) > 0.6, "{new:?}");
}

#[test]
fn a_look_from_before_the_stay_starts_the_tracker_again_without_undoing_the_rule() {
    // This look is about frame 19, when the tracker still had the
    // walker, and arrives after the tracker has let go. The tracker is
    // started again on that frame with a new picture and walks to the
    // present; on this stage nobody could follow the walker, so it comes
    // to stand on the look-alike once more. It knows that its box had
    // been moving before it was started again, takes the look-alike
    // back as before, and the subject is neither lost nor doubled.
    let early = (ARRIVED - 1, APPLIED);
    let v = play_looks(TemplateTrackerConfig::default(), APPLIED + 8, &[early]);
    assert_eq!(v.store().len(), 1, "{:?}", v.store());
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    assert!(v.confidence(SubjectId(1)) < 0.5);

    // So the next look, about a frame on which the walker is beyond the
    // look-alike, still takes the subject along.
    let late = (APPLIED + 6, APPLIED + 12);
    let v = play_looks(
        TemplateTrackerConfig::default(),
        APPLIED + 24,
        &[early, late],
    );
    assert_eq!(v.store().len(), 1, "{:?}", v.store());
    let subject = v.store().get(SubjectId(1)).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    let iou = subject.bbox.iou(&walker_box(BEYOND));
    assert!(iou > 0.6, "{:?}, IoU {iou}", subject.bbox);
    assert!(v.confidence(SubjectId(1)) > 0.8);
}
