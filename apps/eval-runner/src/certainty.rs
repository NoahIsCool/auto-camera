//! The fast tracker's confidence in each subject, read from the engine
//! core beside its trace record.
//!
//! The core's trace record says where each subject's box is and not how
//! sure its tracker is of it (`ac_engine::core::trace`). The scorer of
//! `eval-score` counts the ticks on which a tracker doubts its subject
//! (`ac_eval::consistency`, "unsure"), so the runner writes that
//! confidence into the subject's entry of each trace line
//! (`ac_eval::trace::confidence`).
//!
//! # Where it comes from
//!
//! The core gives it in its snapshot, the state it publishes for the
//! operator window: [`SubjectView::confidence`](ac_engine::SubjectView)
//! is the newest confidence the subject's tracker reported, or 1 from the
//! tracker's start until its first report. For a subject no tracker runs
//! on, the same field holds the score of the detection last applied to
//! it, which is another thing on another scale. The subject store knows
//! which it is (`tracker_running` of its record), so the confidence is
//! taken only for a subject that is tracking with a running tracker.
//! Lost subjects, and tracking ones whose tracker could not be started (a
//! microphone a few pixels wide follows its detections alone), get none.
//!
//! # Invariants
//!
//! * Reading it changes nothing: the snapshot is a function of the core's
//!   state, which is a function of its inputs, so equal runs still write
//!   byte-equal traces.
//! * A trace line with no confidence in it is the core's record as it
//!   always was written; a line with some differs by those entries only.

use ac_core::TrackState;
use ac_engine::EngineCore;
use ac_engine::snapshot::{OutputView, TimingView};
use ac_eval::trace::{Confidences, TraceRecord};

/// The confidences of the subjects of `record`, the trace record `core`
/// made of its newest tick: one for each tracking subject whose fast
/// tracker runs; see the module docs.
pub fn confidences(core: &EngineCore, record: &TraceRecord) -> Confidences {
    let mut confidences = Confidences::new();
    if record.sources.iter().all(|s| s.subjects.is_empty()) {
        return confidences;
    }
    // The output and the timing are the runtime's and are not read here.
    let snapshot = core.snapshot(OutputView::default(), TimingView::default(), true);
    let ids = core.source_ids();
    for source in &record.sources {
        let store = ids
            .iter()
            .position(|id| *id == source.id)
            .and_then(|index| core.store(index));
        let Some(store) = store else {
            continue;
        };
        for subject in &source.subjects {
            let tracked = store
                .record(subject.id)
                .is_some_and(|r| r.tracker_running && r.subject.state == TrackState::Tracking);
            let view = snapshot
                .subjects
                .iter()
                .find(|v| v.source == source.id && v.id == subject.id);
            if let (true, Some(view)) = (tracked, view) {
                confidences.set(record.tick, &source.id, subject.id, view.confidence);
            }
        }
    }
    confidences
}
