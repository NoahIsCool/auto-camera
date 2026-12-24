//! The assumed head of a person the bottom of the picture cuts.
//!
//! # Why
//!
//! [`super`] measures a head on whole standing bodies only and remembers it
//! for the boxes that are not. A person the frame cuts at the knees or the
//! waist never shows a whole body, so their shot has nothing to measure and
//! nothing to remember, and every size fell back to the fill rule, which
//! frames the whole visible body. On a speaker cut at about the knees, a
//! box 0.35 of the frame high, 16:9 in and out:
//!
//! | Size | Fill rule: frame height, crown | Assumed head: frame height, crown |
//! |---|---|---|
//! | `Close` | 0.38, 8% down | 0.25 (the 4x ceiling, flagged), 3% down |
//! | `MediumClose` | 0.45, 22% down | 0.285, 6% down |
//! | `Medium` | 0.58, 40% down | 0.38, 8% down |
//!
//! The fill rule's frames are taller than the picture has room for below
//! the crown, so they are moved up and the head sinks toward the middle.
//!
//! # The rule
//!
//! A person box that reaches into the bottom band of the source
//! ([`cut_by_bottom`]: the bottom [`BOTTOM_MARGIN`], the same band that
//! makes a box [look truncated](super::looks_truncated)) is read as showing
//! `V` head heights from the crown down, and cut from the crown on the head
//! that follows:
//!
//! ```text
//! V    = 3.0                                     tall enough to stand
//!      = clamp(pixel_aspect * 1.875, 1.6, 3.0)   squat
//! head = b.h / V
//! h    = min(cut_heads(size) * head, b.h) / (1 - headroom)
//! ```
//!
//! with `pixel_aspect = b.h / (b.w * source_aspect)`, the box's height over
//! its width in pixels.
//!
//! * **Tall enough to stand** (pixel aspect at least
//!   [`MIN_STANDING_ASPECT`]): one fixed assumption. A person the bottom of
//!   the picture cuts shows at least crown to waist, so the head is at most
//!   `b.h / 3` ([`MAX_ASSUMED_HEADS`], the Medium cut line). That is the
//!   largest head the assumption allows: when more of the body shows (a
//!   knee-up shot shows about 5.6 head heights) the true head is smaller
//!   and the shots come out looser than their sizes, never tighter. The
//!   width plays no part, so arms held out do not move the zoom.
//! * **Squat**: fewer head heights show, in proportion to the pixel aspect,
//!   down to head and shoulders ([`MIN_ASSUMED_HEADS`], the Close cut line,
//!   so the Close cut is always inside the box). [`SHOULDER_HEADS`] is
//!   `3.0 / MIN_STANDING_ASPECT` only so that `V` reaches 3.0 exactly at the
//!   squat threshold: a box that gestures take across the threshold changes
//!   its count continuously, not by a jump from one rule to another. Here
//!   the count does follow the width, on the safe side (a wider box reads
//!   as fewer heads, a larger head and a looser shot), and the shot's
//!   memory averages it (below).
//! * **Never below the box.** `min(.., b.h)` keeps every frame from asking
//!   for picture below the box, which ends at the bottom of the source. The
//!   crown therefore keeps the preset's headroom; with `V` below 3 the
//!   Medium cut would fall below the picture and the frame would be moved
//!   up, as the fill rule's frames were.
//! * **Full keeps the fill rule.** Its cut line, the feet, is outside the
//!   picture, and nothing says how far.
//!
//! # Which boxes are guessed
//!
//! A box has a count of its own ([`assumed_visible_heads`]) when the bottom
//! band cuts it, its crown is in the picture (clear of the top band, where
//! [`TOP_MARGIN`] reads the crown as gone) and it is clear of both side
//! edges ([`SIDE_MARGIN`]: a box a side edge cuts is narrower than the
//! body, and would read as more head heights than it shows).
//!
//! A shot's [`HeadMemory`](super::HeadMemory) averages the counts of those
//! boxes, weighted by the time each was seen for, exactly as it averages
//! measured heads: plainly while it is young, so a first box counts for no
//! more than any other, and with the head half-life once it is old, so a
//! speaker who holds their arms out for a second neither pumps the zoom nor
//! flips the "(limited)" mark. The stored count then frames *every* box of
//! the shot that the bottom band cuts ([`framing_heads`]): also one at a
//! side edge, and one whose top is in the top band (the box top is taken
//! for the crown, and the frame is moved inside the picture). A speaker
//! pacing to the edge of the picture, or a crown bobbing at the top of a
//! tight camera, keeps one rule. A box that cannot be guessed, in a shot
//! that holds no count, keeps the fill rule.
//!
//! # Order
//!
//! The assumed head is the last resort before the fill rule
//! ([`compose_subject`](crate::compose_subject)): an untruncated box is
//! measured on its own proportions, and a truncated one is sized by the
//! shot's remembered head when there is one, so a lectern, and a whole
//! person whose feet reach into the band, are framed as before. The count
//! is a guess and never becomes a head: the memory keeps it in a slot of
//! its own.
//!
//! # Invariants
//!
//! * [`assumed_visible_heads`] is in
//!   [`MIN_ASSUMED_HEADS`]`..=`[`MAX_ASSUMED_HEADS`], exactly the maximum
//!   for a box that is not squat, and never grows as a box widens.
//! * The assumed head `b.h / V` is never below the head the box itself
//!   shows ([`visible_head`](super::visible_head), `b.h / 7.5`).
//! * [`compose_assumed`] never asks for picture below the box, never
//!   composes Full or the wide, and returns a finite crop for every input.
//!
//! # Limits
//!
//! The assumed head is bounded, not right. A chest-up box seen in profile
//! is narrow enough to pass as tall enough to stand, so its Close is cut
//! near the neck, tighter than its size. A whole body whose feet are in the
//! bottom band, not yet seen above it, reads as crown to waist: its Close
//! is cut near the hip and its Full falls to the fill rule. A person the
//! bottom cuts at mid-distance (a box about 0.25 of the frame high) needs
//! more than the 4x ceiling for both Close and Medium close, which are then
//! drawn at the ceiling and look alike. For a squat box Medium close and
//! Medium both end at the box, and differ by their headroom only.
//!
//! The count is as young as the shot. A speaker who spreads their arms in
//! a shot's first seconds, while the count is a plain average, eases their
//! Medium close out once, by under a tenth; after that the dead zone of the
//! zoom holds the shot still. A shot made while its person stands at a side
//! edge, or with their crown in the top band, starts on the fill rule and
//! moves to the assumed head with the first box that can be guessed.
//!
//! A remembered head comes first, right or not: one box that ends above
//! the bottom band passes as a whole body, and the head it leaves sizes
//! the cut boxes that follow ([`super`], "Limits").
//!
//! The constants are inferred, not measured on footage; ADR 0003 lists them
//! for approval. All of this waits for a head source.

