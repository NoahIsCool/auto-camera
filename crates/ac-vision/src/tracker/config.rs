//! Tuning of the [`TemplateTracker`](super::TemplateTracker).
//!
//! Defaults target a 30 fps source tracked at 384 px working width. Score
//! thresholds are NCC values (`-1..=1`, clamped to `0..=1` for reporting);
//! distances are pixels at the pyramid level a subject is matched on, which
//! keeps them independent of both source resolution and subject size.
//!
//! `same_picture` and `settle_s` shape what a subject remembers of where it
//! was ([`place`](super::place)): how alike a place must be to itself on a
//! frame the subject remembers to show the same picture, and how old the
//! remembered frame is.
//!
//! `history_s` and `catch_up_steps` shape the catch-up of a subject that is
//! started on an old frame (see the tracker's module docs). The memory costs
//! one byte per working pixel per remembered frame (6 MB for 2.5 s of
//! 384 x 216 at 30 frames a second, and never more than 128 frames), and one
//! frame conversion per frame while nothing is tracked.

use serde::{Deserialize, Serialize};

use crate::error::VisionError;

/// Longest memory of recent frames accepted, in seconds.
const MAX_HISTORY_S: f64 = 10.0;
/// Seconds the memory reaches past the oldest answer it has to cover
/// ([`TemplateTrackerConfig::covering`]): the answer waits for the caller's
/// next tick, and the frame it describes must still be remembered then.
const HISTORY_MARGIN_S: f64 = 0.5;
/// Longest wait accepted before a trusted frame is remembered, in seconds.
const MAX_SETTLE_S: f64 = 10.0;
/// Most catch-up steps accepted.
const MAX_CATCH_UP_STEPS: u32 = 64;

/// Tuning for a [`TemplateTracker`](super::TemplateTracker).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateTrackerConfig {
    /// Working width in pixels; frames are downscaled to it, never enlarged.
    pub work_width: u32,
    /// Longest side of the stored template and of boxes at the matching level, in pixels.
    pub template_size: u32,
    /// Search radius as a fraction of the box's longer side at the matching level.
    pub search_fraction: f64,
    /// Smallest search radius, in pixels at the matching level.
    pub min_search_radius: u32,
    /// Largest search radius, in pixels at the matching level.
    pub max_search_radius: u32,
    /// Relative scale step: scales `1 - step`, `1` and `1 + step` are tried. `0` disables scale search.
    pub scale_step: f64,
    /// Score handicap of a scale change.
    pub scale_penalty: f32,
    /// Smallest peak NCC that moves the box.
    pub accept_score: f32,
    /// Smallest gap between the subject's fit and a separate peak that is
    /// its rival, and the most by which a place may fit better than it did
    /// on a frame that had the subject somewhere else and still be old
    /// news (the tracker's module docs, "Trust").
    pub ambiguity_margin: f32,
    /// Highest confidence reported for an ambiguous match.
    pub ambiguous_confidence: f32,
    /// Smallest correlation of a place with itself on a frame the subject
    /// remembers at which it shows the same picture as then (the tracker's
    /// module docs, "Trust").
    pub same_picture: f32,
    /// Seconds a frame on which a trusted match moved the box stands in
    /// waiting before it becomes the remembered one, which is therefore
    /// between one and two times this old. `0` remembers the frame of the
    /// trusted match before the last.
    pub settle_s: f64,
    /// Smallest confidence at which the template learns the new appearance.
    pub update_score: f32,
    /// Weight of the new appearance in a template update.
    pub learning_rate: f32,
    /// Weight of the newest motion in the velocity estimate.
    pub velocity_smoothing: f64,
    /// Velocity multiplier per frame while the match is not trusted.
    pub velocity_decay: f64,
    /// Smallest visible fraction of the template for a placement over the frame border.
    pub min_visible: f64,
    /// Frame interval assumed when timestamps do not advance, in seconds.
    pub nominal_dt: f64,
    /// Longest interval used for prediction, in seconds.
    pub max_dt: f64,
    /// Smallest box side accepted by `start`, in working pixels.
    pub min_box_px: f64,
    /// Seconds of recent frames remembered at the working resolution, so a
    /// subject started on an old frame (a detector's answer is a quarter of
    /// a second to a few seconds late) can be walked to the present. It
    /// should cover the oldest answer the caller applies. `0` remembers
    /// nothing: a late start is then matched on the newest frame in one
    /// step, and frames are converted only while subjects are tracked.
    pub history_s: f64,
    /// Most remembered frames a late subject is walked through before it
    /// steps onto the newest frame. `0` takes the single step.
    pub catch_up_steps: u32,
}

