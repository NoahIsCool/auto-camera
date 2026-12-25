//! Consistency: a trace measured against the detection log it was made
//! from, with no labels.
//!
//! The [`scorers`](crate::scorers) need a label file with hand-made boxes,
//! and real stage footage has none. What every run does have is its
//! detector: about once a second it looked at a frame and said where each
//! prompt's things were. [`score`] takes those answers as the truth of
//! their moment and counts, from the trace, what an operator would have
//! seen: a thing with no subject on it, a thing with two, a subject on
//! nothing, a box that jumps onto nothing, a thing whose number changes,
//! a tracker that doubts a subject that is there. The counts go into a
//! [`Report`], and [`compare()`] holds a report against the report of an
//! earlier run over the same input, its *baseline*, count by count. A
//! replay of a detection log is exact, so the same build gives the same
//! report, and a difference is the build's.
//!
//! # Looks and ticks
//!
//! A [`Look`] is one detector pass: the frame it looked at, by source and
//! PTS on the source's media clock, the queries it looked for and the
//! boxes it found. A detection log has no more than that: it does not say
//! on which tick the engine applied the answer.
//!
//! The trace says, for every tick, which frame of each source was the
//! newest (`sources[].frame`), so a look is *placed* on the first tick
//! whose frame of the look's source has the look's PTS: the tick that
//! first showed the picture the detector saw. The record's own `pts` is
//! the master clock's and is never compared with a look's.
//!
//! The first such tick is the one to judge by. The engine asks about a
//! source's newest frame, so the request was made on a tick showing that
//! frame, and the answer is applied at the start of a later tick, before
//! that tick's frame is taken in (`ac_engine::core`). On the first tick
//! that shows the frame, the subjects are therefore as the engine had
//! them when the picture arrived, and never yet moved by the look they
//! are judged against. A source slower than the program shows one frame
//! for several ticks, and the answer can come back while it still shows:
//! a later tick of the same frame would then let a look cover its own
//! detections.
//!
//! A look whose PTS is the frame of no tick is *unplaced*: it is counted
//! ([`Tally::looks_unplaced`]) and takes no part in anything else. That
//! is what happens to a look older or newer than the trace, and to a log
//! that belongs to another run. Score a run against the log it recorded
//! itself: a replay that answered frames from passes a little way off
//! (a tolerance wider than half a frame) recorded each pass under the
//! frame it answered, and only that log says what the run was told when.
//!
//! # Things
//!
//! The unit of truth is a *thing* at a look, not a box of one prompt: a
//! look's boxes of different prompts that coincide are one thing found
//! under several prompts (`things`). A subject is on a thing when it is
//! on any of its boxes, under whichever prompt the subject is listed in
//! the trace. What is a thing's is counted once for the source and in the
//! row of each prompt that boxed it; what is a subject's is counted in
//! the row of the prompt the subject is listed under.
//!
//! # The numbers
//!
//! Every number is counted per source and query, and for each source and
//! the whole run ([`Tally`] has the fields, [`report`] says how rows make
//! totals, and each submodule gives the reasons). The **faults** are what
//! a build is judged by:
//!
//! * **uncovered**: things with no tracking subject of any prompt on them
//!   at the look's tick (`looks`).
//! * **doubled**: tracking subjects too many at a look: those plainly on
//!   a thing that are left over when subjects and things are paired off
//!   one to one. Two subjects on one thing count one (`looks`).
//! * **on nothing**: tracking subjects at a look's tick that stand on
//!   nothing at that look nor at the look before, in looks, in episodes
//!   (runs of consecutive looks) and the longest episode (`looks`).
//! * **new numbers**: a chain is one thing followed from look to look by
//!   what the detector found alone; a chain of three or more looks counts
//!   each subject id it had beyond the first (`chains`).
//! * **wrong jumps**: ticks on which a tracking subject's box jumped, by
//!   more than half of itself in one tick, and landed on nothing
//!   (`moves`).
//! * **lost**, **retired late**: changes from tracking to lost, and
//!   retirements after the first minute ([`Rules::warm_up_ns`]), when a
//!   stage where nobody leaves should retire nobody (`timeline`).
//! * **unsure on a thing**: ticks on which a tracking subject's tracker
//!   had a confidence below a half while a thing was on its box, where
//!   the trace carries that confidence (`moves`).
//!
//! The rest is **information**: reported, compared, and never held
//! against a build, because more of it is not worse.
//!
//! * **looks**, **things**, **boxes ignored**: the placed looks, the
//!   things they found, and the boxes that could not be compared; the
//!   denominators, and with the ticks the *input* that two reports must
//!   share to be compared at all.
//! * **created**, **retired**, **recovered**: from the trace alone
//!   (`timeline`).
//! * **jumps**, **corrections**: every jump, and those that landed on a
//!   thing.
//! * **tracked**, **unsure**: the ticks on which a tracking subject
//!   carried its tracker's confidence, and those on which it was below a
//!   half, on a thing or not.
//! * **chains**: the chains long enough to be counted.
//! * **without own prompt**: per thing and prompt, no tracking subject
//!   listed under that prompt is on the thing; what a scorer that takes a
//!   box for a thing calls uncovered.
//!
//! # What is assumed
//!
//! * **The detector is right at a look.** Every box it found is a thing
//!   and everything is in a box. A thing it misses on two looks running
//!   leaves its subject on nothing; a box it makes up is a thing nobody
//!   covers; a second box one prompt puts on one thing is a second thing,
//!   and one box it puts around two things makes one of their subjects
//!   one too many.
//! * **A subject's query in the trace is its primary query.** A subject
//!   answers its other prompts through aliases the trace does not show,
//!   which is why no fault count asks which prompt a subject is listed
//!   under.
//! * **One look per frame and source**, as the engine applies them, and
//!   records in tick order; [`score`] refuses anything else.
//!
//! # Where it misleads
//!
//! * **Uncovered is not "not followed".** It counts every thing the
//!   detector boxed and no subject is on, and so the things that have no
//!   subject by design: a box below the store's score floor, a thing
//!   beyond its capacity, a prompt nobody frames, the audience. The count
//!   says how often that was, not how well the app follows what it means
//!   to follow, and no share of it is reported: only its change against
//!   the same footage means anything.
//! * **A walk-on is uncovered until admitted.** Nobody can cover a thing
//!   before the detector has shown it, so every new thing costs at least
//!   its first look, and a thing the store makes wait for more looks
//!   costs those too.
//! * **A looping clip jumps at the loop point.** The picture changes
//!   under every tracker at once: boxes jump, subjects are lost and
//!   things change their numbers, once per loop, in every build.
//! * **Things in each other's boxes hide faults.** A subject on a
//!   neighbour covers a thing it overlaps by [`Rules::on_iou`], and where
//!   boxes of one prompt overlap that much nobody can say which is which
//!   at the next look, so chains end: a crowd shows fewer uncovered
//!   things and fewer new numbers than it has.
//! * **Looks are samples.** What happens between two looks and is over by
//!   the next one is seen only by the counts taken from the trace, and
//!   those are judged by the looks around them, which saw another moment
//!   (`moves`).
//! * **The numbers are for one studio file.** A box the store ignores for
//!   its score and a prompt it has no slot for are settings, and count
//!   the same as a fault. A subject the operator hid is still in the
//!   trace and covers its thing.
//!
//! # No count stands alone
//!
//! Each fault count can be brought down without the picture getting
//! better, and each such way out raises another: a store that admits
//! nothing has no doubles, no jumps, no subject on nothing and no new
//! numbers, and everything uncovered; one that never gives a subject up
//! is never uncovered and soon on nothing; one that marks subjects lost
//! at once is never on nothing and never unsure, and loses and retires
//! more. The submodules say this per count. A build is therefore no
//! worse only when no fault count rose, which is what [`compare()`]
//! reports and the nightly check asks.
//!
//! # Invariants
//!
//! * [`score`] is a function of its arguments. Sources and queries are
//!   reported in sorted order and subjects are taken by id, so the order
//!   in which a record lists its sources or a source its subjects, and
//!   the order of the looks, change nothing. (The order of the boxes in
//!   a look is the detector's; it can decide a tie between two boxes for
//!   one subject.)
//! * Every number in a report is a whole count: none can be NaN, and
//!   equal inputs give equal bytes.
//! * A source's totals count each look, thing and chain once and add up
//!   everything else over its queries, the longest episode being the
//!   largest; the report's totals add up its sources' ([`report`]).
//! * A box that is not finite or has no size is on nothing and near
//!   nothing ([`boxes::usable`]); nothing here panics on any trace or
//!   log.

