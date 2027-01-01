//! Glimpses vouch: a pass that does not find a subject but has a faint
//! box of its prompt where it stands speaks for it as a detection does
//! ([`SourceVision::on_seen`]), and changes nothing else about it.

use super::*;

/// The subject every test here is about.
const ID: SubjectId = SubjectId(1);

/// The prompt of the performer.
fn person() -> [QueryId; 1] {
    [QueryId("person".into())]
}

/// The walker's box at `x` as a faint box of `query`: one that scored
/// under its threshold.
fn faint(query: &str, x: usize) -> ac_vision::Detection {
    ac_vision::Detection {
        query: QueryId(query.into()),
        score: 0.1,
        ..walker_seen(x)
    }
}

/// The PTS of frame `seq`.
fn pts(seq: u64) -> Duration {
    Duration::from_micros(33_333 * seq)
}

/// Runs a performer who stands still at `x = 100`, with a pass every
/// `every` frames: the first two find them, and every later one misses
/// them and hands over the faint boxes that `faint` gives for the pass's
/// number, with `live` as the prompts there still are. `passes` in all,
/// then `tail` more frames. Returns the vision after it.
fn paced(
    every: u64,
    passes: u64,
    tail: u64,
    faint: impl Fn(u64) -> Vec<ac_vision::Detection>,
    live: &[QueryId],
) -> SourceVision {
    let mut v = vision();
    let last = every * (passes - 1) + tail;
    for seq in 0..=last {
        let frame = walker_frame(seq, 100);
        v.on_frame(&frame);
        let pass = seq / every;
        if seq % every == 0 && pass < passes {
            if pass < 2 {
                v.on_seen(&frame, Some(&frame), &[walker_seen(100)], &[], &person());
            } else {
                v.on_seen(&frame, Some(&frame), &[], &faint(pass), live);
            }
        }
    }
    v
}

/// [`paced`] with a pass a second.
fn missed_after_two(
    passes: u64,
    tail: u64,
    faint: impl Fn(u64) -> Vec<ac_vision::Detection>,
    live: &[QueryId],
) -> SourceVision {
    paced(30, passes, tail, faint, live)
}

/// A faint box of the performer's prompt on them, from every pass.
fn always(_: u64) -> Vec<ac_vision::Detection> {
    vec![faint("person", 100)]
}

/// No faint box from any pass.
fn never(_: u64) -> Vec<ac_vision::Detection> {
    Vec::new()
}

/// Found by two passes and missed by the ten after them: with a faint box
/// on them from each, the performer is followed and believed throughout.
/// Without, the sixth pass is the first more than 3 s after their last
/// finding, and they are lost a second later.
#[test]
fn a_subject_glimpsed_by_every_pass_stays_vouched_for() {
    let v = missed_after_two(12, 25, always, &person());
    assert_eq!(v.stats().unvouched_observations, 0);
    assert_eq!(v.stats().glimpses, 10);
    let subject = v.store().get(ID).unwrap();
    assert_eq!(subject.state, ac_core::TrackState::Tracking);
    assert!(
        subject.bbox.iou(&walker_box(100)) > 0.8,
        "{:?}",
        subject.bbox
    );
    assert!(v.is_sure(ID));
    let rec = v.store().record(ID).unwrap();
    assert_eq!(rec.last_detected, pts(30), "a glimpse is no detection");
    assert_eq!(rec.last_glimpsed, Some(pts(330)));

    let v = missed_after_two(12, 25, never, &person());
    assert!(v.stats().unvouched_observations > 0);
    assert_eq!(v.stats().glimpses, 0);
    let rec = v.store().record(ID).unwrap();
    assert_eq!(rec.subject.state, ac_core::TrackState::Lost);
    assert_eq!(rec.lost_since, Some(pts(150) + Duration::from_secs(1)));
    assert!(!v.is_sure(ID));
}

/// When the glimpses stop, the rule runs from the last one as it runs
/// from a last detection: glimpsed until the pass at 5 s, the performer is
/// vouched for through the pass at 8 s, the pass at 9 s is the first more
/// than 3 s later, and a second after it they are lost. Not as followed:
/// the detector last *found* them at 1 s.
#[test]
fn after_the_last_glimpse_the_rule_runs_as_after_a_last_detection() {
    let until_five = |pass: u64| if pass <= 5 { always(pass) } else { never(pass) };
    let v = missed_after_two(9, 25, until_five, &person());
    assert_eq!(
        v.stats().unvouched_observations,
        0,
        "through the pass at 8 s"
    );
    assert!(v.is_sure(ID));
    assert_eq!(v.stats().glimpses, 4);

    let v = missed_after_two(10, 10, until_five, &person());
    assert!(v.stats().unvouched_observations > 0);
    assert!(!v.is_sure(ID), "not believed from the pass at 9 s on");
    assert_eq!(
        v.store().get(ID).unwrap().state,
        ac_core::TrackState::Tracking
    );

    let v = missed_after_two(10, 45, until_five, &person());
    let rec = v.store().record(ID).unwrap();
    assert_eq!(rec.subject.state, ac_core::TrackState::Lost);
    assert_eq!(rec.lost_since, Some(pts(270) + Duration::from_secs(1)));
    assert!(!rec.followed);
    assert_eq!(rec.last_glimpsed, Some(pts(150)));
}

