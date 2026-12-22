//! Tests for the OWL pre- and post-processing: the letterbox and its inverse,
//! the normalized input, decoding with thresholds and NMS, and token packing.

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
