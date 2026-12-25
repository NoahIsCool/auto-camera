//! Person-basis composition: shots cut at body lines measured in head
//! heights from the crown.
//!
//! # Why
//!
//! The fill rule ([`ShotSize::fill`]) was tuned on upper-body boxes. The
//! people-first OWL detector returns whole people
//! ([`Extent::Person`](ac_core::Extent::Person)), and on a whole person the
//! fill rule frames far too wide. For a person box half the frame high, 16:9
//! in and out:
//!
//! | Size | Fill rule frame height | Person basis frame height | Zoom needed |
//! |---|---|---|---|
//! | `Full` | 1.25, so the wide shot | 0.556 | 1.8x |
//! | `Medium` | 0.83, a long shot | 0.217 | 4.6x |
//! | `MediumClose` | 0.64 | 0.163 | 6.1x |
//! | `Close` | 0.54, a full-length shot | 0.110 | 9.1x |
//!
//! # Body proportions from the box
//!
//! There is no head detector yet, so the head is inferred from the box with
//! the artistic canon of a standing adult about [`HEADS_PER_BODY`] (7.5)
//! head heights tall (a convention the framing research marks unverified).
//! For an untruncated whole-person box `b`:
//!
//! ```text
//! crown = b.y
//! head  = b.h / 7.5
//! cut   = crown + cut_heads(size) * head
//! h     = (cut - crown) / (1 - headroom)
//! top   = crown - headroom * h
//! ```
//!
//! so the crown sits `headroom * h` below the frame top and the frame's
//! bottom edge falls on the cut line. The cut lines ([`cut_heads`]) are
//! broadcast cut points converted to head heights (estimates):
//!
//! | Size | Cut point | Head heights below the crown |
//! |---|---|---|
//! | `Close` | tops of the shoulders | 1.6 (1.5 to 1.75) |
//! | `MediumClose` | bottom of the sternum | 2.3 |
//! | `Medium` | the waist, clear of the hip joint (about 4) | 3.0 |
//! | `Full` | the feet: the whole box | 7.5 |
//!
//! The headroom is the preset's, which `Preset::new` already sets inside the
//! broadcast bands (Close 3%, MCU 6%, MS 8%, Full 10%), now measured from
//! the crown. The frame is centred horizontally on the box. Sizing and zoom
//! limits then follow the shared rules in [`mod@crate::compose`]: a shot the
//! zoom ceiling cannot reach is drawn at the ceiling, crown still at its
//! headroom, and flagged [`Composition::limited_by_zoom`].
//!
//! # Truncated boxes
//!
//! The canon holds only for a whole standing body. A box [looks
//! truncated](looks_truncated) when the frame cuts it or when it is too
//! squat in pixels for a standing body: pixel height over pixel width,
//! `b.h / (b.w * source_aspect)`, below [`MIN_STANDING_ASPECT`] (1.6, an
//! inferred threshold: seated, behind a lectern or a drum kit).
//!
//! The frame cuts a box that reaches into a band along the top or bottom
//! edge of the source:
//!
//! * the top [`TOP_MARGIN`] (1% of the height), where the crown may have
//!   left the picture;
//! * the bottom [`BOTTOM_MARGIN`] (3%), where the legs have. This band is
//!   the wider one for two reasons. A box drawn around a body the frame
//!   cuts has no feet to end on and stops short of the edge (1.5% short on
//!   the footage that showed this), and the tracker's scale steps (5% by
//!   default) move its edges further. And the legs are more than half of
//!   the body: read as whole, a person cut at the knees measures a head a
//!   quarter too small. With the standard 4x ceiling, Medium and Medium
//!   close of such a box under 0.575 of the frame high then ask for more
//!   zoom than there is, and both are drawn at the ceiling, flagged, for as
//!   long as the person stands there.
//!
//! A whole person whose feet are in the bottom band reads as cut too. Once
//! the shot remembers them, the first rule below sizes them by a head at
//! least as large as their own box shows, and by exactly that while the
//! memory is no larger; until then the second rule frames them as it frames
//! anyone the bottom of the picture cuts, looser than their sizes.
//!
//! An untruncated box is always measured on its own proportions, so Full is
//! always the whole box, crown to feet. A truncated box is sized by the
//! first of these that applies:
//!
//! 1. A head height the shot remembers from earlier untruncated boxes
//!    (below). The crown is still the box top and the scale comes from
//!
//!    ```text
//!    head = max(remembered, b.h / 7.5)
//!    ```
//!
//!    The visible part of a body is never taller than the whole body, so
//!    `b.h / 7.5` ([`visible_head`]) is a lower bound on the head. The
//!    memory keeps a lectern hiding the legs from changing the zoom; the
//!    bound keeps a person who walked toward the camera until their feet
//!    left the picture from being sized by the smaller head they had
//!    further away.
//! 2. For a box the bottom band cuts, at every size but Full, an assumed
//!    head: the box is read as showing at most crown to waist, and cut down
//!    from the crown ([`assumed`]). A person the frame cuts at the knees is
//!    never seen whole, so the first rule never applies to them.
//! 3. The fill rule: boxes the top band cuts or too squat, and the Full of
//!    a box the bottom band cuts.
//!
//! # Head memory
//!
//! [`HeadMemory`] is where a remembered head height comes from. It holds one
//! value: an average of the heads measured on untruncated boxes, each
//! weighted by the time it was seen for. The first untruncated box seeds
//! it. Each later one, seen for `dt` seconds, moves it toward the head it
//! measures by the larger of two fractions of the difference:
//!
//! ```text
//! dt / (seen + dt)            seen: seconds of untruncated boxes so far
//! 1 - 2^(-dt / half_life)     half_life: FramerConfig::head_half_life
//! ```
//!
//! The first makes a young memory the plain average of what it has seen, so
//! a first box counts for no more than any other. A memory one frame old is
//! all but replaced by the next second of untruncated boxes, upward or
//! downward (one part in 31 is left at 30 frames a second), and one a
//! second old is half replaced by the next. The second fraction takes over
//! once the memory holds as much as the half-life lets it keep
//! (`half_life / ln 2` seconds, 7.2 s by default, where the two fractions
//! meet): from then on it forgets with a long half-life
//! ([`FramerConfig::head_half_life`](crate::FramerConfig::head_half_life)),
//! which keeps a raised hand or a box spike just before the legs disappear
//! from setting the scale.
//!
//! While boxes look truncated the memory never falls (the box says nothing
//! about how tall the hidden body is) but rises toward the visible lower
//! bound with the half-life, so it does not stay stuck below what the
//! picture shows. Truncated boxes measure no head and add nothing to `seen`:
//! however long a lectern hides the legs, the memory weighs what its
//! untruncated boxes gave it.
//!
//! The memory is per shot: each shot's [`ShotFramer`](crate::ShotFramer)
//! owns one and is its only writer, and it lives and dies with the shot.
//! Shots of one subject made together see the same boxes and remember the
//! same value; a shot made later starts from the boxes it sees.
//!
//! In a slot of its own the memory keeps how many head heights the boxes
//! the bottom of the picture cuts are assumed to show
//! ([`HeadMemory::assumed_heads`], see [`assumed`]), averaged with the same
//! weights over the boxes that can be guessed. That count is a guess, so it
//! never becomes a head: it does not seed, raise or lower the remembered
//! head, and a remembered head always sizes a box before it does.
//!
//! # Why the width is not used
//!
//! A box's width looks like a second witness: shoulders are about two heads
//! wide, so a bound such as `head >= pixel width / 2.5` would keep a cut
//! body from measuring a tiny head. But a box is as wide as the pose, not
//! the shoulders: arms out, a guitar, a wide stance. The whole-person boxes
//! of this crate's and the engine's tests are 2.1 to 3.4 times as high as
//! wide in pixels, and that bound enlarges the head of five of the eight, by
//! 7% to 42%. The largest bound that changes no box passing as a standing
//! body is `MIN_STANDING_ASPECT * pixel width / HEADS_PER_BODY` (the width
//! over 4.7), which for the same reason cannot bind on such a box, cut at
//! the knees or not. On a squat one it would follow arms spread wider than
//! that: a speaker gesturing behind a lectern, whose memory holds the truth,
//! would pump the zoom. So the head is measured on the height alone.
//!
//! The one place a width is read is the guess for a squat box the bottom of
//! the picture cuts ([`assumed`]). There it is no witness of a head: it says
//! how little of a body such a box can show, it can only loosen a shot, and
//! the shot's memory averages it, so a gesture does not pump the zoom.
//!
//! # Limits
//!
//! The crown is the box top, so raised hands or a guitar headstock above the
//! head move it up and enlarge the measured head. The horizontal centre is
//! the box centre, not the torso. The memory lags a person who walks toward
//! the camera and is then hidden at once (a speaker arriving at a lectern):
//! the shot is sized from the head the memory has reached, tighter than
//! true.
//!
//! A body cut by something on the stage, or by the frame with its box
//! ending above the bottom band, still passes as whole when it is not squat,
//! and measures a head too small. One such box can make a memory, and while
//! only truncated boxes follow nothing corrects it, since they measure no
//! head; the first untruncated boxes that come do. A remembered head sizes
//! a box before the assumed one does, so a person the frame cuts, one of
//! whose boxes ended above the band, is sized by that head from then on:
//! tighter than their sizes, at the zoom ceiling when they are far away. A
//! person the frame cuts who was never seen whole is framed on an assumed
//! head, which is bounded and not right ([`assumed`], "Limits").
//!
//! All of these wait for a head source (a head detector, masks or pose).

