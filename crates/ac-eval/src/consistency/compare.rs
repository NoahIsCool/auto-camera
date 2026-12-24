//! A report held against a baseline: which counts are worse, equal or
//! better.
//!
//! # Theory
//!
//! The counts of [`super`] have no limits to keep: how many detections go
//! uncovered depends on the footage, the prompts and the studio's
//! settings. What can be judged is a change. A replay of one detection
//! log through two builds differs only by the builds, so a nightly check
//! scores tonight's replay and compares it with the report of an earlier
//! one that somebody looked at and accepted, the *baseline*.
//!
//! [`compare()`] goes through every row both reports have (the totals,
//! each source, each query of each source) and through every [`Metric`]:
//!
//! * A **fault** count ([`Kind::Fault`]) is [`Verdict::Worse`] when it
//!   went up by more than the metric's tolerance, [`Verdict::Better`]
//!   when it went down by more than that, and [`Verdict::Equal`]
//!   otherwise.
//! * An **input** count ([`Kind::Input`]: ticks, looks, detections,
//!   chains) is a property of the trace's length and of the log, not of
//!   the build. When it differs by more than its tolerance the two
//!   reports did not count the same footage, and every fault count
//!   beside it compares unlike with unlike. That is
//!   [`Verdict::Changed`], which is never better: a log that does not
//!   belong to the trace places no looks, finds nothing uncovered,
//!   and would otherwise pass as an improvement.
//!
//! A source or a query that only one of the two reports has cannot be
//! compared at all. It is listed ([`Absent`]), once (the queries of an
//! absent source are not listed again), and never passed over.
//!
//! The comparison [`passes`](Comparison::passes) when nothing is worse,
//! nothing changed and nothing is absent. So "better" passes: the
//! baseline is then out of date, and the next regression would hide in
//! the slack until someone replaces it.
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
//! change per row; give none where a replay is compared.
//!
//! # Not compared
//!
//! [`Tally::recovered`] and [`Tally::uncovered_under_other`] explain
//! other counts and have no direction of their own (more recoveries are
//! good after as many losses and bad after more), so they are in the
//! report and not in the comparison.
//!
//! Coverage ([`Tally::coverage`]) is no metric of its own either: it is
//! the uncovered count over the detections, and the detections are an
//! input. Where they are equal, coverage went down exactly when
//! uncovered went up; where they are not, the comparison fails for that.
//!
//! # Invariants
//!
//! * A report compared with itself passes with every verdict equal.
//! * Only reports of this build's version and of equal rules are
//!   compared; anything else is an error, not a verdict.
//! * The result is a function of the two reports and the tolerances:
//!   rows in sorted order, metrics in [`Metric::ALL`]'s order.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ac_core::{QueryId, SourceId};
use thiserror::Error;

use super::report::{CONSISTENCY_VERSION, Report, Tally};

/// What a compared count is; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A property of the input: any change means other footage.
    Input,
    /// A count of faults: lower is better.
    Fault,
}

/// A count that [`compare()`] compares, named as in the report's JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metric {
    /// Records of the trace (a source's, or all); not in a query's row.
    Ticks,
    /// [`Tally::looks`].
    Looks,
    /// [`Tally::looks_unplaced`].
    LooksUnplaced,
    /// [`Tally::detections`].
    Detections,
    /// [`Tally::detections_ignored`].
    DetectionsIgnored,
    /// [`Tally::chains`].
    Chains,
    /// [`Tally::created`].
    Created,
    /// [`Tally::retired`].
    Retired,
    /// [`Tally::retired_late`].
    RetiredLate,
    /// [`Tally::lost`].
    Lost,
    /// [`Tally::jumps`].
    Jumps,
    /// [`Tally::uncovered`].
    Uncovered,
    /// [`Tally::doubled`].
    Doubled,
    /// [`Tally::on_nothing`].
    OnNothing,
    /// [`Tally::on_nothing_episodes`].
    OnNothingEpisodes,
    /// [`Tally::on_nothing_longest`].
    OnNothingLongest,
    /// [`Tally::new_numbers`].
    NewNumbers,
}

impl Metric {
    /// Every metric, inputs first, in the order they are compared.
    pub const ALL: [Metric; 17] = [
        Metric::Ticks,
        Metric::Looks,
        Metric::LooksUnplaced,
        Metric::Detections,
        Metric::DetectionsIgnored,
        Metric::Chains,
        Metric::Created,
        Metric::Retired,
        Metric::RetiredLate,
        Metric::Lost,
        Metric::Jumps,
        Metric::Uncovered,
        Metric::Doubled,
        Metric::OnNothing,
        Metric::OnNothingEpisodes,
        Metric::OnNothingLongest,
        Metric::NewNumbers,
    ];

