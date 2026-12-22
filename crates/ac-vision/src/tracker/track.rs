//! One subject's tracking state and its step onto a frame.
//!
//! The per-frame work of the [template tracker](super) on a single subject:
//! predict the centre, match the appearance template on the pyramid level
//! that fits the box, and either move to the peak or coast. Everything here
//! is a pure function of the subject's state and one frame's pyramid, which
//! is what lets the tracker run subjects in parallel and walk one subject
//! through several remembered frames in a row (the catch-up, see
//! [`super::history`]).
//!
//! # Invariants
//!
//! * [`step`] always advances the subject's frame number and time to the
//!   frame it was given, whether or not the match was trusted.
//! * A match moves the box only when it is at least `accept_score` and not
//!   ambiguous; otherwise the box coasts on its decaying velocity.
//! * The appearance template learns only from a match of at least
//!   `update_score` whose box lies fully inside the frame.

use std::time::Duration;

use ac_core::{Point, Rect};

use super::TemplateTrackerConfig;
use crate::boxes::clamp_box;
use crate::image::GrayImage;
use crate::ncc::{Level, Pyramid, ScoreMap, Template};

/// Smallest template side, in pixels, used for matching.
const MIN_TEMPLATE_SIDE: usize = 3;
/// Largest widening of the search window after skipped frames.
const MAX_WINDOW_GROWTH: f64 = 3.0;

/// What one step of a subject onto a frame searches.
///
/// A step has two stages (see [`match_on_level`]): a window of whole-pixel
/// placements around the prediction, then a second look around the peak
/// that resamples the image at three sizes to refine the position and the
/// size. The second stage costs as much as a few hundred placements and
/// does not depend on the window, so it is what a small window is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// The ordinary step onto a new frame: the window widens with the time
    /// since the subject's last frame (up to [`MAX_WINDOW_GROWTH`]), because
    /// frames a latest-frame mailbox skipped are motion nobody saw, and the
    /// second stage refines position and size.
    Live,
    /// The first step of a catch-up through remembered frames. The subject
    /// starts from a standstill, so the window widens with the time the
    /// step bridges, as for [`Reach::Live`]. The size is held: a catch-up
    /// finds where the subject went, and its size is refined from the next
    /// live frame on.
    Seek,
    /// A later step of a catch-up: half the window of one frame interval,
    /// however far apart the remembered frames are, and the size held. The
    /// subject already moves with the velocity the steps before built (half
    /// of the true one after the first step, three quarters after the
    /// second, with the default smoothing), so what is left to search is a
    /// fraction of one step's motion. The cost of the window grows with the
    /// square of its radius, and a wide window lets in distractors.
    Follow,
}

/// Radius of a [`Reach::Follow`] window, as a fraction of the ordinary one.
const FOLLOW_WINDOW: f64 = 0.5;
/// Radius, in pixels, of the grid of centres probed at each scale.
const SCALE_PROBE_RADIUS: usize = 1;

/// Per-subject tracking state.
#[derive(Debug, Clone)]
pub(super) struct Track {
    /// Box centre, normalized; may sit on the frame border.
    pub center: Point,
    /// Box width and height, normalized; the box may extend past the border.
    pub size: (f64, f64),
    /// Centre velocity in normalized units per second.
    pub velocity: (f64, f64),
    /// Appearance at the canonical template resolution, values in `0..=1`.
    pub appearance: GrayImage,
    /// Confidence of the latest estimate.
    pub confidence: f32,
    /// Sequence number of the last frame applied.
    pub seq: u64,
    /// Presentation time of the last frame applied.
    pub pts: Duration,
}

impl Track {
    /// The visible part of the box, inside the frame.
    pub fn visible_box(&self) -> Rect {
        let full = Rect::from_center(self.center, self.size.0, self.size.1);
        clamp_box(full).unwrap_or(Rect::new(
            self.center.x.min(1.0 - 1e-6),
            self.center.y.min(1.0 - 1e-6),
            1e-6,
            1e-6,
        ))
    }
}

/// Result of matching one subject on one frame.
#[derive(Debug, Clone, Copy)]
struct Match {
    /// Matched centre in pixels of the matching level.
    cx: f64,
    /// Matched centre in pixels of the matching level.
    cy: f64,
    /// Scale relative to the previous box size.
    scale: f64,
    /// Peak NCC.
    score: f32,
    /// A separate peak came within the ambiguity margin.
    ambiguous: bool,
}

