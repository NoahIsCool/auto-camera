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
//! # Old news
//!
//! A small template fits more than one place. On a stage a speaker a few
//! pixels wide looks, to the correlation, like a guitar on its stand and
//! like a patch of the backdrop, and those places fit as well on every
//! frame, whether the speaker is near or not. They are told apart by what
//! the subject cannot do: have been somewhere before it got there. The
//! subject remembers the frame it was last known on, the one of its start
//! or of its latest trusted match, and where it was on it
//! ([`Reference`]). A placement away from that place which fitted that
//! frame as well as it fits this one (within `ambiguity_margin`) shows
//! what it showed while the subject was elsewhere: it is old news, and
//! never the subject ([`Place`], [`contend`]). The subject is the best
//! fit that is not old news, and when there is none the box coasts.
//!
//! Old news clears the subject's own place and nothing else. A fit where
//! the subject was last known to be is believed although a look-alike
//! fits as well or better: the look-alike did so all along. A fit
//! anywhere else is a move, and a move is judged as it was before there
//! was a memory: it has to beat every other fit in the window by the
//! margin, old news included. What the template fits by accident says
//! how little a fit of that strength means, so a place that only now
//! fits as well as the guitar always did is not believed either.
//!
//! What it costs: a subject the tracker did not follow there (it was
//! hidden, or frames were skipped) that shows up right in front of its
//! look-alike is not believed. The box coasts, and the subject has to be
//! found again by whoever started it. A jump to the look-alike has the
//! same end, seconds later, in which the box sits on the wrong thing
//! with a good score. One score on the remembered frame is computed for
//! each peak away from the known place that is judged, at most
//! [`MAX_CONTENDERS`] a step.
//!
//! And a still patch that has look-alikes is held like any other still
//! patch. A box that was started on a patterned backdrop with nothing in
//! it used to be uncertain from its first frame, by accident; now it is
//! reported with a good score for as long as the picture there stays the
//! same, as a box on a patch like no other always was. The tracker
//! cannot know that nothing is there: whoever started the subject has to
//! say so (the engine stops believing a tracker whose subject the
//! detector no longer finds).
//!
//! What it leaves as it was:
//!
//! * A look-alike that comes into view is a rival, and stays one until
//!   the subject is started again: while the match is uncertain the
//!   remembered frame does not move, and that frame does not show it.
//!   The same goes for a look-alike the subject itself uncovers in a
//!   hurry. Someone who passes in front of their look-alike at more than
//!   about a box width and a half a second uncovers it by more than the
//!   margin from one frame to the next, and it is fresh; at a stroll it
//!   is old news all the way, and they are followed past it.
//! * A subject that passes behind its look-alike comes closer to it than
//!   the exclusion radius, where the two are one peak: the box may go
//!   over to the look-alike there, as it did before.
//!
//! # Invariants
//!
//! * [`step`] always advances the subject's frame number and time to the
//!   frame it was given, whether or not the match was trusted.
//! * A match moves the box only when it is at least `accept_score` and not
//!   uncertain; otherwise the box coasts on its decaying velocity. A match
//!   that would move it and is taken for scenery ([`super::still`]) is
//!   uncertain like any other, and the step says since when
//!   ([`Track::unsure_since`]).
//! * The appearance template learns only from a match of at least
//!   `update_score` whose box lies fully inside the frame.
//! * The [`Reference`] is the frame and the place of the start or of the
//!   latest step that moved the box; a step that coasts leaves it alone.
//! * A placement within the exclusion radius of the reference's place is
//!   never old news: there the subject itself is what fitted before.

use std::sync::Arc;
use std::time::Duration;

use ac_core::{Point, Rect};

use super::TemplateTrackerConfig;
use super::still::{Seen, Still};
use crate::boxes::clamp_box;
use crate::image::GrayImage;
use crate::ncc::{Level, Peak, Pyramid, ScoreMap, Template};

/// Smallest template side, in pixels, used for matching.
const MIN_TEMPLATE_SIDE: usize = 3;
/// Largest widening of the search window after skipped frames.
const MAX_WINDOW_GROWTH: f64 = 3.0;
/// Most peaks of one window that are judged ([`contend`]). A window with
/// more look-alikes than this is a pattern, and no place in it is trusted.
const MAX_CONTENDERS: usize = 8;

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

/// Where a subject was last known to be (module docs, "Old news").
#[derive(Debug, Clone)]
pub(super) struct Reference {
    /// The pyramid of the frame: the one the subject was started on, or
    /// the latest one a trusted match moved its box on.
    pub pyramid: Arc<Pyramid>,
    /// The box centre on that frame, normalized.
    pub center: Point,
}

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
    /// The frame and place the subject was last known on.
    pub reference: Reference,
    /// How the box has moved lately and for how long its picture has been
    /// the same: what tells scenery from the subject ([`super::still`]).
    pub still: Still,
    /// Set by a step whose match was taken for scenery: the PTS of the
    /// frame from which on the tracker, looking back, did not hold the
    /// subject. `None` after every other step.
    pub unsure_since: Option<Duration>,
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
    /// The match is uncertain: a separate peak that may be the subject
    /// came within the ambiguity margin, or no peak may be the subject.
    ambiguous: bool,
}

/// What the place of a peak says about it (module docs, "Old news").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Where the subject was last known to be: its own fit, seen again.
    Known,
    /// Elsewhere, and as good a fit on the frame the subject was last
    /// known on: what was there all along, and not the subject.
    OldNews,
    /// Elsewhere, and a fit that frame did not have: a subject that moved
    /// looks like this, and so does a look-alike that came into view.
    Fresh,
}