    /// The metric's name: its field in the report's JSON.
    pub fn name(self) -> &'static str {
        match self {
            Metric::Ticks => "ticks",
            Metric::Looks => "looks",
            Metric::LooksUnplaced => "looks_unplaced",
            Metric::Detections => "detections",
            Metric::DetectionsIgnored => "detections_ignored",
            Metric::Chains => "chains",
            Metric::Created => "created",
            Metric::Retired => "retired",
            Metric::RetiredLate => "retired_late",
            Metric::Lost => "lost",
            Metric::Jumps => "jumps",
            Metric::Uncovered => "uncovered",
            Metric::Doubled => "doubled",
            Metric::OnNothing => "on_nothing",
            Metric::OnNothingEpisodes => "on_nothing_episodes",
            Metric::OnNothingLongest => "on_nothing_longest",
            Metric::NewNumbers => "new_numbers",
        }
    }

    /// The metric named `name`, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// Whether the metric counts input or faults.
    pub fn kind(self) -> Kind {
        match self {
            Metric::Ticks
            | Metric::Looks
            | Metric::LooksUnplaced
            | Metric::Detections
            | Metric::DetectionsIgnored
            | Metric::Chains => Kind::Input,
            _ => Kind::Fault,
        }
    }

    /// The metric's value in `tally`; `None` for [`Metric::Ticks`], which
    /// is not a tally's.
    fn of(self, tally: &Tally) -> Option<u64> {
        Some(match self {
            Metric::Ticks => return None,
            Metric::Looks => tally.looks,
            Metric::LooksUnplaced => tally.looks_unplaced,
            Metric::Detections => tally.detections,
            Metric::DetectionsIgnored => tally.detections_ignored,
            Metric::Chains => tally.chains,
            Metric::Created => tally.created,
            Metric::Retired => tally.retired,
            Metric::RetiredLate => tally.retired_late,
            Metric::Lost => tally.lost,
            Metric::Jumps => tally.jumps,
            Metric::Uncovered => tally.uncovered,
            Metric::Doubled => tally.doubled,
            Metric::OnNothing => tally.on_nothing,
            Metric::OnNothingEpisodes => tally.on_nothing_episodes,
            Metric::OnNothingLongest => tally.on_nothing_longest,
            Metric::NewNumbers => tally.new_numbers,
        })
    }
}

impl fmt::Display for Metric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What became of one count; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// A fault count went up by more than its tolerance.
    Worse,
    /// An input count differs by more than its tolerance.
    Changed,
    /// Within the tolerance.
    Equal,
    /// A fault count went down by more than its tolerance.
    Better,
}

impl Verdict {
    /// The verdict in a word.
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Worse => "worse",
            Verdict::Changed => "changed",
            Verdict::Equal => "equal",
            Verdict::Better => "better",
        }
    }

    /// The verdict on a count of `kind` that was `baseline` and is
    /// `current`, with `tolerance`.
    pub fn of(kind: Kind, baseline: u64, current: u64, tolerance: u64) -> Self {
        if baseline.abs_diff(current) <= tolerance {
            Verdict::Equal
        } else if kind == Kind::Input {
            Verdict::Changed
        } else if current > baseline {
            Verdict::Worse
        } else {
            Verdict::Better
        }
    }
}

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

/// One count that is not equal in the two reports.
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
    /// The verdict, never [`Verdict::Equal`].
    pub verdict: Verdict,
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

/// A report compared with its baseline; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comparison {
    /// Counts compared, equal ones included.
    pub compared: u64,
    /// The counts that are not equal: rows in sorted order (the totals,
    /// then each source's totals and its queries), metrics in
    /// [`Metric::ALL`]'s order.
    pub deltas: Vec<Delta>,
    /// What only one report has, sorted by source and query.
    pub absent: Vec<Absent>,
}

impl Comparison {
    /// How many counts got `verdict`.
    pub fn count(&self, verdict: Verdict) -> u64 {
        if verdict == Verdict::Equal {
            self.compared.saturating_sub(self.deltas.len() as u64)
        } else {
            self.deltas.iter().filter(|d| d.verdict == verdict).count() as u64
        }
    }

    /// Whether the report is at least as good as its baseline on the same
    /// input: nothing worse, nothing changed, nothing absent.
    pub fn passes(&self) -> bool {
        self.absent.is_empty() && self.count(Verdict::Worse) + self.count(Verdict::Changed) == 0
    }

    /// The comparison in one verdict: worse when it does not pass,
    /// better when it passes with a count that is better, else equal.
    pub fn verdict(&self) -> Verdict {
        if !self.passes() {
            Verdict::Worse
        } else if self.deltas.is_empty() {
            Verdict::Equal
        } else {
            Verdict::Better
        }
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
    let mut out = Comparison::default();
    let mut row = |source: Option<&SourceId>,
                   query: Option<&QueryId>,
                   ticks: Option<(u64, u64)>,
                   tallies: (&Tally, &Tally)| {
        for metric in Metric::ALL {
            let values = match metric {
                Metric::Ticks => ticks,
                _ => metric.of(tallies.0).zip(metric.of(tallies.1)),
            };
            let Some((before, now)) = values else {
                continue;
            };
            out.compared += 1;
            let verdict = Verdict::of(metric.kind(), before, now, tolerances.of(metric));
            if verdict != Verdict::Equal {
                out.deltas.push(Delta {
                    source: source.cloned(),
                    query: query.cloned(),
                    metric,
                    baseline: before,
                    current: now,
                    verdict,
                });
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
