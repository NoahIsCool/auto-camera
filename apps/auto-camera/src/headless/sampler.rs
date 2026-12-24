//! What a run learns from the snapshots it samples.
//!
//! # Theory
//!
//! A headless run reads the engine's newest snapshot every few
//! milliseconds (`SAMPLE`) and keeps in a [`Sampler`] what no single
//! snapshot holds at the end: the program's changes, the largest subject
//! count, each shot's crop range ([`CropRange`]), the stream's health while
//! the output ran, and how often the output was started again.
//!
//! # Restarts
//!
//! The engine starts an output again that stopped by itself
//! ([`ac_engine::output::restart`]) and numbers the attempts of one
//! recovery from 1 ([`ac_engine::OutputRestart::attempt`]); once a
//! restarted encoder has run well the recovery is over, and the next one
//! counts from 1 again. The sampler counts every attempt it sees begin: a
//! higher number than in the sample before is that many more restarts.
//! Attempts are at least a second apart and a recovery shows for half a
//! minute, both far longer than the sampling interval, so none is missed.
//! An attempt counts from the moment the engine plans it, so the count is
//! of the times the output stopped by itself, whether or not the start
//! that followed had come by the end of the run.
//!
//! # Invariants
//!
//! * Only running snapshots are taken in: the final one, published at
//!   shutdown, is the summary's own business.
//! * The restart count never goes down, and a recovery that goes on from
//!   one sample to the next is not counted twice.

use std::collections::HashMap;
use std::sync::Arc;

use ac_core::Rect;
use ac_engine::{EngineSnapshot, OutputState};

/// What the run loop learns from the snapshots it samples.
#[derive(Debug, Default)]
pub(super) struct Sampler {
    /// Newest running snapshot.
    pub(super) last: Option<Arc<EngineSnapshot>>,
    /// Largest subject count.
    pub(super) max_subjects: usize,
    /// Program changes seen.
    pub(super) log: Vec<(f64, String)>,
    /// Crop size range of every shot seen, by shot id.
    pub(super) crops: HashMap<String, CropRange>,
    /// The stream's health in the newest snapshot whose output was running
    /// (once ffmpeg has exited the stream is down by definition).
    pub(super) stream: Option<ac_output::StreamHealth>,
    /// Automatic restarts of the output seen: each time it stopped by
    /// itself and the engine set about starting it again.
    pub(super) restarts: u64,
    /// Why the output stopped before the newest of those restarts.
    pub(super) restart_error: Option<String>,
    /// The attempt of the recovery in the newest snapshot (0: none under
    /// way), against which the next one is told.
    attempt: u32,
}

impl Sampler {
    /// Takes in one snapshot.
    pub(super) fn record(&mut self, snap: &Arc<EngineSnapshot>) {
        if !snap.running {
            return;
        }
        self.max_subjects = self.max_subjects.max(snap.subjects.len());
        if let Some(p) = &snap.switcher.program
            && self.log.last().is_none_or(|(_, last)| *last != p.0)
        {
            self.log.push((snap.media_time.as_secs_f64(), p.0.clone()));
        }
        for shot in &snap.shots {
            self.crops
                .entry(shot.id.0.clone())
                .and_modify(|r| r.widen(shot.crop))
                .or_insert_with(|| CropRange::new(shot.crop));
        }
        if snap.output.state == OutputState::Running
            && let Some(stream) = snap.output.stats.as_ref().and_then(|s| s.stream)
        {
            self.stream = Some(stream);
        }
        let restart = snap.output.restart.as_ref();
        let attempt = restart.map_or(0, |r| r.attempt);
        if let Some(restart) = restart
            && attempt > self.attempt
        {
            self.restarts += u64::from(attempt - self.attempt);
            self.restart_error = Some(restart.error.clone());
        }
        self.attempt = attempt;
        self.last = Some(snap.clone());
    }
}

/// The smallest and largest crop width and height a shot was seen with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CropRange {
    /// Narrowest and widest, as fractions of source width.
    pub(super) width: [f64; 2],
    /// Shortest and tallest, as fractions of source height.
    pub(super) height: [f64; 2],
}

impl CropRange {
    /// The range of a shot seen once, with `crop`.
    pub(super) fn new(crop: Rect) -> Self {
        Self {
            width: [crop.w, crop.w],
            height: [crop.h, crop.h],
        }
    }

    /// Takes in another sighting, with `crop`.
    fn widen(&mut self, crop: Rect) {
        self.width = [self.width[0].min(crop.w), self.width[1].max(crop.w)];
        self.height = [self.height[0].min(crop.h), self.height[1].max(crop.h)];
    }
}