use std::collections::BTreeSet;
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::trace::{Confidences, TraceRecord};

pub mod boxes;
mod chains;
pub mod compare;
mod looks;
mod moves;
pub mod report;
mod things;
mod timeline;

#[cfg(test)]
mod testkit;

pub use compare::{
    Absent, CompareError, Comparison, Delta, Kind, Metric, Outcome, Side, Tolerances, compare,
};
pub use report::{CONSISTENCY_VERSION, QueryScore, Report, SourceScore, Tally};

/// One detector pass, as [`score`] takes it; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The source whose frame the pass looked at.
    pub source: SourceId,
    /// PTS of that frame, on the source's media clock.
    pub pts: Duration,
    /// The queries the pass looked for. A look says nothing about a query
    /// it did not look for; a query it found a box for counts as looked
    /// for even when it is not listed.
    pub queries: Vec<QueryId>,
    /// The boxes it found, in the detector's order.
    pub found: Vec<Found>,
}

/// One box a [`Look`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The query it answers.
    pub query: QueryId,
    /// Where it is, in normalized source coordinates.
    pub bbox: Rect,
    /// The detector's score. A box whose score is no number is ignored,
    /// as the engine ignores it; no count depends on the score otherwise.
    pub score: f64,
}

impl Look {
    /// The queries the look looked for, sorted, each once: those it lists
    /// and those of its boxes.
    pub fn queried(&self) -> BTreeSet<&QueryId> {
        self.queries
            .iter()
            .chain(self.found.iter().map(|f| &f.query))
            .collect()
    }
}

