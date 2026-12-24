//! OWL-ViT / OWLv2 pre- and post-processing, independent of the model runtime.
//!
//! OWLv2 ("Scaling Open-Vocabulary Object Detection", Minderer et al.) scores
//! every image patch against every text query. Its exported graph takes a
//! square image and padded token ids and returns, per patch, one logit per
//! query and one box.
//!
//! # Preprocessing
//!
//! OWLv2 was trained on images padded to a square at the bottom and right with
//! grey (`0.5` before normalization), then resized to the input side (960 for
//! the base model, 1008 for the large one). [`preprocess`] does the same in the
//! cheaper order: it resizes the frame so its longer side fills the input
//! (tent filter, anti-aliased when shrinking), places it at the top-left and
//! fills the rest with grey. Values are normalized with the CLIP mean and
//! standard deviation and laid out channel-planar (`[3, side, side]`). The
//! aspect ratio is preserved; nothing is stretched.
//!
//! An input need not show the whole frame. [`preprocess_region_into`] builds
//! it from any pixel rectangle of the frame (a [`Region`]) the same way,
//! reading that rectangle's pixels where they lie, so no part of the frame
//! is copied first. A square region fills the input with no padding: that is
//! how a pass looks at a magnified tile of a wide frame ([`tiles`]).
//!
//! # Postprocessing
//!
//! [`candidates`] applies a sigmoid to each logit, keeps the (patch, query)
//! pairs that reach that query's threshold, and places each kept patch's
//! `(cx, cy, w, h)` box, which the model gives in input-square coordinates, in
//! the frame through a mapping of the caller's, which may also drop it.
//! [`decode`] does that for an input that shows the whole frame (the mapping
//! undoes the padding via [`Letterbox`] and clips the box to the frame) and
//! finishes with class-aware NMS. One patch may therefore yield detections for
//! several queries ("person" and "person's upper body"), which the subject
//! store can alias.
//!
//! A detector pass may look at several inputs of one frame, the whole frame
//! and its tiles, and suppress once over the candidates of all of them; see
//! [`pass`].
//!
//! # Text
//!
//! The CLIP tokenizer produces `[BOS, tokens…, EOS]`. OWL models expect 16
//! positions per query: [`pack_tokens`] truncates (keeping EOS last) and pads
//! with the pad id, building the attention mask alongside. The text tower pools
//! at the arg-max token id, which is EOS, so the pad id must be smaller than
//! EOS (OWL's own tokenizer pads with `!`, id 0).

use ac_core::{Extent, Rect};
use ac_media::VideoFrame;

use crate::api::{Detection, PromptQuery};
use crate::boxes::{clamp_box, cxcywh_to_rect, nms};
use crate::error::VisionError;
use crate::image::{Kernel, resize_rows};

pub mod pass;
pub mod tiles;

/// CLIP image mean per RGB channel, used by OWL-ViT and OWLv2.
pub const CLIP_MEAN: [f32; 3] = [0.481_454_66, 0.457_827_5, 0.408_210_73];
/// CLIP image standard deviation per RGB channel.
pub const CLIP_STD: [f32; 3] = [0.268_629_54, 0.261_302_6, 0.275_777_1];
/// Grey used for padding, before normalization.
pub const PAD_VALUE: f32 = 0.5;
/// Token positions per query in OWL text towers.
pub const OWL_MAX_TOKENS: usize = 16;

/// A pixel rectangle of a frame: the part of it that one model input shows.
///
/// The whole frame for the usual view ([`Region::whole`]), a square tile for
/// a magnified one ([`tiles::Tile::region`]). Boxes decoded from an input are
/// normalized to its region until they are mapped back to the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// Left edge, in pixels.
    pub x: u32,
    /// Top edge, in pixels.
    pub y: u32,
    /// Width, in pixels.
    pub w: u32,
    /// Height, in pixels.
    pub h: u32,
}

impl Region {
    /// The whole of `frame`.
    pub fn whole(frame: &VideoFrame) -> Self {
        Self {
            x: 0,
            y: 0,
            w: frame.width,
            h: frame.height,
        }
    }

    /// True when the region is not empty and lies inside a
    /// `width x height` frame.
    fn fits(&self, width: u32, height: u32) -> bool {
        self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some_and(|r| r <= width)
            && self.y.checked_add(self.h).is_some_and(|b| b <= height)
    }
}

/// Placement of a frame, or of a region of one, in the square model input.
///
/// The region occupies the top-left `content_w x content_h` pixels of a
/// `side x side` input; the rest is padding. A square region has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Letterbox {
    /// Side of the square input, in pixels.
    pub side: u32,
    /// Width of the resized region inside the input.
    pub content_w: u32,
    /// Height of the resized region inside the input.
    pub content_h: u32,
}

