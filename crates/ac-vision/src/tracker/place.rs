//! Which placement is the subject: what a subject remembers of where it
//! was, and what that says about the places its template fits.
//!
//! # Theory
//!
//! A small template fits more than one place. On a stage a speaker a few
//! pixels wide looks, to the correlation, like a guitar on its stand and
//! like a patch of the backdrop, and those places fit as well on every
//! frame, whether the speaker is near or not. Someone who looks like the
//! speaker and walks past fits as well as the speaker does. The fit alone
//! cannot tell them apart. What can is what the tracker has seen: each
//! subject keeps two *witness frames* on which it knows where it was
//! ([`Reference`]),
//!
//! * the **start frame**, on which whoever started the subject (the
//!   detector, through the store) said where it is, and
//! * the **remembered frame**, a frame of one to two seconds ago
//!   (`settle_s`) on which a trusted match had the box.
//!
//! Both rules of this module are one principle: *a place that shows the
//! same picture as on a witness frame holds what it held then.* "The
//! same picture" is a correlation of the two windows themselves of at
//! least `same_picture` ([`Level::same_window`]): the pixels are compared
//! with the pixels, not with the template. Where the subject was
//! elsewhere then, the place is scenery ("Old news"); where the subject
//! was there then, it is there now ("Still there").
//!
//! # Old news
//!
//! Each peak of the search window is judged by its place ([`Place`]). On
//! a witness frame that had the subject *somewhere else* (further than
//! the exclusion radius), a placement is **old news**, and never the
//! subject, when
//!
//! * it shows the same picture as on that frame: scenery, the guitar on
//!   its stand. That holds even where the box is now, so a box that got
//!   onto scenery is not confirmed there; or
//! * the template fitted it on that frame as well as it does now (within
//!   `ambiguity_margin`): something that fitted all along, though it
//!   moves or flickers.
//!
//! A placement within the exclusion radius of where the box was moved to
//! last is the subject's **known** place: a fit there is the subject's
//! own, seen again, and is believed although a look-alike fits as well or
//! better, when that one is old news. Any other placement is **fresh**: a
//! subject that moved looks like this, and so does a look-alike that came
//! into view. A fresh place is a move, and a move is judged as it was
//! before there was a memory: it has to beat every other fit in the
//! window by the margin, old news included ([`contend`]). What the
//! template fits by accident says how little a fit of that strength
//! means, so a place that only now fits as well as the guitar always did
//! is not believed either.
//!
//! Where the subject was on the remembered frame is not a known place by
//! that alone: where the subject still stands there, "Still there" says
//! so, and where it has walked on, the place it left is a place like any
//! other.
//!
//! A witness frame says nothing about the place the subject was at on
//! it: there the subject itself is what fitted.
//!
//! Why these two frames and not the last one. The first version of the
//! rule judged against the frame of the latest trusted match, one frame
//! back. Once the box was on the wrong thing (carried along by a
//! passer-by, or after a jump), that frame showed the real subject
//! standing where it stands, "fitting as well as before", and the subject
//! was passed over for good: in a review's synthetic scenes the box ended
//! on the wrong thing with a good score in 112 of 288, against 31 without
//! any rule, and on the stage clip the speaker's own place was called old
//! news on about a hundred steps in five minutes. A frame of a second or
//! two ago mostly shows the subject from before it was lost. The start
//! frame always does: it is the one frame whose place the tracker did not
//! work out by itself.
//!
//! The remembered frame follows the subject at a distance ([`settle`]).
//! After `settle_s` of trusted matches the frame in waiting becomes the
//! remembered one, and the present frame waits next. A step that is not
//! trusted moves nothing, so a frame on which the box was taken for
//! scenery or had a rival is never remembered.
//!
//! # Still there
//!
//! Where a witness frame *had* the subject, and the window there shows
//! the same picture as it did then, the subject is still there
//! ([`still_there`]). Nothing is weighed against it: whatever else fits,
//! the subject has not moved. The start frame is asked first, then the
//! remembered one, each about its own place. The match stops the subject:
//! the velocity is zero after it, so a box that was carried a few pixels
//! off comes back without the momentum of the ride.
//!
//! "Has not moved" is as exact as the correlation. A subject with little
//! detail shows the same picture a pixel or two from where it stood, so
//! one that sways or creeps is still there on most frames. The match is
//! therefore the template's best fit within [`STILL_REACH`] pixels of the
//! place, to the fraction of a pixel that the scores around it give, and
//! not the placement the witness frame had. A first version put the box
//! on that placement: a subject two pixels from it was reported there
//! with the poor fit of the wrong place, which nothing mends, because a
//! step that is not trusted moves neither the template nor the memory.
//! In 96 synthetic scenes of a lone subject swaying by half a pixel to
//! four pixels, that version was unsure on 2,227 of 34,464 frames; this
//! one is on none, where the tracker without a memory was on 18.
//!
//! The two frames are not equals. The start frame is the word of whoever
//! started the subject; the remembered frame is the tracker's own, and
//! as good as the steps that led to it. So the remembered frame is not
//! believed about a place the start frame knows for scenery (the subject
//! was somewhere else on the start frame, and the place shows what it
//! showed then): that place is judged with the others, as old news. The
//! start frame is believed whatever the remembered frame shows, which is
//! what brings a box back that rode on a double for seconds.
//!
//! This is what holds a standing subject while its double walks past.
//! Behind the subject, the double is a fresh peak that fits as well, and
//! to the whole pixel sometimes better by more than the margin. In front
//! of it, the double covers the subject and carries the box along as a
//! known place would move. Measured on twenty synthetic scenes (a
//! standing subject 6 and 9 pixels wide, a double passing at 0.15 to 2
//! pixels a frame, 2,448 frames with the double behind and as many with
//! it in front): behind, the box is on the subject on every frame, where
//! the tracker without a memory was on the double for 186 frames and
//! ended on it in one scene; in front, the box is on the double for 161
//! frames, while the subject is covered, and ends on the subject in all
//! ten scenes, against 940 frames and four scenes without a memory, and
//! 1,229 frames and three scenes with the first old-news rule.
//!
//! A place is asked about only inside the search window. A witness frame
//! could vouch for its place wherever the box has got to, and a box that
//! a passer-by carried out of the window would come back by itself. But
//! then whoever steps into the place where the subject was a second ago,
//! looking as it did, takes the box from a subject that was followed
//! rightly: the next in a file of people dressed alike, or a double that
//! walks the other way (twelve of sixteen synthetic scenes in which two
//! doubles pass each other ended on the wrong one that way). Beyond the
//! window the detector's next look decides, as it did before.
//!
//! # What it costs
//!
//! * **A loose box.** The pixels around a subject are compared too. A
//!   subject that is a small or faint part of its box (a person six
//!   pixels wide in a box two to four pixels loose on every side, on a
//!   backdrop with more contrast than the person) leaves the same picture
//!   behind when it walks off, by this measure, and the box stays where
//!   it was started. The template has the same weakness, it is mostly
//!   backdrop, and such a box was not followed before either: on a busy
//!   backdrop the tracker held the start place with and without a memory.
//!   On a backdrop that repeats (a curtain) it used to be uncertain, by
//!   accident, where it now reports a good score.
//! * **An empty place.** A box started on a patterned backdrop with
//!   nothing in it shows the same picture for ever, and is reported with
//!   a good score for as long as it does. The tracker cannot know that
//!   nothing is there: whoever started the subject has to say so (the
//!   engine stops believing a tracker whose subject the detector no
//!   longer finds).
//! * **Its double's old place.** A subject that comes to stand exactly
//!   where its double stood on the start frame shows the picture that
//!   place showed then, and is taken for scenery: the match is uncertain
//!   until the subject is started again.
//! * **After a ride.** A box that rode on a double for a second or more
//!   remembers a frame on which the subject's own place looked as it does
//!   now. The start frame then still vouches for the subject, and a second
//!   or two after the box is back the remembered frame is a good one
//!   again; where the subject's look has changed since the start, its
//!   place is old news until the detector starts it again.
//! * **Leaving the picture.** When a subject leaves over the border, what
//!   remains at its known place is judged as a fit like any other, and a
//!   backdrop that fits above `accept_score` is believed, as it was
//!   before there was a memory.
//! * **A camera that moves.** After a pan the witness frames no longer
//!   line up with the picture, and scenery is not known for what it is. A
//!   subject beside a look-alike is then uncertain, as it was before
//!   there was a memory, until it is started again: the remembered frame
//!   moves on with trusted matches only.
//! * **Swaying beside a look-alike.** A look-alike within a box width
//!   shows a little of the subject in its own window, more or less of it
//!   as the subject sways, and so is not the same picture as a second
//!   ago. It is a rival on some frames (one in sixty in synthetic scenes,
//!   uncertain and not wrong), where the first rule, which looked one
//!   frame back, took it for one on one frame in five hundred, and the
//!   tracker without a memory on one in six.
//! * **Work.** Per step, up to three window correlations for "Still
//!   there"; a subject that is still there is then scored on 49
//!   placements in place of the search window. When the contest runs,
//!   up to two correlations and two template scores on the witness
//!   frames for each peak that is judged, at most [`MAX_CONTENDERS`]. Per
//!   subject, up to three frames are held: the start frame, the
//!   remembered one and the one in waiting.
//!
//! # Invariants
//!
//! * A witness frame is a frame on which the subject's box was put by
//!   its start or by a trusted match, with the centre it had there.
//!   Nothing else becomes one, and the start frame changes only with a
//!   new start.
//! * A witness frame judges no placement within the exclusion radius of
//!   where it had the subject.
//! * "Still there" is said only of a place where a witness frame had the
//!   subject, only inside the search window of the step, and by the
//!   remembered frame only of a place that is not old news by the picture
//!   on the start frame.
//! * A frame of another size than the present one (the picture changed)
//!   says nothing: without memory every placement is fresh, which is the
//!   plain rule.
//! * Everything here is a pure function of the subject's state and the
//!   frames it holds.

