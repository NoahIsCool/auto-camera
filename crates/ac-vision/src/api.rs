//! Model-runtime-independent detector and tracker contracts.
//!
//! Vision is split in two tiers (see the rebuild specification, M4):
//!
//! * A slow, open-vocabulary [`Detector`] finds every instance that matches a
//!   text prompt. It runs at about 0.5 to 2 Hz per source.
//! * A fast [`Tracker`] follows already-identified subjects on every frame,
//!   at video rate, between detector updates. It never creates identities; the
//!   subject store starts and stops tracks from detector results and operator
//!   commands.
//!
//! Contracts shared by every implementation:
//!
//! * All boxes are in normalized source coordinates (see [`ac_core::Rect`]),
//!   finite, non-empty and inside `Rect::FULL`.
//! * Scores and confidences are in `0.0..=1.0`.
//! * A detector answers only the queries it was asked about.
//! * Every detection says what its box covers ([`Extent`]): a whole person
//!   (the people-first OWL matcher, a script standing in for people) or the
//!   thing the prompt named (any other box). Framing composes the two
//!   differently, so a detector must not leave a whole person marked as an
//!   object.
//! * Results describe the frame that was passed in; the caller keeps the
//!   frame's source, sequence number and PTS alongside them.
//! * A detector may hand over its *faint* boxes beside what it found
//!   ([`Seen`]): boxes that fell short of what their query asks and that
//!   the query would have found with lower thresholds. They obey every
//!   rule above, and they are no instances. Nothing is made, moved or framed
//!   from a faint box; its one use is to say that something an earlier
//!   pass found is still where it was on a pass that did not find it.
//!   What a pass found is the same with and without them.

use std::time::Duration;

use ac_core::{Basis, Extent, QueryId, Rect, SubjectId};
use ac_media::VideoFrame;
use serde::{Deserialize, Serialize};

use crate::boxes::clamp_box;
use crate::error::VisionError;

/// A text prompt to detect, tagged with the query it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PromptQuery {
    /// Query the prompt belongs to; detections carry it back.
    pub id: QueryId,
    /// Open-vocabulary prompt, such as "a person playing guitar". The
    /// engine sends a query's parsed detector phrase here, never the
    /// operator's prompt: "speaker upper body" arrives as "a person
    /// speaking" (`ac_core::Query::detector_phrase`).
    pub prompt: String,
    /// What the operator asked to frame, as the prompt parser read it
    /// (`ac_core::Query::basis`), when the caller knows. A people-first
    /// detector returns the boxes of a [`Basis::Object`] query's own phrase
    /// (a guitar on its stand, a lectern on an empty stage) instead of the
    /// people holding it. `None` (tools, tests) lets the detector judge
    /// from the phrase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<Basis>,
}

impl PromptQuery {
    /// Creates a query from an id string and a prompt, basis unknown.
    pub fn new(id: &str, prompt: &str) -> Self {
        Self {
            id: QueryId(id.into()),
            prompt: prompt.into(),
            basis: None,
        }
    }

    /// The same query with a known basis.
    pub fn with_basis(mut self, basis: Basis) -> Self {
        self.basis = Some(basis);
        self
    }
}

/// One instance found by a detector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Detection {
    /// Query whose prompt matched.
    pub query: QueryId,
    /// Box in normalized source coordinates.
    pub bbox: Rect,
    /// Match score in `0.0..=1.0`.
    pub score: f32,
    /// What `bbox` covers. Absent in older data, where it reads as
    /// [`Extent::Object`].
    #[serde(default)]
    pub extent: Extent,
}

/// What one detector pass saw on a frame: what it found, and the faint
/// boxes besides (module docs).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    /// Every instance found: what [`Detector::detect`] returns.
    pub found: Vec<Detection>,
    /// The faint boxes: what the query's rule finds only with its
    /// thresholds lowered, and no instances. A query has none of its
    /// found boxes among them. Where a rule joins two boxes (a person
    /// and the thing they hold), either may be the one that fell short,
    /// so a faint box's own score can be at or above the query's
    /// threshold.
    pub faint: Vec<Detection>,
}

impl Seen {
    /// A pass that found `found` and has no faint boxes to give.
    pub fn only(found: Vec<Detection>) -> Self {
        Self {
            found,
            faint: Vec::new(),
        }
    }
}