use ac_core::{Preset, Rect, ShotSize};

use super::{
    BOTTOM_MARGIN, CLOSE_CUT, MEDIUM_CUT, MIN_STANDING_ASPECT, TOP_MARGIN, cut_heads, is_squat,
    usable_aspect,
};
use crate::compose::{Composition, compose, headroom, is_finite, place};

/// Fewest head heights a box the bottom of the picture cuts is assumed to
/// show: head and shoulders, the Close cut line, so the Close never asks for
/// picture below the box; see the module docs.
pub const MIN_ASSUMED_HEADS: f64 = CLOSE_CUT;

/// Most head heights a box the bottom of the picture cuts is assumed to
/// show: crown to waist, the Medium cut line, so the head is never read
/// smaller than `b.h / 3`; see the module docs (inferred).
pub const MAX_ASSUMED_HEADS: f64 = MEDIUM_CUT;

/// Width of a squat box the bottom of the picture cuts, in head heights:
/// the value at which the assumed head count reaches [`MAX_ASSUMED_HEADS`]
/// exactly at [`MIN_STANDING_ASPECT`] (1.875, about the shoulders of an
/// adult seen from the front; inferred). It keeps the count continuous
/// across the squat threshold; it is not a width measurement.
pub const SHOULDER_HEADS: f64 = MAX_ASSUMED_HEADS / MIN_STANDING_ASPECT;

/// Distance from a side edge of the source, as a fraction of its width,
/// within which a box counts as cut by that edge: its width is then not the
/// body's, and it has no assumed head count of its own.
pub const SIDE_MARGIN: f64 = 0.01;

