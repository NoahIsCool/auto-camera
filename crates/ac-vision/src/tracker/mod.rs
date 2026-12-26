//! A pure-Rust, per-frame template tracker.
//!
//! [`TemplateTracker`] is the fast tier of the two-tier vision design: it
//! follows subjects the detector (or operator) already identified, on every
//! frame, at a fraction of a millisecond per subject.
//!
//! # Per frame
//!
//! 1. The frame is converted to luma and downscaled (area filter) to a working
//!    width of about 320 to 480 px, never enlarged. A mean pyramid (2x2
//!    averaging) with integral images is built on top. One pyramid serves
//!    every subject on the frame: the tracker keeps the pyramid of the frame
//!    it last worked on (keyed by source, sequence number and PTS), so the
//!    update and any number of starts on the same frame (a detection batch
//!    that admits or reseeds several subjects) convert it once.
//! 2. Each subject predicts its centre with a constant-velocity model:
//!    `c' = c + v · dt`, where `dt` comes from the frames' presentation
//!    timestamps (frames skipped by a latest-frame mailbox are accounted for).
//! 3. The subject is matched on the pyramid level where its box's longer side
//!    is at most `template_size` pixels. Its appearance template is resampled
//!    to the box size there and scored with normalized cross-correlation at
//!    every integer offset in a window around the prediction. The window
//!    radius is `search_fraction` of the box's longer side (clamped),
//!    widened when frames were skipped.
//! 4. The peak is refined to sub-pixel precision. If it is strong and
//!    unambiguous, the image is resampled around it at scales `1 - step`, `1`
//!    and `1 + step` on a 3x3 grid of centres and compared with the template;
//!    a scale change must beat the unscaled score by `scale_penalty`, so size
//!    does not drift on noise. Near the frame border, where the enlarged box
//!    would not fit, the scale is held.
//!
//! # Trust
//!
//! The confidence is the NCC of the placement the subject is taken to be at,
//! in `0..=1`. The box moves there only when that score is at least
//! `accept_score` *and* the match is certain. It is uncertain when a separate
//! local maximum comes within `ambiguity_margin` of it, with one exception. A
//! small template fits more than one place, and a place that fitted as well
//! on the frame the subject was last known on, while the subject was
//! somewhere else, is *old news*: it is never the subject, however well it
//! fits, and it does not make a fit at the subject's own place uncertain
//! ([`track`], "Old news"). A subject that is not found, or not for certain,
//! is considered occluded or ambiguous: the box coasts on its decaying
//! velocity instead of jumping to a distractor, and an uncertain match
//! reports at most `ambiguous_confidence`. The appearance template learns the
//! new look with `learning_rate` only when the confidence reaches
//! `update_score` and the box is fully inside the frame, so occluders and the
//! frame border are not learned. The tracker never drops a subject by itself.
//!
//! One more match is uncertain: a fit at the subject's own place that has
//! shown one picture for a while. The place where a subject was last known
//! to be needs only `accept_score`, and a picture a few pixels wide fits
//! the stage its subject walked away from as well as that. Scenery gives
//! itself away by not changing: a box that had been moving and then stands
//! with one mediocre score for `still_steps` steps is reported uncertain,
//! and the report says from which frame on the tracker takes back what it
//! reported ([`TrackObservation::unsure_since`]; [`still`]).
//!
//! # Starting on an old frame
//!
//! A detector's box is true on the frame the detector looked at, which is
//! a quarter of a second to a few seconds old when the answer arrives. The
//! subject is started on that frame, and the next update brings it to the
//! present. One step across the whole delay loses anyone who walked: they
//! are outside the search window, the box stays where they were, and the
//! subject goes lost until they stop moving.
//!
//! So the tracker remembers the frames it was given for `history_s`
//! seconds, at the working resolution ([`history`]), whether or not it had
//! subjects then. A subject whose last frame is older than the newest
//! remembered one is first walked through at most `catch_up_steps` of the
//! remembered frames in between, evenly spread: each step is a fraction
//! of the delay, inside the window, and builds up the velocity the next
//! one predicts with. The first of these steps starts from a standstill
//! and searches the window its time span asks for; the later ones search
//! half the window of a single frame interval, around a prediction that
//! already moves. The size is held through a catch-up and refined from the
//! next live frame on. A start on a remembered frame also takes its
//! template from the memory instead of converting the frame again. With
//! `history_s = 0` nothing is remembered and a late start is the single
//! step described above.
//!
//! A catch-up costs one small pyramid for each of its frames (rebuilt from
//! the remembered luma, in parallel) and one first-stage search per
//! subject per frame; subjects started by one detection batch share the
//! pyramids and run in parallel. If the subject is not found on the way
//! (it left, or was hidden when the answer arrived), the steps coast like
//! any other and the subject ends with a low confidence where it was last
//! matched, which the caller treats as any other untrusted estimate.
//!
//! # Cost model
//!
//! For a W x H source and working size `w x h` (`w = work_width`):
//!
//! * Conversion: one read of the RGBA frame plus `(W/w + 1)` taps per output
//!   sample per axis; about 4 to 8 M multiply-adds for 1080p, split across
//!   rows with rayon. With a memory (`history_s > 0`) every frame is
//!   converted, also while nothing is tracked.
//! * Pyramid: about `4/3 · w · h` operations (`w · h` is 83 k at
//!   384 x 216), plus about `2 · w · h` for the integral images of level 0
//!   and a quarter as much for each level after it, built only for the
//!   levels a subject is matched on.
//! * Per subject: `(2r + 1)²` placements times `tw · th` multiply-adds, with
//!   `tw, th ≤ template_size` and `r ≤ max_search_radius`, plus 27 resampled
//!   scale probes of `tw · th` bilinear samples each. With the defaults (32 px
//!   templates, `r ≤ 16` at 30 fps) that is at most about 1.1 M multiply-adds
//!   plus 28 k bilinear samples, typically a quarter of that. Telling old news
//!   apart adds one placement on the remembered frame for each peak away from
//!   the subject's place that is judged, at most eight. Subjects run in
//!   parallel with rayon.
//! * Memory: each subject holds the pyramid of the frame it was last known
//!   on. For subjects matched on the newest frame that is the one the
//!   tracker keeps of it anyway; a subject that has not been found since
//!   holds an older one, shared with whoever else was last found on that
//!   frame, at about 0.5 to 2 MB each at the default working size.
//!
//! The cost per subject does not depend on the source resolution, and only
//! weakly on the subject size, because larger subjects are matched on coarser
//! levels. Measured with `examples/track_bench.rs` (release build, 2.1 GHz
//! Xeon VM, four cores): converting and remembering a 1080p frame takes about
//! 2.1 ms, which is the whole cost of a frame with nothing tracked; each
//! worst-case subject (32 px template, radius 16) adds about 1 ms of one
//! core; 16 such subjects on 1080p run at about 8.5 ms per frame. The one
//! update in which eight worst-case subjects started a second late catch up
//! takes about 13 ms, against 6 ms for an ordinary frame with eight. The
//! conversion dominates and grows with the source, so a caller with a
//! hardware-scaled proxy (for example 640 x 360 from the decoder) can pass
//! that instead: results are in normalized coordinates either way.
//!
//! # Invariants
//!
//! * One tracker serves one source; it binds to the source of the first
//!   started subject and unbinds when the last one stops. Frames of another
//!   source are ignored while it is bound.
//! * A subject is advanced at most once per frame: frames whose sequence
//!   number is not newer than the subject's last frame leave it unchanged
//!   (stale or repeated frames are dropped).
//! * A subject only ever steps forward in time, and the remembered frames
//!   it is walked through are one unbroken stretch of one picture: the
//!   memory starts over when the source, its connection epoch, the picture
//!   size or the clock changes ([`history`]).
//! * The memory outlives the subjects: stopping the last one keeps it, so
//!   the next subject on an empty stage can catch up.
//! * Reported boxes are the visible part of the subject, inside the frame.
//! * A place counts as old news only against the frame the subject itself
//!   was last known on, never against another subject's or an older one:
//!   what a subject remembers changes with its own trusted matches alone.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ac_core::{Rect, SourceId, SubjectId};
use ac_media::VideoFrame;
use rayon::prelude::*;

