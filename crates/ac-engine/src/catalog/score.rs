//! What the catalog tells the director about a subject shot: whether the
//! picture shows the subject, and whether its camera is at rest.
//!
//! They are two numbers because they answer two questions, and the
//! director asks them at different moments (`ac_director::candidate`):
//!
//! ```text
//! quality = 0                                      the subject is not believed
//!         = clamp((shown - 1/2) / (FULL - 1/2), 0, 1)                otherwise
//!
//!   shown = 1                                    the ideal crop is within reach
//!         = area(wanted ∩ crop) / area(wanted)   otherwise
//!   wanted = box ∩ ideal crop      what the shot is meant to show of the subject
//!   reach  = the crop, grown on every side by the framer's slack
//!
//! settled = clamp(1 - max(|dx| / w, |dy| / h, |ln(w* / w)|) / SETTLE_TOLERANCE, 0, 1)
//! ```
//!
//! where `(dx, dy)` and `w*` compare the current crop with the ideal one, in
//! units of the current crop size.
//!
//! # Quality: does the picture show the subject?
//!
//! *Believed.* A subject is believed when the engine passes its tracker's
//! reports to the subject store and the store takes them
//! ([`SourceVision::is_sure`](crate::vision::SourceVision::is_sure)). That
//! is a yes or a no. How closely the tracker's template fits beyond that
//! says how much the subject looks like its picture of a moment ago, which
//! is a fact about the subject (a person who walks and turns fits less
//! closely than a guitar on its stand: 0.80 against 0.97 at the median on
//! stage footage), not about the shot. Multiplied into quality, as it once
//! was, it ranked every still thing above every person in motion.
//!
//! *Shown.* The shot is meant to show the part of the subject's box that
//! its ideal crop holds: all of the box for a loose shot, the head and
//! shoulders of a person for a close one. `shown` is the share of that part
//! that is in the picture, with one thing forgiven. A framer at rest leaves
//! its crop up to a dead zone off the ideal, by design, so a tight shot
//! resting near the edge of its dead zone cuts a sliver off its subject
//! and means to. While the ideal crop lies within the crop's reach (the
//! crop grown by the framer's slack,
//! [`ShotFramer::slack`](ac_framing::ShotFramer::slack)) the camera is
//! where its framer means it to be, or is wider than it need be, and the
//! shot shows all it is meant to: a shot at rest is worth the same
//! wherever in its dead zone it rests. Once the ideal crop is out of reach
//! the camera is travelling and its picture is measured as it is. A camera
//! that is behind someone who walks (one that carries nothing trails them
//! by the lag of its springs all the way, one that follows is behind while
//! it picks up their pace) shows them in full for as long as they are
//! inside the crop, and by the part of them that still is once they are
//! not.
//!
//! The slack is not counted as picture for a camera that travels. It was
//! once, and then a subject that is small against its crop (a person in a
//! loose shot is an eighth of the crop wide, the slack a ninth on a side)
//! could be almost wholly outside the picture and count as shown in full.
//!
//! *The ramp.* A twentieth of the wanted part outside the picture still
//! counts as all of it ([`FULL`]): boxes tremble by a percent or two, and a
//! shot that shows its subject properly should weigh the same in the
//! director's turns whichever way its box trembles. Half of it outside
//! counts as none ([`HALF`]): half a person is not a shot of that person.
//! In between quality falls in a straight line. The director counts a
//! subject shot as good a picture as a wide from quality 0.75, which is
//! five sixths shown, and does not use one under 0.3, a little under two
//! thirds shown.
//!
//! # Settledness: is the camera at rest?
//!
//! 1 on target, falling with the framing error to 0 at
//! [`SETTLE_TOLERANCE`] crop sizes. It times takes, the operator's
//! ([`crate::settle`]) and the director's, and is in no score: a camera
//! that is travelling says when to cut, not what to show.
//!
//! # Invariants
//!
//! * Both numbers are in `0..=1` for every input, finite or not; nothing
//!   here returns NaN.
//! * Quality is exactly 1 when all of the wanted part lies within the
//!   crop and when the ideal crop lies within reach, and exactly 0 when
//!   the subject is not believed, when the box and the ideal crop do not
//!   overlap, and when the ideal crop is out of reach and half or less of
//!   the wanted part is in the picture.
//! * Quality never falls as the slack grows, and never rises as a crop
//!   that was on its ideal moves away from it in a straight line.

use ac_core::Rect;
use ac_framing::Composition;

/// Framing error, in crop sizes, at which a shot counts as fully unsettled.
pub const SETTLE_TOLERANCE: f64 = 0.25;

/// The share of the wanted part within reach from which a shot shows all of
/// its subject; see "The ramp" in the module docs.
pub const FULL: f64 = 0.95;

/// The share of the wanted part within reach at or below which a shot shows
/// none of its subject; see "The ramp" in the module docs.
pub const HALF: f64 = 0.5;

/// How close `current` is to `target`; see the module docs.
pub fn settledness(
    current: Composition,
    target: Composition,
    source_aspect: f64,
    output_aspect: f64,
) -> f64 {
    let w = current.width.max(1e-9);
    let h = w * source_aspect / output_aspect;
    let dx = (target.center.x - current.center.x).abs() / w;
    let dy = (target.center.y - current.center.y).abs() / h.max(1e-9);
    let dz = (target.width.max(1e-9) / w).ln().abs();
    let err = dx.max(dy).max(dz);
    if err.is_finite() {
        (1.0 - err / SETTLE_TOLERANCE).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `crop` grown by `slack` of its width to the left and to the right, and
/// of its height above and below: what the shot shows, give or take what
/// its framer gives or takes at rest. A slack that is negative or no finite
/// number counts as none.
fn reach(crop: &Rect, slack: (f64, f64)) -> Rect {
    let some = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let (dx, dy) = (crop.w * some(slack.0), crop.h * some(slack.1));
    Rect::new(
        crop.x - dx,
        crop.y - dy,
        crop.w + 2.0 * dx,
        crop.h + 2.0 * dy,
    )
}

/// True when every number of `r` is finite.
fn finite(r: &Rect) -> bool {
    [r.x, r.y, r.w, r.h].into_iter().all(f64::is_finite)
}

/// The share, in `0..=1`, of what a shot is meant to show of its subject
/// (the part of `bbox` inside the `ideal` crop) that `crop` shows: all of
/// it while `ideal` lies within the reach of `crop`, and otherwise the part
/// inside `crop` itself; see the module docs. Zero when the shot is meant
/// to show nothing of the box, or when a number of a rectangle is not
/// finite.
pub fn shown(bbox: &Rect, ideal: &Rect, crop: &Rect, slack: (f64, f64)) -> f64 {
    if !(finite(bbox) && finite(ideal) && finite(crop)) {
        return 0.0;
    }
    let Some(wanted) = bbox.intersection(ideal) else {
        return 0.0;
    };
    let area = wanted.area();
    if !(area.is_finite() && area > 0.0) {
        return 0.0;
    }
    if crop.contains_rect(&wanted) || reach(crop, slack).contains_rect(ideal) {
        return 1.0;
    }
    let within = wanted.intersection(crop).map_or(0.0, |r| r.area());
    let share = within / area;
    if share.is_finite() {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The director's quality of a tracking subject shot that shows `shown` of
/// its subject, `sure` being whether the subject is believed; see the
/// module docs.
pub fn quality(sure: bool, shown: f64) -> f32 {
    if !sure || shown.is_nan() {
        return 0.0;
    }
    ((shown - HALF) / (FULL - HALF)).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests;