/// The thresholds of the counts; see the submodules for what each decides
/// and how the count behaves near it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Smallest IoU at which a subject is on a box, and at which a box
    /// continues the chain of one of its prompt a look before: 0.3, the
    /// overlap at which the subject store itself takes a detection for a
    /// subject. In `(0, 1]`.
    pub on_iou: f64,
    /// Smallest IoU at which a subject is plainly on a box, for the
    /// doubled count: 0.5, so that a second subject that only leans over
    /// from a neighbour is not a second number. In `on_iou..=1`.
    pub double_iou: f64,
    /// Smallest IoU at which two boxes of different prompts are one
    /// thing: 0.5. In `(0, 1]`.
    pub thing_iou: f64,
    /// A box narrower than this fraction of the frame's width is narrow:
    /// two narrow boxes are also on each other when they are near
    /// ([`boxes`]), and a narrow box's jump is measured in this width
    /// (`moves`). 0.02, the width below which the subject store takes a
    /// thing to be carried; 0 turns both off. Finite, at least 0.
    pub narrow_width: f64,
    /// A tracking subject jumps when its centre moves by more than this
    /// many box widths sideways, or box heights vertically, in one tick:
    /// 0.5. Finite and above 0.
    pub jump_widths: f64,
    /// How far from a tick a look may be placed to say where things were
    /// on that tick, in nanoseconds on the master clock: 3 s, the engine's
    /// default for how long a subject stays tracking with no look that
    /// finds it (`discovery.max_undetected_s`).
    pub look_reach_ns: u64,
    /// A tracker is unsure of its subject below this confidence: 0.5, the
    /// subject store's default for ignoring a tracker's report
    /// (`track_min_confidence`). In `0..=1`.
    pub unsure_below: f64,
    /// Fewest looks a chain must last for its numbers to be counted: 3,
    /// so that a box the detector makes once or twice is not a thing. At
    /// least 1.
    pub chain_looks: u64,
    /// The warm-up, in nanoseconds of the trace's time from its first
    /// record: retirements after it are counted as late. 60 s.
    pub warm_up_ns: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            on_iou: 0.3,
            double_iou: 0.5,
            thing_iou: 0.5,
            narrow_width: 0.02,
            jump_widths: 0.5,
            look_reach_ns: 3_000_000_000,
            unsure_below: 0.5,
            chain_looks: 3,
            warm_up_ns: 60_000_000_000,
        }
    }
}

impl Rules {
    /// The warm-up as a duration.
    pub fn warm_up(&self) -> Duration {
        Duration::from_nanos(self.warm_up_ns)
    }

    /// The reach of a look as a duration.
    pub fn look_reach(&self) -> Duration {
        Duration::from_nanos(self.look_reach_ns)
    }