/// The peak of `map` the subject is taken to be at, and whether that is
/// uncertain.
///
/// The window's separate peaks (farther than `exclusion` pixels apart)
/// are judged from the strongest down, each by its `place`. Old news is
/// passed over, and the first peak that is not old news is the
/// subject's. It is uncertain
///
/// * when it is [`Place::Fresh`] and old news was passed over on the way
///   to it, or
/// * when a later peak comes within `margin` of it, unless the subject's
///   peak is [`Place::Known`] and the later one old news, or
/// * when the judging was cut short after [`MAX_CONTENDERS`] peaks.
///
/// When every peak is old news the answer is the strongest, uncertain.
/// `None` for a map without a valid placement. With every place fresh
/// this is the plain rule: the best placement, uncertain when the
/// strongest separate peak comes within `margin` of it.
pub(super) fn contend(
    map: &ScoreMap,
    exclusion: usize,
    margin: f32,
    place: impl Fn(Peak) -> Place,
) -> Option<(Peak, bool)> {
    let best = map.best()?;
    let mut judged = Vec::with_capacity(MAX_CONTENDERS);
    let mut subject: Option<(Peak, Place)> = None;
    let mut next = Some(best);
    while let Some(peak) = next {
        match subject {
            Some((s, _)) if peak.score <= s.score - margin => return Some((s, false)),
            Some((s, Place::Known)) if place(peak) != Place::OldNews => return Some((s, true)),
            Some((_, Place::Known)) => {}
            Some((s, _)) => return Some((s, true)),
            None => match place(peak) {
                Place::OldNews => {}
                Place::Fresh if !judged.is_empty() => return Some((peak, true)),
                at => subject = Some((peak, at)),
            },
        }
        judged.push(peak);
        if judged.len() == MAX_CONTENDERS {
            return Some((subject.map_or(best, |(s, _)| s), true));
        }
        next = map.next_peak(&judged, exclusion);
    }
    Some(subject.map_or((best, true), |(s, _)| (s, false)))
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
/// with the second stage when `refine` is set. `known` is the same level
/// of the frame the subject was last known on, with the centre of its box
/// there in level pixels; without it every placement is [`Place::Fresh`].
///
/// Two stages: an integer-offset search with the template at the current box
/// size finds the subject's peak and whether it is uncertain
/// ([`contend`]); then, if the peak is trusted and
/// the enlarged box fits inside the image, the image itself is resampled at
/// scales `1 - step`, `1` and `1 + step` on a 3x3 grid of centres around the
/// peak. Resampling the image (rather than resizing the template to whole
/// pixels) makes the scale steps exact even for small boxes.
fn match_on_level(
    config: &TemplateTrackerConfig,
    level: &Level,
    known: Option<(&Level, (f64, f64))>,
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
    let exclusion = (tw.min(th) / 2).max(2);
    let place = |peak: Peak| {
        let Some((then, (kx, ky))) = known else {
            return Place::Fresh;
        };
        let (x, y) = (ox + peak.dx, oy + peak.dy);
        let (cx, cy) = (x as f64 + tw as f64 / 2.0, y as f64 + th as f64 / 2.0);
        if (cx - kx).abs().max((cy - ky).abs()) <= exclusion as f64 {
            return Place::Known;
        }
        match template.ncc_at(then, x, y, config.min_visible) {
            Some(before) if before >= peak.score - config.ambiguity_margin => Place::OldNews,
            _ => Place::Fresh,
        }
    };
    let (peak, ambiguous) = contend(&map, exclusion, config.ambiguity_margin, place)?;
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
/// searching as far as `reach` says. A step that moves the box makes the
/// frame the subject's [`Reference`]. A match that would move it but shows
/// the picture the box has shown for a while, unchanged, is scenery: the
/// step coasts like an uncertain one ([`super::still`]).
pub(super) fn step(
    config: &TemplateTrackerConfig,
    track: &mut Track,
    pyramid: &Arc<Pyramid>,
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
    let index = level_for(pyramid, track.size, config.template_size as f64);
    let level = &pyramid.levels[index];
    let (lw, lh) = (level.img.width as f64, level.img.height as f64);
    let (bw, bh) = (track.size.0 * lw, track.size.1 * lh);
    // The same level of the frame the subject was last known on. A frame
    // of another size (the picture changed) says nothing about this one.
    let was = &track.reference;
    let same_size = |then: &&Level| (then.img.width, then.img.height) == (lw as usize, lh as usize);
    let known = was.pyramid.levels.get(index).filter(same_size);
    let known = known.map(|then| (then, (was.center.x * lw, was.center.y * lh)));
    let found = match_on_level(
        config,
        level,
        known,
        &track.appearance,
        (predicted.x * lw, predicted.y * lh),
        (bw, bh),
        search,
    );
    track.unsure_since = None;
    let found = found.map(|m| {
        if m.score < config.accept_score || m.ambiguous {
            return m;
        }
        let seen = Seen {
            from: track.center,
            center: Point {
                x: (m.cx / lw).clamp(0.0, 1.0),
                y: (m.cy / lh).clamp(0.0, 1.0),
            },
            score: m.score,
            pts,
            level: (lw, lh),
            width: bw,
        };
        track.unsure_since = track.still.judge(config, seen);
        Match {
            ambiguous: track.unsure_since.is_some(),
            ..m
        }
    });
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
            track.reference = Reference {
                pyramid: pyramid.clone(),
                center,
            };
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
