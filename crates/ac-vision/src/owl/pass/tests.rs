//! Tests for a detector pass, with a stand-in for the model that sees
//! coloured blobs and scores them by their size in the input, as a real
//! detector does: which views a pass looks at and what each is shown, that
//! a frame without tiles is decoded exactly as before tiles existed, that a
//! small subject is found through a tile, that subjects a tile cuts are
//! dropped and whole ones merged, and that the people-first matcher sees
//! the merged set.

use std::time::Duration;

use ac_core::{Extent, SourceId};

use super::*;
use crate::matching::{MatchParams, MatchPlan};
use crate::owl::{CLIP_MEAN, CLIP_STD, Letterbox, decode, preprocess};

/// Width of the 16:9 test frame.
const W: u32 = 320;
/// Height of the 16:9 test frame: its two tiles start at x 0 and 140 and
/// share the columns 140 to 180.
const H: u32 = 180;
/// Side of the stand-in model's input: the whole frame is halved into it,
/// and a tile is shrunk to 8/9, 1.78 times larger.
const SIDE: u32 = 160;

/// The first query's colour.
const RED: [u8; 3] = [255, 0, 0];
/// The second query's colour.
const GREEN: [u8; 3] = [0, 255, 0];

/// A `w x h` frame from a function of the pixel position.
fn frame_of(w: u32, h: u32, rgb: impl Fn(u32, u32) -> [u8; 3]) -> VideoFrame {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = rgb(x, y);
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    VideoFrame::new(SourceId("cam".into()), 0, Duration::ZERO, w, h, data.into()).unwrap()
}

/// A black `w x h` frame with `rects` painted over it in order, each
/// `[x0, y0, x1, y1]` in pixels (the ends excluded) in one colour.
fn painted(w: u32, h: u32, rects: &[([u32; 4], [u8; 3])]) -> VideoFrame {
    frame_of(w, h, |x, y| {
        rects
            .iter()
            .rev()
            .find(|([x0, y0, x1, y1], _)| (*x0..*x1).contains(&x) && (*y0..*y1).contains(&y))
            .map_or([0, 0, 0], |(_, colour)| *colour)
    })
}

/// A `w x h` frame of a pattern in which every row and column differs, with
/// the blobs of `rects` on it, so that any wrong crop or resize shows.
fn patterned(w: u32, h: u32, rects: &[([u32; 4], [u8; 3])]) -> VideoFrame {
    let blobs = painted(w, h, rects);
    frame_of(w, h, |x, y| {
        let [r, g, b, _] = blobs.pixel(x, y).unwrap();
        if [r, g, b] != [0, 0, 0] {
            return [r, g, b];
        }
        // Dim, so that no pattern pixel is taken for a blob.
        [
            ((x * 7 + y * 3) % 61) as u8,
            ((x * 5 + y * 11) % 59) as u8,
            ((x * 13 + y * 2) % 53) as u8,
        ]
    })
}

/// The pixels of `region` of `frame` as a frame of their own.
fn crop(frame: &VideoFrame, region: Region) -> VideoFrame {
    frame_of(region.w, region.h, |x, y| {
        let [r, g, b, _] = frame.pixel(region.x + x, region.y + y).unwrap();
        [r, g, b]
    })
}

/// The normalized box of the pixel rectangle `[x0, y0, x1, y1]` of a
/// `w x h` frame.
fn boxed(px: [u32; 4], w: u32, h: u32) -> Rect {
    let [x0, y0, x1, y1] = px.map(f64::from);
    let (w, h) = (f64::from(w), f64::from(h));
    Rect::new(x0 / w, y0 / h, (x1 - x0) / w, (y1 - y0) / h)
}

/// Whether every edge of `a` is within `tolerance` of `b`'s.
fn close(a: Rect, b: Rect, tolerance: f64) -> bool {
    [
        (a.x, b.x),
        (a.y, b.y),
        (a.right(), b.right()),
        (a.bottom(), b.bottom()),
    ]
    .iter()
    .all(|(u, v)| (u - v).abs() <= tolerance)
}

/// How far a blob's box may be from the painted rectangle: two input
/// pixels of the coarser view, for the resampling at the blob's edges.
const TOLERANCE: f64 = 0.025;

/// The logit whose sigmoid is `p`.
fn logit(p: f32) -> f32 {
    (p / (1.0 - p)).ln()
}