use std::sync::Arc;
use std::time::Duration;

use ac_core::Point;

use super::TemplateTrackerConfig;
use super::track::{Match, Track};
use crate::ncc::{Level, Peak, Pyramid, ScoreMap, Template};

/// Most peaks of one window that are judged ([`contend`]). A window with
/// more look-alikes than this is a pattern, and no place in it is trusted.
const MAX_CONTENDERS: usize = 8;

/// How far from the placement a witness frame vouches for the subject's
/// fit is looked for, in pixels ([`still_there`]): two windows that are
/// the same picture to the correlation may be this much apart. It is
/// never more than the exclusion radius, so the fit found is the peak at
/// that placement and no other.
const STILL_REACH: usize = 2;

/// A witness frame: a frame the subject was known on, and where (module
/// docs, "Theory").
#[derive(Debug, Clone)]
pub(super) struct Reference {
    /// The pyramid of the frame: the one the subject was started on, or
    /// one a trusted match moved its box on.
    pub pyramid: Arc<Pyramid>,
    /// The box centre on that frame, normalized.
    pub center: Point,
    /// Presentation time of that frame.
    pub pts: Duration,
}

/// What the place of a peak says about it (module docs, "Old news").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Where the box was moved to last: the subject's own fit, seen again.
    Known,
    /// Elsewhere, and the same picture or as good a fit on a frame that
    /// had the subject somewhere else: what was there all along, and not
    /// the subject.
    OldNews,
    /// Elsewhere, and a fit that no such frame had: a subject that moved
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

