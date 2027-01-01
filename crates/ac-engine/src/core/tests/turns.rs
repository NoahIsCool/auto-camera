//! What the director puts on air, through the whole core, on a stage where
//! one person stands and one walks: both have as many turns, their shots
//! in turn; the walker's shots count in full while their cameras follow;
//! and when the walker runs out of a shot that is on air, the director
//! cuts back to the wide. [`doubt`] has the same stage with a tracker that
//! blinks.
//!
//! The stage is drawn: smooth noise with two textured blocks the template
//! tracker follows, so the walker is followed frame by frame by a real
//! tracker and framed by real cameras, of either kind ([`Camera`]):
//!
//! * The camera that carries its subject's pace (the default) keeps the
//!   walker in the middle of their shots, is settled all but a moment at
//!   each turn of the walk, and holds a runner the other one loses.
//! * The camera that carries nothing (`framing.max_follow_speed = 0`)
//!   trails the walker by the lag of its springs, and on this stage that
//!   lag is the point. Quality was once the tracker's fit times how close
//!   a camera is to its ideal framing, and a camera that trails someone is
//!   never close: the walker's shots scored a half of the stander's and
//!   were not shown. The lag is still there for whoever turns following
//!   off or runs faster than a camera may follow, and a take of a camera
//!   on the move waits up to half a second for it.
//!
//! A third kind follows as the first does and picks its speed up as hard
//! as its springs ask (`framing.max_pan_accel = 0`). It is on this stage
//! for one measurement: what the even start of the default camera costs
//! the cameras of someone who is off at a run.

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

/// The two kinds of camera a stage is shot with; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Camera {
    /// Carries its subject's pace: the default framing.
    Follows,
    /// Carries nothing (`framing.max_follow_speed = 0`): it trails a
    /// walker by the lag of its springs.
    Trails,
    /// Carries its subject's pace with no cap on what its speed picks up
    /// (`framing.max_pan_accel = 0`, `framing.max_zoom_accel = 0`): the
    /// camera as it was before it started evenly.
    Abrupt,
}

/// The configuration of the stage: the director in Auto mode on the music
/// profile (2.5 s at least on a shot, 8 s at most), a detector that looks
/// five times a second, and cameras of kind `camera`.
fn staged(camera: Camera) -> StudioConfig {
    let mut c = config(0);
    c.discovery.rate_hz = 5.0;
    c.director.mode = DirectorMode::Auto;
    c.director.profile = ContentProfile::Music;
    if camera == Camera::Trails {
        c.framing.max_follow_speed = 0.0;
    }
    if camera == Camera::Abrupt {
        c.framing.max_pan_accel = 0.0;
        c.framing.max_zoom_accel = 0.0;
    }
    c
}