/// Index of the finest level on which a box of normalized `size` has a longer
/// side of at most `limit` pixels, or the coarsest level.
pub(super) fn level_for(pyramid: &Pyramid, size: (f64, f64), limit: f64) -> usize {
    let fits = |l: &Level| (size.0 * l.img.width as f64).max(size.1 * l.img.height as f64) <= limit;
    pyramid
        .levels
        .iter()
        .position(fits)
        .unwrap_or(pyramid.levels.len() - 1)
}

/// Canonical template size for a box of `bw x bh` working pixels.
pub(super) fn canonical_size(bw: f64, bh: f64, side: usize) -> (usize, usize) {
    let short = |a: f64, b: f64| ((side as f64 * a / b).round() as usize).clamp(4, side);
    if bw >= bh {
        (side, short(bh, bw))
    } else {
        (short(bw, bh), side)
    }
}

/// Time step between two presentation timestamps, in seconds.
pub(super) fn interval(config: &TemplateTrackerConfig, from: Duration, to: Duration) -> f64 {
    if to > from {
        (to - from).as_secs_f64().min(config.max_dt)
    } else {
        config.nominal_dt
    }
}

/// Matches `appearance` for a box of `bw x bh` level pixels predicted at
/// `(pcx, pcy)` on `level`, in a window `growth` times the ordinary radius,
/// with the second stage when `refine` is set.
///
/// Two stages: an integer-offset search with the template at the current box
/// size finds the peak and checks ambiguity; then, if the peak is trusted and
/// the enlarged box fits inside the image, the image itself is resampled at
/// scales `1 - step`, `1` and `1 + step` on a 3x3 grid of centres around the
/// peak. Resampling the image (rather than resizing the template to whole
/// pixels) makes the scale steps exact even for small boxes.
fn match_on_level(
    config: &TemplateTrackerConfig,
    level: &Level,
    appearance: &GrayImage,
    (pcx, pcy): (f64, f64),
    (bw, bh): (f64, f64),
    (growth, refine): (f64, bool),
) -> Option<Match> {
    let (cw, ch) = (appearance.width as f64, appearance.height as f64);
    let tw = (bw.round() as usize).max(MIN_TEMPLATE_SIDE);
    let th = (bh.round() as usize).max(MIN_TEMPLATE_SIDE);
    let template = Template::new(
        tw,
        th,
        &appearance.sample_patch(cw / 2.0, ch / 2.0, cw, ch, tw, th),
    )?;
    let ox = (pcx - tw as f64 / 2.0).round() as isize;
    let oy = (pcy - th as f64 / 2.0).round() as isize;
    // The smallest radius also holds for a window narrower than the
    // ordinary one (`growth < 1`).
    let floor = config.min_search_radius as f64;
    let radius = ((config.search_fraction * bw.max(bh)).max(floor) * growth).max(floor);
    let radius = radius.min(config.max_search_radius as f64).ceil() as usize;
    let map = ScoreMap::compute(level, &template, ox, oy, radius, config.min_visible);
    let peak = map.best()?;
    let exclusion = (tw.min(th) / 2).max(2);
    let ambiguous = map.second_peak(peak, exclusion) > peak.score - config.ambiguity_margin;
    let (sx, sy) = map.subpixel(peak);
    let coarse = Match {
        cx: (ox + peak.dx) as f64 + sx + tw as f64 / 2.0,
        cy: (oy + peak.dy) as f64 + sy + th as f64 / 2.0,
        scale: 1.0,
        score: peak.score,
        ambiguous,
    };
    let grown = (1.0 + config.scale_step) * bw.max(bh) / 2.0 + SCALE_PROBE_RADIUS as f64 + 1.0;
    let (lw, lh) = (level.img.width as f64, level.img.height as f64);
    let inside = coarse.cx - grown >= 0.0
        && coarse.cy - grown >= 0.0
        && coarse.cx + grown <= lw
        && coarse.cy + grown <= lh;
    if !refine || ambiguous || peak.score < config.accept_score || !inside {
        return Some(coarse);
    }
    let mut best = coarse;
    let mut best_adjusted = f32::NEG_INFINITY;
    let scales = [1.0, 1.0 - config.scale_step, 1.0 + config.scale_step];
    let count = if config.scale_step > 0.0 { 3 } else { 1 };
    for &s in &scales[..count] {
        let r = SCALE_PROBE_RADIUS as isize;
        let scores: Vec<f32> = (-r..=r)
            .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
            .map(|(dx, dy)| {
                let (x, y) = (coarse.cx + dx as f64, coarse.cy + dy as f64);
                template.ncc_patch(&level.img.sample_patch(x, y, s * bw, s * bh, tw, th))
            })
            .collect();
        let probe = ScoreMap::from_scores(SCALE_PROBE_RADIUS, scores);
        let Some(p) = probe.best() else { continue };
        let adjusted = if s == 1.0 {
            p.score
        } else {
            p.score - config.scale_penalty
        };
        if adjusted > best_adjusted {
            let (px, py) = probe.subpixel(p);
            best_adjusted = adjusted;
            best = Match {
                cx: coarse.cx + p.dx as f64 + px,
                cy: coarse.cy + p.dy as f64 + py,
                scale: s,
                score: p.score,
                ambiguous: false,
            };
        }
    }
    Some(best)
}

