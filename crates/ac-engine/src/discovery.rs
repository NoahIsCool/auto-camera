//! Discovery: the slow, open-vocabulary detector tier, off the frame path.
//!
//! Each source has one discovery worker thread that owns that source's
//! [`Detector`]. The engine thread decides when to ask (at most
//! `discovery.rate_hz` per source, never while a request is in flight; for
//! a detector shared by every source, such as the sidecar, never while any
//! source's request is, the sources taking turns) and hands the worker the
//! newest frame through a single-slot mailbox, so the detector always works
//! on the newest frame and requests never queue. The
//! worker answers on a channel with a [`DiscoveryResult`] carrying the frame
//! it looked at, so results are tagged with that frame's source, epoch,
//! sequence number and PTS, and the ids of the queries it looked for (a
//! query added while the pass ran was not looked for, so its absence from
//! the result says nothing about it).
//!
//! Results are applied on the engine thread unless they are stale
//! ([`staleness`]): computed on a frame of an older epoch than the source's
//! newest frame (the source reconnected since, and its picture may be
//! another one), on a frame older than one already applied, or on a frame
//! older than `max_result_age` relative to the newest frame of the source
//! (the subjects have moved on, and a late box would yank shots backwards).
//! Detections for queries removed in the meantime are filtered out when
//! applied.
//!
//! A panicking detector does not take the engine down: the panic is caught
//! and reported as an error result, and the worker keeps serving.
//!
//! The detector is *loaded* on the worker thread too. [`build_detector`]
//! checks the settings and that the model files exist (so a bad config still
//! fails `Engine::start`), and returns a [`DetectorLoader`] that the worker
//! runs first. A sidecar detector is shared by every source, so
//! [`crate::detectors`] starts its process once at engine start, and each
//! source's loader waits for the sidecar's hello instead (a first start
//! that fails does not fail that loader: its detector's passes fail with
//! the reason while the process is restarted). Loading a real model can
//! take minutes (CoreML compiles OWLv2 on first use); done on the engine
//! thread it would hold the window and the first picture back that long
//! while the sources ran unread.
//!
//! While the loader runs, the source is **preparing**: the worker could not
//! take a request yet, so the engine sends none and counts no timeouts (a
//! compile is not a hung detector), and the window and the headless summary
//! say "preparing detector" instead. When the loader returns, the worker sends
//! one *loaded* message on a channel of its own;
//! [`DiscoveryWorker::is_loading`] reads it on the engine thread, and the
//! runtime hands the answer to the core with each tick's
//! [`crate::core::SourceFeed`]. The core then makes the source due at once,
//! so the first request carries the newest frame (not one queued during the
//! load, which would arrive too old to apply), and notes the master-clock
//! time it became ready. A message rather than a flag both threads touch:
//! the engine-side handle is the one owner of the loading state, the worker
//! only reports, and the results channel stays a channel of passes. A loader
//! that fails also ends preparing, and turns every later request into an
//! error result carrying its message, so the failure shows as the newest
//! detector error.
//!
//! # Stopping
//!
//! Stopping a worker never waits for longer than a pass should take.
//! A worker that is still loading is not waited for at all: its thread is
//! detached and exits by itself when the load ends (its slot is closed by
//! then), so quitting is never held up by a compile. A worker that has
//! loaded is joined after the pass in progress, if any, for at most
//! [`STOP_TIMEOUT`]; a request it has not started is dropped, as nobody
//! would read its result. A pass can hang inside the model runtime (a GPU
//! that stopped answering), and a join without a limit would then hang
//! the engine's shutdown, and with it quitting the app, for good. So a
//! worker still in its pass at the limit is detached the same way
//! ([`join`]): its slot is closed, so it ends by itself if the pass ever
//! returns, and until then it only keeps its own detector.
//!
//! # Invariants
//!
//! * A worker holds at most one request it has not started (the slot), and
//!   runs at most one pass at a time.
//! * Every result names the frame and the queries of the request it
//!   answers.
//! * A stopped worker starts no pass.
//! * [`DiscoveryWorker::stop`] returns within [`STOP_TIMEOUT`] (and a few
//!   milliseconds), whatever the detector does.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ac_core::{Extent, QueryId};
use ac_media::VideoFrame;
use ac_sources::{SourceConfig, SyntheticPattern};
use ac_vision::{Detection, Detector, PromptQuery, ScriptedDetector};