/// Only a faint box of the subject's own prompt, where the subject
/// stands, speaks for it.
#[test]
fn a_faint_box_elsewhere_or_of_another_prompt_vouches_for_no_one() {
    let both = [QueryId("person".into()), QueryId("guitar".into())];
    let elsewhere = |_| vec![faint("person", 200), faint("person", 10)];
    let another = |_| vec![faint("guitar", 100)];
    for (what, v) in [
        ("elsewhere", missed_after_two(12, 25, elsewhere, &both)),
        ("another prompt", missed_after_two(12, 25, another, &both)),
    ] {
        assert_eq!(v.stats().glimpses, 0, "{what}");
        assert!(v.stats().unvouched_observations > 0, "{what}");
        let state = v.store().get(ID).unwrap().state;
        assert_eq!(state, ac_core::TrackState::Lost, "{what}");
        assert_eq!(v.store().len(), 1, "{what}: a faint box makes no subject");
    }
}

/// Faint boxes of a prompt that is no longer among the studio's are
/// dropped like its detections.
#[test]
fn faint_boxes_of_a_prompt_that_is_gone_do_not_count() {
    let others = [QueryId("guitar".into())];
    let v = missed_after_two(12, 25, always, &others);
    assert_eq!(v.stats().glimpses, 0);
    assert!(v.stats().unvouched_observations > 0);
    assert_eq!(v.store().get(ID).unwrap().state, ac_core::TrackState::Lost);
}

/// What a pass saw is its detections when it has no faint boxes: the same
/// events, and the same state after them.
#[test]
fn a_pass_without_faint_boxes_is_applied_as_its_detections() {
    let (mut seen, mut detected) = (vision(), vision());
    for seq in 0..=90 {
        let frame = walker_frame(seq, 100);
        assert_eq!(seen.on_frame(&frame), detected.on_frame(&frame));
        if seq % 30 == 0 {
            let found = [walker_seen(100)];
            let a = seen.on_seen(&frame, Some(&frame), &found, &[], &person());
            let b = detected.on_detections(&frame, Some(&frame), &found, &person());
            assert_eq!(a, b, "frame {seq}");
        }
    }
    assert_eq!(seen.stats(), detected.stats());
    assert_eq!(format!("{seen:?}"), format!("{detected:?}"));
}

/// A glimpse tells no event, moves no box, starts no tracker and leaves
/// the tracker's confidence alone: the faint box lies half a width aside
/// of where the tracker has the performer, and they stay where they were.
#[test]
fn a_glimpse_is_no_event_and_moves_nothing() {
    let mut v = missed_after_two(2, 29, never, &person());
    let frame = walker_frame(60, 100);
    v.on_frame(&frame);
    let before = v.store().record(ID).unwrap().clone();
    let (tracked, confidence) = (v.tracker.tracked(), v.confidence(ID));
    let stats = v.stats();
    let aside = faint("person", 108);
    assert!(aside.bbox.iou(&before.subject.bbox) > 0.3);

    let events = v.on_seen(&frame, Some(&frame), &[], &[aside], &person());

    assert!(events.is_empty(), "{events:?}");
    let mut want = before;
    want.last_glimpsed = Some(pts(60));
    assert_eq!(*v.store().record(ID).unwrap(), want);
    assert_eq!(v.tracker.tracked(), tracked);
    assert_eq!(v.confidence(ID), confidence);
    let now = v.stats();
    assert_eq!(
        (now.glimpses, now.detection_batches),
        (1, stats.detection_batches + 1)
    );
    assert_eq!(now.tracker_start_failures, stats.tracker_start_failures);
    assert_eq!(now.created, stats.created);
}

