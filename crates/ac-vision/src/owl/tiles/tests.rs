//! Tests for the tile layout and for a tile's mapping back to the frame:
//! which frames are tiled and into how many tiles, where the tiles lie, the
//! overlap they keep, and which boxes the edge rule drops.

use super::*;

/// The left edges of the tiles of a `width x height` frame for a 960 px
/// input, tiling on.
fn lefts(width: u32, height: u32) -> Vec<u32> {
    Tiles::plan(width, height, 960, Tiling::Auto)
        .map(|t| t.x)
        .collect()
}

/// Whether `a` and `b` are the same box up to rounding.
fn near(a: Rect, b: Rect) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(u, v)| (u - v).abs() < 1e-12)
}

#[test]
fn a_16_9_frame_has_two_tiles_sharing_an_eighth_of_its_width() {
    for (w, h) in [(1280, 720), (1920, 1080), (3840, 2160)] {
        let tiles: Vec<Tile> = Tiles::plan(w, h, 960, Tiling::Auto).collect();
        assert_eq!(tiles.len(), 2, "{w}x{h}");
        assert_eq!((tiles[0].x, tiles[1].x), (0, w - h), "{w}x{h}");
        for t in &tiles {
            assert_eq!((t.side, t.frame_width), (h, w));
            assert_eq!(
                t.region(),
                Region {
                    x: t.x,
                    y: 0,
                    w: h,
                    h
                }
            );
        }
        // The first is flush left, the last flush right.
        assert!(!tiles[0].inner_left() && tiles[0].inner_right());
        assert!(tiles[1].inner_left() && !tiles[1].inner_right());
        // They share 2H - W pixels: an eighth of the width, 22% of a side.
        let overlap = tiles[0].x + h - tiles[1].x;
        assert_eq!(overlap * 8, w, "{w}x{h}");
    }
    assert_eq!(lefts(1920, 1080), [0, 840]);
}

#[test]
fn wider_frames_get_more_tiles_and_narrower_ones_fewer() {
    // 4:3 is just wide enough to tile; its two tiles overlap by two thirds.
    assert_eq!(lefts(1440, 1080), [0, 360]);
    // 17:9 (DCI 4K) still needs only two.
    assert_eq!(lefts(4096, 2160), [0, 1936]);
    // 2:1 and 21:9 need three, 32:9 four.
    assert_eq!(lefts(2160, 1080), [0, 540, 1080]);
    assert_eq!(lefts(2560, 1080), [0, 740, 1480]);
    assert_eq!(lefts(3840, 1080), [0, 920, 1840, 2760]);
    assert_eq!(lefts(5120, 1440), [0, 1226, 2453, 3680]);
    // A middle tile has two inner edges.
    let middle = Tiles::plan(2560, 1080, 960, Tiling::Auto).nth(1).unwrap();
    assert!(middle.inner_left() && middle.inner_right());
}

#[test]
fn the_overlap_is_at_least_a_tenth_of_a_side_exactly() {
    // 1.9:1 leaves two tiles exactly a tenth of a side: still two.
    assert_eq!(lefts(1900, 1000), [0, 900]);
    // One pixel wider and two would overlap by 99 of 1000: three.
    assert_eq!(lefts(1901, 1000), [0, 450, 901]);
    // The same at the widest frame that is tiled: 3.7:1 takes four tiles
    // a tenth apart, and one pixel more is not tiled at all.
    assert_eq!(lefts(3700, 1000), [0, 900, 1800, 2700]);
    assert_eq!(tile_count(3701, 1000, 960, Tiling::Auto), 0);
    assert_eq!(tile_count(4000, 1000, 960, Tiling::Auto), 0);
}

#[test]
fn frames_that_gain_nothing_are_not_tiled() {
    let count = |w, h, side| tile_count(w, h, side, Tiling::Auto);
    // Portrait, square and nearly square frames.
    assert_eq!(count(1080, 1920, 960), 0);
    assert_eq!(count(1080, 1080, 960), 0);
    assert_eq!(count(1250, 1000, 960), 0);
    // The aspect limit is 1.3 exactly.
    assert_eq!(count(1299, 1000, 960), 0);
    assert_eq!(count(1300, 1000, 960), 2);
    // A frame under half the input side high is enlarged already.
    assert_eq!(count(640, 360, 960), 0);
    assert_eq!(count(852, 479, 960), 0);
    assert_eq!(count(854, 480, 960), 2);
    // The limit follows the model's input, not a fixed size.
    assert_eq!(count(640, 360, 720), 2);
    assert_eq!(count(1280, 720, 1500), 0);
    // Empty frames and an empty input have no tiles, and nothing panics.
    for (w, h, side) in [(0, 0, 0), (0, 720, 960), (1280, 0, 960), (1280, 720, 0)] {
        assert_eq!(count(w, h, side), 0, "{w}x{h} into {side}");
        assert_eq!(Tiles::plan(w, h, side, Tiling::Auto).count(), 0);
    }
    // The largest sizes do not overflow.
    assert_eq!(count(u32::MAX, u32::MAX, u32::MAX), 0);
    assert_eq!(count(u32::MAX, u32::MAX / 2, 16), 3);
}