/// What a step knows of where its subject was, in pixels of the level it
/// matches on.
#[derive(Clone, Copy)]
pub(super) struct Memory<'a> {
    /// The level, of the frame the subject was started on and of the
    /// remembered frame, each with the centre of the subject's box on it.
    then: [(&'a Level, (f64, f64)); 2],
    /// Centre of the box after the latest step that moved it.
    last: (f64, f64),
}

impl<'a> Memory<'a> {
    /// What `track` remembers on pyramid level `index`, for a step onto
    /// `level` of the present frame. `None` when a witness frame has
    /// another size there: the picture changed, and says nothing.
    pub(super) fn of(track: &'a Track, index: usize, level: &Level) -> Option<Self> {
        let (lw, lh) = (level.img.width as f64, level.img.height as f64);
        let started = level_of(&track.anchor, index, level)?;
        let remembered = level_of(&track.remembered, index, level)?;
        Some(Self {
            then: [started, remembered],
            last: (track.known.x * lw, track.known.y * lh),
        })
    }
}

/// The level `index` of `frame` with the centre of the subject's box on
/// it in level pixels, when it has the size of `level`. A frame of another
/// size (the picture changed) says nothing about this one.
fn level_of<'a>(
    frame: &'a Reference,
    index: usize,
    level: &Level,
) -> Option<(&'a Level, (f64, f64))> {
    let (w, h) = (level.img.width, level.img.height);
    let then = frame.pyramid.levels.get(index)?;
    ((then.img.width, then.img.height) == (w, h))
        .then_some((then, (frame.center.x * w as f64, frame.center.y * h as f64)))
}

