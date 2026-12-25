//! A report held against a baseline: which fault counts rose and which
//! fell, and whether the two are of the same input at all.
//!
//! # Theory
//!
//! The counts of [`super`] have no limits to keep: how many things go
//! uncovered depends on the footage, the prompts and the studio's
//! settings. What can be judged is a change. A replay of one detection
//! log through two builds differs only by the builds, so a nightly check
//! scores tonight's replay and compares it with the report of an earlier
//! one that somebody looked at and accepted, the *baseline*.
//!
//! [`compare()`] goes through every row both reports have (the totals,
//! each source, each query of each source) and through every [`Metric`],
//! and keeps each count that differs by more than its tolerance as a
//! [`Delta`]. What a delta means is its metric's [`Kind`]
//! ([`metric`]):
//!
//! * A **fault** count that *rose* is what the comparison fails for. One
//!   that *fell* is an improvement, and is listed.
//! * An **information** count that differs is listed and decides
//!   nothing. It is there to explain the faults: fewer wrong jumps and
//!   more corrections is a store that puts its subjects back.
//! * An **input** count that differs means the two reports did not count
//!   the same footage, and every fault count beside it compares unlike
//!   with unlike: a log that does not belong to the trace places no
//!   looks, finds nothing uncovered, and would otherwise read as an
//!   improvement.
//!
//! A source or a query that only one of the two reports has cannot be
//! compared at all. It is listed ([`Absent`]), once (the queries of an
//! absent source are not listed again), and never passed over.
//!
//! # The outcome
//!
//! [`Comparison::outcome`] is one of three, asked in this order:
//!
//! 1. [`Outcome::OtherInput`]: an input count differs, a row is absent,
//!    or the baseline has the counts of certainty and the report lacks
//!    them (below). Nothing is said about the build.
//! 2. [`Outcome::FaultRose`]: on the same input, at least one fault count
//!    rose beyond its tolerance, in any row.
//! 3. [`Outcome::Passes`]: on the same input, no fault count rose.
//!
//! A fault count that rose is not made up for by others that fell: the
//! counts measure different things, and each can be lowered at the cost
//! of another ([`super`], "No count stands alone"). So the outcome is
//! not "better" or "worse" but what was counted, "2 fault counts rose, 9
//! fell", and the lines say which. A report that passes with counts that
//! fell leaves its baseline out of date: the next regression would hide
//! in the slack until someone replaces it.
//!
//! # Tolerances
//!
//! A tolerance is a count per metric, 0 unless given
//! ([`Tolerances`]), and applies to that metric in every row. Replays
//! are exact, so the default asks for the same numbers. A tolerance is
//! for comparing runs that are not replays of one log (two live runs,
//! whose looks fall on different frames), where a box that crosses a
//! gate by a hair moves a count by one ([`super::boxes`]). It is the
//! same for a query's row and for the totals, so a total can hide one
//! change per row; give none where a replay is compared. A count that
//! differs within its tolerance is no delta, but it is counted
//! ([`Comparison::tolerated`]), so that nobody is told that nothing
//! differs when something does.
//!
//! # Certainty
//!
//! The counts made from the fast tracker's confidence (`tracked`,
//! `unsure`, `unsure_on_a_thing`) exist only where the trace carries it
//! ([`Report::certain`]). When one of the two reports is of such a trace
//! and the other is not, those three are not compared, in any row:
//! against an absence a count neither rose nor fell.
//! [`Comparison::uncertain`] names the report that lacks them, so that a
//! reader is told. What that comes to depends on the side:
//!
//! * The **baseline** lacks them: nothing it was accepted with is
//!   missing, and the outcome is that of the other counts. (Its three
//!   counts stay unjudged until somebody makes a new baseline.)
//! * The **report** lacks them: one of the three is a fault count, and
//!   the baseline was accepted with it. A report that cannot show it is
//!   not the same kind of input (a trace the app wrote, not the eval
//!   runner), and passing it would take a fault out of the check without
//!   anybody deciding so: [`Outcome::OtherInput`].
//!
//! # Invariants
//!
//! * A report compared with itself passes with no delta.
//! * Only reports of this build's version and of equal rules are
//!   compared; anything else is an error, not an outcome.
//! * The result is a function of the two reports and the tolerances:
//!   rows in sorted order, metrics in [`Metric::ALL`]'s order.
//! * No information count changes the outcome, and no fault count that
//!   fell does.
//! * Every count compared is the same in both reports, a delta, or one
//!   of the tolerated: `tolerated` is 0 where no tolerance is given.