/// A subject no tracker runs on (the picture is flat, as a microphone a
/// few pixels wide is to a tracker) is placed by the detector's looks
/// alone and lost three seconds after the last. A glimpse is such a
/// look's word: found by two passes and glimpsed by the six after them,
/// it is tracking and believed until three seconds after the last.
#[test]
fn a_subject_without_a_tracker_is_kept_by_its_glimpses() {
    let run = |glimpsed: bool| {
        let mut v = vision();
        let mut sure = Vec::new();
        for seq in 0..=330 {
            let frame = blank(seq);
            v.on_frame(&frame);
            let pass = seq / 30;
            if seq % 30 == 0 && pass < 2 {
                v.on_seen(&frame, Some(&frame), &[walker_seen(100)], &[], &person());
            } else if seq % 30 == 0 && pass < 8 {
                let faint = if glimpsed { always(pass) } else { never(pass) };
                v.on_seen(&frame, Some(&frame), &[], &faint, &person());
            }
            assert!(v.tracker.tracked().is_empty(), "frame {seq}");
            let tracking = v.store().get(ID).unwrap().state == ac_core::TrackState::Tracking;
            assert_eq!(v.is_sure(ID), tracking, "frame {seq}");
            sure.push(tracking);
        }
        (v, sure)
    };
    // The last frame on which it is tracking: a hair under three seconds
    // after its last look, at these frames' times.
    let last_sure = |sure: &[bool]| sure.iter().rposition(|&s| s).unwrap() as u64;

    let (v, sure) = run(true);
    assert_eq!(v.stats().glimpses, 6);
    assert_eq!(
        last_sure(&sure),
        210 + 90,
        "three seconds after the glimpse at 7 s"
    );
    let (v, sure) = run(false);
    assert_eq!(v.stats().glimpses, 0);
    assert_eq!(
        last_sure(&sure),
        30 + 90,
        "three seconds after the finding at 1 s"
    );
}

/// A detector that takes over three seconds a pass is given three passes
/// in a row before its silence is believed, and a glimpse breaks the row
/// as a finding does. With a pass every hundred frames: found by the
/// first two and glimpsed by the next two, the performer is believed
/// through the two misses after them, and not from the third on. Never
/// glimpsed, two misses are taken and the third is believed.
#[test]
fn a_slow_detectors_three_misses_count_from_the_last_glimpse() {
    let twice = |pass: u64| if pass <= 3 { always(pass) } else { never(pass) };
    let v = paced(100, 6, 90, twice, &person());
    assert_eq!(v.stats().glimpses, 2);
    assert_eq!(v.stats().unvouched_observations, 0, "two misses");
    assert!(v.is_sure(ID));
    let v = paced(100, 7, 10, twice, &person());
    assert!(v.stats().unvouched_observations > 0, "the third miss");
    assert!(!v.is_sure(ID));

    let v = paced(100, 4, 90, never, &person());
    assert_eq!(v.stats().unvouched_observations, 0, "two misses");
    let v = paced(100, 5, 10, never, &person());
    assert!(v.stats().unvouched_observations > 0, "the third miss");
}

/// A box that the pass found around the whole group passes nobody over:
/// the performer stands inside it, the pass did not find them, and the
/// faint box on them is their glimpse, as it is when the pass found
/// nothing. (Who is passed over is the store's rule and tested there.)
#[test]
fn a_performer_inside_a_group_the_pass_found_is_still_glimpsed() {
    let group = ac_vision::Detection {
        bbox: Rect::new(85.0 / 320.0, 30.0 / 180.0, 60.0 / 320.0, 120.0 / 180.0),
        ..walker_seen(100)
    };
    let run = |found: &[ac_vision::Detection]| {
        let mut v = missed_after_two(2, 29, never, &person());
        let frame = walker_frame(60, 100);
        v.on_frame(&frame);
        v.on_seen(
            &frame,
            Some(&frame),
            found,
            &[faint("person", 100)],
            &person(),
        );
        let rec = v.store().record(ID).unwrap();
        assert_eq!(rec.last_detected, pts(30), "the pass did not find them");
        (rec.last_glimpsed, v.stats().glimpses)
    };
    assert_eq!(run(&[]), (Some(pts(60)), 1));
    assert_eq!(run(std::slice::from_ref(&group)), (Some(pts(60)), 1));
}

/// A box that a pass found of a prompt that is gone says nothing, as a
/// faint box of it says nothing: the performer answers "person" and
/// "singer", and a "singer" box found on them under the store's floor
/// speaks for them only while that prompt is still there.
#[test]
fn a_found_box_of_a_prompt_that_is_gone_says_nothing() {
    let both = [QueryId("person".into()), QueryId("singer".into())];
    let as_singer = |score: f32| ac_vision::Detection {
        query: QueryId("singer".into()),
        score,
        ..walker_seen(100)
    };
    let run = |live: &[QueryId]| {
        let mut v = vision();
        for seq in 0..=60 {
            let frame = walker_frame(seq, 100);
            v.on_frame(&frame);
            if seq == 0 || seq == 30 {
                let found = [walker_seen(100), as_singer(0.9)];
                v.on_seen(&frame, Some(&frame), &found, &[], &both);
            }
            if seq == 60 {
                v.on_seen(&frame, Some(&frame), &[as_singer(0.32)], &[], live);
            }
        }
        let rec = v.store().record(ID).unwrap();
        assert_eq!(rec.last_detected, pts(30), "the pass did not find them");
        v.stats().glimpses
    };
    assert_eq!(run(&both), 1, "while the prompt is there its box speaks");
    assert_eq!(run(&person()), 0);
}