/// A stand-in for the model that sees blobs of colour. Query `q` is the
/// colour `colours[q]`; its one box is the bounding box of the input pixels
/// of that colour, and its score is that box's height in input pixels over
/// `full`, at most 0.99. So, like the real model's, its score for a subject
/// grows with the subject's size in what it is shown.
struct Blobs {
    /// The colour each query finds.
    colours: Vec<[u8; 3]>,
    /// The input height, in pixels, at which a blob scores 1.
    full: f32,
    /// Every input shown so far, in order.
    seen: Vec<Vec<f32>>,
}

impl Blobs {
    /// A model of `colours` whose blobs score 1 at `full` input pixels.
    fn new(colours: &[[u8; 3]], full: f32) -> Self {
        Self {
            colours: colours.to_vec(),
            full,
            seen: Vec::new(),
        }
    }

    /// One inference on a `[3, side, side]` input: one patch per query.
    fn infer(&mut self, pixels: &[f32], raw: &mut RawOutputs) -> Result<(), VisionError> {
        self.seen.push(pixels.to_vec());
        let side = (pixels.len() as f64 / 3.0).sqrt() as usize;
        assert_eq!(pixels.len(), 3 * side * side, "a square RGB input");
        let n = side as f32;
        raw.patches = self.colours.len();
        for (q, colour) in self.colours.iter().enumerate() {
            let is_blob = |x: usize, y: usize| {
                (0..3).all(|c| {
                    let v = pixels[c * side * side + y * side + x] * CLIP_STD[c] + CLIP_MEAN[c];
                    (v - f32::from(colour[c]) / 255.0).abs() < 0.25
                })
            };
            let mut bounds: Option<[usize; 4]> = None;
            for y in 0..side {
                for x in (0..side).filter(|&x| is_blob(x, y)) {
                    let [x0, y0, x1, y1] = bounds.unwrap_or([x, y, x, y]);
                    bounds = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
                }
            }
            let (score, bx) = bounds.map_or((0.0, [0.0; 4]), |[x0, y0, x1, y1]| {
                let (w, h) = ((x1 + 1 - x0) as f32, (y1 + 1 - y0) as f32);
                let centre = [(x0 as f32 + w / 2.0) / n, (y0 as f32 + h / 2.0) / n];
                (
                    (h / self.full).min(0.99),
                    [centre[0], centre[1], w / n, h / n],
                )
            });
            for column in 0..self.colours.len() {
                let found = column == q && score > 0.0;
                raw.logits.push(if found { logit(score) } else { -30.0 });
            }
            raw.boxes.extend_from_slice(&bx);
        }
        Ok(())
    }
}

/// One query per colour of a [`Blobs`] model: `q0`, `q1`, …
fn queries(n: usize) -> Vec<PromptQuery> {
    (0..n)
        .map(|q| PromptQuery::new(&format!("q{q}"), "a blob"))
        .collect()
}

/// Decoding at `thresholds`, with NMS at IoU 0.3 and 16 boxes per query.
fn params(thresholds: &[f32]) -> DecodeParams {
    DecodeParams {
        thresholds: thresholds.to_vec(),
        nms_iou: 0.3,
        max_per_query: 16,
    }
}

/// A pass over `frame` with `model`, one query per colour, each at
/// `threshold`.
fn look(
    frame: &VideoFrame,
    side: u32,
    tiling: Tiling,
    model: &mut Blobs,
    threshold: f32,
) -> Vec<Detection> {
    let n = model.colours.len();
    run(
        frame,
        side,
        tiling,
        &queries(n),
        &params(&vec![threshold; n]),
        &mut Scratch::default(),
        |pixels, raw| model.infer(pixels, raw),
    )
    .unwrap()
}

