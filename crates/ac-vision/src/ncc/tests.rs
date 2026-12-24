//! Tests for the correlation primitives on small synthetic images: the
//! integral images, the pyramid, placement and patch scores, the peaks of a
//! score map, and one window compared on two frames.

use super::*;

/// Deterministic pseudo-random texture in `0..1`.
fn noise(w: usize, h: usize, seed: u64) -> GrayImage {
    let mut s = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let data = (0..w * h)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 1000) as f32 / 1000.0
        })
        .collect();
    GrayImage::new(w, h, data)
}

fn crop(img: &GrayImage, x: usize, y: usize, w: usize, h: usize) -> Vec<f32> {
    (y..y + h)
        .flat_map(|r| img.row(r)[x..x + w].to_vec())
        .collect()
}

#[test]
fn integral_sums_rectangles() {
    let data: Vec<f32> = (1..=6).map(|v| v as f32).collect();
    let (sum, sq) = Integral::pair(3, 2, &data);
    assert_eq!(sum.sum(0, 0, 3, 2), 21.0);
    assert_eq!(sum.sum(1, 0, 3, 2), 2.0 + 3.0 + 5.0 + 6.0);
    assert_eq!(sum.sum(1, 1, 1, 2), 0.0);
    assert_eq!(sq.sum(0, 1, 1, 2), 16.0);
}

#[test]
fn pyramid_halves_until_min_side() {
    let p = Pyramid::new(noise(64, 40, 1), 8, 10);
    let sizes: Vec<(usize, usize)> = p
        .levels
        .iter()
        .map(|l| (l.img.width, l.img.height))
        .collect();
    assert_eq!(sizes, vec![(64, 40), (32, 20), (16, 10)]);
    assert_eq!(Pyramid::new(noise(4, 4, 1), 8, 10).levels.len(), 1);
    assert_eq!(Pyramid::new(noise(64, 64, 1), 1, 2).levels.len(), 2);
}

#[test]
fn flat_template_is_rejected() {
    assert!(Template::new(4, 4, &[0.5; 16]).is_none());
    assert!(Template::new(2, 1, &[0.0, 1.0]).is_some());
}

#[test]
fn exact_match_scores_one_and_is_found() {
    let img = noise(60, 40, 7);
    let level = Level::new(img.clone());
    let t = Template::new(12, 10, &crop(&img, 30, 15, 12, 10)).unwrap();
    assert!((t.ncc_at(&level, 30, 15, 1.0).unwrap() - 1.0).abs() < 1e-5);
    let map = ScoreMap::compute(&level, &t, 27, 17, 5, 1.0);
    let peak = map.best().unwrap();
    assert_eq!((peak.dx, peak.dy), (3, -2));
    assert!(peak.score > 0.999);
    // Unrelated noise correlates weakly.
    assert!(map.get(-3, 0) < 0.5);
}

#[test]
fn ncc_ignores_brightness_and_contrast() {
    let img = noise(30, 30, 3);
    let t = Template::new(8, 8, &crop(&img, 10, 10, 8, 8)).unwrap();
    let shifted = GrayImage::new(30, 30, img.data.iter().map(|v| 0.2 + 0.5 * v).collect());
    let s = t.ncc_at(&Level::new(shifted), 10, 10, 1.0).unwrap();
    assert!((s - 1.0).abs() < 1e-4);
}

#[test]
fn flat_window_scores_zero() {
    let t = Template::new(4, 4, &crop(&noise(8, 8, 2), 0, 0, 4, 4)).unwrap();
    let flat = Level::new(GrayImage::new(10, 10, vec![0.3; 100]));
    assert_eq!(t.ncc_at(&flat, 2, 2, 1.0), Some(0.0));
}

#[test]
fn partial_overlap_matches_visible_part() {
    let img = noise(40, 30, 11);
    let level = Level::new(img.clone());
    // Template of the 10x10 block at (0, 5); place it 4 px further left so
    // only 6 of its 10 columns are inside the image.
    let block = crop(&img, 0, 5, 10, 10);
    let shifted: Vec<f32> = (0..10)
        .flat_map(|r| {
            let row = &block[r * 10..r * 10 + 10];
            let mut v = vec![0.9; 4];
            v.extend_from_slice(&row[..6]);
            v
        })
        .collect();
    let t = Template::new(10, 10, &shifted).unwrap();
    let s = t.ncc_at(&level, -4, 5, 0.5).unwrap();
    assert!((s - 1.0).abs() < 1e-4, "{s}");
    assert_eq!(t.ncc_at(&level, -4, 5, 0.7), None);
    assert_eq!(t.ncc_at(&level, -10, 5, 0.0), None);
    assert_eq!(t.ncc_at(&level, 40, 5, 0.0), None);
}

