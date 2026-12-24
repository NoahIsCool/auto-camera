//! What the trace says by itself: each source's ticks in order, and the
//! counts that need no look (subjects created, retired, lost, recovered,
//! and boxes that jump).
//!
//! # Steps
//!
//! A source's *steps* are the records that list it, in order
//! ([`steps`]). A step holds the source's frame and its subjects by id;
//! of two subjects with one id in a record, which the engine never
//! writes, the first is taken. Every count below compares a step with the
//! one before it, so a record that leaves the source out is no step, and
//! the steps on either side of it are compared as neighbours.
//!
//! # The counts
//!
//! Each is counted for the query the subject has on the step where the
//! event shows. A subject whose primary query changes is counted where
//! it is at each event (created under its first query, retired under its
//! last); the change itself is no event.
//!
//! * **created**: an id on a step and not on the step before. The
//!   subjects of a source's first step are created there, so a trace cut
//!   from the middle of a run counts the subjects it starts with. An id
//!   that comes back after it was gone is created again: the store never
//!   reuses an id, so to an operator it is a new number either way.
//! * **retired**: an id on a step and not on the next. Subjects still
//!   there on the last step are not retired.
//! * **retired late**: the retirements on steps later than the warm-up
//!   ([`Rules::warm_up_ns`]) after the trace's first record. In the first
//!   minute a store fills and sorts out its slots; after it, on a stage
//!   where nobody leaves, each retirement is a number an operator lost.
//!   The per-minute rate ([`Report::retired_per_minute`](super::Report))
//!   divides by the time after the warm-up, so a trace a few seconds
//!   longer than the warm-up turns one retirement into a large rate.
//! * **lost**, **recovered**: an id that is tracking on one step and lost
//!   on the next, and the other way round. A subject that is retired
//!   while tracking was never lost.
//! * **jumps**: an id tracking on two ticks running whose box centre
//!   moved by more than [`Rules::jump_widths`] (half) of its width
//!   sideways or of its height vertically, by the wider and the taller of
//!   its two boxes. Only two steps one tick apart are compared: over a
//!   gap in the tick numbers (records were lost) or ticks the clock
//!   skipped, a subject may have walked that far.
//!
//! # What they do not say, and how they can be lowered
//!
//! * A retirement is right when a person leaves, and so is the subject
//!   created when they come back. These counts are faults only against
//!   the same footage: more of them than the baseline is churn.
//!   Admitting nothing lowers created and retired; the looks then count
//!   everything as uncovered.
//! * Never marking a subject lost lowers lost; its box is then on
//!   nothing at the looks. Retiring instead of losing moves the count to
//!   retired.
//! * A jump is the box, not the shot: framing smooths it. It is what a
//!   re-anchored tracker looks like, and also what the engine does by
//!   design when it admits a subject on the frame its look saw and walks
//!   it to the present on the next tick, and at the loop point of a
//!   looping clip. A store that drops a drifted subject and admits a new
//!   one in its place never jumps: it retires, creates and, where the
//!   thing has a chain, changes the thing's number instead.
//! * At the threshold, a correction of just under half a box is no jump
//!   and one of just over it is; a box that shrinks as it is re-anchored
//!   is judged by its larger size, so a small box that jumps onto a large
//!   one is judged by the large one.
//!
//! # Invariants
//!
//! * Per query, over the steps of one source: every created subject is
//!   retired or still there at the end, when no subject changed query.
//! * A subject with a box that is not usable ([`super::boxes::usable`])
//!   never jumps.
//! * Nothing overflows: tick numbers and times are compared, never added
//!   without a check.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId, TrackState};

use super::boxes::usable;
use super::{Rules, ScoreError, Tally};
use crate::trace::{SubjectTrace, TraceRecord};

/// One source on one record of the trace.
#[derive(Debug)]
pub(super) struct Step<'a> {
    /// The record's tick.
    pub(super) tick: u64,
    /// The record's time on the master clock.
    pub(super) pts: Duration,
    /// Ticks the clock skipped just before the record.
    pub(super) skipped: u64,
    /// PTS of the source's newest frame; `None` before the first.
    pub(super) frame: Option<Duration>,
    /// The source's subjects, in ascending id, each id once.
    subjects: Vec<&'a SubjectTrace>,
}