use crate::config::DetectorSettings;
use crate::mailbox::{Slot, TakeError};

pub(crate) mod join;

use join::join_within;

/// How long a worker waits for a request before re-checking for shutdown.
const WORKER_POLL: Duration = Duration::from_millis(200);

/// How long [`DiscoveryWorker::stop`] waits for a pass in progress before
/// it leaves the thread behind. Several times what a pass should take (the
/// engine drops a result older than `discovery.max_result_age_s`, three
/// seconds by default, as stale anyway), and short enough that a studio of
/// hung detectors, stopped one after the other, still quits promptly.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// A request for one detector pass.
#[derive(Debug, Clone)]
pub struct DiscoveryRequest {
    /// The frame to look at (cheap: pixels are shared).
    pub frame: VideoFrame,
    /// The prompts to look for.
    pub queries: Vec<PromptQuery>,
}

/// The answer to a [`DiscoveryRequest`].
#[derive(Debug, Clone)]
pub struct DiscoveryResult {
    /// Index of the source in the engine's source list.
    pub source: usize,
    /// The frame that was looked at.
    pub frame: VideoFrame,
    /// Ids of the queries the request asked for.
    pub queries: Vec<QueryId>,
    /// The detections, or the detector's error message.
    pub outcome: Result<Vec<Detection>, String>,
    /// The boxes of the pass that fell short of its thresholds, which are
    /// no detections ([`ac_vision::Seen::faint`]): empty for a failed pass
    /// and for a detector that gives none.
    pub faint: Vec<Detection>,
    /// Processing time of the detector pass.
    pub latency: Duration,
}

/// Why a result is not applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staleness {
    /// The frame is of an older epoch than the newest frame: the boxes
    /// describe the picture of a connection that is gone.
    OldEpoch,
    /// A result for this or a newer frame was already applied.
    Superseded,
    /// The frame is older than the age limit relative to the newest frame.
    TooOld,
}

/// Decides whether a result computed on frame `(epoch, seq, pts)` is stale;
/// see the module docs. `last_applied` is the sequence number of the newest
/// frame whose detections were applied, `newest` the epoch and PTS of the
/// newest frame.
pub fn staleness(
    epoch: u64,
    seq: u64,
    pts: Duration,
    last_applied: Option<u64>,
    newest: Option<(u64, Duration)>,
    max_age: Duration,
) -> Option<Staleness> {
    if newest.is_some_and(|(e, _)| epoch < e) {
        return Some(Staleness::OldEpoch);
    }
    if last_applied.is_some_and(|s| seq <= s) {
        return Some(Staleness::Superseded);
    }
    if newest.is_some_and(|(_, n)| n.saturating_sub(pts) > max_age) {
        return Some(Staleness::TooOld);
    }
    None
}

/// A detector answering every query with every subject of a synthetic
/// pattern, at `score`. The pattern must match the source's parameters; it
/// is a pure function of PTS, so the boxes are the exact ground truth.
///
/// The boxes are marked [`Extent::Object`], so their shots keep the fill
/// rule. The movers are coloured rectangles that cross the frame in four
/// to seven seconds; cut at body lines as whole people, their shots would
/// be zoom-limited and so tight that a camera which carries nothing could
/// not follow them under the pan speed cap, and the demo studio would no
/// longer behave as it did. Scripts that stand in for people mark their
/// boxes [`Extent::Person`] instead.
pub fn synthetic_detector(pattern: SyntheticPattern, score: f32) -> ScriptedDetector {
    ScriptedDetector::from_fn("synthetic-ground-truth", move |frame, queries| {
        let truth = pattern.ground_truth(frame.pts);
        Ok(queries
            .iter()
            .flat_map(|q| {
                truth.iter().map(|g| Detection {
                    query: q.id.clone(),
                    bbox: g.bbox,
                    score,
                    extent: Extent::Object,
                })
            })
            .collect())
    })
}