use std::collections::{BTreeMap, BTreeSet};

use ac_core::{QueryId, SourceId};
use thiserror::Error;

use super::report::{CONSISTENCY_VERSION, Report, Tally};

pub mod metric;

pub use metric::{Kind, Metric};

/// The tolerance of each metric; 0 for one not set. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tolerances(BTreeMap<Metric, u64>);

impl Tolerances {
    /// No tolerance: every count must be the same.
    pub fn exact() -> Self {
        Self::default()
    }

    /// Sets the tolerance of `metric`, and returns the one it had if it
    /// was set before.
    pub fn set(&mut self, metric: Metric, tolerance: u64) -> Option<u64> {
        self.0.insert(metric, tolerance)
    }

    /// The tolerance of `metric`.
    pub fn of(&self, metric: Metric) -> u64 {
        self.0.get(&metric).copied().unwrap_or(0)
    }
}

/// One count that differs between the two reports by more than its
/// tolerance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    /// The source of the row; `None` for the report's totals.
    pub source: Option<SourceId>,
    /// The query of the row; `None` for a source's totals.
    pub query: Option<QueryId>,
    /// The count.
    pub metric: Metric,
    /// Its value in the baseline.
    pub baseline: u64,
    /// Its value in the report compared.
    pub current: u64,
}

impl Delta {
    /// What the count is: input, fault or information.
    pub fn kind(&self) -> Kind {
        self.metric.kind()
    }

    /// Whether the count rose; it fell otherwise, since a delta is never
    /// of two equal values.
    pub fn rose(&self) -> bool {
        self.current > self.baseline
    }
}

/// One of the two reports of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The baseline.
    Baseline,
    /// The report compared with it.
    Current,
}

/// A source, or a query of a source, that one report lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absent {
    /// The source.
    pub source: SourceId,
    /// The query; `None` when the whole source is absent.
    pub query: Option<QueryId>,
    /// The report that lacks it.
    pub from: Side,
}

/// What a comparison comes to; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The same input, and no fault count rose beyond its tolerance.
    Passes,
    /// The same input, and at least one fault count rose beyond its
    /// tolerance.
    FaultRose,
    /// Not the same input: an input count differs, a source or a query
    /// is in one report only, or the report lacks the counts of
    /// certainty that its baseline has.
    OtherInput,
}

/// A report compared with its baseline; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comparison {
    /// Counts compared, equal ones included.
    pub compared: u64,
    /// The counts that differ by more than their tolerance: rows in
    /// sorted order (the totals, then each source's totals and its
    /// queries), metrics in [`Metric::ALL`]'s order.
    pub deltas: Vec<Delta>,
    /// What only one report has, sorted by source and query.
    pub absent: Vec<Absent>,
    /// The report whose trace did not carry the tracker's confidence
    /// when the other's did: the counts made from it were not compared.
    pub uncertain: Option<Side>,
    /// Counts that differ, by no more than their tolerance: none of the
    /// deltas, and not the same numbers either. Always 0 without
    /// tolerances.
    pub tolerated: u64,
}

impl Comparison {
    /// The deltas of the counts of `kind`.
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Delta> + '_ {
        self.deltas.iter().filter(move |delta| delta.kind() == kind)
    }

    /// How many counts of `kind` rose.
    pub fn rose(&self, kind: Kind) -> u64 {
        self.of(kind).filter(|delta| delta.rose()).count() as u64
    }

    /// How many counts of `kind` fell.
    pub fn fell(&self, kind: Kind) -> u64 {
        self.of(kind).filter(|delta| !delta.rose()).count() as u64
    }

    /// What the comparison comes to; see the module docs.
    pub fn outcome(&self) -> Outcome {
        if !self.absent.is_empty()
            || self.of(Kind::Input).next().is_some()
            || self.lacks_certainty()
        {
            Outcome::OtherInput
        } else if self.rose(Kind::Fault) > 0 {
            Outcome::FaultRose
        } else {
            Outcome::Passes
        }
    }

    /// Whether the report lacks the counts of certainty that its
    /// baseline has, which makes it other input; see the module docs.
    pub fn lacks_certainty(&self) -> bool {
        self.uncertain == Some(Side::Current)
    }

    /// Whether the report is of the baseline's input and no fault count
    /// rose: [`Outcome::Passes`].
    pub fn passes(&self) -> bool {
        self.outcome() == Outcome::Passes
    }
}

