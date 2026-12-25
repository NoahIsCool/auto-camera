//! What the director puts on air, through the whole core, on a stage where
//! one person stands and one walks: both have as many turns, their shots
//! in turn (the walker a little less time, since a take of a camera on
//! the move waits up to half a second); the walker's shots count in full
//! while their cameras follow; and when the walker runs out of a shot
//! that is on air, the director cuts back to the wide. [`doubt`] has the
//! same stage with a tracker that blinks.
//!
//! The stage is drawn: smooth noise with two textured blocks the template
//! tracker follows, so the walker is followed frame by frame by a real
//! tracker and framed by cameras that trail them by the lag of their
//! springs. That lag is the point. Quality was once the tracker's fit
//! times how close a camera is to its ideal framing, and a camera that
//! follows someone is never close: the walker's shots scored a half of
//! the stander's and were not shown.

use std::collections::BTreeMap;

use ac_core::Extent;
use ac_director::Reason;

use super::*;

/// The blocks' size in pixels: 24 by 54, a person 0.3 of the picture high,
/// whose medium shot is half the picture wide.
const SIZE: (usize, usize) = (24, 54);

/// The top of both blocks, in pixels.
const TOP: usize = 63;

/// The left edge of the one who stands, in pixels: at the right of the
/// stage.
const STANDS_AT: usize = 280;

/// The walker's left edge on frame `seq` of a walk between `from` and `to`
/// pixels and back, at `speed` pixels a frame, starting at `from`.
fn pacing(seq: u64, from: usize, to: usize, speed: usize) -> usize {
    let span = (to - from) as u64;
    let phase = (seq * speed as u64) % (2 * span);
    from + if phase < span {
        phase
    } else {
        2 * span - phase
    } as usize
}

/// The box of a block whose left edge is at `x` pixels.
fn block(x: usize) -> Rect {
    Rect::new(
        x as f64 / f64::from(W),
        TOP as f64 / f64::from(H),
        SIZE.0 as f64 / f64::from(W),
        SIZE.1 as f64 / f64::from(H),
    )
}