/// Loads a detector on the discovery thread; see the module docs.
pub type DetectorLoader = Box<dyn FnOnce() -> Result<Box<dyn Detector>, String> + Send>;

/// Wraps an already built detector as a loader.
fn ready(detector: Box<dyn Detector>) -> DetectorLoader {
    Box::new(move || Ok(detector))
}

/// Checks the settings for one source and returns its detector loader, or
/// `None` when discovery is off. The sidecar is shared by the whole studio,
/// so [`crate::detectors::Detectors::build`] makes its loaders instead.
pub fn build_detector(
    settings: &DetectorSettings,
    source: &SourceConfig,
) -> Result<Option<DetectorLoader>, String> {
    match settings {
        DetectorSettings::None => Ok(None),
        DetectorSettings::Synthetic { score } => match source {
            SourceConfig::Synthetic {
                width,
                height,
                fps,
                subjects,
            } => {
                let pattern = SyntheticPattern::new(*width, *height, *fps, *subjects)
                    .map_err(|e| e.to_string())?;
                Ok(Some(ready(Box::new(synthetic_detector(pattern, *score)))))
            }
            SourceConfig::File { .. } | SourceConfig::Capture { .. } => {
                Err("the synthetic detector only works on synthetic sources".into())
            }
        },
        DetectorSettings::Owl { .. } => build_owl(settings).map(Some),
        DetectorSettings::Sidecar(_) => Err(
            "the sidecar detector is shared by every source; build it with crate::detectors".into(),
        ),
    }
}

/// Checks the OWL settings and model files and returns the loader (feature
/// `onnx`).
#[cfg(feature = "onnx")]
fn build_owl(settings: &DetectorSettings) -> Result<DetectorLoader, String> {
    use ac_vision::{OnnxOwlDetector, OwlConfig, OwlModel};
    let DetectorSettings::Owl {
        model,
        text_encoder,
        tokenizer,
        input_size,
        score_threshold,
        use_coreml,
        people_first,
        person_threshold,
        tiles,
    } = settings
    else {
        return Err("not an OWL detector config".into());
    };
    let files = [Some(model), text_encoder.as_ref(), Some(tokenizer)];
    if let Some(missing) = files.into_iter().flatten().find(|f| !f.is_file()) {
        return Err(format!("model file not found: {}", missing.display()));
    }
    let model = match text_encoder {
        Some(text_encoder) => OwlModel::Split {
            text_encoder: text_encoder.clone(),
            detector: model.clone(),
        },
        None => OwlModel::Combined {
            model: model.clone(),
        },
    };
    let defaults = OwlConfig::default();
    let config = OwlConfig {
        input_size: input_size.unwrap_or(defaults.input_size),
        score_threshold: score_threshold.unwrap_or(defaults.score_threshold),
        use_coreml: use_coreml.unwrap_or(defaults.use_coreml),
        people_first: people_first.unwrap_or(defaults.people_first),
        person_threshold: person_threshold.unwrap_or(defaults.person_threshold),
        tiles: tiles.unwrap_or(defaults.tiles),
        ..defaults
    };
    let tokenizer = tokenizer.clone();
    Ok(Box::new(move || {
        let detector =
            OnnxOwlDetector::load(model, &tokenizer, config).map_err(|e| e.to_string())?;
        Ok(Box::new(detector) as Box<dyn Detector>)
    }))
}

/// Rejects the OWL detector: this build lacks the `onnx` feature.
#[cfg(not(feature = "onnx"))]
fn build_owl(_: &DetectorSettings) -> Result<DetectorLoader, String> {
    Err("detector kind \"owl\" needs auto-camera built with `--features onnx`".into())
}

