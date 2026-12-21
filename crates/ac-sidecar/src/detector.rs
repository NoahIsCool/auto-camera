//! [`SidecarDetector`]: the sidecar behind [`ac_vision::Detector`].
//!
//! # Theory
//!
//! The engine asks a detector for queries (an id and a detector phrase,
//! such as "a person speaking"); the sidecar answers phrases. One pass
//! here is one request ([`crate::host::SamHost::detect`]):
//!
//! 1. **Plan.** Queries are grouped by their trimmed phrase, so two
//!    queries reading "a person speaking" cost one phrase on the sidecar
//!    (its time grows with the phrase count: 0.48 s for 1, 0.64 s for 3,
//!    1.05 s for 9 at 672 px, measured). Each query's threshold is
//!    [`DetectorConfig::threshold`] unless
//!    [`DetectorConfig::thresholds`] overrides it (SAM and OWLv2 scores
//!    are on different scales, so the right value is per query: the
//!    speaker was found 10/20 times at 0.5 and 14/20 at 0.3, measured);
//!    a phrase is sent with the lowest threshold of its queries. Queries
//!    with an empty phrase are not sent.
//! 2. **Prepare.** The frame becomes RGB8 with its longer side at most
//!    [`DetectorConfig::send_side`], but its shorter side not below the
//!    model's input side, so the model's own resize never stretches an
//!    axis the host shrank ([`crate::prep`]). The input side comes from
//!    the hello the detector was made after, and then from each answer
//!    (the host reports its process's hello with it), so a detector made
//!    while the first start failed learns it from its first answer and
//!    until then limits by the send side only.
//! 3. **Send and wait,** under [`DetectorConfig::request_timeout`]. The
//!    request carries the frame's [`Freshness`]: taken when `detect` was
//!    called, worth a pass for [`DetectorConfig::max_age`]. A request that
//!    waited longer for the shared process (behind a restart, or behind
//!    other sources) is skipped without a pass. A pass that misses the
//!    deadline fails, but the process is left to finish it (the host
//!    kills only a process that is stuck, see [`crate::host`]); until it
//!    has, passes are refused at once rather than queued behind it.
//! 4. **Map.** Each returned box becomes one [`Detection`] per query of
//!    its phrase whose own threshold it meets. Its extent is
//!    [`Extent::Person`] when the phrase's head noun is a person (the
//!    prompt parser in literal mode, [`ac_core::literal_prompt`], with
//!    the configured lexicon: "a person speaking" is a person, "a guitar"
//!    and "person's upper body" are not), else [`Extent::Object`]: SAM
//!    boxes the whole instance its phrase names. Finally
//!    [`ac_vision::sanitize_detections`] enforces the detector contract:
//!    only requested queries, boxes clipped to the frame, scores in
//!    `0..=1`.
//!
//! Because the image is the whole frame shrunk, boxes normalized to it are
//! normalized source coordinates already.
//!
//! # Errors
//!
//! A missed deadline is [`VisionError::Timeout`]; a sidecar that is down
//! or waiting to restart, one still working on an earlier pass that
//! missed its deadline, and a frame skipped because it waited too long,
//! are [`VisionError::Unavailable`]; an error reply for the request is
//! [`VisionError::Model`]. All are transient: the next call may succeed.
//!
//! # Invariants
//!
//! * No queries (or only empty phrases) means no request and no
//!   detections.
//! * Results satisfy the `ac_vision` detector contract.
//! * The plan and the mapping are pure (`Plan`); only sending waits.

use std::collections::HashMap;
use std::time::Duration;

use ac_core::{Basis, Extent, Lexicon, QueryId, Rect, literal_prompt};
use ac_media::VideoFrame;
use ac_vision::{Detection, Detector, PromptQuery, VisionError, sanitize_detections};

use crate::host::{DetectRequest, Freshness, HostError};
use crate::prep::{DEFAULT_SEND_SIDE, MAX_SEND_SIDE, prepare};
use crate::protocol::{Found, Phrase};
use crate::service::SidecarClient;

/// Default score a detection needs: SAM's usual cut-off.
pub const DEFAULT_THRESHOLD: f32 = 0.5;

