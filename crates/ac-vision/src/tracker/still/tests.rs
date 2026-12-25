//! Tests for the still-picture rule ([`super`]) on steps written by hand:
//! a box 9.5 pixels wide on a level of 96 by 54, which is how a speaker on
//! a stage seen whole is matched. The tracker on rendered scenes is in the
//! tracker's own tests.

use super::*;

/// The matching level.
const LEVEL: (f64, f64) = (96.0, 54.0);
/// The width of the box on that level, in pixels.
const WIDTH: f64 = 9.5;
/// A score a small picture has on plain scenery.
const FAIR: f32 = 0.6;

/// The PTS of frame `n` at 30 frames a second.
fn frame(n: u32) -> Duration {
    Duration::from_nanos(u64::from(n) * 33_333_333)
}

/// The point `x` pixels from the left edge of the level, at half height.
fn at(x: f64) -> Point {
    Point {
        x: x / LEVEL.0,
        y: 0.5,
    }
}

/// The default tuning: eight steps, half a width.
fn config() -> TemplateTrackerConfig {
    TemplateTrackerConfig::default()
}

/// A subject's box and the rule's state for it, fed step by step the way
/// the tracker does: each trusted match is judged against where the box
/// was, and a match that is not scenery moves the box.
struct Subject {
    /// The rule's state.
    still: Still,
    /// Where the box is, in pixels from the left edge of the level.
    x: f64,
    /// The tuning.
    config: TemplateTrackerConfig,
}

impl Subject {
    /// A subject started with its box at `x` on frame 0.
    fn started(x: f64) -> Self {
        Self::tuned(x, config())
    }

    /// A subject started with its box at `x` on frame 0, with `config`.
    fn tuned(x: f64, config: TemplateTrackerConfig) -> Self {
        Self {
            still: Still::starting(at(x), frame(0)),
            x,
            config,
        }
    }

    /// A trusted match on frame `n` at `x`, scoring `score`: the verdict.
    fn step(&mut self, n: u32, x: f64, score: f32) -> Option<Duration> {
        let seen = Seen {
            from: at(self.x),
            center: at(x),
            score,
            pts: frame(n),
            level: LEVEL,
            width: WIDTH,
        };
        let verdict = self.still.judge(&self.config, seen);
        if verdict.is_none() {
            self.x = x;
        }
        verdict
    }

    /// Trusted matches on the frames `from..=to`, all at `x` with `score`:
    /// the verdicts.
    fn stand(&mut self, (from, to): (u32, u32), x: f64, score: f32) -> Vec<Option<Duration>> {
        (from..=to).map(|n| self.step(n, x, score)).collect()
    }

    /// Trusted matches on the frames `from..=to` at `x`, with a score that
    /// goes back and forth by a hundredth, as a person's does.
    fn live(&mut self, (from, to): (u32, u32), x: f64) {
        for n in from..=to {
            let score = if n % 2 == 0 { FAIR } else { FAIR + 0.01 };
            assert_eq!(self.step(n, x, score), None, "frame {n}: alive");
        }
    }
}

/// A subject started at 20 px on frame 0 that walks a pixel a frame to
/// 40 px, which it reaches on frame 20: two box widths in two thirds of a
/// second.
fn walked() -> Subject {
    let mut subject = Subject::started(20.0);
    for n in 1..=20 {
        let verdict = subject.step(n, 20.0 + f64::from(n), 0.9);
        assert_eq!(verdict, None, "frame {n}: a box that moves is followed");
    }
    subject
}

#[test]
fn a_box_that_came_and_shows_one_fair_picture_is_scenery_from_the_eighth_step() {
    let mut subject = walked();
    let verdicts = subject.stand((21, 40), 40.0, FAIR);
    // Seven steps say nothing; from the eighth on the tracker has not held
    // the subject since the step that brought the box there.
    for (i, verdict) in verdicts.iter().enumerate() {
        let want = (i >= 7).then_some(frame(20));
        assert_eq!(*verdict, want, "step {}", i + 1);
    }
}

#[test]
fn a_jump_that_lands_on_one_fair_picture_is_scenery_since_the_jump() {
    // Followed with a good score, then one long step onto a look-alike.
    let mut subject = Subject::started(20.0);
    subject.live((1, 60), 20.0);
    assert_eq!(subject.step(61, 25.0, FAIR), None, "the jump is believed");
    let verdicts = subject.stand((62, 70), 25.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(61)));
    assert_eq!(verdicts[8], Some(frame(61)));
}