/// A pass's glimpses are taken after its detections. The performer's
/// tracker has strayed thirty pixels from where the passes found them.
/// The pass at frame 60 finds them there again, which puts the subject
/// back, and has a faint box where the tracker had strayed to. That box
/// lay on the subject's box until the detection was applied, and it is no
/// glimpse: the pass found them.
#[test]
fn a_subject_the_pass_found_is_not_glimpsed_by_it() {
    let mut v = vision();
    for seq in 0..60u64 {
        let frame = walker_frame(seq, 100 + seq.saturating_sub(30) as usize);
        v.on_frame(&frame);
        if seq == 0 || seq == 30 {
            v.on_seen(&frame, Some(&frame), &[walker_seen(100)], &[], &person());
        }
    }
    let frame = walker_frame(60, 130);
    v.on_frame(&frame);
    let strayed = v.store().get(ID).unwrap().bbox;
    let (found, aside) = (walker_seen(100), faint("person", 130));
    assert!(
        aside.bbox.iou(&strayed) > 0.3,
        "where the tracker strayed to"
    );
    assert!(
        found.bbox.iou(&strayed) < 0.3,
        "not where the pass finds them"
    );

    v.on_seen(&frame, Some(&frame), &[found], &[aside], &person());

    let rec = v.store().record(ID).unwrap();
    assert_eq!(rec.last_detected, pts(60));
    assert_eq!(rec.last_glimpsed, None);
    assert_eq!(v.stats().glimpses, 0);
    assert_eq!(v.store().len(), 1);
}

/// Every subject that a pass glimpses is counted: two by the pass at 2 s
/// and one by the pass at 3 s.
#[test]
fn every_subject_a_pass_glimpses_is_counted() {
    let mut v = vision();
    let found = [walker_seen(100), walker_seen(200)];
    let faint = [faint("person", 100), faint("person", 200)];
    let mut counts = Vec::new();
    for seq in 0..=90 {
        let frame = blank(seq);
        v.on_frame(&frame);
        if seq % 30 == 0 {
            let (found, faint): (&[_], &[_]) = match seq {
                0 | 30 => (&found, &[]),
                60 => (&[], &faint),
                _ => (&[], &faint[..1]),
            };
            v.on_seen(&frame, Some(&frame), found, faint, &person());
            counts.push(v.stats().glimpses);
        }
    }
    assert_eq!(counts, [0, 0, 2, 3]);
}

/// Runs the performer at `x = 100`: the passes at 0 s and 1 s find them
/// at 0.9, and each of the ten after them, one a second, sees the same
/// box at `score`, handed over among the found boxes (`as_found`) or
/// among the faint ones. Then 25 more frames.
fn seen_weakly(score: f32, as_found: bool) -> SourceVision {
    let mut v = vision();
    let weak = ac_vision::Detection {
        score,
        ..walker_seen(100)
    };
    for seq in 0..=(30 * 11 + 25) {
        let frame = walker_frame(seq, 100);
        v.on_frame(&frame);
        if seq % 30 == 0 {
            let one = std::slice::from_ref(&weak);
            match (seq / 30 < 2, as_found) {
                (true, _) => v.on_seen(&frame, Some(&frame), &[walker_seen(100)], &[], &person()),
                (false, true) => v.on_seen(&frame, Some(&frame), one, &[], &person()),
                (false, false) => v.on_seen(&frame, Some(&frame), &[], one, &person()),
            };
        }
    }
    v
}

/// A box speaks no less for scoring more. The store's floor (0.35 unless
/// the studio lowers it) can lie above the threshold at which a detector
/// finds a box. Seen at 0.29 on every pass, as a faint box, the performer
/// is kept; seen at 0.32, which the detector found and the store's floor
/// refused, they are kept as well, by a pass that hands over no faint box
/// at all. Before, they were lost after four such passes.
#[test]
fn a_box_found_under_the_stores_floor_keeps_a_subject_as_a_faint_one_does() {
    assert_eq!(vision().store().config().min_score, 0.35);
    let kept = |v: &SourceVision| {
        let rec = v.store().record(ID).unwrap();
        (
            rec.subject.state,
            v.stats().unvouched_observations,
            v.stats().glimpses,
            rec.last_detected,
        )
    };
    let want = (ac_core::TrackState::Tracking, 0, 10, pts(30));
    assert_eq!(kept(&seen_weakly(0.29, false)), want);
    assert_eq!(kept(&seen_weakly(0.32, true)), want);
    // At the floor the box is a detection, and nobody is glimpsed.
    let found = seen_weakly(0.35, true);
    assert_eq!(
        kept(&found),
        (ac_core::TrackState::Tracking, 0, 0, pts(30 * 11))
    );
}