#[test]
fn next_peak_finds_a_distractor_but_not_the_main_slope() {
    let mut img = noise(80, 30, 5);
    let patch = crop(&img, 10, 10, 10, 10);
    // Paste an identical copy 30 px to the right.
    for r in 0..10 {
        for c in 0..10 {
            img.data[(10 + r) * 80 + 40 + c] = patch[r * 10 + c];
        }
    }
    let level = Level::new(img);
    let t = Template::new(10, 10, &patch).unwrap();
    let map = ScoreMap::compute(&level, &t, 25, 10, 18, 1.0);
    let peak = map.best().unwrap();
    assert_eq!((peak.dx, peak.dy), (-15, 0));
    let second = map.next_peak(&[peak], 5).unwrap();
    assert_eq!((second.dx, second.dy), (15, 0));
    assert!(peak.score > 0.999 && second.score > 0.999);
    // What is left once both are taken is unrelated noise, and weaker
    // again away from the strongest of it.
    let third = map.next_peak(&[peak, second], 5).unwrap();
    assert!(third.score < 0.6, "{third:?}");
    let fourth = map.next_peak(&[peak, second, third], 5).unwrap();
    assert!(fourth.score <= third.score);
    let apart = |a: Peak, b: Peak| (a.dx - b.dx).abs().max((a.dy - b.dy).abs());
    assert!([peak, second, third].iter().all(|&p| apart(p, fourth) > 5));
    let near = ScoreMap::compute(&level, &t, 10, 10, 6, 1.0);
    let p = near.best().unwrap();
    assert_eq!((p.dx, p.dy), (0, 0));
    assert!(near.next_peak(&[p], 5).is_none_or(|n| n.score < 0.6));
}

#[test]
fn next_peak_wants_an_interior_local_maximum() {
    // The best is in the middle; the slope towards the right edge is
    // the highest value away from it, and no peak.
    let mut scores = vec![0.0; 49];
    scores[3 * 7 + 3] = 1.0;
    scores[3 * 7 + 6] = 0.9;
    scores[5 * 7 + 1] = 0.4;
    let map = ScoreMap::from_scores(3, scores);
    let best = map.best().unwrap();
    assert_eq!((best.dx, best.dy), (0, 0));
    let next = map.next_peak(&[best], 1).unwrap();
    assert_eq!((next.dx, next.dy, next.score), (-2, 2, 0.4));
    // A plateau of equal scores is a peak at its first position.
    assert_eq!(
        map.next_peak(&[best, next], 1).map(|p| (p.dx, p.dy)),
        Some((-2, -2))
    );
    // Without a taken peak the strongest interior maximum is the best.
    assert_eq!(map.next_peak(&[], 1), Some(best));
    // A place exactly the exclusion away from a taken peak is part of it:
    // here that is every interior place.
    assert_eq!(map.next_peak(&[best], 2), None);
}

#[test]
fn next_peak_wants_every_neighbour_valid() {
    // The high value lies beside a placement that could not be scored
    // (too little of the template inside the image): the slope of
    // something that is cut off there, and no peak.
    let mut scores = vec![0.0; 49];
    scores[4 * 7 + 4] = 0.8;
    scores[4 * 7 + 5] = f32::NEG_INFINITY;
    let map = ScoreMap::from_scores(3, scores);
    let next = map.next_peak(&[], 1).unwrap();
    assert_eq!((next.dx, next.dy, next.score), (-2, -2, 0.0));
}

#[test]
fn subpixel_refines_towards_the_higher_neighbour() {
    let map = ScoreMap::from_scores(1, vec![0.0, 0.5, 0.0, 0.6, 1.0, 0.8, 0.0, 0.5, 0.0]);
    let peak = map.best().unwrap();
    let (sx, sy) = map.subpixel(peak);
    assert!(sx > 0.0 && sx < 0.5, "{sx}");
    assert!(sy.abs() < 1e-9);
    // A peak on the window edge has no right neighbour.
    let edge = Peak {
        dx: 1,
        dy: 0,
        score: 0.8,
    };
    assert_eq!(map.subpixel(edge).0, 0.0);
}

#[test]
fn patch_ncc_matches_placement_ncc() {
    let img = noise(30, 30, 9);
    let block = crop(&img, 5, 6, 9, 7);
    let t = Template::new(9, 7, &block).unwrap();
    assert!((t.ncc_patch(&block) - 1.0).abs() < 1e-5);
    let other = crop(&img, 15, 16, 9, 7);
    let level = Level::new(img);
    let placed = t.ncc_at(&level, 15, 16, 1.0).unwrap();
    assert!((t.ncc_patch(&other) - placed).abs() < 1e-4);
    assert_eq!(t.ncc_patch(&[0.2; 63]), 0.0);
}