/// An open-vocabulary detector.
///
/// Implementations may be slow (hundreds of milliseconds); callers run them
/// off the frame path and drop results that arrive for stale frames.
pub trait Detector: Send {
    /// Short human-readable name, such as `"owlv2-onnx"`.
    fn name(&self) -> &str;

    /// Finds every instance of every query in `frame`.
    ///
    /// Returns an empty list when `queries` is empty. Results satisfy the
    /// module-level contract: only requested queries, boxes inside the frame,
    /// scores in `0.0..=1.0`.
    fn detect(
        &mut self,
        frame: &VideoFrame,
        queries: &[PromptQuery],
    ) -> Result<Vec<Detection>, VisionError>;

    /// One pass over `frame`: every instance of every query, as
    /// [`Detector::detect`] finds them, and the faint boxes of the same
    /// pass ([`Seen`]).
    ///
    /// A detector with no faint boxes to give (a script, a model behind a
    /// service that thresholds its own answers) needs only
    /// [`Detector::detect`]: this returns its answer and nothing faint.
    /// One that has them gives both here from a single run of its model,
    /// and `found` is then what its `detect` returns.
    fn see(&mut self, frame: &VideoFrame, queries: &[PromptQuery]) -> Result<Seen, VisionError> {
        self.detect(frame, queries).map(Seen::only)
    }
}

/// The tracker's estimate of one subject on one frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrackObservation {
    /// Subject being tracked.
    pub id: SubjectId,
    /// Visible extent of the subject, in normalized source coordinates.
    pub bbox: Rect,
    /// Confidence in `0.0..=1.0` that `bbox` is on the subject.
    pub confidence: f32,
    /// Set when the tracker takes back what it reported lately: the PTS of
    /// the frame from which on, looking back, it did not hold the subject,
    /// though it reported it with confidence then. The estimate that
    /// carries it is itself uncertain. `None` for every other estimate,
    /// and from a tracker that never looks back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsure_since: Option<Duration>,
}

/// A per-frame, per-source subject tracker.
///
/// A tracker owns per-subject appearance and motion state. It reports a low
/// confidence instead of guessing when the subject is occluded or ambiguous,
/// and never retires a subject by itself: the caller decides from the
/// confidence stream and calls [`Tracker::stop`].
pub trait Tracker: Send {
    /// Starts (or restarts) tracking `id` at `bbox` on `frame`.
    ///
    /// `frame` is the frame `bbox` was observed on. It may be older than
    /// the newest frame given to [`Tracker::update`], as a detector's
    /// answer is; bringing the subject from there to the present is the
    /// tracker's work on the next update.
    fn start(&mut self, frame: &VideoFrame, id: SubjectId, bbox: Rect) -> Result<(), VisionError>;

    /// Advances every tracked subject to `frame` and returns one observation
    /// per subject, ordered by id. Callers pass every frame of the source,
    /// also while nothing is tracked, so a tracker that remembers recent
    /// frames has them when the next subject is started on an old one.
    fn update(&mut self, frame: &VideoFrame) -> Vec<TrackObservation>;

    /// Stops tracking `id`. Unknown ids are ignored.
    fn stop(&mut self, id: SubjectId);

    /// Ids currently tracked, in ascending order.
    fn tracked(&self) -> Vec<SubjectId>;
}