use crate::api::{TrackObservation, Tracker};
use crate::boxes::clamp_box;
use crate::error::VisionError;
use crate::image::GrayImage;
use crate::ncc::{Pyramid, Template};

mod config;
mod history;
mod still;
#[cfg(test)]
mod tests;
mod track;

pub use config::TemplateTrackerConfig;
use history::{FrameKey, History};
use still::Still;
#[cfg(test)]
use track::{Place, contend, interval};
use track::{Reach, Reference, Track, canonical_size, level_for, step};

/// Shorter side, in pixels, below which no further pyramid level is built.
const MIN_LEVEL_SIDE: usize = 8;
/// Most pyramid levels built (level 0 included).
const MAX_LEVELS: usize = 6;

/// The pyramid of one frame, kept for reuse on that frame.
#[derive(Debug, Clone)]
struct CachedPyramid {
    /// The frame it was built from: source, sequence number and PTS.
    key: (SourceId, u64, Duration),
    /// The pyramid.
    pyramid: Arc<Pyramid>,
}

/// One remembered frame of a catch-up with its pyramid.
struct CatchUpFrame {
    /// The frame's sequence number.
    seq: u64,
    /// The frame's presentation time.
    pts: Duration,
    /// The frame's pyramid, rebuilt from the memory. Shared, because a
    /// subject whose box a step moves on this frame keeps it as the frame
    /// it was last known on.
    pyramid: Arc<Pyramid>,
}