#[test]
fn a_pass_looks_at_the_whole_frame_and_then_at_each_tile() {
    let tiles: Vec<Tile> = Tiles::plan(W, H, SIDE, Tiling::Auto).collect();
    assert_eq!(tiles.iter().map(|t| t.x).collect::<Vec<_>>(), [0, 140]);
    assert_eq!(
        views(W, H, SIDE, Tiling::Auto).collect::<Vec<_>>(),
        [View::Whole, View::Tile(tiles[0]), View::Tile(tiles[1])]
    );
    assert_eq!(
        views(W, H, SIDE, Tiling::Off).collect::<Vec<_>>(),
        [View::Whole]
    );

    let frame = patterned(W, H, &[([200, 30, 260, 150], RED)]);
    let mut model = Blobs::new(&[RED], 150.0);
    look(&frame, SIDE, Tiling::Auto, &mut model, 0.3);
    // Three inferences: the letterboxed frame, then each tile's own pixels
    // filling the input, exactly as if the tile had been cut out first.
    assert_eq!(model.seen.len(), 3);
    assert_eq!(model.seen[0], preprocess(&frame, SIDE).unwrap().0);
    for (shown, tile) in model.seen[1..].iter().zip(&tiles) {
        let (cut, lb) = preprocess(&crop(&frame, tile.region()), SIDE).unwrap();
        assert_eq!((lb.content_w, lb.content_h), (SIDE, SIDE), "no padding");
        assert!(shown == &cut, "the tile at x {} is shown as it is", tile.x);
    }
    assert!(model.seen[1] != model.seen[2]);
}

#[test]
fn a_frame_without_tiles_is_decoded_exactly_as_before() {
    let blobs = [([60, 40, 110, 150], RED), ([150, 20, 170, 60], GREEN)];
    // Off on a 16:9 frame; and with tiling on: a portrait frame, a square
    // one, a 5:4 one, and a 16:9 one under half the input side high.
    let cases = [
        (patterned(W, H, &blobs), SIDE, Tiling::Off),
        (patterned(H, W, &blobs), SIDE, Tiling::Auto),
        (patterned(200, 200, &blobs), SIDE, Tiling::Auto),
        (patterned(250, 200, &blobs), SIDE, Tiling::Auto),
        (patterned(W, H, &blobs), 400, Tiling::Auto),
    ];
    for (frame, side, tiling) in cases {
        let what = format!("{}x{} into {side}, {tiling:?}", frame.width, frame.height);
        let mut model = Blobs::new(&[RED, GREEN], 60.0);
        let found = look(&frame, side, tiling, &mut model, 0.2);
        assert_eq!(model.seen.len(), 1, "{what}: one inference");

        // What the detector did before tiles: letterbox the frame, run the
        // model once, decode.
        let (input, letterbox) = preprocess(&frame, side).unwrap();
        assert!(model.seen[0] == input, "{what}: the same input");
        let mut raw = RawOutputs::default();
        Blobs::new(&[RED, GREEN], 60.0)
            .infer(&input, &mut raw)
            .unwrap();
        let outputs = OwlOutputs {
            logits: &raw.logits,
            boxes: &raw.boxes,
            num_boxes: raw.patches,
            num_queries: 2,
        };
        let before = decode(&outputs, &queries(2), &letterbox, &params(&[0.2, 0.2])).unwrap();
        assert_eq!(found.len(), 2, "{what}: {found:?}");
        // Equal to the bit: boxes and scores are compared exactly.
        assert_eq!(found, before, "{what}");
    }
}

#[test]
fn a_small_subject_is_found_through_a_tile() {
    // 36 px of a 180 px frame: 18 px in the whole-frame input, 32 px in
    // the left tile's.
    let subject = [60, 100, 76, 136];
    let frame = painted(W, H, &[(subject, RED)]);
    let mut model = Blobs::new(&[RED], 50.0);
    assert!(
        look(&frame, SIDE, Tiling::Off, &mut model, 0.5).is_empty(),
        "too small in the whole frame"
    );
    assert_eq!(model.seen.len(), 1);

    let mut model = Blobs::new(&[RED], 50.0);
    let found = look(&frame, SIDE, Tiling::Auto, &mut model, 0.5);
    assert_eq!(model.seen.len(), 3);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].query.0, "q0");
    assert_eq!(found[0].extent, Extent::Object);
    assert!(
        (0.6..0.7).contains(&found[0].score),
        "the tile's score: {found:?}"
    );
    // Its box is the subject's, in frame coordinates.
    assert!(
        close(found[0].bbox, boxed(subject, W, H), TOLERANCE),
        "{:?}",
        found[0].bbox
    );
    assert!(Rect::FULL.contains_rect(&found[0].bbox));
}