#[test]
fn a_fit_the_template_would_learn_from_is_never_scenery() {
    let learn = config().update_score;
    let mut subject = walked();
    let verdicts = subject.stand((21, 120), 40.0, learn);
    assert!(verdicts.iter().all(Option::is_none), "at the update score");
    // Just below it the same picture is scenery.
    let mut subject = walked();
    let verdicts = subject.stand((21, 28), 40.0, learn - 0.01);
    assert_eq!(verdicts[7], Some(frame(20)));
}

#[test]
fn a_score_that_moves_is_somebody() {
    // Back and forth by a hundredth, as a person's does.
    let mut subject = walked();
    subject.live((21, 200), 40.0);
    // A slow drift, a thousandth a step: each score is close to the one
    // before, but a run is measured against its first, so it ends after
    // a few steps every time.
    let mut subject = walked();
    for n in 21..200 {
        let score = FAIR + 0.001 * (n - 21) as f32;
        assert_eq!(subject.step(n, 40.0, score), None, "{n}");
    }
}

#[test]
fn scores_within_the_band_are_one_picture() {
    let mut subject = walked();
    let mut verdicts = Vec::new();
    for (i, n) in (21..=28).enumerate() {
        // Within 0.003 of the first, up and down.
        let score = FAIR + [0.0, 0.003, -0.003, 0.001, 0.002, -0.002, 0.0, 0.003][i];
        verdicts.push(subject.step(n, 40.0, score));
    }
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(20)));
    // The band is around the first score of the run, on both sides.
    for (offset, same) in [
        (0.003, true),
        (-0.003, true),
        (0.006, false),
        (-0.006, false),
    ] {
        let mut subject = walked();
        subject.stand((21, 27), 40.0, FAIR);
        let verdict = subject.step(28, 40.0, FAIR + offset);
        assert_eq!(verdict.is_some(), same, "{offset}");
    }
}

#[test]
fn a_step_that_ends_a_run_is_not_the_first_of_the_next() {
    let mut subject = walked();
    assert_eq!(subject.stand((21, 27), 40.0, FAIR), [None; 7]);
    // The score leaves the band on what would have been the eighth step.
    assert_eq!(subject.step(28, 40.0, FAIR + 0.05), None);
    // The picture is back: eight steps again, counted from the next one.
    let verdicts = subject.stand((29, 37), 40.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7], "frames 29 to 35");
    assert_eq!(verdicts[7], Some(frame(20)), "frame 36");
    // And a step that moves the box ends a run the same way.
    let mut subject = walked();
    assert_eq!(subject.stand((21, 27), 40.0, FAIR), [None; 7]);
    assert_eq!(subject.step(28, 41.0, FAIR), None);
    let verdicts = subject.stand((29, 36), 41.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(28)), "it stands since the move");
}

#[test]
fn the_verdict_lasts_as_long_as_the_picture() {
    let mut subject = walked();
    let verdicts = subject.stand((21, 300), 40.0, FAIR);
    assert!(verdicts[7..].iter().all(|v| *v == Some(frame(20))));
    // The first score out of the band is trusted again.
    assert_eq!(subject.step(301, 40.0, FAIR + 0.1), None);
}

#[test]
fn a_run_that_begins_long_after_the_box_moved_is_not_scenery() {
    // Nine seconds on one picture, a blip, and the same picture again:
    // the box has not moved in the second before this run, and nothing
    // says its thing is gone. (The run before had its verdicts.)
    let mut subject = walked();
    let verdicts = subject.stand((21, 300), 40.0, FAIR);
    assert!(verdicts[7..].iter().all(Option::is_some));
    assert_eq!(subject.step(301, 40.0, FAIR + 0.1), None);
    let verdicts = subject.stand((302, 400), 40.0, FAIR);
    assert!(verdicts.iter().all(Option::is_none));
}

#[test]
fn a_box_that_never_moved_is_not_scenery() {
    // Started on a thing that fits only fairly, and still ever since.
    let mut subject = Subject::started(40.0);
    let verdicts = subject.stand((1, 300), 40.0, FAIR);
    assert!(verdicts.iter().all(Option::is_none));
}