impl<'a> Step<'a> {
    /// The subject `id`, if it is there.
    pub(super) fn subject(&self, id: SubjectId) -> Option<&'a SubjectTrace> {
        self.subjects
            .binary_search_by_key(&id, |s| s.id)
            .ok()
            .map(|i| self.subjects[i])
    }

    /// Every subject, in ascending id.
    pub(super) fn subjects(&self) -> &[&'a SubjectTrace] {
        &self.subjects
    }

    /// The tracking subjects, in ascending id.
    pub(super) fn tracking(&self) -> impl Iterator<Item = &'a SubjectTrace> + '_ {
        self.subjects
            .iter()
            .copied()
            .filter(|s| s.state == TrackState::Tracking)
    }
}

/// The steps of every source of `trace`, by source; see the module docs.
/// Refuses records that are not in ascending tick order or that list a
/// source twice.
pub(super) fn steps(
    trace: &[TraceRecord],
) -> Result<BTreeMap<&SourceId, Vec<Step<'_>>>, ScoreError> {
    let mut by_source: BTreeMap<&SourceId, Vec<Step<'_>>> = BTreeMap::new();
    let mut previous: Option<u64> = None;
    for (i, record) in trace.iter().enumerate() {
        if let Some(previous) = previous
            && record.tick <= previous
        {
            return Err(ScoreError::TickOrder {
                record: i + 1,
                tick: record.tick,
                previous,
            });
        }
        previous = Some(record.tick);
        let mut listed = BTreeSet::new();
        for source in &record.sources {
            if !listed.insert(&source.id) {
                return Err(ScoreError::SourceTwice {
                    record: i + 1,
                    id: source.id.0.clone(),
                });
            }
            let mut subjects: BTreeMap<SubjectId, &SubjectTrace> = BTreeMap::new();
            for subject in &source.subjects {
                subjects.entry(subject.id).or_insert(subject);
            }
            by_source.entry(&source.id).or_default().push(Step {
                tick: record.tick,
                pts: record.pts,
                skipped: record.skipped,
                frame: source.frame.map(|f| f.pts),
                subjects: subjects.into_values().collect(),
            });
        }
    }
    Ok(by_source)
}

/// The row of `query` in `rows`, made if it is not there.
pub(super) fn row<'r>(rows: &'r mut BTreeMap<QueryId, Tally>, query: &QueryId) -> &'r mut Tally {
    if !rows.contains_key(query) {
        rows.insert(query.clone(), Tally::default());
    }
    rows.get_mut(query).expect("the row was just made")
}

/// Whether a box that went from `before` to `after` in one tick jumped;
/// see the module docs.
fn jumped(before: &Rect, after: &Rect, rules: &Rules) -> bool {
    if !(usable(before) && usable(after)) {
        return false;
    }
    let (a, b) = (before.center(), after.center());
    (a.x - b.x).abs() > rules.jump_widths * before.w.max(after.w)
        || (a.y - b.y).abs() > rules.jump_widths * before.h.max(after.h)
}

/// Counts what `steps`, one source's, say by themselves into `rows`, one
/// row per query that any subject had; see the module docs. A retirement
/// on a step later than `late_from` on the master clock is late.
pub(super) fn lifecycle(
    steps: &[Step<'_>],
    late_from: Option<Duration>,
    rules: &Rules,
    rows: &mut BTreeMap<QueryId, Tally>,
) {
    let mut previous: Option<&Step<'_>> = None;
    for step in steps {
        let next_tick =
            previous.is_some_and(|p| p.tick.checked_add(1) == Some(step.tick) && step.skipped == 0);
        for subject in step.subjects() {
            let tally = row(rows, &subject.query);
            let Some(before) = previous.and_then(|p| p.subject(subject.id)) else {
                tally.created += 1;
                continue;
            };
            match (before.state, subject.state) {
                (TrackState::Tracking, TrackState::Lost) => tally.lost += 1,
                (TrackState::Lost, TrackState::Tracking) => tally.recovered += 1,
                (TrackState::Tracking, TrackState::Tracking) => {
                    if next_tick && jumped(&before.bbox, &subject.bbox, rules) {
                        tally.jumps += 1;
                    }
                }
                (TrackState::Lost, TrackState::Lost) => {}
            }
        }
        for gone in previous.map_or(&[][..], Step::subjects) {
            if step.subject(gone.id).is_none() {
                let tally = row(rows, &gone.query);
                tally.retired += 1;
                tally.retired_late += u64::from(late_from.is_some_and(|t| step.pts > t));
            }
        }
        previous = Some(step);
    }
}

#[cfg(test)]
mod tests;
