//! Areas of a source's picture that the studio ignores (spec M6).
//!
//! # Theory
//!
//! A camera that looks at a stage also sees what is not the show: the
//! audience in front of it, a screen that repeats the speaker, a photo on
//! the backdrop. A prompt cannot tell these from the stage ("a person" is
//! a person in the third row too), and each of them would take one of the
//! source's subject slots and make shots that nobody wants. So the
//! operator marks rectangles of a source's picture to ignore, and a box
//! that a detector returns inside them is dropped before anything is made
//! of it.
//!
//! "Inside" is a matter of area, not of where the middle of the box is: a
//! box is ignored when at least [`IgnoredAreas::INSIDE`] of its area is
//! covered by the rectangles taken together ([`IgnoredAreas::covered`]). A
//! face on a screen lies wholly inside the screen's rectangle and goes. A
//! speaker who stands in front of that screen is taller than it and
//! stays, though the middle of their box is on the screen; and so does
//! someone at the edge of the stage whose feet reach into the rectangle
//! over the audience.
//!
//! The cover is exact. The edges of the rectangles cut the box into a grid
//! of cells, each of which lies wholly inside or wholly outside every
//! rectangle, so the cells whose middle is in some rectangle add up to the
//! covered area, and where rectangles overlap nothing is counted twice.
//! With at most [`IgnoredAreas::MAX`] rectangles the grid has at most 17
//! columns and rows.
//!
//! # Invariants
//!
//! * There are at most [`IgnoredAreas::MAX`] rectangles, and each has
//!   finite numbers, a width and a height above zero, and a part inside
//!   the picture ([`IgnoredAreas::new`]). A part outside the picture is
//!   kept as it was written and covers nothing there is.
//! * [`IgnoredAreas::covered`] is in `0.0..=1.0`, and one more rectangle
//!   never lowers it.
//! * Without rectangles nothing is covered and nothing is ignored.
//! * A box without area, or with a number that is none, is covered by
//!   nothing and never ignored: whether such a box is a detection at all
//!   is its reader's question.
//! * Everything here is pure: no I/O and no clock.

use thiserror::Error;

use crate::geometry::Rect;

/// Why a list of rectangles is not a list of areas to ignore. `index`
/// counts from zero, as the list does; the messages count from one, as
/// the person who wrote the list does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AreaError {
    /// More rectangles than [`IgnoredAreas::MAX`].
    #[error("{given} areas, at most {max} allowed")]
    TooMany {
        /// How many were given.
        given: usize,
        /// [`IgnoredAreas::MAX`].
        max: usize,
    },
    /// One of the four numbers is infinite or no number.
    #[error("area {} has a number that is none", .index + 1)]
    NotANumber {
        /// Which rectangle.
        index: usize,
    },
    /// The width or the height is zero or less.
    #[error("area {} needs a width and a height above 0", .index + 1)]
    NoSize {
        /// Which rectangle.
        index: usize,
    },
    /// No part of the rectangle is inside the picture.
    #[error("area {} lies outside the picture (0 to 1 on both axes)", .index + 1)]
    Outside {
        /// Which rectangle.
        index: usize,
    },
}

/// The rectangles of one source's picture that the studio ignores; see
/// the module docs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct IgnoredAreas {
    /// The rectangles, as given and in that order.
    rects: Vec<Rect>,
}

impl IgnoredAreas {
    /// The most rectangles a source can have. A stage has a few things to
    /// leave out (the audience, a screen or two, a door), and the cost of
    /// [`Self::covered`] grows with the cube of their number.
    pub const MAX: usize = 8;

    /// The share of a box's area that must be covered for the box to be
    /// ignored. Under 1 because a detector's box around a face on a screen
    /// can reach a little past the rectangle drawn around the screen; well
    /// above a half because someone who stands in front of an ignored
    /// rectangle is covered by it in part (module docs).
    pub const INSIDE: f64 = 0.8;

    /// The areas made of `rects`, or why they are none (module docs,
    /// "Invariants").
    pub fn new(rects: Vec<Rect>) -> Result<Self, AreaError> {
        if rects.len() > Self::MAX {
            return Err(AreaError::TooMany {
                given: rects.len(),
                max: Self::MAX,
            });
        }
        for (index, r) in rects.iter().enumerate() {
            if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
                return Err(AreaError::NotANumber { index });
            }
            if r.w <= 0.0 || r.h <= 0.0 {
                return Err(AreaError::NoSize { index });
            }
            if r.intersection(&Rect::FULL).is_none() {
                return Err(AreaError::Outside { index });
            }
        }
        Ok(Self { rects })
    }

    /// The rectangles, as given.
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// True when there is no rectangle, so nothing is ignored.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The share of `bbox`'s area that the rectangles cover together, in
    /// `0.0..=1.0`; nothing for a box without area or with a number that
    /// is none (module docs).
    pub fn covered(&self, bbox: &Rect) -> f64 {
        let area = bbox.area();
        if self.rects.is_empty() || !area.is_finite() || area <= 0.0 {
            return 0.0;
        }
        if ![bbox.x, bbox.y].iter().all(|v| v.is_finite()) {
            return 0.0;
        }
        // The parts of the rectangles that lie on the box.
        let parts: Vec<Rect> = self
            .rects
            .iter()
            .filter_map(|r| r.intersection(bbox))
            .collect();
        let xs = cuts(bbox.x, bbox.right(), parts.iter().map(|p| (p.x, p.right())));
        let ys = cuts(
            bbox.y,
            bbox.bottom(),
            parts.iter().map(|p| (p.y, p.bottom())),
        );
        let mut covered = 0.0;
        for x in xs.windows(2) {
            for y in ys.windows(2) {
                let (mx, my) = ((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0);
                let inside = parts
                    .iter()
                    .any(|p| mx > p.x && mx < p.right() && my > p.y && my < p.bottom());
                if inside {
                    covered += (x[1] - x[0]) * (y[1] - y[0]);
                }
            }
        }
        (covered / area).clamp(0.0, 1.0)
    }

    /// True when `bbox` lies in the areas: at least [`Self::INSIDE`] of
    /// its area is covered.
    pub fn ignores(&self, bbox: &Rect) -> bool {
        self.covered(bbox) >= Self::INSIDE
    }
}

/// The places where one axis of a box from `low` to `high` is cut by the
/// `edges` of the parts that lie on it: `low`, `high` and every edge
/// between them, in rising order and each once.
fn cuts(low: f64, high: f64, edges: impl Iterator<Item = (f64, f64)>) -> Vec<f64> {
    let mut out = vec![low, high];
    for (a, b) in edges {
        out.push(a.clamp(low, high));
        out.push(b.clamp(low, high));
    }
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

#[cfg(test)]
mod tests;