#[test]
fn off_never_tiles() {
    for (w, h) in [(1920, 1080), (2560, 1080), (3840, 1080), (1440, 1080)] {
        assert_eq!(tile_count(w, h, 960, Tiling::Off), 0);
        let mut tiles = Tiles::plan(w, h, 960, Tiling::Off);
        assert_eq!(tiles.len(), 0);
        assert_eq!(tiles.next(), None);
    }
    assert_eq!(Tiling::default(), Tiling::Auto);
}

#[test]
fn the_setting_reads_and_writes_as_auto_or_off() {
    let read = |text: &str| serde_json::from_str::<Tiling>(text);
    assert_eq!(read("\"auto\"").unwrap(), Tiling::Auto);
    assert_eq!(read("\"off\"").unwrap(), Tiling::Off);
    assert_eq!(serde_json::to_string(&Tiling::Off).unwrap(), "\"off\"");
    assert_eq!(serde_json::to_string(&Tiling::Auto).unwrap(), "\"auto\"");
    for bad in ["\"on\"", "\"Auto\"", "\"\"", "true", "2"] {
        assert!(read(bad).is_err(), "{bad}");
    }
}

#[test]
fn every_layout_keeps_its_invariants() {
    let mut tiled = 0;
    for h in (90..=2200).step_by(37) {
        for w in (h..=4 * h).step_by(53) {
            let side = 960;
            let n = tile_count(w, h, side, Tiling::Auto);
            let tiles: Vec<Tile> = Tiles::plan(w, h, side, Tiling::Auto).collect();
            assert_eq!(tiles.len() as u32, n, "{w}x{h}");
            if n == 0 {
                // Only for a frame that is too narrow, too small or too wide.
                let narrow = 10 * w < 13 * h;
                let small = 2 * h < side;
                let wide = 10 * u64::from(w - h).div_ceil(3) > 9 * u64::from(h);
                assert!(narrow || small || wide, "{w}x{h} is not tiled");
                continue;
            }
            tiled += 1;
            assert!((2..=MAX_TILES).contains(&n), "{w}x{h}: {n}");
            assert_eq!(tiles[0].x, 0, "{w}x{h}");
            assert_eq!(tiles[tiles.len() - 1].x + h, w, "{w}x{h}");
            for t in &tiles {
                assert_eq!((t.side, t.frame_width), (h, w));
                assert!(t.x + t.side <= w, "{w}x{h}: {t:?}");
            }
            let widest_step = tiles.windows(2).map(|p| p[1].x - p[0].x).max().unwrap();
            for pair in tiles.windows(2) {
                assert!(pair[1].x > pair[0].x, "{w}x{h}: {pair:?}");
            }
            // At least a tenth of a side is shared by every pair...
            assert!(10 * (h - widest_step) >= h, "{w}x{h}: step {widest_step}");
            // ...which one tile fewer could not do.
            if n > 2 {
                let fewer = u64::from(w - h).div_ceil(u64::from(n) - 2);
                assert!(10 * fewer > 9 * u64::from(h), "{w}x{h}: {n} tiles");
            }
        }
    }
    assert!(tiled > 1000, "the sweep tiled only {tiled} frames");
}

#[test]
fn a_tiles_boxes_come_back_in_frame_coordinates() {
    let tiles: Vec<Tile> = Tiles::plan(1920, 1080, 960, Tiling::Auto).collect();
    // The left tile covers x 0..0.5625 of the frame, the right 0.4375..1.
    let inside = Rect::new(0.5, 0.2, 0.1, 0.3);
    let left = tiles[0].to_frame(inside).unwrap();
    assert!(
        near(left, Rect::new(0.28125, 0.2, 0.05625, 0.3)),
        "{left:?}"
    );
    let right = tiles[1].to_frame(inside).unwrap();
    assert!(
        near(right, Rect::new(0.71875, 0.2, 0.05625, 0.3)),
        "{right:?}"
    );
    // Heights and vertical positions are the frame's own: a tile is as
    // high as the frame.
    assert_eq!((right.y, right.h), (inside.y, inside.h));
    // A box of the frame seen through a tile comes back as itself.
    for tile in &tiles {
        let (x0, scale) = (f64::from(tile.x) / 1920.0, 1080.0 / 1920.0);
        let subject = Rect::new(x0 + 0.2 * scale, 0.35, 0.3 * scale, 0.5);
        let seen = Rect::new(
            (subject.x - x0) / scale,
            subject.y,
            subject.w / scale,
            subject.h,
        );
        let back = tile.to_frame(seen).unwrap();
        assert!(near(back, subject), "{back:?} for {subject:?}");
    }
}

