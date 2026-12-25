//! The fast tracker's confidence in each subject, tick by tick: what a
//! trace file can hold beside the engine's own record.
//!
//! # Why beside the record
//!
//! A subject's box says where the engine has it, not how sure the tracker
//! is of it: a tracker that has lost its patch reports a low confidence,
//! the subject store ignores the report, and the box stands still. In the
//! record that tick looks like any other. The scorer that counts such
//! ticks ([`crate::consistency`]) needs the confidence, so a subject's
//! entry in a trace line may carry it:
//!
//! ```json
//! { "id": 1, "query": "person", "bbox": { "x": 0.2, "y": 0.3, "w": 0.1, "h": 0.4 }, "state": "tracking", "confidence": 0.37 }
//! ```
//!
//! The engine core builds its [`TraceRecord`] without it, and
//! [`SubjectTrace`] is that record's type, which this module leaves as it
//! is. The confidence therefore travels in a table of its own,
//! [`Confidences`], keyed by tick, source and subject: a writer that
//! knows it (the eval runner reads it from the engine's snapshot) writes
//! the record with [`TraceRecord::to_json_line_with`], and a reader that
//! wants it reads the same text a second time with [`parse_confidences`].
//! [`parse_trace`](super::parse_trace) reads such a file as it reads any
//! other, since readers ignore fields they do not know.
//!
//! # What a value means
//!
//! The newest confidence the subject's fast tracker reported, in `0..=1`
//! (1 from the start of the tracker until its first report). An entry has
//! none when no tracker runs on the subject: it is lost, or its tracker
//! could not be started and it follows its detections alone. It has none
//! either in a trace whose writer did not know it, which is every trace
//! written before this field and every trace of the app's `--trace`.
//!
//! # Invariants
//!
//! * A record written with no confidence for any of its subjects is, byte
//!   for byte, the line [`TraceRecord::to_json_line`] writes (a test
//!   holds the two writers together).
//! * With one, the line differs only by `,"confidence":<number>` at the
//!   end of that subject's entry, so removing those restores the other
//!   line, and a line read and written again with the confidences read
//!   from it is unchanged.
//! * A confidence is a finite `f32`, written in the shortest form that
//!   reads back to the same value. One that is no finite number is not
//!   kept ([`Confidences::set`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ac_core::{SourceId, SubjectId};
use serde::{Deserialize, Serialize};

use super::{
    DirectorTrace, FrameTag, ShotTrace, SubjectTrace, SwitcherTrace, TraceError, TraceRecord, nanos,
};

/// The fast tracker's confidence in the subjects of a trace, by tick,
/// source and subject; see the module docs. Empty for a trace that does
/// not carry it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Confidences {
    /// The confidences of each tick's subjects, in the order they were
    /// set; a source and subject at most once per tick.
    by_tick: BTreeMap<u64, Vec<(SourceId, SubjectId, f32)>>,
}

impl Confidences {
    /// No confidence for any subject.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether no subject has a confidence.
    pub fn is_empty(&self) -> bool {
        self.by_tick.is_empty()
    }

    /// Sets the confidence of `subject` of `source` on `tick`, replacing
    /// the one it had. A value that is no finite number is not kept, and
    /// takes away the one it had: nothing downstream has to ask whether a
    /// confidence is a number.
    pub fn set(&mut self, tick: u64, source: &SourceId, subject: SubjectId, confidence: f32) {
        let same = |entry: &(SourceId, SubjectId, f32)| entry.0 == *source && entry.1 == subject;
        if !confidence.is_finite() {
            if let Some(entries) = self.by_tick.get_mut(&tick) {
                entries.retain(|entry| !same(entry));
                if entries.is_empty() {
                    self.by_tick.remove(&tick);
                }
            }
            return;
        }
        let entries = self.by_tick.entry(tick).or_default();
        match entries.iter_mut().find(|entry| same(entry)) {
            Some(entry) => entry.2 = confidence,
            None => entries.push((source.clone(), subject, confidence)),
        }
    }

    /// The confidence of `subject` of `source` on `tick`, if it has one.
    pub fn of(&self, tick: u64, source: &SourceId, subject: SubjectId) -> Option<f32> {
        let entries = self.by_tick.get(&tick)?;
        let entry = entries
            .iter()
            .find(|entry| entry.0 == *source && entry.1 == subject)?;
        Some(entry.2)
    }
}