use ac_core::{Preset, Rect, ShotSize};

use crate::compose::{Composition, compose, headroom, is_finite, place};

pub mod assumed;

/// Height of a standing adult in head heights (the artistic canon).
pub const HEADS_PER_BODY: f64 = 7.5;

/// The Medium cut line, the waist, in head heights below the crown.
pub const MEDIUM_CUT: f64 = 3.0;

/// The Medium close cut line, the bottom of the sternum, in head heights
/// below the crown.
pub const MEDIUM_CLOSE_CUT: f64 = 2.3;

/// The Close cut line, the tops of the shoulders, in head heights below the
/// crown.
pub const CLOSE_CUT: f64 = 1.6;

/// Lowest pixel height-to-width ratio of a box that can be a whole standing
/// body; squatter boxes look truncated (inferred threshold).
pub const MIN_STANDING_ASPECT: f64 = 1.6;

/// Distance from the top edge of the source, as a fraction of its height,
/// within which a box counts as cut by that edge.
pub const TOP_MARGIN: f64 = 0.01;

/// Distance from the bottom edge of the source, as a fraction of its height,
/// within which a box counts as cut by that edge: wider than [`TOP_MARGIN`],
/// see "Truncated boxes" in the module docs (an inferred width; tune on
/// footage).
pub const BOTTOM_MARGIN: f64 = 0.03;