/// Advances `track` to the frame described by `pyramid`, `seq` and `pts`,
/// searching as far as `reach` says.
pub(super) fn step(
    config: &TemplateTrackerConfig,
    track: &mut Track,
    pyramid: &Pyramid,
    (seq, pts): (u64, Duration),
    reach: Reach,
) {
    let dt = interval(config, track.pts, pts);
    let widened = (dt / config.nominal_dt).clamp(1.0, MAX_WINDOW_GROWTH);
    let search = match reach {
        Reach::Live => (widened, true),
        Reach::Seek => (widened, false),
        Reach::Follow => (FOLLOW_WINDOW, false),
    };
    track.seq = seq;
    track.pts = pts;
    let predicted = Point {
        x: (track.center.x + track.velocity.0 * dt).clamp(0.0, 1.0),
        y: (track.center.y + track.velocity.1 * dt).clamp(0.0, 1.0),
    };
    let level = &pyramid.levels[level_for(pyramid, track.size, config.template_size as f64)];
    let (lw, lh) = (level.img.width as f64, level.img.height as f64);
    let (bw, bh) = (track.size.0 * lw, track.size.1 * lh);
    let found = match_on_level(
        config,
        level,
        &track.appearance,
        (predicted.x * lw, predicted.y * lh),
        (bw, bh),
        search,
    );
    match found {
        Some(m) if m.score >= config.accept_score && !m.ambiguous => {
            let center = Point {
                x: (m.cx / lw).clamp(0.0, 1.0),
                y: (m.cy / lh).clamp(0.0, 1.0),
            };
            let a = config.velocity_smoothing;
            track.velocity = (
                (1.0 - a) * track.velocity.0 + a * (center.x - track.center.x) / dt,
                (1.0 - a) * track.velocity.1 + a * (center.y - track.center.y) / dt,
            );
            track.center = center;
            let base = &pyramid.levels[0].img;
            let (min_w, min_h) = (
                config.min_box_px / base.width as f64,
                config.min_box_px / base.height as f64,
            );
            track.size = (
                (track.size.0 * m.scale).clamp(min_w.min(1.0), 1.0),
                (track.size.1 * m.scale).clamp(min_h.min(1.0), 1.0),
            );
            track.confidence = m.score.clamp(0.0, 1.0);
            let full = Rect::from_center(center, track.size.0, track.size.1);
            if m.score >= config.update_score && Rect::FULL.contains_rect(&full) {
                learn(config, track, level);
            }
        }
        other => {
            track.center = predicted;
            track.velocity = (
                track.velocity.0 * config.velocity_decay,
                track.velocity.1 * config.velocity_decay,
            );
            track.confidence = match other {
                Some(m) if m.ambiguous => m.score.min(config.ambiguous_confidence),
                Some(m) => m.score,
                None => 0.0,
            }
            .clamp(0.0, 1.0);
        }
    }
}

/// Blends the current appearance of `track`'s box on `level` into its template.
fn learn(config: &TemplateTrackerConfig, track: &mut Track, level: &Level) {
    let (lw, lh) = (level.img.width as f64, level.img.height as f64);
    let (cw, ch) = (track.appearance.width, track.appearance.height);
    let fresh = level.img.sample_patch(
        track.center.x * lw,
        track.center.y * lh,
        track.size.0 * lw,
        track.size.1 * lh,
        cw,
        ch,
    );
    let r = config.learning_rate;
    track
        .appearance
        .data
        .iter_mut()
        .zip(fresh)
        .for_each(|(a, f)| *a = (1.0 - r) * *a + r * f);
}