/// A [`TraceRecord`] as it is written with confidences: the same fields
/// in the same order, with the subjects' entries extended. Kept beside
/// the record's own derive by the test that compares the two lines.
#[derive(Serialize)]
struct RecordOut<'a> {
    /// [`TraceRecord::version`].
    version: u32,
    /// [`TraceRecord::tick`].
    tick: u64,
    /// [`TraceRecord::pts`].
    #[serde(rename = "pts_ns", with = "nanos")]
    pts: Duration,
    /// [`TraceRecord::late`].
    late: bool,
    /// [`TraceRecord::skipped`].
    skipped: u64,
    /// [`TraceRecord::sources`].
    sources: Vec<SourceOut<'a>>,
    /// [`TraceRecord::shots`].
    shots: &'a [ShotTrace],
    /// [`TraceRecord::switcher`].
    switcher: &'a SwitcherTrace,
    /// [`TraceRecord::director`].
    #[serde(skip_serializing_if = "Option::is_none")]
    director: Option<&'a DirectorTrace>,
}

/// A [`SourceTrace`](super::SourceTrace) as it is written with
/// confidences.
#[derive(Serialize)]
struct SourceOut<'a> {
    /// The source's id.
    id: &'a SourceId,
    /// Its newest frame.
    frame: Option<FrameTag>,
    /// Its subjects, each with its confidence if it has one.
    subjects: Vec<SubjectOut<'a>>,
}

/// A subject's entry as it is written with its confidence: the entry's
/// own fields, then the confidence when there is one.
#[derive(Serialize)]
struct SubjectOut<'a> {
    /// The entry of the record.
    #[serde(flatten)]
    subject: &'a SubjectTrace,
    /// The tracker's confidence in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    confidence: Option<f32>,
}

impl TraceRecord {
    /// The record as one line of JSON Lines, as [`Self::to_json_line`]
    /// writes it, with the confidence that `confidences` has for each of
    /// its subjects on its tick added to that subject's entry; see the
    /// module docs.
    pub fn to_json_line_with(&self, confidences: &Confidences) -> String {
        let sources = self
            .sources
            .iter()
            .map(|source| SourceOut {
                id: &source.id,
                frame: source.frame,
                subjects: source
                    .subjects
                    .iter()
                    .map(|subject| SubjectOut {
                        subject,
                        confidence: confidences.of(self.tick, &source.id, subject.id),
                    })
                    .collect(),
            })
            .collect();
        let out = RecordOut {
            version: self.version,
            tick: self.tick,
            pts: self.pts,
            late: self.late,
            skipped: self.skipped,
            sources,
            shots: &self.shots,
            switcher: &self.switcher,
            director: self.director.as_ref(),
        };
        // The record's own fields, which always serialize, and finite
        // numbers.
        let mut line = serde_json::to_string(&out).expect("a trace record always serializes");
        line.push('\n');
        line
    }
}

/// What [`parse_confidences`] reads of a trace line.
#[derive(Deserialize)]
struct RecordIn {
    /// The record's tick.
    tick: u64,
    /// Its sources.
    sources: Vec<SourceIn>,
}

/// What [`parse_confidences`] reads of a source.
#[derive(Deserialize)]
struct SourceIn {
    /// The source's id.
    id: SourceId,
    /// Its subjects.
    subjects: Vec<SubjectIn>,
}

/// What [`parse_confidences`] reads of a subject's entry.
#[derive(Deserialize)]
struct SubjectIn {
    /// The subject's id.
    id: SubjectId,
    /// The tracker's confidence in it, when the entry has one.
    #[serde(default)]
    confidence: Option<f32>,
}

/// Reads the confidences of a trace file's `text`: for every line, those
/// its subjects' entries carry; see the module docs. A trace without any
/// gives an empty table.
///
/// The text is taken as [`parse_trace`](super::parse_trace) takes it, one
/// record per line, and that function is the judge of whether a line is a
/// record: this one reads only the tick, the ids and the confidences, and
/// fails on a line that lacks those or has a confidence that is no number
/// (or one too large for its type), with its line number.
///
/// Of two entries of one subject in a source of a record, which the
/// engine never writes, the first is read, with its confidence or its
/// lack of one: the scorer takes that entry's box
/// ([`crate::consistency`]), and a box is not to be judged by another
/// entry's confidence. Where a tick or a source is listed twice, which
/// the scorer refuses, the last one read stands.
pub fn parse_confidences(text: &str) -> Result<Confidences, TraceError> {
    let mut confidences = Confidences::new();
    for (i, line) in text.lines().enumerate() {
        let record: RecordIn = serde_json::from_str(line).map_err(|e| TraceError {
            line: Some(i + 1),
            message: e.to_string(),
        })?;
        for source in &record.sources {
            let mut read = BTreeSet::new();
            for subject in &source.subjects {
                if !read.insert(subject.id) {
                    continue;
                }
                if let Some(confidence) = subject.confidence {
                    confidences.set(record.tick, &source.id, subject.id, confidence);
                }
            }
        }
    }
    Ok(confidences)
}

#[cfg(test)]
mod tests;