/// Per-frame NCC template tracker; see the [module docs](self).
#[derive(Debug, Clone, Default)]
pub struct TemplateTracker {
    /// Tuning.
    config: TemplateTrackerConfig,
    /// Source the tracker is bound to while it has subjects.
    source: Option<SourceId>,
    /// Subjects by id.
    tracks: BTreeMap<SubjectId, Track>,
    /// Pyramid of the frame last worked on.
    cache: Option<CachedPyramid>,
    /// The frames of the last `history_s` seconds, for catching up.
    history: History,
    /// Frames converted so far.
    frames_converted: u64,
    /// Remembered frames subjects were walked through so far.
    catch_up_steps: u64,
}

impl TemplateTracker {
    /// A tracker with `config`, which is validated.
    pub fn new(config: TemplateTrackerConfig) -> Result<Self, VisionError> {
        config.validate()?;
        Ok(Self {
            config,
            ..Self::default()
        })
    }

    /// The tracker's tuning.
    pub fn config(&self) -> &TemplateTrackerConfig {
        &self.config
    }

    /// The source the tracker is bound to, if it has subjects.
    pub fn source(&self) -> Option<&SourceId> {
        self.source.as_ref()
    }

    /// Current estimates without advancing to a new frame, ordered by id.
    pub fn observations(&self) -> Vec<TrackObservation> {
        self.tracks
            .iter()
            .map(|(&id, t)| TrackObservation {
                id,
                bbox: t.visible_box(),
                confidence: t.confidence,
                unsure_since: t.unsure_since,
            })
            .collect()
    }

    /// Frames converted from their pixels so far: one per distinct frame
    /// the tracker was given to remember or to start or update subjects on,
    /// however many subjects that involved. A start on a remembered frame
    /// and the frames of a catch-up convert nothing.
    pub fn frames_converted(&self) -> u64 {
        self.frames_converted
    }

    /// Steps subjects took through remembered frames so far, counted once
    /// per frame whatever the number of subjects (module docs, "Starting
    /// on an old frame").
    pub fn catch_up_steps(&self) -> u64 {
        self.catch_up_steps
    }

