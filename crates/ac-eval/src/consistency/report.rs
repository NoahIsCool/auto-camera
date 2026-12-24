//! The consistency report: every count per source and query, with their
//! sums, written as JSON.
//!
//! # Shape
//!
//! A [`Report`] holds the [`Rules`] it was counted by, the trace's length
//! and, per source in sorted order, a [`SourceScore`]: the source's own
//! totals and one [`QueryScore`] per query in sorted order. A query has a
//! row when a subject of the source ever had it or a look of the source
//! looked for it. Every count is a [`Tally`] field, a whole number:
//!
//! ```text
//! { "version": 1,
//!   "rules": { "on_iou": 0.3, "double_iou": 0.5, "narrow_width": 0.02,
//!              "jump_widths": 0.5, "chain_looks": 3, "warm_up_ns": 60000000000 },
//!   "ticks": 300, "span_ns": 9966666567,
//!   "total": { "looks": 75, "looks_unplaced": 0, "detections": 225, ... },
//!   "sources": [
//!     { "source": "stage", "ticks": 300,
//!       "total": { "looks": 75, ... },
//!       "queries": [ { "query": "person", "counts": { "looks": 75, ... } } ] } ] }
//! ```
//!
//! # Sums
//!
//! A source's `total` adds up its queries' tallies and the report's
//! `total` its sources', with two exceptions. The longest episode on
//! nothing is the largest, not the sum. And `looks` and `looks_unplaced`
//! of a source are its looks, each counted once: in a query's row a look
//! counts when it looked for that query, so a look for four prompts is
//! in four rows and once in the total.
//!
//! # Versions
//!
//! `version` is [`CONSISTENCY_VERSION`]. A report says what its numbers
//! mean only together with the definitions of its build, so
//! [`Report::from_json`] refuses any other version and any field it does
//! not know, rather than compare numbers that were counted differently;
//! a change to a definition or to this shape needs a new version. The
//! rules are written out for the same reason:
//! [`compare`](super::compare()) refuses a baseline counted by other
//! rules.
//!
//! # Invariants
//!
//! * Every number is a `u64` or one of the rules' finite thresholds, so a
//!   report always writes, reads back equal, and holds no NaN. Derived
//!   values that can have no value (a share of no detections, a rate over
//!   no time) are `None` from their methods and are not stored.
//! * Sources and queries are sorted by id, each once. Equal inputs give
//!   equal bytes.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{QueryId, SourceId};
use serde::{Deserialize, Serialize};

use super::Rules;

/// The report-format version this build writes and reads.
pub const CONSISTENCY_VERSION: u32 = 1;

/// The counts of one query on one source, or a sum of such; see
/// [`super`] for what each means and the module docs for how they add
/// up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tally {
    /// Placed looks (that looked for the query).
    pub looks: u64,
    /// Looks (that looked for the query) whose frame no tick shows.
    pub looks_unplaced: u64,
    /// Boxes the placed looks found (for the query) that can be compared.
    pub detections: u64,
    /// Boxes they found that cannot: not finite, without a size, or with
    /// a score that is no number.
    pub detections_ignored: u64,
    /// Subject ids that appeared.
    pub created: u64,
    /// Subject ids that went.
    pub retired: u64,
    /// Those of [`Self::retired`] after the warm-up.
    pub retired_late: u64,
    /// Changes from tracking to lost.
    pub lost: u64,
    /// Changes from lost to tracking.
    pub recovered: u64,
    /// Ticks on which a tracking subject's box jumped.
    pub jumps: u64,
    /// Detections with no tracking subject of their query on them.
    pub uncovered: u64,
    /// Those of [`Self::uncovered`] with a tracking subject of another
    /// query on them.
    pub uncovered_under_other: u64,
    /// Tracking subjects too many: plainly on a detection of their query
    /// that another subject has, per subject and look.
    pub doubled: u64,
    /// Tracking subjects with no detection of their query near, per
    /// subject and look.
    pub on_nothing: u64,
    /// Runs of consecutive looks on which one subject was on nothing.
    pub on_nothing_episodes: u64,
    /// The longest such run, in looks.
    pub on_nothing_longest: u64,
    /// Chains of detections that lasted long enough to be counted.
    pub chains: u64,
    /// Subject ids those chains had beyond their first.
    pub new_numbers: u64,
}

impl Tally {
    /// Adds `other` to the sum; see the module docs for the two fields
    /// that do not simply add. The longest episode is taken care of here;
    /// the looks of a source are set where its score is made. A sum too
    /// large for its type stays at the largest value: no report of a real
    /// run comes near it, and one that was written by hand must not make
    /// the sum wrap round to a small number.
    pub fn add(&mut self, other: &Tally) {
        let sum = |a: &mut u64, b: u64| *a = a.saturating_add(b);
        sum(&mut self.looks, other.looks);
        sum(&mut self.looks_unplaced, other.looks_unplaced);
        sum(&mut self.detections, other.detections);
        sum(&mut self.detections_ignored, other.detections_ignored);
        sum(&mut self.created, other.created);
        sum(&mut self.retired, other.retired);
        sum(&mut self.retired_late, other.retired_late);
        sum(&mut self.lost, other.lost);
        sum(&mut self.recovered, other.recovered);
        sum(&mut self.jumps, other.jumps);
        sum(&mut self.uncovered, other.uncovered);
        sum(&mut self.uncovered_under_other, other.uncovered_under_other);
        sum(&mut self.doubled, other.doubled);
        sum(&mut self.on_nothing, other.on_nothing);
        sum(&mut self.on_nothing_episodes, other.on_nothing_episodes);
        self.on_nothing_longest = self.on_nothing_longest.max(other.on_nothing_longest);
        sum(&mut self.chains, other.chains);
        sum(&mut self.new_numbers, other.new_numbers);
    }