    /// Checks every field's range, returning the first problem found.
    pub fn validate(&self) -> Result<(), ScoreError> {
        let fail = |what: &'static str| Err(ScoreError::Rules(what));
        if !(self.on_iou > 0.0 && self.on_iou <= 1.0) {
            return fail("on_iou must be in (0, 1]");
        }
        if !(self.double_iou >= self.on_iou && self.double_iou <= 1.0) {
            return fail("double_iou must be in on_iou..=1");
        }
        if !(self.thing_iou > 0.0 && self.thing_iou <= 1.0) {
            return fail("thing_iou must be in (0, 1]");
        }
        if !(self.narrow_width >= 0.0 && self.narrow_width.is_finite()) {
            return fail("narrow_width must be a finite number, at least 0");
        }
        if !(self.jump_widths > 0.0 && self.jump_widths.is_finite()) {
            return fail("jump_widths must be a finite number above 0");
        }
        if !(self.unsure_below >= 0.0 && self.unsure_below <= 1.0) {
            return fail("unsure_below must be in 0..=1");
        }
        if self.chain_looks == 0 {
            return fail("chain_looks must be at least 1");
        }
        Ok(())
    }
}

/// Why a trace and its looks could not be scored. Records and looks are
/// numbered from 1 in the order given, which for a trace file is its line
/// number.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScoreError {
    /// A threshold is out of its range.
    #[error("the rules are invalid: {0}")]
    Rules(&'static str),
    /// A record's tick is not above the one before it: the trace is not
    /// one run in the order it was written.
    #[error("record {record} has tick {tick}, which does not come after tick {previous}")]
    TickOrder {
        /// The record at fault.
        record: usize,
        /// Its tick.
        tick: u64,
        /// The tick of the record before it.
        previous: u64,
    },
    /// A record lists one source twice.
    #[error("record {record} lists source {id:?} twice")]
    SourceTwice {
        /// The record at fault.
        record: usize,
        /// The source's id.
        id: String,
    },
    /// Two looks are of the same frame of one source. The engine applies
    /// one answer per frame, so such a log is two runs' put together.
    #[error("looks {first} and {second} are both of the frame at {pts_ns} ns of source {id:?}")]
    LookTwice {
        /// The earlier of the two looks.
        first: usize,
        /// The later one.
        second: usize,
        /// The source's id.
        id: String,
        /// The frame's PTS, in nanoseconds.
        pts_ns: u128,
    },
}

/// Scores `trace` (one run's records, in tick order) against `looks` (the
/// detector passes of that run, in any order) by `rules`; see the module
/// docs. `confidences` are the trackers' confidences the trace's file
/// carried for its subjects ([`crate::trace::confidence`]), empty for a
/// trace without them: nothing is then counted as tracked or unsure.
///
/// Fails only on input it cannot score: rules out of range, records out
/// of order or listing a source twice, or two looks of one frame. An
/// empty trace, a trace without looks and looks the trace does not show
/// all score, and the report says how little it measured.
pub fn score(
    trace: &[TraceRecord],
    confidences: &Confidences,
    looks: &[Look],
    rules: &Rules,
) -> Result<Report, ScoreError> {
    rules.validate()?;
    let steps = timeline::steps(trace, confidences)?;
    let passes = looks::by_source(looks)?;
    let late_from = trace
        .first()
        .map(|first| first.pts.saturating_add(rules.warm_up()));
    let ids: BTreeSet<&SourceId> = steps.keys().chain(passes.keys()).copied().collect();
    let sources = ids
        .into_iter()
        .map(|id| {
            let steps = steps.get(id).map_or(&[][..], Vec::as_slice);
            let passes = passes.get(id).map_or(&[][..], Vec::as_slice);
            let mut counts = report::Counts::default();
            timeline::lifecycle(steps, late_from, &mut counts);
            let seen = looks::place(steps, passes, rules, &mut counts);
            looks::score(steps, &seen, rules, &mut counts);
            moves::score(steps, &seen, rules, &mut counts);
            SourceScore::new(id.clone(), steps.len() as u64, counts)
        })
        .collect();
    let span = match (trace.first(), trace.last()) {
        (Some(first), Some(last)) => last.pts.saturating_sub(first.pts),
        _ => Duration::ZERO,
    };
    Ok(Report::new(*rules, trace.len() as u64, span, sources))
}

#[cfg(test)]
mod tests;
