//! A picture that does not change: when a match the tracker trusts is
//! scenery.
//!
//! # Theory
//!
//! The tracker believes a fit at the place where its subject was last
//! known to be, whatever else fits as well ([`super::track`], "Old news"):
//! that place needs only `accept_score`. It has to, or a look-alike would
//! take every subject that stands in front of one. But the subject's
//! picture is small (a speaker on a stage seen whole is matched at 9 by
//! 17 pixels), and so small a picture fits plain scenery at 0.55 to 0.70,
//! as well as it fits the speaker in mid-stride. When the speaker walks
//! on and the tracker does not follow (they turned, or the match was
//! uncertain for a few frames), the piece of stage they left still passes
//! as them. The box stays there with a fair score on every frame, the
//! store is told that the subject is seen, and nothing moves until the
//! detector has not found the subject for seconds: on a recorded sermon
//! the box stood on an empty stage for 3.5 to 4.4 seconds, once to three
//! times in five minutes, and each time the speaker got a second subject
//! and often a new number.
//!
//! Scores do not tell the two apart, at any size of the picture. Time
//! does. Scenery under a fixed camera shows the same picture on every
//! frame: the score of such a stay was the same to the third decimal for
//! a hundred frames (0.698 to 0.700, 0.666, 0.551), and the box did not
//! move by a tenth of a pixel. A person does not hold still like that.
//! Even one who stands at a lectern breathes and gestures, their box
//! trembles and their score moves by more than that from frame to frame.
//! So a trusted match is taken for scenery when all of this holds:
//!
//! * **The box stands.** The step moved its centre by less than
//!   [`STAND_PX`] of a pixel of the matching level.
//! * **The score is the same** for `still_steps` trusted steps in a row:
//!   each within [`SAME_SCORE`] of the score of the first of them.
//! * **The fit is mediocre**: below `update_score`. A fit the template
//!   would learn from is as good as any the tracker ever has, and a still
//!   thing that fits like that is the thing (a guitar on its stand, a
//!   lectern, a person on a frozen picture).
//! * **The box had been moving.** The trusted steps of the
//!   [`TRAVEL_WINDOW`] before the run began moved the box by at least
//!   `still_travel` box widths, their lengths added up. That is the box
//!   of something alive: a person's box trembles with every gesture while
//!   they stand in one place, a walk adds up faster, and a jump onto a
//!   look-alike is one long step. Then the picture froze. A thing that
//!   was still all along and fits its own template only fairly (a guitar
//!   that someone walked in front of while it was started) never passes
//!   this test: nothing says it is not there.
//!
//! Such a step is reported as an uncertain one: the box coasts, the
//! confidence is at most `ambiguous_confidence`, and the remembered frame
//! does not move. The report also says since when ([`Still::judge`]): the
//! frame of the step that brought the box to where it stands. What the
//! tracker reported from that frame on it takes back, because where the
//! box came to stand is where the subject left it, or where a jump put
//! it. Whoever started the subject can so count the time the subject has
//! been gone from the box before that, and not from the moment the
//! tracker noticed.
//!
//! The verdict lasts as long as the picture does: every further step of
//! the run is scenery too. The first step that moves the box, or whose
//! score leaves the band, is trusted like any other and ends the run. A
//! new run needs `still_steps` steps again and, like the first, movement
//! in the window before it.
//!
//! # Restarts
//!
//! A subject that is started again while it is tracked (the detector
//! found it, and whoever owns it wants a new picture of it) is the same
//! subject with the same past: its box moved as it did. The new state
//! keeps the steps of the old one up to the frame of the restart
//! ([`Still::restarting`]), and the steps of the walk from that frame to
//! the present are added to them. Without them a subject restarted a
//! moment before its box comes to stand on a look-alike would have no
//! movement to show, and the look-alike would be believed for good: a
//! restart must not undo what the rule knows of the subject.
//!
//! # What was measured
//!
//! On three recorded stage clips of five minutes, replayed from one
//! detector log each, the sermon at three detector latencies (0.53, 0.43
//! and 0.83 s):
//!
//! * The stays that ended with the subject lost went from 1, 2 and 3 to
//!   none, the longest stay from 105, 120 and 131 frames to 16, 16 and
//!   19, and the speaker's new numbers from 1, 1 and 3 to none.
//! * The rule fired on 63, 57 and 124 subject-frames of the sermon. On
//!   10, 4 and 9 of them a detection of the subject's prompt was on the
//!   box, in runs of 4 frames at the most: a subject that is found where
//!   its box is loses nothing by it, because the detector's box is its
//!   anchor and the uncertain frames move nothing.
//! * On a band it fired on 13 frames (2 on a detection) and on a walk-on
//!   clip on 247 (none); what became of the subjects there did not
//!   change.
//! * Five steps were too eager and fifteen too slow. Without the test for
//!   movement the outcomes were the same, and the rule fired on 108, 75
//!   and 158 frames of the sermon and on a guitar of the walk-on clip
//!   for up to 30 frames in a row.
//! * A finer picture is no substitute. With `template_size` 48 the
//!   sermon had no such stay, but the other two clips came out worse for
//!   no reason that was found, and 64 and 96 were worse.
//!
//! # Limits
//!
//! * Lengths add up, so the test for movement tells the living from the
//!   still, not the walker from the stander. A box that trembles by a
//!   sixth of a pixel a step on a thing nine pixels wide has moved half
//!   a width within a second of thirty frames. A person who stands, and
//!   whose picture then freezes at a mediocre score for `still_steps`
//!   frames, is called scenery until their score moves.
//! * A subject that leaves a box which had been still for longer than
//!   [`TRAVEL_WINDOW`] is not covered: the picture left behind is taken
//!   for the subject as before, until whoever started it gives it up.
//! * A stay is noticed after `still_steps` steps, not at once, and a
//!   wrong jump onto scenery is noticed the same way, after the fact.
//!   The jump itself is not prevented.
//! * A camera that moves, or a picture with strong noise, has no still
//!   scenery, and the rule does nothing there.
//! * Scenery that fits at `update_score` or more is believed. The
//!   template learns from such a fit and fits it better still.
//! * A source that stalls or repeats a frame shows one picture too (a
//!   file of variable frame rate is decoded to a constant one by
//!   repeating frames). A subject that walked and fits fairly is
//!   uncertain from the eighth repeat until the picture moves again, and
//!   takes back the frames of the stall. Whoever listens loses it if the
//!   stall outlasts their patience with a tracker that is unsure.
//!
//! # Invariants
//!
//! * [`Still::judge`] is a pure function of the steps it was given: the
//!   same steps give the same verdicts.
//! * No verdict with `still_steps = 0`, for a score of at least
//!   `update_score`, or before `still_steps` steps in a row had the same
//!   score with the box standing.
//! * The frame a verdict names is never later than the step it is given
//!   for, and never earlier than the subject's start.
//! * What is remembered of the box's steps is bounded in time
//!   ([`TRAVEL_WINDOW`]) and in number ([`MAX_STEPS`]), over restarts
//!   too: a restart keeps no step later than its frame, and steps stay
//!   in the order of their frames.
//! * The two before this hold for steps whose PTS rise, which is how the
//!   tracker gives them (a frame it is already on is not stepped, and
//!   the engine keeps media time rising over a loop and a reconnect). A
//!   step from before its predecessor is not refused: the window then
//!   keeps steps for longer than its second, bounded in number alone.

