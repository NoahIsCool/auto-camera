//! One detector pass over a frame: the whole frame and, when the frame is
//! tiled, each of its tiles, merged into one set of detections.
//!
//! # Theory
//!
//! A pass looks at one or more *views* of the frame ([`View`]): always the
//! whole frame, letterboxed, and then each tile the frame has
//! ([`super::tiles`]), magnified to fill the input. For every view it builds
//! the model input ([`super::preprocess_region_into`]), asks the model for
//! its raw outputs through `infer`, and collects the candidates that reach
//! their query's threshold, their boxes mapped into the frame
//! ([`super::candidates`]); a tile's boxes that its edges cut are dropped on
//! the way ([`Tile::to_frame`]). Every view is asked the same queries at the
//! same thresholds.
//!
//! The candidates of all views and all queries then go through class-aware
//! NMS once ([`crate::boxes::nms`]). A subject seen in two views gives two
//! nearly equal boxes of one query, so it comes out as one detection, the
//! higher-scored of the two; on equal scores the whole-frame view, which is
//! looked at first, wins. Merging comes before anything else that reads the
//! detections: the people-first matcher ([`crate::matching`]) pairs people
//! with the objects they hold, and must see a person found in one view
//! together with a guitar found only in another.
//!
//! The model is not known here. `infer` is the one seam: the ONNX detector
//! passes its session, the tests a stand-in, so a whole pass (which views,
//! what each is shown, the mapping back, the edge rule, the merge) is tested
//! without model weights.
//!
//! # Cost
//!
//! One inference per view: `n + 1` for a frame of `n` tiles (three for
//! 16:9), against one without tiles. Nothing else grows with the views. The
//! text side of the model is the caller's, prepared once per pass and fed
//! to every view. The model input and the raw outputs live in one
//! [`Scratch`], reused by every view of every pass.
//!
//! # Invariants
//!
//! * `infer` runs once per view, the whole frame first and then the tiles
//!   from left to right, each time on the input of exactly that view.
//! * A frame without tiles is looked at once, and the result is
//!   [`super::decode`] of that one inference: the same detections, bit for
//!   bit, as before tiles existed.
//! * Every box returned is inside the frame, and a query has at most
//!   `max_per_query` detections.
//! * A view that fails fails the pass: the detections of the views before
//!   it are not returned as if they were the whole result.
//! * Deterministic: no clock and no randomness, and the views are looked
//!   at one after the other.

use ac_core::Rect;
use ac_media::VideoFrame;

use super::tiles::{Tile, Tiles, Tiling};
use super::{DecodeParams, OwlOutputs, Region, candidates, preprocess_region_into};
use crate::api::{Detection, PromptQuery};
use crate::boxes::nms;
use crate::error::VisionError;

/// What one inference of a pass is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The whole frame, letterboxed into the input.
    Whole,
    /// One tile of the frame, filling the input.
    Tile(Tile),
}

impl View {
    /// The pixels of `frame` the view shows.
    fn region(self, frame: &VideoFrame) -> Region {
        match self {
            View::Whole => Region::whole(frame),
            View::Tile(tile) => tile.region(),
        }
    }

    /// Maps a box normalized to the view's region into frame-normalized
    /// coordinates; `None` for a tile's box that the tile cut
    /// ([`Tile::to_frame`]).
    fn to_frame(self, r: Rect) -> Option<Rect> {
        match self {
            View::Whole => Some(r),
            View::Tile(tile) => tile.to_frame(r),
        }
    }
}

/// The views of a pass over a `width x height` frame for a model input of
/// `side` pixels a side, in the order they are looked at: the whole frame,
/// then the frame's tiles from left to right ([`Tiles::plan`]).
pub fn views(width: u32, height: u32, side: u32, tiling: Tiling) -> impl Iterator<Item = View> {
    std::iter::once(View::Whole).chain(Tiles::plan(width, height, side, tiling).map(View::Tile))
}

/// The model's raw outputs for one view, for as many queries as the pass
/// asks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawOutputs {
    /// Logits, `[patches, queries]` row-major.
    pub logits: Vec<f32>,
    /// Boxes, `[patches, 4]` as `(cx, cy, w, h)` normalized to the input
    /// square.
    pub boxes: Vec<f32>,
    /// Number of image patches, each with one box.
    pub patches: usize,
}

impl RawOutputs {
    /// Empties the outputs, keeping their buffers.
    fn clear(&mut self) {
        self.logits.clear();
        self.boxes.clear();
        self.patches = 0;
    }
}

/// The buffers a detector keeps from pass to pass, so that no view
/// allocates its model input or its raw outputs anew.
#[derive(Debug, Clone, Default)]
pub struct Scratch {
    /// The normalized `[3, side, side]` input of the view being looked at.
    pixels: Vec<f32>,
    /// The model's raw outputs for that view.
    raw: RawOutputs,
}

/// Runs one pass over `frame` for `queries` and returns the merged
/// detections in frame coordinates, best first; see the module docs.
///
/// `side` is the side of the square model input and `tiling` whether the
/// frame may be tiled. `infer` runs the model once: it is given a view's
/// normalized `[3, side, side]` input and writes the raw outputs for
/// `queries.len()` queries into the buffers it is handed, which are empty
/// but keep their capacity. `queries[q]` names column `q` of the logits and
/// `params.thresholds[q]` is its threshold. Fails when the input cannot be
/// built, when `infer` fails, or when a view's outputs do not have the
/// stated shape.
pub fn run<F>(
    frame: &VideoFrame,
    side: u32,
    tiling: Tiling,
    queries: &[PromptQuery],
    params: &DecodeParams,
    scratch: &mut Scratch,
    mut infer: F,
) -> Result<Vec<Detection>, VisionError>
where
    F: FnMut(&[f32], &mut RawOutputs) -> Result<(), VisionError>,
{
    let mut found = Vec::new();
    for view in views(frame.width, frame.height, side, tiling) {
        let region = view.region(frame);
        let letterbox = preprocess_region_into(frame, region, side, &mut scratch.pixels)?;
        // Emptied first, so a model that wrote nothing found nothing,
        // rather than the last view's boxes again.
        scratch.raw.clear();
        infer(&scratch.pixels, &mut scratch.raw)?;
        let outputs = OwlOutputs {
            logits: &scratch.raw.logits,
            boxes: &scratch.raw.boxes,
            num_boxes: scratch.raw.patches,
            num_queries: queries.len(),
        };
        let place = |r| letterbox.to_source(r).and_then(|r| view.to_frame(r));
        candidates(&outputs, queries, &params.thresholds, place, &mut found)?;
    }
    Ok(nms(found, params.nms_iou, params.max_per_query))
}

#[cfg(test)]
mod tests;