#[test]
fn movement_is_the_lengths_of_the_steps_added_up() {
    // A box that trembles in place by a fifth of a pixel a step, on a
    // living thing whose score moves: 30 steps are 6 px, 0.63 of a width.
    let tremble = |amplitude: f64| {
        let mut subject = Subject::started(40.0);
        for n in 1..=30 {
            let x = if n % 2 == 0 { 40.0 } else { 40.0 + amplitude };
            let score = if n % 2 == 0 { FAIR } else { FAIR + 0.02 };
            assert_eq!(subject.step(n, x, score), None, "frame {n}");
        }
        // Then the picture freezes.
        subject.stand((31, 38), 40.0, FAIR + 0.04)
    };
    let verdicts = tremble(0.2);
    assert_eq!(verdicts[..7], [None; 7]);
    assert!(verdicts[7].is_some(), "half a width in all: it was alive");
    // A tenth of a pixel a step is 0.32 of a width: too still to tell.
    assert_eq!(tremble(0.1), [None; 8]);
}

#[test]
fn only_the_second_before_the_run_counts_as_movement() {
    // The walk ends on frame 20; the subject then stands there alive up
    // to the even frame `last`, which ends a run of its own, and its
    // picture freezes with the frame after. A run that begins on frame 45
    // has the steps of frames 15 to 20 in its window, 6 px or 0.63 of a
    // width; of one that begins on frame 47, 0.42 is left.
    let frozen_after = |last: u32| {
        let mut subject = walked();
        subject.live((21, last), 40.0);
        subject.stand((last + 1, last + 8), 40.0, FAIR + 0.04)
    };
    let verdicts = frozen_after(44);
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(20)));
    assert_eq!(frozen_after(46), [None; 8]);
    assert_eq!(frozen_after(100), [None; 8]);
}

/// A subject on a level 64 pixels square, where a quarter of a pixel is
/// a power of two and frames 40 ms apart have whole milliseconds: the
/// edges of the rule can be met exactly. It is started at half width on
/// frame 0 and takes one step of a whole box width, `moved_at` ms later.
fn on_the_edge(moved_at: u64) -> (Still, Point) {
    let start = Point { x: 0.5, y: 0.5 };
    let there = Point { x: 0.75, y: 0.5 };
    let mut still = Still::starting(start, Duration::ZERO);
    let moved = Seen {
        from: start,
        center: there,
        score: 0.9,
        pts: Duration::from_millis(moved_at),
        level: (64.0, 64.0),
        width: 16.0,
    };
    assert_eq!(still.judge(&config(), moved), None);
    (still, there)
}

/// Eight trusted matches 40 ms apart from `first_ms` on, each `step`
/// level pixels to the right of the one before or back again, all with
/// one fair score: the last verdict.
fn eight_steps(still: &mut Still, mut from: Point, first_ms: u64, step: f64) -> Option<Duration> {
    let mut verdict = None;
    for n in 0..8u64 {
        let side = if n % 2 == 0 { step } else { -step };
        let center = Point {
            x: from.x + side / 64.0,
            y: from.y,
        };
        let seen = Seen {
            from,
            center,
            score: FAIR,
            pts: Duration::from_millis(first_ms + 40 * n),
            level: (64.0, 64.0),
            width: 16.0,
        };
        verdict = still.judge(&config(), seen);
        from = center;
    }
    verdict
}

#[test]
fn a_step_of_exactly_a_second_before_the_run_is_movement() {
    // The box moved a width at 40 ms and stands from 1040 ms on: the
    // step is one second old when the run begins, and counts.
    let (mut still, there) = on_the_edge(40);
    assert!(eight_steps(&mut still, there, 1_040, 0.0).is_some());
    // A millisecond older, and the box has not moved in that second.
    let (mut still, there) = on_the_edge(39);
    assert_eq!(eight_steps(&mut still, there, 1_040, 0.0), None);
}

#[test]
fn a_step_of_exactly_a_quarter_pixel_is_a_move() {
    // Back and forth by a quarter of a pixel: every step moves the box,
    // and no run begins.
    let (mut still, there) = on_the_edge(40);
    assert_eq!(eight_steps(&mut still, there, 80, 0.25), None);
    // A hair less, and the box stands.
    let (mut still, there) = on_the_edge(40);
    assert!(eight_steps(&mut still, there, 80, 0.25 - 1.0 / 1024.0).is_some());
}