/// Whether the `tw x th` window at `(x, y)` of `now` shows the picture it
/// shows on `then`.
fn same_picture(
    config: &TemplateTrackerConfig,
    (now, then): (&Level, &Level),
    at: (isize, isize),
    size: (usize, usize),
) -> bool {
    now.same_window(then, at, size, config.min_visible)
        .is_some_and(|alike| alike >= config.same_picture)
}

/// Radius, in pixels, within which two fits of a `tw x th` template are
/// one peak, and a placement is at the place a frame had the subject.
fn exclusion((tw, th): (usize, usize)) -> usize {
    (tw.min(th) / 2).max(2)
}

/// The match at the place where the subject still is, when a frame it
/// remembers says so (module docs, "Still there"): where that frame had
/// the subject, inside the window of `radius` pixels around the top-left
/// corner `(ox, oy)`, the `tw x th` window shows the picture it showed
/// then. The start frame is asked first, and the remembered frame is not
/// believed about a place the start frame knows for scenery. The match
/// is the best fit of `template` within [`STILL_REACH`] pixels of that
/// placement.
fn still_there(
    config: &TemplateTrackerConfig,
    level: &Level,
    memory: Memory,
    template: &Template,
    ((ox, oy), radius): ((isize, isize), usize),
    (tw, th): (usize, usize),
) -> Option<Match> {
    let window = radius as isize;
    let [started, remembered] = memory.then;
    let shows =
        |then: &Level, at: (isize, isize)| same_picture(config, (level, then), at, (tw, th));
    // Where a frame had the subject, when that is inside the window and
    // shows what it showed then.
    let stands = |(then, (wx, wy)): (&Level, (f64, f64))| {
        let x = (wx - tw as f64 / 2.0).round() as isize;
        let y = (wy - th as f64 / 2.0).round() as isize;
        let far = (x - ox).abs() > window || (y - oy).abs() > window;
        (!far && shows(then, (x, y))).then_some((x, y))
    };
    // Scenery by the start frame: the subject was somewhere else on it,
    // and the place shows what it showed then.
    let scenery = |(x, y): (isize, isize)| {
        let (then, (px, py)) = started;
        let (cx, cy) = (x as f64 + tw as f64 / 2.0, y as f64 + th as f64 / 2.0);
        let apart = (cx - px).abs().max((cy - py).abs()) > exclusion((tw, th)) as f64;
        apart && shows(then, (x, y))
    };
    let (x, y) = stands(started).or_else(|| stands(remembered).filter(|&at| !scenery(at)))?;
    // The best fit near that place, with the scores around it for the
    // position within the pixel.
    let reach = STILL_REACH as isize;
    let around = ScoreMap::compute(level, template, x, y, STILL_REACH + 1, config.min_visible);
    let peak = (-reach..=reach)
        .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
        .map(|(dx, dy)| Peak {
            dx,
            dy,
            score: around.get(dx, dy),
        })
        .filter(|p| p.score.is_finite())
        .max_by(|a, b| a.score.total_cmp(&b.score))?;
    let (sx, sy) = around.subpixel(peak);
    Some(Match {
        cx: (x + peak.dx) as f64 + sx + tw as f64 / 2.0,
        cy: (y + peak.dy) as f64 + sy + th as f64 / 2.0,
        scale: 1.0,
        score: peak.score,
        ambiguous: false,
        still: true,
    })
}