/// Frame `seq` of the stage: the one who stands at [`STANDS_AT`] and the
/// walker with their left edge at `x`.
fn stage(seq: u64, x: usize) -> VideoFrame {
    let (w, h) = (W as usize, H as usize);
    let noise = |x: usize, y: usize, seed: usize| {
        let v = (x / 7 * 31 + y / 7 * 17 + seed * 101) % 97;
        (v * 255 / 96) as u8
    };
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for px in 0..w {
            let rows = (TOP..TOP + SIZE.1).contains(&y);
            let v = if rows && (x..x + SIZE.0).contains(&px) {
                noise((px - x) * 3, (y - TOP) * 3, 5)
            } else if rows && (STANDS_AT..STANDS_AT + SIZE.0).contains(&px) {
                noise((px - STANDS_AT) * 5, (y - TOP) * 2, 9)
            } else {
                60 + noise(px, y, 1) / 4
            };
            data[(y * w + px) * 4..(y * w + px) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let pts = Duration::from_secs_f64(seq as f64 / FPS);
    VideoFrame::new(cam(), seq, pts, W, H, data.into()).unwrap()
}

/// A rig on the stage with the director in Auto mode on the music profile
/// (2.5 s at least on a shot, 8 s at most), whose detector finds the
/// walker (subject 1, at `walk(seq)` pixels on frame `seq`) and the one
/// who stands (subject 2) five times a second.
fn on_stage(walk: impl Fn(u64) -> usize + Copy + Send + 'static) -> Rig {
    let mut c = config(0);
    c.discovery.rate_hz = 5.0;
    c.director.mode = DirectorMode::Auto;
    c.director.profile = ContentProfile::Music;
    let detector = ScriptedDetector::from_fn("stage", move |frame, _| {
        let seen = |bbox: Rect| Detection {
            query: QueryId("person".into()),
            bbox,
            score: 0.9,
            extent: Extent::Object,
        };
        Ok(vec![seen(block(walk(frame.seq))), seen(block(STANDS_AT))])
    });
    Rig::new(c)
        .with_scene(move |seq| stage(seq, walk(seq)))
        .with_detector(detector)
}

/// The subject a shot id frames: `Some(1)` for `cam/1/close`, `None` for
/// the wide.
fn subject_of(id: &ShotId) -> Option<u32> {
    id.0.split('/').nth(1)?.parse().ok()
}

#[test]
fn a_person_who_walks_has_as_many_turns_as_one_who_stands() {
    // The walker paces a third of the picture at a pixel a frame: a tenth
    // of the picture a second, which both their cameras can follow.
    let mut rig = on_stage(|seq| pacing(seq, 30, 130, 1));
    let ticks = (110.0 * FPS) as usize;
    let mut on_air: BTreeMap<ShotId, usize> = BTreeMap::new();
    let mut takes: Vec<ShotId> = Vec::new();
    let (mut walker_on_air, mut walker_in_full, mut lagging) = (0, 0, 0);
    let mut waited = 0;
    for tick in 0..ticks {
        rig.step();
        let snap = rig.snapshot();
        assert_eq!(snap.subjects.len(), if tick == 0 { 0 } else { 2 }, "{tick}");
        let decision = rig.core.decision();
        assert_ne!(decision.reason, Reason::Fallback, "tick {tick}");
        waited += usize::from(matches!(decision.reason, Reason::Settling { .. }));
        if let Some(take) = &decision.take {
            takes.push(take.shot.clone());
        }
        let Some(program) = snap.switcher.program.clone() else {
            continue;
        };
        if subject_of(&program) == Some(1) {
            let view = snap.shot(&program).unwrap();
            walker_on_air += 1;
            walker_in_full += usize::from(view.quality == 1.0);
            lagging += usize::from(view.settled < 0.6);
        }
        *on_air.entry(program).or_default() += 1;
    }
    let of = |subject: Option<u32>| -> usize {
        on_air
            .iter()
            .filter(|(id, _)| subject_of(id) == subject)
            .map(|(_, n)| n)
            .sum()
    };
    let (walker, stander, wide) = (of(Some(1)), of(Some(2)), of(None));
    assert_eq!(walker + stander + wide, ticks);
    // The wide opens the show and is not needed again.
    assert!(wide < ticks / 10, "{on_air:?}");
    // The two people share the rest turn about: wherever in a round the
    // run ends, neither has had more than one turn more than the other,
    // and the walker has at least two fifths of the time the two of them
    // are on air (with the old score the walker had next to none).
    let subject_takes: Vec<&ShotId> = takes.iter().filter(|s| subject_of(s).is_some()).collect();
    let turns = |subject: u32| {
        subject_takes
            .iter()
            .filter(|s| subject_of(s) == Some(subject))
            .count()
    };
    assert!(turns(1).abs_diff(turns(2)) <= 1, "{takes:?}");
    assert!(walker * 5 >= (walker + stander) * 2, "{on_air:?}");
    // All four of their shots were on air, several times each (a shot
    // stays eight seconds in the music profile), taken in turn: no shot
    // comes round again before the other three have.
    let shot = (8.0 * FPS) as usize;
    assert_eq!(on_air.len(), 5, "{on_air:?}");
    assert!(
        on_air
            .iter()
            .all(|(id, n)| subject_of(id).is_none() || *n > 2 * shot),
        "{on_air:?}"
    );
    assert!(subject_takes.len() >= 12, "{takes:?}");
    for round in subject_takes.windows(4) {
        let mut distinct = round.to_vec();
        distinct.sort();
        distinct.dedup();
        assert_eq!(distinct.len(), 4, "{takes:?}");
    }
    // On air, the walker's shots showed the walker in full all but a
    // moment at each turn of the walk, though their cameras trail them:
    // well under settled most of the time, which once cost these shots
    // their place.
    assert!(
        walker_in_full * 100 >= walker_on_air * 97,
        "{walker_in_full} of {walker_on_air}"
    );
    assert!(lagging * 2 > walker_on_air, "{lagging} of {walker_on_air}");
    // Takes of a camera on the move wait their half second, no more.
    assert!(
        waited > 0 && waited <= turns(1) * 15,
        "{waited} for {}",
        turns(1)
    );
}

#[test]
fn the_director_cuts_back_to_the_wide_when_a_person_runs_out_of_their_shot() {
    // The walker stands at the left until frame 150 and then runs to the
    // right at six pixels a frame, more than half the picture a second:
    // nearly three times what their medium shot can pan.
    let run = |seq: u64| (40 + 6 * seq.saturating_sub(150) as usize).min(240);
    let mut rig = on_stage(run);
    // The show so far: the wide, then the walker's medium shot (the first
    // listed) from the end of the wide's minimum dwell.
    rig.run(149);
    let program = rig.core.switcher().program().cloned().unwrap();
    assert_eq!(subject_of(&program), Some(1), "{program:?}");
    let before = rig.snapshot();
    assert_eq!(before.shot(&program).unwrap().quality, 1.0);
    // They run. The shot on air cannot keep up and loses them, and half a
    // second after it shows too little of them the director cuts to the
    // wide.
    let (mut lost_at, mut wide_at) = (None, None);
    for tick in 150..300 {
        rig.step();
        let snap = rig.snapshot();
        let quality = snap.shot(&program).unwrap().quality;
        // The tracker keeps hold of them all the way: it is the picture
        // that loses them, not the tracker.
        assert!(snap.subjects[0].confidence > 0.8, "tick {tick}");
        if quality < 0.3 {
            lost_at.get_or_insert(tick);
        }
        if rig.core.decision().reason == Reason::Fallback && wide_at.is_none() {
            let take = rig.core.decision().take.clone().expect("a take");
            assert_eq!(take.shot, shot("cam/wide"));
            assert_eq!(take.transition, ac_director::TransitionHint::Cut);
            assert_eq!(snap.switcher.program, Some(shot("cam/wide")), "a cut");
            wide_at = Some(tick);
        }
        if wide_at.is_none() {
            assert_eq!(snap.switcher.program, Some(program.clone()), "tick {tick}");
        }
    }
    let (lost_at, wide_at) = (lost_at.expect("lost"), wide_at.expect("the wide"));
    assert!(lost_at < 150 + 60, "lost within two seconds: {lost_at}");
    assert_eq!(wide_at, lost_at + 15, "half a second after");
}

mod doubt;
