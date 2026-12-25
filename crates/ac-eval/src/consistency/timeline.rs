//! What the trace says by itself: each source's ticks in order, and the
//! counts that need no look (subjects created, retired, lost and
//! recovered).
//!
//! # Steps
//!
//! A source's *steps* are the records that list it, in order
//! ([`steps`]). A step holds the source's frame and its subjects by id,
//! each with the confidence its tracker had in it on that tick where the
//! trace carries one ([`crate::trace::confidence`]); of two subjects with
//! one id in a record, which the engine never writes, the first is taken,
//! and the reader of confidences takes the same one, so a box is never
//! judged by another entry's confidence.
//! Every count below compares a step with the one before it, so a record
//! that leaves the source out is no step, and the steps on either side of
//! it are compared as neighbours.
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
//!   ([`Rules::warm_up_ns`](super::Rules)) after the trace's first record.
//!   In the first minute a store fills and sorts out its slots; after it,
//!   on a stage where nobody leaves, each retirement is a number an
//!   operator lost. The per-minute rate
//!   ([`Report::retired_per_minute`](super::Report)) divides by the time
//!   after the warm-up, so a trace a few seconds longer than the warm-up
//!   turns one retirement into a large rate.
//! * **lost**, **recovered**: an id that is tracking on one step and lost
//!   on the next, and the other way round. A subject that is retired
//!   while tracking was never lost.
//!
//! Boxes that jump are also read from the steps, but judged by the looks
//! around them: see [`super::moves`].
//!
//! # What they do not say, and how they can be lowered
//!
//! * A retirement is right when a person leaves, and so is the subject
//!   created when they come back. Created and retired are therefore
//!   reported and judged by nobody; a retirement after the warm-up and a
//!   subject lost are faults only against the same footage, where more of
//!   them than the baseline is churn.
//! * Admitting nothing lowers created and retired; the looks then count
//!   everything as uncovered.
//! * Never marking a subject lost lowers lost; its box is then on
//!   nothing at the looks. Retiring instead of losing moves the count to
//!   retired.
//!
//! # Invariants
//!
//! * Per query, over the steps of one source: every created subject is
//!   retired or still there at the end, when no subject changed query.
//! * A step's subjects are in ascending id, each id once, and a
//!   confidence is a finite number.
//! * Nothing overflows: tick numbers and times are compared, never added
//!   without a check.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ac_core::{SourceId, SubjectId, TrackState};

use super::ScoreError;
use super::report::Counts;
use crate::trace::{Confidences, SubjectTrace, TraceRecord};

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
    /// The tracker's confidence in each of `subjects`, where the trace
    /// carries one.
    confidences: Vec<Option<f32>>,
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

    /// The subject `id` if it is there and tracking.
    pub(super) fn tracked(&self, id: SubjectId) -> Option<&'a SubjectTrace> {
        self.subject(id).filter(|s| s.state == TrackState::Tracking)
    }

    /// The tracking subjects that carry their tracker's confidence, each
    /// with it, in ascending id.
    pub(super) fn confident(&self) -> impl Iterator<Item = (&'a SubjectTrace, f32)> + '_ {
        let both = self.subjects.iter().copied().zip(&self.confidences);
        both.filter(|(s, _)| s.state == TrackState::Tracking)
            .filter_map(|(s, c)| c.map(|c| (s, c)))
    }
}

/// The steps of every source of `trace`, by source, with the confidences
/// that `confidences` has for their subjects; see the module docs.
/// Refuses records that are not in ascending tick order or that list a
/// source twice.
pub(super) fn steps<'a>(
    trace: &'a [TraceRecord],
    confidences: &Confidences,
) -> Result<BTreeMap<&'a SourceId, Vec<Step<'a>>>, ScoreError> {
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
            let subjects: Vec<&SubjectTrace> = subjects.into_values().collect();
            let sure = |s: &&SubjectTrace| confidences.of(record.tick, &source.id, s.id);
            by_source.entry(&source.id).or_default().push(Step {
                tick: record.tick,
                pts: record.pts,
                skipped: record.skipped,
                frame: source.frame.map(|f| f.pts),
                confidences: subjects.iter().map(sure).collect(),
                subjects,
            });
        }
    }
    Ok(by_source)
}

/// Counts what `steps`, one source's, say by themselves into `counts`,
/// in the row of the query each subject had; see the module docs. A
/// retirement on a step later than `late_from` on the master clock is
/// late.
pub(super) fn lifecycle(steps: &[Step<'_>], late_from: Option<Duration>, counts: &mut Counts) {
    let mut previous: Option<&Step<'_>> = None;
    for step in steps {
        for subject in step.subjects() {
            let tally = counts.row(&subject.query);
            let Some(before) = previous.and_then(|p| p.subject(subject.id)) else {
                tally.created += 1;
                continue;
            };
            match (before.state, subject.state) {
                (TrackState::Tracking, TrackState::Lost) => tally.lost += 1,
                (TrackState::Lost, TrackState::Tracking) => tally.recovered += 1,
                (TrackState::Tracking, TrackState::Tracking)
                | (TrackState::Lost, TrackState::Lost) => {}
            }
        }
        for gone in previous.map_or(&[][..], Step::subjects) {
            if step.subject(gone.id).is_none() {
                let tally = counts.row(&gone.query);
                tally.retired += 1;
                tally.retired_late += u64::from(late_from.is_some_and(|t| step.pts > t));
            }
        }
        previous = Some(step);
    }
}

#[cfg(test)]
mod tests;