/// True when `bbox` is finite, not empty and reaches into the bottom band
/// of the source ([`BOTTOM_MARGIN`]): the frame cuts the person's legs, or
/// their feet are in the band. See the module docs.
pub fn cut_by_bottom(bbox: &Rect) -> bool {
    is_finite(bbox) && bbox.w > 0.0 && bbox.h > 0.0 && bbox.bottom() >= 1.0 - BOTTOM_MARGIN
}

/// True when `bbox` reaches into the left or right [`SIDE_MARGIN`] of the
/// source.
fn cut_by_a_side(bbox: &Rect) -> bool {
    bbox.x <= SIDE_MARGIN || bbox.right() >= 1.0 - SIDE_MARGIN
}

/// True when `heads` can be used as an assumed head count: finite and
/// positive.
fn usable_heads(heads: f64) -> bool {
    heads.is_finite() && heads > 0.0
}

/// How many head heights from the crown down the person box `bbox` is
/// assumed to show in a source of `source_aspect` (width over height; `1`
/// when invalid): [`MAX_ASSUMED_HEADS`] for a box tall enough in pixels to
/// be a standing body, `clamp(pixel_aspect * SHOULDER_HEADS, 1.6, 3.0)` for
/// a squat one; see the module docs.
///
/// `None` unless the bottom band cuts the box ([`cut_by_bottom`]), its
/// crown is in the picture (clear of [`TOP_MARGIN`]) and it is clear of
/// both side edges ([`SIDE_MARGIN`]). Only such boxes seed or move a shot's
/// stored count ([`HeadMemory::assumed_heads`](super::HeadMemory::assumed_heads)).
pub fn assumed_visible_heads(bbox: &Rect, source_aspect: f64) -> Option<f64> {
    let guessed = cut_by_bottom(bbox) && bbox.y > TOP_MARGIN && !cut_by_a_side(bbox);
    guessed.then(|| {
        if !is_squat(bbox, source_aspect) {
            return MAX_ASSUMED_HEADS;
        }
        let pixel_aspect = bbox.h / (bbox.w * usable_aspect(source_aspect));
        (pixel_aspect * SHOULDER_HEADS).clamp(MIN_ASSUMED_HEADS, MAX_ASSUMED_HEADS)
    })
}

/// The head count the person box `bbox` is framed on when nothing was
/// measured or remembered for it: for a box the bottom band cuts
/// ([`cut_by_bottom`]), the shot's `stored` count
/// ([`HeadMemory::assumed_heads`](super::HeadMemory::assumed_heads)) when it
/// is a positive finite number, else the box's own
/// ([`assumed_visible_heads`]); `None` for any other box, and for one that
/// cannot be guessed in a shot that holds no count. See the module docs.
pub fn framing_heads(bbox: &Rect, stored: Option<f64>, source_aspect: f64) -> Option<f64> {
    if !cut_by_bottom(bbox) {
        return None;
    }
    stored
        .filter(|heads| usable_heads(*heads))
        .or_else(|| assumed_visible_heads(bbox, source_aspect))
}

/// The ideal crop for the person in `bbox`, a box the bottom of the source
/// cuts that is assumed to show `visible_heads` head heights from the crown
/// down (clamped into [`MIN_ASSUMED_HEADS`]`..=`[`MAX_ASSUMED_HEADS`]),
/// under `preset`: cut on the head `bbox.h / visible_heads`, never asking
/// for picture below the box; see the module docs. Full, the wide, an
/// unusable box and an unusable count fall back to the fill rule, so the
/// result is always finite.
pub fn compose_assumed(
    bbox: &Rect,
    visible_heads: f64,
    preset: &Preset,
    source_aspect: f64,
    output_aspect: f64,
) -> Composition {
    let usable = is_finite(bbox) && bbox.h > 0.0 && usable_heads(visible_heads);
    let cut = cut_heads(preset.size).filter(|_| usable && preset.size != ShotSize::Full);
    let Some(heads) = cut else {
        return compose(bbox, preset, source_aspect, output_aspect);
    };
    let assumed = visible_heads.clamp(MIN_ASSUMED_HEADS, MAX_ASSUMED_HEADS);
    let desired_h = (heads / assumed).min(1.0) * bbox.h / (1.0 - headroom(preset));
    place(
        desired_h,
        bbox.y,
        bbox.center().x,
        preset,
        source_aspect,
        output_aspect,
    )
}