impl Letterbox {
    /// Fits a `src_w x src_h` frame or region into a `side x side` input.
    pub fn new(src_w: u32, src_h: u32, side: u32) -> Result<Self, VisionError> {
        if src_w == 0 || src_h == 0 || side == 0 {
            return Err(VisionError::InvalidConfig(format!(
                "cannot letterbox {src_w}x{src_h} into {side}x{side}"
            )));
        }
        let scale = side as f64 / src_w.max(src_h) as f64;
        let fit = |v: u32| ((v as f64 * scale).round() as u32).clamp(1, side);
        Ok(Self {
            side,
            content_w: fit(src_w),
            content_h: fit(src_h),
        })
    }

    /// Maps a box normalized to the input square into coordinates
    /// normalized to what the input shows (source-normalized, for the whole
    /// frame), clipped to it. `None` when it lies in the padding.
    pub fn to_source(&self, r: Rect) -> Option<Rect> {
        let sx = self.side as f64 / self.content_w as f64;
        let sy = self.side as f64 / self.content_h as f64;
        clamp_box(Rect::new(r.x * sx, r.y * sy, r.w * sx, r.h * sy))
    }
}

/// Builds the normalized `[3, side, side]` input for `region` of `frame`
/// into `out`: the region resized so that its longer side fills the input,
/// at the top-left, the rest grey.
///
/// The region's pixels are read where they lie in the frame, so a tile of a
/// 4K frame costs its own pixels and no copy of the frame. Fails when the
/// region is empty or not inside the frame.
pub fn preprocess_region_into(
    frame: &VideoFrame,
    region: Region,
    side: u32,
    out: &mut Vec<f32>,
) -> Result<Letterbox, VisionError> {
    if !region.fits(frame.width, frame.height) {
        return Err(VisionError::InvalidConfig(format!(
            "region {region:?} is not inside the {}x{} frame",
            frame.width, frame.height
        )));
    }
    let lb = Letterbox::new(region.w, region.h, side)?;
    // Bytes per frame row, and the region's first byte within its first row.
    let (stride, left) = (frame.width as usize * 4, region.x as usize * 4);
    let (top, sw, sh) = (region.y as usize, region.w as usize, region.h as usize);
    let (cw, ch, s) = (lb.content_w as usize, lb.content_h as usize, side as usize);
    out.clear();
    out.resize(3 * s * s, 0.0);
    for c in 0..3 {
        let (mean, std) = (CLIP_MEAN[c], CLIP_STD[c]);
        let plane = resize_rows(sw, sh, cw, ch, Kernel::Triangle, |y, row| {
            let start = (top + y) * stride + left;
            let src = &frame.data[start..start + sw * 4];
            for (v, p) in row.iter_mut().zip(src.chunks_exact(4)) {
                *v = p[c] as f32 / 255.0;
            }
        });
        let dst = &mut out[c * s * s..(c + 1) * s * s];
        dst.fill((PAD_VALUE - mean) / std);
        for (y, row) in plane.chunks_exact(cw).enumerate() {
            for (d, &v) in dst[y * s..y * s + cw].iter_mut().zip(row) {
                *d = (v - mean) / std;
            }
        }
    }
    Ok(lb)
}

/// Builds the normalized `[3, side, side]` input for the whole of `frame`
/// into `out` ([`preprocess_region_into`] on [`Region::whole`]).
pub fn preprocess_into(
    frame: &VideoFrame,
    side: u32,
    out: &mut Vec<f32>,
) -> Result<Letterbox, VisionError> {
    preprocess_region_into(frame, Region::whole(frame), side, out)
}

/// Allocating form of [`preprocess_into`].
pub fn preprocess(frame: &VideoFrame, side: u32) -> Result<(Vec<f32>, Letterbox), VisionError> {
    let mut out = Vec::new();
    let lb = preprocess_into(frame, side, &mut out)?;
    Ok((out, lb))
}

/// Logistic function.
pub fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Raw model outputs for one image.
#[derive(Debug, Clone, Copy)]
pub struct OwlOutputs<'a> {
    /// Logits, `[num_boxes, num_queries]` row-major.
    pub logits: &'a [f32],
    /// Boxes, `[num_boxes, 4]` as `(cx, cy, w, h)` normalized to the input square.
    pub boxes: &'a [f32],
    /// Number of predicted boxes (image patches).
    pub num_boxes: usize,
    /// Number of text queries.
    pub num_queries: usize,
}