/// The lower cut line of `size`, in head heights below the crown; see the
/// module docs. `None` for [`ShotSize::Wide`], which frames the source.
pub fn cut_heads(size: ShotSize) -> Option<f64> {
    match size {
        ShotSize::Wide => None,
        ShotSize::Full => Some(HEADS_PER_BODY),
        ShotSize::Medium => Some(MEDIUM_CUT),
        ShotSize::MediumClose => Some(MEDIUM_CLOSE_CUT),
        ShotSize::Close => Some(CLOSE_CUT),
    }
}

/// `source_aspect` (width over height) when it is a positive finite number,
/// else `1`: an invalid aspect is read as square.
fn usable_aspect(source_aspect: f64) -> f64 {
    if source_aspect.is_finite() && source_aspect > 0.0 {
        source_aspect
    } else {
        1.0
    }
}

/// True when `bbox` is too squat in pixels to be a standing body in a
/// source of `source_aspect` (width over height; `1` when invalid): its
/// pixel height is below [`MIN_STANDING_ASPECT`] times its pixel width.
/// Meaningful for finite boxes only.
fn is_squat(bbox: &Rect, source_aspect: f64) -> bool {
    bbox.h < MIN_STANDING_ASPECT * bbox.w * usable_aspect(source_aspect)
}