    /// How long frames are remembered.
    fn span(&self) -> Duration {
        Duration::from_secs_f64(self.config.history_s)
    }

    /// The working-resolution pyramid of `frame`: the one kept from the
    /// last call when it is the same frame, else rebuilt from the memory
    /// when the frame is remembered, else converted from its pixels.
    fn pyramid(&mut self, frame: &VideoFrame) -> Arc<Pyramid> {
        let key = (frame.source.clone(), frame.seq, frame.pts);
        if let Some(c) = &self.cache
            && c.key == key
        {
            return c.pyramid.clone();
        }
        let base = self
            .history
            .image(&frame.source, frame.seq, frame.pts)
            .unwrap_or_else(|| {
                let w = frame.width.min(self.config.work_width) as usize;
                let h =
                    ((frame.height as f64 * w as f64 / frame.width as f64).round() as usize).max(1);
                self.frames_converted += 1;
                GrayImage::from_frame(frame, w, h)
            });
        let pyramid = Arc::new(Pyramid::new(base, MIN_LEVEL_SIDE, MAX_LEVELS));
        self.cache = Some(CachedPyramid {
            key,
            pyramid: pyramid.clone(),
        });
        pyramid
    }

    /// The remembered frames each late subject is walked through before it
    /// steps onto `frame`, keyed by the number of the subject's last frame
    /// (subjects started by one detection batch share an entry). Subjects
    /// that are up to date have no entry.
    fn catch_up(&mut self, frame: &VideoFrame) -> BTreeMap<u64, Vec<CatchUpFrame>> {
        let mut plans = BTreeMap::new();
        let Some(newest) = self.history.newest_before(&frame.source, frame.seq) else {
            return plans;
        };
        let most = self.config.catch_up_steps as usize;
        let limit = self.config.template_size as f64;
        for t in self.tracks.values().filter(|t| t.seq < newest) {
            if plans.contains_key(&t.seq) {
                continue;
            }
            let steps = self
                .history
                .steps(&frame.source, (t.seq, t.pts), frame.seq, most);
            self.catch_up_steps += steps.len() as u64;
            // The subjects of this plan keep their size through it, and so
            // their level: its integral images are built here, a frame per
            // thread, instead of one after the other as the steps reach them.
            let sizes: Vec<(f64, f64)> = self
                .tracks
                .values()
                .filter(|other| other.seq == t.seq)
                .map(|other| other.size)
                .collect();
            let frames: Vec<CatchUpFrame> = steps
                .into_par_iter()
                .map(|s| {
                    let pyramid = Pyramid::new(s.image(), MIN_LEVEL_SIDE, MAX_LEVELS);
                    for &size in &sizes {
                        pyramid.levels[level_for(&pyramid, size, limit)].prepare();
                    }
                    CatchUpFrame {
                        seq: s.seq,
                        pts: s.pts,
                        pyramid: Arc::new(pyramid),
                    }
                })
                .collect();
            plans.insert(t.seq, frames);
        }
        plans
    }

    /// Fails when `frame` belongs to another source than the bound one.
    fn check_source(&self, frame: &VideoFrame) -> Result<(), VisionError> {
        match &self.source {
            Some(expected) if *expected != frame.source => Err(VisionError::SourceMismatch {
                expected: expected.clone(),
                got: frame.source.clone(),
            }),
            _ => Ok(()),
        }
    }
}