    /// The share of the detections that a subject was on, in `0..=1`;
    /// `None` without detections.
    pub fn coverage(&self) -> Option<f64> {
        let covered = self.detections.saturating_sub(self.uncovered);
        (self.detections > 0).then(|| covered as f64 / self.detections as f64)
    }
}

/// How many of a source's looks found their tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Placed {
    /// Looks placed on a tick.
    pub(super) placed: u64,
    /// Looks whose frame no tick shows.
    pub(super) unplaced: u64,
}

/// One query's counts on one source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryScore {
    /// The query.
    pub query: QueryId,
    /// Its counts.
    pub counts: Tally,
}

/// One source's counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceScore {
    /// The source.
    pub source: SourceId,
    /// Records of the trace that list the source.
    pub ticks: u64,
    /// The sums over its queries; see the module docs.
    pub total: Tally,
    /// Its queries, sorted by id.
    pub queries: Vec<QueryScore>,
}

impl SourceScore {
    /// The score of `source`, listed by `ticks` records, from its
    /// queries' `rows` and the count of its looks.
    pub(super) fn new(
        source: SourceId,
        ticks: u64,
        looks: Placed,
        rows: BTreeMap<QueryId, Tally>,
    ) -> Self {
        let mut total = Tally::default();
        for tally in rows.values() {
            total.add(tally);
        }
        total.looks = looks.placed;
        total.looks_unplaced = looks.unplaced;
        Self {
            source,
            ticks,
            total,
            queries: rows
                .into_iter()
                .map(|(query, counts)| QueryScore { query, counts })
                .collect(),
        }
    }

    /// The counts of `query`, if the source has a row for it.
    pub fn query(&self, query: &str) -> Option<&Tally> {
        self.queries
            .iter()
            .find(|q| q.query.0 == query)
            .map(|q| &q.counts)
    }
}

/// A scored run; see the module docs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// Format version, [`CONSISTENCY_VERSION`].
    pub version: u32,
    /// The thresholds the counts were made by.
    pub rules: Rules,
    /// Records in the trace.
    pub ticks: u64,
    /// Time from the first record to the last, on the master clock, in
    /// nanoseconds.
    pub span_ns: u64,
    /// The sums over every source; see the module docs.
    pub total: Tally,
    /// Every source of the trace or of a look, sorted by id.
    pub sources: Vec<SourceScore>,
}

impl Report {
    /// The report of `sources` (sorted by id) over a trace of `ticks`
    /// records spanning `span`, counted by `rules`.
    pub(super) fn new(rules: Rules, ticks: u64, span: Duration, sources: Vec<SourceScore>) -> Self {
        let mut total = Tally::default();
        for source in &sources {
            total.add(&source.total);
        }
        Self {
            version: CONSISTENCY_VERSION,
            rules,
            ticks,
            span_ns: u64::try_from(span.as_nanos()).unwrap_or(u64::MAX),
            total,
            sources,
        }
    }

    /// The score of source `id`, if the report has it.
    pub fn source(&self, id: &str) -> Option<&SourceScore> {
        self.sources.iter().find(|s| s.source.0 == id)
    }

    /// The trace's time after the warm-up; zero for a trace no longer
    /// than the warm-up.
    pub fn late(&self) -> Duration {
        Duration::from_nanos(self.span_ns.saturating_sub(self.rules.warm_up_ns))
    }

    /// The late retirements of `tally` per minute of the trace's time
    /// after the warm-up; `None` for a trace no longer than the warm-up.
    pub fn retired_per_minute(&self, tally: &Tally) -> Option<f64> {
        let minutes = self.late().as_secs_f64() / 60.0;
        (minutes > 0.0).then(|| tally.retired_late as f64 / minutes)
    }

    /// The report as pretty-printed JSON ending in a newline.
    pub fn to_json(&self) -> String {
        // Whole numbers, finite thresholds and ids only, with no maps, so
        // serializing cannot fail.
        let mut text = serde_json::to_string_pretty(self).expect("a report always serializes");
        text.push('\n');
        text
    }

    /// Reads a report back from [`Report::to_json`]'s text, refusing any
    /// other format version than [`CONSISTENCY_VERSION`], rules that are
    /// out of range, fields this build does not know, and sources or
    /// queries that are listed twice or out of order (a file somebody
    /// edited: which of two rows would be compared is anyone's guess).
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        match value.get("version").and_then(serde_json::Value::as_u64) {
            Some(v) if v == u64::from(CONSISTENCY_VERSION) => {}
            Some(v) => {
                return Err(format!(
                    "format version {v} is not supported (this build reads {CONSISTENCY_VERSION})"
                ));
            }
            None => return Err("no format version".into()),
        }
        // Read from the text, not from the value, so that an error names
        // its line and column.
        let report: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        report.rules.validate().map_err(|e| e.to_string())?;
        if !report.sources.windows(2).all(|w| w[0].source < w[1].source) {
            return Err("the sources are not in the order of their ids, each once".into());
        }
        for source in &report.sources {
            if !source.queries.windows(2).all(|w| w[0].query < w[1].query) {
                return Err(format!(
                    "the queries of source {:?} are not in the order of their ids, each once",
                    source.source.0
                ));
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests;