/// Enforces the detector output contract on raw detections.
///
/// Drops detections for queries not in `queries`, with non-finite scores, or
/// whose box is empty after clipping to the frame; clips boxes to the frame
/// and clamps scores into `0.0..=1.0`. Order and extents are preserved.
pub fn sanitize_detections(detections: Vec<Detection>, queries: &[PromptQuery]) -> Vec<Detection> {
    detections
        .into_iter()
        .filter(|d| d.score.is_finite() && queries.iter().any(|q| q.id == d.query))
        .filter_map(|d| {
            clamp_box(d.bbox).map(|bbox| Detection {
                query: d.query,
                bbox,
                score: d.score.clamp(0.0, 1.0),
                extent: d.extent,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn det(query: &str, bbox: Rect, score: f32) -> Detection {
        Detection {
            query: QueryId(query.into()),
            bbox,
            score,
            extent: Extent::Object,
        }
    }

    #[test]
    fn sanitize_keeps_valid_detections_in_order() {
        let queries = [
            PromptQuery::new("a", "person"),
            PromptQuery::new("b", "guitar"),
        ];
        let input = vec![
            det("b", Rect::new(0.1, 0.1, 0.2, 0.2), 0.9),
            det("a", Rect::new(0.5, 0.5, 0.2, 0.2), 0.4),
        ];
        assert_eq!(sanitize_detections(input.clone(), &queries), input);
    }

    #[test]
    fn sanitize_drops_unrequested_queries_and_bad_values() {
        let queries = [PromptQuery::new("a", "person")];
        let input = vec![
            det("z", Rect::new(0.1, 0.1, 0.2, 0.2), 0.9),
            det("a", Rect::new(0.1, 0.1, 0.2, 0.2), f32::NAN),
            det("a", Rect::new(1.5, 0.1, 0.2, 0.2), 0.9),
            det("a", Rect::new(f64::NAN, 0.1, 0.2, 0.2), 0.9),
        ];
        assert!(sanitize_detections(input, &queries).is_empty());
    }

    #[test]
    fn sanitize_clips_boxes_and_clamps_scores() {
        let queries = [PromptQuery::new("a", "person")];
        let out = sanitize_detections(
            vec![det("a", Rect::new(-0.1, 0.9, 0.3, 0.3), 1.7)],
            &queries,
        );
        assert_eq!(out.len(), 1);
        let b = out[0].bbox;
        assert!(Rect::FULL.contains_rect(&b));
        assert!((b.w - 0.2).abs() < 1e-12 && (b.h - 0.1).abs() < 1e-12);
        assert_eq!(out[0].score, 1.0);
    }

    #[test]
    fn sanitize_keeps_the_extent() {
        let queries = [PromptQuery::new("a", "person")];
        let person = Detection {
            extent: Extent::Person,
            ..det("a", Rect::new(-0.1, 0.2, 0.3, 0.5), 0.8)
        };
        let out = sanitize_detections(vec![person], &queries);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].extent, Extent::Person);
    }

    #[test]
    fn sanitize_with_no_queries_returns_nothing() {
        let out = sanitize_detections(vec![det("a", Rect::new(0.1, 0.1, 0.2, 0.2), 0.5)], &[]);
        assert!(out.is_empty());
    }

    /// A detector that knows only how to detect: a box for every query,
    /// or an error when it is down.
    struct Plain {
        /// Whether every pass fails.
        down: bool,
    }

    impl Detector for Plain {
        fn name(&self) -> &str {
            "plain"
        }

        fn detect(
            &mut self,
            _: &VideoFrame,
            queries: &[PromptQuery],
        ) -> Result<Vec<Detection>, VisionError> {
            if self.down {
                return Err(VisionError::Model("down".into()));
            }
            let found = |q: &PromptQuery| det(&q.id.0, Rect::new(0.1, 0.1, 0.2, 0.2), 0.9);
            Ok(queries.iter().map(found).collect())
        }
    }

    #[test]
    fn a_detector_that_only_detects_sees_what_it_finds_and_nothing_faint() {
        let frame = VideoFrame::new(
            ac_core::SourceId("cam".into()),
            1,
            std::time::Duration::ZERO,
            2,
            2,
            std::sync::Arc::from(vec![0u8; 16]),
        )
        .unwrap();
        let queries = [
            PromptQuery::new("a", "person"),
            PromptQuery::new("b", "guitar"),
        ];
        let mut plain = Plain { down: false };
        let found = plain.detect(&frame, &queries).unwrap();
        assert_eq!(found.len(), 2);
        let seen = plain.see(&frame, &queries).unwrap();
        assert_eq!(seen.found, found);
        assert!(seen.faint.is_empty());
        assert_eq!(seen, Seen::only(found));
        // Its error is the pass's error.
        let mut down: Box<dyn Detector> = Box::new(Plain { down: true });
        assert!(matches!(
            down.see(&frame, &queries),
            Err(VisionError::Model(_))
        ));
        assert_eq!(Seen::default(), Seen::only(Vec::new()));
    }
}