/// Default deadline of one pass once sent: about five times the slowest
/// measured pass (1.05 s for 9 phrases at 672 px). It is not scaled with
/// the number of phrases: missing it no longer costs the process (see the
/// module docs), and an answer this late is of no use to the engine
/// anyway, which drops results older than its `discovery.max_result_age_s`
/// (a few seconds).
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// How detections are asked for and filtered.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectorConfig {
    /// Score a detection needs, for queries without an override, in
    /// `0..=1`.
    pub threshold: f32,
    /// Per-query scores that replace `threshold`, each in `0..=1`.
    pub thresholds: HashMap<QueryId, f32>,
    /// Longest side of the image sent, in pixels (`1..=4096`), unless that
    /// would take the shorter side below the model's input side; frames
    /// are never enlarged (see [`crate::prep`]).
    pub send_side: u32,
    /// Deadline of one pass, from when it reaches the sidecar: how long
    /// the caller waits for the answer. The process is not killed for
    /// missing it (see [`crate::host::HostConfig::hang_timeout`]).
    pub request_timeout: Duration,
    /// Oldest a frame may be when the sidecar gets to it (see
    /// [`crate::host::Freshness`]); a request that waited longer is
    /// skipped without a pass. `None` sends every request however long it
    /// waited. The engine sets its `discovery.max_result_age_s`, past which
    /// it drops an answer anyway.
    pub max_age: Option<Duration>,
    /// Vocabulary that tells people from objects.
    pub lexicon: Lexicon,
}

impl Default for DetectorConfig {
    fn default() -> Self {
        Self {
            threshold: DEFAULT_THRESHOLD,
            thresholds: HashMap::new(),
            send_side: DEFAULT_SEND_SIDE,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            max_age: None,
            lexicon: Lexicon::builtin(),
        }
    }
}

impl DetectorConfig {
    /// Checks the ranges in the field docs.
    pub fn validate(&self) -> Result<(), VisionError> {
        let in_range = |t: f32| t.is_finite() && (0.0..=1.0).contains(&t);
        if !in_range(self.threshold) {
            return Err(VisionError::InvalidConfig(format!(
                "sidecar threshold {} is not in 0..=1",
                self.threshold
            )));
        }
        let mut overrides: Vec<_> = self.thresholds.iter().collect();
        overrides.sort_by(|a, b| a.0.cmp(b.0));
        if let Some((id, t)) = overrides.into_iter().find(|(_, t)| !in_range(**t)) {
            return Err(VisionError::InvalidConfig(format!(
                "sidecar threshold {t} for query {:?} is not in 0..=1",
                id.0
            )));
        }
        if !(1..=MAX_SEND_SIDE).contains(&self.send_side) {
            return Err(VisionError::InvalidConfig(format!(
                "sidecar send_side {} is not in 1..={MAX_SEND_SIDE}",
                self.send_side
            )));
        }
        if self.request_timeout.is_zero() {
            return Err(VisionError::InvalidConfig(
                "sidecar request_timeout must be positive".into(),
            ));
        }
        if self.max_age.is_some_and(|a| a.is_zero()) {
            return Err(VisionError::InvalidConfig(
                "sidecar max_age must be positive".into(),
            ));
        }
        Ok(())
    }

    /// The score query `id` needs.
    pub fn threshold_for(&self, id: &QueryId) -> f32 {
        self.thresholds.get(id).copied().unwrap_or(self.threshold)
    }
}

/// One phrase to send and the queries that asked for it.
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    /// The phrase, trimmed.
    text: String,
    /// What its boxes cover.
    extent: Extent,
    /// The queries, each with its threshold.
    queries: Vec<(QueryId, f32)>,
}

/// The phrases of one pass; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    /// The phrases, in the order of their first query.
    phrases: Vec<Planned>,
}

impl Plan {
    /// Groups `queries` by phrase, with thresholds and extents from
    /// `config`.
    pub(crate) fn new(queries: &[PromptQuery], config: &DetectorConfig) -> Self {
        let mut phrases: Vec<Planned> = Vec::new();
        for q in queries {
            let text = q.prompt.trim();
            if text.is_empty() {
                continue;
            }
            let threshold = config.threshold_for(&q.id);
            match phrases.iter_mut().find(|p| p.text == text) {
                Some(p) => {
                    if !p.queries.iter().any(|(id, _)| *id == q.id) {
                        p.queries.push((q.id.clone(), threshold));
                    }
                }
                None => phrases.push(Planned {
                    text: text.to_string(),
                    extent: extent_of(text, &config.lexicon),
                    queries: vec![(q.id.clone(), threshold)],
                }),
            }
        }
        Self { phrases }
    }

