//! Tests for the OWL pre- and post-processing: the letterbox and its inverse,
//! the normalized input of a frame and of a region of one, the candidates of
//! an input, decoding with thresholds and NMS, and token packing.

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use ac_core::{QueryId, SourceId};

use super::*;

/// A `w x h` frame filled with one colour.
fn frame(w: u32, h: u32, rgba: [u8; 4]) -> VideoFrame {
    let data: Vec<u8> = (0..w * h).flat_map(|_| rgba).collect();
    VideoFrame::new(
        SourceId("c".into()),
        0,
        Duration::ZERO,
        w,
        h,
        Arc::from(data),
    )
    .unwrap()
}

/// The logit whose sigmoid is `p`.
fn logit(p: f32) -> f32 {
    (p / (1.0 - p)).ln()
}

#[test]
fn letterbox_fits_the_longer_side() {
    let lb = Letterbox::new(1920, 1080, 960).unwrap();
    assert_eq!((lb.content_w, lb.content_h), (960, 540));
    let tall = Letterbox::new(720, 1280, 960).unwrap();
    assert_eq!((tall.content_w, tall.content_h), (540, 960));
    let small = Letterbox::new(320, 240, 960).unwrap();
    assert_eq!((small.content_w, small.content_h), (960, 720));
    assert!(Letterbox::new(0, 10, 960).is_err());
    assert!(Letterbox::new(10, 10, 0).is_err());
}

#[test]
fn letterbox_undoes_padding() {
    let lb = Letterbox::new(1920, 1080, 960).unwrap();
    // Content spans the full width and the top 540/960 of the height.
    let full = lb
        .to_source(Rect::new(0.0, 0.0, 1.0, 540.0 / 960.0))
        .unwrap();
    assert!((full.w - 1.0).abs() < 1e-9 && (full.h - 1.0).abs() < 1e-9);
    let r = lb.to_source(Rect::new(0.25, 0.125, 0.25, 0.25)).unwrap();
    assert!((r.x - 0.25).abs() < 1e-9 && (r.w - 0.25).abs() < 1e-9);
    assert!((r.y - 0.125 * 960.0 / 540.0).abs() < 1e-9);
    assert!((r.h - 0.25 * 960.0 / 540.0).abs() < 1e-9);
    // A box straddling the padding is clipped; one inside it vanishes.
    let straddle = lb.to_source(Rect::new(0.1, 0.5, 0.2, 0.2)).unwrap();
    assert!((straddle.bottom() - 1.0).abs() < 1e-9);
    assert!(lb.to_source(Rect::new(0.1, 0.7, 0.2, 0.2)).is_none());
}

#[test]
fn preprocess_normalizes_content_and_pads_with_grey() {
    let f = frame(40, 20, [255, 128, 0, 255]);
    let (t, lb) = preprocess(&f, 16).unwrap();
    assert_eq!((lb.content_w, lb.content_h), (16, 8));
    assert_eq!(t.len(), 3 * 16 * 16);
    let at = |c: usize, x: usize, y: usize| t[c * 256 + y * 16 + x];
    for c in 0..3 {
        let v = [1.0, 128.0 / 255.0, 0.0][c];
        assert!((at(c, 3, 2) - (v - CLIP_MEAN[c]) / CLIP_STD[c]).abs() < 1e-5);
        assert!((at(c, 15, 7) - (v - CLIP_MEAN[c]) / CLIP_STD[c]).abs() < 1e-5);
        assert!((at(c, 0, 8) - (PAD_VALUE - CLIP_MEAN[c]) / CLIP_STD[c]).abs() < 1e-6);
        assert!((at(c, 15, 15) - (PAD_VALUE - CLIP_MEAN[c]) / CLIP_STD[c]).abs() < 1e-6);
    }
}

#[test]
fn preprocess_reuses_the_buffer() {
    let mut buf = vec![9.0; 7];
    let lb = preprocess_into(&frame(8, 8, [0, 0, 0, 255]), 4, &mut buf).unwrap();
    assert_eq!(
        lb,
        Letterbox {
            side: 4,
            content_w: 4,
            content_h: 4
        }
    );
    assert_eq!(buf.len(), 48);
    assert!((buf[0] + CLIP_MEAN[0] / CLIP_STD[0]).abs() < 1e-6);
}