#[test]
fn a_subject_seen_in_two_views_is_one_detection_with_the_higher_score() {
    // Inside the right tile, clear of its edges: 60 px high in the whole
    // frame's input, 107 px in the tile's.
    let subject = [200, 30, 260, 150];
    let frame = painted(W, H, &[(subject, RED)]);
    let mut model = Blobs::new(&[RED], 150.0);
    let whole = look(&frame, SIDE, Tiling::Off, &mut model, 0.3);
    assert_eq!(whole.len(), 1);
    assert!((whole[0].score - 0.4).abs() < 0.02, "{whole:?}");

    let mut model = Blobs::new(&[RED], 150.0);
    let found = look(&frame, SIDE, Tiling::Auto, &mut model, 0.3);
    assert_eq!(found.len(), 1, "merged: {found:?}");
    assert!((found[0].score - 0.71).abs() < 0.02, "{found:?}");
    assert!(close(found[0].bbox, boxed(subject, W, H), TOLERANCE));
    // It is the tile's box, resampled differently from the whole frame's.
    assert_ne!(found[0].bbox, whole[0].bbox);

    // On equal scores the whole-frame view, looked at first, wins: the
    // detection is the one a pass without tiles returns, to the bit.
    let mut model = Blobs::new(&[RED], 40.0);
    let capped = look(&frame, SIDE, Tiling::Auto, &mut model, 0.3);
    let mut model = Blobs::new(&[RED], 40.0);
    assert_eq!(capped, look(&frame, SIDE, Tiling::Off, &mut model, 0.3));
    assert!((capped[0].score - 0.99).abs() < 1e-6, "{capped:?}");
}

#[test]
fn a_subject_cut_by_a_tile_is_taken_from_the_view_that_sees_it_whole() {
    // Across the left tile's right edge (x 180), whole in the right tile.
    // The left tile sees its first 30 columns and boxes them, scoring as
    // high as the right tile does for the whole of it.
    let subject = [150, 40, 200, 140];
    let frame = painted(W, H, &[(subject, RED)]);
    let mut model = Blobs::new(&[RED], 150.0);
    let found = look(&frame, SIDE, Tiling::Auto, &mut model, 0.3);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        close(found[0].bbox, boxed(subject, W, H), TOLERANCE),
        "the whole subject, not the part the left tile saw: {:?}",
        found[0].bbox
    );
    assert!(
        (found[0].score - 0.59).abs() < 0.02,
        "the right tile's score"
    );

    // Across both tiles' inner edges (x 140 and 180): neither tile sees it
    // whole, so it is the whole-frame view's, at that view's score.
    let subject = [130, 40, 190, 140];
    let frame = painted(W, H, &[(subject, RED)]);
    let mut model = Blobs::new(&[RED], 150.0);
    let found = look(&frame, SIDE, Tiling::Auto, &mut model, 0.3);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(close(found[0].bbox, boxed(subject, W, H), TOLERANCE));
    assert!((found[0].score - 0.33).abs() < 0.02, "{found:?}");
    let mut model = Blobs::new(&[RED], 150.0);
    assert_eq!(found, look(&frame, SIDE, Tiling::Off, &mut model, 0.3));

    // Too small for the whole frame and cut by both tiles: not found, and
    // no part of it comes back as a subject.
    let mut model = Blobs::new(&[RED], 150.0);
    assert!(look(&frame, SIDE, Tiling::Auto, &mut model, 0.4).is_empty());
}

#[test]
fn a_subject_at_the_frames_own_edge_is_kept() {
    // At the frame's left edge, which is also the left tile's, and at the
    // frame's right edge, the right tile's.
    for subject in [[0, 60, 30, 120], [290, 60, 320, 120]] {
        let frame = painted(W, H, &[(subject, RED)]);
        let mut model = Blobs::new(&[RED], 150.0);
        let found = look(&frame, SIDE, Tiling::Auto, &mut model, 0.3);
        assert_eq!(found.len(), 1, "{subject:?}: {found:?}");
        assert!(close(found[0].bbox, boxed(subject, W, H), TOLERANCE));
        // 30 px in the whole frame's input is under the threshold: the
        // detection is the tile's.
        assert!((found[0].score - 0.355).abs() < 0.02, "{found:?}");
        assert!(Rect::FULL.contains_rect(&found[0].bbox));
    }
}