/// True when `bbox` cannot be a whole, standing person in a source of
/// `source_aspect` (width over height; `1` when invalid): it reaches into
/// the top or bottom band of the source, is too squat in pixels, or is empty
/// or not finite. See the module docs.
pub fn looks_truncated(bbox: &Rect, source_aspect: f64) -> bool {
    !is_finite(bbox)
        || bbox.w <= 0.0
        || bbox.h <= 0.0
        || bbox.y <= TOP_MARGIN
        || bbox.bottom() >= 1.0 - BOTTOM_MARGIN
        || is_squat(bbox, source_aspect)
}

/// The head height of the person in `bbox`, as a fraction of the source
/// height, from the body canon; `None` when the box looks truncated.
pub fn head_height(bbox: &Rect, source_aspect: f64) -> Option<f64> {
    (!looks_truncated(bbox, source_aspect)).then(|| bbox.h / HEADS_PER_BODY)
}

/// The smallest head the person in `bbox` can have, whether or not the box
/// is truncated: the visible height on the body canon, `bbox.h / 7.5`
/// (see the module docs). `None` for an empty or non-finite box.
pub fn visible_head(bbox: &Rect) -> Option<f64> {
    (is_finite(bbox) && bbox.h > 0.0).then(|| bbox.h / HEADS_PER_BODY)
}

/// The ideal crop for the person in `bbox`, whose head is `head_height`
/// high (a fraction of the source height), under `preset`; see the module
/// docs. Falls back to the fill rule when the head height or the box is not
/// usable, so the result is always finite.
pub fn compose_person(
    bbox: &Rect,
    head_height: f64,
    preset: &Preset,
    source_aspect: f64,
    output_aspect: f64,
) -> Composition {
    let usable = is_finite(bbox) && head_height.is_finite() && head_height > 0.0;
    let Some(heads) = cut_heads(preset.size).filter(|_| usable) else {
        return compose(bbox, preset, source_aspect, output_aspect);
    };
    let desired_h = heads * head_height / (1.0 - headroom(preset));
    place(
        desired_h,
        bbox.y,
        bbox.center().x,
        preset,
        source_aspect,
        output_aspect,
    )
}

/// A shot's memory of its person's head height and, kept apart, of how
/// many head heights its boxes cut by the bottom of the picture are assumed
/// to show; see the module docs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HeadMemory {
    /// The remembered head height, as a fraction of the source height.
    head: Option<f64>,
    /// Seconds of untruncated boxes behind `head`: what it weighs against
    /// the next one.
    seen: f64,
    /// The remembered assumed head count
    /// ([`assumed::assumed_visible_heads`]). A guess: it never feeds `head`.
    assumed: Option<f64>,
    /// Seconds of boxes with an assumed head count behind `assumed`.
    assumed_seen: f64,
}

impl HeadMemory {
    /// An empty memory.
    pub fn new() -> Self {
        Self::default()
    }

    /// The remembered head height, if any untruncated box was seen.
    pub fn get(&self) -> Option<f64> {
        self.head
    }

    /// The remembered number of head heights the shot's boxes cut by the
    /// bottom of the picture are assumed to show, once one that can be
    /// guessed was seen ([`assumed::assumed_visible_heads`]); always in
    /// [`assumed::MIN_ASSUMED_HEADS`]`..=`[`assumed::MAX_ASSUMED_HEADS`].
    pub fn assumed_heads(&self) -> Option<f64> {
        self.assumed
    }

