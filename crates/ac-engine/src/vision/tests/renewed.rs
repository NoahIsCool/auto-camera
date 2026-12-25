//! A subject that changes its look where it stands, played through the
//! tracker, the engine and the store on rendered frames: someone turns
//! round, and from one frame to the next the tracker's picture of them
//! no longer fits. The tracker says so itself (it is unsure, and the
//! subject is not believed); the detector finds them all the same, where
//! they were. That look gives the tracker a new picture
//! (`ac_subjects::associate`), and the subject is believed again from
//! the frame the answer arrives on, not lost a second later and started
//! again by the look after that.

use super::*;

/// Left edge of the place the subject stands on, in pixels.
const PLACE: usize = 100;

/// The first frame that shows the subject's other side.
const TURNED: u64 = 20;

/// The frame the second look is about, and the frame after which its
/// answer arrives.
const LOOK: (u64, u64) = (TURNED + 5, TURNED + 10);

/// The subject every test here is about.
const ID: SubjectId = SubjectId(1);

/// Frame `seq`: the backdrop of [`walker_frame`] and on [`PLACE`] a
/// block with one pattern before frame [`TURNED`] and another from it
/// on.
fn turning(seq: u64) -> VideoFrame {
    let (w, h) = (320usize, 180usize);
    let noise = |x: usize, y: usize, seed: usize| {
        let v = (x / 7 * 31 + y / 7 * 17 + seed * 101) % 97;
        (v * 255 / 96) as u8
    };
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for px in 0..w {
            let inside = (PLACE..PLACE + 30).contains(&px) && (60..120).contains(&y);
            let (dx, dy) = (px.wrapping_sub(PLACE), y.wrapping_sub(60));
            let v = match (inside, seq < TURNED) {
                (true, true) => noise(dx * 3, dy * 3, 5),
                (true, false) => noise(dy * 3 + 40, dx * 3 + 9, 23),
                (false, _) => 60 + noise(px, y, 1) / 4,
            };
            data[(y * w + px) * 4..(y * w + px) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let pts = Duration::from_micros(33_333 * seq);
    VideoFrame::new(source(), seq, pts, w as u32, h as u32, data.into()).unwrap()
}

/// What is known of the subject after one frame of [`play`].
struct After {
    /// The tracker's confidence.
    confidence: f32,
    /// Whether the subject is believed.
    sure: bool,
    /// The subject's state in the store.
    state: ac_core::TrackState,
    /// How well its box lies on the place it stands on.
    iou: f64,
    /// How many subjects the store has.
    subjects: usize,
    /// How many it has made.
    created: u64,
}

/// Plays [`turning`] up to frame `last`: what is known after each frame,
/// frame 0 first. The detector finds the subject on frame 0, at once,
/// and with `again` on the first frame of [`LOOK`], the answer arriving
/// after the second.
fn play(last: u64, again: bool) -> Vec<After> {
    let mut v = vision();
    let q = [QueryId("person".into())];
    let mut after = Vec::new();
    for seq in 0..=last {
        let frame = turning(seq);
        v.on_frame(&frame);
        if seq == 0 {
            v.on_detections(&frame, Some(&frame), &[walker_seen(PLACE)], &q);
        }
        if again && seq == LOOK.1 {
            v.on_detections(&turning(LOOK.0), Some(&frame), &[walker_seen(PLACE)], &q);
        }
        let subject = v.store().get(ID).unwrap();
        after.push(After {
            confidence: v.confidence(ID),
            sure: v.is_sure(ID),
            state: subject.state,
            iou: subject.bbox.iou(&walker_box(PLACE)),
            subjects: v.store().len(),
            created: v.stats().created,
        });
    }
    after
}

#[test]
fn the_tracker_lets_go_of_a_subject_that_turns_round() {
    let after = play(LOOK.1, false);
    // Followed and believed up to the frame before.
    for (seq, a) in after.iter().enumerate().take(TURNED as usize) {
        assert!(a.sure, "frame {seq}");
        assert!(a.confidence > 0.9, "frame {seq}: {}", a.confidence);
    }
    // The other side fits the picture too poorly for the store, on
    // every frame from the first: the subject is where it was, still
    // tracking, and not believed.
    let floor = StoreConfig::default().track_min_confidence;
    for (seq, a) in after.iter().enumerate().skip(TURNED as usize) {
        assert!(a.confidence < floor, "frame {seq}: {}", a.confidence);
        assert!(!a.sure, "frame {seq}");
        assert_eq!(a.state, ac_core::TrackState::Tracking, "frame {seq}");
        assert!(a.iou > 0.9, "frame {seq}: {}", a.iou);
    }
}

#[test]
fn the_look_that_finds_it_there_gives_the_tracker_a_new_picture() {
    // The look is about a frame on which the tracker had already let
    // go, and its box agrees with the subject's to the pixel. From the
    // frame its answer arrives on the subject is believed again, under
    // its number, with a tracker that fits what it now looks like.
    let after = play(LOOK.1 + 90, true);
    for (seq, a) in after.iter().enumerate().skip(LOOK.1 as usize) {
        assert_eq!((a.subjects, a.created), (1, 1), "frame {seq}");
        assert_eq!(a.state, ac_core::TrackState::Tracking, "frame {seq}");
        assert!(a.sure, "frame {seq}");
        assert!(a.confidence > 0.9, "frame {seq}: {}", a.confidence);
        assert!(a.iou > 0.9, "frame {seq}: {}", a.iou);
    }
    // Until then it was not, as without the look.
    for (seq, a) in after.iter().enumerate().take(LOOK.1 as usize) {
        assert_eq!(a.sure, (seq as u64) < TURNED, "frame {seq}");
    }
}

#[test]
fn without_a_look_the_subject_is_lost_when_the_store_has_waited() {
    // Nobody vouches for the subject once its tracker has let go: it is
    // lost one `lost_after` after the tracker's last word, as before.
    let lost_after = StoreConfig::default().lost_after;
    let frames = (lost_after.as_secs_f64() * 30.0).ceil() as usize;
    let last_word = TURNED as usize - 1;
    let after = play((last_word + frames + 1) as u64, false);
    let tracking = ac_core::TrackState::Tracking;
    assert_eq!(after[last_word + frames - 1].state, tracking);
    let end = &after[last_word + frames + 1];
    assert_eq!(end.state, ac_core::TrackState::Lost);
    assert!(!end.sure);
}
