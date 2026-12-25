//! Builders for the tests of `eval-score`: runs of a few ticks written
//! out by hand, as the text of their trace and of their detection log.
//!
//! The clip ticks ten times a second: tick `n` is at `n * 100` ms and
//! shows the frame with that PTS, so the pass "of tick `n`" is on that
//! frame.

use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId, TrackState};
use ac_eval::consistency::Report;
use ac_eval::trace::{
    Confidences, FrameTag, SourceTrace, SubjectTrace, SwitcherTrace, TRACE_VERSION, TraceRecord,
};
use ac_vision::{Detection, PassRecord};

use super::{Named, score};

/// The time of tick `n`, and the PTS of the frame it shows.
pub fn at(n: u64) -> Duration {
    Duration::from_millis(n * 100)
}

/// A person's box with its left edge at `x`.
pub fn person(x: f64) -> Rect {
    Rect::new(x, 0.3, 0.1, 0.4)
}

/// Source `id` on tick `n`, with a tracking subject of `query` per box,
/// numbered from 1.
pub fn source(id: &str, n: u64, query: &str, boxes: &[Rect]) -> SourceTrace {
    SourceTrace {
        id: SourceId(id.into()),
        frame: Some(FrameTag { seq: n, pts: at(n) }),
        subjects: boxes
            .iter()
            .zip(1..)
            .map(|(bbox, id)| SubjectTrace {
                id: SubjectId(id),
                query: QueryId(query.into()),
                bbox: *bbox,
                state: TrackState::Tracking,
            })
            .collect(),
    }
}

/// The record of tick `n` with `sources`.
pub fn record_of(n: u64, sources: Vec<SourceTrace>) -> TraceRecord {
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

/// The trace line of tick `n` with `sources`, as the engine's own record
/// is written: without confidences.
pub fn record(n: u64, sources: Vec<SourceTrace>) -> String {
    record_of(n, sources).to_json_line()
}

/// The log line of the pass on `source`'s frame of tick `n`, which looked
/// for `queries` and found `found` (query and box).
pub fn pass_of(source: &str, n: u64, queries: &[&str], found: &[(&str, Rect)]) -> String {
    let queries = queries.iter().map(|q| QueryId((*q).into())).collect();
    let detections = found
        .iter()
        .map(|(query, bbox)| Detection {
            query: QueryId((*query).into()),
            bbox: *bbox,
            score: 0.9,
            extent: Default::default(),
        })
        .collect();
    PassRecord::new(SourceId(source.into()), n, at(n), queries, detections).to_json_line()
}

/// The log line of the pass on `source`'s frame of tick `n`, which looked
/// for `query` and found `boxes`.
pub fn pass(source: &str, n: u64, query: &str, boxes: &[Rect]) -> String {
    let found: Vec<(&str, Rect)> = boxes.iter().map(|bbox| (query, *bbox)).collect();
    pass_of(source, n, &[query], &found)
}

/// A run of four ticks of the source `stage`: one person, found at every
/// tick's look, with a subject on them from the second tick. Its trace,
/// in which the subject carries the confidence `sure(tick)` where there
/// is one, and its detection log.
pub fn run_with(sure: impl Fn(u64) -> Option<f32>) -> (String, String) {
    let there = [person(0.3)];
    let stage = SourceId("stage".into());
    let trace: String = (1..=4)
        .map(|n| {
            let subjects = if n == 1 { &[][..] } else { &there[..] };
            let mut confidences = Confidences::new();
            if let Some(confidence) = sure(n) {
                confidences.set(n, &stage, SubjectId(1), confidence);
            }
            record_of(n, vec![source("stage", n, "person", subjects)])
                .to_json_line_with(&confidences)
        })
        .collect();
    let passes: String = (1..=4)
        .map(|n| pass("stage", n, "person", &there))
        .collect();
    (trace, passes)
}

/// [`run_with`] no confidence: the trace of the app, or of an older
/// runner.
pub fn run() -> (String, String) {
    run_with(|_| None)
}

/// [`run_with`] a tracker that is sure of its subject on ticks 2 and 4
/// and doubts it on tick 3.
pub fn sure_run() -> (String, String) {
    run_with(|n| Some(if n == 3 { 0.25 } else { 0.875 }))
}

/// The trace `text`, called `run.jsonl`.
pub fn trace_of(text: &str) -> Named<'_> {
    Named {
        name: "run.jsonl",
        text,
    }
}

/// The detection log `text`, called `passes.jsonl`.
pub fn passes_of(text: &str) -> Named<'_> {
    Named {
        name: "passes.jsonl",
        text,
    }
}

/// The baseline `text`, called `base.json`.
pub fn baseline_of(text: &str) -> Named<'_> {
    Named {
        name: "base.json",
        text,
    }
}

/// The report of the run whose trace and log are `run`.
pub fn report_of(run: &(String, String)) -> Report {
    score(trace_of(&run.0), passes_of(&run.1)).expect("the run scores")
}

/// The report of [`run`].
pub fn scored() -> Report {
    report_of(&run())
}