#[test]
fn each_query_keeps_its_own_subjects_and_its_own_threshold() {
    // A small red subject in the left tile and a small green one in the
    // right: both are found through their tiles, each under its query.
    let (red, green) = ([40, 90, 56, 126], [250, 20, 266, 56]);
    let frame = painted(W, H, &[(red, RED), (green, GREEN)]);
    let mut model = Blobs::new(&[RED, GREEN], 50.0);
    let found = look(&frame, SIDE, Tiling::Auto, &mut model, 0.5);
    assert_eq!(found.len(), 2, "{found:?}");
    let of = |id: &str| found.iter().find(|d| d.query.0 == id).unwrap();
    assert!(close(of("q0").bbox, boxed(red, W, H), TOLERANCE));
    assert!(close(of("q1").bbox, boxed(green, W, H), TOLERANCE));

    // The green query asks for more than a tile gives it: only red is left.
    let mut model = Blobs::new(&[RED, GREEN], 50.0);
    let found = run(
        &frame,
        SIDE,
        Tiling::Auto,
        &queries(2),
        &params(&[0.5, 0.8]),
        &mut Scratch::default(),
        |pixels, raw| model.infer(pixels, raw),
    )
    .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].query.0, "q0");
}

#[test]
fn people_are_matched_on_the_merged_set_not_view_by_view() {
    // A wide person across both tiles' inner edges, whom only the whole
    // frame sees whole, holding a guitar that is large enough only in the
    // tiles. No single view has both.
    let (person, guitar) = ([130, 20, 190, 170], [150, 60, 170, 120]);
    let frame = painted(W, H, &[(person, RED), (guitar, GREEN)]);
    let asked = [PromptQuery::new("gtr", "a person playing guitar")];
    let plan = MatchPlan::new(&asked, |_| None, MatchParams::default());
    let prompts: Vec<&str> = plan.queries().iter().map(|q| q.prompt.as_str()).collect();
    assert_eq!(prompts, ["a person", "a guitar"]);
    let pass = |tiling| {
        let mut model = Blobs::new(&[RED, GREEN], 150.0);
        let found = run(
            &frame,
            SIDE,
            tiling,
            plan.queries(),
            &params(plan.thresholds()),
            &mut Scratch::default(),
            |pixels, raw| model.infer(pixels, raw),
        )
        .unwrap();
        (found, model.seen.len())
    };

    let (found, inferences) = pass(Tiling::Auto);
    assert_eq!(inferences, 3);
    // One person, from the whole frame, and one guitar, from the tiles.
    assert_eq!(found.len(), 2, "{found:?}");
    let (people, guitars) = (&plan.queries()[0].id, &plan.queries()[1].id);
    let one = |id| found.iter().find(|d| &d.query == id).unwrap();
    assert!((one(people).score - 0.5).abs() < 0.02, "{found:?}");
    assert!((one(guitars).score - 0.355).abs() < 0.02, "{found:?}");
    let matched = plan.assign(&found);
    assert_eq!(matched.len(), 1, "{matched:?}");
    assert_eq!(matched[0].query.0, "gtr");
    assert_eq!(matched[0].extent, Extent::Person);
    assert!(
        close(matched[0].bbox, boxed(person, W, H), TOLERANCE),
        "the whole person: {:?}",
        matched[0].bbox
    );

    // Without tiles the guitar is too small to be found, and so nobody is
    // playing it.
    let (found, inferences) = pass(Tiling::Off);
    assert_eq!(inferences, 1);
    assert!(plan.assign(&found).is_empty(), "{found:?}");
}