/// Where the subject is on `level`, to the pixel and the fraction that
/// the scores around it give: the whole-pixel stage of a match. The
/// `tw x th` template is looked for in the window of `radius` pixels
/// around the top-left corner `(ox, oy)`. With a `memory`, the subject
/// is first asked for where a witness frame had it ([`still_there`]);
/// otherwise, and without one, the window's peaks contend
/// ([`contended`]). `None` when the window has no valid placement.
pub(super) fn locate(
    config: &TemplateTrackerConfig,
    level: &Level,
    memory: Option<Memory>,
    template: &Template,
    window: ((isize, isize), usize),
    size: (usize, usize),
) -> Option<Match> {
    memory
        .and_then(|m| still_there(config, level, m, template, window, size))
        .or_else(|| contended(config, level, memory, template, window, size))
}

/// The best placement of `template` in the window of `radius` pixels
/// around the top-left corner `(ox, oy)` on `level` that may be the
/// subject, and whether it is uncertain ([`contend`]). `memory` is what
/// the subject remembers on this level; without it every placement is
/// [`Place::Fresh`].
fn contended(
    config: &TemplateTrackerConfig,
    level: &Level,
    memory: Option<Memory>,
    template: &Template,
    ((ox, oy), radius): ((isize, isize), usize),
    (tw, th): (usize, usize),
) -> Option<Match> {
    let map = ScoreMap::compute(level, template, ox, oy, radius, config.min_visible);
    let exclusion = exclusion((tw, th));
    let place = |peak: Peak| {
        let Some(m) = memory else {
            return Place::Fresh;
        };
        let (x, y) = (ox + peak.dx, oy + peak.dy);
        let (cx, cy) = (x as f64 + tw as f64 / 2.0, y as f64 + th as f64 / 2.0);
        let near = |(px, py): (f64, f64)| (cx - px).abs().max((cy - py).abs()) <= exclusion as f64;
        // A frame says something about a place the subject was not at.
        let judges = || m.then.iter().filter(|(_, was)| !near(*was));
        if judges().any(|&(then, _)| same_picture(config, (level, then), (x, y), (tw, th))) {
            return Place::OldNews;
        }
        if near(m.last) {
            return Place::Known;
        }
        let fitted = |then: &Level| {
            template
                .ncc_at(then, x, y, config.min_visible)
                .is_some_and(|before| before >= peak.score - config.ambiguity_margin)
        };
        if judges().any(|&(then, _)| fitted(then)) {
            Place::OldNews
        } else {
            Place::Fresh
        }
    };
    let (peak, ambiguous) = contend(&map, exclusion, config.ambiguity_margin, place)?;
    let (sx, sy) = map.subpixel(peak);
    Some(Match {
        cx: (ox + peak.dx) as f64 + sx + tw as f64 / 2.0,
        cy: (oy + peak.dy) as f64 + sy + th as f64 / 2.0,
        scale: 1.0,
        score: peak.score,
        ambiguous,
        still: false,
    })
}

/// Moves the memory of `track` on after a step that moved its box on
/// `pyramid` at `pts` (module docs, "Old news"): when the frame in waiting
/// has stood for `settle_s`, it becomes the remembered one, and this
/// frame waits next.
pub(super) fn settle(
    config: &TemplateTrackerConfig,
    track: &mut Track,
    pyramid: &Arc<Pyramid>,
    pts: Duration,
) {
    let stood = pts.checked_sub(track.waiting.pts);
    if stood.is_some_and(|d| d.as_secs_f64() < config.settle_s) {
        return;
    }
    let next = Reference {
        pyramid: pyramid.clone(),
        center: track.known,
        pts,
    };
    let waited = std::mem::replace(&mut track.waiting, next);
    // Time that ran backwards makes the frame in waiting a later one than
    // this: it is dropped, and the remembered frame stays.
    if stood.is_some() {
        track.remembered = waited;
    }
}
