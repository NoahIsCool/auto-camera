//! Tiled passes through the real session: every view of a wide frame is run
//! on its own pixels, its boxes come back in the frame's coordinates, and
//! the merged detections are what the people-first matcher is given.
//!
//! The fixture graphs put the same boxes in whatever they are shown (see the
//! parent module): in input coordinates a person at (0.15, 0.05) and a
//! guitar at (0.65, 0.05), and a drum at (0.4, 0.2) whose logit is four
//! times the mean of the normalized input; each is 0.2 a side. A 64x32
//! frame is letterboxed into the top half of the 32 px input, so the whole
//! frame's boxes are twice as high in the frame as in the input. Its three
//! tiles are half its width and start at 0, a quarter and a half of it
//! ([`LEFTS`]), so the box a tile shows at `x` lies at `left + x / 2` in the
//! frame, half as wide and as high as in the tile ([`through_tile`]).

use ac_core::Extent;

use super::*;

/// The left edges of the 64x32 frame's tiles, as fractions of its width.
const LEFTS: [f64; 3] = [0.0, 0.25, 0.5];

/// Where the fixtures' box at `(x, y)` of the input lies in the 64x32 frame
/// when it is seen through the tile starting at `left` of the frame's width.
fn through_tile(left: f64, x: f64, y: f64) -> Rect {
    Rect::new(left + x / 2.0, y, 0.1, 0.2)
}

/// Whether the detections of query `id` in `dets` are exactly the boxes
/// `expected`, in any order.
fn holds(dets: &[Detection], id: &str, expected: &[Rect]) -> bool {
    let found: Vec<Rect> = dets
        .iter()
        .filter(|d| d.query.0 == id)
        .map(|d| d.bbox)
        .collect();
    found.len() == expected.len() && expected.iter().all(|e| found.iter().any(|f| near(*f, *e)))
}

#[test]
fn a_wide_frame_is_seen_whole_and_through_each_tile() {
    let Some(dir) = fixtures() else { return };
    // The layout that the expectations here are written for.
    let lefts: Vec<u32> = Tiles::plan(64, 32, 32, Tiling::Auto).map(|t| t.x).collect();
    assert_eq!(lefts, [0, 16, 32]);
    assert_eq!(OwlConfig::default().tiles, Tiling::Auto, "on by default");
    for model in [combined(&dir), split(&dir)] {
        let mut det =
            OnnxOwlDetector::load(model, &dir.join("tokenizer.json"), tiled_config()).unwrap();
        let dets = det.detect(&frame(0), &queries()).unwrap();
        // The whole frame's boxes, as without tiles...
        let mut people = vec![Rect::new(0.15, 0.1, 0.2, 0.4)];
        let mut guitars = vec![Rect::new(0.65, 0.1, 0.2, 0.4)];
        // ...and those of each tile, placed in the frame.
        for left in LEFTS {
            people.push(through_tile(left, 0.15, 0.05));
            guitars.push(through_tile(left, 0.65, 0.05));
        }
        assert!(holds(&dets, "p", &people), "{dets:?}");
        assert!(holds(&dets, "g", &guitars), "{dets:?}");
        assert!(holds(&dets, "d", &[]), "a dark frame has no drum: {dets:?}");
        assert!(
            dets.iter().all(|d| (d.score - sigmoid(3.0)).abs() < 1e-5),
            "{dets:?}"
        );
        assert!(dets.iter().all(|d| Rect::FULL.contains_rect(&d.bbox)));
        assert!(dets.iter().all(|d| d.extent == Extent::Object));
        // A second pass reuses the buffers and the cached text, and finds
        // the same.
        let again = det.detect(&frame(0), &queries()).unwrap();
        assert!(same(&again, &dets), "{again:?} after {dets:?}");
        if matches!(det.graphs, Graphs::Split { .. }) {
            assert_eq!(det.cached_embeddings(), 3, "one text pass for all views");
        }
    }
}

#[test]
fn each_view_is_shown_its_own_pixels() {
    let Some(dir) = fixtures() else { return };
    // Black on the left half and white on the right: the left tile is dark,
    // the middle one half lit and the right one bright; the whole frame is
    // half lit above grey padding, which is as bright as half lit.
    let half_lit = sized(64, 32, |x| if x < 32 { 0 } else { 255 });
    let mean = |level: f32| {
        (0..3)
            .map(|c| (level - CLIP_MEAN[c]) / CLIP_STD[c])
            .sum::<f32>()
            / 3.0
    };
    let lit = |level: f32| sigmoid(4.0 * mean(level));
    assert!(lit(0.0) < 0.01 && lit(1.0) > 0.99, "dark and bright differ");
    for model in [combined(&dir), split(&dir)] {
        let mut det =
            OnnxOwlDetector::load(model, &dir.join("tokenizer.json"), tiled_config()).unwrap();
        let dets = det.detect(&half_lit, &queries()).unwrap();
        let drum = |at: Rect| {
            dets.iter()
                .find(|d| d.query.0 == "d" && near(d.bbox, at))
                .map(|d| d.score)
        };
        let whole = drum(Rect::new(0.4, 0.4, 0.2, 0.4)).expect("the whole frame's drum");
        assert!((whole - lit(PAD_VALUE)).abs() < 1e-3, "{whole}");
        assert_eq!(drum(through_tile(0.0, 0.4, 0.2)), None, "{dets:?}");
        let middle = drum(through_tile(0.25, 0.4, 0.2)).expect("the middle tile's drum");
        assert!((middle - lit(0.5)).abs() < 1e-3, "{middle}");
        let right = drum(through_tile(0.5, 0.4, 0.2)).expect("the right tile's drum");
        assert!((right - lit(1.0)).abs() < 1e-3, "{right}");
        assert_eq!(dets.iter().filter(|d| d.query.0 == "d").count(), 3);
    }
}