impl Tracker for TemplateTracker {
    /// Starts (or restarts) `id` at `bbox` on `frame`. When `frame` is
    /// older than the newest frame the tracker was given, the next
    /// [`Tracker::update`] first walks the subject through the remembered
    /// frames in between (module docs, "Starting on an old frame"); until
    /// then its estimate is `bbox` on `frame`. A subject that is tracked
    /// gets a new picture and keeps what is known of how its box moved up
    /// to `frame` ([`still`], "Restarts").
    fn start(&mut self, frame: &VideoFrame, id: SubjectId, bbox: Rect) -> Result<(), VisionError> {
        self.check_source(frame)?;
        let clipped = clamp_box(bbox).ok_or(VisionError::InvalidBox {
            bbox,
            reason: "empty, non-finite or outside the frame",
        })?;
        let pyramid = self.pyramid(frame);
        let base = &pyramid.levels[0].img;
        let (bw, bh) = (
            clipped.w * base.width as f64,
            clipped.h * base.height as f64,
        );
        if bw.min(bh) < self.config.min_box_px {
            return Err(VisionError::InvalidBox {
                bbox,
                reason: "smaller than min_box_px at the working resolution",
            });
        }
        let (cw, ch) = canonical_size(bw, bh, self.config.template_size as usize);
        let size = (clipped.w, clipped.h);
        let level = &pyramid.levels[level_for(&pyramid, size, self.config.template_size as f64)];
        let (lw, lh) = (level.img.width as f64, level.img.height as f64);
        let center = clipped.center();
        let data = level.img.sample_patch(
            center.x * lw,
            center.y * lh,
            size.0 * lw,
            size.1 * lh,
            cw,
            ch,
        );
        if Template::new(cw, ch, &data).is_none() {
            return Err(VisionError::Untrackable(
                "the box has no texture to match".into(),
            ));
        }
        // A subject that is tracked keeps what is known of how its box
        // moved: it is the same subject with a new picture.
        let still = match self.tracks.get(&id) {
            Some(tracked) => Still::restarting(center, frame.pts, &tracked.still),
            None => Still::starting(center, frame.pts),
        };
        self.tracks.insert(
            id,
            Track {
                center,
                size,
                velocity: (0.0, 0.0),
                appearance: GrayImage::new(cw, ch, data),
                confidence: 1.0,
                seq: frame.seq,
                pts: frame.pts,
                reference: Reference {
                    pyramid: pyramid.clone(),
                    center,
                },
                still,
                unsure_since: None,
            },
        );
        self.source = Some(frame.source.clone());
        Ok(())
    }

    /// Advances every subject to `frame`, late ones through the remembered
    /// frames first, and remembers `frame`. While the tracker has subjects,
    /// a frame of another source is ignored; without subjects it is only
    /// remembered.
    fn update(&mut self, frame: &VideoFrame) -> Vec<TrackObservation> {
        if self.source.as_ref().is_some_and(|s| *s != frame.source) {
            return Vec::new();
        }
        let span = self.span();
        let at = FrameKey {
            epoch: frame.epoch,
            seq: frame.seq,
            pts: frame.pts,
        };
        let behind = self.tracks.values().any(|t| frame.seq > t.seq);
        let remember = self.history.wants(&frame.source, at, span);
        if behind || remember {
            let plans = self.catch_up(frame);
            let pyramid = self.pyramid(frame);
            if remember {
                let image = &pyramid.levels[0].img;
                self.history.record(&frame.source, at, image, span);
            }
            let config = &self.config;
            self.tracks
                .par_iter_mut()
                .filter(|(_, t)| frame.seq > t.seq)
                .for_each(|(_, t)| {
                    // A late subject starts from a standstill: its first
                    // step searches as far as the time it bridges asks,
                    // the later ones around a prediction that has a
                    // velocity.
                    let plan = plans.get(&t.seq).into_iter().flatten();
                    for (i, f) in plan.enumerate() {
                        let reach = if i == 0 { Reach::Seek } else { Reach::Follow };
                        step(config, t, &f.pyramid, (f.seq, f.pts), reach);
                    }
                    step(config, t, &pyramid, (frame.seq, frame.pts), Reach::Live);
                });
        }
        self.observations()
    }

    /// Stops `id`. The memory of recent frames is kept when the last
    /// subject stops.
    fn stop(&mut self, id: SubjectId) {
        self.tracks.remove(&id);
        if self.tracks.is_empty() {
            self.source = None;
            self.cache = None;
        }
    }

    fn tracked(&self) -> Vec<SubjectId> {
        self.tracks.keys().copied().collect()
    }
}