    /// True when there is nothing to send.
    pub(crate) fn is_empty(&self) -> bool {
        self.phrases.is_empty()
    }

    /// The phrases as sent: each with the lowest threshold of its queries.
    pub(crate) fn phrases(&self) -> Vec<Phrase> {
        self.phrases
            .iter()
            .map(|p| Phrase {
                text: p.text.clone(),
                threshold: p.queries.iter().map(|(_, t)| *t).fold(1.0, f32::min),
            })
            .collect()
    }

    /// Turns the sidecar's boxes into detections; see the module docs.
    pub(crate) fn detections(&self, found: &[Found], queries: &[PromptQuery]) -> Vec<Detection> {
        let mut out = Vec::new();
        for f in found {
            let Some(planned) = self.phrases.get(f.phrase as usize) else {
                continue;
            };
            if !f.score.is_finite() {
                continue;
            }
            let score = f.score.clamp(0.0, 1.0);
            let [x, y, w, h] = f.bbox;
            for (query, threshold) in &planned.queries {
                if score >= *threshold {
                    out.push(Detection {
                        query: query.clone(),
                        bbox: Rect::new(x, y, w, h),
                        score,
                        extent: planned.extent,
                    });
                }
            }
        }
        sanitize_detections(out, queries)
    }
}

/// What a box found for `phrase` covers: a whole person when the phrase's
/// head noun is a person.
fn extent_of(phrase: &str, lexicon: &Lexicon) -> Extent {
    match literal_prompt(phrase, lexicon).basis {
        Basis::Person => Extent::Person,
        Basis::Object => Extent::Object,
    }
}

impl From<HostError> for VisionError {
    fn from(e: HostError) -> Self {
        match e {
            HostError::Config(m) | HostError::Invalid(m) => VisionError::InvalidConfig(m),
            HostError::Timeout { what, after } => VisionError::Timeout { what, after },
            HostError::Rejected(m) => {
                VisionError::Model(format!("the sidecar rejected the request: {m}"))
            }
            e @ (HostError::Spawn(_)
            | HostError::Unavailable { .. }
            | HostError::Busy { .. }
            | HostError::Expired { .. }
            | HostError::Stopped) => VisionError::Unavailable(e.to_string()),
        }
    }
}

/// A [`Detector`] answered by the shared sidecar; see the module docs.
#[derive(Debug)]
pub struct SidecarDetector {
    /// The model's name, from its hello.
    name: String,
    /// The model's input side, from the newest hello seen (see the module
    /// docs); `None` before one.
    input_side: Option<u32>,
    /// The service.
    client: SidecarClient,
    /// How detections are asked for and filtered.
    config: DetectorConfig,
}

impl SidecarDetector {
    /// A detector named `name` on `client`, for a model whose input side
    /// is `input_side`; made by [`SidecarClient::detector`] once the model
    /// has loaded (or its first start failed: then both are unknown).
    pub(crate) fn new(
        name: String,
        input_side: Option<u32>,
        client: SidecarClient,
        config: DetectorConfig,
    ) -> Self {
        Self {
            name,
            input_side,
            client,
            config,
        }
    }

    /// The configuration.
    pub fn config(&self) -> &DetectorConfig {
        &self.config
    }
}

impl Detector for SidecarDetector {
    fn name(&self) -> &str {
        &self.name
    }

    fn detect(
        &mut self,
        frame: &VideoFrame,
        queries: &[PromptQuery],
    ) -> Result<Vec<Detection>, VisionError> {
        let freshness = self.config.max_age.map(Freshness::now);
        let plan = Plan::new(queries, &self.config);
        if plan.is_empty() {
            return Ok(Vec::new());
        }
        let image = prepare(frame, self.config.send_side, self.input_side).ok_or_else(|| {
            VisionError::InvalidConfig(format!(
                "frame data of {} bytes does not match {}x{} RGBA",
                frame.data.len(),
                frame.width,
                frame.height
            ))
        })?;
        let request = DetectRequest {
            source: frame.source.0.clone(),
            seq: frame.seq,
            pts: frame.pts,
            image,
            phrases: plan.phrases(),
            freshness,
        };
        let reply = self.client.detect(request, self.config.request_timeout)?;
        self.input_side = reply.input_side.or(self.input_side);
        Ok(plan.detections(&reply.detections, queries))
    }
}

#[cfg(test)]
mod tests;