#[test]
fn a_frame_without_tiles_is_detected_as_with_tiles_off() {
    let Some(dir) = fixtures() else { return };
    let tok = dir.join("tokenizer.json");
    let mut auto = OnnxOwlDetector::load(combined(&dir), &tok, tiled_config()).unwrap();
    let mut off = OnnxOwlDetector::load(combined(&dir), &tok, config()).unwrap();
    // Square, 5:4 and portrait frames, and a wide one under half the
    // input's side high.
    for (w, h) in [(32, 32), (40, 32), (32, 64), (48, 15)] {
        assert_eq!(Tiles::plan(w, h, 32, Tiling::Auto).count(), 0, "{w}x{h}");
        let f = sized(w, h, |x| (x * 5) as u8);
        let without = off.detect(&f, &queries()).unwrap();
        assert!(!without.is_empty(), "{w}x{h}");
        // The same detections in the same order, up to the runtime's
        // rounding.
        let with = auto.detect(&f, &queries()).unwrap();
        assert!(same(&with, &without), "{w}x{h}: {with:?} for {without:?}");
    }
    // A wide frame is tiled: the tiles add to what the whole frame gives.
    // (None of the fixtures' boxes of two views overlap enough to merge.)
    let without = off.detect(&frame(255), &queries()).unwrap();
    assert_expected(&without, true);
    let with = auto.detect(&frame(255), &queries()).unwrap();
    assert_eq!((without.len(), with.len()), (3, 12), "{with:?}");
    let kept = |d: &Detection| with.iter().any(|w| alike(w, d));
    assert!(without.iter().all(kept), "{with:?}");
}

#[test]
fn people_first_matches_across_the_views_of_a_pass() {
    let Some(dir) = fixtures() else { return };
    let tiled = OwlConfig {
        people_first: true,
        ..tiled_config()
    };
    let mut det = OnnxOwlDetector::load(split(&dir), &dir.join("tokenizer.json"), tiled).unwrap();
    let q = vec![
        PromptQuery::new("all", "person"),
        PromptQuery::new("gtr", "a person playing guitar"),
    ];
    let dets = det.detect(&frame(0), &q).unwrap();
    // Everyone: the whole frame's person and each tile's.
    let mut people = vec![Rect::new(0.15, 0.1, 0.2, 0.4)];
    people.extend(LEFTS.map(|left| through_tile(left, 0.15, 0.05)));
    assert!(holds(&dets, "all", &people), "{dets:?}");
    // The guitar a tile shows at 0.65 lies exactly on the person the next
    // tile shows at 0.15: the left tile's guitar is on the middle tile's
    // person, and the middle tile's on the right tile's. In no single view
    // is a guitar on anyone (without tiles the prompt finds nobody; see
    // `people_first_returns_people_chosen_by_their_objects`), so these two
    // players exist only because the matcher is given the merged
    // detections of all views.
    let players = [
        through_tile(0.25, 0.15, 0.05),
        through_tile(0.5, 0.15, 0.05),
    ];
    assert!(holds(&dets, "gtr", &players), "{dets:?}");
    assert!(dets.iter().all(|d| d.extent == Extent::Person), "{dets:?}");
    // Model queries: "a person" and "a guitar", embedded once.
    assert_eq!(det.cached_embeddings(), 2);
}

#[test]
fn a_tiled_pass_that_cannot_run_is_an_error() {
    let Some(dir) = fixtures() else { return };
    // The graphs take a 32 px input; the first view already fails.
    let cfg = OwlConfig {
        input_size: 48,
        ..tiled_config()
    };
    assert!(Tiles::plan(64, 32, 48, Tiling::Auto).count() > 0);
    for model in [combined(&dir), split(&dir)] {
        let mut det =
            OnnxOwlDetector::load(model, &dir.join("tokenizer.json"), cfg.clone()).unwrap();
        assert!(matches!(
            det.detect(&frame(255), &queries()),
            Err(VisionError::Model(_))
        ));
        // And the detector is still usable for nothing at all.
        assert!(det.detect(&frame(255), &[]).unwrap().is_empty());
    }
}
