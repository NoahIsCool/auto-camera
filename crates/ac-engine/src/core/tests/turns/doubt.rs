//! Doubt on the drawn stage: what goes on air when the walker's tracker
//! blinks, and when the detector stops finding the walker.
//!
//! A blink is drawn: the walker's block is left out of a frame (a hand
//! across a face, a flash). On that frame the template tracker reports a
//! fit far under the store's line, the engine no longer believes the
//! subject and scores both of the walker's shots 0, and on the next frame
//! all is as before. The director is meant to see through it
//! ([`ac_director::doubt`]): a drop that has not lasted half a second
//! changes whose turn it is on no tick.

use super::*;

/// [`on_stage`], with the walker's block left out of every frame `hidden`
/// names, and a detector that finds the walker only on the frames `found`
/// names (the one who stands is found on all).
fn on_stage_with(
    walk: impl Fn(u64) -> usize + Copy + Send + 'static,
    hidden: impl Fn(u64) -> bool + Copy + Send + 'static,
    found: impl Fn(u64) -> bool + Copy + Send + 'static,
    camera: Camera,
) -> Rig {
    let c = staged(camera);
    let detector = ScriptedDetector::from_fn("stage", move |frame, _| {
        let seen = |bbox: Rect| Detection {
            query: QueryId("person".into()),
            bbox,
            score: 0.9,
            extent: Extent::Object,
        };
        let mut all = Vec::new();
        if found(frame.seq) {
            all.push(seen(block(walk(frame.seq))));
        }
        all.push(seen(block(STANDS_AT)));
        Ok(all)
    });
    // A block drawn far outside the picture is not drawn at all.
    let off_stage = 100_000;
    Rig::new(c)
        .with_scene(move |seq| stage(seq, if hidden(seq) { off_stage } else { walk(seq) }))
        .with_detector(detector)
}

/// What a minute on the stage showed.
#[derive(Debug, Default)]
struct Minute {
    /// Every take: its tick and its shot.
    takes: Vec<(usize, ShotId)>,
    /// Ticks on which the walker was tracking and their medium shot
    /// scored 0: the subject in doubt.
    in_doubt: usize,
    /// Ticks on which the director gave doubt as its reason.
    doubted: usize,
}

/// Runs a minute of the stage on which the walker paces and their block
/// is left out of the frames `hidden` names, checking on every tick that
/// both people are tracked, that nothing is taken while its subject is in
/// doubt and that the director never falls back.
fn minute(camera: Camera, hidden: impl Fn(u64) -> bool + Copy + Send + 'static) -> Minute {
    let mut rig = on_stage_with(|seq| pacing(seq, 30, 130, 1), hidden, |_| true, camera);
    let mut seen = Minute::default();
    for tick in 0..(60.0 * FPS) as usize {
        rig.step();
        let snap = rig.snapshot();
        let decision = rig.core.decision();
        assert_ne!(decision.reason, Reason::Fallback, "tick {tick}");
        if tick > 0 {
            assert_eq!(snap.subjects.len(), 2, "tick {tick}");
            let tracking = |s: &crate::SubjectView| s.state == TrackState::Tracking;
            assert!(snap.subjects.iter().all(tracking), "tick {tick}");
            let medium = snap.shot(&shot("cam/1/medium")).unwrap();
            seen.in_doubt += usize::from(medium.quality == 0.0);
        }
        seen.doubted += usize::from(matches!(decision.reason, Reason::Doubted { .. }));
        if let Some(take) = &decision.take {
            let quality = snap.shot(&take.shot).unwrap().quality;
            assert!(quality >= 0.3, "tick {tick}: {} at {quality}", take.shot.0);
            seen.takes.push((tick, take.shot.clone()));
        }
    }
    seen
}

/// The frames of [`minute`] on which the walker's block is missing in the
/// show with blinks: every other frame after the first two seconds, so
/// that their shots score 0 on half the ticks of the show.
fn blinks(seq: u64) -> bool {
    seq > 60 && seq % 2 == 1
}

/// The shots a minute took, in order.
fn shots(m: &Minute) -> Vec<&str> {
    m.takes.iter().map(|(_, s)| s.0.as_str()).collect()
}

/// Asserts that the minute without blinks was the wide and then the two
/// people's four shots in turn, and that the minute with blinks took the
/// same shots in the same order though the walker's shots were in doubt
/// on half its ticks. (With every tick of doubt taken at its word the
/// walker's shots are out of the pool on the tick each choice is made,
/// and again before any lead of theirs has lasted its hold.)
fn have_the_same_turns(clean: &Minute, blinking: &Minute) {
    // (The walker is in doubt for a few ticks even without blinks, at the
    // turns of their walk.)
    assert_eq!(
        shots(clean),
        [
            "cam/wide",
            "cam/2/medium",
            "cam/1/medium",
            "cam/2/close",
            "cam/1/close",
            "cam/2/medium",
            "cam/1/medium",
            "cam/2/close",
            "cam/1/close",
        ]
    );
    assert!(clean.in_doubt < 30, "{}", clean.in_doubt);
    assert!(blinking.in_doubt > 800, "{}", blinking.in_doubt);
    assert!(blinking.doubted > 300, "{}", blinking.doubted);
    assert_eq!(shots(blinking), shots(clean));
}