    /// Folds in the head height measured on `bbox` (a person box in a source
    /// of `source_aspect`) `dt` seconds after the previous call, and returns
    /// the remembered value.
    ///
    /// The first untruncated box seeds the memory, whatever `dt`. Later ones
    /// move it by the larger of `dt / (seen + dt)` and
    /// `1 - 2^(-dt / half_life)` of the difference, where `seen` is the time
    /// untruncated boxes were seen for before this one: a plain average
    /// while the memory is young, the half-life once it is old (see "Head
    /// memory" in the module docs). A truncated box cannot seed it nor lower
    /// it and adds nothing to `seen`, but moves it by the second fraction
    /// toward the box's [`visible_head`] when that is larger. A `dt` that is
    /// not positive moves nothing and counts for nothing, and a `half_life`
    /// that is not positive follows each box at once.
    ///
    /// The assumed head count ([`Self::assumed_heads`]) is averaged the same
    /// way, in its own slot, over the boxes that have one
    /// ([`assumed::assumed_visible_heads`]): the first seeds it, each later
    /// one moves it by the larger of the two fractions, and no other box
    /// touches it. It never touches the head, nor the head it.
    pub fn observe(
        &mut self,
        bbox: &Rect,
        source_aspect: f64,
        half_life: f64,
        dt: f64,
    ) -> Option<f64> {
        let alpha = smoothing(dt, half_life);
        if let Some(count) = assumed::assumed_visible_heads(bbox, source_aspect) {
            self.assumed = Some(averaged(self.assumed, self.assumed_seen, count, dt, alpha));
            if dt > 0.0 {
                self.assumed_seen += dt;
            }
        }
        let measured = head_height(bbox, source_aspect);
        match (measured, self.head) {
            (Some(measured), _) => {
                self.head = Some(averaged(self.head, self.seen, measured, dt, alpha));
            }
            (None, Some(m)) => {
                if let Some(bound) = visible_head(bbox).filter(|b| *b > m) {
                    self.head = Some(m + alpha * (bound - m));
                }
            }
            (None, None) => {}
        }
        if measured.is_some() && dt > 0.0 {
            self.seen += dt;
        }
        self.head
    }
}

/// `average`, which holds `seen` seconds of samples, after one more
/// `sample` seen for `dt` seconds: the sample itself when there is no
/// average yet, else the average moved toward it by the larger of
/// `share(dt, seen)` and `alpha`, the half-life's fraction for `dt`
/// ([`smoothing`]). See "Head memory" in the module docs.
fn averaged(average: Option<f64>, seen: f64, sample: f64, dt: f64, alpha: f64) -> f64 {
    match average {
        None => sample,
        Some(m) => m + alpha.max(share(dt, seen)) * (sample - m),
    }
}

/// Fraction of the distance to a new value an exponential filter with
/// `half_life` covers in `dt`; always in `0..=1`. Nothing in a `dt` that is
/// not positive or with an infinite half-life, everything with a half-life
/// that is not positive.
fn smoothing(dt: f64, half_life: f64) -> f64 {
    if dt.is_nan() || dt <= 0.0 {
        0.0
    } else if half_life.is_nan() || half_life <= 0.0 {
        1.0
    } else if half_life.is_infinite() {
        0.0
    } else {
        1.0 - (-dt / half_life).exp2()
    }
}

/// The part a box seen for `dt` seconds has in the plain average of it and
/// the `seen` seconds before it; always in `0..=1`. None for a `dt` that is
/// not positive, all of it for an endless one.
fn share(dt: f64, seen: f64) -> f64 {
    if dt.is_nan() || dt <= 0.0 {
        0.0
    } else if dt.is_infinite() {
        1.0
    } else {
        dt / (seen + dt)
    }
}

#[cfg(test)]
mod tests;