#[test]
fn empty_map_has_no_peak() {
    let t = Template::new(4, 4, &crop(&noise(8, 8, 2), 0, 0, 4, 4)).unwrap();
    let level = Level::new(noise(10, 10, 4));
    let map = ScoreMap::compute(&level, &t, 100, 100, 2, 1.0);
    assert!(map.best().is_none());
    assert_eq!(map.get(5, 0), f32::NEG_INFINITY);
}

/// `img` with every pixel `v` replaced by `f(v)`, as a level.
fn relit(img: &GrayImage, f: impl Fn(f32) -> f32) -> Level {
    let data = img.data.iter().map(|&v| f(v)).collect();
    Level::new(GrayImage::new(img.width, img.height, data))
}

#[test]
fn a_window_shows_the_same_picture_under_any_light() {
    let img = noise(40, 30, 5);
    let now = Level::new(img.clone());
    let same = |then: &Level| now.same_window(then, (10, 8), (12, 10), 1.0).unwrap();
    assert!((same(&now) - 1.0).abs() < 1e-6);
    // Darker and with less contrast it is the same picture; its negative
    // is the opposite one, and another texture is none in particular.
    assert!((same(&relit(&img, |v| 0.1 + 0.4 * v)) - 1.0).abs() < 1e-5);
    assert!((same(&relit(&img, |v| 1.0 - v)) + 1.0).abs() < 1e-5);
    assert!(same(&Level::new(noise(40, 30, 6))).abs() < 0.3);
}

#[test]
fn only_the_window_is_compared() {
    let img = noise(40, 30, 5);
    let now = Level::new(img.clone());
    // The window is columns 10..22 of rows 8..18.
    let painted = |x: usize, y: usize| {
        let mut then = img.clone();
        (y..y + 5).for_each(|r| then.data[r * 40 + x..r * 40 + x + 6].fill(0.9));
        now.same_window(&Level::new(then), (10, 8), (12, 10), 1.0)
            .unwrap()
    };
    // Paint beside it, above it and below it: the same picture.
    for (x, y) in [(4, 8), (22, 8), (10, 3), (10, 18)] {
        assert!((painted(x, y) - 1.0).abs() < 1e-6, "({x}, {y})");
    }
    // A quarter of the window painted over: not the same picture.
    for (x, y) in [(10, 8), (16, 13)] {
        assert!(painted(x, y) < 0.9, "({x}, {y})");
    }
}

#[test]
fn a_flat_window_is_no_picture() {
    let now = Level::new(noise(20, 20, 4));
    let flat = Level::new(GrayImage::new(20, 20, vec![0.5; 400]));
    assert_eq!(now.same_window(&flat, (4, 4), (8, 8), 1.0), Some(0.0));
    assert_eq!(flat.same_window(&now, (4, 4), (8, 8), 1.0), Some(0.0));
    assert_eq!(flat.same_window(&flat, (4, 4), (8, 8), 1.0), Some(0.0));
}

#[test]
fn a_window_over_the_border_is_compared_where_it_is_visible() {
    let img = noise(40, 30, 11);
    let now = Level::new(img.clone());
    let then = relit(&img, |v| 0.5 * v);
    // 6 of 10 columns inside, on the left; a quarter inside, in the
    // bottom-right corner.
    let s = now.same_window(&then, (-4, 5), (10, 10), 0.5).unwrap();
    assert!((s - 1.0).abs() < 1e-5, "{s}");
    assert_eq!(now.same_window(&then, (-4, 5), (10, 10), 0.7), None);
    let s = now.same_window(&then, (35, 25), (10, 10), 0.25).unwrap();
    assert!((s - 1.0).abs() < 1e-5, "{s}");
    assert_eq!(now.same_window(&then, (35, 25), (10, 10), 0.26), None);
    // Nothing inside, on each side.
    for at in [(-10, 5), (40, 5), (5, -10), (5, 30)] {
        assert_eq!(now.same_window(&then, at, (10, 10), 0.0), None, "{at:?}");
    }
}

#[test]
fn frames_of_different_sizes_have_no_window_in_common() {
    let now = Level::new(noise(40, 30, 5));
    for (w, h) in [(40, 28), (42, 30), (20, 60)] {
        let then = Level::new(noise(w, h, 5));
        assert_eq!(now.same_window(&then, (10, 8), (12, 10), 1.0), None);
        assert_eq!(then.same_window(&now, (2, 2), (6, 6), 1.0), None);
    }
}