/// Decoding parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodeParams {
    /// Score threshold for each query, in query order.
    pub thresholds: Vec<f32>,
    /// IoU above which a lower-scored box of the same query is suppressed.
    pub nms_iou: f64,
    /// Largest number of detections kept per query.
    pub max_per_query: usize,
}

/// Appends to `out` one detection per (patch, query) pair of `outputs` whose
/// score reaches the query's threshold, in patch order.
///
/// `queries[q]` names column `q` of the logits and `thresholds[q]` is its
/// score threshold. `place` maps a patch's box from input-square coordinates
/// into the frame; a pair whose box it drops (`None`) is left out. Nothing is
/// suppressed here: the candidates of one input, or of the several inputs of
/// one pass ([`pass`]), go through NMS afterwards. Fails, appending nothing,
/// when the slice lengths do not match the stated dimensions or the number of
/// queries and thresholds.
pub fn candidates(
    outputs: &OwlOutputs<'_>,
    queries: &[PromptQuery],
    thresholds: &[f32],
    place: impl Fn(Rect) -> Option<Rect>,
    out: &mut Vec<Detection>,
) -> Result<(), VisionError> {
    let (nb, nq) = (outputs.num_boxes, outputs.num_queries);
    if outputs.logits.len() != nb * nq || outputs.boxes.len() != nb * 4 {
        return Err(VisionError::Shape(format!(
            "expected {nb}x{nq} logits and {nb}x4 boxes, got {} and {}",
            outputs.logits.len(),
            outputs.boxes.len()
        )));
    }
    if queries.len() != nq || thresholds.len() != nq {
        return Err(VisionError::Shape(format!(
            "{nq} logit columns but {} queries and {} thresholds",
            queries.len(),
            thresholds.len()
        )));
    }
    for (logits, bx) in outputs
        .logits
        .chunks_exact(nq.max(1))
        .zip(outputs.boxes.chunks_exact(4))
    {
        // Decoded lazily: most patches match no query.
        let mut rect = None;
        for (q, &logit) in logits.iter().enumerate() {
            let score = sigmoid(logit);
            if score.is_nan() || score < thresholds[q] {
                continue;
            }
            let r =
                *rect.get_or_insert_with(|| place(cxcywh_to_rect([bx[0], bx[1], bx[2], bx[3]])));
            if let Some(bbox) = r {
                out.push(Detection {
                    query: queries[q].id.clone(),
                    bbox,
                    score,
                    // The prompt's own box: whatever it named.
                    extent: Extent::Object,
                });
            }
        }
    }
    Ok(())
}

/// Turns the raw outputs for an input that shows the whole frame into
/// detections in source coordinates: its [`candidates`], then class-aware
/// NMS.
///
/// `queries[q]` names column `q` of the logits. Fails when the slice lengths
/// do not match the stated dimensions or the number of queries/thresholds.
pub fn decode(
    outputs: &OwlOutputs<'_>,
    queries: &[PromptQuery],
    letterbox: &Letterbox,
    params: &DecodeParams,
) -> Result<Vec<Detection>, VisionError> {
    let mut detections = Vec::new();
    let place = |r| letterbox.to_source(r);
    candidates(outputs, queries, &params.thresholds, place, &mut detections)?;
    Ok(nms(detections, params.nms_iou, params.max_per_query))
}

/// Packs token-id sequences into `[n, max_len]` id and attention-mask rows.
///
/// Longer sequences keep their first `max_len - 1` ids and their last id (the
/// end token); shorter ones are padded with `pad_id` and mask `0`.
pub fn pack_tokens(seqs: &[Vec<u32>], max_len: usize, pad_id: u32) -> (Vec<i64>, Vec<i64>) {
    let mut ids = Vec::with_capacity(seqs.len() * max_len);
    let mut mask = Vec::with_capacity(seqs.len() * max_len);
    for seq in seqs {
        let kept: Vec<u32> = if seq.len() > max_len && max_len > 0 {
            seq[..max_len - 1]
                .iter()
                .chain(seq.last())
                .copied()
                .collect()
        } else {
            seq.iter().copied().take(max_len).collect()
        };
        ids.extend(kept.iter().map(|&t| t as i64));
        mask.extend(std::iter::repeat_n(1i64, kept.len()));
        ids.extend(std::iter::repeat_n(pad_id as i64, max_len - kept.len()));
        mask.extend(std::iter::repeat_n(0i64, max_len - kept.len()));
    }
    (ids, mask)
}

/// Canonical form of a prompt, used as a cache key: trimmed, lower-cased,
/// inner whitespace collapsed to single spaces.
pub fn normalize_prompt(prompt: &str) -> String {
    prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests;