/// Why two reports cannot be compared.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CompareError {
    /// A report is of another format version.
    #[error(
        "the {which} is of format version {found}, and this build compares version {}",
        CONSISTENCY_VERSION
    )]
    Version {
        /// Which of the two reports: "baseline" or "report".
        which: &'static str,
        /// Its version.
        found: u32,
    },
    /// The two reports were counted by different rules.
    #[error("the baseline was counted by other rules ({0}); make a new baseline")]
    Rules(String),
}

/// Compares `current` with `baseline`, with `tolerances`; see the module
/// docs.
pub fn compare(
    baseline: &Report,
    current: &Report,
    tolerances: &Tolerances,
) -> Result<Comparison, CompareError> {
    for (name, report) in [("baseline", baseline), ("report", current)] {
        if report.version != CONSISTENCY_VERSION {
            return Err(CompareError::Version {
                which: name,
                found: report.version,
            });
        }
    }
    if baseline.rules != current.rules {
        return Err(CompareError::Rules(format!(
            "{:?} against {:?}",
            baseline.rules, current.rules
        )));
    }
    let uncertain = match (baseline.certain(), current.certain()) {
        (true, false) => Some(Side::Current),
        (false, true) => Some(Side::Baseline),
        _ => None,
    };
    let mut out = Comparison {
        uncertain,
        ..Comparison::default()
    };
    let mut row = |source: Option<&SourceId>,
                   query: Option<&QueryId>,
                   ticks: Option<(u64, u64)>,
                   tallies: (&Tally, &Tally)| {
        for metric in Metric::ALL {
            if uncertain.is_some() && metric.of_certainty() {
                continue;
            }
            let values = match metric {
                Metric::Ticks => ticks,
                _ => metric.of(tallies.0).zip(metric.of(tallies.1)),
            };
            let Some((before, now)) = values else {
                continue;
            };
            out.compared += 1;
            if before.abs_diff(now) > tolerances.of(metric) {
                out.deltas.push(Delta {
                    source: source.cloned(),
                    query: query.cloned(),
                    metric,
                    baseline: before,
                    current: now,
                });
            } else if before != now {
                out.tolerated += 1;
            }
        }
    };
    row(
        None,
        None,
        Some((baseline.ticks, current.ticks)),
        (&baseline.total, &current.total),
    );
    let mut absent = Vec::new();
    for (id, pair) in both(&baseline.sources, &current.sources, |s| &s.source) {
        let (before, now) = match pair {
            (Some(before), Some(now)) => (before, now),
            (before, _) => {
                absent.push(Absent {
                    source: id.clone(),
                    query: None,
                    from: lacking(before.is_some()),
                });
                continue;
            }
        };
        let ticks = Some((before.ticks, now.ticks));
        row(Some(id), None, ticks, (&before.total, &now.total));
        for (query, pair) in both(&before.queries, &now.queries, |q| &q.query) {
            match pair {
                (Some(b), Some(n)) => row(Some(id), Some(query), None, (&b.counts, &n.counts)),
                (b, _) => absent.push(Absent {
                    source: id.clone(),
                    query: Some(query.clone()),
                    from: lacking(b.is_some()),
                }),
            }
        }
    }
    out.absent = absent;
    Ok(out)
}

/// The side that lacks a row which the baseline has (`in_baseline`) or
/// has not.
fn lacking(in_baseline: bool) -> Side {
    if in_baseline {
        Side::Current
    } else {
        Side::Baseline
    }
}

/// A key with the item of each side that has it: the baseline's, then
/// the compared report's.
type Sides<'a, K, T> = (&'a K, (Option<&'a T>, Option<&'a T>));

/// Every key of `before` or `now`, sorted, with the item of each side
/// that has it (the first, should a side list a key twice).
fn both<'a, T, K: Ord>(
    before: &'a [T],
    now: &'a [T],
    key: impl Fn(&'a T) -> &'a K,
) -> Vec<Sides<'a, K, T>> {
    let keys: BTreeSet<&K> = before.iter().chain(now).map(&key).collect();
    let find = |items: &'a [T], k: &K| items.iter().find(|item| key(item) == k);
    keys.into_iter()
        .map(|k| (k, (find(before, k), find(now, k))))
        .collect()
}

#[cfg(test)]
mod tests;