/// A `w x h` frame in which every row and every column differs, so that a
/// wrong crop or a wrong resize shows.
fn patterned(w: u32, h: u32) -> VideoFrame {
    let data: Vec<u8> = (0..h)
        .flat_map(|y| {
            (0..w).flat_map(move |x| {
                [
                    (x * 7 + y * 3) as u8,
                    (x * 5 + y * 11) as u8,
                    (x * 13 + y * 2) as u8,
                    255,
                ]
            })
        })
        .collect();
    VideoFrame::new(
        SourceId("c".into()),
        0,
        Duration::ZERO,
        w,
        h,
        Arc::from(data),
    )
    .unwrap()
}

/// The pixels of `region` of `frame` as a frame of their own.
fn crop(frame: &VideoFrame, region: Region) -> VideoFrame {
    let data: Vec<u8> = (region.y..region.y + region.h)
        .flat_map(|y| (region.x..region.x + region.w).flat_map(move |x| frame.pixel(x, y).unwrap()))
        .collect();
    VideoFrame::new(
        SourceId("c".into()),
        0,
        Duration::ZERO,
        region.w,
        region.h,
        Arc::from(data),
    )
    .unwrap()
}

/// The whole-frame preprocessing as it was written before an input could
/// show a region of the frame: what [`preprocess_into`] must still give, bit
/// for bit.
fn preprocess_before_regions(frame: &VideoFrame, side: u32) -> (Vec<f32>, Letterbox) {
    let lb = Letterbox::new(frame.width, frame.height, side).unwrap();
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let (cw, ch, s) = (lb.content_w as usize, lb.content_h as usize, side as usize);
    let mut out = vec![0.0; 3 * s * s];
    for c in 0..3 {
        let (mean, std) = (CLIP_MEAN[c], CLIP_STD[c]);
        let plane = resize_rows(sw, sh, cw, ch, Kernel::Triangle, |y, row| {
            let src = &frame.data[y * sw * 4..(y + 1) * sw * 4];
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
    (out, lb)
}

#[test]
fn the_whole_frame_is_preprocessed_exactly_as_before_regions() {
    // Shrunk and enlarged; landscape, portrait and square; one pixel.
    for (w, h, side) in [
        (64, 36, 32),
        (36, 64, 32),
        (20, 12, 32),
        (33, 33, 16),
        (1, 1, 4),
    ] {
        let f = patterned(w, h);
        let (before, lb_before) = preprocess_before_regions(&f, side);
        let (now, lb) = preprocess(&f, side).unwrap();
        assert_eq!(lb, lb_before, "{w}x{h} into {side}");
        assert!(now == before, "{w}x{h} into {side}");
        // The whole frame as a region is the same input again.
        let mut whole = vec![1.0; 5];
        let region = Region::whole(&f);
        assert_eq!(
            preprocess_region_into(&f, region, side, &mut whole).unwrap(),
            lb
        );
        assert!(whole == before, "{w}x{h} into {side}");
    }
}

#[test]
fn a_region_is_preprocessed_as_if_it_had_been_cut_out_first() {
    let f = patterned(40, 24);
    // A square tile at the right edge, a wide strip, a tall one, the last
    // pixel.
    let tile = Region {
        x: 16,
        y: 0,
        w: 24,
        h: 24,
    };
    let regions = [
        tile,
        Region {
            x: 3,
            y: 2,
            w: 30,
            h: 10,
        },
        Region {
            x: 31,
            y: 5,
            w: 9,
            h: 19,
        },
        Region {
            x: 39,
            y: 23,
            w: 1,
            h: 1,
        },
    ];
    for region in regions {
        for side in [16, 48] {
            let mut out = Vec::new();
            let lb = preprocess_region_into(&f, region, side, &mut out).unwrap();
            let (cut, cut_lb) = preprocess(&crop(&f, region), side).unwrap();
            assert_eq!(lb, cut_lb, "{region:?} into {side}");
            assert!(out == cut, "{region:?} into {side}");
        }
    }
    // A square region fills the input: nothing of it is padding.
    let mut out = Vec::new();
    let lb = preprocess_region_into(&f, tile, 16, &mut out).unwrap();
    assert_eq!((lb.content_w, lb.content_h), (16, 16));
    // And it shows its own pixels, not those at the frame's left.
    let mut left = Vec::new();
    preprocess_region_into(&f, Region { x: 0, ..tile }, 16, &mut left).unwrap();
    assert!(out != left);
}

#[test]
fn a_region_outside_the_frame_is_refused() {
    let f = patterned(40, 24);
    assert_eq!(
        Region::whole(&f),
        Region {
            x: 0,
            y: 0,
            w: 40,
            h: 24
        }
    );
    // Empty; past the right edge and the bottom; starting outside; and too
    // large to add up.
    let bad = [
        (0, 0, 0, 24),
        (0, 0, 40, 0),
        (17, 0, 24, 24),
        (0, 1, 24, 24),
        (40, 0, 1, 1),
        (0, 24, 1, 1),
        (u32::MAX, 0, 2, 2),
        (0, 2, 2, u32::MAX),
    ];
    for (x, y, w, h) in bad {
        let region = Region { x, y, w, h };
        let mut out = vec![7.0; 3];
        let refused = preprocess_region_into(&f, region, 16, &mut out);
        assert!(
            matches!(&refused, Err(VisionError::InvalidConfig(m)) if m.contains("40x24")),
            "{region:?}: {refused:?}"
        );
        assert_eq!(out, [7.0; 3], "{region:?}: the buffer is left alone");
    }
    // An input without a side is refused, as for a whole frame.
    let mut out = Vec::new();
    assert!(preprocess_region_into(&f, Region::whole(&f), 0, &mut out).is_err());
    assert!(preprocess_into(&f, 0, &mut out).is_err());
}

#[test]
fn sigmoid_is_logistic() {
    assert_eq!(sigmoid(0.0), 0.5);
    assert!((sigmoid(logit(0.9)) - 0.9).abs() < 1e-6);
    assert!(sigmoid(-100.0) >= 0.0 && sigmoid(100.0) <= 1.0);
}

/// Decoding at `thresholds`, with NMS at IoU 0.3 and ten boxes per query.
fn params(thresholds: Vec<f32>) -> DecodeParams {
    DecodeParams {
        thresholds,
        nms_iou: 0.3,
        max_per_query: 10,
    }
}

#[test]
fn candidates_are_every_pair_over_its_threshold_placed_and_unsuppressed() {
    let queries = [
        PromptQuery::new("p", "person"),
        PromptQuery::new("g", "guitar"),
    ];
    #[rustfmt::skip]
    let boxes = [
        0.25, 0.25, 0.2, 0.2,  // patch 0
        0.26, 0.25, 0.2, 0.2,  // patch 1: overlaps patch 0
        0.75, 0.25, 0.1, 0.1,  // patch 2
    ];
    #[rustfmt::skip]
    let logits = [
        logit(0.8), logit(0.05),
        logit(0.6), logit(0.4),
        logit(0.2), logit(0.35),
    ];
    let out = OwlOutputs {
        logits: &logits,
        boxes: &boxes,
        num_boxes: 3,
        num_queries: 2,
    };
    // Appended to what another input already gave, in patch order and then
    // query order. The two overlapping people are both there: suppression
    // comes after every input's candidates are in.
    let earlier = Detection {
        query: QueryId("x".into()),
        bbox: Rect::FULL,
        score: 0.9,
        extent: Extent::Object,
    };
    let mut found = vec![earlier.clone()];
    candidates(&out, &queries, &[0.5, 0.3], Some, &mut found).unwrap();
    let ids: Vec<&str> = found.iter().map(|d| d.query.0.as_str()).collect();
    assert_eq!(ids, ["x", "p", "p", "g", "g"]);
    assert_eq!(found[0], earlier);
    let scores: Vec<f32> = found[1..].iter().map(|d| d.score).collect();
    for (score, expected) in scores.iter().zip([0.8, 0.6, 0.4, 0.35]) {
        assert!((score - expected).abs() < 1e-5, "{scores:?}");
    }
    assert!(found.iter().all(|d| d.extent == Extent::Object));
    // The boxes are the model's, as rectangles: (cx, cy, w, h) to corners.
    assert!((found[1].bbox.x - 0.15).abs() < 1e-6 && (found[1].bbox.y - 0.15).abs() < 1e-6);
    assert!((found[1].bbox.w - 0.2).abs() < 1e-6 && (found[1].bbox.h - 0.2).abs() < 1e-6);
    assert_eq!(found[2].bbox, found[3].bbox, "one patch, two queries");

    // The caller's mapping places each box, or drops it with every pair of
    // its patch. It is asked once for a patch with a pair, and not at all
    // for a patch without one.
    let asked = Cell::new(0);
    let place = |r: Rect| {
        asked.set(asked.get() + 1);
        (r.x > 0.5).then_some(Rect::new(r.x - 0.5, r.y, r.w, r.h))
    };
    let mut right = Vec::new();
    candidates(&out, &queries, &[0.5, 0.3], place, &mut right).unwrap();
    assert_eq!(asked.get(), 3);
    assert_eq!(right.len(), 1, "{right:?}");
    assert_eq!(right[0].query.0, "g");
    assert!((right[0].bbox.x - 0.2).abs() < 1e-6, "{right:?}");
    let none_over = [0.9, 0.9];
    asked.set(0);
    candidates(&out, &queries, &none_over, place, &mut right).unwrap();
    assert_eq!((asked.get(), right.len()), (0, 1));
}

#[test]
fn candidates_refuse_mismatched_shapes_and_append_nothing() {
    let queries = [PromptQuery::new("p", "person")];
    let good = OwlOutputs {
        logits: &[9.0; 2],
        boxes: &[0.5; 8],
        num_boxes: 2,
        num_queries: 1,
    };
    let bad_logits = OwlOutputs {
        logits: &[9.0; 3],
        ..good
    };
    let bad_boxes = OwlOutputs {
        boxes: &[0.5; 7],
        ..good
    };
    let mut found = Vec::new();
    for (outputs, queries, thresholds) in [
        (&bad_logits, &queries[..], &[0.1][..]),
        (&bad_boxes, &queries[..], &[0.1][..]),
        (&good, &[][..], &[0.1][..]),
        (&good, &queries[..], &[][..]),
        (&good, &queries[..], &[0.1, 0.1][..]),
    ] {
        let refused = candidates(outputs, queries, thresholds, Some, &mut found);
        assert!(matches!(refused, Err(VisionError::Shape(_))), "{refused:?}");
        assert!(found.is_empty());
    }
    candidates(&good, &queries, &[0.1], Some, &mut found).unwrap();
    assert_eq!(found.len(), 2);
}

#[test]
fn decode_thresholds_per_query_maps_boxes_and_suppresses() {
    let queries = [
        PromptQuery::new("p", "person"),
        PromptQuery::new("g", "guitar"),
    ];
    let lb = Letterbox::new(200, 100, 100).unwrap();
    #[rustfmt::skip]
    let boxes = [
        0.25, 0.25, 0.2, 0.2,  // patch 0
        0.26, 0.25, 0.2, 0.2,  // patch 1: overlaps patch 0
        0.75, 0.25, 0.1, 0.1,  // patch 2
    ];
    #[rustfmt::skip]
    let logits = [
        logit(0.8), logit(0.05),
        logit(0.6), logit(0.4),
        logit(0.2), logit(0.35),
    ];
    let out = OwlOutputs {
        logits: &logits,
        boxes: &boxes,
        num_boxes: 3,
        num_queries: 2,
    };
    let dets = decode(&out, &queries, &lb, &params(vec![0.5, 0.3])).unwrap();
    let summary: Vec<(&str, f32)> = dets.iter().map(|d| (d.query.0.as_str(), d.score)).collect();
    // person: patch 0 kept, patch 1 suppressed, patch 2 under threshold.
    // guitar: patches 1 and 2 (not overlapping) above 0.3.
    assert_eq!(summary.len(), 3);
    assert_eq!(summary[0].0, "p");
    assert!((summary[0].1 - 0.8).abs() < 1e-5);
    assert_eq!((summary[1].0, summary[2].0), ("g", "g"));
    let person = dets[0].bbox;
    // Input-square (0.15..0.35, 0.15..0.35) -> source x same, y doubled.
    assert!((person.x - 0.15).abs() < 1e-6 && (person.w - 0.2).abs() < 1e-6);
    assert!((person.y - 0.3).abs() < 1e-6 && (person.h - 0.4).abs() < 1e-6);
    assert_eq!(dets[2].query, QueryId("g".into()));
    assert!((dets[2].bbox.center().x - 0.75).abs() < 1e-6);
}

#[test]
fn decode_drops_padding_boxes_and_nan_logits() {
    let queries = [PromptQuery::new("p", "person")];
    let lb = Letterbox::new(200, 100, 100).unwrap();
    let boxes = [0.5, 0.9, 0.1, 0.1, 0.5, 0.25, 0.1, 0.1];
    let logits = [logit(0.9), f32::NAN];
    let out = OwlOutputs {
        logits: &logits,
        boxes: &boxes,
        num_boxes: 2,
        num_queries: 1,
    };
    assert!(
        decode(&out, &queries, &lb, &params(vec![0.1]))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn decode_rejects_mismatched_shapes() {
    let queries = [PromptQuery::new("p", "person")];
    let lb = Letterbox::new(10, 10, 10).unwrap();
    let bad_boxes = OwlOutputs {
        logits: &[0.0; 2],
        boxes: &[0.0; 7],
        num_boxes: 2,
        num_queries: 1,
    };
    assert!(matches!(
        decode(&bad_boxes, &queries, &lb, &params(vec![0.1])),
        Err(VisionError::Shape(_))
    ));
    let good = OwlOutputs {
        logits: &[0.0; 2],
        boxes: &[0.0; 8],
        num_boxes: 2,
        num_queries: 1,
    };
    assert!(matches!(
        decode(&good, &[], &lb, &params(vec![0.1])),
        Err(VisionError::Shape(_))
    ));
    assert!(matches!(
        decode(&good, &queries, &lb, &params(vec![])),
        Err(VisionError::Shape(_))
    ));
}

#[test]
fn decode_with_no_boxes_is_empty() {
    let queries = [PromptQuery::new("p", "person")];
    let lb = Letterbox::new(10, 10, 10).unwrap();
    let out = OwlOutputs {
        logits: &[],
        boxes: &[],
        num_boxes: 0,
        num_queries: 1,
    };
    assert!(
        decode(&out, &queries, &lb, &params(vec![0.1]))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn pack_tokens_pads_truncates_and_masks() {
    let seqs = vec![
        vec![49406, 1929, 49407],
        (0..20).collect::<Vec<u32>>(),
        vec![],
    ];
    let (ids, mask) = pack_tokens(&seqs, 6, 0);
    assert_eq!(&ids[0..6], &[49406, 1929, 49407, 0, 0, 0]);
    assert_eq!(&mask[0..6], &[1, 1, 1, 0, 0, 0]);
    assert_eq!(&ids[6..12], &[0, 1, 2, 3, 4, 19]);
    assert_eq!(&mask[6..12], &[1; 6]);
    assert_eq!(&ids[12..18], &[0; 6]);
    assert_eq!(&mask[12..18], &[0; 6]);
}

#[test]
fn normalize_prompt_folds_case_and_space() {
    assert_eq!(
        normalize_prompt("  Person's   Upper\tBody "),
        "person's upper body"
    );
    assert_eq!(normalize_prompt(""), "");
}