/// A subject whose box is at `x` and whose state is `still`.
fn with(still: Still, x: f64) -> Subject {
    Subject {
        still,
        x,
        config: config(),
    }
}

#[test]
fn a_restart_keeps_the_movement_before_its_frame() {
    // Walked to 38 px by frame 18 and started again there. It walks two
    // more pixels and stands: the walk before the restart is movement.
    let before = walked();
    let restarted = Still::restarting(at(38.0), frame(18), &before.still);
    let mut subject = with(restarted, 38.0);
    assert_eq!(subject.step(19, 39.0, 0.9), None);
    assert_eq!(subject.step(20, 40.0, 0.9), None);
    let verdicts = subject.stand((21, 28), 40.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(20)));
    // A subject first started there has moved a fifth of a width, and
    // the same picture is believed.
    let mut subject = with(Still::starting(at(38.0), frame(18)), 38.0);
    subject.step(19, 39.0, 0.9);
    subject.step(20, 40.0, 0.9);
    let verdicts = subject.stand((21, 60), 40.0, FAIR);
    assert!(verdicts.iter().all(Option::is_none));
}

#[test]
fn a_restart_keeps_no_step_after_its_frame_and_no_run() {
    // Twenty steps, on frames 1 to 20. A restart on frame 5 knows of
    // five, one on frame 0 of none, one after the last of all.
    let before = walked();
    assert_eq!(before.still.remembered(), 20);
    let on = |n: u32| Still::restarting(at(20.0 + f64::from(n)), frame(n), &before.still);
    assert_eq!(on(5).remembered(), 5);
    assert_eq!(on(0).remembered(), 0);
    assert_eq!(on(25).remembered(), 20);
    // The picture a subject showed before it was started again is not
    // the picture it shows now: a run begins anew, and a verdict names
    // no frame before the restart.
    let mut stood = walked();
    let verdicts = stood.stand((21, 28), 40.0, FAIR);
    assert_eq!(verdicts[7], Some(frame(20)));
    let restarted = Still::restarting(at(40.0), frame(28), &stood.still);
    let mut subject = with(restarted, 40.0);
    let verdicts = subject.stand((29, 36), 40.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(28)));
}

#[test]
fn a_score_exactly_at_the_edge_of_the_band_is_the_same_picture() {
    // Nought and the band's width are exact, and so is their difference.
    let mut subject = walked();
    let verdicts = subject.stand((21, 27), 40.0, 0.0);
    assert_eq!(verdicts, [None; 7]);
    assert_eq!(subject.step(28, 40.0, SAME_SCORE), Some(frame(20)));
}

#[test]
fn a_step_up_or_down_is_a_move_like_one_sideways() {
    // Seven steps of one picture, and on the eighth the box moves half
    // a pixel up: that is no eighth step of standing.
    let mut subject = walked();
    assert_eq!(subject.stand((21, 27), 40.0, FAIR), [None; 7]);
    let up = Seen {
        from: at(40.0),
        center: Point {
            x: 40.0 / LEVEL.0,
            y: 0.5 + 0.5 / LEVEL.1,
        },
        score: FAIR,
        pts: frame(28),
        level: LEVEL,
        width: WIDTH,
    };
    assert_eq!(subject.still.judge(&config(), up), None);
}

#[test]
fn a_whole_second_is_remembered_at_120_frames_a_second() {
    // A box that trembles by 0.006 of its width 120 times a second has
    // moved 0.72 widths in a second, and 0.38 in the 64 steps before a
    // run: all of the second has to count.
    let pts = |n: u64| Duration::from_nanos(n * 8_333_333);
    let mut still = Still::starting(at(40.0), pts(0));
    let tremble = 0.006 * WIDTH;
    let mut x = 40.0;
    let mut step = |n: u64, to: f64, score: f32| {
        let seen = Seen {
            from: at(x),
            center: at(to),
            score,
            pts: pts(n),
            level: LEVEL,
            width: WIDTH,
        };
        x = to;
        still.judge(&config(), seen)
    };
    for n in 1..=130u64 {
        let (to, score) = if n % 2 == 0 {
            (40.0, FAIR)
        } else {
            (40.0 + tremble, FAIR + 0.01)
        };
        assert_eq!(step(n, to, score), None, "step {n}: alive");
    }
    let verdicts: Vec<_> = (131..=140u64).map(|n| step(n, 40.0, FAIR)).collect();
    assert!(verdicts.iter().any(Option::is_some), "{verdicts:?}");
}