/// A rig on the stage ([`staged`]), whose detector finds the walker
/// (subject 1, at `walk(seq)` pixels on frame `seq`) and the one who
/// stands (subject 2).
fn on_stage(walk: impl Fn(u64) -> usize + Copy + Send + 'static, camera: Camera) -> Rig {
    let c = staged(camera);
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

/// What a show on the stage put on air while the walker paced.
#[derive(Debug, Default)]
struct Show {
    /// How long the show ran, in ticks.
    ticks: usize,
    /// The ticks each shot was on air.
    on_air: BTreeMap<ShotId, usize>,
    /// Every take's shot, in order.
    takes: Vec<ShotId>,
    /// The ticks a shot of the walker was on air.
    walker_on_air: usize,
    /// Of those, the ticks it showed the walker in full.
    walker_in_full: usize,
    /// Of those, the ticks its camera was not settled: under the
    /// switcher's line of 0.6, a tenth of the shot from where it would be.
    lagging: usize,
    /// The ticks a take waited for a camera on the move.
    waited: usize,
}

impl Show {
    /// Runs 110 seconds of the stage shot with cameras of kind `camera`,
    /// the walker pacing a third of the picture at a pixel a frame (a
    /// tenth of the picture a second, which a camera of either kind can
    /// pan), checking on every tick that both people are listed and that
    /// the director never falls back.
    fn of_pacing(camera: Camera) -> Self {
        let mut rig = on_stage(|seq| pacing(seq, 30, 130, 1), camera);
        let mut show = Show {
            ticks: (110.0 * FPS) as usize,
            ..Show::default()
        };
        for tick in 0..show.ticks {
            rig.step();
            let snap = rig.snapshot();
            assert_eq!(snap.subjects.len(), if tick == 0 { 0 } else { 2 }, "{tick}");
            let decision = rig.core.decision();
            assert_ne!(decision.reason, Reason::Fallback, "tick {tick}");
            show.waited += usize::from(matches!(decision.reason, Reason::Settling { .. }));
            if let Some(take) = &decision.take {
                show.takes.push(take.shot.clone());
            }
            let Some(program) = snap.switcher.program.clone() else {
                continue;
            };
            if subject_of(&program) == Some(1) {
                let view = snap.shot(&program).unwrap();
                show.walker_on_air += 1;
                show.walker_in_full += usize::from(view.quality == 1.0);
                show.lagging += usize::from(view.settled < 0.6);
            }
            *show.on_air.entry(program).or_default() += 1;
        }
        show
    }

    /// The ticks the shots of `subject` were on air (`None`: the wide).
    fn air(&self, subject: Option<u32>) -> usize {
        let theirs = |(id, _): &(&ShotId, &usize)| subject_of(id) == subject;
        self.on_air.iter().filter(theirs).map(|(_, n)| n).sum()
    }

    /// The takes of subjects' shots, in order.
    fn subject_takes(&self) -> Vec<&ShotId> {
        let framed = |s: &&ShotId| subject_of(s).is_some();
        self.takes.iter().filter(framed).collect()
    }

    /// How many times a shot of `subject` was taken.
    fn turns(&self, subject: u32) -> usize {
        let theirs = |s: &&ShotId| subject_of(s) == Some(subject);
        self.takes.iter().filter(theirs).count()
    }

    /// Asserts what holds of the show whichever camera shot it: the two
    /// people have their turns in turn, and the walker's shots show the
    /// walker.
    fn is_shared_turn_about(&self) {
        let (on_air, takes) = (&self.on_air, &self.takes);
        let (walker, stander, wide) = (self.air(Some(1)), self.air(Some(2)), self.air(None));
        assert_eq!(walker + stander + wide, self.ticks);
        // The wide opens the show and is not needed again.
        assert!(wide < self.ticks / 10, "{on_air:?}");
        // The two people share the rest turn about: wherever in a round
        // the run ends, neither has had more than one turn more than the
        // other, and the walker has at least two fifths of the time the
        // two of them are on air (with the old score the walker had next
        // to none).
        assert!(self.turns(1).abs_diff(self.turns(2)) <= 1, "{takes:?}");
        assert!(walker * 5 >= (walker + stander) * 2, "{on_air:?}");
        // All four of their shots were on air, several times each (a shot
        // stays eight seconds in the music profile), taken in turn: no
        // shot comes round again before the other three have.
        let shot = (8.0 * FPS) as usize;
        assert_eq!(on_air.len(), 5, "{on_air:?}");
        assert!(
            on_air
                .iter()
                .all(|(id, n)| subject_of(id).is_none() || *n > 2 * shot),
            "{on_air:?}"
        );
        let subject_takes = self.subject_takes();
        assert!(subject_takes.len() >= 12, "{takes:?}");
        for round in subject_takes.windows(4) {
            let mut distinct = round.to_vec();
            distinct.sort();
            distinct.dedup();
            assert_eq!(distinct.len(), 4, "{takes:?}");
        }
        // On air, the walker's shots showed the walker in full all but a
        // moment at each turn of the walk.
        assert!(
            self.walker_in_full * 100 >= self.walker_on_air * 97,
            "{} of {}",
            self.walker_in_full,
            self.walker_on_air
        );
    }
}

#[test]
fn a_person_who_walks_has_as_many_turns_as_one_who_stands() {
    let show = Show::of_pacing(Camera::Follows);
    show.is_shared_turn_about();
    // Their cameras follow them: settled but for a moment at each turn of
    // the walk, when the camera has still to learn that they walk the
    // other way.
    let (lagging, on_air) = (show.lagging, show.walker_on_air);
    assert!(lagging > 0 && lagging * 6 < on_air, "{lagging} of {on_air}");
    // So a take of the walker's shots seldom waits: under a third of the
    // half seconds the takes might have waited.
    let (waited, turns) = (show.waited, show.turns(1));
    assert!(waited * 3 <= turns * 15, "{waited} for {turns}");
}

#[test]
fn a_person_whose_camera_trails_them_has_as_many_turns_too() {
    let show = Show::of_pacing(Camera::Trails);
    show.is_shared_turn_about();
    // On air the walker's shots showed the walker in full though their
    // cameras trailed them: well under settled most of the time, which
    // once cost these shots their place.
    let (lagging, on_air) = (show.lagging, show.walker_on_air);
    assert!(lagging * 2 > on_air, "{lagging} of {on_air}");
    // Takes of a camera on the move wait their half second, no more.
    let (waited, turns) = (show.waited, show.turns(1));
    assert!(waited > 0 && waited <= turns * 15, "{waited} for {turns}");
}

/// The walker's left edge on frame `seq` of a run: they stand at the left
/// until frame 150 and then run to the right at `speed` pixels a frame,
/// 200 pixels in all.
fn run(seq: u64, speed: usize) -> usize {
    (40 + speed * seq.saturating_sub(150) as usize).min(240)
}

/// Asserts that a walker who runs at `speed` pixels a frame ([`run`])
/// leaves their medium shot, on air and shot by a camera of kind `camera`,
/// behind, and that the director then cuts back to the wide.
fn is_outrun(camera: Camera, speed: usize) {
    let mut rig = on_stage(move |seq| run(seq, speed), camera);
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

#[test]
fn the_director_cuts_back_to_the_wide_when_a_person_runs_out_of_their_shot() {
    // Six pixels a frame is more than half the picture a second: nearly
    // three times what a medium shot that carries nothing can pan.
    is_outrun(Camera::Trails, 6);
}

#[test]
fn a_person_too_fast_to_be_followed_runs_out_of_their_shot_all_the_same() {
    // Twelve pixels a frame is two and a quarter widths of their medium
    // shot a second: more than a camera may carry and pan together (1.4),
    // so they are lost whatever it carries. As it happens it carries
    // nothing: a step that fast is taken for a leap of the box (over 2),
    // and the camera pans after them as one that carries nothing would.
    is_outrun(Camera::Follows, 12);
}

/// The run the trailing camera loses, before a camera of kind `camera`
/// that follows: six pixels a frame, 1.125 widths of the medium shot a
/// second, which a camera that carries up to one width a second and pans
/// 0.4 beyond that can stay with. The medium shot must stay on air and
/// show all of the runner on every frame. Returns how far behind its
/// middle they got at most, in its widths, and the ticks on which their
/// close shot lost them and had them again.
fn chased(camera: Camera) -> (f64, i32, i32) {
    let mut rig = on_stage(|seq| run(seq, 6), camera);
    rig.run(149);
    let (medium, close) = (shot("cam/1/medium"), shot("cam/1/close"));
    assert_eq!(rig.core.switcher().program(), Some(&medium));
    let mut behind: f64 = 0.0;
    let (mut close_lost_at, mut close_back_at) = (None, None);
    for tick in 150..300 {
        rig.step();
        let snap = rig.snapshot();
        // The shot stays on air and shows all of them on every frame.
        assert_ne!(rig.core.decision().reason, Reason::Fallback, "tick {tick}");
        assert_eq!(snap.switcher.program, Some(medium.clone()), "tick {tick}");
        let view = snap.shot(&medium).unwrap();
        assert_eq!(view.quality, 1.0, "tick {tick}");
        let (seen, crop) = (snap.subjects[0].bbox, view.crop);
        assert!(snap.subjects[0].confidence > 0.8, "tick {tick}");
        assert!(
            crop.x <= seen.x && seen.x + seen.w <= crop.x + crop.w,
            "tick {tick}: {seen:?} in {crop:?}"
        );
        let centre = |r: Rect| r.x + r.w / 2.0;
        behind = behind.max((centre(seen) - centre(crop)) / crop.w);
        // Their close shot is two thirds as wide, so the same run is 1.7
        // of its widths a second: more than its camera may carry and pan
        // together.
        let quality = snap.shot(&close).unwrap().quality;
        if quality < 0.3 {
            close_lost_at.get_or_insert(tick);
        } else if close_lost_at.is_some() && quality == 1.0 {
            close_back_at.get_or_insert(tick);
        }
    }
    (
        behind,
        close_lost_at.expect("lost"),
        close_back_at.expect("back"),
    )
}

#[test]
fn a_camera_that_follows_keeps_the_runner_a_trailing_camera_loses() {
    let (behind, lost, back) = chased(Camera::Follows);
    // The camera gives them a little over a third of the shot's width at
    // most (they are in the picture up to 0.425 from its middle); the
    // trailing camera was a whole width behind by the end of the run.
    assert!(behind > 0.33 && behind < 0.36, "{behind}");
    // The close shot loses them on the way and has them again within
    // three quarters of a second of their stop at frame 184.
    assert!((155..184).contains(&lost), "{lost}");
    assert!((184..207).contains(&back), "{back}");
}

#[test]
fn an_even_start_costs_a_runners_cameras_a_little_of_the_picture_and_a_third_of_a_second() {
    // Someone who is off at a run asks of a camera all that it may pick
    // up, and a camera that starts evenly picks up less. Beside the
    // camera that starts as hard as its springs ask, on the same run:
    let (abrupt, eased) = (chased(Camera::Abrupt), chased(Camera::Follows));
    // The abrupt one keeps the runner within a third of the medium shot's
    // width, and their close shot has them again within two thirds of a
    // second of their stop.
    assert!(abrupt.0 > 0.30 && abrupt.0 < 0.32, "{}", abrupt.0);
    assert!((160..184).contains(&abrupt.1), "{}", abrupt.1);
    assert!((184..204).contains(&abrupt.2), "{}", abrupt.2);
    // The even start: the runner up to a twentieth of the width further
    // from the middle of the shot on air, their close shot lost a few
    // frames sooner and back a third of a second later. (What its camera
    // falls behind while it picks its speed up it makes good after their
    // stop at the speed it pans at, 0.4 of its widths a second.)
    let further = eased.0 - abrupt.0;
    assert!(further > 0.02 && further < 0.05, "{further}");
    let sooner = abrupt.1 - eased.1;
    assert!((1..=5).contains(&sooner), "{sooner}");
    let later = eased.2 - abrupt.2;
    assert!((6..=12).contains(&later), "{later}");
}

mod doubt;