impl Default for TemplateTrackerConfig {
    fn default() -> Self {
        Self {
            work_width: 384,
            template_size: 32,
            search_fraction: 0.5,
            min_search_radius: 4,
            max_search_radius: 24,
            scale_step: 0.05,
            scale_penalty: 0.005,
            accept_score: 0.5,
            ambiguity_margin: 0.05,
            ambiguous_confidence: 0.3,
            same_picture: 0.9,
            settle_s: 1.0,
            update_score: 0.8,
            learning_rate: 0.1,
            velocity_smoothing: 0.5,
            velocity_decay: 0.7,
            min_visible: 0.5,
            nominal_dt: 1.0 / 30.0,
            max_dt: 0.5,
            min_box_px: 4.0,
            history_s: 2.5,
            catch_up_steps: 12,
        }
    }
}

impl TemplateTrackerConfig {
    /// This tuning with a memory long enough for a subject started on a
    /// frame up to `oldest` old (the oldest detector answer the caller
    /// applies): `history_s` is raised to `oldest` plus half a second when
    /// it is shorter, and never above the 10 s the tracker accepts. A
    /// memory that is switched off (`history_s = 0`) stays off.
    pub fn covering(mut self, oldest: std::time::Duration) -> Self {
        if self.history_s > 0.0 {
            let needed = oldest.as_secs_f64() + HISTORY_MARGIN_S;
            self.history_s = self.history_s.max(needed).min(MAX_HISTORY_S);
        }
        self
    }

    /// Checks that every value is in range.
    pub fn validate(&self) -> Result<(), VisionError> {
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        let unit64 = |v: f64| (0.0..=1.0).contains(&v);
        let checks: [(bool, &str); 18] = [
            (self.work_width >= 16, "work_width must be at least 16"),
            (
                (4..=128).contains(&self.template_size),
                "template_size must be in 4..=128",
            ),
            (
                self.search_fraction.is_finite() && self.search_fraction >= 0.0,
                "search_fraction must be >= 0",
            ),
            (
                self.min_search_radius >= 1 && self.min_search_radius <= self.max_search_radius,
                "need 1 <= min_search_radius <= max_search_radius",
            ),
            (
                self.max_search_radius <= 128,
                "max_search_radius must be <= 128",
            ),
            (
                (0.0..0.5).contains(&self.scale_step),
                "scale_step must be in 0..0.5",
            ),
            (
                unit(self.scale_penalty) && unit(self.accept_score),
                "scale_penalty and accept_score must be in 0..=1",
            ),
            (
                unit(self.ambiguity_margin) && unit(self.ambiguous_confidence),
                "ambiguity settings must be in 0..=1",
            ),
            (unit(self.same_picture), "same_picture must be in 0..=1"),
            (
                (0.0..=MAX_SETTLE_S).contains(&self.settle_s),
                "settle_s must be in 0..=10",
            ),
            (
                unit(self.update_score) && unit(self.learning_rate),
                "update_score and learning_rate must be in 0..=1",
            ),
            (
                unit64(self.velocity_smoothing),
                "velocity_smoothing must be in 0..=1",
            ),
            (
                unit64(self.velocity_decay),
                "velocity_decay must be in 0..=1",
            ),
            (
                self.min_visible > 0.0 && self.min_visible <= 1.0,
                "min_visible must be in (0, 1]",
            ),
            (
                self.nominal_dt > 0.0 && self.max_dt >= self.nominal_dt && self.max_dt.is_finite(),
                "need 0 < nominal_dt <= max_dt",
            ),
            (
                self.min_box_px.is_finite() && self.min_box_px >= 2.0,
                "min_box_px must be >= 2",
            ),
            (
                (0.0..=MAX_HISTORY_S).contains(&self.history_s),
                "history_s must be in 0..=10",
            ),
            (
                self.catch_up_steps <= MAX_CATCH_UP_STEPS,
                "catch_up_steps must be <= 64",
            ),
        ];
        match checks.iter().find(|(ok, _)| !ok) {
            Some((_, msg)) => Err(VisionError::InvalidConfig((*msg).into())),
            None => Ok(()),
        }
    }
}
