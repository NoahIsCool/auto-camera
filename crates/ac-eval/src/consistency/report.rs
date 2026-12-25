//! The consistency report: every count per source and query, with their
//! totals, written as JSON.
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
//! { "version": 2,
//!   "rules": { "on_iou": 0.3, "double_iou": 0.5, "thing_iou": 0.5,
//!              "narrow_width": 0.02, "jump_widths": 0.5, "look_reach_ns": 3000000000,
//!              "unsure_below": 0.5, "chain_looks": 3, "warm_up_ns": 60000000000 },
//!   "ticks": 300, "span_ns": 9966666567,
//!   "total": { "looks": 75, "looks_unplaced": 0, "things": 225, ... },
//!   "sources": [
//!     { "source": "stage", "ticks": 300,
//!       "total": { "looks": 75, ... },
//!       "queries": [ { "query": "person", "counts": { "looks": 75, ... } } ] } ] }
//! ```
//!
//! # Rows and totals
//!
//! A query's row counts what bears its name: the looks that looked for
//! it, the things it boxed, the chains it ever boxed, and the subjects
//! listed under it. A source's `total` counts the source:
//!
//! * What is a subject's adds up over the rows, since a subject is listed
//!   under one query at a time: created, retired, retired late, lost,
//!   recovered, jumps, corrections, wrong jumps, tracked, unsure, unsure
//!   on a thing, doubled, on nothing and its episodes. So do the ignored
//!   boxes (a box has one query) and `without_own_prompt`, which is
//!   counted per thing *and* prompt.
//! * What can be under several prompts at once is counted once: `looks`
//!   and `looks_unplaced` (a look for four prompts is in four rows),
//!   `things` and `uncovered` (a thing two prompts boxed is in two rows),
//!   `chains` and `new_numbers` (a chain is in the row of every prompt
//!   that ever boxed it). These totals are at least the largest row, and
//!   at most the sum of their rows, with one exception: a look that
//!   looked for no prompt is a look of its source and of no row, so
//!   `looks` and `looks_unplaced` can exceed that sum.
//! * The longest episode on nothing is the largest, not the sum.
//!
//! The report's `total` adds up its sources' totals (a look, a thing and
//! a chain are of one source), again with the longest episode as the
//! largest.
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
//! Version 1 counted boxes of one prompt where this one counts things:
//! its `uncovered`, `doubled`, `on_nothing`, `chains` and `new_numbers`
//! are other numbers under the same names, and its `jumps` are this
//! version's without the floor width. A baseline of version 1 is made
//! again by scoring its run with this build.
//!
//! # Invariants
//!
//! * Every number is a `u64` or one of the rules' finite thresholds, so a
//!   report always writes, reads back equal, and holds no NaN. Derived
//!   values that can have no value (a rate over no time) are `None` from
//!   their methods and are not stored.
//! * Sources and queries are sorted by id, each once. Equal inputs give
//!   equal bytes.
//! * In every row and total: `uncovered <= things`,
//!   `corrections + wrong_jumps <= jumps`,
//!   `unsure_on_a_thing <= unsure <= tracked`, and
//!   `on_nothing_episodes <= on_nothing`; in a row also
//!   `uncovered <= without_own_prompt <= things`.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{QueryId, SourceId};
use serde::{Deserialize, Serialize};

use super::Rules;

/// The report-format version this build writes and reads.
pub const CONSISTENCY_VERSION: u32 = 2;

/// The counts of one query on one source, or the totals of a source or
/// of a report; see [`super`] for what each means and the module docs
/// for how rows make totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tally {
    /// Placed looks (that looked for the query).
    pub looks: u64,
    /// Looks (that looked for the query) whose frame no tick shows.
    pub looks_unplaced: u64,
    /// Things the placed looks found (that the query boxed).
    pub things: u64,
    /// Boxes they found (for the query) that cannot be compared: not
    /// finite, without a size, or with a score that is no number.
    pub boxes_ignored: u64,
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
    /// Those of [`Self::jumps`] that landed on a thing.
    pub corrections: u64,
    /// Those of [`Self::jumps`] that landed on nothing.
    pub wrong_jumps: u64,
    /// Ticks on which a tracking subject carried its tracker's
    /// confidence; 0 for a trace that does not carry it.
    pub tracked: u64,
    /// Those of [`Self::tracked`] on which the tracker was unsure.
    pub unsure: u64,
    /// Those of [`Self::unsure`] on which a thing was on the subject's
    /// box.
    pub unsure_on_a_thing: u64,
    /// Things (that the query boxed) with no tracking subject of any
    /// query on them.
    pub uncovered: u64,
    /// Things the query boxed with no tracking subject listed under that
    /// query on them.
    pub without_own_prompt: u64,
    /// Tracking subjects too many: plainly on a thing that another
    /// subject has, per subject and look.
    pub doubled: u64,
    /// Tracking subjects with nothing where they are, per subject and
    /// look.
    pub on_nothing: u64,
    /// Runs of consecutive looks on which one subject was on nothing.
    pub on_nothing_episodes: u64,
    /// The longest such run, in looks.
    pub on_nothing_longest: u64,
    /// Chains of things (that the query ever boxed) that lasted long
    /// enough to be counted.
    pub chains: u64,
    /// Subject ids those chains had beyond their first.
    pub new_numbers: u64,
}

