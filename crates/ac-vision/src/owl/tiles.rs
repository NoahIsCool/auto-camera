//! Sliced inference: the tiles of a wide frame that a detector pass also
//! looks at, magnified, and how a tile's boxes come back to the frame.
//!
//! # Theory
//!
//! The model input is a square (960 px a side for OWLv2 base) and a frame is
//! letterboxed into it whole ([`super::Letterbox`]). A 16:9 frame fills only
//! 960 x 540 of it; the other 44% is grey padding. Someone a tenth of the
//! frame high, a speaker walking on at the back of a stage, is then about
//! 54 px tall, three or four of the model's 16 px patches, and scores under
//! the thresholds: the detector finds neither distant people nor small
//! objects. Sliced inference ("Slicing Aided Hyper Inference", Akyon et al.,
//! 2022) is the usual answer and needs no retraining: besides the whole
//! frame, the model also looks at overlapping parts of it, each resized to
//! fill the input, and the results are merged ([`super::pass`]). A subject
//! is simply larger where it is looked for.
//!
//! # Layout
//!
//! The tiles of a `W x H` landscape frame are squares of side `H`: full
//! height, so each fills the square input with no padding and nothing is
//! cut at the top or bottom, and magnified `W / H` times against the
//! whole-frame view (1.78 times for 16:9, where that person is 96 px tall).
//! They are spaced evenly across the width, the first flush left and the
//! last flush right, as few as leave every neighbouring pair an overlap of
//! at least a tenth of a side ([`MIN_OVERLAP`]): two for 16:9 (they share
//! 22% of a side, an eighth of the frame's width) and for 4:3, three for
//! 21:9, four for 32:9.
//!
//! A frame is tiled when the mode is [`Tiling::Auto`] and all of these hold
//! ([`tile_count`]):
//!
//! * it is at least 1.3 times as wide as high ([`MIN_ASPECT`]); a portrait
//!   or nearly square frame fills most of the input as it is;
//! * it is at least half the input side high; a smaller frame is enlarged
//!   in the whole-frame view already, and enlarging it further shows the
//!   model nothing new;
//! * it needs at most [`MAX_TILES`] tiles, which it does up to 3.7 times as
//!   wide as high (every camera format up to 32:9). Each tile is one more
//!   inference, and the cost of a pass must stay bounded whatever frame
//!   arrives.
//!
//! Any other frame has no tiles, and a pass over it is the single
//! whole-frame inference it was before tiles existed.
//!
//! # The edge rule
//!
//! A tile cuts whatever crosses its left or right edge, and the model boxes
//! the part it sees. Half a person would come back as a subject of its own,
//! or, scoring higher than the whole person's box, suppress it. So a box
//! from a tile is dropped when it comes within [`EDGE_MARGIN`] of a side
//! (inclusive) of one of that tile's *inner* edges, those that are not the
//! frame's own ([`Tile::to_frame`]). The subject it belongs to is still
//! seen whole: always in the whole-frame view, and in the neighbouring tile
//! too when it is narrower than the overlap less two margins (19% of a side
//! for 16:9, 7% at the smallest overlap). A subject wider than that spans
//! the overlap and is left to the whole-frame view, where it is not small.
//! A box at the frame's own edge is kept, as in the whole-frame view: a
//! subject half out of the picture is half out of it in every view.
//!
//! # Cost
//!
//! A tiled pass is one inference per tile on top of the whole-frame one:
//! three for 16:9 instead of one, so it takes about three times as long.
//! Preparing a tile's input reads only the tile's pixels
//! ([`Tile::region`], [`super::preprocess_region_into`]).
//!
//! # Invariants
//!
//! * Pure integer layout: the same frame size, input side and mode always
//!   give the same tiles; no clock and no randomness.
//! * A frame has no tiles or between two and [`MAX_TILES`].
//! * Every tile is a full-height square inside the frame; the first starts
//!   at the left edge, the last ends at the right edge, and each next one
//!   starts further right.
//! * Neighbouring tiles overlap by at least [`MIN_OVERLAP`] of a side, in
//!   whole pixels, and one tile fewer could not.
//! * [`Tile::to_frame`] returns boxes inside the frame, and none that
//!   touches an inner edge of its tile.

use ac_core::Rect;
use serde::{Deserialize, Serialize};

use super::Region;
use crate::boxes::clamp_box;

/// Whether a detector pass also looks at tiles of the frame; `tiles` in a
/// studio's `[detector]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tiling {
    /// Tile every frame that gains from it (see the module docs).
    #[default]
    Auto,
    /// Never tile: one inference per pass, on the whole frame.
    Off,
}

/// The least width of a tiled frame, as `(numerator, denominator)` of its
/// height: 1.3 times.
pub const MIN_ASPECT: (u32, u32) = (13, 10);

/// The least overlap of two neighbouring tiles, as `(numerator,
/// denominator)` of a tile's side: a tenth.
pub const MIN_OVERLAP: (u32, u32) = (1, 10);