/// One source's discovery thread; see the module docs.
#[derive(Debug)]
pub struct DiscoveryWorker {
    /// Newest-request mailbox shared with the thread.
    slot: Arc<Slot<DiscoveryRequest>>,
    /// The thread, joined (or detached while loading, or hung in a pass)
    /// by [`DiscoveryWorker::stop`].
    thread: Option<JoinHandle<()>>,
    /// The thread's one message that its loader returned.
    loaded: Receiver<()>,
    /// True until that message arrives (or the thread is gone).
    loading: bool,
}

impl DiscoveryWorker {
    /// Starts a worker for source `index` that loads its detector with
    /// `loader` and answers on `results`.
    pub fn spawn(
        index: usize,
        name: &str,
        loader: DetectorLoader,
        results: Sender<DiscoveryResult>,
    ) -> std::io::Result<Self> {
        let slot: Arc<Slot<DiscoveryRequest>> = Arc::new(Slot::new());
        let inbox = slot.clone();
        let (loaded_tx, loaded) = channel();
        let thread = std::thread::Builder::new()
            .name(format!("ac-discovery-{name}"))
            .spawn(move || {
                let mut detector = catch_unwind(AssertUnwindSafe(loader))
                    .unwrap_or_else(|_| Err("loading the detector panicked".into()))
                    .map_err(|e| format!("the detector failed to load: {e}"));
                // The handle may be gone already (stopped while loading).
                let _ = loaded_tx.send(());
                loop {
                    let request = match inbox.take(WORKER_POLL) {
                        Ok(r) => r,
                        Err(TakeError::Timeout) => continue,
                        Err(TakeError::Closed) => break,
                    };
                    // Stopped while this request waited (the slot still
                    // hands it over): nobody will read its result.
                    if inbox.is_closed() {
                        break;
                    }
                    let started = Instant::now();
                    let seen = match &mut detector {
                        Ok(detector) => catch_unwind(AssertUnwindSafe(|| {
                            detector.see(&request.frame, &request.queries)
                        }))
                        .unwrap_or_else(|_| {
                            Err(ac_vision::VisionError::Model("detector panicked".into()))
                        })
                        .map_err(|e| e.to_string()),
                        Err(message) => Err(message.clone()),
                    };
                    let (outcome, faint) = match seen {
                        Ok(seen) => (Ok(seen.found), seen.faint),
                        Err(message) => (Err(message), Vec::new()),
                    };
                    let result = DiscoveryResult {
                        source: index,
                        frame: request.frame,
                        queries: request.queries.into_iter().map(|q| q.id).collect(),
                        outcome,
                        faint,
                        latency: started.elapsed(),
                    };
                    if results.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            slot,
            thread: Some(thread),
            loaded,
            loading: true,
        })
    }

    /// True while the worker is still running its loader; reads the loaded
    /// message without waiting (see the module docs).
    pub fn is_loading(&mut self) -> bool {
        if self.loading {
            match self.loaded.try_recv() {
                Ok(()) | Err(TryRecvError::Disconnected) => self.loading = false,
                Err(TryRecvError::Empty) => {}
            }
        }
        self.loading
    }

    /// Hands the worker a request, replacing one it has not started yet.
    pub fn submit(&self, request: DiscoveryRequest) {
        self.slot.put(request);
    }

    /// Stops the worker: joins its thread after a pass in progress, or
    /// detaches it while it is still loading, or when the pass has not
    /// ended after [`STOP_TIMEOUT`] (see "Stopping" in the module docs).
    /// Returns true when a thread was joined. Idempotent.
    pub fn stop(&mut self) -> bool {
        self.stop_within(STOP_TIMEOUT)
    }

    /// [`DiscoveryWorker::stop`], waiting at most `limit` for a pass in
    /// progress.
    fn stop_within(&mut self, limit: Duration) -> bool {
        self.slot.close();
        let Some(thread) = self.thread.take() else {
            return false;
        };
        if self.is_loading() {
            return false;
        }
        // Still in its pass at the limit: dropping the handle detaches it.
        join_within(thread, limit).is_ok_and(|ended| ended.is_ok())
    }
}

impl Drop for DiscoveryWorker {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests;