impl Tally {
    /// Adds `other` to the sum, field by field, except the longest
    /// episode, of which the larger is kept. The counts that a source
    /// counts once (see the module docs) are set where its score is
    /// made. A sum too large for its type stays at the largest value: no
    /// report of a real run comes near it, and one that was written by
    /// hand must not make the sum wrap round to a small number.
    pub fn add(&mut self, other: &Tally) {
        let sum = |a: &mut u64, b: u64| *a = a.saturating_add(b);
        sum(&mut self.looks, other.looks);
        sum(&mut self.looks_unplaced, other.looks_unplaced);
        sum(&mut self.things, other.things);
        sum(&mut self.boxes_ignored, other.boxes_ignored);
        sum(&mut self.created, other.created);
        sum(&mut self.retired, other.retired);
        sum(&mut self.retired_late, other.retired_late);
        sum(&mut self.lost, other.lost);
        sum(&mut self.recovered, other.recovered);
        sum(&mut self.jumps, other.jumps);
        sum(&mut self.corrections, other.corrections);
        sum(&mut self.wrong_jumps, other.wrong_jumps);
        sum(&mut self.tracked, other.tracked);
        sum(&mut self.unsure, other.unsure);
        sum(&mut self.unsure_on_a_thing, other.unsure_on_a_thing);
        sum(&mut self.uncovered, other.uncovered);
        sum(&mut self.without_own_prompt, other.without_own_prompt);
        sum(&mut self.doubled, other.doubled);
        sum(&mut self.on_nothing, other.on_nothing);
        sum(&mut self.on_nothing_episodes, other.on_nothing_episodes);
        self.on_nothing_longest = self.on_nothing_longest.max(other.on_nothing_longest);
        sum(&mut self.chains, other.chains);
        sum(&mut self.new_numbers, other.new_numbers);
    }

    /// The jumps that could not be judged, for want of a look in reach.
    pub fn jumps_unjudged(&self) -> u64 {
        self.jumps
            .saturating_sub(self.corrections)
            .saturating_sub(self.wrong_jumps)
    }
}

/// Where one source's counts are gathered while it is scored: a row per
/// query, and beside them what the source counts once however many
/// prompts it is under; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Counts {
    /// The rows, by query.
    rows: BTreeMap<QueryId, Tally>,
    /// The source's own looks, unplaced looks, things, uncovered things,
    /// chains and new numbers. Its other fields are not used.
    whole: Tally,
}

impl Counts {
    /// The row of `query`, made if it is not there.
    pub(super) fn row(&mut self, query: &QueryId) -> &mut Tally {
        if !self.rows.contains_key(query) {
            self.rows.insert(query.clone(), Tally::default());
        }
        self.rows.get_mut(query).expect("the row was just made")
    }

    /// The source's own counts: only those it counts once are read.
    pub(super) fn whole(&mut self) -> &mut Tally {
        &mut self.whole
    }

    /// The rows, by query.
    #[cfg(test)]
    pub(super) fn rows(&self) -> &BTreeMap<QueryId, Tally> {
        &self.rows
    }

    /// Counts made by hand: `rows`, and of what a source counts once the
    /// sums of the rows, as if no look, thing or chain were under two
    /// prompts, except the looks, which are those of the row that has
    /// most.
    #[cfg(test)]
    pub(super) fn of_rows(rows: BTreeMap<QueryId, Tally>) -> Self {
        let mut whole = Tally::default();
        for tally in rows.values() {
            whole.add(tally);
        }
        whole.looks = rows.values().map(|t| t.looks).max().unwrap_or(0);
        whole.looks_unplaced = rows.values().map(|t| t.looks_unplaced).max().unwrap_or(0);
        Self { rows, whole }
    }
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
    /// The source's totals; see the module docs.
    pub total: Tally,
    /// Its queries, sorted by id.
    pub queries: Vec<QueryScore>,
}

impl SourceScore {
    /// The score of `source`, listed by `ticks` records, from its
    /// `counts`.
    pub(super) fn new(source: SourceId, ticks: u64, counts: Counts) -> Self {
        let Counts { rows, whole } = counts;
        let mut total = Tally::default();
        for tally in rows.values() {
            total.add(tally);
        }
        total.looks = whole.looks;
        total.looks_unplaced = whole.looks_unplaced;
        total.things = whole.things;
        total.uncovered = whole.uncovered;
        total.chains = whole.chains;
        total.new_numbers = whole.new_numbers;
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
    /// The totals over every source; see the module docs.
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

    /// Whether the trace carried the fast tracker's confidence: some
    /// tracking subject had one on some tick. Without it nothing is
    /// counted as unsure, which is then an absence and not a zero.
    pub fn certain(&self) -> bool {
        self.total.tracked > 0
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
            Some(v) if v < u64::from(CONSISTENCY_VERSION) => {
                return Err(format!(
                    "format version {v} is not supported (this build reads \
                     {CONSISTENCY_VERSION}): its counts were defined differently, so score \
                     that run again with this build"
                ));
            }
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