/// The most tiles a frame is cut into; a frame that would need more is not
/// tiled.
pub const MAX_TILES: u32 = 4;

/// How close to an inner edge of its tile a box may come before it counts
/// as cut by that edge, as a fraction of the tile's side: about one 16 px
/// patch of a 960 px input.
pub const EDGE_MARGIN: f64 = 0.015;

/// The number of tiles of a `width x height` frame for a model input of
/// `side` pixels a side: 0 when the frame is not tiled, otherwise the
/// fewest, from 2 to [`MAX_TILES`], whose neighbours overlap by at least
/// [`MIN_OVERLAP`]; see the module docs.
pub fn tile_count(width: u32, height: u32, side: u32, tiling: Tiling) -> u32 {
    let (w, h, s) = (u64::from(width), u64::from(height), u64::from(side));
    let (wide, high) = (u64::from(MIN_ASPECT.0), u64::from(MIN_ASPECT.1));
    if tiling == Tiling::Off || w == 0 || h == 0 || s == 0 {
        return 0;
    }
    if w * high < h * wide || 2 * h < s {
        return 0;
    }
    // With `n` tiles the widest step from one to the next is the span
    // their left edges cover, shared out over `n - 1` steps and rounded up
    // to a pixel; the overlap is what that step leaves of a side.
    let span = w - h;
    let (part, whole) = (u64::from(MIN_OVERLAP.0), u64::from(MIN_OVERLAP.1));
    (2..=MAX_TILES)
        .find(|&n| whole * span.div_ceil(u64::from(n) - 1) <= (whole - part) * h)
        .unwrap_or(0)
}

/// One tile: a full-height square of the frame, seen magnified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    /// Left edge of the tile in the frame, in pixels.
    pub x: u32,
    /// Side of the tile, in pixels: the frame's height.
    pub side: u32,
    /// Width of the frame, in pixels.
    pub frame_width: u32,
}

impl Tile {
    /// The tile's pixels in the frame.
    pub fn region(self) -> Region {
        Region {
            x: self.x,
            y: 0,
            w: self.side,
            h: self.side,
        }
    }

    /// True when the tile's left edge is not the frame's.
    pub fn inner_left(self) -> bool {
        self.x > 0
    }

    /// True when the tile's right edge is not the frame's.
    pub fn inner_right(self) -> bool {
        u64::from(self.x) + u64::from(self.side) < u64::from(self.frame_width)
    }

    /// Maps a box normalized to the tile into frame-normalized coordinates,
    /// clipped to the tile. `None` when nothing of the box lies in the tile,
    /// or when it comes within [`EDGE_MARGIN`] of an inner edge: the tile
    /// cut its subject (see "The edge rule" in the module docs).
    pub fn to_frame(self, r: Rect) -> Option<Rect> {
        let r = clamp_box(r)?;
        let cut_left = self.inner_left() && r.x <= EDGE_MARGIN;
        let cut_right = self.inner_right() && r.right() >= 1.0 - EDGE_MARGIN;
        if cut_left || cut_right {
            return None;
        }
        let width = f64::from(self.frame_width);
        let (left, scale) = (f64::from(self.x) / width, f64::from(self.side) / width);
        // Clipped once more: rounding may put the last tile's right edge a
        // hair past the frame's.
        clamp_box(Rect::new(left + r.x * scale, r.y, r.w * scale, r.h))
    }
}

/// The tiles of one frame, left to right; empty when the frame is not
/// tiled. See the module docs for the layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tiles {
    /// Width of the frame, in pixels.
    width: u32,
    /// Height of the frame, in pixels: the side of every tile.
    height: u32,
    /// Number of tiles: 0, or 2 to [`MAX_TILES`].
    count: u32,
    /// Index of the next tile to yield.
    next: u32,
}

impl Tiles {
    /// The tiles of a `width x height` frame for a model input of `side`
    /// pixels a side ([`tile_count`] of them).
    pub fn plan(width: u32, height: u32, side: u32, tiling: Tiling) -> Self {
        Self {
            width,
            height,
            count: tile_count(width, height, side, tiling),
            next: 0,
        }
    }
}

impl Iterator for Tiles {
    type Item = Tile;

    fn next(&mut self) -> Option<Tile> {
        if self.next >= self.count {
            return None;
        }
        // Evenly spaced over the span the left edges cover, rounded down
        // to a pixel: tile 0 at the left edge, the last at the right.
        let span = u64::from(self.width - self.height);
        let x = span * u64::from(self.next) / u64::from(self.count - 1);
        self.next += 1;
        Some(Tile {
            x: x as u32,
            side: self.height,
            frame_width: self.width,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = (self.count - self.next) as usize;
        (left, Some(left))
    }
}

impl ExactSizeIterator for Tiles {}

#[cfg(test)]
mod tests;