#[test]
fn a_box_at_an_inner_edge_is_dropped_and_one_at_the_frames_edge_kept() {
    let tiles: Vec<Tile> = Tiles::plan(1920, 1080, 960, Tiling::Auto).collect();
    let (left, right) = (tiles[0], tiles[1]);
    let at_left = Rect::new(0.0, 0.3, 0.2, 0.4);
    let at_right = Rect::new(0.8, 0.3, 0.2, 0.4);
    // The left tile's left edge is the frame's; its right edge cuts.
    let kept = left.to_frame(at_left).unwrap();
    assert!(near(kept, Rect::new(0.0, 0.3, 0.1125, 0.4)), "{kept:?}");
    assert_eq!(left.to_frame(at_right), None);
    // The right tile is the mirror image, and its kept box ends at the
    // frame's right edge, not a rounding error beyond it.
    assert_eq!(right.to_frame(at_left), None);
    let kept = right.to_frame(at_right).unwrap();
    assert!(near(kept, Rect::new(0.8875, 0.3, 0.1125, 0.4)), "{kept:?}");
    assert!(Rect::FULL.contains_rect(&kept), "{kept:?}");
    // A middle tile cuts on both sides.
    let middle = Tiles::plan(2560, 1080, 960, Tiling::Auto).nth(1).unwrap();
    assert_eq!(middle.to_frame(at_left), None);
    assert_eq!(middle.to_frame(at_right), None);
    assert!(middle.to_frame(Rect::new(0.3, 0.3, 0.4, 0.4)).is_some());
}

#[test]
fn the_edge_margin_is_inclusive_and_measured_on_the_clipped_box() {
    let right = Tiles::plan(1920, 1080, 960, Tiling::Auto).nth(1).unwrap();
    let from = |x: f64| Rect::new(x, 0.3, 0.2, 0.4);
    assert_eq!(right.to_frame(from(EDGE_MARGIN)), None);
    assert_eq!(right.to_frame(from(EDGE_MARGIN / 2.0)), None);
    assert!(right.to_frame(from(EDGE_MARGIN + 1e-9)).is_some());
    let left = Tiles::plan(1920, 1080, 960, Tiling::Auto).next().unwrap();
    // From 0.5 the width is exact, so the box ends at `r` to the bit.
    let to = |r: f64| Rect::new(0.5, 0.3, r - 0.5, 0.4);
    assert_eq!(to(1.0 - EDGE_MARGIN).right(), 1.0 - EDGE_MARGIN);
    assert_eq!(left.to_frame(to(1.0 - EDGE_MARGIN)), None);
    assert!(left.to_frame(to(1.0 - EDGE_MARGIN - 1e-9)).is_some());
    // A box the model drew past the tile is clipped to it first, so it
    // touches the edge it crossed.
    assert_eq!(right.to_frame(Rect::new(-0.1, 0.3, 0.4, 0.4)), None);
    assert_eq!(left.to_frame(Rect::new(0.7, 0.3, 0.6, 0.4)), None);
    // Past the frame's own edge it is clipped and kept.
    let clipped = left.to_frame(Rect::new(-0.1, 0.3, 0.3, 0.4)).unwrap();
    assert!(
        near(clipped, Rect::new(0.0, 0.3, 0.1125, 0.4)),
        "{clipped:?}"
    );
    // Top and bottom are the frame's own edges in every tile.
    assert!(right.to_frame(Rect::new(0.4, 0.0, 0.2, 1.0)).is_some());
}

#[test]
fn boxes_outside_the_tile_and_broken_boxes_are_dropped() {
    let left = Tiles::plan(1920, 1080, 960, Tiling::Auto).next().unwrap();
    for bad in [
        Rect::new(1.2, 0.3, 0.2, 0.4),
        Rect::new(0.3, -0.6, 0.2, 0.4),
        Rect::new(0.3, 0.3, 0.0, 0.4),
        Rect::new(0.3, 0.3, -0.2, 0.4),
        Rect::new(f64::NAN, 0.3, 0.2, 0.4),
        Rect::new(0.3, 0.3, f64::INFINITY, 0.4),
    ] {
        assert_eq!(left.to_frame(bad), None, "{bad:?}");
    }
    // A tile of a frame without width maps nothing, and does not panic.
    let empty = Tile {
        x: 0,
        side: 0,
        frame_width: 0,
    };
    assert_eq!(empty.to_frame(Rect::new(0.3, 0.3, 0.2, 0.4)), None);
}