#[test]
fn the_window_is_measured_in_time_not_in_steps() {
    // The same walk and the same stand at 10 frames a second: the walk is
    // two seconds old when the picture freezes.
    let slow = |n: u32| n * 3;
    let mut subject = Subject::started(20.0);
    for n in 1..=20 {
        assert_eq!(subject.step(slow(n), 20.0 + f64::from(n), 0.9), None);
    }
    for n in 21..=40 {
        let score = if n % 2 == 0 { FAIR } else { FAIR + 0.01 };
        assert_eq!(subject.step(slow(n), 40.0, score), None);
    }
    for n in 41..=60 {
        assert_eq!(subject.step(slow(n), 40.0, FAIR + 0.04), None, "{n}");
    }
}

#[test]
fn without_a_travel_or_without_steps_the_rule_is_another() {
    // `still_travel = 0`: a box that never moved is scenery as well.
    let plain = TemplateTrackerConfig {
        still_travel: 0.0,
        ..config()
    };
    let mut subject = Subject::tuned(40.0, plain);
    let verdicts = subject.stand((1, 8), 40.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7]);
    assert_eq!(verdicts[7], Some(frame(0)), "it stands since its start");
    // `still_steps = 0`: no verdict, whatever the picture.
    let off = TemplateTrackerConfig {
        still_steps: 0,
        still_travel: 0.0,
        ..config()
    };
    let mut subject = Subject::tuned(20.0, off);
    for n in 1..=20 {
        assert_eq!(subject.step(n, 20.0 + f64::from(n), 0.9), None);
    }
    assert!(
        subject
            .stand((21, 300), 40.0, FAIR)
            .iter()
            .all(Option::is_none)
    );
    // Another number of steps is that many.
    let three = TemplateTrackerConfig {
        still_steps: 3,
        ..config()
    };
    let mut subject = Subject::tuned(20.0, three);
    for n in 1..=20 {
        assert_eq!(subject.step(n, 20.0 + f64::from(n), 0.9), None);
    }
    let verdicts = subject.stand((21, 23), 40.0, FAIR);
    assert_eq!(verdicts, [None, None, Some(frame(20))]);
}

#[test]
fn steps_that_each_leave_the_box_standing_can_carry_it_away() {
    // A fifth of a pixel a step, one way, with one score: every step
    // stands, so the run goes on and is scenery, and the frame it names
    // follows the box, because the box did not stand where it is for long.
    let mut subject = walked();
    let mut named = Vec::new();
    for n in 21..=60 {
        let x = 40.0 + 0.2 * f64::from(n - 20);
        // The verdict of a real tracker would hold the box; here it goes
        // on, to see what the rule says of a box that creeps.
        let verdict = subject.still.judge(
            &subject.config,
            Seen {
                from: at(x - 0.2),
                center: at(x),
                score: FAIR,
                pts: frame(n),
                level: LEVEL,
                width: WIDTH,
            },
        );
        named.push((n, verdict));
    }
    let (first, _) = named.iter().find(|(_, v)| v.is_some()).unwrap();
    assert_eq!(*first, 28, "the eighth step of the run");
    for (n, verdict) in named.iter().filter(|(n, _)| *n >= 28) {
        let since = verdict.unwrap();
        assert!(since <= frame(*n), "frame {n}: not later than the step");
        assert!(since >= frame(*n - 2), "frame {n}: it came there lately");
    }
}

#[test]
fn the_frame_a_verdict_names_is_between_the_start_and_the_step() {
    let mut subject = walked();
    for n in 21..=500 {
        // Now and then the picture changes for a frame, or the box moves.
        let score = if n % 37 == 0 { FAIR + 0.05 } else { FAIR };
        let x = 40.0 + f64::from(n / 90);
        if let Some(since) = subject.step(n, x, score) {
            assert!(since <= frame(n), "frame {n}");
            assert!(since >= frame(0), "frame {n}");
        }
    }
}

