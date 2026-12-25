//! Builders for the consistency tests: a small trace and looks whose
//! numbers are easy to work out by hand.
//!
//! The clip ticks ten times a second. Tick `n` is at `n * 100` ms on the
//! master clock and shows the frame with that PTS, unless the test says
//! otherwise, so a look "at tick `n`" is a look at the frame of
//! [`at`]`(n)`. Records have one source, [`CAM`], unless built with
//! [`record`]. Boxes are made with [`person`] (0.1 wide, 0.4 tall) and
//! [`mic`] (0.008 wide, narrow), at a given left edge.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId, TrackState};

use super::report::Counts;
use super::{Found, Look, Report, Rules, SourceScore, Tally, score};
use crate::trace::{
    Confidences, FrameTag, SourceTrace, SubjectTrace, SwitcherTrace, TRACE_VERSION, TraceRecord,
};

/// The source of every record that names no other.
pub const CAM: &str = "cam";

/// The query of [`subject`] and [`look`].
pub const PERSON: &str = "person";

/// A second query, whose boxes are on the same people.
pub const SPEAKER: &str = "speaker";

/// The time of tick `n`, and the PTS of the frame it shows.
pub fn at(n: u64) -> Duration {
    Duration::from_millis(n * 100)
}

/// A person's box with its left edge at `x`: 0.1 wide and 0.4 tall.
pub fn person(x: f64) -> Rect {
    Rect::new(x, 0.3, 0.1, 0.4)
}

/// A microphone's box with its left edge at `x`: 0.008 wide, which is
/// narrow, and 0.06 tall.
pub fn mic(x: f64) -> Rect {
    Rect::new(x, 0.4, 0.008, 0.06)
}

/// A tracking subject `id` of `query` at `bbox`.
pub fn subject_of(query: &str, id: u32, bbox: Rect) -> SubjectTrace {
    SubjectTrace {
        id: SubjectId(id),
        query: QueryId(query.into()),
        bbox,
        state: TrackState::Tracking,
    }
}

/// A tracking subject `id` of [`PERSON`] at `bbox`.
pub fn subject(id: u32, bbox: Rect) -> SubjectTrace {
    subject_of(PERSON, id, bbox)
}

/// `s`, lost.
pub fn lost(mut s: SubjectTrace) -> SubjectTrace {
    s.state = TrackState::Lost;
    s
}

/// Source `id` showing the frame at `frame` with `subjects`.
pub fn source(id: &str, frame: Option<Duration>, subjects: Vec<SubjectTrace>) -> SourceTrace {
    SourceTrace {
        id: SourceId(id.into()),
        frame: frame.map(|pts| FrameTag {
            seq: u64::try_from(pts.as_millis() / 100).unwrap_or(0),
            pts,
        }),
        subjects,
    }
}

/// The record of tick `n` with `sources`, no shots and nothing on
/// program.
pub fn record(n: u64, sources: Vec<SourceTrace>) -> TraceRecord {
    TraceRecord {
        version: TRACE_VERSION,
        tick: n,
        pts: at(n),
        late: false,
        skipped: 0,
        sources,
        shots: Vec::new(),
        switcher: SwitcherTrace {
            program: None,
            preview: None,
            transition: None,
        },
        director: None,
    }
}

/// The record of tick `n`: [`CAM`] showing the frame of [`at`]`(n)` with
/// `subjects`.
pub fn tick(n: u64, subjects: Vec<SubjectTrace>) -> TraceRecord {
    record(n, vec![source(CAM, Some(at(n)), subjects)])
}

/// A look at `source`'s frame at `pts` that looked for `queries` and
/// found `found` (query and box), each with a score of 0.9.
pub fn look_on(source: &str, pts: Duration, queries: &[&str], found: &[(&str, Rect)]) -> Look {
    Look {
        source: SourceId(source.into()),
        pts,
        queries: queries.iter().map(|q| QueryId((*q).into())).collect(),
        found: found
            .iter()
            .map(|(query, bbox)| Found {
                query: QueryId((*query).into()),
                bbox: *bbox,
                score: 0.9,
            })
            .collect(),
    }
}

/// A look at [`CAM`]'s frame of tick `n` that looked for [`PERSON`] and
/// found `found`.
pub fn look(n: u64, found: &[Rect]) -> Look {
    let found: Vec<(&str, Rect)> = found.iter().map(|b| (PERSON, *b)).collect();
    look_on(CAM, at(n), &[PERSON], &found)
}

/// The confidences `(tick, subject, confidence)` of subjects of [`CAM`].
pub fn confidences(entries: &[(u64, u32, f32)]) -> Confidences {
    let mut confidences = Confidences::new();
    for (tick, id, confidence) in entries {
        confidences.set(*tick, &SourceId(CAM.into()), SubjectId(*id), *confidence);
    }
    confidences
}

/// The report of `trace`, which carries `sure`, and `looks` by the
/// default rules.
pub fn report_with(trace: &[TraceRecord], sure: &Confidences, looks: &[Look]) -> Report {
    score(trace, sure, looks, &Rules::default()).expect("the run scores")
}

/// The report of `trace`, which carries no confidences, and `looks` by
/// the default rules.
pub fn report(trace: &[TraceRecord], looks: &[Look]) -> Report {
    report_with(trace, &Confidences::new(), looks)
}

/// The counts of `query` on [`CAM`] in `report`.
pub fn row(report: &Report, query: &str) -> Tally {
    *report
        .source(CAM)
        .and_then(|s| s.query(query))
        .expect("the query's row is in the report")
}

/// The counts of [`PERSON`] on [`CAM`] in the report of `trace` and
/// `looks` by the default rules.
pub fn counts(trace: &[TraceRecord], looks: &[Look]) -> Tally {
    row(&report(trace, looks), PERSON)
}

/// A report made by hand, by the default rules: a trace of `ticks`
/// records, each listing every source, and per source its queries'
/// tallies. Of what a source counts once, its totals are the sums of its
/// rows, as if nothing were under two prompts, except its looks, which
/// are those of the query that has most.
pub fn made(ticks: u64, sources: Vec<(&str, Vec<(&str, Tally)>)>) -> Report {
    let mut sources: Vec<SourceScore> = sources
        .into_iter()
        .map(|(id, queries)| {
            let rows: BTreeMap<QueryId, Tally> = queries
                .into_iter()
                .map(|(query, tally)| (QueryId(query.into()), tally))
                .collect();
            SourceScore::new(SourceId(id.into()), ticks, Counts::of_rows(rows))
        })
        .collect();
    sources.sort_by(|a, b| a.source.cmp(&b.source));
    Report::new(Rules::default(), ticks, at(ticks), sources)
}