use std::collections::VecDeque;
use std::time::Duration;

use ac_core::Point;

use super::TemplateTrackerConfig;

/// Farthest a step may move the box centre and leave it standing, in
/// pixels of the matching level. A match is refined to a fraction of a
/// pixel, and on a picture that does not change it lands on the same
/// fraction every time; a quarter of a pixel leaves room for the noise of
/// a camera and none for a step.
pub(super) const STAND_PX: f64 = 0.25;

/// Most a score may differ from the first score of a run and still be the
/// same picture. Scenery on a recorded stage kept its score within 0.002
/// for a hundred frames; a person's moves by hundredths.
pub(super) const SAME_SCORE: f32 = 0.004;

/// How long before a run the box's steps count as its movement.
pub(super) const TRAVEL_WINDOW: Duration = Duration::from_secs(1);

/// Most steps remembered: the window at 120 steps a second, and a few.
/// At a higher rate the oldest part of the window is forgotten early.
pub(super) const MAX_STEPS: usize = 128;

/// One trusted match, as [`Still::judge`] sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Seen {
    /// The box centre before the step, normalized.
    pub from: Point,
    /// The matched box centre, normalized.
    pub center: Point,
    /// The match's score.
    pub score: f32,
    /// Presentation time of the frame.
    pub pts: Duration,
    /// Width and height of the matching level, in pixels.
    pub level: (f64, f64),
    /// Width of the box, in pixels of the matching level.
    pub width: f64,
}