#[test]
fn a_box_that_never_left_its_start_is_scenery_since_its_start() {
    // Started four seconds into the stream. For a second the box
    // trembles by a fifth of a pixel about where it was started, its
    // score never the same twice running; then one fair picture. It has
    // moved, and it never came from anywhere: what the verdict names is
    // the start, not the beginning of the stream.
    let start = frame(120);
    let mut still = Still::starting(at(40.0), start);
    let mut x = 40.0;
    let mut step = |n: u32, to: f64, score: f32| {
        let seen = Seen {
            from: at(x),
            center: at(to),
            score,
            pts: frame(n),
            level: LEVEL,
            width: WIDTH,
        };
        x = to;
        still.judge(&config(), seen)
    };
    for n in 121..=150 {
        let (to, score) = if n % 2 == 0 {
            (40.0, FAIR + 0.05)
        } else {
            (40.2, FAIR)
        };
        assert_eq!(step(n, to, score), None, "frame {n}");
    }
    let verdicts: Vec<_> = (151..=160).map(|n| step(n, 40.0, FAIR)).collect();
    let named: Vec<_> = verdicts.iter().flatten().collect();
    assert!(!named.is_empty(), "{verdicts:?}");
    assert!(named.iter().all(|&&since| since == start), "{verdicts:?}");
}

#[test]
fn a_run_goes_on_over_steps_the_rule_is_not_given() {
    // Frames 25 to 29 were uncertain for another reason and coasted: the
    // rule does not see them, and the same picture after them is the
    // same run.
    let mut subject = walked();
    assert_eq!(subject.stand((21, 24), 40.0, FAIR), [None; 4]);
    let verdicts = subject.stand((30, 34), 40.0, FAIR);
    assert_eq!(verdicts[..3], [None; 3]);
    assert_eq!(verdicts[3], Some(frame(20)), "the eighth step it was given");
}

#[test]
fn what_is_remembered_is_bounded() {
    // At 30 frames a second: the steps of one second, both ends.
    let mut subject = walked();
    subject.live((21, 400), 40.0);
    assert_eq!(subject.still.remembered(), 31);
    // At a thousand frames a second: no more than the bound.
    let mut still = Still::starting(at(40.0), Duration::ZERO);
    for n in 1..=5_000u64 {
        let seen = Seen {
            from: at(40.0),
            center: at(40.0),
            score: 0.9,
            pts: Duration::from_millis(n),
            level: LEVEL,
            width: WIDTH,
        };
        still.judge(&config(), seen);
        assert!(still.remembered() <= MAX_STEPS);
    }
    assert_eq!(still.remembered(), MAX_STEPS);
}

#[test]
fn nonsense_is_a_move_and_never_scenery() {
    // A centre that is not a number: no run, and no verdict after it
    // until eight good steps have followed.
    let mut subject = walked();
    assert_eq!(subject.stand((21, 27), 40.0, FAIR), [None; 7]);
    assert_eq!(subject.step(28, f64::NAN, FAIR), None);
    subject.x = 40.0;
    let verdicts = subject.stand((29, 36), 40.0, FAIR);
    assert_eq!(verdicts[..7], [None; 7]);
    assert!(verdicts[7].is_some());
    // A score that is not a number ends a run and begins none.
    let mut subject = walked();
    assert_eq!(subject.stand((21, 27), 40.0, FAIR), [None; 7]);
    assert_eq!(subject.step(28, 40.0, f32::NAN), None);
    assert_eq!(subject.stand((29, 60), 40.0, f32::NAN), [None; 32]);
    // A box without a width has not moved by any part of one.
    let mut still = Still::starting(at(20.0), frame(0));
    for n in 1..=40 {
        let x = if n <= 20 { 20.0 + f64::from(n) } else { 40.0 };
        let seen = Seen {
            from: at(if n <= 20 { x - 1.0 } else { x }),
            center: at(x),
            score: FAIR,
            pts: frame(n),
            level: LEVEL,
            width: 0.0,
        };
        assert_eq!(still.judge(&config(), seen), None, "frame {n}");
    }
}

#[test]
fn the_same_steps_give_the_same_verdicts() {
    let run = || {
        let mut subject = walked();
        let mut verdicts = subject.stand((21, 60), 40.0, FAIR);
        verdicts.push(subject.step(61, 44.0, FAIR));
        verdicts.extend(subject.stand((62, 90), 44.0, 0.7));
        (verdicts, subject.still)
    };
    assert_eq!(run(), run());
}