#[test]
fn a_view_that_fails_fails_the_pass() {
    let frame = painted(W, H, &[([200, 30, 260, 150], RED)]);
    let mut model = Blobs::new(&[RED], 150.0);
    let mut calls = 0;
    let failed = run(
        &frame,
        SIDE,
        Tiling::Auto,
        &queries(1),
        &params(&[0.3]),
        &mut Scratch::default(),
        |pixels, raw| {
            calls += 1;
            if calls == 2 {
                return Err(VisionError::Model("the session stopped".into()));
            }
            model.infer(pixels, raw)
        },
    );
    assert!(
        matches!(&failed, Err(VisionError::Model(m)) if m == "the session stopped"),
        "{failed:?}"
    );
    assert_eq!(calls, 2, "no view is looked at after the failed one");

    // A view whose outputs do not have the stated shape fails it too.
    let mut model = Blobs::new(&[RED], 150.0);
    let mut calls = 0;
    let misshapen = run(
        &frame,
        SIDE,
        Tiling::Auto,
        &queries(1),
        &params(&[0.3]),
        &mut Scratch::default(),
        |pixels, raw| {
            calls += 1;
            model.infer(pixels, raw)?;
            if calls == 3 {
                raw.patches += 1;
            }
            Ok(())
        },
    );
    assert!(
        matches!(misshapen, Err(VisionError::Shape(_))),
        "{misshapen:?}"
    );

    // Thresholds for another number of queries, and an input without a
    // side, are refused; the model is not run for the latter.
    let mut model = Blobs::new(&[RED], 150.0);
    let mut scratch = Scratch::default();
    let short = run(
        &frame,
        SIDE,
        Tiling::Auto,
        &queries(1),
        &params(&[]),
        &mut scratch,
        |pixels, raw| model.infer(pixels, raw),
    );
    assert!(matches!(short, Err(VisionError::Shape(_))), "{short:?}");
    let mut calls = 0;
    let sideless = run(
        &frame,
        0,
        Tiling::Auto,
        &queries(1),
        &params(&[0.3]),
        &mut scratch,
        |_, _| {
            calls += 1;
            Ok(())
        },
    );
    assert!(
        matches!(sideless, Err(VisionError::InvalidConfig(_))),
        "{sideless:?}"
    );
    assert_eq!(calls, 0);
}

#[test]
fn a_model_that_writes_nothing_for_a_view_finds_nothing_in_it() {
    // The outputs of the whole-frame view must not be read again for the
    // tiles, where the same boxes would land somewhere else.
    let frame = painted(W, H, &[([200, 30, 260, 150], RED)]);
    let mut model = Blobs::new(&[RED], 150.0);
    let mut calls = 0;
    let found = run(
        &frame,
        SIDE,
        Tiling::Auto,
        &queries(1),
        &params(&[0.3]),
        &mut Scratch::default(),
        |pixels, raw| {
            calls += 1;
            assert!(raw.logits.is_empty() && raw.boxes.is_empty() && raw.patches == 0);
            if calls == 1 {
                model.infer(pixels, raw)
            } else {
                Ok(())
            }
        },
    )
    .unwrap();
    assert_eq!(calls, 3);
    let mut model = Blobs::new(&[RED], 150.0);
    assert_eq!(found, look(&frame, SIDE, Tiling::Off, &mut model, 0.3));
}

#[test]
fn the_buffers_are_reused_from_view_to_view_and_pass_to_pass() {
    let frame = patterned(W, H, &[([200, 30, 260, 150], RED)]);
    let mut scratch = Scratch::default();
    let mut model = Blobs::new(&[RED], 150.0);
    let mut inputs = Vec::new();
    let mut pass = |scratch: &mut Scratch| {
        run(
            &frame,
            SIDE,
            Tiling::Auto,
            &queries(1),
            &params(&[0.3]),
            scratch,
            |pixels, raw| {
                inputs.push(pixels.as_ptr());
                model.infer(pixels, raw)
            },
        )
        .unwrap()
    };
    let first = pass(&mut scratch);
    let buffers = |s: &Scratch| {
        (
            (s.pixels.as_ptr(), s.pixels.capacity()),
            (s.raw.logits.as_ptr(), s.raw.logits.capacity()),
            (s.raw.boxes.as_ptr(), s.raw.boxes.capacity()),
        )
    };
    let after_first = buffers(&scratch);
    assert_eq!(scratch.pixels.len(), 3 * (SIDE * SIDE) as usize);
    let second = pass(&mut scratch);
    assert_eq!(first, second, "the same frame gives the same detections");
    assert_eq!(buffers(&scratch), after_first, "nothing was reallocated");
    // Every view of both passes was built in the one input buffer.
    assert_eq!(inputs.len(), 6);
    assert!(inputs.iter().all(|p| *p == inputs[0]));

    // A letterbox check of the tile inputs' size: no padding to refill.
    let tile = Tiles::plan(W, H, SIDE, Tiling::Auto).next().unwrap();
    let lb = Letterbox::new(tile.side, tile.side, SIDE).unwrap();
    assert_eq!((lb.content_w, lb.content_h), (SIDE, SIDE));
}