/// How a subject's box has moved lately, and for how long its picture has
/// been the same; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Still {
    /// How far each trusted step of the last [`TRAVEL_WINDOW`] moved the
    /// box, in box widths, with the PTS of its frame; oldest first.
    steps: VecDeque<(Duration, f64)>,
    /// Trusted steps in a row, up to the newest, on which the box stood
    /// and the score stayed within [`SAME_SCORE`] of `score`.
    run: u32,
    /// The score of the first step of the run.
    score: f32,
    /// Whether the box had moved by `still_travel` in the window before
    /// the run began.
    lively: bool,
    /// Where the box stands: where the newest trusted step that took it
    /// [`STAND_PX`] or further from where it stood put it, or its start.
    at: Point,
    /// PTS of the frame of that step, or of the start.
    since: Duration,
}

impl Still {
    /// The state of a subject started at `center` on the frame at `pts`:
    /// it stands there, and has not moved.
    pub(super) fn starting(center: Point, pts: Duration) -> Self {
        Self {
            steps: VecDeque::new(),
            run: 0,
            score: 0.0,
            lively: false,
            at: center,
            since: pts,
        }
    }

    /// The state of a subject that was tracked and is started again at
    /// `center` on the frame at `pts`: it stands there, and its box has
    /// moved as `before` remembers of the frames up to that one (module
    /// docs, "Restarts").
    pub(super) fn restarting(center: Point, pts: Duration, before: &Self) -> Self {
        let known = |&(at, _): &(Duration, f64)| at <= pts;
        Self {
            steps: before.steps.iter().copied().filter(known).collect(),
            ..Self::starting(center, pts)
        }
    }

    /// Takes in the trusted match `seen` and says whether it is scenery
    /// (module docs): `Some` with the PTS of the frame of the step that
    /// brought the box to where it stands, from which on the tracker has
    /// not held the subject, and `None` for a match that stands as it is.
    ///
    /// Only matches the tracker would move the box on are given, in the
    /// order of their frames. A step that is uncertain for another reason
    /// is not given and leaves the state as it is, so the same picture
    /// seen again after it continues its run.
    pub(super) fn judge(&mut self, config: &TemplateTrackerConfig, seen: Seen) -> Option<Duration> {
        let (lw, lh) = seen.level;
        let apart = |a: Point, b: Point| ((a.x - b.x) * lw).hypot((a.y - b.y) * lh);
        let old = |&(pts, _): &(Duration, f64)| seen.pts.saturating_sub(pts) > TRAVEL_WINDOW;
        while self.steps.front().is_some_and(old) {
            self.steps.pop_front();
        }
        let step = apart(seen.center, seen.from);
        // Written so that a NaN is a move, and a score that is one no
        // part of a run.
        let stands = step < STAND_PX;
        if stands && (self.run == 0 || (seen.score - self.score).abs() <= SAME_SCORE) {
            if self.run == 0 {
                self.score = seen.score;
                let moved: f64 = self.steps.iter().map(|&(_, widths)| widths).sum();
                self.lively = moved >= config.still_travel;
            }
            self.run = self.run.saturating_add(1);
        } else {
            self.run = 0;
        }
        // A box without a width has not moved by any part of one.
        let widths = if seen.width > 0.0 && step.is_finite() {
            step / seen.width
        } else {
            0.0
        };
        if self.steps.len() == MAX_STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back((seen.pts, widths));
        // Steps that each leave the box standing can carry it away all
        // the same: where it stands is where it last came from afar.
        let here = apart(seen.center, self.at) < STAND_PX;
        if !here {
            (self.at, self.since) = (seen.center, seen.pts);
        }
        let scenery = config.still_steps > 0
            && self.run >= config.still_steps
            && seen.score < config.update_score
            && self.lively;
        scenery.then_some(self.since)
    }

    /// How many steps are remembered.
    #[cfg(test)]
    fn remembered(&self) -> usize {
        self.steps.len()
    }
}

#[cfg(test)]
mod tests;