#[test]
fn a_walker_whose_tracker_blinks_has_the_turns_they_have_without() {
    // Cameras that trail are on the move at every take of the walker's
    // shots, with blinks and without, and are waited for alike: no doubt
    // lasts, so the show is the same, shot for shot, each take at most
    // two ticks from where it was.
    let clean = minute(Camera::Trails, |_| false);
    let blinking = minute(Camera::Trails, blinks);
    have_the_same_turns(&clean, &blinking);
    for ((with, shot), (without, _)) in blinking.takes.iter().zip(&clean.takes) {
        assert!(
            with.abs_diff(*without) <= 2,
            "{}: {with} and {without}",
            shot.0
        );
    }
}

#[test]
fn a_followed_walker_whose_tracker_blinks_has_the_turns_they_have_without() {
    // Cameras that follow are settled at most takes, and at a take that
    // falls on a turn of the walk they are near the line: a tracker that
    // sees the walker on every other frame puts its box a pixel from
    // where the other puts it, and that take may wait for the camera when
    // the other did not. So the shows have the same shots in the same
    // order, and each stays on air as long in both to within the two
    // ticks of a doubt and the half second a camera is waited for.
    let clean = minute(Camera::Follows, |_| false);
    let blinking = minute(Camera::Follows, blinks);
    have_the_same_turns(&clean, &blinking);
    let stays = |m: &Minute| -> Vec<usize> {
        let ticks: Vec<usize> = m.takes.iter().map(|(tick, _)| *tick).collect();
        ticks.windows(2).map(|pair| pair[1] - pair[0]).collect()
    };
    let wait = (0.5 * FPS) as usize;
    for (with, without) in stays(&blinking).into_iter().zip(stays(&clean)) {
        assert!(with.abs_diff(without) <= 2 + wait, "{with} and {without}");
    }
    // Followed, the walker's shots are not waited for at all without
    // blinks: every shot has its eight seconds to the tick.
    let shot = (8.0 * FPS) as usize;
    assert!(stays(&clean)[1..].iter().all(|n| *n == shot), "{clean:?}");
}

#[test]
fn a_walker_the_detector_no_longer_finds_is_doubted_and_then_passed_over() {
    // The detector finds the walker up to frame 198 and never again. The
    // tracker goes on following them as well as ever, but a tracker alone
    // is not believed for long: a template can follow a thing that is no
    // longer what the prompt asked for.
    let walk = |seq| pacing(seq, 30, 130, 1);
    let mut rig = on_stage_with(walk, |_| false, |seq| seq < 200, Camera::Follows);
    rig.run(190);
    // So far the one who stands is on air and the walker's medium shot
    // is staged to follow.
    let medium = shot("cam/1/medium");
    assert_eq!(rig.core.decision().suggestion, Some(medium.clone()));
    let on_air = rig.core.switcher().program().cloned().unwrap();
    assert_eq!(subject_of(&on_air), Some(2));
    let (mut unsure_at, mut passed_at) = (None, None);
    let (mut doubted, mut taken) = (Vec::new(), Vec::new());
    for tick in 190..323 {
        rig.step();
        let snap = rig.snapshot();
        let decision = rig.core.decision().clone();
        let walker = snap.subjects.iter().find(|s| s.id == SubjectId(1)).unwrap();
        assert_eq!(walker.state, TrackState::Tracking, "tick {tick}");
        // The tracker never wavers: the doubt is the detector's.
        assert!(walker.confidence > 0.8, "tick {tick}");
        let quality = snap.shot(&medium).unwrap().quality;
        if quality < 1.0 {
            unsure_at.get_or_insert(tick);
        }
        // Believed or not at all: nothing in between.
        assert_eq!(quality, if unsure_at.is_some() { 0.0 } else { 1.0 });
        assert_eq!(snap.shot(&shot("cam/1/close")).unwrap().quality, quality);
        if matches!(decision.reason, Reason::Doubted { .. }) {
            assert_eq!(decision.suggestion, Some(medium.clone()), "tick {tick}");
            assert_eq!(snap.switcher.preview, Some(medium.clone()), "tick {tick}");
            doubted.push(tick);
        }
        let suggested = decision.suggestion.as_ref().and_then(subject_of);
        if unsure_at.is_some() && suggested != Some(1) {
            passed_at.get_or_insert(tick);
        }
        if passed_at.is_some() {
            assert_ne!(suggested, Some(1), "tick {tick}");
        }
        // No shot of the walker goes on air once they are in doubt.
        if let Some(take) = decision.take.as_ref().filter(|_| unsure_at.is_some()) {
            assert_ne!(subject_of(&take.shot), Some(1), "tick {tick}");
            taken.push(take.shot.clone());
        }
    }
    // About three seconds after the detector's last look the walker is no
    // longer believed. The director holds their staged shot for the half
    // second a doubt is given, and then stages another.
    let unsure_at = unsure_at.expect("the walker is doubted");
    assert!((283..303).contains(&unsure_at), "{unsure_at}");
    assert_eq!(doubted, (unsure_at..unsure_at + 15).collect::<Vec<_>>());
    assert_eq!(passed_at, Some(unsure_at + 15));
    // What goes on air when the one who stands has had their eight
    // seconds is the wide: their own other shot would be a jump cut.
    assert_eq!(taken, [shot("cam/wide")]);
}
